use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use crate::analysis::eis::run_lin_kk;
use crate::analysis::gcd_battery::{analyze_gcd, GcdParams};
use crate::analysis::Diagnostic;
use crate::error::lock_unpoisoned;
use crate::ingest::biologic::{IncrementalMprUpdate, MprMmapHandle, MprTailBatch, MprTailCursor};
use crate::ingest::generic_text::decode_text_auto;
use crate::ingest::load_dataset;
use crate::ir::{DatasetSummary, ElectrochemDataset, Technique};
use crate::WorkspaceState;

const WATCHED_EXTENSIONS: &[&str] = &[
    "mpr", "mpt", "mps", "nox", "csv", "txt", "tsv", "xlsx", "dta", "z", "z60", "pssession",
    "idf", "ism", "h5", "hdf5", "parquet", "nc",
];

const TEXT_TAIL_EXTENSIONS: &[&str] = &["mpt", "csv", "txt", "tsv"];

const LOCK_RETRY_ATTEMPTS: usize = 3;
const LOCK_RETRY_BACKOFF: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchEvent {
    pub path: String,
    pub dataset_id: String,
    pub dataset_name: String,
    /// `"created"` | `"updated"` | `"tail_appended"` | `"error"`
    pub action: String,
    pub error: Option<String>,
    pub timestamp_iso8601: String,
}

/// Real-time multi-channel live monitor telemetry card emitted by Scheme A (Live View).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveChannelSnapshot {
    pub channel_key: String,
    pub channel_label: String,
    pub dataset_id: String,
    pub dataset_name: String,
    pub source_path: String,
    pub technique: String,
    pub current_e_we_v: Option<f64>,
    pub current_i_a: Option<f64>,
    pub cycle_count: usize,
    pub point_count: usize,
    pub last_updated_iso8601: String,
    pub last_updated_epoch_ms: u64,
    pub incremental_tail_used: bool,
    #[serde(default)]
    pub live_diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchFolderStatus {
    pub supported: bool,
    pub active: bool,
    pub folder_path: Option<String>,
    pub watched_files_count: usize,
    pub recent_events: Vec<WatchEvent>,
    #[serde(default)]
    pub channels: Vec<LiveChannelSnapshot>,
    #[serde(default)]
    pub locked_file_path: Option<String>,
}

/// Per-file incremental tail cursor for `.mpr` binary or delimited text files (`.mpt`/`.csv`/`.txt`/`.tsv`).
#[derive(Debug, Clone)]
enum FileTailState {
    Mpr {
        dataset_id: String,
        cursor: MprTailCursor,
    },
    Text {
        dataset_id: String,
        byte_offset: u64,
        delimiter: char,
        decimal_comma: bool,
        time_col: Option<(usize, f64)>,
        e_col: Option<(usize, f64)>,
        i_col: Option<(usize, f64)>,
        freq_col: Option<(usize, f64)>,
        zre_col: Option<(usize, f64)>,
        zim_col: Option<(usize, f64)>,
    },
}

/// Outcome of an `IncrementalReader::sync_file` invocation.
#[derive(Debug, Clone)]
pub struct IncrementalSyncOutcome {
    pub summary: DatasetSummary,
    pub used_tail: bool,
    pub rows_added: usize,
    pub snapshot: LiveChannelSnapshot,
}

/// Stateful incremental tail reader for Scheme A (Live View):
/// - BioLogic `.mpr`: tracks `(file_size, last_row_count, layout_fingerprint)` and uses `memmap2`
///   to read ONLY newly appended complete rows while safely skipping half-written trailing bytes.
/// - Text/ASCII (`.mpt`, `.csv`, `.txt`, `.tsv`): seeks to the previous newline-aligned byte offset
///   and decodes ONLY complete newly appended lines, skipping any incomplete trailing line without `\n`.
/// - Wraps file opens/parses in a `150ms × 3` lock-backoff retry to yield cleanly while vendor
///   software flushes data to disk.
#[derive(Default)]
pub struct IncrementalReader {
    cursors: HashMap<PathBuf, FileTailState>,
}

