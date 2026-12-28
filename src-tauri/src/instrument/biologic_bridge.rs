use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::analysis::eis::parse_circuit;
use crate::export::atomic_write;
use crate::instrument::hal::{
    ChannelCapabilities, DeviceCapabilities, ExperimentSequence, ExperimentStep, InstrumentState,
};
use crate::ir::{DatasetSummary, ElectrochemDataset, ParamSource, Technique};
use crate::WorkspaceState;

const VIRTUAL_BATCH_SIZE: usize = 25;
const VIRTUAL_FLUSH_INTERVAL: Duration = Duration::from_millis(120);

/// Environment discovery report for BioLogic direct-control backends (zero proprietary DLLs bundled).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BioLogicProbeResult {
    pub platform: String,
    pub olecom_supported_platform: bool,
    pub olecom_available: bool,
    pub detected_eclab_exe: Option<String>,
    #[serde(default)]
    pub olecom_registered_64bit: bool,
    #[serde(default)]
    pub olecom_registered_32bit: bool,
    #[serde(default)]
    pub olecom_registered: bool,
    #[serde(default)]
    pub olecom_clsid: Option<String>,
    #[serde(default)]
    pub olecom_registered_server_path: Option<String>,
    #[serde(default)]
    pub eclab_process_running: bool,
    #[serde(default)]
    pub olecom_preflight_detail: Option<String>,
    pub eclib_supported_platform: bool,
    pub eclib_available: bool,
    pub detected_eclib_dll: Option<String>,
}

/// Result returned by the one-click one-time UAC OLE-COM registration/unregistration wizard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OleComRegistrationResult {
    pub ok: bool,
    pub cancelled_by_user: bool,
    /// `"register"` or `"unregister"`.
    pub action: String,
    pub target_path: String,
    pub message_code: String,
    pub detail: Option<String>,
    pub probe: BioLogicProbeResult,
}

#[derive(Debug, Default, Deserialize)]
struct OleComPreflightSnapshot {
    #[serde(default)]
    registered_64bit: bool,
    #[serde(default)]
    registered_32bit: bool,
    #[serde(default)]
    clsid: Option<String>,
    #[serde(default)]
    server_path: Option<String>,
    #[serde(default)]
    process_running: bool,
    #[serde(default)]
    detail: Option<String>,
}

#[cfg(target_os = "windows")]
fn check_olecom_preflight_windows() -> OleComPreflightSnapshot {
    use std::process::Command;
    // Inspect BOTH 64-bit and 32-bit (WOW6432Node) Registry views for EClabCOM.EClabExe
    // across HKLM and HKCU, plus whether EClab.exe is currently running interactively.
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
$progId = 'EClabCOM.EClabExe'
$reg64 = $false
$reg32 = $false
$foundClsid = $null
$serverPath = $null

function Check-View([Microsoft.Win32.RegistryHive]$hive, [Microsoft.Win32.RegistryView]$view) {
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
    if ($null -eq $base) { return $null }
    try {
        $pk = $base.OpenSubKey("SOFTWARE\Classes\$progId\CLSID")
        $clsid = $null
        if ($null -ne $pk) {
            $clsid = [string]$pk.GetValue('')
            $pk.Close()
        }
        $srv = $null
        if (-not [string]::IsNullOrWhiteSpace($clsid)) {
            $sk = $base.OpenSubKey("SOFTWARE\Classes\CLSID\$clsid\LocalServer32")
            if ($null -ne $sk) {
                $srv = [string]$sk.GetValue('')
                $sk.Close()
            }
        }
        if (-not [string]::IsNullOrWhiteSpace($clsid) -or -not [string]::IsNullOrWhiteSpace($srv)) {
            return @{ found = $true; clsid = $clsid; server = $srv }
        }
        return $null
    } finally {
        $base.Close()
    }
}

foreach ($h in @([Microsoft.Win32.RegistryHive]::LocalMachine, [Microsoft.Win32.RegistryHive]::CurrentUser)) {
    $r64 = Check-View $h ([Microsoft.Win32.RegistryView]::Registry64)
    if ($null -ne $r64) {
        $reg64 = $true
        if (-not $foundClsid -and $r64.clsid) { $foundClsid = $r64.clsid }
        if (-not $serverPath -and $r64.server) { $serverPath = $r64.server }
    }
    $r32 = Check-View $h ([Microsoft.Win32.RegistryView]::Registry32)
    if ($null -ne $r32) {
        $reg32 = $true
        if (-not $foundClsid -and $r32.clsid) { $foundClsid = $r32.clsid }
        if (-not $serverPath -and $r32.server) { $serverPath = $r32.server }
    }
}

# Fallback: if CLSID was in one view and LocalServer32 in the opposite view
if ($foundClsid -and -not $serverPath) {
    foreach ($h in @([Microsoft.Win32.RegistryHive]::LocalMachine, [Microsoft.Win32.RegistryHive]::CurrentUser)) {
        foreach ($v in @([Microsoft.Win32.RegistryView]::Registry64, [Microsoft.Win32.RegistryView]::Registry32)) {
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($h, $v)
            try {
                $sk = $base.OpenSubKey("SOFTWARE\Classes\CLSID\$foundClsid\LocalServer32")
                if ($null -ne $sk) {
                    $sv = [string]$sk.GetValue('')
                    $sk.Close()
                    if (-not [string]::IsNullOrWhiteSpace($sv)) {
                        $serverPath = $sv
                        break
                    }
                }
            } finally {
                $base.Close()
            }
        }
        if ($serverPath) { break }
    }
}

$procs = Get-Process -Name 'EClab' -ErrorAction SilentlyContinue
$running = ($null -ne $procs)
$detail = "64bit=$reg64;32bit=$reg32;running=$running"
if ($running) {
    $sids = @($procs | ForEach-Object { $_.SessionId }) -join ','
    $detail = "$detail;sessionIds=$sids"
}

$out = @{
    registered_64bit = $reg64
    registered_32bit = $reg32
    clsid = $foundClsid
    server_path = $serverPath
    process_running = $running
    detail = $detail
}
Write-Output ($out | ConvertTo-Json -Compress)
"#;
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output();
    match output {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let last_line = stdout
                .lines()
                .rev()
                .find(|l| l.trim_start().starts_with('{'))
                .unwrap_or("");
            serde_json::from_str::<OleComPreflightSnapshot>(last_line).unwrap_or_else(|e| {
                OleComPreflightSnapshot {
                    detail: Some(format!("preflight JSON parse error: {e}")),
                    ..Default::default()
                }
            })
        }
        Ok(out) => OleComPreflightSnapshot {
            detail: Some(format!(
                "preflight exit={:?}: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            ..Default::default()
        },
        Err(e) => OleComPreflightSnapshot {
            detail: Some(format!("preflight spawn error: {e}")),
            ..Default::default()
        },
    }
}

#[cfg(not(target_os = "windows"))]
fn check_olecom_preflight_windows() -> OleComPreflightSnapshot {
    OleComPreflightSnapshot {
        detail: Some("Windows only".to_string()),
        ..Default::default()
    }
}

/// Extract clean executable path from a COM `LocalServer32` command line
/// (strips surrounding quotes and trailing `/Automation` or `/Embedding` flags).
pub fn extract_server_exe_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path_str = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("").trim()
    } else if let Some(idx) = trimmed.to_ascii_lowercase().find(".exe") {
        trimmed[..idx + 4].trim()
    } else {
        trimmed.split_whitespace().next().unwrap_or("").trim()
    };
    if path_str.is_empty() {
        None
    } else {
        Some(path_str.to_string())
    }
}

/// Strictly validate that a user-provided or detected path points to an existing regular file
/// whose filename is exactly `EClab.exe` (case-insensitive), rejecting any other binary or
/// control characters to prevent arbitrary elevated execution or injection.
pub fn validate_eclab_exe_path(raw_path: &str) -> std::result::Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("instErr.OLECOM_INVALID_EXE_PATH|empty path".to_string());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("instErr.OLECOM_INVALID_EXE_PATH|control characters rejected".to_string());
    }
    let path = PathBuf::from(trimmed);
    let meta = fs::metadata(&path)
        .map_err(|_| format!("instErr.OLECOM_INVALID_EXE_PATH|file not found: {trimmed}"))?;
    if !meta.is_file() {
        return Err(format!(
            "instErr.OLECOM_INVALID_EXE_PATH|path is not a regular file: {trimmed}"
        ));
    }
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if !fname.eq_ignore_ascii_case("eclab.exe") {
        return Err(format!(
            "instErr.OLECOM_INVALID_EXE_PATH|filename must be EClab.exe, got '{fname}'"
        ));
    }
    Ok(fs::canonicalize(&path).unwrap_or(path))
}

