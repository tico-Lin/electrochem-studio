use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::error::lock_unpoisoned;
use crate::instrument::hal::{
    ChannelCapabilities, DeviceCapabilities, ExperimentSequence, InstrumentState,
};

pub const DRIVER_PROTOCOL_VERSION: &str = "1.0";

/// Manifest schema discovered automatically from `drivers/*.driver.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriverPluginManifest {
    pub id: String,
    pub name: String,
    pub vendor: String,
    #[serde(default = "default_ver")]
    pub version: String,
    #[serde(default = "default_proto")]
    pub protocol_version: String,
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Resolved working directory / manifest directory (populated automatically at discovery time).
    #[serde(default)]
    pub manifest_dir: Option<String>,
    #[serde(default)]
    pub manifest_path: Option<String>,
}

fn default_ver() -> String {
    "0.1.0".to_string()
}

fn default_proto() -> String {
    DRIVER_PROTOCOL_VERSION.to_string()
}

/// Scan one or more candidate directories for `*.driver.json` community Sidecar manifests.
pub fn discover_driver_plugins(search_dirs: &[PathBuf]) -> Vec<DriverPluginManifest> {
    let mut manifests = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();

    for dir in search_dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();

        for path in paths {
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !name.to_lowercase().ends_with(".driver.json") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(mut manifest) = serde_json::from_str::<DriverPluginManifest>(&raw) else {
                continue;
            };
            if manifest.id.trim().is_empty() || !seen_ids.insert(manifest.id.clone()) {
                continue;
            }
            manifest.manifest_path = Some(path.to_string_lossy().to_string());
            manifest.manifest_dir = path
                .parent()
                .map(|p| p.to_string_lossy().to_string());
            manifests.push(manifest);
        }
    }

    manifests
}

/// Default plugin scan directories relative to current working directory & executable directory.
pub fn default_plugin_search_dirs(extra_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(d) = extra_dir {
        dirs.push(d.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("drivers"));
        dirs.push(cwd.join("examples").join("drivers"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.join("drivers"));
        }
    }
    dirs
}

/// One streamed measurement point notification sent by a JSON-RPC Sidecar driver:
/// `{"jsonrpc":"2.0","method":"data_point","params":{"channel_id":1,"technique":"CV","time_s":0.1,"e_we_v":0.2,"current_a":0.001}}`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginDataPoint {
    pub channel_id: u32,
    #[serde(default)]
    pub technique: String,
    pub time_s: f64,
    #[serde(default)]
    pub e_we_v: Option<f64>,
    #[serde(default)]
    pub current_a: Option<f64>,
    #[serde(default)]
    pub freq_hz: Option<f64>,
    #[serde(default)]
    pub z_re_ohm: Option<f64>,
    #[serde(default)]
    pub z_im_ohm: Option<f64>,
    #[serde(default)]
    pub progress_pct: Option<f64>,
}

/// Event emitted by a running JSON-RPC Sidecar driver process.
#[derive(Debug, Clone)]
pub enum PluginStreamEvent {
    DataPoint(PluginDataPoint),
    SequenceCompleted { channel_id: u32 },
    Error { channel_id: Option<u32>, message: String },
}

/// Live JSON-RPC 2.0 over stdio Sidecar client.
/// Speaks newline-delimited JSON-RPC to any Python / C# / Rust / Node community driver.
pub struct PluginSidecarClient {
    manifest: DriverPluginManifest,
    child: Mutex<Child>,
    stdin: Mutex<ChildStdin>,
    reader: Mutex<BufReader<std::process::ChildStdout>>,
    next_id: AtomicU64,
}

