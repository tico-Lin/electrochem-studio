use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{ElectrochemError, Result};
use crate::export::atomic_write;

pub const DEFAULT_GITHUB_REPO: &str = "tico-Lin/electrochem-studio";
pub const DEFAULT_LATEST_JSON_URL: &str =
    "https://github.com/tico-Lin/electrochem-studio/releases/latest/download/latest.json";
pub const DEFAULT_RELEASES_API_URL: &str =
    "https://api.github.com/repos/tico-Lin/electrochem-studio/releases/latest";
pub const DEFAULT_RELEASES_PAGE_URL: &str =
    "https://github.com/tico-Lin/electrochem-studio/releases";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdaterSettings {
    pub has_token: bool,
    pub auto_check_on_startup: bool,
    pub repo: String,
    pub current_version: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedUpdaterConfig {
    #[serde(default)]
    github_token: Option<String>,
    #[serde(default = "default_true")]
    auto_check_on_startup: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub release_notes: String,
    pub pub_date: Option<String>,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
    pub asset_api_url: Option<String>,
    pub asset_sha256: Option<String>,
    #[serde(default)]
    pub sha256sums_url: Option<String>,
    pub signature: Option<String>,
    pub has_in_place_signature: bool,
    pub manifest_url: Option<String>,
    pub source: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdaterProgressEvent {
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<f64>,
}

/// Strictly compares two semver strings (`v1.5.1`, `1.6.0`, `1.6.0-rc.1`).
/// Returns `Ordering::Greater` when `latest` is newer than `current`.
pub fn compare_semver(current: &str, latest: &str) -> Ordering {
    let parse_core = |raw: &str| -> (Vec<u64>, Option<String>) {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = match trimmed.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (trimmed, None),
        };
        let core_clean = core.split_once('+').map_or(core, |(c, _)| c);
        let nums: Vec<u64> = core_clean
            .split('.')
            .map(|seg| seg.parse::<u64>().unwrap_or(0))
            .collect();
        (nums, pre)
    };

    let (c_nums, c_pre) = parse_core(current);
    let (l_nums, l_pre) = parse_core(latest);
    let max_len = c_nums.len().max(l_nums.len()).max(3);
    for i in 0..max_len {
        let cv = c_nums.get(i).copied().unwrap_or(0);
        let lv = l_nums.get(i).copied().unwrap_or(0);
        match lv.cmp(&cv) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    match (c_pre, l_pre) {
        (Some(_), None) => Ordering::Greater, // release > prerelease
        (None, Some(_)) => Ordering::Less,
        (Some(cp), Some(lp)) => lp.cmp(&cp),
        (None, None) => Ordering::Equal,
    }
}

/// Parse a Tauri updater `latest.json` manifest into an `UpdateCheckResult`.
pub fn parse_latest_json_manifest(current_version: &str, raw_json: &str) -> Result<UpdateCheckResult> {
    let val: serde_json::Value = serde_json::from_str(raw_json).map_err(|e| {
        ElectrochemError::Parse {
            format: "updater_manifest".to_string(),
            message: format!("Invalid latest.json manifest: {e}"),
        }
    })?;
    let latest_ver = val
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| ElectrochemError::Parse {
            format: "updater_manifest".to_string(),
            message: "latest.json missing 'version' field".to_string(),
        })?;
    let notes = val
        .get("notes")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let pub_date = val
        .get("pub_date")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let platforms = val.get("platforms").and_then(|p| p.as_object());
    let win_entry = platforms.and_then(|p| {
        p.get("windows-x86_64")
            .or_else(|| p.get("windows-x86_64-nsis"))
            .or_else(|| p.values().next())
    });

    let dl_url = win_entry
        .and_then(|e| e.get("url"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let sig = win_entry
        .and_then(|e| e.get("signature"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    let sha256 = win_entry
        .and_then(|e| e.get("sha256"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    let asset_name = dl_url
        .as_deref()
        .and_then(|u| u.rsplit('/').next())
        .map(str::to_string);
    let tag_clean = if latest_ver.starts_with('v') {
        latest_ver.clone()
    } else {
        format!("v{latest_ver}")
    };
    let update_available = compare_semver(current_version, &latest_ver) == Ordering::Greater;
    let has_sig = sig.is_some();

    Ok(UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version: Some(latest_ver),
        update_available,
        release_notes: notes,
        pub_date,
        release_url: format!("https://github.com/{DEFAULT_GITHUB_REPO}/releases/tag/{tag_clean}"),
        asset_name,
        asset_download_url: dl_url,
        asset_api_url: None,
        asset_sha256: sha256,
        sha256sums_url: None,
        signature: sig,
        has_in_place_signature: has_sig,
        manifest_url: Some(DEFAULT_LATEST_JSON_URL.to_string()),
        source: "latest_json".to_string(),
        error: None,
    })
}

/// Parse GitHub REST API `/repos/{owner}/{repo}/releases/latest` JSON payload.
pub fn parse_github_release_json(current_version: &str, raw_json: &str) -> Result<UpdateCheckResult> {
    let val: serde_json::Value = serde_json::from_str(raw_json).map_err(|e| {
        ElectrochemError::Parse {
            format: "github_release".to_string(),
            message: format!("Invalid GitHub Releases API JSON: {e}"),
        }
    })?;
    let tag = val
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| ElectrochemError::Parse {
            format: "github_release".to_string(),
            message: "GitHub release JSON missing 'tag_name'".to_string(),
        })?;
    let latest_ver = tag.trim_start_matches(['v', 'V']).to_string();
    let notes = val
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let pub_date = val
        .get("published_at")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let html_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(DEFAULT_RELEASES_PAGE_URL)
        .to_string();

    let assets = val
        .get("assets")
        .and_then(|a| a.as_array())
        .cloned()
        .unwrap_or_default();

    let exe_asset = assets
        .iter()
        .find(|a| {
            a.get("name")
                .and_then(|n| n.as_str())
                .is_some_and(|n| n.to_lowercase().ends_with("-setup.exe"))
        })
        .or_else(|| {
            assets.iter().find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|n| n.to_lowercase().ends_with(".exe"))
            })
        });

    let sig_asset = assets.iter().find(|a| {
        a.get("name")
            .and_then(|n| n.as_str())
            .is_some_and(|n| n.to_lowercase().ends_with(".sig"))
    });
    let manifest_asset = assets.iter().find(|a| {
        a.get("name")
            .and_then(|n| n.as_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("latest.json"))
    });
    let sha256sums_asset = assets.iter().find(|a| {
        a.get("name")
            .and_then(|n| n.as_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("SHA256SUMS.txt"))
    });

    let asset_name = exe_asset
        .and_then(|a| a.get("name"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let asset_download_url = exe_asset
        .and_then(|a| a.get("browser_download_url"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let asset_api_url = exe_asset
        .and_then(|a| a.get("url"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let manifest_url = manifest_asset
        .and_then(|a| a.get("browser_download_url"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let sha256sums_url = sha256sums_asset
        .and_then(|a| a.get("browser_download_url"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let update_available = compare_semver(current_version, &latest_ver) == Ordering::Greater;

    Ok(UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version: Some(latest_ver),
        update_available,
        release_notes: notes,
        pub_date,
        release_url: html_url,
        asset_name,
        asset_download_url,
        asset_api_url,
        asset_sha256: None,
        sha256sums_url,
        signature: None,
        has_in_place_signature: sig_asset.is_some(),
        manifest_url,
        source: "github_api".to_string(),
        error: None,
    })
}

/// Local-only updater configuration store (never serialized into `.ecproj` project files,
/// and tokens are never emitted to application logs).
pub struct UpdaterConfigStore {
    path: PathBuf,
}

impl UpdaterConfigStore {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            path: config_dir.join("updater_settings.local.json"),
        }
    }

    fn load_raw(&self) -> PersistedUpdaterConfig {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return PersistedUpdaterConfig::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn save_raw(&self, cfg: &PersistedUpdaterConfig) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_string_pretty(cfg).map_err(|e| ElectrochemError::Export {
            format: "updater_config".to_string(),
            message: format!("Failed to serialize updater settings: {e}"),
        })?;
        atomic_write(&self.path, |tmp| {
            fs::write(tmp, payload.as_bytes())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = fs::Permissions::from_mode(0o600);
                let _ = fs::set_permissions(tmp, perms);
            }
            Ok(())
        })?;
        Ok(())
    }

    pub fn get_settings(&self, current_version: &str) -> UpdaterSettings {
        let raw = self.load_raw();
        UpdaterSettings {
            has_token: raw
                .github_token
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty()),
            auto_check_on_startup: raw.auto_check_on_startup,
            repo: DEFAULT_GITHUB_REPO.to_string(),
            current_version: current_version.to_string(),
        }
    }

    pub fn get_token(&self) -> Option<String> {
        self.load_raw()
            .github_token
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn save_settings(
        &self,
        new_token: Option<String>,
        clear_token: bool,
        auto_check_on_startup: bool,
        current_version: &str,
    ) -> Result<UpdaterSettings> {
        let mut raw = self.load_raw();
        raw.auto_check_on_startup = auto_check_on_startup;
        if clear_token {
            raw.github_token = None;
        } else if let Some(tok) = new_token {
            let trimmed = tok.trim();
            if !trimmed.is_empty() {
                raw.github_token = Some(trimmed.to_string());
            }
        }
        self.save_raw(&raw)?;
        Ok(self.get_settings(current_version))
    }
}

fn build_http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .build()
}

/// Dual-track update checker:
/// 1. Tries GitHub Releases API (`/releases/latest`, authenticated if user saved a local token for Private repos).
/// 2. Falls back to public `latest.json` manifest URL.
/// 3. If a `latest.json` asset URL exists, fetches it to enrich `signature` & `sha256` metadata.
pub fn check_for_updates(current_version: &str, token: Option<&str>) -> UpdateCheckResult {
    let agent = build_http_agent();
    let user_agent = format!("ElectroChem-Studio/{current_version}");

    let mut api_req = agent
        .get(DEFAULT_RELEASES_API_URL)
        .set("User-Agent", &user_agent)
        .set("Accept", "application/vnd.github+json");
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        api_req = api_req.set("Authorization", &format!("Bearer {tok}"));
    }

    let api_err_msg = match api_req.call() {
        Ok(resp) => match resp.into_string() {
            Ok(body) => match parse_github_release_json(current_version, &body) {
                Ok(mut res) => {
                    // Optionally enrich with latest.json SHA-256 / signature if present
                    if let Some(ref m_url) = res.manifest_url {
                        let mut m_req = agent.get(m_url).set("User-Agent", &user_agent);
                        if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
                            m_req = m_req.set("Authorization", &format!("Bearer {tok}"));
                        }
                        if let Ok(m_resp) = m_req.call() {
                            if let Ok(m_body) = m_resp.into_string() {
                                if let Ok(manifest) = parse_latest_json_manifest(current_version, &m_body) {
                                    if res.asset_sha256.is_none() {
                                        res.asset_sha256 = manifest.asset_sha256;
                                    }
                                    if res.signature.is_none() && manifest.signature.is_some() {
                                        res.signature = manifest.signature;
                                        res.has_in_place_signature = true;
                                    }
                                }
                            }
                        }
                    }
                    return res;
                }
                Err(e) => e.to_string(),
            },
            Err(e) => e.to_string(),
        },
        Err(e) => e.to_string(),
    };

    // Fallback to static latest.json endpoint
    let mut manifest_req = agent
        .get(DEFAULT_LATEST_JSON_URL)
        .set("User-Agent", &user_agent);
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        manifest_req = manifest_req.set("Authorization", &format!("Bearer {tok}"));
    }
    if let Ok(resp) = manifest_req.call() {
        if let Ok(body) = resp.into_string() {
            if let Ok(res) = parse_latest_json_manifest(current_version, &body) {
                return res;
            }
        }
    }

    UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version: None,
        update_available: false,
        release_notes: String::new(),
        pub_date: None,
        release_url: DEFAULT_RELEASES_PAGE_URL.to_string(),
        asset_name: None,
        asset_download_url: None,
        asset_api_url: None,
        asset_sha256: None,
        sha256sums_url: None,
        signature: None,
        has_in_place_signature: false,
        manifest_url: None,
        source: "offline".to_string(),
        error: Some(api_err_msg),
    }
}

/// Stream-download an installer binary (supports Private repo API asset auth via `Bearer <token>`),
/// emit byte progress callbacks, and verify optional SHA-256 digest before atomic rename.
pub fn download_installer_streaming<F>(
    browser_url: &str,
    api_asset_url: Option<&str>,
    token: Option<&str>,
    expected_sha256: Option<&str>,
    target_path: &Path,
    mut on_progress: F,
) -> Result<String>
where
    F: FnMut(UpdaterProgressEvent),
{
    let clean_tok = token.map(str::trim).filter(|s| !s.is_empty());
    let use_api_url = clean_tok.is_some() && api_asset_url.is_some_and(|u| !u.trim().is_empty());
    let final_url = if use_api_url {
        api_asset_url.unwrap_or(browser_url)
    } else {
        browser_url
    };

    if !final_url.starts_with("https://") {
        return Err(ElectrochemError::InvalidParameter(
            "Installer download URL must use HTTPS".to_string(),
        ));
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .build();
    let mut req = agent
        .get(final_url)
        .set("User-Agent", "ElectroChem-Studio-Updater");
    if use_api_url {
        if let Some(tok) = clean_tok {
            req = req
                .set("Authorization", &format!("Bearer {tok}"))
                .set("Accept", "application/octet-stream");
        }
    }

    let resp = req.call().map_err(|e| ElectrochemError::Io(std::io::Error::other(e.to_string())))?;
    let total_bytes = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&v| v > 0);

    let mut reader = resp.into_reader();
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;

    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp_path = target_path.with_extension("download.tmp");
    let mut out = File::create(&tmp_path)?;
    let mut buf = [0u8; 64 * 1024];

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        downloaded += n as u64;
        let pct = total_bytes.map(|t| ((downloaded as f64 / t as f64) * 100.0).min(100.0));
        on_progress(UpdaterProgressEvent {
            stage: "downloading".to_string(),
            downloaded_bytes: downloaded,
            total_bytes,
            percent: pct,
        });
    }
    out.flush()?;
    drop(out);

    let actual_sha = format!("{:x}", hasher.finalize());
    if let Some(exp) = expected_sha256.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()) {
        if actual_sha != exp {
            let _ = fs::remove_file(&tmp_path);
            return Err(ElectrochemError::InvalidParameter(format!(
                "SHA-256 mismatch: expected {exp}, got {actual_sha}"
            )));
        }
    }

    fs::rename(&tmp_path, target_path)?;
    on_progress(UpdaterProgressEvent {
        stage: "completed".to_string(),
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.or(Some(downloaded)),
        percent: Some(100.0),
    });
    Ok(target_path.to_string_lossy().to_string())
}

/// Safely open a verified GitHub Releases URL in the OS default browser.
pub fn open_release_url(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://github.com/") {
        return Err(ElectrochemError::InvalidParameter(
            "Only https://github.com/ release URLs are allowed".to_string(),
        ));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(trimmed).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(trimmed).spawn()?;
    }
    Ok(())
}

