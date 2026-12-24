import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Copy,
  Download,
  ScrollText,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { useI18n } from "../i18n";
import { formatDiagnosticLogText } from "../hooks/useAppLogs";
import type { LogCategory, LogEntry, LogLevel } from "../types/electrochem";

export interface LogConsoleDrawerProps {
  open: boolean;
  logs: LogEntry[];
  onClose: () => void;
  onClear: () => void;
  onExport: () => Promise<string | null>;
}

const LEVELS: LogLevel[] = ["DEBUG", "INFO", "WARN", "ERROR"];
const CATEGORIES: LogCategory[] = [
  "INGEST",
  "GCD",
  "CV",
  "EIS",
  "WATCHER",
  "INSTRUMENT",
  "IPC",
];

function levelStyle(level: LogLevel): { bg: string; fg: string } {
  switch (level) {
    case "ERROR":
      return { bg: "rgba(239, 68, 68, 0.18)", fg: "#EF4444" };
    case "WARN":
      return { bg: "rgba(245, 158, 11, 0.18)", fg: "#F59E0B" };
    case "DEBUG":
      return { bg: "rgba(148, 163, 184, 0.16)", fg: "#94A3B8" };
    default:
      return { bg: "rgba(16, 185, 129, 0.14)", fg: "#10B981" };
  }
}

/**
 * Collapsible Bottom Diagnostic LOG & Performance Telemetry Drawer.
 * Zero screen footprint when closed; supports level/category filtering, keyword search,
 * auto-scroll, one-click full diagnostic copy, and atomic `.log` export.
 */