/// Detect local BioLogic EC-Lab (OLECOM) and BYO-DLL `EClib64.dll` installations at runtime,
/// including Windows 64-bit / 32-bit (`WOW6432Node`) Registry pre-flight and running process check.
/// On non-Windows platforms (macOS / iOS / Linux), gracefully reports unavailable with zero errors.
pub fn probe_biologic_environment(
    custom_eclab_path: Option<&str>,
    custom_eclib_path: Option<&str>,
) -> BioLogicProbeResult {
    let platform = std::env::consts::OS.to_string();
    let is_windows = cfg!(target_os = "windows");
    let preflight = check_olecom_preflight_windows();
    let reg_exe_candidate = preflight
        .server_path
        .as_deref()
        .and_then(extract_server_exe_path);

    let mut eclab_candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = custom_eclab_path.filter(|s| !s.trim().is_empty()) {
        let pb = PathBuf::from(p.trim());
        eclab_candidates.push(pb.clone());
        eclab_candidates.push(pb.join("EClab.exe"));
    }
    if let Some(ref reg_exe) = reg_exe_candidate {
        eclab_candidates.push(PathBuf::from(reg_exe));
    }
    if is_windows {
        eclab_candidates.push(PathBuf::from(r"C:\EC-Lab\EClab.exe"));
        eclab_candidates.push(PathBuf::from(r"C:\Program Files (x86)\EC-Lab\EClab.exe"));
        eclab_candidates.push(PathBuf::from(r"C:\Program Files\BioLogic\EC-Lab\EClab.exe"));
        eclab_candidates.push(PathBuf::from(
            r"C:\Program Files (x86)\BioLogic\EC-Lab\EClab.exe",
        ));
    }
    let eclab_checked: Vec<String> = eclab_candidates
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    let detected_eclab_exe = eclab_candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string());

    let mut eclib_candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = custom_eclib_path.filter(|s| !s.trim().is_empty()) {
        let pb = PathBuf::from(p.trim());
        eclib_candidates.push(pb.clone());
        eclib_candidates.push(pb.join("EClib64.dll"));
    }
    if is_windows {
        eclib_candidates.push(PathBuf::from(
            r"C:\EC-Lab Development Package\EC-Lab Development Package\EClib64.dll",
        ));
        eclib_candidates.push(PathBuf::from(
            r"C:\Program Files\BioLogic\EClib\EClib64.dll",
        ));
        eclib_candidates.push(PathBuf::from(
            r"C:\Program Files (x86)\EC-Lab Development Package\EClib64.dll",
        ));
    }
    let eclib_checked: Vec<String> = eclib_candidates
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    let detected_eclib_dll = eclib_candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string());

    let olecom_registered = is_windows && (preflight.registered_64bit || preflight.registered_32bit);
    let res = BioLogicProbeResult {
        platform,
        olecom_supported_platform: is_windows,
        olecom_available: is_windows && (olecom_registered || detected_eclab_exe.is_some()),
        detected_eclab_exe,
        olecom_registered_64bit: is_windows && preflight.registered_64bit,
        olecom_registered_32bit: is_windows && preflight.registered_32bit,
        olecom_registered,
        olecom_clsid: preflight.clsid,
        olecom_registered_server_path: reg_exe_candidate.or(preflight.server_path),
        eclab_process_running: is_windows && preflight.process_running,
        olecom_preflight_detail: preflight.detail,
        eclib_supported_platform: is_windows,
        eclib_available: is_windows && detected_eclib_dll.is_some(),
        detected_eclib_dll,
    };
    crate::logger::log_debug(
        crate::logger::LogCategory::Instrument,
        None,
        format!(
            "BioLogic probe (os={}): olecom_reg={} (64={},32={}), eclab_running={}, eclib={}",
            res.platform,
            res.olecom_registered,
            res.olecom_registered_64bit,
            res.olecom_registered_32bit,
            res.eclab_process_running,
            res.eclib_available
        ),
        Some(format!(
            "eclab_candidates=[{}]\neclib_candidates=[{}]\ndetected_eclab={:?}\nclsid={:?}\nserver_path={:?}\npreflight={:?}\ndetected_eclib={:?}",
            eclab_checked.join(", "),
            eclib_checked.join(", "),
            res.detected_eclab_exe,
            res.olecom_clsid,
            res.olecom_registered_server_path,
            res.olecom_preflight_detail,
            res.detected_eclib_dll
        )),
    );
    res
}

/// One-time UAC-elevated registration (`/regserver`) or unregistration (`/unregserver`)
/// for a strictly validated `EClab.exe` binary. Keeps the main application non-elevated so
/// OS file drag-and-drop continues working seamlessly.
pub fn register_biologic_olecom(
    eclab_exe_path: &str,
    unregister: bool,
) -> OleComRegistrationResult {
    let action = if unregister { "unregister" } else { "register" }.to_string();
    let validated = match validate_eclab_exe_path(eclab_exe_path) {
        Ok(p) => p,
        Err(err) => {
            crate::logger::log_warn(
                crate::logger::LogCategory::Instrument,
                None,
                format!("Rejected EC-Lab OLE-COM {action} request: {err}"),
                Some(format!("input={eclab_exe_path}")),
            );
            let detail = err.split_once('|').map(|(_, d)| d.to_string());
            return OleComRegistrationResult {
                ok: false,
                cancelled_by_user: false,
                action,
                target_path: eclab_exe_path.trim().to_string(),
                message_code: "instErr.OLECOM_INVALID_EXE_PATH".to_string(),
                detail,
                probe: probe_biologic_environment(None, None),
            };
        }
    };
    let target_str = validated.to_string_lossy().to_string();

    #[cfg(not(target_os = "windows"))]
    {
        crate::logger::log_info(
            crate::logger::LogCategory::Instrument,
            None,
            format!("EC-Lab OLE-COM {action} requested on non-Windows host"),
            Some(format!("target={target_str}")),
        );
        OleComRegistrationResult {
            ok: false,
            cancelled_by_user: false,
            action,
            target_path: target_str.clone(),
            message_code: "instErr.OLECOM_WINDOWS_ONLY".to_string(),
            detail: Some("Windows only".to_string()),
            probe: probe_biologic_environment(Some(&target_str), None),
        }
    }

    #[cfg(target_os = "windows")]
    {
        use std::process::Command;
        let flag = if unregister {
            "/unregserver"
        } else {
            "/regserver"
        };
        let t0 = Instant::now();
        // Zero shell string interpolation: pass validated exe path and fixed flag via env vars.
        let script = r#"
$ErrorActionPreference = 'Stop'
$exe = $env:ECS_ECLAB_EXE
$arg = $env:ECS_ECLAB_ARG
try {
    $p = Start-Process -FilePath $exe -ArgumentList $arg -Verb RunAs -Wait -PassThru
    Write-Output ("EXIT_CODE=" + $p.ExitCode)
    exit 0
} catch [System.ComponentModel.Win32Exception] {
    if ($_.Exception.NativeErrorCode -eq 1223) {
        Write-Output 'UAC_CANCELLED'
        exit 1223
    }
    Write-Error $_.Exception.Message
    exit 2
} catch {
    $inner = $_.Exception.InnerException
    if ($inner -is [System.ComponentModel.Win32Exception] -and $inner.NativeErrorCode -eq 1223) {
        Write-Output 'UAC_CANCELLED'
        exit 1223
    }
    Write-Error $_.Exception.Message
    exit 2
}
"#;
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("ECS_ECLAB_EXE", &target_str)
            .env("ECS_ECLAB_ARG", flag)
            .output();
        let elapsed = t0.elapsed().as_secs_f64() * 1e3;

        match out {
            Err(e) => {
                crate::logger::log_error(
                    crate::logger::LogCategory::Instrument,
                    Some(elapsed),
                    format!("Failed to launch UAC helper for EC-Lab {flag}"),
                    Some(format!("target={target_str}; error={e}")),
                );
                OleComRegistrationResult {
                    ok: false,
                    cancelled_by_user: false,
                    action,
                    target_path: target_str.clone(),
                    message_code: "instErr.OLECOM_REGISTER_FAILED".to_string(),
                    detail: Some(e.to_string()),
                    probe: probe_biologic_environment(Some(&target_str), None),
                }
            }
            Ok(res) => {
                let stdout = String::from_utf8_lossy(&res.stdout).trim().to_string();
                let stderr = String::from_utf8_lossy(&res.stderr).trim().to_string();
                let code = res.status.code();
                if code == Some(1223) || stdout.contains("UAC_CANCELLED") {
                    crate::logger::log_warn(
                        crate::logger::LogCategory::Instrument,
                        Some(elapsed),
                        format!("User cancelled UAC elevation for EC-Lab {flag}"),
                        Some(format!("target={target_str}")),
                    );
                    return OleComRegistrationResult {
                        ok: false,
                        cancelled_by_user: true,
                        action,
                        target_path: target_str.clone(),
                        message_code: "instErr.OLECOM_UAC_CANCELLED".to_string(),
                        detail: None,
                        probe: probe_biologic_environment(Some(&target_str), None),
                    };
                }
                // Re-run Registry pre-flight immediately after /regserver or /unregserver finishes.
                let probe = probe_biologic_environment(Some(&target_str), None);
                let expected_ok = if unregister {
                    res.status.success() && !probe.olecom_registered
                } else {
                    res.status.success() && probe.olecom_registered
                };
                if expected_ok {
                    crate::logger::log_info(
                        crate::logger::LogCategory::Instrument,
                        Some(elapsed),
                        format!("EC-Lab OLE-COM {flag} succeeded"),
                        Some(format!(
                            "target={target_str}; 64bit={}; 32bit={}; clsid={:?}; {stdout}",
                            probe.olecom_registered_64bit,
                            probe.olecom_registered_32bit,
                            probe.olecom_clsid
                        )),
                    );
                    OleComRegistrationResult {
                        ok: true,
                        cancelled_by_user: false,
                        action,
                        target_path: target_str,
                        message_code: if unregister {
                            "instErr.OLECOM_UNREGISTER_OK".to_string()
                        } else {
                            "instErr.OLECOM_REGISTER_OK".to_string()
                        },
                        detail: None,
                        probe,
                    }
                } else {
                    let detail = format!(
                        "exit={code:?}; reg64={}; reg32={}; stdout={stdout}; stderr={stderr}",
                        probe.olecom_registered_64bit, probe.olecom_registered_32bit
                    );
                    crate::logger::log_error(
                        crate::logger::LogCategory::Instrument,
                        Some(elapsed),
                        format!("EC-Lab OLE-COM {flag} did not achieve expected Registry state"),
                        Some(format!("target={target_str}; {detail}")),
                    );
                    OleComRegistrationResult {
                        ok: false,
                        cancelled_by_user: false,
                        action,
                        target_path: target_str,
                        message_code: "instErr.OLECOM_REGISTER_FAILED".to_string(),
                        detail: Some(detail),
                        probe,
                    }
                }
            }
        }
    }
}

