use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::error::lock_unpoisoned;
use crate::export::atomic_write;

pub const DEFAULT_LOG_CAPACITY: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LogCategory {
    Ingest,
    Gcd,
    Cv,
    Eis,
    Watcher,
    Instrument,
    Ipc,
}

impl LogCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ingest => "INGEST",
            Self::Gcd => "GCD",
            Self::Cv => "CV",
            Self::Eis => "EIS",
            Self::Watcher => "WATCHER",
            Self::Instrument => "INSTRUMENT",
            Self::Ipc => "IPC",
        }
    }
}

/// Structured application diagnostic and performance telemetry log entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: u64,
    pub timestamp: String,
    pub level: LogLevel,
    pub category: LogCategory,
    #[serde(default)]
    pub duration_ms: Option<f64>,
    pub message: String,
    #[serde(default)]
    pub detail: Option<String>,
}

type LogSink = Arc<dyn Fn(&LogEntry) + Send + Sync>;

/// Thread-safe, zero-panic bounded ring-buffer logger (default capacity: 2,000 entries).
/// Pushes live entries to an optional event sink (e.g. Tauri `app-log-entry`) outside the buffer lock.
pub struct AppLogger {
    capacity: usize,
    entries: Mutex<VecDeque<LogEntry>>,
    next_id: AtomicU64,
    sink: Mutex<Option<LogSink>>,
}

impl Default for AppLogger {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_LOG_CAPACITY)
    }
}

impl AppLogger {
    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            entries: Mutex::new(VecDeque::with_capacity(cap.min(2048))),
            next_id: AtomicU64::new(1),
            sink: Mutex::new(None),
        }
    }

    /// Attach a real-time event sink (such as Tauri `AppHandle::emit("app-log-entry", ...)`).
    pub fn set_sink<F>(&self, sink: F)
    where
        F: Fn(&LogEntry) + Send + Sync + 'static,
    {
        let mut guard = lock_unpoisoned(&self.sink);
        *guard = Some(Arc::new(sink));
    }

    pub fn clear_sink(&self) {
        let mut guard = lock_unpoisoned(&self.sink);
        *guard = None;
    }

    /// Record a new log entry into the ring buffer and notify the live sink if attached.
    pub fn record(
        &self,
        level: LogLevel,
        category: LogCategory,
        duration_ms: Option<f64>,
        message: impl Into<String>,
        detail: Option<String>,
    ) -> LogEntry {
        let entry = LogEntry {
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
            timestamp: Utc::now().to_rfc3339(),
            level,
            category,
            duration_ms: duration_ms.filter(|d| d.is_finite() && *d >= 0.0),
            message: message.into(),
            detail: detail.filter(|s| !s.trim().is_empty()),
        };

        {
            let mut buf = lock_unpoisoned(&self.entries);
            while buf.len() >= self.capacity {
                let _ = buf.pop_front();
            }
            buf.push_back(entry.clone());
        }

        let sink_opt = lock_unpoisoned(&self.sink).clone();
        if let Some(sink) = sink_opt {
            sink(&entry);
        }

        entry
    }

    /// Snapshot all buffered entries in chronological order (oldest → newest).
    pub fn snapshot(&self) -> Vec<LogEntry> {
        let buf = lock_unpoisoned(&self.entries);
        buf.iter().cloned().collect()
    }

    pub fn len(&self) -> usize {
        lock_unpoisoned(&self.entries).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn clear(&self) {
        let mut buf = lock_unpoisoned(&self.entries);
        buf.clear();
    }

    /// Format a full diagnostic `.log` report containing OS/architecture, app version,
    /// recent performance telemetry summary by category, and all chronological log entries.
    pub fn format_diagnostic_report(&self, app_version: &str) -> String {
        let entries = self.snapshot();
        let mut out = String::with_capacity(4096 + entries.len() * 140);
        out.push_str("====================================================================\n");
        out.push_str("ElectroChem Studio — Diagnostic & Performance Telemetry Log\n");
        out.push_str("====================================================================\n");
        out.push_str(&format!("Generated (UTC): {}\n", Utc::now().to_rfc3339()));
        out.push_str(&format!("App Version    : {app_version}\n"));
        out.push_str(&format!(
            "Platform       : {} ({})\n",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
        out.push_str(&format!(
            "Buffered Logs  : {} / {}\n",
            entries.len(),
            self.capacity
        ));

        // Aggregate recent performance metrics by category
        let mut stats: BTreeMap<LogCategory, (usize, f64, f64)> = BTreeMap::new();
        for e in &entries {
            if let Some(ms) = e.duration_ms {
                let s = stats.entry(e.category).or_insert((0, 0.0, 0.0));
                s.0 += 1;
                s.1 += ms;
                if ms > s.2 {
                    s.2 = ms;
                }
            }
        }
        if !stats.is_empty() {
            out.push_str("\n--- Performance Summary (Timed Operations) ---\n");
            for (cat, (count, total_ms, max_ms)) in stats {
                let avg_ms = total_ms / (count.max(1) as f64);
                out.push_str(&format!(
                    "  {:<11} count={:<4} avg={:>8.1} ms  max={:>8.1} ms  total={:>9.1} ms\n",
                    cat.as_str(),
                    count,
                    avg_ms,
                    max_ms,
                    total_ms
                ));
            }
        }

        out.push_str("\n--- Chronological Log Entries ---\n");
        for e in &entries {
            let dur = e
                .duration_ms
                .map(|ms| format!(" [{ms:.1} ms]"))
                .unwrap_or_default();
            out.push_str(&format!(
                "{} [{}] [{}]{} {}\n",
                e.timestamp,
                e.level.as_str(),
                e.category.as_str(),
                dur,
                e.message
            ));
            if let Some(ref d) = e.detail {
                for line in d.lines() {
                    out.push_str(&format!("    | {line}\n"));
                }
            }
        }
        out
    }

    /// Atomically export the formatted diagnostic `.log` report to disk.
    pub fn export_to_file(&self, target_path: &Path, app_version: &str) -> Result<String, String> {
        let report = self.format_diagnostic_report(app_version);
        atomic_write(target_path, |tmp| {
            fs::write(tmp, report.as_bytes())?;
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        Ok(target_path.to_string_lossy().to_string())
    }
}

static GLOBAL_LOGGER: OnceLock<Arc<AppLogger>> = OnceLock::new();

pub fn global_logger() -> &'static Arc<AppLogger> {
    GLOBAL_LOGGER.get_or_init(|| Arc::new(AppLogger::default()))
}

pub fn log_debug(
    category: LogCategory,
    duration_ms: Option<f64>,
    message: impl Into<String>,
    detail: Option<String>,
) -> LogEntry {
    global_logger().record(LogLevel::Debug, category, duration_ms, message, detail)
}

pub fn log_info(
    category: LogCategory,
    duration_ms: Option<f64>,
    message: impl Into<String>,
    detail: Option<String>,
) -> LogEntry {
    global_logger().record(LogLevel::Info, category, duration_ms, message, detail)
}

pub fn log_warn(
    category: LogCategory,
    duration_ms: Option<f64>,
    message: impl Into<String>,
    detail: Option<String>,
) -> LogEntry {
    global_logger().record(LogLevel::Warn, category, duration_ms, message, detail)
}

pub fn log_error(
    category: LogCategory,
    duration_ms: Option<f64>,
    message: impl Into<String>,
    detail: Option<String>,
) -> LogEntry {
    global_logger().record(LogLevel::Error, category, duration_ms, message, detail)
}