impl PluginSidecarClient {
    /// Spawn the external Sidecar executable described by `manifest`.
    pub fn spawn(manifest: &DriverPluginManifest) -> Result<Self, String> {
        let mut cmd = Command::new(&manifest.executable);
        if let Some(ref dir) = manifest.manifest_dir {
            let p = Path::new(dir);
            if p.is_dir() {
                cmd.current_dir(p);
            }
        }
        cmd.args(&manifest.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("instErr.PLUGIN_SPAWN_FAILED|{} ({e})", manifest.id))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("instErr.PLUGIN_SPAWN_FAILED|{} missing stdin", manifest.id))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("instErr.PLUGIN_SPAWN_FAILED|{} missing stdout", manifest.id))?;

        Ok(Self {
            manifest: manifest.clone(),
            child: Mutex::new(child),
            stdin: Mutex::new(stdin),
            reader: Mutex::new(BufReader::new(stdout)),
            next_id: AtomicU64::new(1),
        })
    }

    pub fn send_request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let line = serde_json::to_string(&req)
            .map_err(|e| format!("instErr.PLUGIN_RPC_ERROR|{e}"))?;

        {
            let mut w = lock_unpoisoned(&self.stdin);
            writeln!(w, "{line}")
                .and_then(|()| w.flush())
                .map_err(|e| format!("instErr.PLUGIN_RPC_ERROR|write {method}: {e}"))?;
        }

        // Read lines until we find the matching JSON-RPC response ID
        let mut r = lock_unpoisoned(&self.reader);
        let mut buf = String::new();
        loop {
            buf.clear();
            let n = r
                .read_line(&mut buf)
                .map_err(|e| format!("instErr.PLUGIN_RPC_ERROR|read {method}: {e}"))?;
            if n == 0 {
                return Err(format!(
                    "instErr.PLUGIN_RPC_ERROR|{} closed stdout during {method}",
                    self.manifest.id
                ));
            }
            let trimmed = buf.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if val.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(err) = val.get("error") {
                    let msg = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown RPC error");
                    return Err(format!("instErr.PLUGIN_RPC_ERROR|{msg}"));
                }
                return Ok(val.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    /// Perform `initialize` + `connect` handshake and normalize returned `DeviceCapabilities`.
    pub fn initialize_and_connect(&self, address: Option<&str>) -> Result<DeviceCapabilities, String> {
        let init_res = self.send_request(
            "initialize",
            json!({
                "client": "ElectroChem Studio",
                "protocol_version": DRIVER_PROTOCOL_VERSION,
            }),
        )?;
        let _ = self.send_request(
            "connect",
            json!({ "address": address.unwrap_or("local") }),
        )?;

        if let Ok(mut caps) = serde_json::from_value::<DeviceCapabilities>(init_res.clone()) {
            for ch in &mut caps.channels {
                ch.state = InstrumentState::Idle;
            }
            return Ok(caps);
        }

        // Graceful fallback capability synthesis if a minimal community driver returns partial fields
        let model = init_res
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(&self.manifest.name)
            .to_string();
        let vendor = init_res
            .get("vendor")
            .and_then(Value::as_str)
            .unwrap_or(&self.manifest.vendor)
            .to_string();
        Ok(DeviceCapabilities {
            driver_id: self.manifest.id.clone(),
            model,
            vendor,
            serial_number: init_res
                .get("serial_number")
                .and_then(Value::as_str)
                .map(String::from),
            channels: vec![ChannelCapabilities {
                channel_id: 1,
                label: "Ch1".to_string(),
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
                device_model: None,
                device_serial: None,
                channel_serial: None,
                is_online: None,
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
            supports_sequence: true,
            supports_pause: false,
        })
    }

    /// Execute a sequence on the external Sidecar driver, streaming JSON-RPC `data_point`
    /// notifications via `on_event` until `sequence_completed` or `stop_flag` is set.
    pub fn run_sequence_streaming<F>(
        &self,
        channel_id: u32,
        sequence: &ExperimentSequence,
        stop_flag: Arc<AtomicBool>,
        on_event: F,
    ) -> Result<(), String>
    where
        F: Fn(PluginStreamEvent) + Send + 'static,
    {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "start_sequence",
            "params": {
                "channel_id": channel_id,
                "sequence": sequence,
            },
        });
        let line = serde_json::to_string(&req)
            .map_err(|e| format!("instErr.PLUGIN_RPC_ERROR|{e}"))?;
        {
            let mut w = lock_unpoisoned(&self.stdin);
            writeln!(w, "{line}")
                .and_then(|()| w.flush())
                .map_err(|e| format!("instErr.PLUGIN_RPC_ERROR|{e}"))?;
        }

        let mut r = lock_unpoisoned(&self.reader);
        let mut buf = String::new();
        while !stop_flag.load(Ordering::Relaxed) {
            buf.clear();
            let n = r
                .read_line(&mut buf)
                .map_err(|e| format!("instErr.PLUGIN_RPC_ERROR|{e}"))?;
            if n == 0 {
                break;
            }
            let trimmed = buf.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if let Some(method) = val.get("method").and_then(Value::as_str) {
                match method {
                    "data_point" => {
                        if let Some(params) = val.get("params") {
                            if let Ok(pt) = serde_json::from_value::<PluginDataPoint>(params.clone())
                            {
                                on_event(PluginStreamEvent::DataPoint(pt));
                            }
                        }
                    }
                    "sequence_completed" => {
                        on_event(PluginStreamEvent::SequenceCompleted { channel_id });
                        break;
                    }
                    "error" => {
                        let msg = val
                            .get("params")
                            .and_then(|p| p.get("message"))
                            .and_then(Value::as_str)
                            .unwrap_or("Sidecar driver reported error")
                            .to_string();
                        on_event(PluginStreamEvent::Error {
                            channel_id: Some(channel_id),
                            message: msg,
                        });
                        break;
                    }
                    _ => {}
                }
            } else if val.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(err) = val.get("error") {
                    let msg = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("start_sequence rejected")
                        .to_string();
                    return Err(format!("instErr.PLUGIN_RPC_ERROR|{msg}"));
                }
            }
        }
        Ok(())
    }

    pub fn send_estop(&self, reason: &str) {
        let req = json!({
            "jsonrpc": "2.0",
            "id": self.next_id.fetch_add(1, Ordering::Relaxed),
            "method": "estop",
            "params": { "reason": reason },
        });
        if let Ok(line) = serde_json::to_string(&req) {
            let mut w = lock_unpoisoned(&self.stdin);
            let _ = writeln!(w, "{line}").and_then(|()| w.flush());
        }
    }

    pub fn shutdown(&self) {
        let req = json!({
            "jsonrpc": "2.0",
            "id": self.next_id.fetch_add(1, Ordering::Relaxed),
            "method": "disconnect",
            "params": {},
        });
        if let Ok(line) = serde_json::to_string(&req) {
            let mut w = lock_unpoisoned(&self.stdin);
            let _ = writeln!(w, "{line}").and_then(|()| w.flush());
        }
        thread::sleep(std::time::Duration::from_millis(40));
        let mut child = lock_unpoisoned(&self.child);
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for PluginSidecarClient {
    fn drop(&mut self) {
        let mut child = lock_unpoisoned(&self.child);
        let _ = child.kill();
        let _ = child.wait();
    }
}