// =========================================================================
// Engine 1: BioLogic OLECOM (.mps Settings Generator + Isolated Windows COM Worker)
// =========================================================================

/// Generate a standards-compliant BioLogic EC-Lab `.mps` setting file from a HAL `ExperimentSequence`
/// (supports chained `OCV`, `CV`, `LSV`, `GCD`/`GCPL`, `PEIS`, `GEIS` with explicit physical units).
pub fn generate_biologic_mps(
    sequence: &ExperimentSequence,
    channel_id: u32,
    output_path: &Path,
) -> std::result::Result<String, String> {
    let mut lines = Vec::new();
    lines.push("EC-LAB SETTING FILE".to_string());
    lines.push(String::new());
    lines.push(format!("Number of linked techniques : {}", sequence.steps.len()));
    lines.push(format!("Filename : {}", output_path.display()));
    lines.push(format!("Channel : C{channel_id:02}"));
    lines.push(format!("Comments : Generated by ElectroChem Studio ({})", sequence.name));
    lines.push(format!("Acquisition started on : {}", Utc::now().to_rfc3339()));
    lines.push(String::new());

    for (idx, step) in sequence.steps.iter().enumerate() {
        let tech_num = idx + 1;
        lines.push(format!("Technique : {tech_num}"));
        match *step {
            ExperimentStep::Ocv {
                duration_s,
                sample_interval_s,
            } => {
                lines.push("Open Circuit Voltage".to_string());
                lines.push(format!("tR (s)\t{duration_s:.4}"));
                lines.push(format!("dtR (s)\t{sample_interval_s:.4}"));
            }
            ExperimentStep::Cv {
                e_start_v,
                e_vertex1_v,
                e_vertex2_v,
                e_end_v,
                scan_rate_v_s,
                cycles,
            } => {
                lines.push("Cyclic Voltammetry".to_string());
                lines.push(format!("Ei (V)\t{e_start_v:.6}"));
                lines.push(format!("E1 (V)\t{e_vertex1_v:.6}"));
                lines.push(format!("E2 (V)\t{e_vertex2_v:.6}"));
                lines.push(format!("Ef (V)\t{e_end_v:.6}"));
                lines.push(format!("dE/dt\t{:.6}", scan_rate_v_s * 1e3));
                lines.push("dE/dt unit\tmV/s".to_string());
                lines.push(format!("nc cycles\t{cycles}"));
            }
            ExperimentStep::Lsv {
                e_start_v,
                e_end_v,
                scan_rate_v_s,
            } => {
                lines.push("Linear Sweep Voltammetry".to_string());
                lines.push(format!("Ei (V)\t{e_start_v:.6}"));
                lines.push(format!("EL (V)\t{e_end_v:.6}"));
                lines.push(format!("dE/dt\t{:.6}", scan_rate_v_s * 1e3));
                lines.push("dE/dt unit\tmV/s".to_string());
            }
            ExperimentStep::Gcd {
                current_a,
                e_min_v,
                e_max_v,
                cycles,
                rest_s,
            } => {
                lines.push("Galvanostatic Cycling with Potential Limitation".to_string());
                lines.push(format!("Is\t{:.6}", current_a * 1e3));
                lines.push("unit Is\tmA".to_string());
                lines.push(format!("EM (V)\t{e_max_v:.6}"));
                lines.push(format!("EL (V)\t{e_min_v:.6}"));
                lines.push(format!("nc cycles\t{cycles}"));
                lines.push(format!("tR (s)\t{rest_s:.3}"));
            }
            ExperimentStep::Peis {
                dc_potential_v,
                amplitude_mv,
                f_start_hz,
                f_end_hz,
                points_per_decade,
            } => {
                lines.push("Potentio Electrochemical Impedance Spectroscopy".to_string());
                lines.push(format!("E (V)\t{dc_potential_v:.6}"));
                lines.push(format!("fi\t{f_start_hz:.6}"));
                lines.push("unit fi\tHz".to_string());
                lines.push(format!("ff\t{f_end_hz:.6}"));
                lines.push("unit ff\tHz".to_string());
                lines.push(format!("Nd\t{points_per_decade}"));
                lines.push(format!("Va (mV)\t{amplitude_mv:.4}"));
            }
            ExperimentStep::Geis {
                dc_current_a,
                amplitude_a,
                f_start_hz,
                f_end_hz,
                points_per_decade,
            } => {
                lines.push("Galvano Electrochemical Impedance Spectroscopy".to_string());
                lines.push(format!("Is\t{:.6}", dc_current_a * 1e3));
                lines.push("unit Is\tmA".to_string());
                lines.push(format!("Ia (mA)\t{:.6}", amplitude_a * 1e3));
                lines.push(format!("fi\t{f_start_hz:.6}"));
                lines.push("unit fi\tHz".to_string());
                lines.push(format!("ff\t{f_end_hz:.6}"));
                lines.push("unit ff\tHz".to_string());
                lines.push(format!("Nd\t{points_per_decade}"));
            }
        }
        lines.push(String::new());
    }

    let body = lines.join("\r\n");
    atomic_write(output_path, |tmp| {
        fs::write(tmp, body.as_bytes())?;
        Ok(())
    })
    .map_err(|e| format!("instErr.MPS_WRITE_FAILED|{e}"))?;
    Ok(output_path.to_string_lossy().to_string())
}

/// Discovered EC-Lab channel payload returned by real `EClabCOM.EClabExe` queries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OleComDiscoveredChannel {
    pub channel_index: u32,
    #[serde(default)]
    pub channel_serial: Option<String>,
    /// EC-Lab `MeasureStatus[0]`: 0=Stop, 1=Run, 2=Pause, 3=Sync, 4/5=Stop_rec, 6=Pause_rec.
    #[serde(default)]
    pub status_code: Option<i32>,
    /// EC-Lab `MeasureStatus[3]`: 0=EIS capable, 1=No EIS.
    #[serde(default)]
    pub eis_code: Option<i32>,
    /// EC-Lab `MeasureStatus[31]`: 0=Ok, 1=Disconnected.
    #[serde(default)]
    pub connection_code: Option<i32>,
}

