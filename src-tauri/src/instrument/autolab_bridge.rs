use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::analysis::eis::parse_circuit;
use crate::ir::{DatasetSummary, ElectrochemDataset, ParamSource, Technique};
use crate::error::lock_unpoisoned;
use crate::WorkspaceState;

const STREAM_FLUSH_BATCH_SIZE: usize = 50;
const STREAM_FLUSH_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionMode {
    AutolabSdk,
    MockSimulator,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstrumentBridgeStatus {
    pub platform: String,
    pub sdk_supported_platform: bool,
    pub sdk_available: bool,
    pub detected_sdk_path: Option<String>,
    /// Detected bitness of `EcoChemie.Autolab.Sdk.dll` (`Some(true)` = 32-bit x86 requiring SysWOW64 PowerShell).
    #[serde(default)]
    pub sdk_is_32bit: Option<bool>,
    /// Selected PowerShell host executable (`powershell.exe` or `%SystemRoot%\SysWOW64\...\powershell.exe`).
    #[serde(default)]
    pub powershell_executable: Option<String>,
    /// Discovered `HardwareSetup*.xml` files under SDK `Hardware Setup Files\**` and SDK root.
    #[serde(default)]
    pub available_hardware_setups: Vec<String>,
    pub usb_release_notice_required: bool,
    /// `"windows_sdk"` | `"offline_and_watch"`
    pub fallback_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveMeasurementConfig {
    /// `"CV"` | `"EIS"`
    pub technique: String,
    pub nox_procedure_path: Option<String>,
    /// Optional explicit `HardwareSetup*.xml` path for Metrohm Autolab SDK (PGSTAT model).
    #[serde(default)]
    pub hardware_setup_path: Option<String>,
    pub e_min_v: f64,
    pub e_max_v: f64,
    pub scan_rate_v_s: f64,
    pub cycles: u32,
    pub f_start_hz: f64,
    pub f_end_hz: f64,
    pub amplitude_mv: f64,
}

impl Default for LiveMeasurementConfig {
    fn default() -> Self {
        Self {
            technique: "CV".to_string(),
            nox_procedure_path: None,
            hardware_setup_path: None,
            e_min_v: 0.0,
            e_max_v: 1.0,
            scan_rate_v_s: 0.05,
            cycles: 2,
            f_start_hz: 100_000.0,
            f_end_hz: 0.1,
            amplitude_mv: 10.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstrumentSessionStatus {
    pub connected: bool,
    pub running: bool,
    pub mode: Option<ConnectionMode>,
    pub sdk_path: Option<String>,
    pub active_dataset_id: Option<String>,
    pub points_streamed: usize,
    pub progress_pct: f64,
    /// Canonical `instErr.<CODE>` (optionally `instErr.<CODE>|<detail>`) translated by frontend i18n.
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveStreamUpdate {
    pub status: InstrumentSessionStatus,
    pub dataset: Option<DatasetSummary>,
}

struct SessionInner {
    connected: bool,
    running: bool,
    mode: Option<ConnectionMode>,
    sdk_path: Option<String>,
    powershell_exe: Option<String>,
    active_dataset_id: Option<String>,
    points_streamed: usize,
    progress_pct: f64,
    last_error: Option<String>,
    stop_flag: Option<Arc<AtomicBool>>,
}

/// Inspect raw PE/COFF bytes of a Windows DLL (`EcoChemie.Autolab.Sdk.dll`) to determine whether it
/// requires a 32-bit (x86 / SysWOW64) host process:
/// - Returns `Some(false)` for PE32+ / AMD64 (`0x8664` / `0x020B`) or pure AnyCPU .NET assemblies (`CORFLAGS` without `32BITREQUIRED`).
/// - Returns `Some(true)` for PE32 / x86 native DLLs or .NET assemblies with `COMIMAGE_FLAGS_32BITREQUIRED` (`0x0002`).
/// - Returns `None` if bytes are not a valid PE image.
pub fn detect_pe_is_32bit(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return None;
    }
    let pe_off = u32::from_le_bytes(bytes[0x3c..0x40].try_into().ok()?) as usize;
    if pe_off + 26 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return None;
    }
    let machine = u16::from_le_bytes(bytes[pe_off + 4..pe_off + 6].try_into().ok()?);
    let num_sections = u16::from_le_bytes(bytes[pe_off + 6..pe_off + 8].try_into().ok()?) as usize;
    let opt_hdr_size =
        u16::from_le_bytes(bytes[pe_off + 20..pe_off + 22].try_into().ok()?) as usize;
    let opt_off = pe_off + 24;
    let opt_magic = u16::from_le_bytes(bytes[opt_off..opt_off + 2].try_into().ok()?);

    // PE32+ (64-bit) or AMD64/ARM64 machine
    if opt_magic == 0x020B || machine == 0x8664 || machine == 0xAA64 {
        return Some(false);
    }

    // PE32 (32-bit / IL): inspect optional .NET CLR Runtime Header (DataDirectory[14]) to tell x86 vs AnyCPU
    if opt_magic == 0x010B || machine == 0x014C {
        // In PE32, DataDirectory starts at opt_off + 96; entry 14 (CLR) is at +96 + 14*8 = +208
        if opt_hdr_size >= 216 && opt_off + 216 <= bytes.len() {
            let clr_rva =
                u32::from_le_bytes(bytes[opt_off + 208..opt_off + 212].try_into().ok()?);
            let clr_size =
                u32::from_le_bytes(bytes[opt_off + 212..opt_off + 216].try_into().ok()?);
            if clr_rva != 0 && clr_size >= 20 {
                // Map CLR RVA -> file offset using section headers
                let sec_table = opt_off + opt_hdr_size;
                for s in 0..num_sections {
                    let sh = sec_table + s * 40;
                    if sh + 40 > bytes.len() {
                        break;
                    }
                    let virt_size = u32::from_le_bytes(bytes[sh + 8..sh + 12].try_into().ok()?);
                    let virt_addr = u32::from_le_bytes(bytes[sh + 12..sh + 16].try_into().ok()?);
                    let raw_size = u32::from_le_bytes(bytes[sh + 16..sh + 20].try_into().ok()?);
                    let raw_ptr = u32::from_le_bytes(bytes[sh + 20..sh + 24].try_into().ok()?);
                    let span = virt_size.max(raw_size);
                    if clr_rva >= virt_addr && clr_rva < virt_addr.saturating_add(span) {
                        let clr_file_off = (raw_ptr + (clr_rva - virt_addr)) as usize;
                        // IMAGE_COR20_HEADER.Flags is at offset +16 (u32)
                        if clr_file_off + 20 <= bytes.len() {
                            let cor_flags = u32::from_le_bytes(
                                bytes[clr_file_off + 16..clr_file_off + 20]
                                    .try_into()
                                    .ok()?,
                            );
                            let requires_32bit = (cor_flags & 0x0002) != 0;
                            let prefers_32bit = (cor_flags & 0x0002_0000) != 0;
                            return Some(requires_32bit || prefers_32bit);
                        }
                    }
                }
            }
        }
        // Native PE32 (x86) DLL without CLR header -> strictly 32-bit
        return Some(true);
    }

    None
}

/// Detect PE bitness of a DLL file on disk (reads at most the first 64 KiB).
pub fn detect_dll_file_is_32bit(dll_path: &Path) -> Option<bool> {
    use std::io::Read;
    let mut f = fs::File::open(dll_path).ok()?;
    let mut buf = vec![0u8; 65_536];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    detect_pe_is_32bit(&buf)
}

/// Choose the matching Windows PowerShell host (`SysWOW64` 32-bit vs native 64-bit `powershell.exe`)
/// to avoid `.NET` `BadImageFormatException` when loading 32-bit `EcoChemie.Autolab.Sdk.dll`.
pub fn select_powershell_executable(
    dll_path: &Path,
    pe_is_32bit: Option<bool>,
    system_root: Option<&str>,
) -> String {
    let path_lower = dll_path.to_string_lossy().to_lowercase();
    let in_x86_dir = path_lower.contains("program files (x86)");
    let use_32bit = match pe_is_32bit {
        Some(true) => true,
        Some(false) => in_x86_dir,
        None => in_x86_dir,
    };
    if use_32bit {
        let root = system_root
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(r"C:\Windows")
            .trim_end_matches(['\\', '/']);
        format!(r"{root}\SysWOW64\WindowsPowerShell\v1.0\powershell.exe")
    } else {
        "powershell.exe".to_string()
    }
}

/// Recursively discover `HardwareSetup*.xml` files in the Autolab SDK root and
/// `Hardware Setup Files\**` subdirectories so users can select their exact PGSTAT model.
pub fn discover_hardware_setups(sdk_dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, depth: usize, out: &mut BTreeSet<String>) {
        if depth > 4 || !dir.is_dir() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, depth + 1, out);
            } else if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                let nl = name.to_lowercase();
                if nl.starts_with("hardwaresetup") && nl.ends_with(".xml") {
                    out.insert(p.to_string_lossy().to_string());
                }
            }
        }
    }

    let mut found = BTreeSet::new();
    let hw_sub = sdk_dir.join("Hardware Setup Files");
    if hw_sub.is_dir() {
        walk(&hw_sub, 0, &mut found);
    }
    // Also check direct XML files in sdk_dir and sibling NOVA Hardware Setup Files if present
    if let Ok(entries) = fs::read_dir(sdk_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    let nl = name.to_lowercase();
                    if nl.starts_with("hardwaresetup") && nl.ends_with(".xml") {
                        found.insert(p.to_string_lossy().to_string());
                    }
                }
            } else if p.is_dir() {
                let dname = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if dname.contains("hardware") {
                    walk(&p, 0, &mut found);
                }
            }
        }
    }
    found.into_iter().collect()
}