impl IncrementalReader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.cursors.clear();
    }

    /// Synchronize `path` into `workspace` using incremental tail reading whenever possible,
    /// falling back automatically to a full load on first discovery, file truncation, or schema change.
    pub fn sync_file(
        &mut self,
        path: &Path,
        workspace: &WorkspaceState,
    ) -> Result<IncrementalSyncOutcome, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        // Fast path 1: BioLogic `.mpr` binary tail append
        if ext == "mpr" {
            if let Some(FileTailState::Mpr { dataset_id, cursor }) = self.cursors.get(path).cloned()
            {
                let tail_res = retry_with_backoff(LOCK_RETRY_ATTEMPTS, LOCK_RETRY_BACKOFF, || {
                    MprMmapHandle::read_incremental_tail(path, &cursor).map_err(|e| e.to_string())
                })?;

                match tail_res {
                    IncrementalMprUpdate::Appended(batch) => {
                        let new_cursor = batch.new_cursor;
                        let rows_added = batch.rows_added;
                        if let Some((summary, snapshot)) =
                            apply_mpr_tail_to_workspace(workspace, &dataset_id, path, *batch)
                        {
                            self.cursors.insert(
                                path.to_path_buf(),
                                FileTailState::Mpr {
                                    dataset_id,
                                    cursor: new_cursor,
                                },
                            );
                            return Ok(IncrementalSyncOutcome {
                                summary,
                                used_tail: true,
                                rows_added,
                                snapshot,
                            });
                        }
                    }
                    IncrementalMprUpdate::NoNewRows(new_cursor) => {
                        if let Some((summary, snapshot)) =
                            snapshot_existing_dataset(workspace, &dataset_id, path, true)
                        {
                            self.cursors.insert(
                                path.to_path_buf(),
                                FileTailState::Mpr {
                                    dataset_id,
                                    cursor: new_cursor,
                                },
                            );
                            return Ok(IncrementalSyncOutcome {
                                summary,
                                used_tail: true,
                                rows_added: 0,
                                snapshot,
                            });
                        }
                    }
                    IncrementalMprUpdate::FullReloadRequired => {
                        // Fall through to full load below
                    }
                }
            }
        }

        // Fast path 2: Delimited text (`.mpt` / `.csv` / `.txt` / `.tsv`) line-offset tail append
        if TEXT_TAIL_EXTENSIONS.contains(&ext.as_str()) {
            if let Some(FileTailState::Text {
                dataset_id,
                byte_offset,
                delimiter,
                decimal_comma,
                time_col,
                e_col,
                i_col,
                freq_col,
                zre_col,
                zim_col,
            }) = self.cursors.get(path).cloned()
            {
                if let Ok(Some((new_offset, batch))) =
                    retry_with_backoff(LOCK_RETRY_ATTEMPTS, LOCK_RETRY_BACKOFF, || {
                        read_text_tail_lines(
                            path,
                            byte_offset,
                            delimiter,
                            decimal_comma,
                            time_col,
                            e_col,
                            i_col,
                            freq_col,
                            zre_col,
                            zim_col,
                        )
                    })
                {
                    let rows_added = batch.rows_added;
                    let apply_res = if rows_added > 0 {
                        apply_mpr_tail_to_workspace(workspace, &dataset_id, path, batch)
                    } else {
                        snapshot_existing_dataset(workspace, &dataset_id, path, true)
                    };
                    if let Some((summary, snapshot)) = apply_res {
                        self.cursors.insert(
                            path.to_path_buf(),
                            FileTailState::Text {
                                dataset_id,
                                byte_offset: new_offset,
                                delimiter,
                                decimal_comma,
                                time_col,
                                e_col,
                                i_col,
                                freq_col,
                                zre_col,
                                zim_col,
                            },
                        );
                        return Ok(IncrementalSyncOutcome {
                            summary,
                            used_tail: true,
                            rows_added,
                            snapshot,
                        });
                    }
                }
            }
        }

        // Full load path with 150ms × 3 lock-backoff retry
        let (ds, maybe_mpr_cursor) =
            retry_with_backoff(LOCK_RETRY_ATTEMPTS, LOCK_RETRY_BACKOFF, || {
                if ext == "mpr" {
                    let handle = MprMmapHandle::open(path).map_err(|e| e.to_string())?;
                    let cur = handle.tail_cursor();
                    let ds = handle.to_dataset().map_err(|e| e.to_string())?;
                    Ok((ds, Some(cur)))
                } else {
                    let ds = load_dataset(path, None).map_err(|e| e.to_string())?;
                    Ok((ds, None))
                }
            })?;

        let rows_added = ds.row_count();
        let summary = workspace.upsert_by_source_path(ds);
        let dataset_id = summary.id.clone();

        // Register cursor for subsequent incremental tail reads
        if let Some(cursor) = maybe_mpr_cursor {
            self.cursors.insert(
                path.to_path_buf(),
                FileTailState::Mpr {
                    dataset_id: dataset_id.clone(),
                    cursor,
                },
            );
        } else if TEXT_TAIL_EXTENSIONS.contains(&ext.as_str()) {
            if let Some(state) = init_text_tail_state(path, &dataset_id) {
                self.cursors.insert(path.to_path_buf(), state);
            }
        }

        let snapshot = snapshot_existing_dataset(workspace, &dataset_id, path, false)
            .map(|(_, s)| s)
            .unwrap_or_else(|| fallback_channel_snapshot(&summary, path, false));

        Ok(IncrementalSyncOutcome {
            summary,
            used_tail: false,
            rows_added,
            snapshot,
        })
    }
}

/// Generic lock-file retry helper (`attempts` tries with `backoff` sleep between retries).
pub fn retry_with_backoff<T, F>(attempts: usize, backoff: Duration, mut op: F) -> Result<T, String>
where
    F: FnMut() -> Result<T, String>,
{
    let total = attempts.max(1);
    let mut last_err = String::new();
    for attempt in 0..total {
        match op() {
            Ok(val) => return Ok(val),
            Err(e) => {
                last_err = e;
                if attempt + 1 < total {
                    thread::sleep(backoff);
                }
            }
        }
    }
    Err(last_err)
}

/// Derive a clean multi-channel key & display label from a filename (`_C01` -> `Ch01`,
/// otherwise grouped cleanly by normalized stem).
pub fn extract_channel_identity(path: &Path) -> (String, String) {
    static RE_CH_NUM: OnceLock<Regex> = OnceLock::new();
    let re = RE_CH_NUM.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[_\-\s])C(\d{1,3})(?:[_\-\s.]|$)").expect("static regex: RE_CH_NUM")
    });
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("channel");
    if let Some(cap) = re.captures(stem) {
        if let Ok(num) = cap[1].parse::<u32>() {
            return (format!("ch_{num:02}"), format!("Ch{num:02}"));
        }
    }
    let clean: String = stem
        .chars()
        .take(20)
        .collect();
    (format!("file_{clean}"), clean)
}