/// Discovered EC-Lab device payload returned by real `EClabCOM.EClabExe` queries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OleComDiscoveredDevice {
    pub device_index: u32,
    #[serde(default)]
    pub device_type: Option<String>,
    #[serde(default)]
    pub device_serial: Option<String>,
    pub is_online: bool,
    #[serde(default)]
    pub channels: Vec<OleComDiscoveredChannel>,
}

/// Structured discovery response emitted by the Windows COM worker (zero fabricated fallbacks).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OleComDiscoveryPayload {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub devices: Vec<OleComDiscoveredDevice>,
}

/// Convert a real EC-Lab OLE-COM discovery payload into `DeviceCapabilities`.
/// Strictly preserves exact device/channel counts (e.g. 1 channel for SP-50e) and fails with
/// `instErr.OLECOM_NO_CHANNELS` if EC-Lab reports zero channels — NEVER fabricates channels.
pub fn build_olecom_capabilities_from_discovery(
    payload: &OleComDiscoveryPayload,
) -> std::result::Result<DeviceCapabilities, String> {
    if !payload.ok {
        let reason = payload
            .error
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("COM query failed");
        return Err(format!("instErr.OLECOM_UNAVAILABLE|{reason}"));
    }

    let device_count = payload.devices.len();
    let mut channels = Vec::new();
    let mut next_ui_id = 1u32;
    let mut models: Vec<String> = Vec::new();
    let mut serials: Vec<String> = Vec::new();

    for dev in &payload.devices {
        let model_label = dev
            .device_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        if let Some(ref m) = model_label {
            if !models.contains(m) {
                models.push(m.clone());
            }
        }
        if dev.is_online {
            if let Some(ref sn) = dev.device_serial {
                let s = sn.trim();
                if !s.is_empty() && s != "0" && !serials.contains(&s.to_string()) {
                    serials.push(s.to_string());
                }
            }
        }

        for ch in &dev.channels {
            let hw_ch_num = ch.channel_index + 1;
            let label = match (device_count > 1, model_label.as_deref()) {
                (true, Some(m)) => format!("D{} C{hw_ch_num:02} ({m})", dev.device_index),
                (true, None) => format!("D{} C{hw_ch_num:02}", dev.device_index),
                (false, Some(m)) => format!("C{hw_ch_num:02} ({m})"),
                (false, None) => format!("C{hw_ch_num:02}"),
            };

            let state = if !dev.is_online || ch.connection_code == Some(1) {
                InstrumentState::Disconnected
            } else {
                match ch.status_code {
                    Some(1) | Some(3) => InstrumentState::Running,
                    Some(2) | Some(6) => InstrumentState::Paused,
                    Some(0) | Some(4) | Some(5) | None => InstrumentState::Idle,
                    _ => InstrumentState::Idle,
                }
            };

            // MeasureStatus[3]: 0 = EIS, 1 = No EIS
            let has_eis = ch.eis_code != Some(1);

            channels.push(ChannelCapabilities {
                channel_id: next_ui_id,
                label,
                e_min_v: -10.0,
                e_max_v: 10.0,
                i_max_a: 1.0,
                has_eis,
                state,
                active_dataset_id: None,
                current_step_index: None,
                points_streamed: 0,
                progress_pct: 0.0,
                device_index: Some(dev.device_index),
                hardware_channel_index: Some(ch.channel_index),
                device_model: model_label.clone(),
                device_serial: dev.device_serial.clone().filter(|s| !s.trim().is_empty() && s != "0"),
                channel_serial: ch.channel_serial.clone().filter(|s| !s.trim().is_empty() && s != "0"),
                is_online: Some(dev.is_online && ch.connection_code != Some(1)),
            });
            next_ui_id += 1;
        }
    }

    if channels.is_empty() {
        return Err(
            "instErr.OLECOM_NO_CHANNELS|EC-Lab reported 0 devices/channels".to_string(),
        );
    }

    let model = if models.is_empty() {
        "BioLogic EC-Lab (OLE-COM)".to_string()
    } else {
        format!("{} (EC-Lab OLE-COM)", models.join(" + "))
    };
    let serial_number = if serials.is_empty() {
        None
    } else {
        Some(serials.join(", "))
    };

    Ok(DeviceCapabilities {
        driver_id: "biologic_olecom".to_string(),
        model,
        vendor: "BioLogic".to_string(),
        serial_number,
        channels,
        supports_sequence: true,
        supports_pause: false,
    })
}

/// Attach to the running interactive BioLogic EC-Lab 11.61 COM server (`EClabCOM.EClabExe`)
/// and query real devices, serial numbers, exact channel counts, and live status.
#[cfg(target_os = "windows")]
pub fn query_biologic_olecom_capabilities() -> std::result::Result<DeviceCapabilities, String> {
    use std::process::Command;
    let script = r#"
$ErrorActionPreference = 'Stop'
$progId = 'EClabCOM.EClabExe'
$srv = $null
try {
    $srv = [System.Runtime.InteropServices.Marshal]::GetActiveObject($progId)
} catch {
    try {
        $t = [System.Type]::GetTypeFromProgID($progId, $true)
        $srv = [System.Activator]::CreateInstance($t)
    } catch {
        @{ ok = $false; error = ('Attach EClabCOM.EClabExe failed: ' + $_.Exception.Message); devices = @() } | ConvertTo-Json -Compress -Depth 6
        exit 0
    }
}

try { $null = $srv.EnableMessagesWindows(0) } catch { }

function Normalize-IntArray($raw) {
    if ($null -eq $raw) { return @() }
    if ($raw -is [System.Array]) {
        $list = @()
        foreach ($item in $raw) {
            try { $list += [int]$item } catch { $list += 0 }
        }
        return ,$list
    }
    try { return ,@([int]$raw) } catch { return @() }
}

$devices = @()
$lastErr = $null
for ($devIdx = 0; $devIdx -lt 100; $devIdx++) {
    $devSn = 0
    $chRaw = $null
    $okCode = 0
    $called = $false
    try {
        $okCode = [int]$srv.GetDeviceSN($devIdx, [ref]$devSn, [ref]$chRaw)
        $called = $true
    } catch {
        try {
            $okCode = 0
            $srv.GetDeviceSN($devIdx, [ref]$devSn, [ref]$chRaw, [ref]$okCode)
            $called = $true
        } catch {
            try {
                $ret = $srv.GetDeviceSN($devIdx)
                if ($null -ne $ret -and $ret.Count -ge 3) {
                    $devSn = [int]$ret[0]
                    $chRaw = $ret[1]
                    $okCode = [int]$ret[2]
                    $called = $true
                } else {
                    $lastErr = $_.Exception.Message
                }
            } catch {
                $lastErr = $_.Exception.Message
            }
        }
    }
    if (-not $called) {
        if ($devices.Count -eq 0) {
            @{ ok = $false; error = ("GetDeviceSN invocation failed: " + $lastErr); devices = @() } | ConvertTo-Json -Compress -Depth 6
            exit 0
        }
        break
    }
    if ($okCode -ne 1) { break }

    $devType = $null
    try {
        $dt = ''
        $dtOk = [int]$srv.GetDeviceType($devIdx, [ref]$dt)
        if ($dtOk -eq 1 -and -not [string]::IsNullOrWhiteSpace($dt)) { $devType = $dt.Trim() }
    } catch {
        try {
            $dtRet = $srv.GetDeviceType($devIdx)
            if ($null -ne $dtRet -and $dtRet.Count -ge 1 -and $dtRet[0]) {
                $devType = ([string]$dtRet[0]).Trim()
            }
        } catch { }
    }

    $chSns = Normalize-IntArray $chRaw
    $isOnline = ($devSn -ne 0)
    $chList = @()
    for ($chIdx = 0; $chIdx -lt $chSns.Count; $chIdx++) {
        $stCode = $null
        $eisCode = $null
        $connCode = $null
        try {
            $ms = $srv.MeasureStatus($devIdx, $chIdx)
            if ($null -ne $ms -and $ms.Count -ge 32) {
                $allZero = $true
                foreach ($v in $ms) {
                    if ([double]$v -ne 0.0) { $allZero = $false; break }
                }
                if (-not $allZero) {
                    $stCode = [int]$ms[0]
                    $eisCode = [int]$ms[3]
                    $connCode = [int]$ms[31]
                }
            }
        } catch { }
        $chList += @{
            channel_index = $chIdx
            channel_serial = if ($chSns[$chIdx] -ne 0) { [string]$chSns[$chIdx] } else { $null }
            status_code = $stCode
            eis_code = $eisCode
            connection_code = $connCode
        }
    }

    $devices += @{
        device_index = $devIdx
        device_type = $devType
        device_serial = if ($devSn -ne 0) { [string]$devSn } else { $null }
        is_online = $isOnline
        channels = $chList
    }
}

@{ ok = $true; error = $null; devices = $devices } | ConvertTo-Json -Compress -Depth 6
"#;
    let t0 = Instant::now();
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| {
            crate::logger::log_error(
                crate::logger::LogCategory::Instrument,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                "BioLogic OLE-COM discovery PowerShell spawn failed".to_string(),
                Some(e.to_string()),
            );
            format!("instErr.WORKER_SPAWN_FAILED|{e}")
        })?;
    let elapsed = t0.elapsed().as_secs_f64() * 1e3;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        crate::logger::log_error(
            crate::logger::LogCategory::Instrument,
            Some(elapsed),
            "BioLogic OLE-COM discovery exited non-zero".to_string(),
            Some(format!("exit={:?}; stderr={stderr}", out.status.code())),
        );
        return Err(format!("instErr.OLECOM_UNAVAILABLE|{stderr}"));
    }
    let json_line = stdout
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with('{'))
        .unwrap_or("");
    let payload: OleComDiscoveryPayload = serde_json::from_str(json_line).map_err(|e| {
        crate::logger::log_error(
            crate::logger::LogCategory::Instrument,
            Some(elapsed),
            "BioLogic OLE-COM discovery returned invalid JSON".to_string(),
            Some(format!("err={e}; stdout={stdout}; stderr={stderr}")),
        );
        format!("instErr.OLECOM_UNAVAILABLE|invalid discovery payload: {e}")
    })?;
    let caps = build_olecom_capabilities_from_discovery(&payload).map_err(|e| {
        crate::logger::log_error(
            crate::logger::LogCategory::Instrument,
            Some(elapsed),
            format!("BioLogic OLE-COM discovery rejected: {e}"),
            Some(format!("devices={}; stderr={stderr}", payload.devices.len())),
        );
        e
    })?;
    crate::logger::log_info(
        crate::logger::LogCategory::Instrument,
        Some(elapsed),
        format!(
            "BioLogic OLE-COM discovered {} ({} real ch)",
            caps.model,
            caps.channels.len()
        ),
        None,
    );
    Ok(caps)
}

