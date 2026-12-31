use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::error::lock_unpoisoned;
use crate::instrument::autolab_bridge::{
    AutolabBridgeManager, ConnectionMode, InstrumentBridgeStatus, LiveMeasurementConfig,
};
use crate::instrument::biologic_bridge::{
    connect_biologic_eclib_probe, detect_default_eclab_data_dir, dispatch_biologic_olecom_action,
    generate_biologic_mps_for_device, probe_biologic_environment_cached,
    query_biologic_active_data_file, query_biologic_olecom_capabilities, run_virtual_sequence,
    sanitize_mps_ascii, spawn_biologic_olecom_telemetry_loop, virtual_potentiostat_capabilities,
    BioLogicProbeResult,
};
use crate::instrument::hal::{
    evaluate_channel_transition, map_eclab_technique_code, ChannelCapabilities,
    ChannelTelemetrySnapshot, DeviceCapabilities, DriverKind, EStopEvent, ExperimentCompletedEvent,
    ExperimentSequence, ExperimentStep, InstrumentState, SafetyCheckReport, SafetyInterlock,
};
use crate::instrument::plugin_driver::{
    default_plugin_search_dirs, discover_driver_plugins, DriverPluginManifest, PluginSidecarClient,
    PluginStreamEvent,
};
use crate::instrument::watcher::{WatchEvent, WatchFolderManager};
use crate::ir::{DatasetSummary, ElectrochemDataset, Technique};
use crate::WorkspaceState;