/// Optional Windows Metrohm Autolab SDK bridge (`EcoChemie.Autolab.Sdk.dll` via isolated child worker)
/// with zero-error degradation to Offline + Watch Folder + Mock Simulator on non-Windows / iOS / SDK-absent hosts.
pub struct AutolabBridgeManager {
    inner: Arc<Mutex<SessionInner>>,
}

impl Default for AutolabBridgeManager {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(SessionInner {
                connected: false,
                running: false,
                mode: None,
                sdk_path: None,
                powershell_exe: None,
                active_dataset_id: None,
                points_streamed: 0,
                progress_pct: 0.0,
                last_error: None,
                stop_flag: None,
            })),
        }
    }
}

impl AutolabBridgeManager {
    pub fn probe_sdk(custom_path: Option<&str>) -> InstrumentBridgeStatus {
        let platform = if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "ios") {
            "ios"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        }
        .to_string();

        #[cfg(target_os = "windows")]
        {
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Some(cp) = custom_path {
                let trimmed = cp.trim();
                if !trimmed.is_empty() {
                    let p = PathBuf::from(trimmed);
                    if p.is_file() {
                        candidates.push(p);
                    } else {
                        candidates.push(p.join("EcoChemie.Autolab.Sdk.dll"));
                    }
                }
            }
            candidates.push(PathBuf::from(
                r"C:\Program Files\Metrohm Autolab\autolabsdk\EcoChemie.Autolab.Sdk.dll",
            ));
            candidates.push(PathBuf::from(
                r"C:\Program Files (x86)\Metrohm Autolab\autolabsdk\EcoChemie.Autolab.Sdk.dll",
            ));
            candidates.push(PathBuf::from(
                r"C:\Program Files\Metrohm Autolab\NOVA 2.1\EcoChemie.Autolab.Sdk.dll",
            ));

            let detected = candidates.into_iter().find(|p| p.exists());
            let available = detected.is_some();
            let (sdk_is_32bit, powershell_executable, available_hardware_setups) =
                if let Some(ref dll_path) = detected {
                    let is_32 = detect_dll_file_is_32bit(dll_path);
                    let sys_root = std::env::var("SystemRoot").ok();
                    let ps_exe =
                        select_powershell_executable(dll_path, is_32, sys_root.as_deref());
                    let setups = dll_path
                        .parent()
                        .map(discover_hardware_setups)
                        .unwrap_or_default();
                    (is_32, Some(ps_exe), setups)
                } else {
                    (None, None, Vec::new())
                };

            InstrumentBridgeStatus {
                platform,
                sdk_supported_platform: true,
                sdk_available: available,
                detected_sdk_path: detected.map(|p| p.to_string_lossy().to_string()),
                sdk_is_32bit,
                powershell_executable,
                available_hardware_setups,
                usb_release_notice_required: true,
                fallback_mode: if available {
                    "windows_sdk".to_string()
                } else {
                    "offline_and_watch".to_string()
                },
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            let setups = custom_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .map(|p| {
                    let dir = if p.is_file() {
                        p.parent().map(Path::to_path_buf).unwrap_or(p)
                    } else {
                        p
                    };
                    discover_hardware_setups(&dir)
                })
                .unwrap_or_default();
            InstrumentBridgeStatus {
                platform,
                sdk_supported_platform: false,
                sdk_available: false,
                detected_sdk_path: None,
                sdk_is_32bit: None,
                powershell_executable: None,
                available_hardware_setups: setups,
                usb_release_notice_required: false,
                fallback_mode: "offline_and_watch".to_string(),
            }
        }
    }