/// Compute lightweight real-time background diagnostics (OCV drift, GCD CE anomaly, EIS Lin-KK)
/// for a channel snapshot without blocking the main UI thread.
pub fn compute_live_channel_diagnostics(ds: &ElectrochemDataset) -> Vec<Diagnostic> {
    let mut diags = Vec::new();

    // 1. OCV / Rest drift check (> 1.0 mV/min or > 10 mV total drift when current ~ 0)
    if (ds.metadata.technique == Technique::OCV
        || (ds.current_a.len() >= 10
            && ds.current_a.iter().all(|&i| i.is_finite() && i.abs() < 1e-7)))
        && ds.time_s.len() >= 5
        && ds.e_we_v.len() >= 5
    {
        let n = ds.time_s.len().min(ds.e_we_v.len());
        let dt_s = (ds.time_s[n - 1] - ds.time_s[0]).abs();
        let dv_v = (ds.e_we_v[n - 1] - ds.e_we_v[0]).abs();
        if dt_s > 1.0 {
            let drift_mv_min = (dv_v * 1e3) / (dt_s / 60.0);
            let drift_mv_h = drift_mv_min * 60.0;
            if drift_mv_min > 1.0 {
                diags.push(Diagnostic::warn_with(
                    "diag.OCV_DRIFT_HIGH",
                    format!("Live OCV drift {drift_mv_h:.1} mV/h exceeds 60 mV/h"),
                    [
                        ("drift_mv_h", serde_json::json!(drift_mv_h)),
                        ("drift_mv_min", serde_json::json!(drift_mv_min)),
                    ],
                ));
            }
        }
    }

    // 2. GCD live Coulombic Efficiency guard (on completed cycles)
    if ds.metadata.technique == Technique::GCD && ds.row_count() >= 40 {
        let params = GcdParams {
            active_mass_g: ds.metadata.active_mass_g.unwrap_or(1e-3),
            electrode_area_cm2: ds.metadata.electrode_area_cm2.unwrap_or(1.0),
            applied_current_a: ds.metadata.applied_current_a,
            ..Default::default()
        };
        if let Ok(gcd) = analyze_gcd(ds, &params) {
            if let Some(last) = gcd.cycles.last() {
                if last.coulombic_efficiency_pct > 105.0 {
                    diags.push(Diagnostic::warn_with(
                        "diag.GCD_CE_OVER_105",
                        format!(
                            "Cycle {} CE {:.1}% exceeds 105%",
                            last.cycle, last.coulombic_efficiency_pct
                        ),
                        [
                            ("count", serde_json::json!(1)),
                            ("max_ce_pct", serde_json::json!(last.coulombic_efficiency_pct)),
                        ],
                    ));
                }
            }
        }
    }

    // 3. EIS live Lin-KK validity check (once >= 10 frequency points are recorded)
    if matches!(ds.metadata.technique, Technique::PEIS | Technique::GEIS) {
        if let (Some(ref f), Some(ref zr), Some(ref zi)) = (&ds.freq_hz, &ds.z_re_ohm, &ds.z_im_ohm)
        {
            if f.len() >= 10 && zr.len() == f.len() && zi.len() == f.len() {
                if let Ok(kk) = run_lin_kk(f, zr, zi, None, 1e-6) {
                    if !kk.is_valid {
                        diags.push(Diagnostic::warn_with(
                            "diag.LINKK_VIOLATION",
                            format!(
                                "Live Lin-KK residual elevated (Re={:.2}%, Im={:.2}%)",
                                kk.rms_re_pct, kk.rms_im_pct
                            ),
                            [
                                ("rms_re_pct", serde_json::json!(kk.rms_re_pct)),
                                ("rms_im_pct", serde_json::json!(kk.rms_im_pct)),
                            ],
                        ));
                    }
                }
            }
        }
    }

    diags
}

fn build_channel_snapshot(
    ds: &ElectrochemDataset,
    path: &Path,
    incremental_tail_used: bool,
) -> LiveChannelSnapshot {
    let (channel_key, channel_label) = extract_channel_identity(path);
    let now = Utc::now();
    let epoch_ms = now.timestamp_millis().max(0) as u64;
    let current_e_we_v = ds.e_we_v.last().copied().filter(|v| v.is_finite());
    let current_i_a = ds.current_a.last().copied().filter(|v| v.is_finite());
    let mut cycles: Vec<u32> = ds.segments.iter().map(|s| s.cycle_id).collect();
    cycles.sort_unstable();
    cycles.dedup();
    let live_diagnostics = compute_live_channel_diagnostics(ds);

    LiveChannelSnapshot {
        channel_key,
        channel_label,
        dataset_id: ds.id.clone(),
        dataset_name: ds.name.clone(),
        source_path: path.to_string_lossy().to_string(),
        technique: ds.metadata.technique.as_str().to_string(),
        current_e_we_v,
        current_i_a,
        cycle_count: cycles.len(),
        point_count: ds.row_count(),
        last_updated_iso8601: now.to_rfc3339(),
        last_updated_epoch_ms: epoch_ms,
        incremental_tail_used,
        live_diagnostics,
    }
}