#[cfg(not(target_os = "windows"))]
pub fn query_biologic_olecom_capabilities() -> std::result::Result<DeviceCapabilities, String> {
    crate::logger::log_warn(
        crate::logger::LogCategory::Instrument,
        None,
        "BioLogic OLE-COM discovery rejected on non-Windows host".to_string(),
        None,
    );
    Err("instErr.OLECOM_WINDOWS_ONLY".to_string())
}

/// Dispatch an EC-Lab 11.61 OLE-COM command (`start` | `stop`) to a specific real
/// `(device_index, hardware_channel_index)` via `EClabCOM.EClabExe`.
/// Uses `SelectChannel -> LoadSettings -> SelectChannel -> RunChannel(dev, ch, outputMprPath)`
/// for `start`, and `StopChannel(dev, ch)` for `stop`. Paths are passed via env vars (zero injection).
#[cfg(target_os = "windows")]
pub fn dispatch_biologic_olecom_action(
    action: &str,
    device_index: u32,
    hardware_channel_index: u32,
    mps_path: Option<&Path>,
    output_mpr_path: Option<&Path>,
) -> std::result::Result<(), String> {
    use std::process::Command;
    let mps_str = mps_path
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let out_mpr_str = output_mpr_path
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let script = r#"
$ErrorActionPreference = 'Stop'
$action = $env:ECS_OLECOM_ACTION
$devIdx = [int]$env:ECS_OLECOM_DEV
$chIdx = [int]$env:ECS_OLECOM_CH
$mpsPath = $env:ECS_OLECOM_MPS
$outMpr = $env:ECS_OLECOM_OUT_MPR
$progId = 'EClabCOM.EClabExe'

try {
    $srv = [System.Runtime.InteropServices.Marshal]::GetActiveObject($progId)
} catch {
    try {
        $t = [System.Type]::GetTypeFromProgID($progId, $true)
        $srv = [System.Activator]::CreateInstance($t)
    } catch {
        Write-Error ('instErr.OLECOM_UNAVAILABLE|' + $_.Exception.Message)
        exit 2
    }
}

try { $null = $srv.EnableMessagesWindows(0) } catch { }

function Invoke-Checked($name, [scriptblock]$call) {
    $rc = & $call
    if ([int]$rc -ne 1) {
        Start-Sleep -Milliseconds 200
        $rc = & $call
    }
    if ([int]$rc -ne 1) {
        Write-Error ("instErr.OLECOM_UNAVAILABLE|$name returned code $rc (dev=$devIdx, ch=$chIdx)")
        exit 3
    }
}

switch ($action) {
    'start' {
        if ([string]::IsNullOrWhiteSpace($mpsPath) -or [string]::IsNullOrWhiteSpace($outMpr)) {
            Write-Error 'instErr.OLECOM_UNAVAILABLE|missing mpsPath or outputMprPath'
            exit 4
        }
        Invoke-Checked 'SelectChannel' { $srv.SelectChannel($devIdx, $chIdx) }
        Invoke-Checked 'LoadSettings' { $srv.LoadSettings($devIdx, $chIdx, $mpsPath) }
        Invoke-Checked 'SelectChannel' { $srv.SelectChannel($devIdx, $chIdx) }
        Invoke-Checked 'RunChannel' { $srv.RunChannel($devIdx, $chIdx, $outMpr) }
    }
    'stop' {
        Invoke-Checked 'StopChannel' { $srv.StopChannel($devIdx, $chIdx) }
    }
    default {
        Write-Error ("instErr.OLECOM_UNAVAILABLE|unsupported action: $action")
        exit 5
    }
}
"#;
    let t0 = Instant::now();
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("ECS_OLECOM_ACTION", action)
        .env("ECS_OLECOM_DEV", device_index.to_string())
        .env("ECS_OLECOM_CH", hardware_channel_index.to_string())
        .env("ECS_OLECOM_MPS", &mps_str)
        .env("ECS_OLECOM_OUT_MPR", &out_mpr_str)
        .output()
        .map_err(|e| {
            crate::logger::log_error(
                crate::logger::LogCategory::Instrument,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "BioLogic OLECOM PowerShell spawn failed (action={action}, dev={device_index}, ch={hardware_channel_index})"
                ),
                Some(format!("mps={mps_str}; out={out_mpr_str}; error={e}")),
            );
            format!("instErr.WORKER_SPAWN_FAILED|{e}")
        })?;
    let elapsed = t0.elapsed().as_secs_f64() * 1e3;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        crate::logger::log_error(
            crate::logger::LogCategory::Instrument,
            Some(elapsed),
            format!(
                "BioLogic OLECOM '{action}' failed on dev={device_index} ch={hardware_channel_index}"
            ),
            Some(format!(
                "mps={mps_str}; out={out_mpr_str}; exit={:?}; stderr={stderr}",
                out.status.code()
            )),
        );
        if let Some(idx) = stderr.find("instErr.") {
            return Err(stderr[idx..].lines().next().unwrap_or(&stderr).trim().to_string());
        }
        return Err(format!("instErr.OLECOM_UNAVAILABLE|{stderr}"));
    }
    crate::logger::log_info(
        crate::logger::LogCategory::Instrument,
        Some(elapsed),
        format!(
            "BioLogic OLECOM '{action}' dispatched to dev={device_index} ch={hardware_channel_index}"
        ),
        if mps_str.is_empty() && out_mpr_str.is_empty() {
            None
        } else {
            Some(format!("mps={mps_str}; out={out_mpr_str}"))
        },
    );
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn dispatch_biologic_olecom_action(
    action: &str,
    device_index: u32,
    hardware_channel_index: u32,
    mps_path: Option<&Path>,
    output_mpr_path: Option<&Path>,
) -> std::result::Result<(), String> {
    crate::logger::log_warn(
        crate::logger::LogCategory::Instrument,
        None,
        format!(
            "BioLogic OLECOM '{action}' rejected on non-Windows host (dev={device_index}, ch={hardware_channel_index})"
        ),
        Some(format!(
            "mps={:?}; out={:?}",
            mps_path.map(|p| p.display().to_string()),
            output_mpr_path.map(|p| p.display().to_string())
        )),
    );
    Err("instErr.OLECOM_WINDOWS_ONLY".to_string())
}

// =========================================================================
// Engine 2: BioLogic EClib64.dll (BYO-DLL via Windows-only `libloading`)
// Zero proprietary DLLs bundled; zero compile dependency on iOS / Linux / macOS.
// =========================================================================