    pub fn status(&self) -> InstrumentSessionStatus {
        let g = lock_unpoisoned(&self.inner);
        snapshot_status(&g)
    }

    pub fn connect(
        &self,
        mode: ConnectionMode,
        custom_sdk_path: Option<&str>,
    ) -> Result<InstrumentSessionStatus, String> {
        self.stop_measurement();

        match mode {
            ConnectionMode::MockSimulator => {
                crate::logger::log_info(
                    crate::logger::LogCategory::Instrument,
                    None,
                    "Connected to Autolab Mock Live Simulator",
                    None,
                );
                let mut g = lock_unpoisoned(&self.inner);
                g.connected = true;
                g.running = false;
                g.mode = Some(ConnectionMode::MockSimulator);
                g.sdk_path = None;
                g.powershell_exe = None;
                g.last_error = None;
                g.points_streamed = 0;
                g.progress_pct = 0.0;
                Ok(snapshot_status(&g))
            }
            ConnectionMode::AutolabSdk => {
                let probe = Self::probe_sdk(custom_sdk_path);
                if !probe.sdk_supported_platform {
                    crate::logger::log_warn(
                        crate::logger::LogCategory::Instrument,
                        None,
                        format!(
                            "Autolab SDK connect rejected on non-Windows host ({})",
                            probe.platform
                        ),
                        Some("Use Live View (Watch Folder) or VirtualPotentiostat on non-Windows.".to_string()),
                    );
                    return Err("instErr.SDK_WINDOWS_ONLY".to_string());
                }
                let Some(dll_path) = probe.detected_sdk_path else {
                    crate::logger::log_error(
                        crate::logger::LogCategory::Instrument,
                        None,
                        "Autolab SDK DLL (EcoChemie.Autolab.Sdk.dll) not found",
                        Some(format!(
                            "custom_path={:?}; checked Program Files\\Metrohm Autolab\\autolabsdk and NOVA 2.1",
                            custom_sdk_path
                        )),
                    );
                    return Err("instErr.SDK_NOT_FOUND".to_string());
                };
                let ps_exe = probe
                    .powershell_executable
                    .unwrap_or_else(|| "powershell.exe".to_string());
                #[cfg(target_os = "windows")]
                {
                    if let Err(err) = verify_windows_sdk_dll(&ps_exe, &dll_path) {
                        crate::logger::log_error(
                            crate::logger::LogCategory::Instrument,
                            None,
                            format!("Autolab SDK verification failed for '{dll_path}'"),
                            Some(format!("powershell={ps_exe}; error={err}")),
                        );
                        return Err(err);
                    }
                }
                crate::logger::log_info(
                    crate::logger::LogCategory::Instrument,
                    None,
                    format!("Connected to Metrohm Autolab SDK ('{dll_path}')"),
                    Some(format!(
                        "powershell={ps_exe}; is_32bit={:?}; setups={}",
                        probe.sdk_is_32bit,
                        probe.available_hardware_setups.len()
                    )),
                );
                let mut g = lock_unpoisoned(&self.inner);
                g.connected = true;
                g.running = false;
                g.mode = Some(ConnectionMode::AutolabSdk);
                g.sdk_path = Some(dll_path);
                g.powershell_exe = Some(ps_exe);
                g.last_error = None;
                g.points_streamed = 0;
                g.progress_pct = 0.0;
                Ok(snapshot_status(&g))
            }
        }
    }