fn fallback_channel_snapshot(
    summary: &DatasetSummary,
    path: &Path,
    incremental_tail_used: bool,
) -> LiveChannelSnapshot {
    let (channel_key, channel_label) = extract_channel_identity(path);
    let now = Utc::now();
    LiveChannelSnapshot {
        channel_key,
        channel_label,
        dataset_id: summary.id.clone(),
        dataset_name: summary.name.clone(),
        source_path: path.to_string_lossy().to_string(),
        technique: summary.metadata.technique.as_str().to_string(),
        current_e_we_v: None,
        current_i_a: None,
        cycle_count: summary.cycles.len(),
        point_count: summary.row_count,
        last_updated_iso8601: now.to_rfc3339(),
        last_updated_epoch_ms: now.timestamp_millis().max(0) as u64,
        incremental_tail_used,
        live_diagnostics: Vec::new(),
    }
}

fn apply_mpr_tail_to_workspace(
    workspace: &WorkspaceState,
    dataset_id: &str,
    path: &Path,
    batch: MprTailBatch,
) -> Option<(DatasetSummary, LiveChannelSnapshot)> {
    let mut map = lock_unpoisoned(&workspace.datasets);
    let ds = map.get_mut(dataset_id)?;
    if !batch.time_s.is_empty() {
        ds.time_s.extend_from_slice(&batch.time_s);
    }
    if !batch.e_we_v.is_empty() {
        ds.e_we_v.extend_from_slice(&batch.e_we_v);
    }
    if !batch.current_a.is_empty() {
        ds.current_a.extend_from_slice(&batch.current_a);
    }
    if let Some(vals) = batch.e_ce_v {
        ds.e_ce_v.get_or_insert_with(Vec::new).extend_from_slice(&vals);
    }
    if let Some(vals) = batch.charge_c {
        ds.charge_c.get_or_insert_with(Vec::new).extend_from_slice(&vals);
    }
    if let Some(vals) = batch.freq_hz {
        ds.freq_hz.get_or_insert_with(Vec::new).extend_from_slice(&vals);
    }
    if let Some(vals) = batch.z_re_ohm {
        ds.z_re_ohm.get_or_insert_with(Vec::new).extend_from_slice(&vals);
    }
    if let Some(vals) = batch.z_im_ohm {
        ds.z_im_ohm.get_or_insert_with(Vec::new).extend_from_slice(&vals);
    }
    if let Some(vals) = batch.r_we_ohm {
        ds.r_we_ohm.get_or_insert_with(Vec::new).extend_from_slice(&vals);
    }
    if let Some(vals) = batch.temp_k {
        ds.temp_k.get_or_insert_with(Vec::new).extend_from_slice(&vals);
    }
    ds.segments.clear();
    ds.ensure_segments();
    let summary = ds.summary();
    let snapshot = build_channel_snapshot(ds, path, true);
    Some((summary, snapshot))
}

fn snapshot_existing_dataset(
    workspace: &WorkspaceState,
    dataset_id: &str,
    path: &Path,
    incremental_tail_used: bool,
) -> Option<(DatasetSummary, LiveChannelSnapshot)> {
    let map = lock_unpoisoned(&workspace.datasets);
    let ds = map.get(dataset_id)?;
    Some((
        ds.summary(),
        build_channel_snapshot(ds, path, incremental_tail_used),
    ))
}

/// Initialize line-offset incremental tail tracking for a delimited ASCII file (`.mpt`/`.csv`/`.txt`/`.tsv`).
fn init_text_tail_state(path: &Path, dataset_id: &str) -> Option<FileTailState> {
    let raw = fs::read(path).ok()?;
    let (text, _) = decode_text_auto(&raw, None);

    // Find the column header row (contains recognizable electrochemistry headers)
    let mut header_line_opt: Option<&str> = None;
    for line in text.lines().take(120) {
        let low = line.to_lowercase();
        if (low.contains("time") || low.contains("ewe") || low.contains("potential") || low.contains("freq"))
            && (low.contains('\t') || low.contains(',') || low.contains(';'))
        {
            header_line_opt = Some(line);
        }
    }
    let header_line = header_line_opt?;
    let delimiter = if header_line.contains('\t') {
        '\t'
    } else if header_line.contains(';') {
        ';'
    } else {
        ','
    };

    let headers: Vec<String> = header_line
        .split(delimiter)
        .map(|s| s.trim().to_lowercase())
        .collect();
    let mut time_col = None;
    let mut e_col = None;
    let mut i_col = None;
    let mut freq_col = None;
    let mut zre_col = None;
    let mut zim_col = None;

    for (idx, h) in headers.iter().enumerate() {
        if time_col.is_none() && (h.starts_with("time") || h == "t/s" || h.contains("time (s)")) {
            let scale = if h.contains("ms") { 1e-3 } else { 1.0 };
            time_col = Some((idx, scale));
        } else if e_col.is_none()
            && (h.contains("ewe") || h.contains("potential") || h == "v" || h == "e/v")
        {
            let scale = if h.contains("mv") { 1e-3 } else { 1.0 };
            e_col = Some((idx, scale));
        } else if i_col.is_none()
            && (h == "i/ma"
                || h == "<i>/ma"
                || h == "i/a"
                || h.contains("current")
                || h.contains("i ("))
        {
            let scale = if h.contains("ma") {
                1e-3
            } else if h.contains("ua") || h.contains("µa") {
                1e-6
            } else {
                1.0
            };
            i_col = Some((idx, scale));
        } else if freq_col.is_none() && h.contains("freq") {
            freq_col = Some((idx, 1.0));
        } else if zre_col.is_none() && (h.contains("re(z)") || h.contains("z'") || h.contains("z_re")) {
            zre_col = Some((idx, 1.0));
        } else if zim_col.is_none() && (h.contains("im(z)") || h.contains("z''") || h.contains("z_im")) {
            let sign = if h.contains("-im") || h.contains("-z") {
                -1.0
            } else {
                1.0
            };
            zim_col = Some((idx, sign));
        }
    }

    if time_col.is_none() && e_col.is_none() && freq_col.is_none() {
        return None;
    }

    // Align byte offset strictly to the last newline so any partial trailing line is re-read cleanly once complete
    let byte_offset = match raw.iter().rposition(|&b| b == b'\n') {
        Some(pos) => (pos + 1) as u64,
        None => raw.len() as u64,
    };

    let decimal_comma = delimiter != ','
        && text
            .lines()
            .rev()
            .take(5)
            .any(|l| l.split(delimiter).any(|tok| tok.trim().contains(',')));

    Some(FileTailState::Text {
        dataset_id: dataset_id.to_string(),
        byte_offset,
        delimiter,
        decimal_comma,
        time_col,
        e_col,
        i_col,
        freq_col,
        zre_col,
        zim_col,
    })
}

