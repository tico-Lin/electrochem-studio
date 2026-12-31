use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::analysis::eis::parse_circuit;
use crate::error::lock_unpoisoned;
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
    #[serde(default)]
    pub default_data_dir: Option<String>,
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

/// Mandatory UTF-8 console/pipeline prefix for any retained Windows PowerShell helper commands
/// so localized Windows (e.g. Traditional Chinese CP950/Big5) never produces mojibake output.
pub const POWERSHELL_UTF8_PREFIX: &str = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; [Console]::InputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8;\n";

#[cfg(target_os = "windows")]
fn check_olecom_preflight_windows() -> OleComPreflightSnapshot {
    use std::process::Command;
    // Inspect BOTH 64-bit and 32-bit (WOW6432Node) Registry views for EClabCOM.EClabExe
    // across HKLM and HKCU, plus whether EClab.exe is currently running interactively.
    let script_body = r#"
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
    let script = format!("{POWERSHELL_UTF8_PREFIX}{script_body}");
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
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

/// Append an executable path candidate without duplicating the filename when `raw`
/// already ends with the expected extension (e.g. `.exe` or `.dll`).
pub fn push_executable_candidates(
    candidates: &mut Vec<PathBuf>,
    raw: &str,
    default_filename: &str,
) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let pb = PathBuf::from(trimmed);
    let expected_ext = Path::new(default_filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let has_matching_ext = pb
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| !expected_ext.is_empty() && e.eq_ignore_ascii_case(expected_ext));
    candidates.push(pb.clone());
    if !has_matching_ext {
        candidates.push(pb.join(default_filename));
    }
}

#[derive(Debug, Clone)]
struct BioLogicProbeCacheEntry {
    key_eclab: Option<String>,
    key_eclib: Option<String>,
    result: BioLogicProbeResult,
}

static PROBE_CACHE: OnceLock<Mutex<Option<BioLogicProbeCacheEntry>>> = OnceLock::new();
static PROBE_EXECUTION_COUNT: AtomicUsize = AtomicUsize::new(0);

fn probe_cache_mutex() -> &'static Mutex<Option<BioLogicProbeCacheEntry>> {
    PROBE_CACHE.get_or_init(|| Mutex::new(None))
}

/// Clear the cached `BioLogicProbeResult` so the next probe re-queries the OS Registry.
pub fn invalidate_biologic_probe_cache() {
    let mut guard = lock_unpoisoned(probe_cache_mutex());
    *guard = None;
}

/// Return how many times the underlying BioLogic OS probe has actually executed (for cache testing).
pub fn biologic_probe_execution_count() -> usize {
    PROBE_EXECUTION_COUNT.load(Ordering::Relaxed)
}

/// Auto-detect `home_dir/Documents/EC-Lab/Data` (preferring today's `YYMMDD` subfolder or newest
/// 6-digit `YYMMDD` subfolder when present). Returns `None` if `Data` directory does not exist.
pub fn detect_default_eclab_data_dir_in_home(home_dir: &Path) -> Option<PathBuf> {
    let data_dir = home_dir.join("Documents").join("EC-Lab").join("Data");
    if !data_dir.is_dir() {
        return None;
    }
    let today_stamp = Utc::now().format("%y%m%d").to_string();
    let today_dir = data_dir.join(&today_stamp);
    if today_dir.is_dir() {
        return Some(today_dir);
    }
    let mut newest_yymmdd: Option<(String, PathBuf)> = None;
    if let Ok(rd) = fs::read_dir(&data_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                if name.len() == 6 && name.bytes().all(|b| b.is_ascii_digit()) {
                    let is_newer = newest_yymmdd
                        .as_ref()
                        .is_none_or(|(prev, _)| name > prev.as_str());
                    if is_newer {
                        newest_yymmdd = Some((name.to_string(), p));
                    }
                }
            }
        }
    }
    Some(newest_yymmdd.map_or(data_dir, |(_, p)| p))
}

/// Auto-detect the default BioLogic EC-Lab Data directory on the host OS (preferring
/// `Documents\EC-Lab\Data\[YYMMDD]`, falling back to `C:\EC-Lab\Data` only when it exists).
pub fn detect_default_eclab_data_dir() -> Option<String> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(ref h) = home {
        if let Some(dir) = detect_default_eclab_data_dir_in_home(h) {
            return Some(dir.to_string_lossy().to_string());
        }
    }
    if cfg!(target_os = "windows") {
        let legacy = PathBuf::from(r"C:\EC-Lab\Data");
        if legacy.is_dir() {
            return Some(legacy.to_string_lossy().to_string());
        }
    }
    None
}

/// Cached wrapper around `probe_biologic_environment_uncached`.
/// Reuses the previous probe result for matching `(custom_eclab_path, custom_eclib_path)` unless
/// `force_refresh` is `true` or `invalidate_biologic_probe_cache()` was called.
pub fn probe_biologic_environment_cached(
    custom_eclab_path: Option<&str>,
    custom_eclib_path: Option<&str>,
    force_refresh: bool,
) -> BioLogicProbeResult {
    let key_eclab = custom_eclab_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let key_eclib = custom_eclib_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    if !force_refresh {
        let guard = lock_unpoisoned(probe_cache_mutex());
        if let Some(ref entry) = *guard {
            if entry.key_eclab == key_eclab && entry.key_eclib == key_eclib {
                return entry.result.clone();
            }
        }
    }

    let result = probe_biologic_environment_uncached(key_eclab.as_deref(), key_eclib.as_deref());
    let mut guard = lock_unpoisoned(probe_cache_mutex());
    *guard = Some(BioLogicProbeCacheEntry {
        key_eclab,
        key_eclib,
        result: result.clone(),
    });
    result
}

/// Detect local BioLogic EC-Lab (OLECOM) and BYO-DLL `EClib64.dll` installations at runtime
/// (cached by default so repeated UI opens never spam PowerShell Registry checks).
pub fn probe_biologic_environment(
    custom_eclab_path: Option<&str>,
    custom_eclib_path: Option<&str>,
) -> BioLogicProbeResult {
    probe_biologic_environment_cached(custom_eclab_path, custom_eclib_path, false)
}

