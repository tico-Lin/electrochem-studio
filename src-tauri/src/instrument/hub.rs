use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::error::lock_unpoisoned;
use crate::instrument::autolab_bridge::{
    AutolabBridgeManager, ConnectionMode, InstrumentBridgeStatus, LiveMeasurementConfig,
};
use crate::instrument::biologic_bridge::{
    connect_biologic_eclib_probe, dispatch_biologic_olecom_action,
    generate_biologic_mps_for_device, probe_biologic_environment,
    query_biologic_olecom_capabilities, run_virtual_sequence, virtual_potentiostat_capabilities,
    BioLogicProbeResult,
};
use crate::instrument::hal::{
    ChannelCapabilities, DeviceCapabilities, DriverKind, EStopEvent, ExperimentSequence,
    ExperimentStep, InstrumentState, SafetyCheckReport, SafetyInterlock,
};
use crate::instrument::plugin_driver::{
    default_plugin_search_dirs, discover_driver_plugins, DriverPluginManifest, PluginSidecarClient,
    PluginStreamEvent,
};
use crate::ir::{DatasetSummary, ElectrochemDataset, Technique};
use crate::WorkspaceState;

/// Combined environment discovery snapshot for all Direct Control backends & community Sidecar plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HalEnvironmentProbe {
    pub biologic: BioLogicProbeResult,
    pub autolab: InstrumentBridgeStatus,
    pub plugins: Vec<DriverPluginManifest>,
}

/// Optional custom paths supplied when probing or connecting to hardware drivers.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HalConnectRequest {
    pub driver_kind: Option<DriverKind>,
    /// Connection address (e.g., `USB0`, `USB1`, `192.168.1.100`, or plugin ID).
    pub address: Option<String>,
    pub eclab_path: Option<String>,
    pub eclib_dll_path: Option<String>,
    pub autolab_sdk_path: Option<String>,
    pub plugin_id: Option<String>,
    pub plugin_dir: Option<String>,
}

/// Live snapshot of the unified HAL Hub state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HalHubStatus {
    pub connected: bool,
    pub driver_kind: Option<DriverKind>,
    pub capabilities: Option<DeviceCapabilities>,
    pub any_running: bool,
    pub estop_latched: bool,
    pub estop_log: Vec<EStopEvent>,
    pub last_error: Option<String>,
}

/// Event emitted to frontend on every HAL streaming or state change tick.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HalStreamUpdate {
    pub status: HalHubStatus,
    pub dataset: Option<DatasetSummary>,
}

struct HubInner {
    connected: bool,
    driver_kind: Option<DriverKind>,
    capabilities: Option<DeviceCapabilities>,
    estop_latched: bool,
    estop_log: Vec<EStopEvent>,
    last_error: Option<String>,
    channel_stop_flags: BTreeMap<u32, Arc<AtomicBool>>,
    active_plugin: Option<Arc<PluginSidecarClient>>,
    eclib_dll_path: Option<PathBuf>,
    olecom_eclab_exe: Option<String>,
    address: Option<String>,
}

/// Unified Hardware Abstraction Layer Hub Manager.
/// Converges VirtualPotentiostat, BioLogic OLECOM, BioLogic EClib64, Metrohm Autolab SDK,
/// and external JSON-RPC Sidecar drivers under one strict state machine + SafetyInterlock + E-STOP.
pub struct InstrumentHubManager {
    inner: Arc<Mutex<HubInner>>,
    autolab: Arc<AutolabBridgeManager>,
}

impl Default for InstrumentHubManager {
    fn default() -> Self {
        Self::new(Arc::new(AutolabBridgeManager::default()))
    }
}