export const LogConsoleDrawer: React.FC<LogConsoleDrawerProps> = ({
  open,
  logs,
  onClose,
  onClear,
  onExport,
}) => {
  const { t } = useI18n();
  const [levelFilter, setLevelFilter] = useState<LogLevel | "ALL">("ALL");
  const [categoryFilter, setCategoryFilter] = useState<LogCategory | "ALL">("ALL");
  const [search, setSearch] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const [copied, setCopied] = useState(false);
  const [exportNote, setExportNote] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return logs.filter((e) => {
      if (levelFilter !== "ALL" && e.level !== levelFilter) return false;
      if (categoryFilter !== "ALL" && e.category !== categoryFilter) return false;
      if (q) {
        const hay = `${e.category} ${e.level} ${e.message} ${e.detail ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [logs, levelFilter, categoryFilter, search]);

  useEffect(() => {
    if (open && autoScroll && listRef.current) {
      listRef.current.scrollTop = listRef.current.scrollHeight;
    }
  }, [open, autoScroll, filtered.length]);

  if (!open) return null;

  const handleCopy = async () => {
    const text = formatDiagnosticLogText(logs);
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      }
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      setCopied(false);
    }
  };

  const handleExport = async () => {
    try {
      const saved = await onExport();
      if (saved) {
        setExportNote(`${t("logs.exported")}: ${saved}`);
        setTimeout(() => setExportNote(null), 4000);
      }
    } catch {
      // handled silently
    }
  };

  return (
    <section
      data-testid="log-console-drawer"
      aria-label={t("logs.title")}
      className="ec-panel border-t flex flex-col shrink-0 select-text"
      style={{ height: 240, borderColor: "var(--ec-border)" }}
    >
      {/* Toolbar */}
      <div
        className="ec-panel-elevated border-b px-3 py-1.5 flex flex-wrap items-center justify-between gap-2 text-[11px] shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-1.5 font-bold">
            <ScrollText size={13} style={{ color: "var(--ec-accent)" }} />
            <span>{t("logs.title")}</span>
            <span className="font-mono font-normal opacity-75">
              ({filtered.length}/{logs.length})
            </span>
          </span>

          <select
            aria-label={t("logs.allLevels")}
            data-testid="log-level-filter"
            value={levelFilter}
            onChange={(e) => setLevelFilter(e.target.value as LogLevel | "ALL")}
            className="ec-input !py-0.5 !text-[10px]"
          >
            <option value="ALL">{t("logs.allLevels")}</option>
            {LEVELS.map((lv) => (
              <option key={lv} value={lv}>
                {lv}
              </option>
            ))}
          </select>

          <select
            aria-label={t("logs.allCategories")}
            data-testid="log-category-filter"
            value={categoryFilter}
            onChange={(e) => setCategoryFilter(e.target.value as LogCategory | "ALL")}
            className="ec-input !py-0.5 !text-[10px]"
          >
            <option value="ALL">{t("logs.allCategories")}</option>
            {CATEGORIES.map((cat) => (
              <option key={cat} value={cat}>
                {cat}
              </option>
            ))}
          </select>

          <div className="relative flex items-center">
            <Search
              size={11}
              className="absolute left-2 pointer-events-none"
              style={{ color: "var(--ec-text-muted)" }}
            />
            <input
              type="text"
              data-testid="log-search-input"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t("logs.searchPlaceholder")}
              className="ec-input !pl-6 !py-0.5 !text-[10px] w-40 sm:w-52"
            />
          </div>

          <label className="inline-flex items-center gap-1 cursor-pointer text-[10px]">
            <input
              type="checkbox"
              checked={autoScroll}
              onChange={(e) => setAutoScroll(e.target.checked)}
            />
            <span>{t("logs.autoScroll")}</span>
          </label>
        </div>

        <div className="flex items-center gap-1.5">
          {exportNote && (
            <span className="text-[10px] font-mono text-emerald-400 truncate max-w-[200px]">
              {exportNote}
            </span>
          )}
          <button
            type="button"
            data-testid="log-copy-btn"
            onClick={() => void handleCopy()}
            className="ec-btn !py-0.5 !px-2 !text-[10px]"
          >
            {copied ? <Check size={11} className="text-emerald-400" /> : <Copy size={11} />}
            <span>{copied ? t("logs.copied") : t("logs.copyFull")}</span>
          </button>
          <button
            type="button"
            data-testid="log-export-btn"
            onClick={() => void handleExport()}
            className="ec-btn ec-btn-primary !py-0.5 !px-2 !text-[10px]"
          >
            <Download size={11} />
            <span>{t("logs.exportLog")}</span>
          </button>
          <button
            type="button"
            data-testid="log-clear-btn"
            onClick={onClear}
            className="ec-btn !py-0.5 !px-2 !text-[10px]"
            title={t("logs.clear")}
          >
            <Trash2 size={11} />
            <span className="hidden sm:inline">{t("logs.clear")}</span>
          </button>
          <button
            type="button"
            onClick={onClose}
            className="ec-btn !p-1"
            aria-label={t("common.close")}
          >
            <X size={12} />
          </button>
        </div>
      </div>

      {/* Scrollable Log Stream */}
      <div
        ref={listRef}
        className="flex-1 overflow-y-auto font-mono text-[11px] px-3 py-1.5 space-y-1"
        style={{ backgroundColor: "var(--ec-bg)" }}
      >
        {filtered.length === 0 ? (
          <div className="py-6 text-center font-sans text-xs" style={{ color: "var(--ec-text-muted)" }}>
            {t("logs.empty")}
          </div>
        ) : (
          filtered.map((entry) => {
            const st = levelStyle(entry.level);
            const timeShort = entry.timestamp.includes("T")
              ? entry.timestamp.split("T")[1].slice(0, 12)
              : entry.timestamp;
            return (
              <div
                key={entry.id}
                data-testid={`log-row-${entry.id}`}
                className="rounded px-1.5 py-0.5 leading-snug hover:bg-white/5"
              >
                <div className="flex flex-wrap items-baseline gap-1.5">
                  <span className="text-[10px] opacity-60 shrink-0">{timeShort}</span>
                  <span
                    className="px-1 rounded text-[9px] font-bold shrink-0"
                    style={{ backgroundColor: st.bg, color: st.fg }}
                  >
                    {entry.level}
                  </span>
                  <span
                    className="px-1 rounded text-[9px] font-semibold border shrink-0"
                    style={{ borderColor: "var(--ec-border)", color: "var(--ec-text-muted)" }}
                  >
                    {entry.category}
                  </span>
                  {typeof entry.duration_ms === "number" && (
                    <span
                      className="text-[10px] font-semibold shrink-0"
                      style={{ color: entry.duration_ms > 500 ? "#F59E0B" : "var(--ec-accent)" }}
                    >
                      [{entry.duration_ms.toFixed(1)} ms]
                    </span>
                  )}
                  <span className="break-all">{entry.message}</span>
                </div>
                {entry.detail && (
                  <pre
                    className="ml-6 mt-0.5 text-[10px] whitespace-pre-wrap break-all opacity-75"
                    style={{ color: "var(--ec-text-muted)" }}
                  >
                    {entry.detail}
                  </pre>
                )}
              </div>
            );
          })
        )}
      </div>
    </section>
  );
};