type TelemetryCallback = Arc<dyn Fn(Vec<ChannelTelemetrySnapshot>) + Send + Sync + 'static>;
type CompletedCallback = Arc<dyn Fn(ExperimentCompletedEvent) + Send + Sync + 'static>;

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
    telemetry_stop_flag: Option<Arc<AtomicBool>>,
    telemetry_emitter: Option<TelemetryCallback>,
    completed_emitter: Option<CompletedCallback>,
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
                telemetry_stop_flag: None,
                telemetry_emitter: None,
                completed_emitter: None,
                active_plugin: None,
                eclib_dll_path: None,
                olecom_eclab_exe: None,
                address: None,
            })),
            autolab,
        }
    }

    pub fn set_telemetry_emitter<F>(&self, cb: F)
    where
        F: Fn(Vec<ChannelTelemetrySnapshot>) + Send + Sync + 'static,
    {
        let mut guard = lock_unpoisoned(&self.inner);
        guard.telemetry_emitter = Some(Arc::new(cb));
    }

    pub fn set_completed_emitter<F>(&self, cb: F)
    where
        F: Fn(ExperimentCompletedEvent) + Send + Sync + 'static,
    {
        let mut guard = lock_unpoisoned(&self.inner);
        guard.completed_emitter = Some(Arc::new(cb));
    }

    pub fn probe_environment(
        eclab_path: Option<&str>,
        eclib_dll_path: Option<&str>,
        autolab_sdk_path: Option<&str>,
        extra_plugin_dir: Option<&str>,
    ) -> HalEnvironmentProbe {
        Self::probe_environment_cached(
            eclab_path,
            eclib_dll_path,
            autolab_sdk_path,
            extra_plugin_dir,
            false,
        )
    }

    pub fn probe_environment_cached(
        eclab_path: Option<&str>,
        eclib_dll_path: Option<&str>,
        autolab_sdk_path: Option<&str>,
        extra_plugin_dir: Option<&str>,
        force_refresh: bool,
    ) -> HalEnvironmentProbe {
        let dirs = default_plugin_search_dirs(extra_plugin_dir.map(std::path::Path::new));
        HalEnvironmentProbe {
            biologic: probe_biologic_environment_cached(eclab_path, eclib_dll_path, force_refresh),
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
                let probe = probe_biologic_environment_cached(req.eclab_path.as_deref(), None, false);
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
                let probe =
                    probe_biologic_environment_cached(None, req.eclib_dll_path.as_deref(), false);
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
                        active_technique: None,
                        active_file_path: None,
                        current_e_we_v: None,
                        current_i_a: None,
                        current_q_mah: None,
                        elapsed_s: 0.0,
                        current_cycle: None,
                        safety_flag: None,
                        telemetry_source: None,
                        completed_at_iso8601: None,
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
            if let Some(t_flag) = guard.telemetry_stop_flag.take() {
                t_flag.store(true, Ordering::Relaxed);
            }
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

    /// Start the 1 Hz hardware telemetry loop for a connected `BioLogicOleCom` session.
    /// Automatically detects `Running -> Stopped` completion transitions, locks Watch Folder
    /// onto EC-Lab's real `.mpr` file path from `GetDataFileName`, force-syncs final rows on
    /// completion, and emits telemetry + completion snapshots.
    pub fn start_telemetry_monitor<FStream, FWatch>(
        &self,
        workspace: Arc<WorkspaceState>,
        watcher: Arc<WatchFolderManager>,
        on_stream: FStream,
        on_watch: FWatch,
    ) where
        FStream: Fn(HalStreamUpdate) + Send + Sync + 'static,
        FWatch: Fn(WatchEvent, Option<DatasetSummary>) + Send + Sync + 'static,
    {
        let (driver_kind, targets, exe_opt, stop_flag) = {
            let mut guard = lock_unpoisoned(&self.inner);
            if let Some(prev) = guard.telemetry_stop_flag.take() {
                prev.store(true, Ordering::Relaxed);
            }
            let targets: Vec<(u32, u32)> = guard
                .capabilities
                .as_ref()
                .map(|c| {
                    c.channels
                        .iter()
                        .filter_map(|ch| {
                            if ch.is_online != Some(false) {
                                Some((ch.device_index?, ch.hardware_channel_index?))
                            } else {
                                None
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            let flag = Arc::new(AtomicBool::new(false));
            guard.telemetry_stop_flag = Some(flag.clone());
            (guard.driver_kind, targets, guard.olecom_eclab_exe.clone(), flag)
        };

        if driver_kind != Some(DriverKind::BioLogicOleCom) || targets.is_empty() {
            return;
        }

        let inner_ref = self.inner.clone();
        let on_stream = Arc::new(on_stream);
        let on_watch = Arc::new(on_watch);

        spawn_biologic_olecom_telemetry_loop(targets, exe_opt, stop_flag, 1000, move |batch| {
            let mut newly_completed: Vec<(u32, ExperimentCompletedEvent, Option<String>)> =
                Vec::new();
            let mut lock_candidates: Vec<String> = Vec::new();
            let mut telemetry_out: Vec<ChannelTelemetrySnapshot> = Vec::with_capacity(batch.len());
            let mut state_changed = false;

            // Step 1: Under short hub.inner lock, inspect which channels need workspace.datasets fallback
            let fallback_ids: Vec<(u32, String)> = {
                let g = lock_unpoisoned(&inner_ref);
                g.capabilities
                    .as_ref()
                    .map(|caps| {
                        batch
                            .iter()
                            .filter_map(|tel| {
                                let ch = caps.channels.iter().find(|c| {
                                    c.device_index == Some(tel.device_index)
                                        && c.hardware_channel_index == Some(tel.hardware_channel_index)
                                })?;
                                let needs = tel.e_we_v.is_none()
                                    || tel.current_a.is_none()
                                    || tel.elapsed_s <= 0.0
                                    || tel.point_count == 0;
                                if needs {
                                    ch.active_dataset_id.clone().map(|id| (ch.channel_id, id))
                                } else {
                                    None
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };

            // Step 2: Read fallback samples from workspace.datasets WITHOUT holding hub.inner
            let mut fallback_map: std::collections::HashMap<
                u32,
                (Option<f64>, Option<f64>, f64, usize),
            > = std::collections::HashMap::new();
            if !fallback_ids.is_empty() {
                let ws_map = lock_unpoisoned(&workspace.datasets);
                for (ch_id, ds_id) in fallback_ids {
                    if let Some(ds) = ws_map.get(&ds_id) {
                        let e = ds.e_we_v.last().copied().filter(|v| v.is_finite());
                        let i = ds.current_a.last().copied().filter(|v| v.is_finite());
                        let t = ds
                            .time_s
                            .last()
                            .copied()
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .unwrap_or(0.0);
                        fallback_map.insert(ch_id, (e, i, t, ds.row_count()));
                    }
                }
            }

            // Step 3: Briefly lock hub.inner to merge telemetry + pre-fetched fallback values
            let (tel_cb, comp_cb, snap_status) = {
                let mut g = lock_unpoisoned(&inner_ref);
                let now_iso = Utc::now().to_rfc3339();
                if let Some(ref mut caps) = g.capabilities {
                    for tel in &batch {
                        let Some(ch) = caps.channels.iter_mut().find(|c| {
                            c.device_index == Some(tel.device_index)
                                && c.hardware_channel_index == Some(tel.hardware_channel_index)
                        }) else {
                            continue;
                        };
                        let prev_state = ch.state;
                        let (next_state, just_completed) = evaluate_channel_transition(
                            prev_state,
                            tel.status_code,
                            tel.connection_code,
                        );
                        if next_state != prev_state {
                            state_changed = true;
                        }
                        ch.state = next_state;

                        if let Some(ref fp) = tel.data_file_path {
                            ch.active_file_path = Some(fp.clone());
                            lock_candidates.push(fp.clone());
                        }
                        if let Some(t_code) = tel.technique_code {
                            if let Some(label) = map_eclab_technique_code(t_code) {
                                ch.active_technique = Some(label.to_string());
                            }
                        }
                        if tel.e_we_v.is_some() {
                            ch.current_e_we_v = tel.e_we_v;
                        }
                        if tel.current_a.is_some() {
                            ch.current_i_a = tel.current_a;
                        }
                        if tel.charge_mah.is_some() {
                            ch.current_q_mah = tel.charge_mah;
                        }
                        if tel.elapsed_s > 0.0 {
                            ch.elapsed_s = tel.elapsed_s;
                        }
                        if tel.point_count > 0 {
                            ch.points_streamed = tel.point_count;
                        }
                        if tel.cycle_number.is_some() {
                            ch.current_cycle = tel.cycle_number;
                        }
                        ch.safety_flag = tel.safety_flag;
                        let mut eff_source = tel.telemetry_source.clone();
                        if ch.current_e_we_v.is_none() || ch.current_i_a.is_none() {
                            if let Some(&(fe, fi, ft, frows)) = fallback_map.get(&ch.channel_id) {
                                if ch.current_e_we_v.is_none() {
                                    ch.current_e_we_v = fe;
                                }
                                if ch.current_i_a.is_none() {
                                    ch.current_i_a = fi;
                                }
                                if ch.elapsed_s <= 0.0 && ft > 0.0 {
                                    ch.elapsed_s = ft;
                                }
                                if ch.points_streamed == 0 {
                                    ch.points_streamed = frows;
                                }
                                eff_source = if eff_source == "com" {
                                    "com+file".to_string()
                                } else {
                                    "file".to_string()
                                };
                            }
                        }
                        ch.telemetry_source = Some(eff_source);

                        if just_completed {
                            ch.completed_at_iso8601 = Some(now_iso.clone());
                            newly_completed.push((
                                ch.channel_id,
                                ExperimentCompletedEvent {
                                    channel_id: ch.channel_id,
                                    channel_label: ch.label.clone(),
                                    technique: ch.active_technique.clone(),
                                    completed_at_iso8601: now_iso.clone(),
                                    total_elapsed_s: ch.elapsed_s,
                                    total_points: ch.points_streamed,
                                    final_file_path: ch.active_file_path.clone(),
                                    dataset_id: ch.active_dataset_id.clone(),
                                    stopped_manually: false,
                                },
                                ch.active_file_path.clone(),
                            ));
                        }

                        telemetry_out.push(ChannelTelemetrySnapshot {
                            channel_id: ch.channel_id,
                            device_index: ch.device_index,
                            hardware_channel_index: ch.hardware_channel_index,
                            state: ch.state,
                            active_technique: ch.active_technique.clone(),
                            active_file_path: ch.active_file_path.clone(),
                            active_dataset_id: ch.active_dataset_id.clone(),
                            e_we_v: ch.current_e_we_v,
                            current_a: ch.current_i_a,
                            charge_mah: ch.current_q_mah,
                            elapsed_s: ch.elapsed_s,
                            point_count: ch.points_streamed,
                            cycle_number: ch.current_cycle,
                            safety_flag: ch.safety_flag,
                            telemetry_source: ch.telemetry_source.clone(),
                            timestamp_iso8601: now_iso.clone(),
                        });
                    }
                }
                (
                    g.telemetry_emitter.clone(),
                    g.completed_emitter.clone(),
                    if state_changed {
                        Some(snapshot_hub(&g))
                    } else {
                        None
                    },
                )
            };

            // Auto-lock Watch Folder onto EC-Lab's REAL active .mpr file outside hub mutex.
            let current_locked = watcher.status().locked_file_path;
            for fp in lock_candidates {
                if current_locked.as_deref() != Some(fp.as_str()) {
                    let cb_w = on_watch.clone();
                    let _ = watcher.lock_to_file(
                        PathBuf::from(&fp),
                        workspace.clone(),
                        800,
                        move |ev, sum| cb_w(ev, sum),
                    );
                }
            }

            // Force final tail sync on any newly completed channel so final points are never lost.
            let mut completed_dataset_update = None;
            for (ch_id, mut ev, maybe_fp) in newly_completed {
                if let Some(ref fp) = maybe_fp {
                    if let Ok(Some(outcome)) = watcher.force_sync_file(Path::new(fp), &workspace) {
                        ev.total_points = outcome.summary.row_count.max(ev.total_points);
                        ev.dataset_id = Some(outcome.summary.id.clone());
                        {
                            let mut g = lock_unpoisoned(&inner_ref);
                            if let Some(ref mut caps) = g.capabilities {
                                if let Some(ch) =
                                    caps.channels.iter_mut().find(|c| c.channel_id == ch_id)
                                {
                                    ch.points_streamed = ev.total_points;
                                    ch.active_dataset_id = Some(outcome.summary.id.clone());
                                }
                            }
                        }
                        completed_dataset_update = Some(outcome.summary);
                    }
                }
                crate::logger::log_info(
                    crate::logger::LogCategory::Instrument,
                    None,
                    format!(
                        "Experiment completed on {} (tech={:?}, pts={}, elapsed={:.1}s)",
                        ev.channel_label, ev.technique, ev.total_points, ev.total_elapsed_s
                    ),
                    ev.final_file_path.clone(),
                );
                if let Some(ref ccb) = comp_cb {
                    ccb(ev);
                }
            }

            if let Some(ref tcb) = tel_cb {
                if !telemetry_out.is_empty() {
                    tcb(telemetry_out);
                }
            }

            if let Some(st) = snap_status {
                on_stream(HalStreamUpdate {
                    status: st,
                    dataset: completed_dataset_update,
                });
            }
        });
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
        self.start_sequence_with_prefix(
            channel_id,
            sequence,
            workspace,
            olecom_export_dir,
            None,
            autolab_nox_path,
            autolab_hw_setup_path,
            virtual_step_delay_ms,
            on_update,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_sequence_with_prefix<F>(
        &self,
        channel_id: u32,
        sequence: ExperimentSequence,
        workspace: Arc<WorkspaceState>,
        olecom_export_dir: Option<PathBuf>,
        custom_file_prefix: Option<String>,
        autolab_nox_path: Option<String>,
        autolab_hw_setup_path: Option<String>,
        virtual_step_delay_ms: u64,
        on_update: F,
    ) -> Result<HalHubStatus, String>
    where
        F: Fn(HalStreamUpdate) + Send + Sync + 'static,
    {
        self.start_sequence_with_options(
            channel_id,
            sequence,
            workspace,
            olecom_export_dir,
            custom_file_prefix,
            autolab_nox_path,
            autolab_hw_setup_path,
            false,
            virtual_step_delay_ms,
            on_update,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_sequence_with_options<F>(
        &self,
        channel_id: u32,
        sequence: ExperimentSequence,
        workspace: Arc<WorkspaceState>,
        olecom_export_dir: Option<PathBuf>,
        custom_file_prefix: Option<String>,
        autolab_nox_path: Option<String>,
        autolab_hw_setup_path: Option<String>,
        allow_eis_override: bool,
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
            // Only BioLogic OLE-COM allows letting EC-Lab perform final EIS hardware validation.
            let effective_eis_override =
                allow_eis_override && guard.driver_kind == Some(DriverKind::BioLogicOleCom);
            let Some(ref mut caps) = guard.capabilities else {
                return Err("instErr.CONNECT_FIRST".to_string());
            };
            let Some(ch) = caps.channels.iter_mut().find(|c| c.channel_id == channel_id) else {
                return Err(format!("instErr.CHANNEL_NOT_FOUND|Ch{channel_id}"));
            };
            SafetyInterlock::enforce_with_options(
                ch,
                &sequence,
                estop_latched,
                effective_eis_override,
            )?;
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
                let ws_prog = workspace.clone();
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
                            let latest_sample = prog.dataset.as_ref().and_then(|d| {
                                let ws_map = lock_unpoisoned(&ws_prog.datasets);
                                ws_map.get(&d.id).map(|ds| {
                                    let t = ds.time_s.last().copied().filter(|v| v.is_finite()).unwrap_or(0.0);
                                    let e = ds.e_we_v.last().copied().filter(|v| v.is_finite());
                                    let i = ds.current_a.last().copied().filter(|v| v.is_finite());
                                    let tech = ds.metadata.technique.as_str().to_string();
                                    let cyc = d.cycles.len() as u32;
                                    (t, e, i, tech, cyc)
                                })
                            });
                            let (st, tel_ev, tel_cb) = {
                                let mut g = lock_unpoisoned(&inner_prog);
                                let mut tel_ev = None;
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
                                        if let Some((t_s, e_v, i_a, tech, cyc)) = latest_sample {
                                            ch.elapsed_s = t_s;
                                            ch.current_e_we_v = e_v;
                                            ch.current_i_a = i_a;
                                            ch.active_technique = Some(tech);
                                            ch.current_cycle = if cyc > 0 { Some(cyc) } else { None };
                                            ch.telemetry_source = Some("simulator".to_string());
                                        }
                                        tel_ev = Some(ChannelTelemetrySnapshot {
                                            channel_id: ch.channel_id,
                                            device_index: ch.device_index,
                                            hardware_channel_index: ch.hardware_channel_index,
                                            state: ch.state,
                                            active_technique: ch.active_technique.clone(),
                                            active_file_path: ch.active_file_path.clone(),
                                            active_dataset_id: ch.active_dataset_id.clone(),
                                            e_we_v: ch.current_e_we_v,
                                            current_a: ch.current_i_a,
                                            charge_mah: ch.current_q_mah,
                                            elapsed_s: ch.elapsed_s,
                                            point_count: ch.points_streamed,
                                            cycle_number: ch.current_cycle,
                                            safety_flag: ch.safety_flag,
                                            telemetry_source: ch.telemetry_source.clone(),
                                            timestamp_iso8601: Utc::now().to_rfc3339(),
                                        });
                                    }
                                }
                                (snapshot_hub(&g), tel_ev, g.telemetry_emitter.clone())
                            };
                            if let (Some(ev), Some(tcb)) = (tel_ev, tel_cb) {
                                tcb(vec![ev]);
                            }
                            cb_inner(HalStreamUpdate {
                                status: st,
                                dataset: prog.dataset,
                            });
                        },
                    );
                    let (final_status, completed_ev, comp_cb) = {
                        let mut g = lock_unpoisoned(&inner_ref);
                        g.channel_stop_flags.remove(&channel_id);
                        let estop_latched = g.estop_latched;
                        let manually_stopped = stop_flag.load(Ordering::Relaxed);
                        let mut completed_ev = None;
                        let now_iso = Utc::now().to_rfc3339();
                        if let Some(ref mut caps) = g.capabilities {
                            if let Some(ch) =
                                caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                            {
                                if estop_latched {
                                    ch.state = InstrumentState::Fault;
                                } else if !manually_stopped && res.is_ok() {
                                    ch.state = InstrumentState::Completed;
                                    ch.progress_pct = 100.0;
                                    ch.completed_at_iso8601 = Some(now_iso.clone());
                                    completed_ev = Some(ExperimentCompletedEvent {
                                        channel_id: ch.channel_id,
                                        channel_label: ch.label.clone(),
                                        technique: ch.active_technique.clone(),
                                        completed_at_iso8601: now_iso,
                                        total_elapsed_s: ch.elapsed_s,
                                        total_points: ch.points_streamed,
                                        final_file_path: ch.active_file_path.clone(),
                                        dataset_id: ch.active_dataset_id.clone(),
                                        stopped_manually: false,
                                    });
                                } else {
                                    ch.state = InstrumentState::Idle;
                                }
                            }
                        }
                        if let Err(err) = res {
                            g.last_error = Some(err);
                        }
                        (snapshot_hub(&g), completed_ev, g.completed_emitter.clone())
                    };
                    if let (Some(ev), Some(ccb)) = (completed_ev, comp_cb) {
                        ccb(ev);
                    }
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
                let export_dir = olecom_export_dir
                    .or_else(|| detect_default_eclab_data_dir().map(PathBuf::from))
                    .unwrap_or_else(std::env::temp_dir);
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
                let custom_template_path = if sequence.steps.len() == 1 {
                    match sequence.steps.first() {
                        Some(ExperimentStep::CustomMps { template_path, .. }) => {
                            Some(PathBuf::from(template_path.trim()))
                        }
                        _ => None,
                    }
                } else {
                    None
                };

                // Keep auto-generated temporary .mps prefixed with `electrochem_d*_c*_` so Watch Folder ignores it.
                let mps_path = custom_template_path.clone().unwrap_or_else(|| {
                    export_dir.join(format!(
                        "electrochem_d{dev_idx}_c{:02}_{stamp}.mps",
                        hw_ch_idx + 1
                    ))
                });
                let mpr_stem = custom_file_prefix
                    .as_deref()
                    .map(sanitize_mps_ascii)
                    .map(|s| {
                        s.chars()
                            .map(|c| {
                                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                                    c
                                } else {
                                    '_'
                                }
                            })
                            .collect::<String>()
                    })
                    .filter(|s| !s.trim_matches('_').is_empty())
                    .map(|s| format!("{s}_C{:02}_{stamp}.mpr", hw_ch_idx + 1))
                    .unwrap_or_else(|| {
                        format!("electrochem_d{dev_idx}_c{:02}_{stamp}.mpr", hw_ch_idx + 1)
                    });
                let out_mpr_path = export_dir.join(mpr_stem);

                if custom_template_path.is_none() {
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
                } else if !mps_path.is_file() {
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
                        "instErr.MPS_WRITE_FAILED|custom template not found: {}",
                        mps_path.display()
                    );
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

                // Best-effort immediate lookup of EC-Lab's REAL output .mpr path via GetDataFileName.
                let real_mpr = {
                    thread::sleep(std::time::Duration::from_millis(250));
                    query_biologic_active_data_file(dev_idx, hw_ch_idx, olecom_exe.as_deref())
                };
                let first_tech = sequence.steps.first().map(|s| s.technique_name().to_string());
                {
                    let mut g = lock_unpoisoned(&self.inner);
                    if let Some(ref mut caps) = g.capabilities {
                        if let Some(ch) =
                            caps.channels.iter_mut().find(|c| c.channel_id == channel_id)
                        {
                            ch.active_technique = first_tech;
                            ch.completed_at_iso8601 = None;
                            if let Some(ref rp) = real_mpr {
                                ch.active_file_path = Some(rp.clone());
                            } else {
                                ch.active_file_path =
                                    Some(out_mpr_path.to_string_lossy().to_string());
                            }
                        }
                    }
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
                        ExperimentStep::Gcd { .. } | ExperimentStep::ModuloBat { .. } => {
                            Technique::GCD
                        }
                        ExperimentStep::Lsv { .. } | ExperimentStep::Tafel { .. } => Technique::LSV,
                        ExperimentStep::Ocv { .. } | ExperimentStep::Wait { .. } => Technique::OCV,
                        ExperimentStep::Cv { .. }
                        | ExperimentStep::Dpv { .. }
                        | ExperimentStep::Swv { .. } => Technique::CV,
                        ExperimentStep::Ca { .. } => Technique::CA,
                        ExperimentStep::Cp { .. } => Technique::CP,
                        ExperimentStep::Gitt { .. } => Technique::GITT,
                        ExperimentStep::Pitt { .. } => Technique::PITT,
                        ExperimentStep::Zir { .. } => Technique::ZIR,
                        ExperimentStep::MottSchottky { .. } => Technique::MottSchottky,
                        ExperimentStep::CustomMps { .. } => Technique::Generic,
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

    /// Gracefully stop a single channel (emitting `ExperimentCompletedEvent` if it was active).
    pub fn stop_channel(&self, channel_id: u32) -> HalHubStatus {
        let (driver_kind, hw_addr, olecom_exe, completed_ev, comp_cb) = {
            let mut guard = lock_unpoisoned(&self.inner);
            if let Some(flag) = guard.channel_stop_flags.remove(&channel_id) {
                flag.store(true, Ordering::Relaxed);
            }
            let mut hw_addr = None;
            let mut completed_ev = None;
            let now_iso = Utc::now().to_rfc3339();
            if let Some(ref mut caps) = guard.capabilities {
                if let Some(ch) = caps.channels.iter_mut().find(|c| c.channel_id == channel_id) {
                    if let (Some(d), Some(c_idx)) = (ch.device_index, ch.hardware_channel_index) {
                        hw_addr = Some((d, c_idx));
                    }
                    let was_active = matches!(
                        ch.state,
                        InstrumentState::Running | InstrumentState::Armed | InstrumentState::Paused
                    );
                    if was_active {
                        ch.state = if ch.points_streamed > 0 {
                            InstrumentState::Completed
                        } else {
                            InstrumentState::Idle
                        };
                        ch.completed_at_iso8601 = Some(now_iso.clone());
                        completed_ev = Some(ExperimentCompletedEvent {
                            channel_id: ch.channel_id,
                            channel_label: ch.label.clone(),
                            technique: ch.active_technique.clone(),
                            completed_at_iso8601: now_iso,
                            total_elapsed_s: ch.elapsed_s,
                            total_points: ch.points_streamed,
                            final_file_path: ch.active_file_path.clone(),
                            dataset_id: ch.active_dataset_id.clone(),
                            stopped_manually: true,
                        });
                    }
                }
            }
            (
                guard.driver_kind,
                hw_addr,
                guard.olecom_eclab_exe.clone(),
                completed_ev,
                guard.completed_emitter.clone(),
            )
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
        if let (Some(ev), Some(ccb)) = (completed_ev, comp_cb) {
            ccb(ev);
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