    pub fn disconnect(&self) -> InstrumentSessionStatus {
        self.stop_measurement();
        let mut g = lock_unpoisoned(&self.inner);
        g.connected = false;
        g.running = false;
        g.mode = None;
        g.last_error = None;
        snapshot_status(&g)
    }

    pub fn stop_measurement(&self) -> InstrumentSessionStatus {
        let mut g = lock_unpoisoned(&self.inner);
        if let Some(flag) = g.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        g.running = false;
        snapshot_status(&g)
    }

    pub fn start_measurement<F>(
        &self,
        config: LiveMeasurementConfig,
        workspace: Arc<WorkspaceState>,
        on_progress: F,
    ) -> Result<InstrumentSessionStatus, String>
    where
        F: Fn(LiveStreamUpdate) + Send + Sync + 'static,
    {
        self.stop_measurement();
        let (connected, mode, sdk_path, ps_exe) = {
            let g = lock_unpoisoned(&self.inner);
            (
                g.connected,
                g.mode,
                g.sdk_path.clone(),
                g.powershell_exe.clone(),
            )
        };
        if !connected {
            return Err("instErr.CONNECT_FIRST".to_string());
        }
        let Some(active_mode) = mode else {
            return Err("instErr.NO_ACTIVE_MODE".to_string());
        };

        let stop_flag = Arc::new(AtomicBool::new(false));
        let ds_id = format!(
            "live_{}_{}",
            config.technique.to_lowercase(),
            chrono::Utc::now().timestamp()
        );
        {
            let mut g = lock_unpoisoned(&self.inner);
            g.running = true;
            g.points_streamed = 0;
            g.progress_pct = 0.0;
            g.last_error = None;
            g.active_dataset_id = Some(ds_id.clone());
            g.stop_flag = Some(stop_flag.clone());
        }

        let inner_ref = self.inner.clone();
        match active_mode {
            ConnectionMode::MockSimulator => {
                thread::spawn(move || {
                    run_mock_stream(ds_id, config, workspace, inner_ref, stop_flag, on_progress);
                });
            }
            ConnectionMode::AutolabSdk => {
                #[cfg(target_os = "windows")]
                {
                    let dll = sdk_path.unwrap_or_default();
                    let ps = ps_exe.unwrap_or_else(|| "powershell.exe".to_string());
                    thread::spawn(move || {
                        run_windows_sdk_worker(
                            ds_id,
                            dll,
                            ps,
                            config,
                            workspace,
                            inner_ref,
                            stop_flag,
                            on_progress,
                        );
                    });
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = (sdk_path, ps_exe, workspace, on_progress);
                    let mut g = lock_unpoisoned(&inner_ref);
                    g.running = false;
                    g.last_error = Some("instErr.SDK_WINDOWS_ONLY".to_string());
                }
            }
        }

        Ok(self.status())
    }
}