#[allow(clippy::too_many_arguments)]
fn read_text_tail_lines(
    path: &Path,
    prev_offset: u64,
    delimiter: char,
    decimal_comma: bool,
    time_col: Option<(usize, f64)>,
    e_col: Option<(usize, f64)>,
    i_col: Option<(usize, f64)>,
    freq_col: Option<(usize, f64)>,
    zre_col: Option<(usize, f64)>,
    zim_col: Option<(usize, f64)>,
) -> Result<Option<(u64, MprTailBatch)>, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    let cur_len = meta.len();
    if cur_len < prev_offset {
        // File was truncated/rewritten -> signal full reload
        return Ok(None);
    }
    if cur_len == prev_offset {
        return Ok(Some((prev_offset, MprTailBatch::default())));
    }

    let mut f = File::open(path).map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(prev_offset))
        .map_err(|e| e.to_string())?;
    let mut delta = Vec::new();
    f.read_to_end(&mut delta).map_err(|e| e.to_string())?;

    // Only consume up to the last '\n' so half-written lines are safely skipped until finished!
    let Some(last_nl) = delta.iter().rposition(|&b| b == b'\n') else {
        return Ok(Some((prev_offset, MprTailBatch::default())));
    };
    let complete_slice = &delta[..=last_nl];
    let new_offset = prev_offset + complete_slice.len() as u64;
    let (chunk_str, _) = decode_text_auto(complete_slice, None);

    let mut batch = MprTailBatch::default();
    let parse_tok = |tok: &str| -> Option<f64> {
        let s = tok.trim();
        if s.is_empty() {
            return None;
        }
        let v = if decimal_comma {
            s.replace(',', ".").parse::<f64>().ok()?
        } else {
            s.parse::<f64>().ok()?
        };
        if v.is_finite() { Some(v) } else { None }
    };

    for line in chunk_str.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let toks: Vec<&str> = trimmed.split(delimiter).collect();
        let tv = time_col.and_then(|(idx, sc)| toks.get(idx).and_then(|t| parse_tok(t)).map(|v| v * sc));
        let ev = e_col.and_then(|(idx, sc)| toks.get(idx).and_then(|t| parse_tok(t)).map(|v| v * sc));
        let iv = i_col.and_then(|(idx, sc)| toks.get(idx).and_then(|t| parse_tok(t)).map(|v| v * sc));
        let fv = freq_col.and_then(|(idx, sc)| toks.get(idx).and_then(|t| parse_tok(t)).map(|v| v * sc));
        let rv = zre_col.and_then(|(idx, sc)| toks.get(idx).and_then(|t| parse_tok(t)).map(|v| v * sc));
        let xv = zim_col.and_then(|(idx, sc)| toks.get(idx).and_then(|t| parse_tok(t)).map(|v| v * sc));

        if tv.is_none() && ev.is_none() && fv.is_none() {
            continue;
        }
        if let Some(v) = tv {
            batch.time_s.push(v);
        }
        if let Some(v) = ev {
            batch.e_we_v.push(v);
        }
        if let Some(v) = iv {
            batch.current_a.push(v);
        }
        if let Some(v) = fv {
            batch.freq_hz.get_or_insert_with(Vec::new).push(v);
        }
        if let Some(v) = rv {
            batch.z_re_ohm.get_or_insert_with(Vec::new).push(v);
        }
        if let Some(v) = xv {
            batch.z_im_ohm.get_or_insert_with(Vec::new).push(v);
        }
        batch.rows_added += 1;
    }

    Ok(Some((new_offset, batch)))
}

struct WatchInner {
    active: bool,
    folder_path: Option<PathBuf>,
    locked_file_path: Option<PathBuf>,
    watched_files_count: usize,
    recent_events: Vec<WatchEvent>,
    channels: BTreeMap<String, LiveChannelSnapshot>,
    stop_flag: Option<Arc<AtomicBool>>,
}

/// Cross-platform pure-Rust polling Watch Folder service (Scheme A: Universal Local Live View).
/// Uses `IncrementalReader` (`.mpr` zero-copy tailing + ASCII line-offset tailing) with
/// 150ms × 3 lock-file backoff retries and live multi-channel status & diagnostics cards.
pub struct WatchFolderManager {
    inner: Arc<Mutex<WatchInner>>,
}

