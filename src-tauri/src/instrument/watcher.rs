use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use crate::ingest::load_dataset;
use crate::ir::DatasetSummary;
use crate::error::lock_unpoisoned;
use crate::WorkspaceState;

const WATCHED_EXTENSIONS: &[&str] = &[
    "mpr", "mpt", "mps", "nox", "csv", "txt", "tsv", "xlsx", "dta", "z", "z60", "pssession",
    "idf", "ism", "h5", "hdf5", "parquet", "nc",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchEvent {
    pub path: String,
    pub dataset_id: String,
    pub dataset_name: String,
    /// `"created"` | `"updated"` | `"error"`
    pub action: String,
    pub error: Option<String>,
    pub timestamp_iso8601: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchFolderStatus {
    pub supported: bool,
    pub active: bool,
    pub folder_path: Option<String>,
    pub watched_files_count: usize,
    pub recent_events: Vec<WatchEvent>,
}

struct WatchInner {
    active: bool,
    folder_path: Option<PathBuf>,
    watched_files_count: usize,
    recent_events: Vec<WatchEvent>,
    stop_flag: Option<Arc<AtomicBool>>,
}

/// Cross-platform pure-Rust polling Watch Folder service.
/// Automatically detects newly exported or overwritten files from BioLogic EC-Lab,
/// Metrohm NOVA, and Metrohm INTELLO without native OS hooks (zero iOS build risk).
pub struct WatchFolderManager {
    inner: Arc<Mutex<WatchInner>>,
}

impl Default for WatchFolderManager {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(WatchInner {
                active: false,
                folder_path: None,
                watched_files_count: 0,
                recent_events: Vec::new(),
                stop_flag: None,
            })),
        }
    }
}

impl WatchFolderManager {
    pub fn is_supported() -> bool {
        !cfg!(target_os = "ios")
    }

    pub fn status(&self) -> WatchFolderStatus {
        let guard = lock_unpoisoned(&self.inner);
        WatchFolderStatus {
            supported: Self::is_supported(),
            active: guard.active,
            folder_path: guard
                .folder_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            watched_files_count: guard.watched_files_count,
            recent_events: guard.recent_events.clone(),
        }
    }

    /// Start watching `folder` in a background thread.
    /// Calls `on_update` whenever a new or modified electrochemistry file is loaded into `workspace`.
    pub fn start<F>(
        &self,
        folder: PathBuf,
        workspace: Arc<WorkspaceState>,
        poll_interval_ms: u64,
        on_update: F,
    ) -> Result<WatchFolderStatus, String>
    where
        F: Fn(WatchEvent, Option<DatasetSummary>) + Send + Sync + 'static,
    {
        if !Self::is_supported() {
            return Ok(self.status());
        }
        if !folder.exists() || !folder.is_dir() {
            return Err(format!("instErr.WATCH_DIR_INVALID|{}", folder.display()));
        }

        // Stop any previously running watcher cleanly
        self.stop();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let initial_snapshot = scan_dir_fingerprints(&folder);
        {
            let mut guard = lock_unpoisoned(&self.inner);
            guard.active = true;
            guard.folder_path = Some(folder.clone());
            guard.watched_files_count = initial_snapshot.len();
            guard.stop_flag = Some(stop_flag.clone());
        }

        let inner_ref = self.inner.clone();
        let stop_ref = stop_flag.clone();
        let interval = Duration::from_millis(poll_interval_ms.clamp(150, 10_000));

        thread::spawn(move || {
            let mut known = initial_snapshot;
            while !stop_ref.load(Ordering::Relaxed) {
                thread::sleep(interval);
                if stop_ref.load(Ordering::Relaxed) {
                    break;
                }
                let current = scan_dir_fingerprints(&folder);
                let mut changed: Vec<(PathBuf, &'static str)> = Vec::new();
                for (path, fp) in &current {
                    match known.get(path) {
                        None => changed.push((path.clone(), "created")),
                        Some(prev) if prev != fp => changed.push((path.clone(), "updated")),
                        _ => {}
                    }
                }
                {
                    let mut guard = lock_unpoisoned(&inner_ref);
                    guard.watched_files_count = current.len();
                }

                for (path, action) in changed {
                    // Brief settle delay so instrument software finishes flushing file writes
                    thread::sleep(Duration::from_millis(120));
                    match load_dataset(&path, None) {
                        Ok(ds) => {
                            let summary = workspace.upsert_by_source_path(ds);
                            let ev = WatchEvent {
                                path: path.to_string_lossy().to_string(),
                                dataset_id: summary.id.clone(),
                                dataset_name: summary.name.clone(),
                                action: action.to_string(),
                                error: None,
                                timestamp_iso8601: Utc::now().to_rfc3339(),
                            };
                            push_event(&inner_ref, ev.clone());
                            on_update(ev, Some(summary));
                        }
                        Err(err) => {
                            let ev = WatchEvent {
                                path: path.to_string_lossy().to_string(),
                                dataset_id: String::new(),
                                dataset_name: path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("unknown")
                                    .to_string(),
                                action: "error".to_string(),
                                error: Some(err.to_string()),
                                timestamp_iso8601: Utc::now().to_rfc3339(),
                            };
                            push_event(&inner_ref, ev.clone());
                            on_update(ev, None);
                        }
                    }
                }
                known = current;
            }
        });

        Ok(self.status())
    }

    pub fn stop(&self) -> WatchFolderStatus {
        let mut guard = lock_unpoisoned(&self.inner);
        if let Some(flag) = guard.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        guard.active = false;
        WatchFolderStatus {
            supported: Self::is_supported(),
            active: false,
            folder_path: guard
                .folder_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            watched_files_count: guard.watched_files_count,
            recent_events: guard.recent_events.clone(),
        }
    }
}

fn push_event(inner: &Arc<Mutex<WatchInner>>, ev: WatchEvent) {
    let mut guard = lock_unpoisoned(inner);
    guard.recent_events.insert(0, ev);
    if guard.recent_events.len() > 50 {
        guard.recent_events.truncate(50);
    }
}

fn is_watched_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.starts_with('.') || name.starts_with('~') || name.ends_with(".tmp") {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            let low = ext.to_lowercase();
            WATCHED_EXTENSIONS.iter().any(|&w| w == low)
        })
}

fn scan_dir_fingerprints(folder: &Path) -> HashMap<PathBuf, (u64, u128)> {
    let mut out = HashMap::new();
    let Ok(rd) = std::fs::read_dir(folder) else {
        return out;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if !is_watched_file(&path) {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis());
            out.insert(path, (meta.len(), mtime_ms));
        }
    }
    out
}