fn probe_biologic_environment_uncached(
    custom_eclab_path: Option<&str>,
    custom_eclib_path: Option<&str>,
) -> BioLogicProbeResult {
    PROBE_EXECUTION_COUNT.fetch_add(1, Ordering::Relaxed);
    let platform = std::env::consts::OS.to_string();
    let is_windows = cfg!(target_os = "windows");
    let preflight = check_olecom_preflight_windows();
    let reg_exe_candidate = preflight
        .server_path
        .as_deref()
        .and_then(extract_server_exe_path);

    let mut eclab_candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = custom_eclab_path {
        push_executable_candidates(&mut eclab_candidates, p, "EClab.exe");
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
    if let Some(p) = custom_eclib_path {
        push_executable_candidates(&mut eclib_candidates, p, "EClib64.dll");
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
    let default_data_dir = detect_default_eclab_data_dir();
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
        default_data_dir,
    };
    let _ = crate::logger::log_debug(
        crate::logger::LogCategory::Instrument,
        None,
        format!(
            "BioLogic probe (os={}): olecom_reg={} (64={},32={}), eclab_running={}, eclib={}, default_data_dir={:?}",
            res.platform,
            res.olecom_registered,
            res.olecom_registered_64bit,
            res.olecom_registered_32bit,
            res.eclab_process_running,
            res.eclib_available,
            res.default_data_dir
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
        let script_body = r#"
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
        let script = format!("{POWERSHELL_UTF8_PREFIX}{script_body}");
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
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
                invalidate_biologic_probe_cache();
                let probe = probe_biologic_environment_cached(Some(&target_str), None, true);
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

/// Return `true` when `raw` already starts with a Windows absolute drive (`X:\` / `X:/`)
/// or UNC (`\\` / `\\?\`) prefix, even when executing unit tests on Unix hosts.
fn is_windows_abs_prefix(raw: &str) -> bool {
    if raw.starts_with(r"\\") {
        return true;
    }
    let bytes = raw.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Normalize a file path for EC-Lab 11.61 OLE-COM calls (`LoadSettings` / `RunChannel`) and
/// `.mps` `Filename :` headers:
/// - Rejects empty or control-character paths.
/// - Resolves relative paths against the current working directory.
/// - Strips Windows extended-length prefixes (`\\?\UNC\` -> `\\`, `\\?\` -> ``).
/// - Forces backslash (`\`) separators on Windows and Windows-style paths.
pub fn normalize_windows_com_path(path: &Path) -> std::result::Result<String, String> {
    let raw = path.to_string_lossy().trim().to_string();
    if raw.is_empty() {
        return Err("instErr.MPS_WRITE_FAILED|empty path".to_string());
    }
    if raw.chars().any(|c| c.is_control()) {
        return Err("instErr.MPS_WRITE_FAILED|control characters rejected in path".to_string());
    }

    let resolved = if is_windows_abs_prefix(&raw) || path.is_absolute() {
        raw
    } else {
        let base = std::env::current_dir()
            .map_err(|e| format!("instErr.MPS_WRITE_FAILED|cannot resolve cwd: {e}"))?;
        base.join(path).to_string_lossy().to_string()
    };

    let stripped = if let Some(rest) = resolved.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = resolved.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        resolved
    };

    if cfg!(target_os = "windows") || is_windows_abs_prefix(&stripped) {
        Ok(stripped.replace('/', r"\"))
    } else {
        Ok(stripped)
    }
}

/// Format a duration in seconds as EC-Lab's `HH:MM:SS.ssss` string with carry propagation
/// so values like `59.99999` format as `00:01:00.0000` (never `.10000`).
pub fn format_mps_duration(seconds: f64) -> String {
    let clamped = if seconds.is_finite() && seconds > 0.0 {
        seconds
    } else {
        0.0
    };
    let total_tenths_ms = (clamped * 10_000.0).round() as u64;
    let frac = total_tenths_ms % 10_000;
    let total_secs = total_tenths_ms / 10_000;
    let whole_secs = total_secs % 60;
    let total_mins = total_secs / 60;
    let minutes = total_mins % 60;
    let hours = total_mins / 60;
    format!("{hours:02}:{minutes:02}:{whole_secs:02}.{frac:04}")
}

/// Sanitize arbitrary UTF-8 text into strictly printable ASCII (`0x20..=0x7E`) so 32-bit
/// ANSI/Windows-1252 EC-Lab `.mps` parsing never fails on Unicode symbols or CJK text.
pub fn sanitize_mps_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '–' | '—' | '−' => out.push('-'),
            '→' => out.push_str("->"),
            'µ' | 'μ' => out.push('u'),
            '²' => out.push('2'),
            '³' => out.push('3'),
            '\r' | '\n' | '\t' => out.push(' '),
            c if (' '..='~').contains(&c) => out.push(c),
            _ => out.push('_'),
        }
    }
    let mut collapsed = String::with_capacity(out.len());
    let mut prev_space = false;
    for ch in out.chars() {
        if ch == ' ' {
            if !prev_space {
                collapsed.push(' ');
            }
            prev_space = true;
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    collapsed.trim().to_string()
}

/// Extract the EC-Lab OLE-COM integer status code from `(retval, out_args.last())`.
/// Prioritizes an explicit `1` (success) regardless of whether Delphi/COM delivered
/// `FunctionResult` in `out_args` or as `retval`, avoiding misreading `HResult(0)` as failure.
pub fn extract_olecom_status_code(retval: Option<i32>, out_last: Option<i32>) -> i32 {
    if retval == Some(1) || out_last == Some(1) {
        return 1;
    }
    out_last.or(retval).unwrap_or(0)
}

/// Outcome of calling EC-Lab OLE-COM `StopChannel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopChannelOutcome {
    Stopped,
    AlreadyStopped,
}

/// Classify `StopChannel` return code using `MeasureStatus[0]` when `StopChannel` returns `0`.
/// EC-Lab returns `0` when asked to stop a channel that is already stopped (`0=Stop`,
/// `4=Stop_rec1`, `5=Stop_rec2`), which must NOT be treated as a fatal error.
pub fn classify_stop_channel_outcome(
    stop_rc: i32,
    status_code_after: Option<i32>,
) -> std::result::Result<StopChannelOutcome, i32> {
    if stop_rc == 1 {
        return Ok(StopChannelOutcome::Stopped);
    }
    if stop_rc == 0 && matches!(status_code_after, Some(0) | Some(4) | Some(5)) {
        return Ok(StopChannelOutcome::AlreadyStopped);
    }
    Err(stop_rc)
}

fn pad_mps_col(s: &str) -> String {
    if s.len() <= 18 {
        format!("{s:<20}")
    } else {
        format!("{s}  ")
    }
}

fn mps_kv(key: &str, val: &str) -> String {
    format!("{}{}", pad_mps_col(key), pad_mps_col(val))
}

fn mps_multi_kv(key: &str, vals: &[String]) -> String {
    let mut line = pad_mps_col(key);
    for v in vals {
        line.push_str(&pad_mps_col(v));
    }
    line
}

fn format_mps_freq(f_hz: f64) -> (String, &'static str) {
    let f = if f_hz.is_finite() && f_hz > 0.0 {
        f_hz
    } else {
        1.0
    };
    if f >= 1e6 {
        (format!("{:.3}", f / 1e6), "MHz")
    } else if f >= 1e3 {
        (format!("{:.3}", f / 1e3), "kHz")
    } else if f >= 1.0 {
        (format!("{f:.3}"), "Hz")
    } else {
        (format!("{:.3}", f * 1e3), "mHz")
    }
}

fn select_mps_ascii_i_range(i_abs_a: f64) -> &'static str {
    let i = if i_abs_a.is_finite() { i_abs_a.abs() } else { 0.0 };
    if i <= 1e-3 {
        "1 mA"
    } else if i <= 1e-2 {
        "10 mA"
    } else if i <= 0.1 {
        "100 mA"
    } else if i <= 1.0 {
        "1 A"
    } else {
        "Auto"
    }
}

fn sanitize_mps_device_model(device_model: Option<&str>) -> String {
    let Some(raw) = device_model else {
        return "SP-50e".to_string();
    };
    let trimmed = raw.trim();
    let without_suffix = if let Some(idx) = trimmed.find(" (SN ") {
        &trimmed[..idx]
    } else if let Some(idx) = trimmed.find(" (EC-Lab") {
        &trimmed[..idx]
    } else {
        trimmed
    };
    let clean = sanitize_mps_ascii(without_suffix);
    if clean.is_empty() {
        "SP-50e".to_string()
    } else {
        clean
    }
}

/// Generate a standards-compliant BioLogic EC-Lab 11.61 `.mps` setting file using default
/// device (`SP-50e`) and software version (`11.61`).
pub fn generate_biologic_mps(
    sequence: &ExperimentSequence,
    channel_id: u32,
    output_path: &Path,
) -> std::result::Result<String, String> {
    generate_biologic_mps_for_device(sequence, channel_id, output_path, None, None)
}

/// Generate a standards-compliant BioLogic EC-Lab 11.61 `.mps` setting file from a HAL
/// `ExperimentSequence`:
/// - Strictly Windows `CRLF` (`\r\n`) line endings with trailing `CRLF`.
/// - Strictly printable ASCII (zero UTF-8 BOM, Windows-1252 safe).
/// - 20-character space-padded fixed-width parameter columns (matching EC-Lab's native parser).
/// - Normalized Windows absolute `Filename :` (no `\\?\` prefix, `\` separators).
/// - `Bandwidth 5` (compatible with SP-50e / SP-150 / SP-200 / VMP3 / SP-300 series).
/// - Explicit `flush()` + `sync_all()` inside atomic write so `LoadSettings` sees complete bytes.
pub fn generate_biologic_mps_for_device(
    sequence: &ExperimentSequence,
    channel_id: u32,
    output_path: &Path,
    device_model: Option<&str>,
    software_version: Option<&str>,
) -> std::result::Result<String, String> {
    use std::io::Write;

    if sequence.steps.is_empty() {
        return Err("instErr.MPS_WRITE_FAILED|experiment sequence has 0 steps".to_string());
    }

    let normalized_path = normalize_windows_com_path(output_path)?;
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("instErr.MPS_WRITE_FAILED|cannot create dir: {e}"))?;
        }
    }

    let ver = software_version
        .map(sanitize_mps_ascii)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "11.61".to_string());
    let device_label = sanitize_mps_device_model(device_model);
    let seq_name = sanitize_mps_ascii(&sequence.name);
    let comment_body = if seq_name.is_empty() {
        format!("Generated by ElectroChem Studio (C{channel_id:02})")
    } else {
        format!("Generated by ElectroChem Studio ({seq_name}, C{channel_id:02})")
    };

    let mut lines: Vec<String> = Vec::with_capacity(64 + sequence.steps.len() * 32);
    lines.push("EC-LAB SETTING FILE".to_string());
    lines.push(String::new());
    lines.push(format!("Number of linked techniques : {}", sequence.steps.len()));
    lines.push(String::new());
    lines.push(format!("EC-LAB for windows v{ver} (software)"));
    lines.push(format!("Internet server v{ver} (firmware)"));
    lines.push(format!("Command interpretor v{ver} (firmware)"));
    lines.push(String::new());
    lines.push(format!("Filename : {normalized_path}"));
    lines.push(String::new());
    lines.push(format!("Device : {device_label}"));
    lines.push("Electrode connection : standard".to_string());
    lines.push("Potential control : Ewe".to_string());
    lines.push("Ewe ctrl range : min = -10.00 V, max = 10.00 V".to_string());
    lines.push("Safety Limits :".to_string());
    lines.push("\tDo not start on E overload".to_string());
    if let Some(first_adv) = sequence.steps.first().map(ExperimentStep::advanced) {
        if first_adv.e_safety_min_v.is_some()
            || first_adv.e_safety_max_v.is_some()
            || first_adv.i_safety_max_a.is_some()
        {
            if let Some(emin) = first_adv.e_safety_min_v {
                lines.push(format!("\tE min = {emin:.3} V"));
            }
            if let Some(emax) = first_adv.e_safety_max_v {
                lines.push(format!("\tE max = {emax:.3} V"));
            }
            if let Some(imax) = first_adv.i_safety_max_a {
                lines.push(format!("\tI max = {:.3} mA", imax.abs() * 1e3));
            }
        }
    }
    lines.push("Electrode material : ".to_string());
    lines.push("Initial state : ".to_string());
    lines.push("Electrolyte : ".to_string());
    lines.push(format!("Comments : {comment_body}"));
    lines.push("Electrode surface area : 0.001 cm2".to_string());
    lines.push("Characteristic mass : 0.001 g".to_string());
    lines.push("Equivalent Weight : 0.000 g/eq.".to_string());
    lines.push("Density : 0.000 g/cm3".to_string());
    lines.push("Volume (V) : 0.001 cm3".to_string());
    lines.push("Cycle Definition : Charge/Discharge alternance".to_string());
    lines.push("Turn to OCV between techniques".to_string());
    lines.push(String::new());

    let resolve_i_range = |adv: &crate::instrument::hal::StepAdvancedConfig, fallback: &str| -> String {
        adv.i_range
            .as_deref()
            .map(sanitize_mps_ascii)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    };
    let resolve_bw = |adv: &crate::instrument::hal::StepAdvancedConfig| -> String {
        adv.bandwidth.unwrap_or(5).clamp(1, 7).to_string()
    };
    let resolve_e_min = |adv: &crate::instrument::hal::StepAdvancedConfig| -> String {
        format!("{:.3}", adv.e_safety_min_v.unwrap_or(-10.0))
    };
    let resolve_e_max = |adv: &crate::instrument::hal::StepAdvancedConfig| -> String {
        format!("{:.3}", adv.e_safety_max_v.unwrap_or(10.0))
    };

    for (idx, step) in sequence.steps.iter().enumerate() {
        let tech_num = idx + 1;
        lines.push(format!("Technique : {tech_num}"));
        match step {
            ExperimentStep::Ocv {
                duration_s,
                sample_interval_s,
                advanced,
            } => {
                lines.push("Open Circuit Voltage".to_string());
                lines.push(mps_kv("tR (h:m:s)", &format_mps_duration(duration_s.max(0.1))));
                lines.push(mps_kv("dER/dt (mV/h)", "0.0"));
                lines.push(mps_kv("record", "Ewe"));
                lines.push(mps_kv("dER (mV)", "0.00"));
                lines.push(mps_kv("dtR (s)", &format!("{:.4}", sample_interval_s.max(0.01))));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
            }
            ExperimentStep::Wait { duration_s, .. } => {
                lines.push("Wait".to_string());
                lines.push(mps_kv("select", "t"));
                lines.push(mps_kv("td (h:m:s)", &format_mps_duration(duration_s.max(0.1))));
                lines.push(mps_kv("from", "1"));
                lines.push(mps_kv("tech. num.", "1"));
                lines.push(mps_kv("ole", "0"));
                lines.push(mps_kv("end", "0"));
            }
            ExperimentStep::Cv {
                e_start_v,
                e_vertex1_v,
                e_vertex2_v,
                e_end_v,
                scan_rate_v_s,
                cycles,
                vs_eoc,
                reverse_scan,
                advanced,
            } => {
                let sr_mv_s = (scan_rate_v_s.abs() * 1e3).max(0.001);
                let ref_str = if vs_eoc.or(advanced.vs_eoc).unwrap_or(false) {
                    "Eoc"
                } else {
                    "Ref"
                };
                let rev_flag = if reverse_scan.unwrap_or(true) { "1" } else { "0" };
                lines.push("Cyclic Voltammetry".to_string());
                lines.push(mps_kv("Ei (V)", &format!("{e_start_v:.3}")));
                lines.push(mps_kv("vs.", ref_str));
                lines.push(mps_kv("dE/dt", &format!("{sr_mv_s:.3}")));
                lines.push(mps_kv("dE/dt unit", "mV/s"));
                lines.push(mps_kv("E1 (V)", &format!("{e_vertex1_v:.3}")));
                lines.push(mps_kv("vs.", "Ref"));
                lines.push(mps_kv("Step percent", "50"));
                lines.push(mps_kv("N", "10"));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &resolve_i_range(advanced, "Auto")));
                lines.push(mps_kv("I Range min", "Unset"));
                lines.push(mps_kv("I Range max", "Unset"));
                lines.push(mps_kv("I Range init", "Unset"));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
                lines.push(mps_kv("E2 (V)", &format!("{e_vertex2_v:.3}")));
                lines.push(mps_kv("vs.", "Ref"));
                lines.push(mps_kv("nc cycles", &(*cycles).max(1).to_string()));
                lines.push(mps_kv("Reverse Scan", rev_flag));
                lines.push(mps_kv("Ef (V)", &format!("{e_end_v:.3}")));
                lines.push(mps_kv("vs.", "Ref"));
            }
            ExperimentStep::Lsv {
                e_start_v,
                e_end_v,
                scan_rate_v_s,
                vs_eoc,
                advanced,
            } => {
                let sr_mv_s = (scan_rate_v_s.abs() * 1e3).max(0.001);
                let ref_str = if vs_eoc.or(advanced.vs_eoc).unwrap_or(false) {
                    "Eoc"
                } else {
                    "Ref"
                };
                lines.push("Linear Sweep Voltammetry".to_string());
                lines.push(mps_kv("tR (h:m:s)", "00:00:00.0000"));
                lines.push(mps_kv("dER/dt (mV/h)", "0.0"));
                lines.push(mps_kv("dER (mV)", "0"));
                lines.push(mps_kv("dtR (s)", "0.0000"));
                lines.push(mps_kv("dE/dt", &format!("{sr_mv_s:.3}")));
                lines.push(mps_kv("dE/dt unit", "mV/s"));
                lines.push(mps_kv("Ei (V)", &format!("{e_start_v:.3}")));
                lines.push(mps_kv("vs.", ref_str));
                lines.push(mps_kv("EL (V)", &format!("{e_end_v:.3}")));
                lines.push(mps_kv("vs.", "Ref"));
                lines.push(mps_kv("record", "<I>"));
                lines.push(mps_kv("dI", "0.000"));
                lines.push(mps_kv("unit dI", "mA"));
                lines.push(mps_kv("tI (s)", "0.0000"));
                lines.push(mps_kv("step percent", "50"));
                lines.push(mps_kv("N", "10"));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &resolve_i_range(advanced, "Auto")));
                lines.push(mps_kv("I Range min", "Unset"));
                lines.push(mps_kv("I Range max", "Unset"));
                lines.push(mps_kv("I Range init", "Unset"));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::Tafel {
                e_start_vs_ocv_v,
                e_end_vs_ocv_v,
                scan_rate_v_s,
                advanced,
            } => {
                let sr_mv_s = (scan_rate_v_s.abs() * 1e3).max(0.01);
                lines.push("Linear Polarization".to_string());
                lines.push(mps_kv("tR (h:m:s)", "00:00:00.0000"));
                lines.push(mps_kv("dER/dt (mV/h)", "0.0"));
                lines.push(mps_kv("dER (mV)", "0"));
                lines.push(mps_kv("dtR (s)", "0.0000"));
                lines.push(mps_kv("dE/dt", &format!("{sr_mv_s:.3}")));
                lines.push(mps_kv("dE/dt unit", "mV/s"));
                lines.push(mps_kv("Ei (V)", &format!("{e_start_vs_ocv_v:.3}")));
                lines.push(mps_kv("vs.", "Eoc"));
                lines.push(mps_kv("EL (V)", &format!("{e_end_vs_ocv_v:.3}")));
                lines.push(mps_kv("vs.", "Eoc"));
                lines.push(mps_kv("record", "<I>"));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &resolve_i_range(advanced, "Auto")));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::Gcd {
                current_a,
                e_min_v,
                e_max_v,
                cycles,
                rest_s,
                advanced,
            } => {
                let i_abs_a = current_a.abs().max(1e-6);
                let i_ma = i_abs_a * 1e3;
                let i_range = resolve_i_range(advanced, select_mps_ascii_i_range(i_abs_a));
                let bw = resolve_bw(advanced);
                let e_lo_s = resolve_e_min(advanced);
                let e_hi_s = resolve_e_max(advanced);
                let rest_str = format_mps_duration(rest_s.max(0.0));
                let nc_repeat = cycles.saturating_sub(1).to_string();
                let z = "0".to_string();
                let one = "1".to_string();
                let two_pass = ["pass".to_string(), "pass".to_string()];
                let two_zero_t = ["00:00:00.0000".to_string(), "00:00:00.0000".to_string()];
                let two_zero_f = ["0.000".to_string(), "0.000".to_string()];
                let two_ma = ["mA".to_string(), "mA".to_string()];
                let two_range = [i_range.clone(), i_range];
                let two_bw = [bw.clone(), bw];

                lines.push("Galvanostatic Cycling with Potential Limitation".to_string());
                lines.push(mps_multi_kv("Ns", &[z.clone(), one]));
                lines.push(mps_multi_kv("Set I/C", &["I".to_string(), "I".to_string()]));
                lines.push(mps_multi_kv("Is", &[format!("{i_ma:.3}"), format!("-{i_ma:.3}")]));
                lines.push(mps_multi_kv("unit Is", &two_ma));
                lines.push(mps_multi_kv("vs.", &["<None>".to_string(), "<None>".to_string()]));
                lines.push(mps_multi_kv("N", &["1.00".to_string(), "1.00".to_string()]));
                lines.push(mps_multi_kv("I sign", &["> 0".to_string(), "< 0".to_string()]));
                lines.push(mps_multi_kv("t1 (h:m:s)", &["24:00:00.0000".to_string(), "24:00:00.0000".to_string()]));
                lines.push(mps_multi_kv("I Range", &two_range));
                lines.push(mps_multi_kv("Bandwidth", &two_bw));
                lines.push(mps_multi_kv("dE1 (mV)", &["0.00".to_string(), "0.00".to_string()]));
                lines.push(mps_multi_kv("dt1 (s)", &["1.0000".to_string(), "1.0000".to_string()]));
                lines.push(mps_multi_kv("EM (V)", &[format!("{e_max_v:.3}"), format!("{e_min_v:.3}")]));
                lines.push(mps_multi_kv("tM (h:m:s)", &two_zero_t));
                lines.push(mps_multi_kv("Im", &two_zero_f));
                lines.push(mps_multi_kv("unit Im", &two_ma));
                lines.push(mps_multi_kv("dI/dt", &two_zero_f));
                lines.push(mps_multi_kv("dunit dI/dt", &["mA/s".to_string(), "mA/s".to_string()]));
                lines.push(mps_multi_kv("E range min (V)", &[e_lo_s.clone(), e_lo_s]));
                lines.push(mps_multi_kv("E range max (V)", &[e_hi_s.clone(), e_hi_s]));
                lines.push(mps_multi_kv("dq", &two_zero_f));
                lines.push(mps_multi_kv("unit dq", &["A.h".to_string(), "A.h".to_string()]));
                lines.push(mps_multi_kv("dtq (s)", &["0.0000".to_string(), "0.0000".to_string()]));
                lines.push(mps_multi_kv("dQM", &two_zero_f));
                lines.push(mps_multi_kv("unit dQM", &["mA.h".to_string(), "mA.h".to_string()]));
                lines.push(mps_multi_kv("dxM", &two_zero_f));
                lines.push(mps_multi_kv("delta SoC (%)", &two_pass));
                lines.push(mps_multi_kv("tR (h:m:s)", &[rest_str.clone(), rest_str]));
                lines.push(mps_multi_kv("dER/dt (mV/h)", &["0.0".to_string(), "0.0".to_string()]));
                lines.push(mps_multi_kv("dER (mV)", &["0.00".to_string(), "0.00".to_string()]));
                lines.push(mps_multi_kv("dtR (s)", &["1.0000".to_string(), "1.0000".to_string()]));
                lines.push(mps_multi_kv("EL (V)", &two_pass));
                lines.push(mps_multi_kv("goto Ns'", &[z.clone(), z.clone()]));
                lines.push(mps_multi_kv("nc cycles", &[z, nc_repeat]));
            }
            ExperimentStep::Ca {
                e_step_v,
                duration_s,
                sample_interval_s,
                e_step2_v,
                duration2_s,
                advanced,
            } => {
                let mut e_vals = vec![format!("{e_step_v:.3}")];
                let mut t_vals = vec![format_mps_duration(duration_s.max(0.1))];
                let mut ns_vals = vec!["0".to_string()];
                if let (Some(e2), Some(d2)) = (e_step2_v, duration2_s) {
                    if *d2 > 0.0 {
                        ns_vals.push("1".to_string());
                        e_vals.push(format!("{e2:.3}"));
                        t_vals.push(format_mps_duration(*d2));
                    }
                }
                let n = ns_vals.len();
                let ref_str = if advanced.vs_eoc.unwrap_or(false) { "Eoc" } else { "Ref" };
                let bw = resolve_bw(advanced);
                let ir = resolve_i_range(advanced, "Auto");
                lines.push("Chronoamperometry / Chronocoulometry".to_string());
                lines.push(mps_multi_kv("Ns", &ns_vals));
                lines.push(mps_multi_kv("Ei (V)", &e_vals));
                lines.push(mps_multi_kv("vs.", &vec![ref_str.to_string(); n]));
                lines.push(mps_multi_kv("ti (h:m:s)", &t_vals));
                lines.push(mps_multi_kv("Imax", &vec!["pass".to_string(); n]));
                lines.push(mps_multi_kv("unit Imax", &vec!["mA".to_string(); n]));
                lines.push(mps_multi_kv("dt (s)", &vec![format!("{:.4}", sample_interval_s.max(0.01)); n]));
                lines.push(mps_multi_kv("E range min (V)", &vec![resolve_e_min(advanced); n]));
                lines.push(mps_multi_kv("E range max (V)", &vec![resolve_e_max(advanced); n]));
                lines.push(mps_multi_kv("I Range", &vec![ir; n]));
                lines.push(mps_multi_kv("Bandwidth", &vec![bw; n]));
            }
            ExperimentStep::Cp {
                current_a,
                duration_s,
                sample_interval_s,
                e_min_v,
                e_max_v,
                advanced,
            } => {
                let i_range = resolve_i_range(advanced, select_mps_ascii_i_range(current_a.abs()));
                let em_s = e_max_v.or(*e_min_v).map(|v| format!("{v:.3}")).unwrap_or_else(|| "pass".to_string());
                lines.push("Chronopotentiometry".to_string());
                lines.push(mps_kv("Ns", "0"));
                lines.push(mps_kv("Is", &format!("{:.3}", current_a * 1e3)));
                lines.push(mps_kv("unit Is", "mA"));
                lines.push(mps_kv("vs.", "<None>"));
                lines.push(mps_kv("ts (h:m:s)", &format_mps_duration(duration_s.max(0.1))));
                lines.push(mps_kv("EM (V)", &em_s));
                lines.push(mps_kv("dt (s)", &format!("{:.4}", sample_interval_s.max(0.01))));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &i_range));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::ModuloBat {
                segments,
                cycles,
                advanced,
            } => {
                let n = segments.len().max(1);
                let mut ns_vals = Vec::with_capacity(n);
                let mut ctrl_types = Vec::with_capacity(n);
                let mut ctrl_vals = Vec::with_capacity(n);
                let mut ctrl_units = Vec::with_capacity(n);
                let mut lim_types = Vec::with_capacity(n);
                let mut lim_vals = Vec::with_capacity(n);
                let mut lim_units = Vec::with_capacity(n);
                let mut ti_vals = Vec::with_capacity(n);
                let mut repeats = Vec::with_capacity(n);
                for (si, seg) in segments.iter().enumerate() {
                    ns_vals.push(si.to_string());
                    let mode_up = seg.mode.to_ascii_uppercase();
                    if mode_up == "CV" {
                        ctrl_types.push("CV".to_string());
                        ctrl_vals.push(format!("{:.3}", seg.value));
                        ctrl_units.push("V".to_string());
                        lim_types.push("Time".to_string());
                        lim_vals.push(format!("{:.2}", seg.duration_s.max(0.1)));
                        lim_units.push("s".to_string());
                    } else if mode_up == "REST" {
                        ctrl_types.push("OCV".to_string());
                        ctrl_vals.push("0.000".to_string());
                        ctrl_units.push("mA".to_string());
                        lim_types.push("Time".to_string());
                        lim_vals.push(format!("{:.2}", seg.duration_s.max(0.1)));
                        lim_units.push("s".to_string());
                    } else {
                        ctrl_types.push("CC".to_string());
                        ctrl_vals.push(format!("{:.3}", seg.value * 1e3));
                        ctrl_units.push("mA".to_string());
                        if let Some(cv) = seg.cutoff_v {
                            lim_types.push("Ewe".to_string());
                            lim_vals.push(format!("{cv:.3}"));
                            lim_units.push("V".to_string());
                        } else {
                            lim_types.push("Time".to_string());
                            lim_vals.push(format!("{:.2}", seg.duration_s.max(0.1)));
                            lim_units.push("s".to_string());
                        }
                    }
                    ti_vals.push(format_mps_duration(seg.duration_s.max(0.1)));
                    repeats.push(if si + 1 == n {
                        (*cycles).max(1).to_string()
                    } else {
                        "0".to_string()
                    });
                }
                lines.push("Modulo Bat".to_string());
                lines.push(mps_multi_kv("Ns", &ns_vals));
                lines.push(mps_multi_kv("ctrl_type", &ctrl_types));
                lines.push(mps_multi_kv("ctrl1_val", &ctrl_vals));
                lines.push(mps_multi_kv("ctrl1_val_unit", &ctrl_units));
                lines.push(mps_multi_kv("lim1_type", &lim_types));
                lines.push(mps_multi_kv("lim1_value", &lim_vals));
                lines.push(mps_multi_kv("lim1_value_unit", &lim_units));
                lines.push(mps_multi_kv("ti (h:m:s)", &ti_vals));
                lines.push(mps_multi_kv("E range min (V)", &vec![resolve_e_min(advanced); n]));
                lines.push(mps_multi_kv("E range max (V)", &vec![resolve_e_max(advanced); n]));
                lines.push(mps_multi_kv("I Range", &vec![resolve_i_range(advanced, "Auto"); n]));
                lines.push(mps_multi_kv("Bandwidth", &vec![resolve_bw(advanced); n]));
                lines.push(mps_multi_kv("ctrl_repeat", &repeats));
            }
            ExperimentStep::Gitt {
                current_a,
                pulse_duration_s,
                relax_duration_s,
                e_min_v,
                e_max_v,
                cycles,
                sample_interval_s,
                advanced,
            } => {
                let i_ma = current_a * 1e3;
                let ir = resolve_i_range(advanced, select_mps_ascii_i_range(current_a.abs()));
                let dt_s = format!("{:.4}", sample_interval_s.max(0.05));
                lines.push("Galvanostatic Intermittent Titration Technique".to_string());
                lines.push(mps_kv("Is", &format!("{i_ma:.3}")));
                lines.push(mps_kv("unit Is", "mA"));
                lines.push(mps_kv("tp (h:m:s)", &format_mps_duration(pulse_duration_s.max(0.1))));
                lines.push(mps_kv("tR (h:m:s)", &format_mps_duration(relax_duration_s.max(0.0))));
                lines.push(mps_kv("dt (s)", &dt_s));
                lines.push(mps_kv("E min (V)", &format!("{e_min_v:.3}")));
                lines.push(mps_kv("E max (V)", &format!("{e_max_v:.3}")));
                lines.push(mps_kv("nc cycles", &(*cycles).max(1).to_string()));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &ir));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::Pitt {
                e_start_v,
                e_end_v,
                step_v,
                step_duration_s,
                i_cutoff_a,
                relax_duration_s,
                advanced,
            } => {
                let ir = resolve_i_range(advanced, select_mps_ascii_i_range(i_cutoff_a.abs()));
                lines.push("Potentiostatic Intermittent Titration Technique".to_string());
                lines.push(mps_kv("Ei (V)", &format!("{e_start_v:.3}")));
                lines.push(mps_kv("Ef (V)", &format!("{e_end_v:.3}")));
                lines.push(mps_kv("dE (mV)", &format!("{:.2}", step_v.abs() * 1e3)));
                lines.push(mps_kv("ti (h:m:s)", &format_mps_duration(step_duration_s.max(0.1))));
                lines.push(mps_kv("Im", &format!("{:.3}", i_cutoff_a.abs() * 1e3)));
                lines.push(mps_kv("unit Im", "mA"));
                lines.push(mps_kv("tR (h:m:s)", &format_mps_duration(relax_duration_s.max(0.0))));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &ir));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::Zir {
                dc_potential_v,
                amplitude_mv,
                freq_hz,
                comp_level_pct,
                average_n,
                advanced,
            } => {
                let (fv, fu) = format_mps_freq(*freq_hz);
                let ref_str = if advanced.vs_eoc.unwrap_or(dc_potential_v.abs() < 1e-9) {
                    "Eoc"
                } else {
                    "Ref"
                };
                lines.push("ZIR".to_string());
                lines.push(mps_kv("E (V)", &format!("{dc_potential_v:.4}")));
                lines.push(mps_kv("vs.", ref_str));
                lines.push(mps_kv("f", &fv));
                lines.push(mps_kv("unit f", fu));
                lines.push(mps_kv("Va (mV)", &format!("{amplitude_mv:.1}")));
                lines.push(mps_kv("Na", &(*average_n).max(1).to_string()));
                lines.push(mps_kv("Comp. level (%)", &format!("{comp_level_pct:.1}")));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &resolve_i_range(advanced, "Auto")));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::Peis {
                dc_potential_v,
                amplitude_mv,
                f_start_hz,
                f_end_hz,
                points_per_decade,
                vs_eoc,
                advanced,
            } => {
                let (fi_val, fi_unit) = format_mps_freq(*f_start_hz);
                let (ff_val, ff_unit) = format_mps_freq(*f_end_hz);
                let vs_ref = if vs_eoc.or(advanced.vs_eoc).unwrap_or(dc_potential_v.abs() < 1e-9) {
                    "Eoc"
                } else {
                    "Ref"
                };
                lines.push("Potentio Electrochemical Impedance Spectroscopy".to_string());
                lines.push(mps_kv("Mode", "Single sine"));
                lines.push(mps_kv("E (V)", &format!("{dc_potential_v:.4}")));
                lines.push(mps_kv("vs.", vs_ref));
                lines.push(mps_kv("tE (h:m:s)", "00:00:00.0000"));
                lines.push(mps_kv("record", "0"));
                lines.push(mps_kv("dI", "0.000"));
                lines.push(mps_kv("unit dI", "mA"));
                lines.push(mps_kv("dt (s)", "0.000"));
                lines.push(mps_kv("fi", &fi_val));
                lines.push(mps_kv("unit fi", fi_unit));
                lines.push(mps_kv("ff", &ff_val));
                lines.push(mps_kv("unit ff", ff_unit));
                lines.push(mps_kv("Nd", &(*points_per_decade).max(1).to_string()));
                lines.push(mps_kv("Points", "per decade"));
                lines.push(mps_kv("spacing", "Logarithmic"));
                lines.push(mps_kv("Va (mV)", &format!("{amplitude_mv:.1}")));
                lines.push(mps_kv("pw", "0.10"));
                lines.push(mps_kv("Na", "2"));
                lines.push(mps_kv("corr", "0"));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &resolve_i_range(advanced, "Auto")));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
                lines.push(mps_kv("nc cycles", "0"));
                lines.push(mps_kv("goto Ns'", "0"));
                lines.push(mps_kv("nr cycles", "0"));
                lines.push(mps_kv("inc. cycle", "0"));
            }
            ExperimentStep::Geis {
                dc_current_a,
                amplitude_a,
                f_start_hz,
                f_end_hz,
                points_per_decade,
                advanced,
            } => {
                let (fi_val, fi_unit) = format_mps_freq(*f_start_hz);
                let (ff_val, ff_unit) = format_mps_freq(*f_end_hz);
                let i_range = resolve_i_range(
                    advanced,
                    select_mps_ascii_i_range(dc_current_a.abs().max(amplitude_a.abs())),
                );
                lines.push("Galvano Electrochemical Impedance Spectroscopy".to_string());
                lines.push(mps_kv("Mode", "Single sine"));
                lines.push(mps_kv("Is", &format!("{:.3}", dc_current_a * 1e3)));
                lines.push(mps_kv("unit Is", "mA"));
                lines.push(mps_kv("vs.", "<None>"));
                lines.push(mps_kv("tIs (h:m:s)", "00:00:00.0000"));
                lines.push(mps_kv("record", "0"));
                lines.push(mps_kv("dE (mV)", "0.000"));
                lines.push(mps_kv("dt (s)", "0.000"));
                lines.push(mps_kv("fi", &fi_val));
                lines.push(mps_kv("unit fi", fi_unit));
                lines.push(mps_kv("ff", &ff_val));
                lines.push(mps_kv("unit ff", ff_unit));
                lines.push(mps_kv("Nd", &(*points_per_decade).max(1).to_string()));
                lines.push(mps_kv("Points", "per decade"));
                lines.push(mps_kv("spacing", "Logarithmic"));
                lines.push(mps_kv("Ia/Va", "Ia"));
                lines.push(mps_kv("Ia", &format!("{:.3}", amplitude_a.abs() * 1e3)));
                lines.push(mps_kv("unit  Ia", "mA"));
                lines.push(mps_kv("va pourcent", "0.10"));
                lines.push(mps_kv("pw", "0.10"));
                lines.push(mps_kv("Na", "2"));
                lines.push(mps_kv("corr", "0"));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &i_range));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
                lines.push(mps_kv("nc cycles", "0"));
                lines.push(mps_kv("goto Ns'", "0"));
                lines.push(mps_kv("nr cycles", "0"));
                lines.push(mps_kv("inc. cycle", "0"));
            }
            ExperimentStep::MottSchottky {
                e_start_v,
                e_end_v,
                step_count,
                f_start_hz,
                f_end_hz,
                amplitude_mv,
                points_per_decade,
                advanced,
            } => {
                let (fi_val, fi_unit) = format_mps_freq(*f_start_hz);
                let (ff_val, ff_unit) = format_mps_freq(*f_end_hz);
                lines.push("Mott-Schottky".to_string());
                lines.push(mps_kv("Ei (V)", &format!("{e_start_v:.3}")));
                lines.push(mps_kv("Ef (V)", &format!("{e_end_v:.3}")));
                lines.push(mps_kv("N", &(*step_count).max(2).to_string()));
                lines.push(mps_kv("fi", &fi_val));
                lines.push(mps_kv("unit fi", fi_unit));
                lines.push(mps_kv("ff", &ff_val));
                lines.push(mps_kv("unit ff", ff_unit));
                lines.push(mps_kv("Nd", &(*points_per_decade).max(1).to_string()));
                lines.push(mps_kv("Va (mV)", &format!("{amplitude_mv:.1}")));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &resolve_i_range(advanced, "Auto")));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::Dpv {
                e_start_v,
                e_end_v,
                pulse_height_mv,
                pulse_width_ms,
                step_height_mv,
                step_time_ms,
                advanced,
            } => {
                lines.push("Differential Pulse Voltammetry".to_string());
                lines.push(mps_kv("Ei (V)", &format!("{e_start_v:.3}")));
                lines.push(mps_kv("Ef (V)", &format!("{e_end_v:.3}")));
                lines.push(mps_kv("PH (mV)", &format!("{pulse_height_mv:.2}")));
                lines.push(mps_kv("PW (ms)", &format!("{pulse_width_ms:.2}")));
                lines.push(mps_kv("SH (mV)", &format!("{step_height_mv:.2}")));
                lines.push(mps_kv("ST (ms)", &format!("{step_time_ms:.2}")));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &resolve_i_range(advanced, "Auto")));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::Swv {
                e_start_v,
                e_end_v,
                pulse_height_mv,
                pulse_width_ms,
                step_height_mv,
                advanced,
            } => {
                lines.push("Square Wave Voltammetry".to_string());
                lines.push(mps_kv("Ei (V)", &format!("{e_start_v:.3}")));
                lines.push(mps_kv("Ef (V)", &format!("{e_end_v:.3}")));
                lines.push(mps_kv("PH (mV)", &format!("{pulse_height_mv:.2}")));
                lines.push(mps_kv("PW (ms)", &format!("{pulse_width_ms:.2}")));
                lines.push(mps_kv("SH (mV)", &format!("{step_height_mv:.2}")));
                lines.push(mps_kv("E range min (V)", &resolve_e_min(advanced)));
                lines.push(mps_kv("E range max (V)", &resolve_e_max(advanced)));
                lines.push(mps_kv("I Range", &resolve_i_range(advanced, "Auto")));
                lines.push(mps_kv("Bandwidth", &resolve_bw(advanced)));
            }
            ExperimentStep::CustomMps { .. } => {
                return Err(
                    "instErr.MPS_WRITE_FAILED|Custom .mps template must be dispatched directly via LoadSettings"
                        .to_string(),
                );
            }
        }
        lines.push(String::new());
    }

    let mut body = lines.join("\r\n");
    body.push_str("\r\n");
    atomic_write(output_path, |tmp| {
        let mut f = fs::File::create(tmp)?;
        f.write_all(body.as_bytes())?;
        f.flush()?;
        f.sync_all()?;
        Ok(())
    })
    .map_err(|e| format!("instErr.MPS_WRITE_FAILED|{e}"))?;
    Ok(normalized_path)
}