/// Parse a standard `SHA256SUMS.txt` file (`<hex>  <filename>`) and return the lowercased
/// 64-char SHA-256 digest matching `asset_name`.
pub fn parse_sha256sums_for_asset(content: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim().to_ascii_lowercase();
    if target.is_empty() {
        return None;
    }
    for raw_line in content.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*').to_ascii_lowercase();
        let valid_hex = hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit());
        if valid_hex && name == target {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn escape_ps_single_quoted(raw: &str) -> String {
    raw.replace('\'', "''")
}

/// Build a safe, detached Windows PowerShell script that waits for the current app PID to exit,
/// executes the verified NSIS installer silently (`/S`) for seamless in-place overwrite, relaunches
/// the updated executable (with `%LOCALAPPDATA%\ElectroChem Studio\ElectroChem Studio.exe` fallback),
/// and cleans up the temporary installer/script files.
pub fn build_windows_silent_update_script(
    pid: u32,
    installer_path: &Path,
    relaunch_exe: &Path,
) -> Result<String> {
    let inst_str = installer_path.to_string_lossy();
    let exe_str = relaunch_exe.to_string_lossy();
    if inst_str.trim().is_empty()
        || exe_str.trim().is_empty()
        || inst_str.chars().any(char::is_control)
        || exe_str.chars().any(char::is_control)
    {
        return Err(ElectrochemError::InvalidParameter(
            "Invalid installer or relaunch executable path".to_string(),
        ));
    }
    let inst_esc = escape_ps_single_quoted(inst_str.trim());
    let exe_esc = escape_ps_single_quoted(exe_str.trim());

    Ok(format!(
        "$ErrorActionPreference = 'SilentlyContinue'\r\n\
         $pidToWait = {pid}\r\n\
         $installer = '{inst_esc}'\r\n\
         $relaunch = '{exe_esc}'\r\n\
         for ($i = 0; $i -lt 60; $i++) {{\r\n\
           if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}\r\n\
           Start-Sleep -Milliseconds 500\r\n\
         }}\r\n\
         Start-Sleep -Milliseconds 400\r\n\
         $proc = Start-Process -FilePath $installer -ArgumentList '/S' -Wait -PassThru\r\n\
         $fallback = Join-Path $env:LOCALAPPDATA 'ElectroChem Studio\\ElectroChem Studio.exe'\r\n\
         $targetExe = if (Test-Path -LiteralPath $relaunch) {{ $relaunch }} elseif (Test-Path -LiteralPath $fallback) {{ $fallback }} else {{ '' }}\r\n\
         if ($targetExe -and ($proc.ExitCode -eq 0 -or $null -eq $proc.ExitCode)) {{\r\n\
           Start-Process -FilePath $targetExe | Out-Null\r\n\
         }}\r\n\
         Remove-Item -LiteralPath $installer -Force -ErrorAction SilentlyContinue\r\n\
         Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\r\n"
    ))
}

/// Download the Windows NSIS `.exe` installer, verify its SHA-256 against `expected_sha256` or
/// `SHA256SUMS.txt`, and spawn a detached silent overwrite-and-relaunch PowerShell script.
#[allow(clippy::too_many_arguments)]
pub fn download_and_launch_silent_windows_update<F>(
    browser_url: &str,
    api_asset_url: Option<&str>,
    token: Option<&str>,
    expected_sha256: Option<&str>,
    sha256sums_url: Option<&str>,
    asset_name: Option<&str>,
    mut on_progress: F,
) -> Result<String>
where
    F: FnMut(UpdaterProgressEvent),
{
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            browser_url,
            api_asset_url,
            token,
            expected_sha256,
            sha256sums_url,
            asset_name,
            &mut on_progress,
        );
        Err(ElectrochemError::InvalidParameter(
            "Seamless silent in-place update is supported on Windows desktop only.".to_string(),
        ))
    }

    #[cfg(target_os = "windows")]
    {
        let clean_name = asset_name
            .map(|s| s.trim())
            .filter(|s| !s.is_empty() && !s.contains(['/', '\\']))
            .unwrap_or("ElectroChem.Studio_update_x64-setup.exe");

        // Resolve authoritative SHA-256 digest from manifest or SHA256SUMS.txt when available
        let mut resolved_sha = expected_sha256
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()));
        if resolved_sha.is_none() {
            if let Some(sums_url) = sha256sums_url
                .map(str::trim)
                .filter(|u| u.starts_with("https://"))
            {
                let agent = build_http_agent();
                let mut req = agent.get(sums_url).set("User-Agent", "ElectroChem-Studio-Updater");
                if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
                    req = req.set("Authorization", &format!("Bearer {tok}"));
                }
                if let Ok(resp) = req.call() {
                    if let Ok(body) = resp.into_string() {
                        resolved_sha = parse_sha256sums_for_asset(&body, clean_name);
                    }
                }
            }
        }

        let staging_dir = std::env::temp_dir().join("electrochem-studio-update");
        fs::create_dir_all(&staging_dir)?;
        let installer_path = staging_dir.join(clean_name);

        let dl_result = download_installer_streaming(
            browser_url,
            api_asset_url,
            token,
            resolved_sha.as_deref(),
            &installer_path,
            |evt| {
                on_progress(evt);
            },
        )?;

        on_progress(UpdaterProgressEvent {
            stage: "verifying".to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: Some(100.0),
        });

        let current_exe = std::env::current_exe()?;
        let script_text =
            build_windows_silent_update_script(std::process::id(), &installer_path, &current_exe)?;
        let script_path = staging_dir.join("apply_update.ps1");
        atomic_write(&script_path, |tmp| {
            fs::write(tmp, script_text.as_bytes())?;
            Ok(())
        })?;

        on_progress(UpdaterProgressEvent {
            stage: "restarting".to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: Some(100.0),
        });

        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script_path.to_string_lossy(),
            ])
            .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
            .spawn()?;

        Ok(dl_result)
    }
}