impl Default for WatchFolderManager {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(WatchInner {
                active: false,
                folder_path: None,
                locked_file_path: None,
                watched_files_count: 0,
                recent_events: Vec::new(),
                channels: BTreeMap::new(),
                stop_flag: None,
            })),
        }
    }
}

/// Any file modified within the last 10 minutes when Watch Folder starts is immediately
/// loaded as the active "Live Now Playing" candidate so users never face a blank screen.
pub const RECENT_ACTIVE_WINDOW_MS: u128 = 10 * 60 * 1000;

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
            channels: guard.channels.values().cloned().collect(),
            locked_file_path: guard
                .locked_file_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
        }
    }

    /// Start watching `folder` in a background thread.
    /// Immediately loads the newest file modified within the last 10 minutes (if any) so the UI
    /// displays the live channel right away, then streams incremental updates via `on_update`.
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
            crate::logger::log_warn(
                crate::logger::LogCategory::Watcher,
                None,
                "Watch Folder unsupported on iOS sandbox; staying in offline mode",
                None,
            );
            return Ok(self.status());
        }
        if !folder.exists() || !folder.is_dir() {
            let msg = format!("instErr.WATCH_DIR_INVALID|{}", folder.display());
            crate::logger::log_error(
                crate::logger::LogCategory::Watcher,
                None,
                format!("Watch Folder failed to start: invalid directory '{}'", folder.display()),
                Some("Verify the folder exists and ElectroChem Studio has read permission.".to_string()),
            );
            return Err(msg);
        }

        // Stop any previously running watcher cleanly
        self.stop();

        let t0 = std::time::Instant::now();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let initial_snapshot = scan_dir_fingerprints(&folder);
        {
            let mut guard = lock_unpoisoned(&self.inner);
            guard.active = true;
            guard.folder_path = Some(folder.clone());
            guard.watched_files_count = initial_snapshot.len();
            guard.channels.clear();
            guard.stop_flag = Some(stop_flag.clone());
        }

        crate::logger::log_info(
            crate::logger::LogCategory::Watcher,
            Some(t0.elapsed().as_secs_f64() * 1e3),
            format!(
                "Watch Folder started on '{}' ({} tracked files, poll={}ms)",
                folder.display(),
                initial_snapshot.len(),
                poll_interval_ms
            ),
            None,
        );

        let mut reader = IncrementalReader::new();

        // Immediate pickup: if any supported file was modified within the last 10 minutes,
        // load the newest one right away as the active "Live Now Playing" candidate.
        let now_ms = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let newest_recent = initial_snapshot
            .iter()
            .filter(|(_, (_, mtime_ms))| {
                *mtime_ms > 0 && now_ms.saturating_sub(*mtime_ms) <= RECENT_ACTIVE_WINDOW_MS
            })
            .max_by_key(|(_, (_, mtime_ms))| *mtime_ms)
            .map(|(p, _)| p.clone());

        if let Some(recent_path) = newest_recent {
            let sync_t0 = std::time::Instant::now();
            match reader.sync_file(&recent_path, &workspace) {
                Ok(outcome) => {
                    let ms = sync_t0.elapsed().as_secs_f64() * 1e3;
                    crate::logger::log_info(
                        crate::logger::LogCategory::Watcher,
                        Some(ms),
                        format!(
                            "Initial live pickup loaded '{}' ({} pts, channel={})",
                            outcome.summary.name,
                            outcome.summary.row_count,
                            outcome.snapshot.channel_label
                        ),
                        Some(format!("path={}", recent_path.display())),
                    );
                    let ev = WatchEvent {
                        path: recent_path.to_string_lossy().to_string(),
                        dataset_id: outcome.summary.id.clone(),
                        dataset_name: outcome.summary.name.clone(),
                        action: "created".to_string(),
                        error: None,
                        timestamp_iso8601: Utc::now().to_rfc3339(),
                    };
                    push_event_and_channel(&self.inner, ev.clone(), Some(outcome.snapshot));
                    on_update(ev, Some(outcome.summary));
                }
                Err(err) => {
                    crate::logger::log_error(
                        crate::logger::LogCategory::Watcher,
                        Some(sync_t0.elapsed().as_secs_f64() * 1e3),
                        format!(
                            "Initial live pickup failed for '{}'",
                            recent_path.display()
                        ),
                        Some(err.clone()),
                    );
                    let ev = WatchEvent {
                        path: recent_path.to_string_lossy().to_string(),
                        dataset_id: String::new(),
                        dataset_name: recent_path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("unknown")
                            .to_string(),
                        action: "error".to_string(),
                        error: Some(err),
                        timestamp_iso8601: Utc::now().to_rfc3339(),
                    };
                    push_event_and_channel(&self.inner, ev.clone(), None);
                    on_update(ev, None);
                }
            }
        }

        let inner_ref = self.inner.clone();
        let stop_ref = stop_flag.clone();
        let interval = Duration::from_millis(poll_interval_ms.clamp(150, 10_000));

        thread::spawn(move || {
            let mut known = initial_snapshot;
            let mut tick: u64 = 0;

            while !stop_ref.load(Ordering::Relaxed) {
                thread::sleep(interval);
                if stop_ref.load(Ordering::Relaxed) {
                    break;
                }
                tick = tick.wrapping_add(1);
                let locked_opt = {
                    let guard = lock_unpoisoned(&inner_ref);
                    guard.locked_file_path.clone()
                };

                let mut changed: Vec<(PathBuf, &'static str)> = Vec::new();
                let next_known = if let Some(ref locked_path) = locked_opt {
                    if tick % 10 != 0 && locked_path.is_file() && !is_ignored_temp_watch_file(locked_path) {
                        if let Ok(meta) = fs::metadata(locked_path) {
                            let mtime_ms = meta
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                .map(|d| d.as_millis())
                                .unwrap_or(0);
                            let fp = (meta.len(), mtime_ms);
                            match known.get(locked_path) {
                                None => changed.push((locked_path.clone(), "created")),
                                Some(prev) if *prev != fp => {
                                    changed.push((locked_path.clone(), "updated"))
                                }
                                _ => {}
                            }
                            let mut updated = known;
                            updated.insert(locked_path.clone(), fp);
                            updated
                        } else {
                            known
                        }
                    } else {
                        let current = scan_dir_fingerprints(&folder);
                        for (path, fp) in &current {
                            match known.get(path) {
                                None => changed.push((path.clone(), "created")),
                                Some(prev) if prev != fp => changed.push((path.clone(), "updated")),
                                _ => {}
                            }
                        }
                        let mut guard = lock_unpoisoned(&inner_ref);
                        guard.watched_files_count = current.len();
                        current
                    }
                } else {
                    let current = scan_dir_fingerprints(&folder);
                    for (path, fp) in &current {
                        match known.get(path) {
                            None => changed.push((path.clone(), "created")),
                            Some(prev) if prev != fp => changed.push((path.clone(), "updated")),
                            _ => {}
                        }
                    }
                    let mut guard = lock_unpoisoned(&inner_ref);
                    guard.watched_files_count = current.len();
                    current
                };

                for (path, action) in changed {
                    let sync_t0 = std::time::Instant::now();
                    match reader.sync_file(&path, &workspace) {
                        Ok(outcome) => {
                            let ms = sync_t0.elapsed().as_secs_f64() * 1e3;
                            crate::logger::log_info(
                                crate::logger::LogCategory::Watcher,
                                Some(ms),
                                format!(
                                    "Watch {} '{}' (+{} pts, total={}, mode={})",
                                    action,
                                    outcome.summary.name,
                                    outcome.rows_added,
                                    outcome.summary.row_count,
                                    if outcome.used_tail { "tail" } else { "full" }
                                ),
                                Some(format!("path={}", path.display())),
                            );
                            let ev = WatchEvent {
                                path: path.to_string_lossy().to_string(),
                                dataset_id: outcome.summary.id.clone(),
                                dataset_name: outcome.summary.name.clone(),
                                action: action.to_string(),
                                error: None,
                                timestamp_iso8601: Utc::now().to_rfc3339(),
                            };
                            push_event_and_channel(&inner_ref, ev.clone(), Some(outcome.snapshot));
                            on_update(ev, Some(outcome.summary));
                        }
                        Err(err) => {
                            crate::logger::log_error(
                                crate::logger::LogCategory::Watcher,
                                Some(sync_t0.elapsed().as_secs_f64() * 1e3),
                                format!("Watch sync failed for '{}'", path.display()),
                                Some(err.clone()),
                            );
                            let ev = WatchEvent {
                                path: path.to_string_lossy().to_string(),
                                dataset_id: String::new(),
                                dataset_name: path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("unknown")
                                    .to_string(),
                                action: "error".to_string(),
                                error: Some(err),
                                timestamp_iso8601: Utc::now().to_rfc3339(),
                            };
                            push_event_and_channel(&inner_ref, ev.clone(), None);
                            on_update(ev, None);
                        }
                    }
                }
                known = next_known;
            }
        });

        Ok(self.status())
    }

    /// Lock Watch Folder directly onto a real instrument output file (e.g. from EC-Lab `GetDataFileName`).
    /// Starts watching `file_path`'s parent directory if not already watching it, records `locked_file_path`,
    /// and immediately syncs the file if it already exists on disk.
    pub fn lock_to_file<F>(
        &self,
        file_path: PathBuf,
        workspace: Arc<WorkspaceState>,
        poll_interval_ms: u64,
        on_update: F,
    ) -> Result<WatchFolderStatus, String>
    where
        F: Fn(WatchEvent, Option<DatasetSummary>) + Send + Sync + 'static,
    {
        let parent_dir = if file_path.is_dir() {
            file_path.clone()
        } else {
            file_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| format!("instErr.WATCH_DIR_INVALID|{}", file_path.display()))?
        };

        let already_watching_parent = {
            let guard = lock_unpoisoned(&self.inner);
            guard.active && guard.folder_path.as_ref() == Some(&parent_dir)
        };

        if !already_watching_parent && parent_dir.is_dir() {
            let _ = self.start(parent_dir.clone(), workspace.clone(), poll_interval_ms, on_update)?;
        }

        {
            let mut guard = lock_unpoisoned(&self.inner);
            guard.locked_file_path = if file_path.is_dir() {
                None
            } else {
                Some(file_path.clone())
            };
        }

        if file_path.is_file() && !is_ignored_temp_watch_file(&file_path) {
            let _ = self.force_sync_file(&file_path, &workspace);
        }

        Ok(self.status())
    }

    /// Force an immediate read/sync of a specific file (used on experiment completion to ensure
    /// the final rows flushed by EC-Lab are captured before displaying results).
    pub fn force_sync_file(
        &self,
        file_path: &Path,
        workspace: &WorkspaceState,
    ) -> Result<Option<IncrementalSyncOutcome>, String> {
        if !file_path.is_file() || is_ignored_temp_watch_file(file_path) {
            return Ok(None);
        }
        let mut reader = IncrementalReader::new();
        let outcome = reader.sync_file(file_path, workspace)?;
        let ev = WatchEvent {
            path: file_path.to_string_lossy().to_string(),
            dataset_id: outcome.summary.id.clone(),
            dataset_name: outcome.summary.name.clone(),
            action: "updated".to_string(),
            error: None,
            timestamp_iso8601: Utc::now().to_rfc3339(),
        };
        push_event_and_channel(&self.inner, ev, Some(outcome.snapshot.clone()));
        Ok(Some(outcome))
    }

    pub fn stop(&self) -> WatchFolderStatus {
        let mut guard = lock_unpoisoned(&self.inner);
        let was_active = guard.active;
        if let Some(flag) = guard.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        guard.active = false;
        guard.locked_file_path = None;
        let folder_str = guard
            .folder_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string());
        if was_active {
            crate::logger::log_info(
                crate::logger::LogCategory::Watcher,
                None,
                format!(
                    "Watch Folder stopped ({})",
                    folder_str.as_deref().unwrap_or("none")
                ),
                None,
            );
        }
        WatchFolderStatus {
            supported: Self::is_supported(),
            active: false,
            folder_path: folder_str,
            watched_files_count: guard.watched_files_count,
            recent_events: guard.recent_events.clone(),
            channels: guard.channels.values().cloned().collect(),
            locked_file_path: None,
        }
    }
}