/// Summary parsed from an existing EC-Lab `.mps` template file for direct execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MpsTemplateSummary {
    pub path: String,
    pub file_name: String,
    pub declared_count: usize,
    pub techniques: Vec<String>,
}

/// Inspect any user-provided `.mps` template file and extract its linked technique summary
/// so `LiveWorkbench` can preview and pass it straight to EC-Lab `LoadSettings`.
pub fn inspect_mps_template(path: &Path) -> std::result::Result<MpsTemplateSummary, String> {
    if !path.is_file() {
        return Err(format!(
            "instErr.MPS_WRITE_FAILED|template file not found: {}",
            path.display()
        ));
    }
    let ext_ok = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mps"));
    if !ext_ok {
        return Err(format!(
            "instErr.MPS_WRITE_FAILED|expected .mps file: {}",
            path.display()
        ));
    }
    let (declared_count, specs) = crate::ingest::biologic::parse_mps_sequence(path)
        .map_err(|e| format!("instErr.MPS_WRITE_FAILED|{e}"))?;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("template.mps")
        .to_string();
    let techniques = specs.into_iter().map(|s| s.raw_name).collect();
    Ok(MpsTemplateSummary {
        path: path.to_string_lossy().to_string(),
        file_name,
        declared_count,
        techniques,
    })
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
    /// EC-Lab `MeasureStatus[3]`: 1=EIS capable, 0=No EIS (`None` = unknown, let EC-Lab verify).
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

/// Interpret EC-Lab `MeasureStatus[3]` EIS capability flag.
/// Verified on real BioLogic SP-50e (SN 78020) + EC-Lab 11.61:
/// `Some(1)` = EIS capable, `Some(0)` = No EIS, `None` = unknown (do not falsely lock out).
pub fn parse_measure_status_has_eis(eis_code: Option<i32>) -> bool {
    eis_code != Some(0)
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
        let dev_valid_sn = dev
            .device_serial
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.parse::<i64>().is_ok_and(|n| n > 0))
            .map(String::from);
        if dev.is_online {
            if let Some(ref s) = dev_valid_sn {
                if !serials.contains(s) {
                    serials.push(s.clone());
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

            let ch_valid_sn = ch
                .channel_serial
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.parse::<i64>().is_ok_and(|n| n > 0))
                .map(String::from);

            let ch_online = (dev.is_online || ch_valid_sn.is_some()) && ch.connection_code != Some(1);
            let state = if !ch_online {
                InstrumentState::Disconnected
            } else {
                match ch.status_code {
                    Some(1) | Some(3) => InstrumentState::Running,
                    Some(2) | Some(6) => InstrumentState::Paused,
                    Some(0) | Some(4) | Some(5) | None => InstrumentState::Idle,
                    _ => InstrumentState::Idle,
                }
            };

            if ch_online && dev_valid_sn.is_none() {
                if let Some(ref s) = ch_valid_sn {
                    if !serials.contains(s) {
                        serials.push(s.clone());
                    }
                }
            }

            // Real SP-50e (SN 78020) with EIS reports MeasureStatus[3] == 1.
            let has_eis = parse_measure_status_has_eis(ch.eis_code);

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
                device_serial: dev_valid_sn.clone(),
                channel_serial: ch_valid_sn,
                is_online: Some(ch_online),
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

/// Unconditionally filter EC-Lab `GetDeviceSN` `ModuleSNArray` to only plugged channels
/// (`sn > 0`), preserving their exact 0-based hardware channel index regardless of whether
/// `DeviceSN` itself is `0` (single-channel instruments such as SP-50e report their board
/// S/N in `ModuleSNArray[0]` while `DeviceSN` may be `0`).
pub fn filter_plugged_channel_serials(raw_channel_sns: &[i32]) -> Vec<(u32, String)> {
    raw_channel_sns
        .iter()
        .enumerate()
        .filter_map(|(idx, &sn)| {
            if sn > 0 {
                Some((idx as u32, sn.to_string()))
            } else {
                None
            }
        })
        .collect()
}

/// Return `true` when `GetDeviceType` identifies a software-simulated EC-Lab virtual device.
pub fn is_virtual_eclab_device(device_type: Option<&str>) -> bool {
    device_type.is_some_and(|dt| {
        let lower = dt.trim().to_ascii_lowercase();
        lower.contains("virtual") || lower.contains("demo") || lower.contains("sim")
    })
}

/// Probe up to `max_slots` EC-Lab device indices (`0..max_slots`), stopping early after
/// `max_consecutive_misses` consecutive missing/empty slots (resetting the miss counter whenever
/// a real device is discovered so non-contiguous setups like two SP-50e instruments are all found).
pub fn collect_olecom_devices<F>(
    max_slots: u32,
    max_consecutive_misses: usize,
    mut probe_device: F,
) -> Vec<OleComDiscoveredDevice>
where
    F: FnMut(u32) -> Option<OleComDiscoveredDevice>,
{
    let mut devices = Vec::new();
    let mut consecutive_misses = 0usize;
    let miss_limit = max_consecutive_misses.max(1);
    for dev_idx in 0..max_slots {
        match probe_device(dev_idx) {
            Some(dev) => {
                consecutive_misses = 0;
                devices.push(dev);
            }
            None => {
                consecutive_misses += 1;
                if consecutive_misses >= miss_limit {
                    break;
                }
            }
        }
    }
    devices
}

/// Native Rust Windows COM engine for BioLogic EC-Lab 11.61 (`EClabCOM.EClabExe` / `IEClabExe`).
/// Runs on a dedicated STA thread using `LoadTypeLibEx` + `ITypeInfo::Invoke` (zero PowerShell,
/// zero Python, zero `.unwrap()`). Automatically logs full `HRESULT` (hex) and enumerated
/// `ITypeInfo` method names on any failure for rapid on-site diagnostics.
#[cfg(target_os = "windows")]
mod olecom_native {
    use super::*;
    use std::ffi::c_void;
    use std::mem::ManuallyDrop;
    use std::ptr;
    use windows::core::{BSTR, GUID, HRESULT, IUnknown, Interface, PCWSTR};
    use windows::Win32::Foundation::{S_FALSE, S_OK, VARIANT_BOOL, VARIANT_FALSE};
    use windows::Win32::System::Com::{
        CLSIDFromProgID, CoCreateInstance, CoInitializeEx, CoUninitialize, ITypeInfo, ITypeLib,
        CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, DISPATCH_METHOD, DISPPARAMS, EXCEPINFO,
        FUNCDESC, IMPLTYPEFLAG_FDEFAULT, IMPLTYPEFLAG_FSOURCE, TKIND_COCLASS, TKIND_DISPATCH,
        TKIND_INTERFACE, TYPEATTR, TYPEDESC,
    };
    use windows::Win32::System::Ole::{
        LoadTypeLibEx, SafeArrayAccessData, SafeArrayGetDim, SafeArrayGetElement,
        SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayGetVartype, SafeArrayUnaccessData,
        PARAMFLAG_FOUT, PARAMFLAG_FRETVAL, REGKIND_NONE,
    };
    use windows::Win32::System::Variant::{
        VARENUM, VARIANT, VariantClear, VariantInit, VT_ARRAY, VT_BOOL, VT_BSTR, VT_BYREF, VT_I2,
        VT_I4, VT_INT, VT_PTR, VT_R4, VT_R8, VT_UI4, VT_UINT, VT_VARIANT,
    };

    const ECLAB_PROG_ID: &str = "EClabCOM.EClabExe";

    struct ComStaGuard;
    impl Drop for ComStaGuard {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }

    struct TypeAttrGuard<'a>(&'a ITypeInfo, *mut TYPEATTR);
    impl Drop for TypeAttrGuard<'_> {
        fn drop(&mut self) {
            if !self.1.is_null() {
                unsafe {
                    self.0.ReleaseTypeAttr(self.1);
                }
            }
        }
    }

    struct FuncDescGuard<'a>(&'a ITypeInfo, *mut FUNCDESC);
    impl Drop for FuncDescGuard<'_> {
        fn drop(&mut self) {
            if !self.1.is_null() {
                unsafe {
                    self.0.ReleaseFuncDesc(self.1);
                }
            }
        }
    }

    struct SafeArrayAccessGuard(*const windows::Win32::System::Com::SAFEARRAY);
    impl Drop for SafeArrayAccessGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = SafeArrayUnaccessData(self.0);
                }
            }
        }
    }

    struct OwnedVariant(VARIANT);
    impl OwnedVariant {
        fn new(v: VARIANT) -> Self {
            Self(v)
        }
        fn as_mut_ptr(&mut self) -> *mut VARIANT {
            &mut self.0
        }
        fn get(&self) -> &VARIANT {
            &self.0
        }
    }
    impl Drop for OwnedVariant {
        fn drop(&mut self) {
            unsafe {
                let _ = VariantClear(&mut self.0);
            }
        }
    }

    struct ExcepInfoGuard(EXCEPINFO);
    impl ExcepInfoGuard {
        fn new() -> Self {
            Self(EXCEPINFO::default())
        }
        fn description(&self) -> String {
            let desc = &*self.0.bstrDescription;
            desc.to_string()
        }
    }
    impl Drop for ExcepInfoGuard {
        fn drop(&mut self) {
            unsafe {
                ManuallyDrop::drop(&mut self.0.bstrSource);
                ManuallyDrop::drop(&mut self.0.bstrDescription);
                ManuallyDrop::drop(&mut self.0.bstrHelpFile);
            }
        }
    }

    #[derive(Debug, Clone)]
    struct ParamMeta {
        is_out: bool,
        is_retval: bool,
        pointed_vt: VARENUM,
    }

    #[derive(Debug, Clone)]
    struct FuncMeta {
        name: String,
        memid: i32,
        params: Vec<ParamMeta>,
    }

    #[derive(Debug, Clone)]
    pub enum ComInArg {
        Int(i32),
        Str(String),
    }

    #[derive(Debug, Clone)]
    pub enum ComOutVal {
        Int(i32),
        Float(f64),
        Str(String),
        Bool(bool),
        IntArray(Vec<i32>),
        FloatArray(Vec<f64>),
        Empty,
    }

    impl ComOutVal {
        pub fn as_i32(&self) -> Option<i32> {
            match self {
                Self::Int(v) => Some(*v),
                Self::Float(v) if v.is_finite() => Some(*v as i32),
                Self::Bool(b) => Some(if *b { 1 } else { 0 }),
                _ => None,
            }
        }
        pub fn as_f64(&self) -> Option<f64> {
            match self {
                Self::Float(v) => Some(*v),
                Self::Int(v) => Some(*v as f64),
                _ => None,
            }
        }
        pub fn as_str(&self) -> Option<&str> {
            match self {
                Self::Str(s) => Some(s.as_str()),
                _ => None,
            }
        }
        pub fn as_i32_vec(&self) -> Option<Vec<i32>> {
            match self {
                Self::IntArray(v) => Some(v.clone()),
                Self::FloatArray(v) => Some(v.iter().map(|x| *x as i32).collect()),
                Self::Int(x) => Some(vec![*x]),
                _ => None,
            }
        }
        pub fn as_f64_vec(&self) -> Option<Vec<f64>> {
            match self {
                Self::FloatArray(v) => Some(v.clone()),
                Self::IntArray(v) => Some(v.iter().map(|x| *x as f64).collect()),
                _ => None,
            }
        }
    }

    pub struct ComCallResult {
        pub retval: Option<ComOutVal>,
        pub out_args: Vec<ComOutVal>,
    }

    enum OutSlot {
        I4(i32),
        I2(i16),
        R8(f64),
        Bool(VARIANT_BOOL),
        Bstr(BSTR),
        Var(VARIANT),
    }
    impl Drop for OutSlot {
        fn drop(&mut self) {
            if let Self::Var(ref mut v) = self {
                unsafe {
                    let _ = VariantClear(v);
                }
            }
        }
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn hr_hex(hr: HRESULT) -> String {
        format!("0x{:08X}", hr.0 as u32)
    }

    pub fn run_on_sta_thread<T, F>(f: F) -> std::result::Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce() -> std::result::Result<T, String> + Send + 'static,
    {
        let handle = std::thread::Builder::new()
            .name("eclab-com-sta".to_string())
            .spawn(move || {
                let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                if hr != S_OK && hr != S_FALSE {
                    let msg = format!(
                        "instErr.OLECOM_UNAVAILABLE|CoInitializeEx(STA) failed (HRESULT={})",
                        hr_hex(hr)
                    );
                    crate::logger::log_error(
                        crate::logger::LogCategory::Instrument,
                        None,
                        msg.clone(),
                        None,
                    );
                    return Err(msg);
                }
                let _guard = ComStaGuard;
                f()
            })
            .map_err(|e| format!("instErr.WORKER_SPAWN_FAILED|STA thread spawn failed: {e}"))?;
        handle
            .join()
            .map_err(|_| "instErr.OLECOM_UNAVAILABLE|STA COM thread panicked".to_string())?
    }

    unsafe fn unwrap_pointed_vt(td: &TYPEDESC) -> VARENUM {
        let mut cur = td;
        for _ in 0..4 {
            if cur.vt == VT_PTR && !unsafe { cur.Anonymous.lptdesc }.is_null() {
                cur = unsafe { &*cur.Anonymous.lptdesc };
            } else {
                break;
            }
        }
        cur.vt
    }

    unsafe fn extract_safearray(psa: *const windows::Win32::System::Com::SAFEARRAY) -> ComOutVal {
        if psa.is_null() {
            return ComOutVal::Empty;
        }
        let dims = unsafe { SafeArrayGetDim(psa) };
        if dims == 0 {
            return ComOutVal::Empty;
        }
        let Ok(lb) = (unsafe { SafeArrayGetLBound(psa, 1) }) else {
            return ComOutVal::Empty;
        };
        let Ok(ub) = (unsafe { SafeArrayGetUBound(psa, 1) }) else {
            return ComOutVal::Empty;
        };
        if ub < lb {
            return ComOutVal::IntArray(Vec::new());
        }
        let len = (ub - lb + 1) as usize;
        let vt = unsafe { SafeArrayGetVartype(psa) }.unwrap_or(VT_VARIANT);

        if vt == VT_I4 || vt == VT_UI4 || vt == VT_INT || vt == VT_UINT {
            let mut data_ptr: *mut c_void = ptr::null_mut();
            if unsafe { SafeArrayAccessData(psa, &mut data_ptr) }.is_ok() && !data_ptr.is_null() {
                let _guard = SafeArrayAccessGuard(psa);
                let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const i32, len) };
                return ComOutVal::IntArray(slice.to_vec());
            }
            let mut out = Vec::with_capacity(len);
            for i in lb..=ub {
                let mut val = 0i32;
                let _ = unsafe { SafeArrayGetElement(psa, &i, &mut val as *mut i32 as *mut c_void) };
                out.push(val);
            }
            return ComOutVal::IntArray(out);
        }

        if vt == VT_I2 {
            let mut data_ptr: *mut c_void = ptr::null_mut();
            if unsafe { SafeArrayAccessData(psa, &mut data_ptr) }.is_ok() && !data_ptr.is_null() {
                let _guard = SafeArrayAccessGuard(psa);
                let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const i16, len) };
                return ComOutVal::IntArray(slice.iter().map(|&x| i32::from(x)).collect());
            }
            return ComOutVal::Empty;
        }

        if vt == VT_R8 {
            let mut data_ptr: *mut c_void = ptr::null_mut();
            if unsafe { SafeArrayAccessData(psa, &mut data_ptr) }.is_ok() && !data_ptr.is_null() {
                let _guard = SafeArrayAccessGuard(psa);
                let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const f64, len) };
                return ComOutVal::FloatArray(slice.to_vec());
            }
            let mut out = Vec::with_capacity(len);
            for i in lb..=ub {
                let mut val = 0f64;
                let _ = unsafe { SafeArrayGetElement(psa, &i, &mut val as *mut f64 as *mut c_void) };
                out.push(val);
            }
            return ComOutVal::FloatArray(out);
        }

        if vt == VT_R4 {
            let mut data_ptr: *mut c_void = ptr::null_mut();
            if unsafe { SafeArrayAccessData(psa, &mut data_ptr) }.is_ok() && !data_ptr.is_null() {
                let _guard = SafeArrayAccessGuard(psa);
                let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const f32, len) };
                return ComOutVal::FloatArray(slice.iter().map(|&x| f64::from(x)).collect());
            }
            return ComOutVal::Empty;
        }

        // Default: VT_VARIANT (or mixed numeric array)
        let mut floats = Vec::with_capacity(len);
        let mut all_ints = true;
        for i in lb..=ub {
            let mut v = OwnedVariant::new(unsafe { VariantInit() });
            if unsafe { SafeArrayGetElement(psa, &i, v.as_mut_ptr() as *mut c_void) }.is_ok() {
                match unsafe { extract_variant(v.get()) } {
                    ComOutVal::Int(x) => floats.push(f64::from(x)),
                    ComOutVal::Float(x) => {
                        all_ints = false;
                        floats.push(x);
                    }
                    ComOutVal::Bool(b) => floats.push(if b { 1.0 } else { 0.0 }),
                    _ => floats.push(0.0),
                }
            }
        }
        if all_ints {
            ComOutVal::IntArray(floats.into_iter().map(|x| x as i32).collect())
        } else {
            ComOutVal::FloatArray(floats)
        }
    }

    unsafe fn extract_variant(var: &VARIANT) -> ComOutVal {
        let inner = unsafe { &*var.Anonymous.Anonymous };
        let vt = inner.vt;
        let is_byref = (vt.0 & VT_BYREF.0) != 0;
        let is_array = (vt.0 & VT_ARRAY.0) != 0;
        let base_vt = VARENUM(vt.0 & !(VT_BYREF.0 | VT_ARRAY.0));

        if is_array {
            let psa = if is_byref {
                let pp = unsafe { inner.Anonymous.pparray };
                if pp.is_null() {
                    ptr::null()
                } else {
                    unsafe { *pp as *const _ }
                }
            } else {
                unsafe { inner.Anonymous.parray as *const _ }
            };
            return unsafe { extract_safearray(psa) };
        }

        if is_byref {
            let ptr_val = unsafe { inner.Anonymous.byref };
            if ptr_val.is_null() {
                return ComOutVal::Empty;
            }
            return match base_vt {
                VT_I4 | VT_UI4 | VT_INT | VT_UINT => {
                    ComOutVal::Int(unsafe { *(ptr_val as *const i32) })
                }
                VT_I2 => ComOutVal::Int(i32::from(unsafe { *(ptr_val as *const i16) })),
                VT_R8 => ComOutVal::Float(unsafe { *(ptr_val as *const f64) }),
                VT_R4 => ComOutVal::Float(f64::from(unsafe { *(ptr_val as *const f32) })),
                VT_BOOL => ComOutVal::Bool(unsafe { *(ptr_val as *const VARIANT_BOOL) } != VARIANT_FALSE),
                VT_BSTR => {
                    let pb = unsafe { &*(ptr_val as *const BSTR) };
                    ComOutVal::Str(pb.to_string())
                }
                VT_VARIANT => unsafe { extract_variant(&*(ptr_val as *const VARIANT)) },
                _ => ComOutVal::Empty,
            };
        }

        match base_vt {
            VT_I4 | VT_UI4 | VT_INT | VT_UINT => ComOutVal::Int(unsafe { inner.Anonymous.lVal }),
            VT_I2 => ComOutVal::Int(i32::from(unsafe { inner.Anonymous.iVal })),
            VT_R8 => ComOutVal::Float(unsafe { inner.Anonymous.dblVal }),
            VT_R4 => ComOutVal::Float(f64::from(unsafe { inner.Anonymous.fltVal })),
            VT_BOOL => ComOutVal::Bool(unsafe { inner.Anonymous.boolVal } != VARIANT_FALSE),
            VT_BSTR => ComOutVal::Str(unsafe { (&*inner.Anonymous.bstrVal).to_string() }),
            _ => ComOutVal::Empty,
        }
    }

    fn inspect_type_info(ti: &ITypeInfo) -> std::result::Result<(GUID, Vec<FuncMeta>), String> {
        let attr_ptr = unsafe { ti.GetTypeAttr() }
            .map_err(|e| format!("GetTypeAttr failed (HRESULT={})", hr_hex(e.code())))?;
        let _attr_guard = TypeAttrGuard(ti, attr_ptr);
        let attr = unsafe { &*attr_ptr };
        let iid = attr.guid;
        let mut funcs = Vec::with_capacity(usize::from(attr.cFuncs));

        for idx in 0..attr.cFuncs {
            let Ok(fd_ptr) = (unsafe { ti.GetFuncDesc(u32::from(idx)) }) else {
                continue;
            };
            let _fd_guard = FuncDescGuard(ti, fd_ptr);
            let fd = unsafe { &*fd_ptr };
            let mut bname = BSTR::default();
            let mut help_ctx = 0u32;
            if unsafe { ti.GetDocumentation(fd.memid, Some(&mut bname), None, &mut help_ctx, None) }
                .is_err()
            {
                continue;
            }
            let name = bname.to_string();
            let param_count = fd.cParams.max(0) as usize;
            let mut params = Vec::with_capacity(param_count);
            if param_count > 0 && !fd.lprgelemdescParam.is_null() {
                let slice = unsafe { std::slice::from_raw_parts(fd.lprgelemdescParam, param_count) };
                for elem in slice {
                    let pflags = unsafe { elem.Anonymous.paramdesc.wParamFlags.0 };
                    let is_out = (pflags & PARAMFLAG_FOUT.0) != 0;
                    let is_retval = (pflags & PARAMFLAG_FRETVAL.0) != 0;
                    let pointed_vt = unsafe { unwrap_pointed_vt(&elem.tdesc) };
                    params.push(ParamMeta {
                        is_out,
                        is_retval,
                        pointed_vt,
                    });
                }
            }
            funcs.push(FuncMeta {
                name,
                memid: fd.memid,
                params,
            });
        }
        Ok((iid, funcs))
    }

    fn resolve_interface_type_info(
        typelib: &ITypeLib,
        clsid: &GUID,
    ) -> std::result::Result<(ITypeInfo, GUID, Vec<FuncMeta>), String> {
        let count = unsafe { typelib.GetTypeInfoCount() };

        // Pass 1: locate coclass matching CLSID (or name containing "EClabExe") -> default interface
        for i in 0..count {
            let Ok(ti) = (unsafe { typelib.GetTypeInfo(i) }) else {
                continue;
            };
            let Ok(attr_ptr) = (unsafe { ti.GetTypeAttr() }) else {
                continue;
            };
            let _attr_guard = TypeAttrGuard(&ti, attr_ptr);
            let attr = unsafe { &*attr_ptr };
            if attr.typekind != TKIND_COCLASS {
                continue;
            }
            let mut cname = BSTR::default();
            let mut help_ctx = 0u32;
            let _ = unsafe { ti.GetDocumentation(-1, Some(&mut cname), None, &mut help_ctx, None) };
            let name_matches = cname.to_string().to_ascii_lowercase().contains("eclabexe");
            if attr.guid != *clsid && !name_matches {
                continue;
            }
            for j in 0..attr.cImplTypes {
                let flags = unsafe { ti.GetImplTypeFlags(u32::from(j)) }
                    .map(|f| f.0)
                    .unwrap_or(0);
                if (flags & IMPLTYPEFLAG_FDEFAULT.0) != 0 && (flags & IMPLTYPEFLAG_FSOURCE.0) == 0 {
                    if let Ok(href) = unsafe { ti.GetRefTypeOfImplType(u32::from(j)) } {
                        if let Ok(ref_ti) = unsafe { ti.GetRefTypeInfo(href) } {
                            if let Ok((iid, funcs)) = inspect_type_info(&ref_ti) {
                                if !funcs.is_empty() {
                                    return Ok((ref_ti, iid, funcs));
                                }
                            }
                        }
                    }
                }
            }
        }

        // Pass 2: locate interface/dispinterface named IEClabExe or exposing GetDeviceSN
        let mut fallback_hit: Option<(ITypeInfo, GUID, Vec<FuncMeta>)> = None;
        for i in 0..count {
            let Ok(ti) = (unsafe { typelib.GetTypeInfo(i) }) else {
                continue;
            };
            let Ok(attr_ptr) = (unsafe { ti.GetTypeAttr() }) else {
                continue;
            };
            let kind = unsafe { (*attr_ptr).typekind };
            unsafe {
                ti.ReleaseTypeAttr(attr_ptr);
            }
            if kind != TKIND_INTERFACE && kind != TKIND_DISPATCH {
                continue;
            }
            let mut tname = BSTR::default();
            let mut help_ctx = 0u32;
            let _ = unsafe { ti.GetDocumentation(-1, Some(&mut tname), None, &mut help_ctx, None) };
            let Ok((iid, funcs)) = inspect_type_info(&ti) else {
                continue;
            };
            if tname.to_string().eq_ignore_ascii_case("IEClabExe") {
                return Ok((ti, iid, funcs));
            }
            if fallback_hit.is_none()
                && funcs
                    .iter()
                    .any(|f| f.name.eq_ignore_ascii_case("GetDeviceSN"))
            {
                fallback_hit = Some((ti, iid, funcs));
            }
        }

        fallback_hit.ok_or_else(|| {
            "instErr.OLECOM_UNAVAILABLE|IEClabExe interface with GetDeviceSN not found in EC-Lab TypeLib"
                .to_string()
        })
    }

    pub struct OleComSession {
        iface: IUnknown,
        type_info: ITypeInfo,
        funcs: Vec<FuncMeta>,
        pub available_methods: Vec<String>,
    }

    impl OleComSession {
        pub fn connect(eclab_exe_path: Option<&str>) -> std::result::Result<Self, String> {
            let prog_w = to_wide_null(ECLAB_PROG_ID);
            let clsid = unsafe { CLSIDFromProgID(PCWSTR(prog_w.as_ptr())) }.map_err(|e| {
                let msg = format!(
                    "instErr.OLECOM_UNAVAILABLE|CLSIDFromProgID({ECLAB_PROG_ID}) failed (HRESULT={})",
                    hr_hex(e.code())
                );
                crate::logger::log_error(
                    crate::logger::LogCategory::Instrument,
                    None,
                    msg.clone(),
                    None,
                );
                msg
            })?;

            // Cross-process COM marshaling attaches directly to the running 32-bit EClab.exe server.
            let unk: IUnknown =
                unsafe { CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER) }.map_err(|e| {
                    let msg = format!(
                        "instErr.OLECOM_UNAVAILABLE|CoCreateInstance(CLSCTX_LOCAL_SERVER) failed (HRESULT={})",
                        hr_hex(e.code())
                    );
                    crate::logger::log_error(
                        crate::logger::LogCategory::Instrument,
                        None,
                        msg.clone(),
                        None,
                    );
                    msg
                })?;

            let exe_candidate = eclab_exe_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .or_else(|| {
                    let p = probe_biologic_environment(None, None);
                    p.detected_eclab_exe.or(p.olecom_registered_server_path)
                })
                .ok_or_else(|| {
                    "instErr.OLECOM_ECLAB_NOT_FOUND|EClab.exe path unavailable for LoadTypeLibEx"
                        .to_string()
                })?;

            let validated_exe = validate_eclab_exe_path(&exe_candidate)?;
            let exe_w = to_wide_null(&validated_exe.to_string_lossy());
            let typelib: ITypeLib =
                unsafe { LoadTypeLibEx(PCWSTR(exe_w.as_ptr()), REGKIND_NONE) }.map_err(|e| {
                    let msg = format!(
                        "instErr.OLECOM_UNAVAILABLE|LoadTypeLibEx({}) failed (HRESULT={})",
                        validated_exe.display(),
                        hr_hex(e.code())
                    );
                    crate::logger::log_error(
                        crate::logger::LogCategory::Instrument,
                        None,
                        msg.clone(),
                        None,
                    );
                    msg
                })?;

            let (type_info, iid, funcs) = resolve_interface_type_info(&typelib, &clsid)?;
            let available_methods: Vec<String> = funcs.iter().map(|f| f.name.clone()).collect();

            let mut raw_iface: *mut c_void = ptr::null_mut();
            let qi_hr = unsafe { unk.query(&iid, &mut raw_iface) };
            let iface = if qi_hr.is_ok() && !raw_iface.is_null() {
                unsafe { IUnknown::from_raw(raw_iface) }
            } else {
                crate::logger::log_warn(
                    crate::logger::LogCategory::Instrument,
                    None,
                    format!(
                        "QueryInterface(IEClabExe {:?}) returned HRESULT={}, falling back to IUnknown pointer",
                        iid,
                        hr_hex(qi_hr)
                    ),
                    Some(format!("ITypeInfo methods=[{}]", available_methods.join(", "))),
                );
                unk
            };

            Ok(Self {
                iface,
                type_info,
                funcs,
                available_methods,
            })
        }

        pub fn method_in_param_count(&self, name: &str) -> Option<usize> {
            self.funcs
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case(name))
                .map(|m| m.params.iter().filter(|p| !p.is_out && !p.is_retval).count())
        }

        pub fn describe_method_signature(&self, name: &str) -> String {
            let Some(meta) = self.funcs.iter().find(|f| f.name.eq_ignore_ascii_case(name)) else {
                return format!("{name}(<not found>)");
            };
            let parts: Vec<String> = meta
                .params
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let role = match (p.is_out, p.is_retval) {
                        (_, true) => "retval",
                        (true, false) => "out",
                        (false, false) => "in",
                    };
                    format!("p{i}:{role}(vt={})", p.pointed_vt.0)
                })
                .collect();
            format!("{}({})", meta.name, parts.join(", "))
        }

        pub fn invoke_method(
            &self,
            name: &str,
            in_args: &[ComInArg],
        ) -> std::result::Result<ComCallResult, String> {
            let Some(meta) = self.funcs.iter().find(|f| f.name.eq_ignore_ascii_case(name)) else {
                let methods_str = self.available_methods.join(", ");
                crate::logger::log_error(
                    crate::logger::LogCategory::Instrument,
                    None,
                    format!("EC-Lab OLE-COM method '{name}' not found in ITypeInfo"),
                    Some(format!("ITypeInfo methods=[{methods_str}]")),
                );
                return Err(format!(
                    "instErr.OLECOM_UNAVAILABLE|method '{name}' not found in ITypeInfo"
                ));
            };

            let mut out_slots: Vec<Box<OutSlot>> = Vec::new();
            let mut out_slot_indices: Vec<usize> = Vec::new();
            let mut raw_args: Vec<VARIANT> = Vec::new();
            let mut in_cursor = 0usize;

            struct OwnedVariantVec(Vec<VARIANT>);
            impl Drop for OwnedVariantVec {
                fn drop(&mut self) {
                    for v in &mut self.0 {
                        unsafe {
                            let _ = VariantClear(v);
                        }
                    }
                }
            }

            for pm in &meta.params {
                if pm.is_retval {
                    continue;
                }
                if pm.is_out {
                    let slot_idx = out_slots.len();
                    let mut v = unsafe { VariantInit() };
                    let inner = unsafe { &mut *v.Anonymous.Anonymous };
                    match pm.pointed_vt {
                        VT_I4 | VT_UI4 | VT_INT | VT_UINT => {
                            let mut b = Box::new(OutSlot::I4(0));
                            let OutSlot::I4(ref mut x) = *b else {
                                return Err("instErr.OLECOM_UNAVAILABLE|internal slot error".to_string());
                            };
                            inner.vt = VARENUM(VT_BYREF.0 | VT_I4.0);
                            inner.Anonymous.plVal = x as *mut i32;
                            out_slots.push(b);
                        }
                        VT_I2 => {
                            let mut b = Box::new(OutSlot::I2(0));
                            let OutSlot::I2(ref mut x) = *b else {
                                return Err("instErr.OLECOM_UNAVAILABLE|internal slot error".to_string());
                            };
                            inner.vt = VARENUM(VT_BYREF.0 | VT_I2.0);
                            inner.Anonymous.piVal = x as *mut i16;
                            out_slots.push(b);
                        }
                        VT_R8 => {
                            let mut b = Box::new(OutSlot::R8(0.0));
                            let OutSlot::R8(ref mut x) = *b else {
                                return Err("instErr.OLECOM_UNAVAILABLE|internal slot error".to_string());
                            };
                            inner.vt = VARENUM(VT_BYREF.0 | VT_R8.0);
                            inner.Anonymous.pdblVal = x as *mut f64;
                            out_slots.push(b);
                        }
                        VT_BOOL => {
                            let mut b = Box::new(OutSlot::Bool(VARIANT_FALSE));
                            let OutSlot::Bool(ref mut x) = *b else {
                                return Err("instErr.OLECOM_UNAVAILABLE|internal slot error".to_string());
                            };
                            inner.vt = VARENUM(VT_BYREF.0 | VT_BOOL.0);
                            inner.Anonymous.pboolVal = x as *mut VARIANT_BOOL;
                            out_slots.push(b);
                        }
                        VT_BSTR => {
                            let mut b = Box::new(OutSlot::Bstr(BSTR::default()));
                            let OutSlot::Bstr(ref mut x) = *b else {
                                return Err("instErr.OLECOM_UNAVAILABLE|internal slot error".to_string());
                            };
                            inner.vt = VARENUM(VT_BYREF.0 | VT_BSTR.0);
                            inner.Anonymous.pbstrVal = x as *mut BSTR;
                            out_slots.push(b);
                        }
                        _ => {
                            let mut b = Box::new(OutSlot::Var(unsafe { VariantInit() }));
                            let OutSlot::Var(ref mut x) = *b else {
                                return Err("instErr.OLECOM_UNAVAILABLE|internal slot error".to_string());
                            };
                            inner.vt = VARENUM(VT_BYREF.0 | VT_VARIANT.0);
                            inner.Anonymous.pvarVal = x as *mut VARIANT;
                            out_slots.push(b);
                        }
                    }
                    out_slot_indices.push(slot_idx);
                    raw_args.push(v);
                } else {
                    let arg = in_args.get(in_cursor).ok_or_else(|| {
                        format!(
                            "instErr.OLECOM_UNAVAILABLE|missing input arg #{in_cursor} for {name}"
                        )
                    })?;
                    in_cursor += 1;
                    let mut v = unsafe { VariantInit() };
                    let inner = unsafe { &mut *v.Anonymous.Anonymous };
                    match arg {
                        ComInArg::Int(val) => {
                            inner.vt = VT_I4;
                            inner.Anonymous.lVal = *val;
                        }
                        ComInArg::Str(s) => {
                            inner.vt = VT_BSTR;
                            inner.Anonymous.bstrVal = ManuallyDrop::new(BSTR::from(s.as_str()));
                        }
                    }
                    raw_args.push(v);
                }
            }

            // COM DISPPARAMS expects arguments in reverse declaration order.
            raw_args.reverse();
            let mut rgvarg = OwnedVariantVec(raw_args);
            let mut dispparams = DISPPARAMS {
                rgvarg: if rgvarg.0.is_empty() {
                    ptr::null_mut()
                } else {
                    rgvarg.0.as_mut_ptr()
                },
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: rgvarg.0.len() as u32,
                cNamedArgs: 0,
            };

            let mut var_result = OwnedVariant::new(unsafe { VariantInit() });
            let mut excep = ExcepInfoGuard::new();
            let mut arg_err = 0u32;

            let call_res = unsafe {
                self.type_info.Invoke(
                    self.iface.as_raw(),
                    meta.memid,
                    DISPATCH_METHOD,
                    &mut dispparams,
                    var_result.as_mut_ptr(),
                    &mut excep.0,
                    &mut arg_err,
                )
            };

            if let Err(e) = call_res {
                let hr = hr_hex(e.code());
                let desc = excep.description();
                let methods_str = self.available_methods.join(", ");
                crate::logger::log_error(
                    crate::logger::LogCategory::Instrument,
                    None,
                    format!(
                        "EC-Lab OLE-COM '{name}' failed (HRESULT={hr}, argErr={arg_err})"
                    ),
                    Some(format!(
                        "excep_desc={desc}; scode=0x{:08X}; ITypeInfo methods=[{methods_str}]",
                        excep.0.scode as u32
                    )),
                );
                return Err(format!(
                    "instErr.OLECOM_UNAVAILABLE|{name} failed (HRESULT={hr}, argErr={arg_err})"
                ));
            }

            let retval_val = unsafe { extract_variant(var_result.get()) };
            let retval = if matches!(retval_val, ComOutVal::Empty) {
                None
            } else {
                Some(retval_val)
            };

            let mut out_args = Vec::with_capacity(out_slot_indices.len());
            for idx in out_slot_indices {
                if let Some(slot) = out_slots.get(idx) {
                    let val = match &**slot {
                        OutSlot::I4(x) => ComOutVal::Int(*x),
                        OutSlot::I2(x) => ComOutVal::Int(i32::from(*x)),
                        OutSlot::R8(x) => ComOutVal::Float(*x),
                        OutSlot::Bool(b) => ComOutVal::Bool(*b != VARIANT_FALSE),
                        OutSlot::Bstr(b) => ComOutVal::Str(b.to_string()),
                        OutSlot::Var(v) => unsafe { extract_variant(v) },
                    };
                    out_args.push(val);
                }
            }

            Ok(ComCallResult { retval, out_args })
        }
    }
}

