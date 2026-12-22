use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
#[cfg(target_os = "windows")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::analysis::eis::parse_circuit;
use crate::ir::{DatasetSummary, ElectrochemDataset, ParamSource, Technique};
use crate::WorkspaceState;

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
    pub usb_release_notice_required: bool,
    /// `"windows_sdk"` | `"offline_and_watch"`
    pub fallback_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveMeasurementConfig {
    /// `"CV"` | `"EIS"`
    pub technique: String,
    pub nox_procedure_path: Option<String>,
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
    active_dataset_id: Option<String>,
    points_streamed: usize,
    progress_pct: f64,
    last_error: Option<String>,
    stop_flag: Option<Arc<AtomicBool>>,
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
            InstrumentBridgeStatus {
                platform,
                sdk_supported_platform: true,
                sdk_available: available,
                detected_sdk_path: detected.map(|p| p.to_string_lossy().to_string()),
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
            let _ = custom_path;
            InstrumentBridgeStatus {
                platform,
                sdk_supported_platform: false,
                sdk_available: false,
                detected_sdk_path: None,
                usb_release_notice_required: false,
                fallback_mode: "offline_and_watch".to_string(),
            }
        }
    }

    pub fn status(&self) -> InstrumentSessionStatus {
        let g = self.inner.lock().unwrap();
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

    pub fn connect(
        &self,
        mode: ConnectionMode,
        custom_sdk_path: Option<&str>,
    ) -> Result<InstrumentSessionStatus, String> {
        self.stop_measurement();

        match mode {
            ConnectionMode::MockSimulator => {
                let mut g = self.inner.lock().unwrap();
                g.connected = true;
                g.running = false;
                g.mode = Some(ConnectionMode::MockSimulator);
                g.sdk_path = None;
                g.last_error = None;
                g.points_streamed = 0;
                g.progress_pct = 0.0;
                Ok(InstrumentSessionStatus {
                    connected: true,
                    running: false,
                    mode: g.mode,
                    sdk_path: None,
                    active_dataset_id: g.active_dataset_id.clone(),
                    points_streamed: 0,
                    progress_pct: 0.0,
                    last_error: None,
                })
            }
            ConnectionMode::AutolabSdk => {
                let probe = Self::probe_sdk(custom_sdk_path);
                if !probe.sdk_supported_platform {
                    return Err("Autolab SDK bridge is only available on Windows; use Offline + Watch Folder or Mock Simulator on this platform.".to_string());
                }
                let Some(dll_path) = probe.detected_sdk_path else {
                    return Err("EcoChemie.Autolab.Sdk.dll not found. Install Metrohm Autolab SDK or specify its directory, or switch to Watch Folder / Mock Simulator.".to_string());
                };
                #[cfg(target_os = "windows")]
                {
                    verify_windows_sdk_dll(&dll_path)?;
                }
                let mut g = self.inner.lock().unwrap();
                g.connected = true;
                g.running = false;
                g.mode = Some(ConnectionMode::AutolabSdk);
                g.sdk_path = Some(dll_path);
                g.last_error = None;
                g.points_streamed = 0;
                g.progress_pct = 0.0;
                Ok(InstrumentSessionStatus {
                    connected: true,
                    running: false,
                    mode: g.mode,
                    sdk_path: g.sdk_path.clone(),
                    active_dataset_id: g.active_dataset_id.clone(),
                    points_streamed: 0,
                    progress_pct: 0.0,
                    last_error: None,
                })
            }
        }
    }

    pub fn disconnect(&self) -> InstrumentSessionStatus {
        self.stop_measurement();
        let mut g = self.inner.lock().unwrap();
        g.connected = false;
        g.running = false;
        g.mode = None;
        g.last_error = None;
        InstrumentSessionStatus {
            connected: false,
            running: false,
            mode: None,
            sdk_path: g.sdk_path.clone(),
            active_dataset_id: g.active_dataset_id.clone(),
            points_streamed: g.points_streamed,
            progress_pct: g.progress_pct,
            last_error: None,
        }
    }

    pub fn stop_measurement(&self) -> InstrumentSessionStatus {
        let mut g = self.inner.lock().unwrap();
        if let Some(flag) = g.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        g.running = false;
        InstrumentSessionStatus {
            connected: g.connected,
            running: false,
            mode: g.mode,
            sdk_path: g.sdk_path.clone(),
            active_dataset_id: g.active_dataset_id.clone(),
            points_streamed: g.points_streamed,
            progress_pct: g.progress_pct,
            last_error: g.last_error.clone(),
        }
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
        let (connected, mode, sdk_path) = {
            let g = self.inner.lock().unwrap();
            (g.connected, g.mode, g.sdk_path.clone())
        };
        if !connected {
            return Err("Connect to Autolab SDK or Mock Simulator before starting measurement.".to_string());
        }
        let Some(active_mode) = mode else {
            return Err("No active instrument connection mode.".to_string());
        };

        let stop_flag = Arc::new(AtomicBool::new(false));
        let ds_id = format!(
            "live_{}_{}",
            config.technique.to_lowercase(),
            chrono::Utc::now().timestamp()
        );
        {
            let mut g = self.inner.lock().unwrap();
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
                    thread::spawn(move || {
                        run_windows_sdk_worker(
                            ds_id,
                            dll,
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
                    let _ = (sdk_path, workspace, on_progress);
                    let mut g = inner_ref.lock().unwrap();
                    g.running = false;
                    g.last_error = Some("Autolab SDK requires Windows.".to_string());
                }
            }
        }

        Ok(self.status())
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
    let is_eis = cfg.technique.eq_ignore_ascii_case("EIS") || cfg.technique.eq_ignore_ascii_case("PEIS");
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

        let circuit = parse_circuit("R0-p(Q1,R1-W1)").unwrap();
        let params = [9.2, 3.8e-5, 0.89, 46.0, 14.0];
        let total = 48usize;
        let log_hi = cfg.f_start_hz.max(1e-2).log10();
        let log_lo = cfg.f_end_hz.max(1e-3).log10();
        let mut freq = Vec::with_capacity(total);
        let mut zr = Vec::with_capacity(total);
        let mut zi = Vec::with_capacity(total);

        for k in 0..total {
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let frac = k as f64 / (total - 1).max(1) as f64;
            let f = 10f64.powf(log_hi + frac * (log_lo - log_hi));
            let z = circuit.eval_impedance(2.0 * PI * f, &params);
            ds.time_s.push(k as f64 * 0.2);
            freq.push(f);
            zr.push(z.re);
            zi.push(z.im);
            ds.freq_hz = Some(freq.clone());
            ds.z_re_ohm = Some(zr.clone());
            ds.z_im_ohm = Some(zi.clone());
            ds.segments.clear();
            ds.ensure_segments();

            let summary = workspace.upsert_by_id(ds.clone());
            let st = update_stream_progress(&inner, k + 1, ((k + 1) as f64 / total as f64) * 100.0);
            on_progress(LiveStreamUpdate {
                status: st,
                dataset: Some(summary),
            });
            thread::sleep(Duration::from_millis(65));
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

        let n_half = 60usize;
        let total = (cycles as usize) * 2 * n_half;
        let dt = ((v_max - v_min) / n_half as f64) / sr;
        let mut t = 0.0;
        let mut emitted = 0usize;

        for cyc in 0..cycles {
            let cyc_factor = 1.0 - 0.03 * (cyc as f64);
            for dir in 0..2 {
                for k in 0..n_half {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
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
                        0.012 * sr + 0.008 * cyc_factor * (-((v - (mid + 0.08 * span)) / (0.10 * span)).powi(2)).exp() * sr.sqrt()
                    } else {
                        -(0.012 * sr + 0.008 * cyc_factor * (-((v - (mid - 0.08 * span)) / (0.10 * span)).powi(2)).exp() * sr.sqrt())
                    };
                    ds.time_s.push(t);
                    ds.e_we_v.push(v);
                    ds.current_a.push(i_a);
                    t += dt;
                    emitted += 1;

                    // Emit live UI frame every 4 points for smooth 60 FPS streaming
                    if emitted % 4 == 0 || emitted == total {
                        ds.segments.clear();
                        ds.ensure_segments();
                        let summary = workspace.upsert_by_id(ds.clone());
                        let st = update_stream_progress(
                            &inner,
                            emitted,
                            (emitted as f64 / total as f64) * 100.0,
                        );
                        on_progress(LiveStreamUpdate {
                            status: st,
                            dataset: Some(summary),
                        });
                        thread::sleep(Duration::from_millis(55));
                    }
                }
            }
        }
    }

    let final_st = {
        let mut g = inner.lock().unwrap();
        g.running = false;
        g.stop_flag = None;
        InstrumentSessionStatus {
            connected: g.connected,
            running: false,
            mode: g.mode,
            sdk_path: g.sdk_path.clone(),
            active_dataset_id: g.active_dataset_id.clone(),
            points_streamed: g.points_streamed,
            progress_pct: g.progress_pct,
            last_error: g.last_error.clone(),
        }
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
    let mut g = inner.lock().unwrap();
    g.points_streamed = points;
    g.progress_pct = pct.clamp(0.0, 100.0);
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

#[cfg(target_os = "windows")]
fn verify_windows_sdk_dll(dll_path: &str) -> Result<(), String> {
    use std::process::Command;
    let escaped = dll_path.replace('\'', "''");
    let script = format!(
        "Add-Type -Path '{escaped}'; [Console]::WriteLine('AUTOLAB_SDK_OK')"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("Failed to invoke PowerShell SDK worker: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(format!(
            "Failed loading EcoChemie.Autolab.Sdk.dll (ensure NOVA is closed to release USB): {stderr}"
        ))
    }
}

#[cfg(target_os = "windows")]
fn run_windows_sdk_worker<F>(
    ds_id: String,
    dll_path: String,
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

    let dll_esc = dll_path.replace('\'', "''");
    let nox_esc = cfg
        .nox_procedure_path
        .clone()
        .unwrap_or_default()
        .replace('\'', "''");

    // Isolated .NET child process calling EcoChemie.Autolab.Sdk.dll
    // Loads the user's .nox procedure, runs Measure(), and streams JSON rows over stdout.
    let ps_script = format!(
        r#"
$ErrorActionPreference = 'Stop'
Add-Type -Path '{dll_esc}'
$inst = New-Object EcoChemie.Autolab.Sdk.Instrument
$sdkDir = Split-Path -Parent '{dll_esc}'
$inst.HardwareSetupFile = Join-Path $sdkDir 'HardwareSetup.xml'
$inst.Connect()
try {{
  if ('{nox_esc}' -ne '') {{
    $proc = $inst.LoadProcedure('{nox_esc}')
    $proc.Measure()
    while ($proc.IsMeasuring) {{ Start-Sleep -Milliseconds 150 }}
    foreach ($cmd in $proc.Commands) {{
      if ($cmd.Signals -ne $null) {{
        $t = $cmd.Signals['Time']; $e = $cmd.Signals['E']; $i = $cmd.Signals['I']
        if ($t -ne $null -and $e -ne $null -and $i -ne $null) {{
          $n = [Math]::Min($t.Count, [Math]::Min($e.Count, $i.Count))
          for ($k = 0; $k -lt $n; $k++) {{
            [Console]::WriteLine(('{{"t":' + $t[$k] + ',"e":' + $e[$k] + ',"i":' + $i[$k] + '}}'))
          }}
        }}
      }}
    }}
  }} else {{
    [Console]::Error.WriteLine('Please specify a .nox procedure file exported from NOVA for Autolab SDK acquisition.')
    exit 2
  }}
}} finally {{
  $inst.Disconnect()
}}
"#
    );

    let child_res = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();

    let mut child = match child_res {
        Ok(c) => c,
        Err(e) => {
            let mut g = inner.lock().unwrap();
            g.running = false;
            g.last_error = Some(format!("Failed spawning Autolab SDK worker: {e}"));
            return;
        }
    };

    let mut ds = ElectrochemDataset::new(ds_id, "Autolab_SDK_Live.nox");
    ds.metadata.instrument = "Metrohm Autolab (SDK Bridge)".to_string();
    ds.metadata.source_format = "autolab_sdk_live".to_string();
    ds.metadata.technique = if cfg.technique.eq_ignore_ascii_case("EIS") {
        Technique::PEIS
    } else {
        Technique::CV
    };

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if stop_flag.load(Ordering::Relaxed) {
                let _ = child.kill();
                break;
            }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                if let (Some(t), Some(e), Some(i)) = (
                    v.get("t").and_then(|x| x.as_f64()),
                    v.get("e").and_then(|x| x.as_f64()),
                    v.get("i").and_then(|x| x.as_f64()),
                ) {
                    ds.time_s.push(t);
                    ds.e_we_v.push(e);
                    ds.current_a.push(i);
                    if ds.time_s.len() % 5 == 0 {
                        ds.segments.clear();
                        ds.ensure_segments();
                        let summary = workspace.upsert_by_id(ds.clone());
                        let st = update_stream_progress(&inner, ds.time_s.len(), 50.0);
                        on_progress(LiveStreamUpdate {
                            status: st,
                            dataset: Some(summary),
                        });
                    }
                }
            }
        }
    }

    let output = child.wait_with_output();
    let err_msg = match output {
        Ok(o) if !o.status.success() => {
            let s = String::from_utf8_lossy(&o.stderr).trim().to_string();
            if s.is_empty() {
                Some("Autolab SDK worker exited with an error.".to_string())
            } else {
                Some(s)
            }
        }
        Err(e) => Some(e.to_string()),
        _ => None,
    };

    let final_summary = if !ds.time_s.is_empty() {
        ds.segments.clear();
        ds.ensure_segments();
        crate::ingest::biologic::infer_missing_params_from_signals(&mut ds);
        Some(workspace.upsert_by_id(ds))
    } else {
        None
    };

    let final_st = {
        let mut g = inner.lock().unwrap();
        g.running = false;
        g.progress_pct = if err_msg.is_none() { 100.0 } else { g.progress_pct };
        g.last_error = err_msg;
        g.stop_flag = None;
        InstrumentSessionStatus {
            connected: g.connected,
            running: false,
            mode: g.mode,
            sdk_path: g.sdk_path.clone(),
            active_dataset_id: g.active_dataset_id.clone(),
            points_streamed: g.points_streamed,
            progress_pct: g.progress_pct,
            last_error: g.last_error.clone(),
        }
    };
    on_progress(LiveStreamUpdate {
        status: final_st,
        dataset: final_summary,
    });
}