/// Returns `true` for dotfiles, temp files (`~*`, `*.tmp`), and auto-generated temporary
/// EC-Lab settings files (`electrochem_d*_c*_*.mps`) so 0-point temp `.mps` files never pollute
/// the Live Watch channel list or plot switcher.
pub fn is_ignored_temp_watch_file(path: &Path) -> bool {
    static RE_TEMP_MPS: OnceLock<Regex> = OnceLock::new();
    let raw = path.to_string_lossy();
    let name = raw
        .rsplit(['/', '\\'])
        .find(|s| !s.is_empty())
        .unwrap_or("");
    if name.is_empty() {
        return true;
    }
    if name.starts_with('.') || name.starts_with('~') || name.to_ascii_lowercase().ends_with(".tmp") {
        return true;
    }
    let re = RE_TEMP_MPS.get_or_init(|| {
        Regex::new(r"(?i)^electrochem_d\d+_c\d+_.*\.mps$").expect("static regex: RE_TEMP_MPS")
    });
    re.is_match(name)
}

/// Reveal a file or open a directory in the host OS file manager (`explorer.exe` / `open` / `xdg-open`).
pub fn open_path_in_file_manager(path: &Path) -> Result<String, String> {
    let raw = path.to_string_lossy().trim().to_string();
    if raw.is_empty() || raw.chars().any(|c| c.is_control()) {
        return Err("instErr.WATCH_DIR_INVALID|invalid path".to_string());
    }
    #[cfg(target_os = "ios")]
    {
        let _ = raw;
        return Err("instErr.EXPLORER_UNSUPPORTED_IOS".to_string());
    }
    #[cfg(not(target_os = "ios"))]
    {
        let target = if path.exists() {
            path.to_path_buf()
        } else if let Some(parent) = path.parent().filter(|p| p.is_dir()) {
            parent.to_path_buf()
        } else {
            return Err(format!("instErr.WATCH_DIR_INVALID|path not found: {raw}"));
        };
        let target_str = target.to_string_lossy().to_string();

        #[cfg(target_os = "windows")]
        {
            let norm = crate::instrument::biologic_bridge::normalize_windows_com_path(&target)
                .unwrap_or_else(|_| target_str.clone());
            let mut cmd = std::process::Command::new("explorer.exe");
            if target.is_file() {
                cmd.arg(format!("/select,{norm}"));
            } else {
                cmd.arg(&norm);
            }
            cmd.spawn()
                .map_err(|e| format!("instErr.WATCH_DIR_INVALID|{e}"))?;
            return Ok(norm);
        }
        #[cfg(target_os = "macos")]
        {
            let mut cmd = std::process::Command::new("open");
            if target.is_file() {
                cmd.arg("-R").arg(&target_str);
            } else {
                cmd.arg(&target_str);
            }
            cmd.spawn()
                .map_err(|e| format!("instErr.WATCH_DIR_INVALID|{e}"))?;
            return Ok(target_str);
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let open_dir = if target.is_dir() {
                target_str.clone()
            } else {
                target
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| target_str.clone())
            };
            std::process::Command::new("xdg-open")
                .arg(&open_dir)
                .spawn()
                .map_err(|e| format!("instErr.WATCH_DIR_INVALID|{e}"))?;
            Ok(open_dir)
        }
    }
}

fn push_event_and_channel(
    inner: &Arc<Mutex<WatchInner>>,
    ev: WatchEvent,
    channel: Option<LiveChannelSnapshot>,
) {
    let mut guard = lock_unpoisoned(inner);
    guard.recent_events.insert(0, ev);
    if guard.recent_events.len() > 50 {
        guard.recent_events.truncate(50);
    }
    if let Some(ch) = channel {
        guard.channels.insert(ch.channel_key.clone(), ch);
    }
}

fn is_watched_file(path: &Path) -> bool {
    if !path.is_file() || is_ignored_temp_watch_file(path) {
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