/// Attach to the running interactive BioLogic EC-Lab 11.61 COM server (`EClabCOM.EClabExe`)
/// via native Rust Windows COM (`LoadTypeLibEx` + `ITypeInfo::Invoke` on a dedicated STA thread)
/// and query real devices, serial numbers, exact channel counts, and live status.
#[cfg(target_os = "windows")]
pub fn query_biologic_olecom_capabilities(
    eclab_exe_path: Option<&str>,
) -> std::result::Result<DeviceCapabilities, String> {
    let exe_owned = eclab_exe_path.map(String::from);
    let t0 = Instant::now();
    let payload = olecom_native::run_on_sta_thread(move || {
        let sess = olecom_native::OleComSession::connect(exe_owned.as_deref())?;
        // Disable popup windows when supported (ignored on EC-Lab v11.50 where absent).
        let _ = sess.invoke_method("EnableMessagesWindows", &[olecom_native::ComInArg::Int(0)]);

        let mut first_err: Option<String> = None;
        let devices = collect_olecom_devices(8, 2, |dev_idx| {
            let res = match sess.invoke_method(
                "GetDeviceSN",
                &[olecom_native::ComInArg::Int(dev_idx as i32)],
            ) {
                Ok(r) => r,
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                    return None;
                }
            };
            let dev_sn = res.out_args.first().and_then(|v| v.as_i32()).unwrap_or(0);
            let ch_sns = res
                .out_args
                .get(1)
                .and_then(|v| v.as_i32_vec())
                .unwrap_or_default();
            let ok_code = res
                .out_args
                .get(2)
                .and_then(|v| v.as_i32())
                .or_else(|| res.retval.as_ref().and_then(|v| v.as_i32()))
                .unwrap_or(0);
            if ok_code != 1 {
                return None;
            }

            let device_type = sess
                .invoke_method(
                    "GetDeviceType",
                    &[olecom_native::ComInArg::Int(dev_idx as i32)],
                )
                .ok()
                .and_then(|dt| {
                    let dt_ok = dt
                        .out_args
                        .get(1)
                        .and_then(|v| v.as_i32())
                        .or_else(|| dt.retval.as_ref().and_then(|v| v.as_i32()))
                        .unwrap_or(1);
                    if dt_ok == 1 {
                        dt.out_args
                            .first()
                            .and_then(|v| v.as_str())
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                    } else {
                        None
                    }
                });

            let test_conn_ok = sess
                .invoke_method(
                    "TestConnection",
                    &[olecom_native::ComInArg::Int(dev_idx as i32)],
                )
                .ok()
                .and_then(|tc| {
                    tc.retval
                        .as_ref()
                        .and_then(|v| v.as_i32())
                        .or_else(|| tc.out_args.last().and_then(|v| v.as_i32()))
                });

            let _ = crate::logger::log_debug(
                crate::logger::LogCategory::Instrument,
                None,
                format!(
                    "OLE-COM GetDeviceSN(dev={dev_idx}): ok={ok_code}, dev_sn={dev_sn}, type={device_type:?}, test_conn={test_conn_ok:?}, raw_slots={}",
                    ch_sns.len()
                ),
                Some(format!("ModuleSNArray={ch_sns:?}")),
            );

            // Always filter out empty slots (<= 0) BEFORE calling MeasureStatus to avoid ~15s timeouts.
            let plugged = filter_plugged_channel_serials(&ch_sns);
            let mut ch_list = Vec::with_capacity(plugged.len());

            if !plugged.is_empty() {
                for (ch_idx, sn_str) in plugged {
                    let (mut st_code, mut eis_code, mut conn_code) = (None, None, None);
                    if let Ok(ms_res) = sess.invoke_method(
                        "MeasureStatus",
                        &[
                            olecom_native::ComInArg::Int(dev_idx as i32),
                            olecom_native::ComInArg::Int(ch_idx as i32),
                        ],
                    ) {
                        let ms_ok = ms_res
                            .retval
                            .as_ref()
                            .and_then(|v| v.as_i32())
                            .or_else(|| ms_res.out_args.get(1).and_then(|v| v.as_i32()));
                        if let Some(arr) = ms_res.out_args.first().and_then(|v| v.as_f64_vec()) {
                            let valid_ms = arr.len() >= 32
                                && (ms_ok == Some(1) || arr.iter().any(|&x| x != 0.0));
                            if valid_ms {
                                st_code = Some(arr[0] as i32);
                                eis_code = Some(arr[3] as i32);
                                conn_code = Some(arr[31] as i32);
                            }
                            let _ = crate::logger::log_debug(
                                crate::logger::LogCategory::Instrument,
                                None,
                                format!(
                                    "OLE-COM MeasureStatus(dev={dev_idx}, ch={ch_idx}, sn={sn_str}): ok={ms_ok:?}, len={}, status={st_code:?}, eis={eis_code:?}, conn={conn_code:?}",
                                    arr.len()
                                ),
                                if arr.len() >= 32 {
                                    Some(format!(
                                        "idx0_status={}, idx1_oxred={}, idx2_ocv={}, idx3_eis={}, idx30_safety={}, idx31_conn={}",
                                        arr[0], arr[1], arr[2], arr[3], arr[30], arr[31]
                                    ))
                                } else {
                                    None
                                },
                            );
                        }
                    }
                    if let Ok(ci_res) = sess.invoke_method(
                        "GetChannelInfos",
                        &[
                            olecom_native::ComInArg::Int(dev_idx as i32),
                            olecom_native::ComInArg::Int(ch_idx as i32),
                        ],
                    ) {
                        let _ = crate::logger::log_debug(
                            crate::logger::LogCategory::Instrument,
                            None,
                            format!(
                                "OLE-COM GetChannelInfos(dev={dev_idx}, ch={ch_idx}, sn={sn_str}): retval={:?}, out={:?}",
                                ci_res.retval, ci_res.out_args
                            ),
                            None,
                        );
                    }
                    ch_list.push(OleComDiscoveredChannel {
                        channel_index: ch_idx,
                        channel_serial: Some(sn_str),
                        status_code: st_code,
                        eis_code,
                        connection_code: conn_code,
                    });
                }
            } else if is_virtual_eclab_device(device_type.as_deref()) {
                // Only probe slot 0 for software-simulated virtual EC-Lab devices with all-zero S/Ns.
                if let Ok(ms_res) = sess.invoke_method(
                    "MeasureStatus",
                    &[
                        olecom_native::ComInArg::Int(dev_idx as i32),
                        olecom_native::ComInArg::Int(0),
                    ],
                ) {
                    let ms_ok = ms_res
                        .retval
                        .as_ref()
                        .and_then(|v| v.as_i32())
                        .or_else(|| ms_res.out_args.get(1).and_then(|v| v.as_i32()));
                    if let Some(arr) = ms_res.out_args.first().and_then(|v| v.as_f64_vec()) {
                        let valid_ms = arr.len() >= 32
                            && (ms_ok == Some(1) || arr.iter().any(|&x| x != 0.0));
                        let conn = if valid_ms { Some(arr[31] as i32) } else { Some(1) };
                        let _ = crate::logger::log_debug(
                            crate::logger::LogCategory::Instrument,
                            None,
                            format!(
                                "OLE-COM virtual MeasureStatus(dev={dev_idx}, ch=0): ok={ms_ok:?}, len={}, conn={conn:?}",
                                arr.len()
                            ),
                            None,
                        );
                        if valid_ms && conn != Some(1) {
                            ch_list.push(OleComDiscoveredChannel {
                                channel_index: 0,
                                channel_serial: None,
                                status_code: Some(arr[0] as i32),
                                eis_code: Some(arr[3] as i32),
                                connection_code: conn,
                            });
                        }
                    }
                }
            }

            if ch_list.is_empty() {
                return None;
            }

            let is_online = dev_sn > 0 || test_conn_ok == Some(1) || !ch_list.is_empty();
            Some(OleComDiscoveredDevice {
                device_index: dev_idx,
                device_type,
                device_serial: if dev_sn > 0 {
                    Some(dev_sn.to_string())
                } else {
                    None
                },
                is_online,
                channels: ch_list,
            })
        });

        if devices.is_empty() {
            if let Some(err) = first_err {
                return Err(err);
            }
        }

        Ok(OleComDiscoveryPayload {
            ok: true,
            error: None,
            devices,
        })
    })?;

    let elapsed = t0.elapsed().as_secs_f64() * 1e3;
    let caps = build_olecom_capabilities_from_discovery(&payload).map_err(|e| {
        crate::logger::log_error(
            crate::logger::LogCategory::Instrument,
            Some(elapsed),
            format!("BioLogic OLE-COM discovery rejected: {e}"),
            Some(format!("devices={}", payload.devices.len())),
        );
        e
    })?;
    crate::logger::log_info(
        crate::logger::LogCategory::Instrument,
        Some(elapsed),
        format!(
            "BioLogic OLE-COM discovered {} ({} real ch via native COM)",
            caps.model,
            caps.channels.len()
        ),
        None,
    );
    Ok(caps)
}