fn snapshot_status(g: &SessionInner) -> InstrumentSessionStatus {
    InstrumentSessionStatus {
        connected: g.connected,
        running: g.running,
        mode: g.mode,
        sdk_path: g.sdk_path.clone(),
        active_dataset_id: g.active_dataset_id.clone(),
        points_streamed: g.points_streamed,
        progress_pct: g.progress_pct,
        last_error: g.last_error.clone(),
    }
}

fn run_mock_stream<F>(
    ds_id: String,
    cfg: LiveMeasurementConfig,
    workspace: Arc<WorkspaceState>,
    inner: Arc<Mutex<SessionInner>>,
    stop_flag: Arc<AtomicBool>,
    on_progress: F,
) where
    F: Fn(LiveStreamUpdate) + Send + Sync + 'static,
{
    let is_eis =
        cfg.technique.eq_ignore_ascii_case("EIS") || cfg.technique.eq_ignore_ascii_case("PEIS");
    let mut ds = ElectrochemDataset::new(
        ds_id.clone(),
        if is_eis {
            "Live_Autolab_Mock_EIS.nox"
        } else {
            "Live_Autolab_Mock_CV.nox"
        },
    );
    ds.metadata.instrument = "Metrohm Autolab (Mock Simulator)".to_string();
    ds.metadata.source_format = "live_stream_mock".to_string();
    ds.metadata.electrode_area_cm2 = Some(1.0);
    ds.metadata.active_mass_g = Some(2.0e-3);

    if is_eis {
        ds.metadata.technique = Technique::PEIS;
        ds.metadata.eis_freq_min_hz = Some(cfg.f_end_hz.min(cfg.f_start_hz).max(1e-3));
        ds.metadata.eis_freq_max_hz = Some(cfg.f_start_hz.max(cfg.f_end_hz));
        ds.metadata.eis_amplitude_v = Some(cfg.amplitude_mv * 1e-3);
        ds.metadata
            .param_sources
            .insert("eis_freq_range".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("eis_amplitude_v".to_string(), ParamSource::NativeHeader);
        workspace.upsert_by_id(ds);

        let Ok(circuit) = parse_circuit("R0-p(Q1,R1-W1)") else { return; };
        let params = [9.2, 3.8e-5, 0.89, 46.0, 14.0];
        let total = 48usize;
        let log_hi = cfg.f_start_hz.max(1e-2).log10();
        let log_lo = cfg.f_end_hz.max(1e-3).log10();

        let mut b_t = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
        let mut b_f = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
        let mut b_zr = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
        let mut b_zi = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
        let mut last_flush = Instant::now();

        for k in 0..total {
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let frac = k as f64 / (total - 1).max(1) as f64;
            let f = 10f64.powf(log_hi + frac * (log_lo - log_hi));
            let z = circuit.eval_impedance(2.0 * PI * f, &params);
            b_t.push(k as f64 * 0.2);
            b_f.push(f);
            b_zr.push(z.re);
            b_zi.push(z.im);

            let is_last = k + 1 == total;
            if b_t.len() >= STREAM_FLUSH_BATCH_SIZE
                || last_flush.elapsed() >= STREAM_FLUSH_INTERVAL
                || is_last
                || k == 0
            {
                let summary = workspace.append_live_eis_batch(&ds_id, &b_t, &b_f, &b_zr, &b_zi);
                b_t.clear();
                b_f.clear();
                b_zr.clear();
                b_zi.clear();
                last_flush = Instant::now();
                let st = update_stream_progress(
                    &inner,
                    k + 1,
                    ((k + 1) as f64 / total as f64) * 100.0,
                );
                on_progress(LiveStreamUpdate {
                    status: st,
                    dataset: summary,
                });
            }
            thread::sleep(Duration::from_millis(45));
        }
        if !b_t.is_empty() {
            let summary = workspace.append_live_eis_batch(&ds_id, &b_t, &b_f, &b_zr, &b_zi);
            let st = update_stream_progress(&inner, total, 100.0);
            on_progress(LiveStreamUpdate {
                status: st,
                dataset: summary,
            });
        }
    } else {
        ds.metadata.technique = Technique::CV;
        let sr = cfg.scan_rate_v_s.clamp(1e-4, 5.0);
        let v_min = cfg.e_min_v.min(cfg.e_max_v);
        let v_max = cfg.e_max_v.max(cfg.e_min_v + 0.1);
        let cycles = cfg.cycles.clamp(1, 5);
        ds.metadata.scan_rate_v_s = Some(sr);
        ds.metadata.potential_min_v = Some(v_min);
        ds.metadata.potential_max_v = Some(v_max);
        ds.metadata
            .param_sources
            .insert("scan_rate_v_s".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("potential_window".to_string(), ParamSource::NativeHeader);
        workspace.upsert_by_id(ds);

        let n_half = 60usize;
        let total = (cycles as usize) * 2 * n_half;
        let dt = ((v_max - v_min) / n_half as f64) / sr;
        let mut t = 0.0;
        let mut emitted = 0usize;

        let mut b_t = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
        let mut b_e = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
        let mut b_i = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
        let mut last_flush = Instant::now();

        'outer: for cyc in 0..cycles {
            let cyc_factor = 1.0 - 0.03 * (cyc as f64);
            for dir in 0..2 {
                for k in 0..n_half {
                    if stop_flag.load(Ordering::Relaxed) {
                        break 'outer;
                    }
                    let frac = k as f64 / n_half as f64;
                    let v = if dir == 0 {
                        v_min + (v_max - v_min) * frac
                    } else {
                        v_max - (v_max - v_min) * frac
                    };
                    let mid = 0.5 * (v_min + v_max);
                    let span = (v_max - v_min).max(0.2);
                    let i_a = if dir == 0 {
                        0.012 * sr
                            + 0.008
                                * cyc_factor
                                * (-((v - (mid + 0.08 * span)) / (0.10 * span)).powi(2)).exp()
                                * sr.sqrt()
                    } else {
                        -(0.012 * sr
                            + 0.008
                                * cyc_factor
                                * (-((v - (mid - 0.08 * span)) / (0.10 * span)).powi(2)).exp()
                                * sr.sqrt())
                    };
                    b_t.push(t);
                    b_e.push(v);
                    b_i.push(i_a);
                    t += dt;
                    emitted += 1;

                    let should_flush = b_t.len() >= STREAM_FLUSH_BATCH_SIZE
                        || last_flush.elapsed() >= STREAM_FLUSH_INTERVAL
                        || emitted == total;
                    if should_flush {
                        let summary = workspace.append_live_cv_batch(&ds_id, &b_t, &b_e, &b_i);
                        b_t.clear();
                        b_e.clear();
                        b_i.clear();
                        last_flush = Instant::now();
                        let st = update_stream_progress(
                            &inner,
                            emitted,
                            (emitted as f64 / total as f64) * 100.0,
                        );
                        on_progress(LiveStreamUpdate {
                            status: st,
                            dataset: summary,
                        });
                    }
                    thread::sleep(Duration::from_millis(12));
                }
            }
        }
        if !b_t.is_empty() {
            let summary = workspace.append_live_cv_batch(&ds_id, &b_t, &b_e, &b_i);
            let st = update_stream_progress(
                &inner,
                emitted,
                (emitted as f64 / total.max(1) as f64) * 100.0,
            );
            on_progress(LiveStreamUpdate {
                status: st,
                dataset: summary,
            });
        }
    }

    let final_st = {
        let mut g = lock_unpoisoned(&inner);
        g.running = false;
        g.stop_flag = None;
        snapshot_status(&g)
    };
    on_progress(LiveStreamUpdate {
        status: final_st,
        dataset: None,
    });
}

fn update_stream_progress(
    inner: &Arc<Mutex<SessionInner>>,
    points: usize,
    pct: f64,
) -> InstrumentSessionStatus {
    let mut g = lock_unpoisoned(inner);
    g.points_streamed = points;
    g.progress_pct = pct.clamp(0.0, 100.0);
    snapshot_status(&g)
}

#[cfg(target_os = "windows")]
fn verify_windows_sdk_dll(ps_exe: &str, dll_path: &str) -> Result<(), String> {
    use std::process::Command;
    let escaped = dll_path.replace('\'', "''");
    let script = format!(
        "{}Add-Type -Path '{escaped}'; [Console]::WriteLine('AUTOLAB_SDK_OK')",
        crate::instrument::biologic_bridge::POWERSHELL_UTF8_PREFIX
    );
    let out = Command::new(ps_exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("instErr.WORKER_SPAWN_FAILED|{e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(format!("instErr.SDK_LOAD_FAILED|{stderr}"))
    }
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
fn run_windows_sdk_worker<F>(
    ds_id: String,
    dll_path: String,
    ps_exe: String,
    cfg: LiveMeasurementConfig,
    workspace: Arc<WorkspaceState>,
    inner: Arc<Mutex<SessionInner>>,
    stop_flag: Arc<AtomicBool>,
    on_progress: F,
) where
    F: Fn(LiveStreamUpdate) + Send + Sync + 'static,
{
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    let nox_raw = cfg.nox_procedure_path.clone().unwrap_or_default();
    if nox_raw.trim().is_empty() {
        let st = {
            let mut g = lock_unpoisoned(&inner);
            g.running = false;
            g.last_error = Some("instErr.MISSING_NOX_PROCEDURE".to_string());
            g.stop_flag = None;
            snapshot_status(&g)
        };
        on_progress(LiveStreamUpdate {
            status: st,
            dataset: None,
        });
        return;
    }

    // Resolve HardwareSetup*.xml: user-selected path > first discovered under SDK > SDK root fallback
    let resolved_hw_setup = cfg
        .hardware_setup_path
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            Path::new(&dll_path)
                .parent()
                .and_then(|d| discover_hardware_setups(d).into_iter().next())
        })
        .unwrap_or_default();

    if resolved_hw_setup.is_empty() {
        let st = {
            let mut g = lock_unpoisoned(&inner);
            g.running = false;
            g.last_error = Some("instErr.MISSING_HARDWARE_SETUP".to_string());
            g.stop_flag = None;
            snapshot_status(&g)
        };
        on_progress(LiveStreamUpdate {
            status: st,
            dataset: None,
        });
        return;
    }

    let dll_esc = dll_path.replace('\'', "''");
    let nox_esc = nox_raw.replace('\'', "''");
    let hw_esc = resolved_hw_setup.replace('\'', "''");

    // Isolated .NET child process (x86 SysWOW64 or x64 PowerShell auto-matched to DLL bitness).
    // Supports BOTH CV (Time/E/I) and EIS (Frequency/Zreal/Zimaginary) NOVA procedure commands.
    let utf8 = crate::instrument::biologic_bridge::POWERSHELL_UTF8_PREFIX;
    let ps_script = format!(
        r#"{utf8}$ErrorActionPreference = 'Stop'
Add-Type -Path '{dll_esc}'
$inst = New-Object EcoChemie.Autolab.Sdk.Instrument
$inst.HardwareSetupFile = '{hw_esc}'
$inst.Connect()
try {{
  $proc = $inst.LoadProcedure('{nox_esc}')
  $proc.Measure()
  while ($proc.IsMeasuring) {{ Start-Sleep -Milliseconds 150 }}
  foreach ($cmd in $proc.Commands) {{
    if ($cmd.Signals -eq $null) {{ continue }}
    $sig = $cmd.Signals
    $f = $sig['Frequency']; if ($f -eq $null) {{ $f = $sig['Freq'] }}
    $zr = $sig['Zreal']; if ($zr -eq $null) {{ $zr = $sig["Z'"] }}
    $zi = $sig['Zimaginary']; $negZi = $false
    if ($zi -eq $null) {{ $zi = $sig["-Z''"]; if ($zi -ne $null) {{ $negZi = $true }} }}
    if ($zi -eq $null) {{ $zi = $sig["Z''"] }}
    if ($f -ne $null -and $zr -ne $null -and $zi -ne $null) {{
      $n = [Math]::Min($f.Count, [Math]::Min($zr.Count, $zi.Count))
      for ($k = 0; $k -lt $n; $k++) {{
        $imVal = if ($negZi) {{ -[double]$zi[$k] }} else {{ [double]$zi[$k] }}
        [Console]::WriteLine(('{{"kind":"eis","t":' + ($k * 0.2) + ',"f":' + $f[$k] + ',"zr":' + $zr[$k] + ',"zi":' + $imVal + '}}'))
      }}
      continue
    }}
    $t = $sig['Time']; $e = $sig['E']; if ($e -eq $null) {{ $e = $sig['Potential'] }}
    $i = $sig['I']; if ($i -eq $null) {{ $i = $sig['Current'] }}
    if ($t -ne $null -and $e -ne $null -and $i -ne $null) {{
      $n = [Math]::Min($t.Count, [Math]::Min($e.Count, $i.Count))
      for ($k = 0; $k -lt $n; $k++) {{
        [Console]::WriteLine(('{{"kind":"cv","t":' + $t[$k] + ',"e":' + $e[$k] + ',"i":' + $i[$k] + '}}'))
      }}
    }}
  }}
}} finally {{
  $inst.Disconnect()
}}
"#
    );

    let child_res = Command::new(&ps_exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();

    let mut child = match child_res {
        Ok(c) => c,
        Err(e) => {
            let st = {
                let mut g = lock_unpoisoned(&inner);
                g.running = false;
                g.last_error = Some(format!("instErr.WORKER_SPAWN_FAILED|{e}"));
                g.stop_flag = None;
                snapshot_status(&g)
            };
            on_progress(LiveStreamUpdate {
                status: st,
                dataset: None,
            });
            return;
        }
    };

    let is_eis_cfg = cfg.technique.eq_ignore_ascii_case("EIS");
    let mut ds = ElectrochemDataset::new(ds_id.clone(), "Autolab_SDK_Live.nox");
    ds.metadata.instrument = "Metrohm Autolab (SDK Bridge)".to_string();
    ds.metadata.source_format = "autolab_sdk_live".to_string();
    ds.metadata.technique = if is_eis_cfg {
        Technique::PEIS
    } else {
        Technique::CV
    };
    workspace.upsert_by_id(ds);

    let mut cv_t = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
    let mut cv_e = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
    let mut cv_i = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
    let mut eis_t = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
    let mut eis_f = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
    let mut eis_zr = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
    let mut eis_zi = Vec::with_capacity(STREAM_FLUSH_BATCH_SIZE);
    let mut total_pts = 0usize;
    let mut last_flush = Instant::now();

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if stop_flag.load(Ordering::Relaxed) {
                let _ = child.kill();
                break;
            }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                let kind = v.get("kind").and_then(|x| x.as_str()).unwrap_or("cv");
                if kind == "eis" {
                    if let (Some(t), Some(f), Some(zr), Some(zi)) = (
                        v.get("t").and_then(|x| x.as_f64()),
                        v.get("f").and_then(|x| x.as_f64()),
                        v.get("zr").and_then(|x| x.as_f64()),
                        v.get("zi").and_then(|x| x.as_f64()),
                    ) {
                        eis_t.push(t);
                        eis_f.push(f);
                        eis_zr.push(zr);
                        eis_zi.push(zi);
                        total_pts += 1;
                    }
                } else if let (Some(t), Some(e), Some(i)) = (
                    v.get("t").and_then(|x| x.as_f64()),
                    v.get("e").and_then(|x| x.as_f64()),
                    v.get("i").and_then(|x| x.as_f64()),
                ) {
                    cv_t.push(t);
                    cv_e.push(e);
                    cv_i.push(i);
                    total_pts += 1;
                }

                let pending = cv_t.len() + eis_t.len();
                if pending >= STREAM_FLUSH_BATCH_SIZE
                    || (pending > 0 && last_flush.elapsed() >= STREAM_FLUSH_INTERVAL)
                {
                    let mut summary = None;
                    if !cv_t.is_empty() {
                        summary = workspace.append_live_cv_batch(&ds_id, &cv_t, &cv_e, &cv_i);
                        cv_t.clear();
                        cv_e.clear();
                        cv_i.clear();
                    }
                    if !eis_t.is_empty() {
                        summary = workspace.append_live_eis_batch(
                            &ds_id, &eis_t, &eis_f, &eis_zr, &eis_zi,
                        );
                        eis_t.clear();
                        eis_f.clear();
                        eis_zr.clear();
                        eis_zi.clear();
                    }
                    last_flush = Instant::now();
                    let st = update_stream_progress(&inner, total_pts, 50.0);
                    on_progress(LiveStreamUpdate {
                        status: st,
                        dataset: summary,
                    });
                }
            }
        }
    }

    // Flush remaining buffered points in-place
    if !cv_t.is_empty() {
        let _ = workspace.append_live_cv_batch(&ds_id, &cv_t, &cv_e, &cv_i);
    }
    if !eis_t.is_empty() {
        let _ = workspace.append_live_eis_batch(&ds_id, &eis_t, &eis_f, &eis_zr, &eis_zi);
    }

    let output = child.wait_with_output();
    let err_msg = match output {
        Ok(o) if !o.status.success() => {
            let s = String::from_utf8_lossy(&o.stderr).trim().to_string();
            if s.is_empty() {
                Some("instErr.WORKER_EXIT_ERROR".to_string())
            } else {
                Some(format!("instErr.WORKER_EXIT_ERROR|{s}"))
            }
        }
        Err(e) => Some(format!("instErr.WORKER_EXIT_ERROR|{e}")),
        _ => None,
    };

    let final_summary = workspace.finalize_live_dataset(&ds_id);

    let final_st = {
        let mut g = lock_unpoisoned(&inner);
        g.running = false;
        g.points_streamed = total_pts;
        g.progress_pct = if err_msg.is_none() { 100.0 } else { g.progress_pct };
        g.last_error = err_msg;
        g.stop_flag = None;
        snapshot_status(&g)
    };
    on_progress(LiveStreamUpdate {
        status: final_st,
        dataset: final_summary,
    });
}
