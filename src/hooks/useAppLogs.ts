import { useCallback, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { backend, isTauriRuntime, pickLogSaveNative } from "../api/bridge";
import type { LogEntry } from "../types/electrochem";

export const MAX_FRONTEND_LOGS = 2000;
export const APP_VERSION = "1.9.1";

/**
 * Format buffered logs + client environment + category timing telemetry into a copyable / exportable report.
 */
export function formatDiagnosticLogText(entries: LogEntry[]): string {
  const lines: string[] = [
    "====================================================================",
    "ElectroChem Studio — Diagnostic & Performance Telemetry Log",
    "====================================================================",
    `Generated (UTC): ${new Date().toISOString()}`,
    `App Version    : ${APP_VERSION}`,
    `User Agent     : ${typeof navigator !== "undefined" ? navigator.userAgent : "node/test"}`,
    `Buffered Logs  : ${entries.length} / ${MAX_FRONTEND_LOGS}`,
  ];

  const perfByCat = new Map<string, { count: number; totalMs: number; maxMs: number }>();
  for (const e of entries) {
    if (typeof e.duration_ms === "number" && Number.isFinite(e.duration_ms)) {
      const cur = perfByCat.get(e.category) ?? { count: 0, totalMs: 0, maxMs: 0 };
      cur.count += 1;
      cur.totalMs += e.duration_ms;
      if (e.duration_ms > cur.maxMs) cur.maxMs = e.duration_ms;
      perfByCat.set(e.category, cur);
    }
  }
  if (perfByCat.size > 0) {
    lines.push("", "--- Performance Summary (Timed Operations) ---");
    for (const [cat, st] of perfByCat.entries()) {
      const avg = st.totalMs / Math.max(1, st.count);
      lines.push(
        `  ${cat.padEnd(11)} count=${String(st.count).padEnd(4)} avg=${avg.toFixed(1).padStart(7)} ms  max=${st.maxMs.toFixed(1).padStart(7)} ms  total=${st.totalMs.toFixed(1).padStart(8)} ms`
      );
    }
  }

  lines.push("", "--- Chronological Log Entries ---");
  for (const e of entries) {
    const dur =
      typeof e.duration_ms === "number" && Number.isFinite(e.duration_ms)
        ? ` [${e.duration_ms.toFixed(1)} ms]`
        : "";
    lines.push(`${e.timestamp} [${e.level}] [${e.category}]${dur} ${e.message}`);
    if (e.detail) {
      for (const dl of e.detail.split(/\r?\n/)) {
        lines.push(`    | ${dl}`);
      }
    }
  }
  return lines.join("\n") + "\n";
}

export function useAppLogs() {
  const [logs, setLogs] = useState<LogEntry[]>([]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlisten: (() => void) | null = null;

    backend
      .getAppLogs()
      .then((initial) => {
        if (!disposed) setLogs(initial.slice(-MAX_FRONTEND_LOGS));
      })
      .catch(() => {});

    listen<LogEntry>("app-log-entry", (ev) => {
      if (disposed) return;
      const entry = ev.payload;
      setLogs((prev) => {
        const next = [...prev, entry];
        return next.length > MAX_FRONTEND_LOGS
          ? next.slice(next.length - MAX_FRONTEND_LOGS)
          : next;
      });
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const errorCount = useMemo(
    () => logs.filter((l) => l.level === "ERROR").length,
    [logs]
  );

  const warnCount = useMemo(
    () => logs.filter((l) => l.level === "WARN").length,
    [logs]
  );

  const clearLogs = useCallback(async () => {
    setLogs([]);
    if (isTauriRuntime()) {
      await backend.clearAppLogs().catch(() => {});
    }
  }, []);

  const exportLogs = useCallback(async (): Promise<string | null> => {
    const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
    const defaultName = `electrochem-studio-${APP_VERSION}-${stamp}.log`;
    if (isTauriRuntime()) {
      const target = await pickLogSaveNative(defaultName);
      if (!target) return null;
      return backend.exportAppLogs(target);
    }
    const text = formatDiagnosticLogText(logs);
    const blob = new Blob([text], { type: "text/plain;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = defaultName;
    a.click();
    URL.revokeObjectURL(url);
    return defaultName;
  }, [logs]);

  return {
    logs,
    errorCount,
    warnCount,
    clearLogs,
    exportLogs,
  };
}