#[cfg(not(target_os = "windows"))]
pub fn query_biologic_olecom_capabilities(
    _eclab_exe_path: Option<&str>,
) -> std::result::Result<DeviceCapabilities, String> {
    crate::logger::log_warn(
        crate::logger::LogCategory::Instrument,
        None,
        "BioLogic OLE-COM discovery rejected on non-Windows host".to_string(),
        None,
    );
    Err("instErr.OLECOM_WINDOWS_ONLY".to_string())
}

/// Dispatch an EC-Lab 11.61 OLE-COM command (`start` | `stop`) to a specific real
/// `(device_index, hardware_channel_index)` via native Rust Windows COM (`ITypeInfo::Invoke`
/// on a dedicated STA thread). Zero PowerShell, zero Python, zero shell injection.
#[cfg(target_os = "windows")]
pub fn dispatch_biologic_olecom_action(
    action: &str,
    device_index: u32,
    hardware_channel_index: u32,
    mps_path: Option<&Path>,
    output_mpr_path: Option<&Path>,
    eclab_exe_path: Option<&str>,
) -> std::result::Result<(), String> {
    let action_owned = action.to_string();
    let (mps_owned, mps_size_bytes) = match mps_path {
        Some(p) => {
            let norm = normalize_windows_com_path(p)?;
            let sz = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            if action_owned == "start" && (!p.is_file() || sz == 0) {
                return Err(format!(
                    "instErr.MPS_WRITE_FAILED|settings file missing or empty: {norm}"
                ));
            }
            (Some(norm), Some(sz))
        }
        None => (None, None),
    };
    let out_mpr_owned = match output_mpr_path {
        Some(p) => {
            if let Some(parent) = p.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("instErr.OLECOM_UNAVAILABLE|cannot create output dir: {e}")
                    })?;
                }
            }
            Some(normalize_windows_com_path(p)?)
        }
        None => None,
    };
    let exe_owned = eclab_exe_path.map(String::from);
    let t0 = Instant::now();

    let res = olecom_native::run_on_sta_thread(move || {
        let sess = olecom_native::OleComSession::connect(exe_owned.as_deref())?;
        let _ = sess.invoke_method("EnableMessagesWindows", &[olecom_native::ComInArg::Int(0)]);

        let dev_arg = olecom_native::ComInArg::Int(device_index as i32);
        let ch_arg = olecom_native::ComInArg::Int(hardware_channel_index as i32);

        // Pre-dispatch DEBUG telemetry: versions, channel list, channel infos, ITypeInfo signatures, paths.
        let sw_ver_summary = sess
            .invoke_method("GetSoftwareVersion", &[])
            .ok()
            .map(|r| format!("retval={:?}, out={:?}", r.retval, r.out_args));
        let ch_list_args = if sess.method_in_param_count("GetDeviceChannelList") == Some(1) {
            vec![dev_arg.clone()]
        } else {
            Vec::new()
        };
        let ch_list_summary = sess
            .invoke_method("GetDeviceChannelList", &ch_list_args)
            .ok()
            .map(|r| format!("retval={:?}, out={:?}", r.retval, r.out_args));
        let ch_infos_summary = sess
            .invoke_method("GetChannelInfos", &[dev_arg.clone(), ch_arg.clone()])
            .ok()
            .map(|r| format!("retval={:?}, out={:?}", r.retval, r.out_args));
        let sig_select_dev = sess.describe_method_signature("SelectDevice");
        let sig_select_ch = sess.describe_method_signature("SelectChannel");
        let sig_load = sess.describe_method_signature("LoadSettings");
        let sig_run = sess.describe_method_signature("RunChannel");
        let sig_stop = sess.describe_method_signature("StopChannel");

        let _ = crate::logger::log_debug(
            crate::logger::LogCategory::Instrument,
            None,
            format!(
                "OLE-COM pre-dispatch '{action_owned}' (dev={device_index}, ch={hardware_channel_index}, mps_bytes={mps_size_bytes:?})"
            ),
            Some(format!(
                "mps={mps_owned:?}\nout_mpr={out_mpr_owned:?}\nGetSoftwareVersion={sw_ver_summary:?}\nGetDeviceChannelList={ch_list_summary:?}\nGetChannelInfos={ch_infos_summary:?}\nsigs=[{sig_select_dev}; {sig_select_ch}; {sig_load}; {sig_run}; {sig_stop}]"
            )),
        );

        let query_status_code = || -> Option<i32> {
            let ms_res = sess
                .invoke_method("MeasureStatus", &[dev_arg.clone(), ch_arg.clone()])
                .ok()?;
            let arr = ms_res.out_args.first().and_then(|v| v.as_f64_vec())?;
            if arr.len() >= 32 {
                Some(arr[0] as i32)
            } else {
                None
            }
        };

        let invoke_checked = |method: &str,
                              args: &[olecom_native::ComInArg]|
         -> std::result::Result<(), String> {
            let mut last_code = 0i32;
            let mut last_raw = String::new();
            for attempt in 0..2 {
                let r = sess.invoke_method(method, args)?;
                let rc = extract_olecom_status_code(
                    r.retval.as_ref().and_then(|v| v.as_i32()),
                    r.out_args.last().and_then(|v| v.as_i32()),
                );
                last_raw = format!("retval={:?}, out_args={:?}", r.retval, r.out_args);
                let _ = crate::logger::log_debug(
                    crate::logger::LogCategory::Instrument,
                    None,
                    format!(
                        "OLE-COM '{method}' attempt {} -> rc={rc} (dev={device_index}, ch={hardware_channel_index})",
                        attempt + 1
                    ),
                    Some(last_raw.clone()),
                );
                if rc == 1 {
                    return Ok(());
                }
                last_code = rc;
                if attempt == 0 {
                    thread::sleep(Duration::from_millis(250));
                }
            }
            let sig = sess.describe_method_signature(method);
            let methods_str = sess.available_methods.join(", ");
            let _ = crate::logger::log_error(
                crate::logger::LogCategory::Instrument,
                None,
                format!(
                    "BioLogic OLE-COM '{method}' returned code {last_code} (dev={device_index}, ch={hardware_channel_index})"
                ),
                Some(format!(
                    "sig={sig}; {last_raw}; mps={mps_owned:?}; out_mpr={out_mpr_owned:?}; ITypeInfo methods=[{methods_str}]"
                )),
            );
            Err(format!(
                "instErr.OLECOM_UNAVAILABLE|{method} returned code {last_code} (dev={device_index}, ch={hardware_channel_index})"
            ))
        };

        let select_device_best_effort = || {
            if sess.method_in_param_count("SelectDevice").is_some() {
                if let Ok(sd) = sess.invoke_method("SelectDevice", std::slice::from_ref(&dev_arg)) {
                    let sd_rc = extract_olecom_status_code(
                        sd.retval.as_ref().and_then(|v| v.as_i32()),
                        sd.out_args.last().and_then(|v| v.as_i32()),
                    );
                    let _ = crate::logger::log_debug(
                        crate::logger::LogCategory::Instrument,
                        None,
                        format!("OLE-COM SelectDevice(dev={device_index}) -> rc={sd_rc}"),
                        Some(format!("retval={:?}, out={:?}", sd.retval, sd.out_args)),
                    );
                }
            }
        };

        match action_owned.as_str() {
            "start" => {
                let (Some(mps), Some(out_mpr)) = (mps_owned.as_deref(), out_mpr_owned.as_deref())
                else {
                    return Err(
                        "instErr.OLECOM_UNAVAILABLE|missing mpsPath or outputMprPath".to_string(),
                    );
                };
                select_device_best_effort();
                invoke_checked("SelectChannel", &[dev_arg.clone(), ch_arg.clone()])?;
                // Allow EC-Lab GUI to finish switching active channel before LoadSettings.
                thread::sleep(Duration::from_millis(400));
                invoke_checked(
                    "LoadSettings",
                    &[
                        dev_arg.clone(),
                        ch_arg.clone(),
                        olecom_native::ComInArg::Str(mps.to_string()),
                    ],
                )?;
                thread::sleep(Duration::from_millis(200));
                invoke_checked("SelectChannel", &[dev_arg.clone(), ch_arg.clone()])?;
                thread::sleep(Duration::from_millis(200));
                invoke_checked(
                    "RunChannel",
                    &[
                        dev_arg,
                        ch_arg,
                        olecom_native::ComInArg::Str(out_mpr.to_string()),
                    ],
                )?;
                Ok(())
            }
            "stop" => {
                select_device_best_effort();
                let _ = sess.invoke_method("SelectChannel", &[dev_arg.clone(), ch_arg.clone()]);
                let mut last_code = 0i32;
                let mut last_status = None;
                let mut last_raw = String::new();
                for attempt in 0..2 {
                    let r = sess.invoke_method("StopChannel", &[dev_arg.clone(), ch_arg.clone()])?;
                    let rc = extract_olecom_status_code(
                        r.retval.as_ref().and_then(|v| v.as_i32()),
                        r.out_args.last().and_then(|v| v.as_i32()),
                    );
                    last_raw = format!("retval={:?}, out_args={:?}", r.retval, r.out_args);
                    if rc == 1 {
                        return Ok(());
                    }
                    let st_after = query_status_code();
                    last_code = rc;
                    last_status = st_after;
                    match classify_stop_channel_outcome(rc, st_after) {
                        Ok(StopChannelOutcome::Stopped) => return Ok(()),
                        Ok(StopChannelOutcome::AlreadyStopped) => {
                            let _ = crate::logger::log_info(
                                crate::logger::LogCategory::Instrument,
                                None,
                                format!(
                                    "BioLogic OLE-COM 'StopChannel' returned {rc} but channel is already stopped (status={st_after:?}, dev={device_index}, ch={hardware_channel_index})"
                                ),
                                Some(last_raw),
                            );
                            return Ok(());
                        }
                        Err(_) if attempt == 0 => {
                            thread::sleep(Duration::from_millis(200));
                        }
                        Err(_) => break,
                    }
                }
                let sig = sess.describe_method_signature("StopChannel");
                let methods_str = sess.available_methods.join(", ");
                let _ = crate::logger::log_error(
                    crate::logger::LogCategory::Instrument,
                    None,
                    format!(
                        "BioLogic OLE-COM 'StopChannel' returned code {last_code} (status={last_status:?}, dev={device_index}, ch={hardware_channel_index})"
                    ),
                    Some(format!(
                        "sig={sig}; {last_raw}; ITypeInfo methods=[{methods_str}]"
                    )),
                );
                Err(format!(
                    "instErr.OLECOM_UNAVAILABLE|StopChannel returned code {last_code} (dev={device_index}, ch={hardware_channel_index})"
                ))
            }
            other => Err(format!(
                "instErr.OLECOM_UNAVAILABLE|unsupported action: {other}"
            )),
        }
    });

    let elapsed = t0.elapsed().as_secs_f64() * 1e3;
    match &res {
        Ok(()) => {
            let _ = crate::logger::log_info(
                crate::logger::LogCategory::Instrument,
                Some(elapsed),
                format!(
                    "BioLogic OLE-COM '{action}' dispatched via native COM (dev={device_index}, ch={hardware_channel_index})"
                ),
                None,
            );
        }
        Err(e) => {
            let _ = crate::logger::log_error(
                crate::logger::LogCategory::Instrument,
                Some(elapsed),
                format!(
                    "BioLogic OLE-COM '{action}' failed (dev={device_index}, ch={hardware_channel_index}): {e}"
                ),
                None,
            );
        }
    };
    res
}