#[cfg(target_os = "windows")]
pub mod eclib_ffi {
    use super::*;
    use libloading::{Library, Symbol};
    use std::ffi::CString;
    use std::os::raw::c_char;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct DeviceInfos {
        pub device_code: i32,
        pub ram_size: i32,
        pub cpu: i32,
        pub number_of_channels: i32,
        pub number_of_slots: i32,
        pub firmware_version: i32,
        pub firmware_date_yyyy: i32,
        pub firmware_date_mm: i32,
        pub firmware_date_dd: i32,
        pub htc_time_out: i32,
        pub number_of_channels_plugged: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct EccParams {
        pub len: i32,
        pub p_params: *mut std::ffi::c_void,
    }

    impl Default for EccParams {
        fn default() -> Self {
            Self {
                len: 0,
                p_params: std::ptr::null_mut(),
            }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct DataBuffer {
        pub data: [u32; 1000],
    }

    impl Default for DataBuffer {
        fn default() -> Self {
            Self { data: [0u32; 1000] }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct DataInfos {
        pub irq_skipped: i32,
        pub nb_rows: i32,
        pub nb_cols: i32,
        pub technique_index: i32,
        pub technique_id: i32,
        pub process_index: i32,
        pub loop_index: i32,
        pub start_time: f64,
        pub mux_pad: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct CurrentValues {
        pub state: i32,
        pub mem_filled: i32,
        pub time_base: f32,
        pub e_we: f32,
        pub e_we_min: f32,
        pub e_we_max: f32,
        pub e_ce: f32,
        pub e_ce_min: f32,
        pub e_ce_max: f32,
        pub r_comp: i32,
        pub i: f32,
        pub i_range: i32,
        pub elapsed_time: f32,
        pub q_o: f32,
        pub opt_err: i32,
        pub opt_pos: i32,
    }

    type FnBlConnect = unsafe extern "C" fn(*const c_char, u8, *mut i32, *mut DeviceInfos) -> i32;
    type FnBlGetChannelsPlugged = unsafe extern "C" fn(i32, *mut u8, u8) -> i32;
    type FnBlLoadTechnique =
        unsafe extern "C" fn(i32, u8, *const c_char, EccParams, bool, bool, bool) -> i32;
    type FnBlStartChannel = unsafe extern "C" fn(i32, u8) -> i32;
    type FnBlGetData =
        unsafe extern "C" fn(i32, u8, *mut DataBuffer, *mut DataInfos, *mut CurrentValues) -> i32;
    type FnBlStopChannel = unsafe extern "C" fn(i32, u8) -> i32;
    type FnBlDisconnect = unsafe extern "C" fn(i32) -> i32;

    pub struct EcLibSession {
        lib: Library,
        conn_id: i32,
    }

    impl EcLibSession {
        pub fn connect(dll_path: &Path, address: &str) -> std::result::Result<(Self, DeviceCapabilities), String> {
            if !dll_path.is_file() {
                return Err(format!("instErr.ECLIB_DLL_NOT_FOUND|{}", dll_path.display()));
            }
            let lib = unsafe { Library::new(dll_path) }
                .map_err(|e| format!("instErr.ECLIB_LOAD_FAILED|{e}"))?;
            let bl_connect: Symbol<'_, FnBlConnect> = unsafe { lib.get(b"BL_Connect\0") }
                .map_err(|e| format!("instErr.ECLIB_LOAD_FAILED|BL_Connect: {e}"))?;
            let bl_plugged: Symbol<'_, FnBlGetChannelsPlugged> =
                unsafe { lib.get(b"BL_GetChannelsPlugged\0") }
                    .map_err(|e| format!("instErr.ECLIB_LOAD_FAILED|BL_GetChannelsPlugged: {e}"))?;

            let c_addr = CString::new(address.trim())
                .map_err(|e| format!("instErr.ECLIB_CONNECT_FAILED|{e}"))?;
            let mut conn_id: i32 = -1;
            let mut dev_info = DeviceInfos::default();
            let rc = unsafe { bl_connect(c_addr.as_ptr(), 5, &mut conn_id, &mut dev_info) };
            if rc != 0 {
                return Err(format!("instErr.ECLIB_CONNECT_FAILED|BL_Connect rc={rc}"));
            }

            let mut ch_flags = [0u8; 16];
            let _ = unsafe { bl_plugged(conn_id, ch_flags.as_mut_ptr(), 16) };
            let mut channels = Vec::new();
            for (idx, &plugged) in ch_flags.iter().enumerate() {
                if plugged != 0 {
                    channels.push(ChannelCapabilities {
                        channel_id: (idx + 1) as u32,
                        label: format!("C{:02}", idx + 1),
                        e_min_v: -10.0,
                        e_max_v: 10.0,
                        i_max_a: 1.0,
                        has_eis: true,
                        state: InstrumentState::Idle,
                        active_dataset_id: None,
                        current_step_index: None,
                        points_streamed: 0,
                        progress_pct: 0.0,
                        device_index: Some(0),
                        hardware_channel_index: Some(idx as u32),
                        device_model: None,
                        device_serial: Some(format!("DEV-{}", dev_info.device_code)),
                        channel_serial: None,
                        is_online: Some(true),
                    });
                }
            }
            if channels.is_empty() {
                if let Ok(bl_disc) = unsafe { lib.get::<FnBlDisconnect>(b"BL_Disconnect\0") } {
                    let _ = unsafe { bl_disc(conn_id) };
                }
                crate::logger::log_error(
                    crate::logger::LogCategory::Instrument,
                    None,
                    format!("BioLogic EClib64 ({address}) reported 0 plugged channels"),
                    None,
                );
                return Err("instErr.ECLIB_NO_CHANNELS|0 plugged channels detected".to_string());
            }

            let caps = DeviceCapabilities {
                driver_id: "biologic_eclib".to_string(),
                model: format!("BioLogic EClib64 ({address})"),
                vendor: "BioLogic".to_string(),
                serial_number: Some(format!("DEV-{}", dev_info.device_code)),
                channels,
                supports_sequence: true,
                supports_pause: false,
            };
            Ok((Self { lib, conn_id }, caps))
        }

        pub fn load_and_start_channel(
            &self,
            channel_id: u32,
            ecc_file: &str,
        ) -> std::result::Result<(), String> {
            let bl_load: Symbol<'_, FnBlLoadTechnique> = unsafe { self.lib.get(b"BL_LoadTechnique\0") }
                .map_err(|e| format!("instErr.ECLIB_LOAD_FAILED|BL_LoadTechnique: {e}"))?;
            let bl_start: Symbol<'_, FnBlStartChannel> = unsafe { self.lib.get(b"BL_StartChannel\0") }
                .map_err(|e| format!("instErr.ECLIB_LOAD_FAILED|BL_StartChannel: {e}"))?;
            let c_ecc = CString::new(ecc_file)
                .map_err(|e| format!("instErr.ECLIB_CONNECT_FAILED|{e}"))?;
            let ch = channel_id.saturating_sub(1) as u8;
            let rc_load = unsafe {
                bl_load(self.conn_id, ch, c_ecc.as_ptr(), EccParams::default(), true, true, false)
            };
            if rc_load != 0 {
                return Err(format!("instErr.ECLIB_CONNECT_FAILED|BL_LoadTechnique rc={rc_load}"));
            }
            let rc_start = unsafe { bl_start(self.conn_id, ch) };
            if rc_start != 0 {
                return Err(format!("instErr.ECLIB_CONNECT_FAILED|BL_StartChannel rc={rc_start}"));
            }
            Ok(())
        }

        pub fn poll_data(&self, channel_id: u32) -> std::result::Result<(DataInfos, CurrentValues), String> {
            let bl_get: Symbol<'_, FnBlGetData> = unsafe { self.lib.get(b"BL_GetData\0") }
                .map_err(|e| format!("instErr.ECLIB_LOAD_FAILED|BL_GetData: {e}"))?;
            let mut buf = DataBuffer::default();
            let mut infos = DataInfos::default();
            let mut cur = CurrentValues::default();
            let ch = channel_id.saturating_sub(1) as u8;
            let rc = unsafe { bl_get(self.conn_id, ch, &mut buf, &mut infos, &mut cur) };
            if rc != 0 {
                return Err(format!("instErr.ECLIB_CONNECT_FAILED|BL_GetData rc={rc}"));
            }
            Ok((infos, cur))
        }

        pub fn stop_channel(&self, channel_id: u32) -> std::result::Result<(), String> {
            let bl_stop: Symbol<'_, FnBlStopChannel> = unsafe { self.lib.get(b"BL_StopChannel\0") }
                .map_err(|e| format!("instErr.ECLIB_LOAD_FAILED|BL_StopChannel: {e}"))?;
            let ch = channel_id.saturating_sub(1) as u8;
            let rc = unsafe { bl_stop(self.conn_id, ch) };
            if rc != 0 {
                return Err(format!("instErr.ECLIB_CONNECT_FAILED|BL_StopChannel rc={rc}"));
            }
            Ok(())
        }

        pub fn disconnect(&self) {
            if let Ok(bl_disc) = unsafe { self.lib.get::<FnBlDisconnect>(b"BL_Disconnect\0") } {
                let _ = unsafe { bl_disc(self.conn_id) };
            }
        }
    }
}

/// Platform-safe EClib64 connect wrapper (degrades cleanly with canonical error code on non-Windows).
pub fn connect_biologic_eclib_probe(
    dll_path: &Path,
    address: &str,
) -> std::result::Result<DeviceCapabilities, String> {
    #[cfg(target_os = "windows")]
    {
        let (session, caps) = eclib_ffi::EcLibSession::connect(dll_path, address)?;
        session.disconnect();
        Ok(caps)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (dll_path, address);
        Err("instErr.ECLIB_WINDOWS_ONLY".to_string())
    }
}

// =========================================================================
// Engine 3: VirtualPotentiostat (Open-Source Dual-Channel Reference Simulator)
// Ch1: [-5, +5] V, 1.0 A, EIS supported
// Ch2: [-2.5, +2.5] V, 0.5 A, DC only (no EIS — verifies SafetyInterlock!)
// =========================================================================

pub fn virtual_potentiostat_capabilities() -> DeviceCapabilities {
    DeviceCapabilities {
        driver_id: "virtual_potentiostat".to_string(),
        model: "Offline Demo Simulator (Built-in Software, 2-Ch)".to_string(),
        vendor: "ElectroChem Studio (Offline Demo — No Hardware)".to_string(),
        serial_number: Some("DEMO-SIM-2CH".to_string()),
        channels: vec![
            ChannelCapabilities {
                channel_id: 1,
                label: "Demo Ch1 (Full + EIS)".to_string(),
                e_min_v: -5.0,
                e_max_v: 5.0,
                i_max_a: 1.0,
                has_eis: true,
                state: InstrumentState::Idle,
                active_dataset_id: None,
                current_step_index: None,
                points_streamed: 0,
                progress_pct: 0.0,
                device_index: None,
                hardware_channel_index: None,
                device_model: Some("Offline Demo Simulator".to_string()),
                device_serial: Some("DEMO-SIM-2CH".to_string()),
                channel_serial: None,
                is_online: Some(true),
            },
            ChannelCapabilities {
                channel_id: 2,
                label: "Demo Ch2 (DC Only)".to_string(),
                e_min_v: -2.5,
                e_max_v: 2.5,
                i_max_a: 0.5,
                has_eis: false,
                state: InstrumentState::Idle,
                active_dataset_id: None,
                current_step_index: None,
                points_streamed: 0,
                progress_pct: 0.0,
                device_index: None,
                hardware_channel_index: None,
                device_model: Some("Offline Demo Simulator".to_string()),
                device_serial: Some("DEMO-SIM-2CH".to_string()),
                channel_serial: None,
                is_online: Some(true),
            },
        ],
        supports_sequence: true,
        supports_pause: false,
    }
}

/// Progress update yielded by `run_virtual_sequence`.
#[derive(Debug, Clone)]
pub struct VirtualStepProgress {
    pub channel_id: u32,
    pub step_index: usize,
    pub points_streamed: usize,
    pub progress_pct: f64,
    pub dataset: Option<DatasetSummary>,
}

/// Execute a full multi-step `ExperimentSequence` (`OCV -> PEIS -> CV -> GCD` / `LSV` / `GEIS`)
/// on the open-source `VirtualPotentiostat`, streaming realistic electrochemistry curves in-place
/// into `workspace` with responsive stop/E-STOP cancellation.
pub fn run_virtual_sequence<F>(
    channel_id: u32,
    sequence: ExperimentSequence,
    workspace: Arc<WorkspaceState>,
    stop_flag: Arc<AtomicBool>,
    step_delay_ms: u64,
    on_progress: F,
) -> std::result::Result<usize, String>
where
    F: Fn(VirtualStepProgress) + Send + Sync + 'static,
{
    let total_steps = sequence.steps.len().max(1);
    let mut total_points = 0usize;
    let run_stamp = Utc::now().format("%H%M%S");

    for (step_idx, step) in sequence.steps.iter().enumerate() {
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }
        let tech_label = step.technique_name();
        let ds_id = format!(
            "virtual_ch{channel_id}_s{}_{}_{}",
            step_idx + 1,
            tech_label.to_lowercase(),
            run_stamp
        );
        let ds_name = format!(
            "Virtual_Ch{channel_id:02}_Step{}_{tech_label}.mpr",
            step_idx + 1
        );

        let mut ds = ElectrochemDataset::new(ds_id.clone(), ds_name);
        ds.metadata.instrument = "Offline Demo Simulator (Built-in Software, 2-Ch)".to_string();
        ds.metadata.source_format = "virtual_potentiostat_live".to_string();
        ds.metadata.active_mass_g = Some(2e-3);
        ds.metadata.electrode_area_cm2 = Some(1.0);
        ds.metadata.technique = match step {
            ExperimentStep::Ocv { .. } => Technique::OCV,
            ExperimentStep::Cv { .. } => Technique::CV,
            ExperimentStep::Lsv { .. } => Technique::LSV,
            ExperimentStep::Gcd { .. } => Technique::GCD,
            ExperimentStep::Peis { .. } => Technique::PEIS,
            ExperimentStep::Geis { .. } => Technique::GEIS,
        };
        match *step {
            ExperimentStep::Cv { scan_rate_v_s, .. } | ExperimentStep::Lsv { scan_rate_v_s, .. } => {
                ds.metadata.scan_rate_v_s = Some(scan_rate_v_s);
                ds.metadata
                    .param_sources
                    .insert("scan_rate_v_s".to_string(), ParamSource::NativeHeader);
            }
            ExperimentStep::Gcd { current_a, .. } => {
                ds.metadata.applied_current_a = Some(current_a.abs());
                ds.metadata
                    .param_sources
                    .insert("applied_current_a".to_string(), ParamSource::NativeHeader);
            }
            ExperimentStep::Peis {
                f_start_hz,
                f_end_hz,
                amplitude_mv,
                ..
            } => {
                ds.metadata.eis_freq_min_hz = Some(f_start_hz.min(f_end_hz));
                ds.metadata.eis_freq_max_hz = Some(f_start_hz.max(f_end_hz));
                ds.metadata.eis_amplitude_v = Some(amplitude_mv * 1e-3);
            }
            _ => {}
        }

        workspace.upsert_by_id(ds);
        let delay = Duration::from_millis(step_delay_ms);

        match *step {
            ExperimentStep::Peis {
                f_start_hz,
                f_end_hz,
                points_per_decade,
                ..
            }
            | ExperimentStep::Geis {
                f_start_hz,
                f_end_hz,
                points_per_decade,
                ..
            } => {
                let circuit = parse_circuit("R0-p(Q1,R1-W1)")
                    .map_err(|e| format!("instErr.INVALID_STEP_PARAM|{e}"))?;
                let p_vals = [8.2, 4.2e-5, 0.89, 46.0, 11.5];
                let f_hi = f_start_hz.max(f_end_hz).max(1e-3);
                let f_lo = f_start_hz.min(f_end_hz).max(1e-4);
                let decades = (f_hi / f_lo).log10().abs().max(1.0);
                let n_f = ((decades * points_per_decade.max(3) as f64).ceil() as usize).clamp(12, 80);

                let mut bt = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut bf = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut bzr = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut bzi = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut last_flush = Instant::now();

                for k in 0..n_f {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let frac = k as f64 / (n_f - 1).max(1) as f64;
                    let f = f_hi * (f_lo / f_hi).powf(frac);
                    let z = circuit.eval_impedance(2.0 * PI * f, &p_vals);
                    bt.push(k as f64 * 0.25);
                    bf.push(f);
                    bzr.push(z.re);
                    bzi.push(z.im);
                    total_points += 1;

                    let is_last = k + 1 == n_f;
                    if bt.len() >= VIRTUAL_BATCH_SIZE
                        || last_flush.elapsed() >= VIRTUAL_FLUSH_INTERVAL
                        || is_last
                    {
                        let summary =
                            workspace.append_live_eis_batch(&ds_id, &bt, &bf, &bzr, &bzi);
                        bt.clear();
                        bf.clear();
                        bzr.clear();
                        bzi.clear();
                        last_flush = Instant::now();
                        let step_frac = (k + 1) as f64 / n_f as f64;
                        let pct = ((step_idx as f64 + step_frac) / total_steps as f64) * 100.0;
                        on_progress(VirtualStepProgress {
                            channel_id,
                            step_index: step_idx,
                            points_streamed: total_points,
                            progress_pct: pct,
                            dataset: summary,
                        });
                    }
                    if delay > Duration::ZERO {
                        thread::sleep(delay);
                    }
                }
            }
            ExperimentStep::Ocv { duration_s, .. } => {
                let n_pts = 40usize;
                let dt = duration_s.max(1.0) / n_pts as f64;
                let mut bt = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut be = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut bi = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut last_flush = Instant::now();
                for k in 0..n_pts {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let t = k as f64 * dt;
                    let e = 0.312 - 0.004 * (-t / (duration_s.max(1.0) * 0.35)).exp();
                    bt.push(t);
                    be.push(e);
                    bi.push(0.0);
                    total_points += 1;
                    let is_last = k + 1 == n_pts;
                    if bt.len() >= VIRTUAL_BATCH_SIZE
                        || last_flush.elapsed() >= VIRTUAL_FLUSH_INTERVAL
                        || is_last
                    {
                        let summary = workspace.append_live_cv_batch(&ds_id, &bt, &be, &bi);
                        bt.clear();
                        be.clear();
                        bi.clear();
                        last_flush = Instant::now();
                        let pct = ((step_idx as f64 + (k + 1) as f64 / n_pts as f64)
                            / total_steps as f64)
                            * 100.0;
                        on_progress(VirtualStepProgress {
                            channel_id,
                            step_index: step_idx,
                            points_streamed: total_points,
                            progress_pct: pct,
                            dataset: summary,
                        });
                    }
                    if delay > Duration::ZERO {
                        thread::sleep(delay);
                    }
                }
            }
            ExperimentStep::Cv {
                e_vertex1_v,
                e_vertex2_v,
                scan_rate_v_s,
                cycles,
                ..
            } => {
                let e_lo = e_vertex1_v.min(e_vertex2_v);
                let e_hi = e_vertex1_v.max(e_vertex2_v);
                let span = (e_hi - e_lo).max(0.05);
                let sr = scan_rate_v_s.abs().max(1e-4);
                let n_cyc = cycles.clamp(1, 5) as usize;
                let half_pts = 45usize;
                let total_pts = n_cyc * 2 * half_pts;
                let dt = span / (sr * half_pts as f64);
                let e0 = 0.5 * (e_lo + e_hi);

                let mut bt = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut be = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut bi = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut last_flush = Instant::now();

                for idx in 0..total_pts {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let pos = idx % (2 * half_pts);
                    let forward = pos < half_pts;
                    let frac = if forward {
                        pos as f64 / half_pts as f64
                    } else {
                        (pos - half_pts) as f64 / half_pts as f64
                    };
                    let e = if forward {
                        e_lo + frac * span
                    } else {
                        e_hi - frac * span
                    };
                    let cap = 2.0e-3 * sr * if forward { 1.0 } else { -1.0 };
                    let peak_e = if forward { e0 + 0.045 } else { e0 - 0.045 };
                    let faradaic = 5.5e-3
                        * sr.sqrt()
                        * (-((e - peak_e) / (0.09 * span.max(0.2))).powi(2)).exp()
                        * if forward { 1.0 } else { -1.0 };

                    bt.push(idx as f64 * dt);
                    be.push(e);
                    bi.push(cap + faradaic);
                    total_points += 1;

                    let is_last = idx + 1 == total_pts;
                    if bt.len() >= VIRTUAL_BATCH_SIZE
                        || last_flush.elapsed() >= VIRTUAL_FLUSH_INTERVAL
                        || is_last
                    {
                        let summary = workspace.append_live_cv_batch(&ds_id, &bt, &be, &bi);
                        bt.clear();
                        be.clear();
                        bi.clear();
                        last_flush = Instant::now();
                        let pct = ((step_idx as f64 + (idx + 1) as f64 / total_pts as f64)
                            / total_steps as f64)
                            * 100.0;
                        on_progress(VirtualStepProgress {
                            channel_id,
                            step_index: step_idx,
                            points_streamed: total_points,
                            progress_pct: pct,
                            dataset: summary,
                        });
                    }
                    if delay > Duration::ZERO {
                        thread::sleep(delay);
                    }
                }
            }
            ExperimentStep::Lsv {
                e_start_v,
                e_end_v,
                scan_rate_v_s,
            } => {
                let n_pts = 80usize;
                let sr = scan_rate_v_s.abs().max(1e-4);
                let dt = (e_end_v - e_start_v).abs() / (sr * n_pts as f64);
                let mut bt = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut be = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut bi = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut last_flush = Instant::now();

                for k in 0..n_pts {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let frac = k as f64 / (n_pts - 1).max(1) as f64;
                    let e = e_start_v + frac * (e_end_v - e_start_v);
                    // Tafel catalysis onset near midpoint
                    let eta = (e - (e_start_v + 0.35 * (e_end_v - e_start_v))).max(0.0);
                    let i_a = 1e-5 * (10f64.powf((eta / 0.06).min(4.0)) - 1.0);
                    bt.push(k as f64 * dt);
                    be.push(e);
                    bi.push(i_a);
                    total_points += 1;

                    let is_last = k + 1 == n_pts;
                    if bt.len() >= VIRTUAL_BATCH_SIZE
                        || last_flush.elapsed() >= VIRTUAL_FLUSH_INTERVAL
                        || is_last
                    {
                        let summary = workspace.append_live_cv_batch(&ds_id, &bt, &be, &bi);
                        bt.clear();
                        be.clear();
                        bi.clear();
                        last_flush = Instant::now();
                        let pct = ((step_idx as f64 + (k + 1) as f64 / n_pts as f64)
                            / total_steps as f64)
                            * 100.0;
                        on_progress(VirtualStepProgress {
                            channel_id,
                            step_index: step_idx,
                            points_streamed: total_points,
                            progress_pct: pct,
                            dataset: summary,
                        });
                    }
                    if delay > Duration::ZERO {
                        thread::sleep(delay);
                    }
                }
            }
            ExperimentStep::Gcd {
                current_a,
                e_min_v,
                e_max_v,
                cycles,
                ..
            } => {
                let n_cyc = cycles.clamp(1, 5) as usize;
                let half_pts = 35usize;
                let total_pts = n_cyc * 2 * half_pts;
                let i_abs = current_a.abs().max(1e-6);
                let ir_drop = (i_abs * 5.0).min((e_max_v - e_min_v) * 0.15);
                let dt_half = 40.0f64;
                let dt = dt_half / half_pts as f64;

                let mut bt = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut be = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut bi = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut last_flush = Instant::now();

                for idx in 0..total_pts {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let pos = idx % (2 * half_pts);
                    let charging = pos < half_pts;
                    let frac = if charging {
                        pos as f64 / half_pts as f64
                    } else {
                        (pos - half_pts) as f64 / half_pts as f64
                    };
                    let e = if charging {
                        e_min_v + frac * (e_max_v - e_min_v)
                    } else if pos == half_pts {
                        e_max_v
                    } else {
                        (e_max_v - ir_drop) - frac * ((e_max_v - ir_drop) - e_min_v)
                    };
                    bt.push(idx as f64 * dt);
                    be.push(e.clamp(e_min_v, e_max_v));
                    bi.push(if charging { i_abs } else { -i_abs });
                    total_points += 1;

                    let is_last = idx + 1 == total_pts;
                    if bt.len() >= VIRTUAL_BATCH_SIZE
                        || last_flush.elapsed() >= VIRTUAL_FLUSH_INTERVAL
                        || is_last
                    {
                        let summary = workspace.append_live_cv_batch(&ds_id, &bt, &be, &bi);
                        bt.clear();
                        be.clear();
                        bi.clear();
                        last_flush = Instant::now();
                        let pct = ((step_idx as f64 + (idx + 1) as f64 / total_pts as f64)
                            / total_steps as f64)
                            * 100.0;
                        on_progress(VirtualStepProgress {
                            channel_id,
                            step_index: step_idx,
                            points_streamed: total_points,
                            progress_pct: pct,
                            dataset: summary,
                        });
                    }
                    if delay > Duration::ZERO {
                        thread::sleep(delay);
                    }
                }
            }
        }

        let final_ds = workspace.finalize_live_dataset(&ds_id);
        on_progress(VirtualStepProgress {
            channel_id,
            step_index: step_idx,
            points_streamed: total_points,
            progress_pct: ((step_idx + 1) as f64 / total_steps as f64) * 100.0,
            dataset: final_ds,
        });
    }

    Ok(total_points)
}