impl InstrumentHubManager {
    pub fn new(autolab: Arc<AutolabBridgeManager>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HubInner {
                connected: false,
                driver_kind: None,
                capabilities: None,
                estop_latched: false,
                estop_log: Vec::new(),
                last_error: None,
                channel_stop_flags: BTreeMap::new(),
                active_plugin: None,
                eclib_dll_path: None,
                olecom_eclab_exe: None,
                address: None,
            })),
            autolab,
        }
    }

    pub fn probe_environment(
        eclab_path: Option<&str>,
        eclib_dll_path: Option<&str>,
        autolab_sdk_path: Option<&str>,
        extra_plugin_dir: Option<&str>,
    ) -> HalEnvironmentProbe {
        let dirs = default_plugin_search_dirs(extra_plugin_dir.map(std::path::Path::new));
        HalEnvironmentProbe {
            biologic: probe_biologic_environment(eclab_path, eclib_dll_path),
            autolab: AutolabBridgeManager::probe_sdk(autolab_sdk_path),
            plugins: discover_driver_plugins(&dirs),
        }
    }

    pub fn status(&self) -> HalHubStatus {
        let guard = lock_unpoisoned(&self.inner);
        snapshot_hub(&guard)
    }

    pub fn connect(&self, req: &HalConnectRequest) -> Result<HalHubStatus, String> {
        let kind = req.driver_kind.unwrap_or(DriverKind::VirtualPotentiostat);
        self.disconnect();
        let t0 = std::time::Instant::now();

        let (caps, plugin_client, eclib_path, olecom_exe) = match kind {
            DriverKind::VirtualPotentiostat => {
                (virtual_potentiostat_capabilities(), None, None, None)
            }
            DriverKind::BioLogicOleCom => {
                let probe = probe_biologic_environment(req.eclab_path.as_deref(), None);
                if !probe.olecom_supported_platform {
                    return self.fail_and_err("instErr.OLECOM_WINDOWS_ONLY");
                }
                if !probe.olecom_registered {
                    return self.fail_and_err(&format!(
                        "instErr.OLECOM_NOT_REGISTERED|64bit={},32bit={}",
                        probe.olecom_registered_64bit, probe.olecom_registered_32bit
                    ));
                }
                if !probe.eclab_process_running {
                    return self.fail_and_err("instErr.OLECOM_ECLAB_NOT_RUNNING");
                }
                let exe_opt = probe
                    .detected_eclab_exe
                    .clone()
                    .or_else(|| probe.olecom_registered_server_path.clone())
                    .or_else(|| req.eclab_path.clone());
                let caps = match query_biologic_olecom_capabilities(exe_opt.as_deref()) {
                    Ok(c) => c,
                    Err(e) => return self.fail_and_err(&e),
                };
                (caps, None, None, exe_opt)
            }
            DriverKind::BioLogicEcLib => {
                let probe = probe_biologic_environment(None, req.eclib_dll_path.as_deref());
                if !probe.eclib_supported_platform {
                    return self.fail_and_err("instErr.ECLIB_WINDOWS_ONLY");
                }
                let Some(dll) = probe.detected_eclib_dll else {
                    return self.fail_and_err(&format!(
                        "instErr.ECLIB_DLL_NOT_FOUND|custom={:?}",
                        req.eclib_dll_path
                    ));
                };
                let addr = req.address.as_deref().unwrap_or("USB0");
                let dll_pb = PathBuf::from(&dll);
                let caps = match connect_biologic_eclib_probe(&dll_pb, addr) {
                    Ok(c) => c,
                    Err(e) => return self.fail_and_err(&e),
                };
                (caps, None, Some(dll_pb), None)
            }
            DriverKind::MetrohmAutolab => {
                let probe = AutolabBridgeManager::probe_sdk(req.autolab_sdk_path.as_deref());
                let conn_mode = if probe.sdk_available {
                    ConnectionMode::AutolabSdk
                } else {
                    return self.fail_and_err(if probe.sdk_supported_platform {
                        "instErr.SDK_NOT_FOUND"
                    } else {
                        "instErr.SDK_WINDOWS_ONLY"
                    });
                };
                if let Err(e) = self
                    .autolab
                    .connect(conn_mode, req.autolab_sdk_path.as_deref())
                {
                    return self.fail_and_err(&e);
                }
                let caps = DeviceCapabilities {
                    driver_id: "metrohm_autolab".to_string(),
                    model: "Metrohm Autolab PGSTAT (NOVA SDK)".to_string(),
                    vendor: "Metrohm Autolab".to_string(),
                    serial_number: None,
                    channels: vec![ChannelCapabilities {
                        channel_id: 1,
                        label: "PGSTAT Ch1".to_string(),
                        e_min_v: -10.0,
                        e_max_v: 10.0,
                        i_max_a: 1.0,
                        has_eis: true,
                        state: InstrumentState::Idle,
                        active_dataset_id: None,
                        current_step_index: None,
                        points_streamed: 0,
                        progress_pct: 0.0,
                        device_index: None,
                        hardware_channel_index: None,
                        device_model: None,
                        device_serial: None,
                        channel_serial: None,
                        is_online: Some(true),
                    }],
                    supports_sequence: false,
                    supports_pause: false,
                };
                (caps, None, None, None)
            }
            DriverKind::ExternalPlugin => {
                let Some(target_id) = req
                    .plugin_id
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                else {
                    return self.fail_and_err("instErr.PLUGIN_NOT_FOUND");
                };
                let dirs =
                    default_plugin_search_dirs(req.plugin_dir.as_deref().map(std::path::Path::new));
                let manifests = discover_driver_plugins(&dirs);
                let Some(manifest) = manifests.into_iter().find(|m| m.id == target_id) else {
                    return self.fail_and_err(&format!("instErr.PLUGIN_NOT_FOUND|{target_id}"));
                };
                let client = match PluginSidecarClient::spawn(&manifest) {
                    Ok(c) => c,
                    Err(e) => return self.fail_and_err(&e),
                };
                let caps = match client.initialize_and_connect(req.address.as_deref()) {
                    Ok(c) => c,
                    Err(e) => return self.fail_and_err(&e),
                };
                (caps, Some(Arc::new(client)), None, None)
            }
        };

        crate::logger::log_info(
            crate::logger::LogCategory::Instrument,
            Some(t0.elapsed().as_secs_f64() * 1e3),
            format!(
                "HAL connected: {:?} — {} ({} ch)",
                kind,
                caps.model,
                caps.channels.len()
            ),
            req.address.as_ref().map(|a| format!("address={a}")),
        );

        let mut guard = lock_unpoisoned(&self.inner);
        guard.connected = true;
        guard.driver_kind = Some(kind);
        guard.capabilities = Some(caps);
        guard.estop_latched = false;
        guard.last_error = None;
        guard.active_plugin = plugin_client;
        guard.eclib_dll_path = eclib_path;
        guard.olecom_eclab_exe = olecom_exe;
        guard.address = req.address.clone();
        Ok(snapshot_hub(&guard))
    }

    pub fn disconnect(&self) -> HalHubStatus {
        let plugin_to_stop;
        let driver_kind;
        {
            let mut guard = lock_unpoisoned(&self.inner);
            for flag in guard.channel_stop_flags.values() {
                flag.store(true, Ordering::Relaxed);
            }
            guard.channel_stop_flags.clear();
            plugin_to_stop = guard.active_plugin.take();
            driver_kind = guard.driver_kind.take();
            guard.connected = false;
            guard.capabilities = None;
            guard.estop_latched = false;
            guard.last_error = None;
            guard.olecom_eclab_exe = None;
        }
        if let Some(p) = plugin_to_stop {
            p.shutdown();
        }
        if driver_kind == Some(DriverKind::MetrohmAutolab) {
            let _ = self.autolab.disconnect();
        }
        self.status()
    }

    /// Run `SafetyInterlock::preflight_check` on the currently connected channel without starting.
    pub fn preflight_check(
        &self,
        channel_id: u32,
        sequence: &ExperimentSequence,
    ) -> Result<SafetyCheckReport, String> {
        let guard = lock_unpoisoned(&self.inner);
        let Some(ref caps) = guard.capabilities else {
            return Err("instErr.CONNECT_FIRST".to_string());
        };
        let Some(ch) = caps.channels.iter().find(|c| c.channel_id == channel_id) else {
            return Err(format!("instErr.CHANNEL_NOT_FOUND|Ch{channel_id}"));
        };
        Ok(SafetyInterlock::preflight_check(
            ch,
            sequence,
            guard.estop_latched,
        ))
    }

    /// Validate `SafetyInterlock`, arm and launch an `ExperimentSequence` on `channel_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_sequence<F>(
        &self,
        channel_id: u32,
        sequence: ExperimentSequence,
        workspace: Arc<WorkspaceState>,
        olecom_export_dir: Option<PathBuf>,
        autolab_nox_path: Option<String>,
        autolab_hw_setup_path: Option<String>,
        virtual_step_delay_ms: u64,
        on_update: F,
    ) -> Result<HalHubStatus, String>
    where
        F: Fn(HalStreamUpdate) + Send + Sync + 'static,
    {
        let (
            driver_kind,
            plugin_client,
            _eclib_dll,
            olecom_exe,
            dev_idx_opt,
            hw_ch_idx_opt,
            device_model_opt,
            stop_flag,
        ) = {
            let mut guard = lock_unpoisoned(&self.inner);
            if !guard.connected {
                return Err("instErr.CONNECT_FIRST".to_string());
            }
            let estop_latched = guard.estop_latched;
            let Some(ref mut caps) = guard.capabilities else {
                return Err("instErr.CONNECT_FIRST".to_string());
            };
            let Some(ch) = caps.channels.iter_mut().find(|c| c.channel_id == channel_id) else {
                return Err(format!("instErr.CHANNEL_NOT_FOUND|Ch{channel_id}"));
            };
            SafetyInterlock::enforce(ch, &sequence, estop_latched)?;
            let dev_idx_opt = ch.device_index;
            let hw_ch_idx_opt = ch.hardware_channel_index;
            let device_model_opt = ch.device_model.clone();
            ch.state = InstrumentState::Running;
            ch.current_step_index = Some(0);
            ch.points_streamed = 0;
            ch.progress_pct = 0.0;

            let stop_flag = Arc::new(AtomicBool::new(false));
            guard.channel_stop_flags.insert(channel_id, stop_flag.clone());
            guard.last_error = None;
            (
                guard.driver_kind,
                guard.active_plugin.clone(),
                guard.eclib_dll_path.clone(),
                guard.olecom_eclab_exe.clone(),
                dev_idx_opt,
                hw_ch_idx_opt,
                device_model_opt,
                stop_flag,
            )
        };

        let on_update = Arc::new(on_update);
        let initial_status = self.status();
        on_update(HalStreamUpdate {
            status: initial_status.clone(),
            dataset: None,
        });

        match driver_kind {
            Some(DriverKind::VirtualPotentiostat) => {
                let inner_ref = self.inner.clone();
                let cb = on_update.clone();
                thread::spawn(move || {
                    let cb_inner = cb.clone();
                    let inner_prog = inner_ref.clone();
                    let res = run_virtual_sequence(
                        channel_id,
                        sequence,
                        workspace,
                        stop_flag.clone(),
                        virtual_step_delay_ms,
                        move |prog| {
                            let st = {
                                let mut g = lock_unpoisoned(&inner_prog);
                                if let Some(ref mut caps) = g.capabilities {
                                    if let Some(ch) =
                                        caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                                    {
                                        ch.current_step_index = Some(prog.step_index);
                                        ch.points_streamed = prog.points_streamed;
                                        ch.progress_pct = prog.progress_pct;
                                        if let Some(ref d) = prog.dataset {
                                            ch.active_dataset_id = Some(d.id.clone());
                                        }
                                    }
                                }
                                snapshot_hub(&g)
                            };
                            cb_inner(HalStreamUpdate {
                                status: st,
                                dataset: prog.dataset,
                            });
                        },
                    );
                    let final_status = {
                        let mut g = lock_unpoisoned(&inner_ref);
                        g.channel_stop_flags.remove(&channel_id);
                        let estop_latched = g.estop_latched;
                        if let Some(ref mut caps) = g.capabilities {
                            if let Some(ch) =
                                caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                            {
                                if estop_latched {
                                    ch.state = InstrumentState::Fault;
                                } else {
                                    ch.state = InstrumentState::Idle;
                                    if !stop_flag.load(Ordering::Relaxed) && res.is_ok() {
                                        ch.progress_pct = 100.0;
                                    }
                                }
                            }
                        }
                        if let Err(err) = res {
                            g.last_error = Some(err);
                        }
                        snapshot_hub(&g)
                    };
                    cb(HalStreamUpdate {
                        status: final_status,
                        dataset: None,
                    });
                });
                Ok(initial_status)
            }
            Some(DriverKind::BioLogicOleCom) => {
                let (Some(dev_idx), Some(hw_ch_idx)) = (dev_idx_opt, hw_ch_idx_opt) else {
                    let mut g = lock_unpoisoned(&self.inner);
                    g.channel_stop_flags.remove(&channel_id);
                    if let Some(ref mut caps) = g.capabilities {
                        if let Some(ch) =
                            caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                        {
                            ch.state = InstrumentState::Idle;
                        }
                    }
                    let err = format!(
                        "instErr.CHANNEL_NOT_FOUND|missing EC-Lab device/channel index for Ch{channel_id}"
                    );
                    g.last_error = Some(err.clone());
                    return Err(err);
                };
                let export_dir = olecom_export_dir.unwrap_or_else(std::env::temp_dir);
                if let Err(e) = std::fs::create_dir_all(&export_dir) {
                    let mut g = lock_unpoisoned(&self.inner);
                    g.channel_stop_flags.remove(&channel_id);
                    if let Some(ref mut caps) = g.capabilities {
                        if let Some(ch) =
                            caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                        {
                            ch.state = InstrumentState::Idle;
                        }
                    }
                    let err = format!("instErr.MPS_WRITE_FAILED|cannot create export dir: {e}");
                    g.last_error = Some(err.clone());
                    return Err(err);
                }
                let stamp = Utc::now().format("%Y%m%d_%H%M%S");
                let mps_path = export_dir.join(format!(
                    "electrochem_d{dev_idx}_c{:02}_{stamp}.mps",
                    hw_ch_idx + 1
                ));
                let out_mpr_path = export_dir.join(format!(
                    "electrochem_d{dev_idx}_c{:02}_{stamp}.mpr",
                    hw_ch_idx + 1
                ));
                if let Err(err) = generate_biologic_mps_for_device(
                    &sequence,
                    hw_ch_idx + 1,
                    &mps_path,
                    device_model_opt.as_deref(),
                    None,
                ) {
                    let mut g = lock_unpoisoned(&self.inner);
                    g.channel_stop_flags.remove(&channel_id);
                    if let Some(ref mut caps) = g.capabilities {
                        if let Some(ch) =
                            caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                        {
                            ch.state = InstrumentState::Idle;
                        }
                    }
                    g.last_error = Some(err.clone());
                    return Err(err);
                }
                if let Err(err) = dispatch_biologic_olecom_action(
                    "start",
                    dev_idx,
                    hw_ch_idx,
                    Some(&mps_path),
                    Some(&out_mpr_path),
                    olecom_exe.as_deref(),
                ) {
                    let mut g = lock_unpoisoned(&self.inner);
                    g.channel_stop_flags.remove(&channel_id);
                    if let Some(ref mut caps) = g.capabilities {
                        if let Some(ch) =
                            caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                        {
                            ch.state = InstrumentState::Idle;
                        }
                    }
                    g.last_error = Some(err.clone());
                    return Err(err);
                }
                Ok(self.status())
            }
            Some(DriverKind::BioLogicEcLib) => {
                #[cfg(not(target_os = "windows"))]
                {
                    let mut g = lock_unpoisoned(&self.inner);
                    g.channel_stop_flags.remove(&channel_id);
                    if let Some(ref mut caps) = g.capabilities {
                        if let Some(ch) =
                            caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                        {
                            ch.state = InstrumentState::Idle;
                        }
                    }
                    Err("instErr.ECLIB_WINDOWS_ONLY".to_string())
                }
                #[cfg(target_os = "windows")]
                {
                    // Actual Windows hardware loop connects via EClib64.dll and polls BL_GetData
                    let dll_path = match _eclib_dll {
                        Some(p) => p,
                        None => return Err("instErr.ECLIB_DLL_NOT_FOUND".to_string()),
                    };
                    let addr = lock_unpoisoned(&self.inner)
                        .address
                        .clone()
                        .unwrap_or_else(|| "USB0".to_string());
                    let inner_ref = self.inner.clone();
                    let cb = on_update.clone();
                    thread::spawn(move || {
                        let res = (|| -> Result<(), String> {
                            let (sess, _caps) =
                                crate::instrument::biologic_bridge::eclib_ffi::EcLibSession::connect(
                                    &dll_path, &addr,
                                )?;
                            let ecc_name = match sequence.steps.first() {
                                Some(ExperimentStep::Peis { .. }) => "peis4.ecc",
                                Some(ExperimentStep::Gcd { .. }) => "gcpl4.ecc",
                                Some(ExperimentStep::Ocv { .. }) => "ocv4.ecc",
                                _ => "cv4.ecc",
                            };
                            sess.load_and_start_channel(channel_id, ecc_name)?;
                            let ds_id = format!(
                                "biologic_eclib_ch{channel_id}_{}",
                                Utc::now().format("%H%M%S")
                            );
                            let mut ds = ElectrochemDataset::new(
                                ds_id.clone(),
                                format!("BioLogic_C{channel_id:02}_Live.mpr"),
                            );
                            ds.metadata.instrument = "BioLogic EClib64".to_string();
                            ds.metadata.source_format = "biologic_eclib_live".to_string();
                            workspace.upsert_by_id(ds);
                            let mut pts = 0usize;
                            while !stop_flag.load(Ordering::Relaxed) {
                                let (infos, cur) = sess.poll_data(channel_id)?;
                                if infos.nb_rows > 0 || cur.elapsed_time > 0.0 {
                                    pts += 1;
                                    let sum = workspace.append_live_cv_batch(
                                        &ds_id,
                                        &[f64::from(cur.elapsed_time)],
                                        &[f64::from(cur.e_we)],
                                        &[f64::from(cur.i)],
                                    );
                                    let st = {
                                        let mut g = lock_unpoisoned(&inner_ref);
                                        if let Some(ref mut c) = g.capabilities {
                                            if let Some(ch) = c
                                                .channels
                                                .iter_mut()
                                                .find(|x| x.channel_id == channel_id)
                                            {
                                                ch.points_streamed = pts;
                                                if let Some(ref s) = sum {
                                                    ch.active_dataset_id = Some(s.id.clone());
                                                }
                                            }
                                        }
                                        snapshot_hub(&g)
                                    };
                                    cb(HalStreamUpdate {
                                        status: st,
                                        dataset: sum,
                                    });
                                }
                                if cur.state == 0 {
                                    break;
                                }
                                thread::sleep(std::time::Duration::from_millis(200));
                            }
                            let _ = sess.stop_channel(channel_id);
                            sess.disconnect();
                            let _ = workspace.finalize_live_dataset(&ds_id);
                            Ok(())
                        })();
                        let st = {
                            let mut g = lock_unpoisoned(&inner_ref);
                            g.channel_stop_flags.remove(&channel_id);
                            let estop_latched = g.estop_latched;
                            if let Some(ref mut c) = g.capabilities {
                                if let Some(ch) =
                                    c.channels.iter_mut().find(|x| x.channel_id == channel_id)
                                {
                                    ch.state = if estop_latched {
                                        InstrumentState::Fault
                                    } else {
                                        InstrumentState::Idle
                                    };
                                }
                            }
                            if let Err(e) = res {
                                g.last_error = Some(e);
                            }
                            snapshot_hub(&g)
                        };
                        cb(HalStreamUpdate {
                            status: st,
                            dataset: None,
                        });
                    });
                    Ok(initial_status)
                }
            }
            Some(DriverKind::MetrohmAutolab) => {
                // Delegate directly to the existing converged AutolabBridgeManager
                let first_step = sequence.steps.first();
                let mut cfg = LiveMeasurementConfig {
                    nox_procedure_path: autolab_nox_path,
                    hardware_setup_path: autolab_hw_setup_path,
                    ..Default::default()
                };
                if let Some(step) = first_step {
                    match *step {
                        ExperimentStep::Peis {
                            f_start_hz,
                            f_end_hz,
                            amplitude_mv,
                            ..
                        } => {
                            cfg.technique = "EIS".to_string();
                            cfg.f_start_hz = f_start_hz;
                            cfg.f_end_hz = f_end_hz;
                            cfg.amplitude_mv = amplitude_mv;
                        }
                        ExperimentStep::Cv {
                            e_vertex1_v,
                            e_vertex2_v,
                            scan_rate_v_s,
                            cycles,
                            ..
                        } => {
                            cfg.technique = "CV".to_string();
                            cfg.e_min_v = e_vertex1_v.min(e_vertex2_v);
                            cfg.e_max_v = e_vertex1_v.max(e_vertex2_v);
                            cfg.scan_rate_v_s = scan_rate_v_s;
                            cfg.cycles = cycles;
                        }
                        _ => {}
                    }
                }
                let inner_ref = self.inner.clone();
                let cb = on_update.clone();
                self.autolab.start_measurement(cfg, workspace, move |upd| {
                    let st = {
                        let mut g = lock_unpoisoned(&inner_ref);
                        let estop_latched = g.estop_latched;
                        let mut finished = false;
                        if let Some(ref mut caps) = g.capabilities {
                            if let Some(ch) =
                                caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                            {
                                ch.points_streamed = upd.status.points_streamed;
                                ch.progress_pct = upd.status.progress_pct;
                                ch.active_dataset_id = upd.status.active_dataset_id.clone();
                                if !upd.status.running {
                                    ch.state = if estop_latched {
                                        InstrumentState::Fault
                                    } else {
                                        InstrumentState::Idle
                                    };
                                    finished = true;
                                }
                            }
                        }
                        if finished {
                            g.channel_stop_flags.remove(&channel_id);
                        }
                        if upd.status.last_error.is_some() {
                            g.last_error = upd.status.last_error.clone();
                        }
                        snapshot_hub(&g)
                    };
                    cb(HalStreamUpdate {
                        status: st,
                        dataset: upd.dataset,
                    });
                })?;
                Ok(self.status())
            }
            Some(DriverKind::ExternalPlugin) => {
                let Some(client) = plugin_client else {
                    return Err("instErr.CONNECT_FIRST".to_string());
                };
                let inner_ref = self.inner.clone();
                let cb = on_update.clone();
                let ds_id = format!(
                    "plugin_ch{channel_id}_{}",
                    Utc::now().format("%H%M%S")
                );
                let mut ds = ElectrochemDataset::new(
                    ds_id.clone(),
                    format!("Plugin_Ch{channel_id:02}_Live.csv"),
                );
                ds.metadata.instrument = "External JSON-RPC Driver".to_string();
                ds.metadata.source_format = "external_plugin_live".to_string();
                if let Some(first) = sequence.steps.first() {
                    ds.metadata.technique = match first {
                        ExperimentStep::Peis { .. } => Technique::PEIS,
                        ExperimentStep::Geis { .. } => Technique::GEIS,
                        ExperimentStep::Gcd { .. } => Technique::GCD,
                        ExperimentStep::Lsv { .. } => Technique::LSV,
                        ExperimentStep::Ocv { .. } => Technique::OCV,
                        ExperimentStep::Cv { .. } => Technique::CV,
                    };
                }
                workspace.upsert_by_id(ds);

                thread::spawn(move || {
                    let inner_ev = inner_ref.clone();
                    let cb_ev = cb.clone();
                    let ws_ev = workspace.clone();
                    let ds_id_ev = ds_id.clone();
                    let pts_counter = Arc::new(Mutex::new(0usize));
                    let pts_ev = pts_counter.clone();

                    let res = client.run_sequence_streaming(
                        channel_id,
                        &sequence,
                        stop_flag.clone(),
                        move |ev| match ev {
                            PluginStreamEvent::DataPoint(pt) => {
                                let sum = if let (Some(f), Some(zr), Some(zi)) =
                                    (pt.freq_hz, pt.z_re_ohm, pt.z_im_ohm)
                                {
                                    ws_ev.append_live_eis_batch(
                                        &ds_id_ev,
                                        &[pt.time_s],
                                        &[f],
                                        &[zr],
                                        &[zi],
                                    )
                                } else {
                                    ws_ev.append_live_cv_batch(
                                        &ds_id_ev,
                                        &[pt.time_s],
                                        &[pt.e_we_v.unwrap_or(0.0)],
                                        &[pt.current_a.unwrap_or(0.0)],
                                    )
                                };
                                let count = {
                                    let mut c = lock_unpoisoned(&pts_ev);
                                    *c += 1;
                                    *c
                                };
                                let st = {
                                    let mut g = lock_unpoisoned(&inner_ev);
                                    if let Some(ref mut caps) = g.capabilities {
                                        if let Some(ch) = caps
                                            .channels
                                            .iter_mut()
                                            .find(|x| x.channel_id == channel_id)
                                        {
                                            ch.points_streamed = count;
                                            if let Some(pct) = pt.progress_pct {
                                                ch.progress_pct = pct.clamp(0.0, 100.0);
                                            }
                                            if let Some(ref s) = sum {
                                                ch.active_dataset_id = Some(s.id.clone());
                                            }
                                        }
                                    }
                                    snapshot_hub(&g)
                                };
                                cb_ev(HalStreamUpdate {
                                    status: st,
                                    dataset: sum,
                                });
                            }
                            PluginStreamEvent::SequenceCompleted { .. } => {}
                            PluginStreamEvent::Error { message, .. } => {
                                let mut g = lock_unpoisoned(&inner_ev);
                                g.last_error = Some(format!("instErr.PLUGIN_RPC_ERROR|{message}"));
                            }
                        },
                    );
                    let final_ds = workspace.finalize_live_dataset(&ds_id);
                    let final_st = {
                        let mut g = lock_unpoisoned(&inner_ref);
                        g.channel_stop_flags.remove(&channel_id);
                        let estop_latched = g.estop_latched;
                        if let Some(ref mut caps) = g.capabilities {
                            if let Some(ch) =
                                caps.channels.iter_mut().find(|x| x.channel_id == channel_id)
                            {
                                ch.state = if estop_latched {
                                    InstrumentState::Fault
                                } else {
                                    InstrumentState::Idle
                                };
                                if res.is_ok() && !stop_flag.load(Ordering::Relaxed) {
                                    ch.progress_pct = 100.0;
                                }
                            }
                        }
                        if let Err(e) = res {
                            g.last_error = Some(e);
                        }
                        snapshot_hub(&g)
                    };
                    cb(HalStreamUpdate {
                        status: final_st,
                        dataset: final_ds,
                    });
                });
                Ok(initial_status)
            }
            None => Err("instErr.CONNECT_FIRST".to_string()),
        }
    }

    /// Gracefully stop a single channel.
    pub fn stop_channel(&self, channel_id: u32) -> HalHubStatus {
        let (driver_kind, hw_addr, olecom_exe) = {
            let mut guard = lock_unpoisoned(&self.inner);
            if let Some(flag) = guard.channel_stop_flags.remove(&channel_id) {
                flag.store(true, Ordering::Relaxed);
            }
            let mut hw_addr = None;
            if let Some(ref mut caps) = guard.capabilities {
                if let Some(ch) = caps.channels.iter_mut().find(|c| c.channel_id == channel_id) {
                    if let (Some(d), Some(c_idx)) = (ch.device_index, ch.hardware_channel_index) {
                        hw_addr = Some((d, c_idx));
                    }
                    if matches!(
                        ch.state,
                        InstrumentState::Running | InstrumentState::Armed | InstrumentState::Paused
                    ) {
                        ch.state = InstrumentState::Idle;
                    }
                }
            }
            (guard.driver_kind, hw_addr, guard.olecom_eclab_exe.clone())
        };
        if driver_kind == Some(DriverKind::BioLogicOleCom) {
            if let Some((dev_idx, hw_ch_idx)) = hw_addr {
                let _ = dispatch_biologic_olecom_action(
                    "stop",
                    dev_idx,
                    hw_ch_idx,
                    None,
                    None,
                    olecom_exe.as_deref(),
                );
            }
        } else if driver_kind == Some(DriverKind::MetrohmAutolab) {
            let _ = self.autolab.stop_measurement();
        }
        self.status()
    }

    /// Global hardware E-STOP: immediately aborts ALL running/armed/paused channels, latches E-STOP
    /// fault state so no accidental restart occurs until explicitly reset, and logs the event.
    pub fn trigger_estop(&self, reason: &str) -> HalHubStatus {
        let (driver_kind, plugin_client, stopped_channels, olecom_targets, olecom_exe) = {
            let mut guard = lock_unpoisoned(&self.inner);
            let mut stopped = Vec::new();
            let mut olecom_targets = Vec::new();
            for (&ch_id, flag) in &guard.channel_stop_flags {
                flag.store(true, Ordering::Relaxed);
                stopped.push(ch_id);
            }
            guard.channel_stop_flags.clear();
            let driver_id = guard
                .capabilities
                .as_ref()
                .map(|c| c.driver_id.clone())
                .unwrap_or_else(|| "none".to_string());
            if let Some(ref mut caps) = guard.capabilities {
                for ch in &mut caps.channels {
                    let was_active = matches!(
                        ch.state,
                        InstrumentState::Running | InstrumentState::Armed | InstrumentState::Paused
                    );
                    if was_active && !stopped.contains(&ch.channel_id) {
                        stopped.push(ch.channel_id);
                    }
                    if was_active {
                        if let (Some(d), Some(c_idx)) = (ch.device_index, ch.hardware_channel_index) {
                            olecom_targets.push((d, c_idx));
                        }
                    }
                    ch.state = InstrumentState::Fault;
                }
            }
            stopped.sort_unstable();
            guard.estop_latched = true;
            guard.estop_log.insert(
                0,
                EStopEvent {
                    timestamp_iso8601: Utc::now().to_rfc3339(),
                    driver_id,
                    stopped_channels: stopped.clone(),
                    reason: reason.to_string(),
                },
            );
            if guard.estop_log.len() > 50 {
                guard.estop_log.truncate(50);
            }
            (
                guard.driver_kind,
                guard.active_plugin.clone(),
                stopped,
                olecom_targets,
                guard.olecom_eclab_exe.clone(),
            )
        };

        if let Some(p) = plugin_client {
            p.send_estop(reason);
        }
        if driver_kind == Some(DriverKind::BioLogicOleCom) {
            for (dev_idx, hw_ch_idx) in olecom_targets {
                let _ = dispatch_biologic_olecom_action(
                    "stop",
                    dev_idx,
                    hw_ch_idx,
                    None,
                    None,
                    olecom_exe.as_deref(),
                );
            }
        } else if driver_kind == Some(DriverKind::MetrohmAutolab) {
            let _ = self.autolab.stop_measurement();
        }
        crate::logger::log_warn(
            crate::logger::LogCategory::Instrument,
            None,
            format!("Global E-STOP triggered ({reason})"),
            Some(format!(
                "driver={driver_kind:?}; stopped_channels={stopped_channels:?}"
            )),
        );
        self.status()
    }

    /// Clear a latched E-STOP fault state after the operator verifies cell safety.
    pub fn reset_estop(&self) -> HalHubStatus {
        let mut guard = lock_unpoisoned(&self.inner);
        guard.estop_latched = false;
        guard.last_error = None;
        let is_connected = guard.connected;
        if let Some(ref mut caps) = guard.capabilities {
            for ch in &mut caps.channels {
                if ch.state == InstrumentState::Fault {
                    ch.state = if is_connected {
                        InstrumentState::Idle
                    } else {
                        InstrumentState::Disconnected
                    };
                }
            }
        }
        crate::logger::log_info(
            crate::logger::LogCategory::Instrument,
            None,
            "E-STOP latch cleared; channels returned to Idle",
            None,
        );
        snapshot_hub(&guard)
    }

    fn fail_and_err(&self, code: &str) -> Result<HalHubStatus, String> {
        crate::logger::log_error(
            crate::logger::LogCategory::Instrument,
            None,
            format!("HAL instrument error: {code}"),
            None,
        );
        let mut guard = lock_unpoisoned(&self.inner);
        guard.last_error = Some(code.to_string());
        Err(code.to_string())
    }
}

fn snapshot_hub(g: &HubInner) -> HalHubStatus {
    let any_running = g.capabilities.as_ref().is_some_and(|c| {
        c.channels.iter().any(|ch| {
            matches!(
                ch.state,
                InstrumentState::Running | InstrumentState::Armed | InstrumentState::Paused
            )
        })
    });
    HalHubStatus {
        connected: g.connected,
        driver_kind: g.driver_kind,
        capabilities: g.capabilities.clone(),
        any_running,
        estop_latched: g.estop_latched,
        estop_log: g.estop_log.clone(),
        last_error: g.last_error.clone(),
    }
}