#[cfg(not(target_os = "windows"))]
pub fn dispatch_biologic_olecom_action(
    action: &str,
    device_index: u32,
    hardware_channel_index: u32,
    mps_path: Option<&Path>,
    output_mpr_path: Option<&Path>,
    _eclab_exe_path: Option<&str>,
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

/// Real-time telemetry snapshot retrieved from a single EC-Lab hardware channel via native COM.
#[derive(Debug, Clone, Default)]
pub struct OleComChannelTelemetry {
    pub device_index: u32,
    pub hardware_channel_index: u32,
    pub status_code: Option<i32>,
    pub connection_code: Option<i32>,
    pub safety_flag: Option<i32>,
    pub technique_index: Option<i32>,
    pub technique_code: Option<i32>,
    pub cycle_number: Option<u32>,
    pub elapsed_s: f64,
    pub e_we_v: Option<f64>,
    pub current_a: Option<f64>,
    pub charge_mah: Option<f64>,
    pub point_count: usize,
    pub data_file_path: Option<String>,
    pub telemetry_source: String,
}

#[cfg(target_os = "windows")]
fn query_active_data_file_on_session(
    sess: &olecom_native::OleComSession,
    dev_idx: u32,
    ch_idx: u32,
    tech_idx: i32,
) -> Option<String> {
    let dev_arg = olecom_native::ComInArg::Int(dev_idx as i32);
    let ch_arg = olecom_native::ComInArg::Int(ch_idx as i32);
    let mut tech_candidates = vec![tech_idx.max(0)];
    if tech_idx != 0 {
        tech_candidates.push(0);
    }

    for t_i in tech_candidates {
        if let Ok(r) = sess.invoke_method(
            "GetDataFileName",
            &[
                dev_arg.clone(),
                ch_arg.clone(),
                olecom_native::ComInArg::Int(t_i),
            ],
        ) {
            let rc = extract_olecom_status_code(
                r.retval.as_ref().and_then(|v| v.as_i32()),
                r.out_args.get(1).and_then(|v| v.as_i32()),
            );
            if let Some(raw_name) = r.out_args.first().and_then(|v| v.as_str()) {
                let trimmed = raw_name.trim();
                let valid_ext = trimmed.to_ascii_lowercase().ends_with(".mpr")
                    || trimmed.to_ascii_lowercase().ends_with(".mpt");
                if (rc == 1 || valid_ext) && !trimmed.is_empty() && valid_ext {
                    if let Ok(norm) = normalize_windows_com_path(Path::new(trimmed)) {
                        return Some(norm);
                    }
                    return Some(trimmed.to_string());
                }
            }
        }
    }

    // Fallback: GetExperimentInfos(dev, ch) -> out[2]=ExpPath, out[3]=ExpDataFiles
    if let Ok(r) = sess.invoke_method("GetExperimentInfos", &[dev_arg, ch_arg]) {
        let rc = extract_olecom_status_code(
            r.retval.as_ref().and_then(|v| v.as_i32()),
            r.out_args.last().and_then(|v| v.as_i32()),
        );
        if rc == 1 {
            let folder = r
                .out_args
                .get(2)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            if !folder.is_empty() {
                if let Some(single_file) = r.out_args.get(3).and_then(|v| v.as_str()) {
                    let f = single_file.trim();
                    if !f.is_empty() {
                        let joined = Path::new(folder).join(f);
                        if let Ok(norm) = normalize_windows_com_path(&joined) {
                            return Some(norm);
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn poll_single_channel_on_session(
    sess: &olecom_native::OleComSession,
    dev_idx: u32,
    ch_idx: u32,
) -> std::result::Result<OleComChannelTelemetry, String> {
    let dev_arg = olecom_native::ComInArg::Int(dev_idx as i32);
    let ch_arg = olecom_native::ComInArg::Int(ch_idx as i32);

    let ms_res = sess.invoke_method("MeasureStatus", &[dev_arg, ch_arg])?;
    let mut tel = OleComChannelTelemetry {
        device_index: dev_idx,
        hardware_channel_index: ch_idx,
        telemetry_source: "com".to_string(),
        ..Default::default()
    };

    if let Some(arr) = ms_res.out_args.first().and_then(|v| v.as_f64_vec()) {
        if arr.len() >= 32 {
            tel.status_code = Some(arr[0] as i32);
            tel.technique_index = Some(arr[4] as i32);
            tel.technique_code = Some(arr[5] as i32);
            tel.cycle_number = if arr[10].is_finite() && arr[10] >= 0.0 {
                Some(arr[10] as u32)
            } else {
                None
            };
            tel.elapsed_s = if arr[15].is_finite() && arr[15] >= 0.0 {
                arr[15]
            } else {
                0.0
            };
            tel.e_we_v = Some(arr[16]).filter(|v| v.is_finite());
            // MeasureStatus[19] is current in mA or A depending on firmware; store raw if finite
            tel.current_a = Some(arr[19]).filter(|v| v.is_finite());
            tel.charge_mah = Some(arr[20]).filter(|v| v.is_finite());
            tel.point_count = if arr[27].is_finite() && arr[27] > 0.0 {
                arr[27] as usize
            } else {
                0
            };
            tel.safety_flag = Some(arr[30] as i32);
            tel.connection_code = Some(arr[31] as i32);
        }
    }

    // Resolve EC-Lab's REAL active .mpr file path via GetDataFileName (Manual V7 §3.2.8).
    let tech_idx = tel.technique_index.unwrap_or(0);
    tel.data_file_path = query_active_data_file_on_session(sess, dev_idx, ch_idx, tech_idx);

    // Per Manual V7 §3.2.10-3.2.11, MeasureNumberOfPoints & MeasureDcValue take the .mpr file path.
    if let Some(ref data_path) = tel.data_file_path {
        if let Ok(np_res) = sess.invoke_method(
            "MeasureNumberOfPoints",
            &[olecom_native::ComInArg::Str(data_path.clone())],
        ) {
            let n_pts = np_res
                .retval
                .as_ref()
                .and_then(|v| v.as_i32())
                .or_else(|| np_res.out_args.first().and_then(|v| v.as_i32()))
                .unwrap_or(0);
            if n_pts > 0 {
                tel.point_count = n_pts as usize;
                let last_idx = n_pts - 1;
                if let Ok(dc_res) = sess.invoke_method(
                    "MeasureDcValue",
                    &[
                        olecom_native::ComInArg::Str(data_path.clone()),
                        olecom_native::ComInArg::Int(last_idx),
                    ],
                ) {
                    let dc_triple = dc_res
                        .out_args
                        .first()
                        .and_then(|v| v.as_f64_vec())
                        .and_then(|vals| {
                            if vals.len() >= 3 {
                                Some((vals[0], vals[1], vals[2]))
                            } else {
                                None
                            }
                        })
                        .or_else(|| {
                            if dc_res.out_args.len() >= 3 {
                                Some((
                                    dc_res.out_args[0].as_f64()?,
                                    dc_res.out_args[1].as_f64()?,
                                    dc_res.out_args[2].as_f64()?,
                                ))
                            } else {
                                None
                            }
                        });
                    if let Some((t_s, e_v, i_a)) = dc_triple {
                        if t_s.is_finite() && t_s >= 0.0 {
                            tel.elapsed_s = t_s;
                        }
                        if e_v.is_finite() {
                            tel.e_we_v = Some(e_v);
                        }
                        if i_a.is_finite() {
                            tel.current_a = Some(i_a);
                        }
                        tel.telemetry_source = "com+file".to_string();
                    }
                }
            }
        }
    }

    Ok(tel)
}

/// One-shot lookup of EC-Lab's real active `.mpr` file path for `(dev_idx, ch_idx)`.
#[cfg(target_os = "windows")]
pub fn query_biologic_active_data_file(
    dev_idx: u32,
    ch_idx: u32,
    eclab_exe_path: Option<&str>,
) -> Option<String> {
    let exe_owned = eclab_exe_path.map(String::from);
    olecom_native::run_on_sta_thread(move || {
        let sess = olecom_native::OleComSession::connect(exe_owned.as_deref())?;
        let _ = sess.invoke_method("EnableMessagesWindows", &[olecom_native::ComInArg::Int(0)]);
        Ok(query_active_data_file_on_session(&sess, dev_idx, ch_idx, 0))
    })
    .ok()
    .flatten()
}

#[cfg(not(target_os = "windows"))]
pub fn query_biologic_active_data_file(
    _dev_idx: u32,
    _ch_idx: u32,
    _eclab_exe_path: Option<&str>,
) -> Option<String> {
    None
}

/// Spawn a persistent 1 Hz STA COM telemetry thread querying only plugged `(dev_idx, ch_idx)` slots.
/// Reconnects once automatically if EC-Lab restarts or drops the COM reference.
#[cfg(target_os = "windows")]
pub fn spawn_biologic_olecom_telemetry_loop<F>(
    targets: Vec<(u32, u32)>,
    eclab_exe_path: Option<String>,
    stop_flag: Arc<AtomicBool>,
    interval_ms: u64,
    on_tick: F,
) where
    F: Fn(Vec<OleComChannelTelemetry>) + Send + Sync + 'static,
{
    if targets.is_empty() {
        return;
    }
    let sleep_total_ms = interval_ms.clamp(250, 10_000);
    let _ = thread::Builder::new()
        .name("eclab-1hz-telemetry".to_string())
        .spawn(move || {
            let _ = olecom_native::run_on_sta_thread(move || {
                let mut sess_opt =
                    olecom_native::OleComSession::connect(eclab_exe_path.as_deref()).ok();
                if let Some(ref s) = sess_opt {
                    let _ =
                        s.invoke_method("EnableMessagesWindows", &[olecom_native::ComInArg::Int(0)]);
                }

                while !stop_flag.load(Ordering::Relaxed) {
                    if sess_opt.is_none() {
                        sess_opt =
                            olecom_native::OleComSession::connect(eclab_exe_path.as_deref()).ok();
                        if let Some(ref s) = sess_opt {
                            let _ = s.invoke_method(
                                "EnableMessagesWindows",
                                &[olecom_native::ComInArg::Int(0)],
                            );
                        }
                    }

                    let mut batch = Vec::with_capacity(targets.len());
                    if let Some(ref sess) = sess_opt {
                        let mut had_err = false;
                        for &(dev_idx, ch_idx) in &targets {
                            if stop_flag.load(Ordering::Relaxed) {
                                break;
                            }
                            match poll_single_channel_on_session(sess, dev_idx, ch_idx) {
                                Ok(t) => batch.push(t),
                                Err(_) => {
                                    had_err = true;
                                }
                            }
                        }
                        if had_err {
                            sess_opt = None;
                        }
                    }

                    if !batch.is_empty() && !stop_flag.load(Ordering::Relaxed) {
                        on_tick(batch);
                    }

                    // Sleep in responsive 100 ms slices so disconnect() exits promptly.
                    let mut waited = 0u64;
                    while waited < sleep_total_ms && !stop_flag.load(Ordering::Relaxed) {
                        let chunk = (sleep_total_ms - waited).min(100);
                        thread::sleep(Duration::from_millis(chunk));
                        waited += chunk;
                    }
                }
                Ok(())
            });
        });
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_biologic_olecom_telemetry_loop<F>(
    _targets: Vec<(u32, u32)>,
    _eclab_exe_path: Option<String>,
    _stop_flag: Arc<AtomicBool>,
    _interval_ms: u64,
    _on_tick: F,
) where
    F: Fn(Vec<OleComChannelTelemetry>) + Send + Sync + 'static,
{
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
                active_technique: None,
                active_file_path: None,
                current_e_we_v: None,
                current_i_a: None,
                current_q_mah: None,
                elapsed_s: 0.0,
                current_cycle: None,
                safety_flag: None,
                telemetry_source: Some("simulator".to_string()),
                completed_at_iso8601: None,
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
                active_technique: None,
                active_file_path: None,
                current_e_we_v: None,
                current_i_a: None,
                current_q_mah: None,
                elapsed_s: 0.0,
                current_cycle: None,
                safety_flag: None,
                telemetry_source: Some("simulator".to_string()),
                completed_at_iso8601: None,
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
            ExperimentStep::Ocv { .. } | ExperimentStep::Wait { .. } => Technique::OCV,
            ExperimentStep::Cv { .. } | ExperimentStep::Dpv { .. } | ExperimentStep::Swv { .. } => {
                Technique::CV
            }
            ExperimentStep::Lsv { .. } | ExperimentStep::Tafel { .. } => Technique::LSV,
            ExperimentStep::Gcd { .. } | ExperimentStep::ModuloBat { .. } => Technique::GCD,
            ExperimentStep::Peis { .. } => Technique::PEIS,
            ExperimentStep::Geis { .. } => Technique::GEIS,
            ExperimentStep::Ca { .. } => Technique::CA,
            ExperimentStep::Cp { .. } => Technique::CP,
            ExperimentStep::Gitt { .. } => Technique::GITT,
            ExperimentStep::Pitt { .. } => Technique::PITT,
            ExperimentStep::Zir { .. } => Technique::ZIR,
            ExperimentStep::MottSchottky { .. } => Technique::MottSchottky,
            ExperimentStep::CustomMps { .. } => Technique::Generic,
        };
        match step {
            ExperimentStep::Cv { scan_rate_v_s, .. }
            | ExperimentStep::Lsv { scan_rate_v_s, .. }
            | ExperimentStep::Tafel { scan_rate_v_s, .. } => {
                ds.metadata.scan_rate_v_s = Some(*scan_rate_v_s);
                ds.metadata
                    .param_sources
                    .insert("scan_rate_v_s".to_string(), ParamSource::NativeHeader);
            }
            ExperimentStep::Gcd { current_a, .. }
            | ExperimentStep::Cp { current_a, .. }
            | ExperimentStep::Gitt { current_a, .. } => {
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
                ds.metadata.eis_freq_min_hz = Some(f_start_hz.min(*f_end_hz));
                ds.metadata.eis_freq_max_hz = Some(f_start_hz.max(*f_end_hz));
                ds.metadata.eis_amplitude_v = Some(*amplitude_mv * 1e-3);
            }
            _ => {}
        }

        workspace.upsert_by_id(ds);
        let delay = Duration::from_millis(step_delay_ms);

        match step.clone() {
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
                ..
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
            _ => {
                // Representative transient / voltammetric simulation for v1.8.0 extended techniques
                let n_pts = 40usize;
                let dt = (step.estimated_duration_s().max(4.0) / n_pts as f64).clamp(0.05, 10.0);
                let mut bt = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut be = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut bi = Vec::with_capacity(VIRTUAL_BATCH_SIZE);
                let mut last_flush = Instant::now();
                for k in 0..n_pts {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let frac = k as f64 / (n_pts - 1).max(1) as f64;
                    let t = k as f64 * dt;
                    let (e, i_a) = match step {
                        ExperimentStep::Ca { e_step_v, .. } => {
                            (*e_step_v, 1.5e-3 / (t + 0.25).sqrt())
                        }
                        ExperimentStep::Cp { current_a, .. } => {
                            (0.15 + 0.65 * frac, *current_a)
                        }
                        ExperimentStep::Gitt {
                            current_a,
                            e_min_v,
                            e_max_v,
                            ..
                        } => {
                            let pulsing = (k % 10) < 4;
                            let e = e_min_v + frac * (e_max_v - e_min_v);
                            (if pulsing { e + 0.04 } else { e }, if pulsing { *current_a } else { 0.0 })
                        }
                        ExperimentStep::Dpv {
                            e_start_v, e_end_v, ..
                        }
                        | ExperimentStep::Swv {
                            e_start_v, e_end_v, ..
                        } => {
                            let e = e_start_v + frac * (e_end_v - e_start_v);
                            let mid = 0.5 * (e_start_v + e_end_v);
                            let peak = 3.0e-4 * (-((e - mid) / 0.08).powi(2)).exp();
                            (e, peak)
                        }
                        ExperimentStep::Tafel {
                            e_start_vs_ocv_v,
                            e_end_vs_ocv_v,
                            ..
                        } => {
                            let e = e_start_vs_ocv_v + frac * (e_end_vs_ocv_v - e_start_vs_ocv_v);
                            let i_a = 1e-5 * (10f64.powf((e / 0.09).clamp(-3.0, 3.0)) - 1.0);
                            (e, i_a)
                        }
                        _ => (0.28 + 0.02 * (frac * PI).sin(), 0.0),
                    };
                    bt.push(t);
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
