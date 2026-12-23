import React, { useEffect, useState } from "react";
import { Activity, AlertTriangle, Clock, ExternalLink, Layers, Zap } from "lucide-react";
import { useI18n } from "../i18n";
import { formatDiagnostic } from "../i18n/diagnostics";
import type { LiveChannelSnapshot } from "../types/electrochem";

export interface LiveMonitorPanelProps {
  channels: LiveChannelSnapshot[];
  onInspectDataset?: (datasetId: string) => void;
  /** Optional deterministic timestamp override (ms since epoch) used by unit tests. */
  nowMsOverride?: number;
}

function formatCurrentCompact(amps: number | null): string {
  if (amps === null || !Number.isFinite(amps)) return "—";
  const abs = Math.abs(amps);
  if (abs === 0) return "0.00 mA";
  if (abs < 1e-3) return `${(amps * 1e6).toFixed(2)} µA`;
  if (abs < 1.0) return `${(amps * 1e3).toFixed(3)} mA`;
  return `${amps.toFixed(3)} A`;
}

function formatPotentialCompact(volts: number | null): string {
  if (volts === null || !Number.isFinite(volts)) return "—";
  return `${volts.toFixed(4)} V`;
}

/**
 * Multi-Channel Live Monitor Dashboard (Scheme A — Live View).
 * Automatically groups incoming files (`_C01`, `_C02`, or vendor filenames) into live channel cards,
 * displays incremental tail sync badges, tracks seconds since last update (>10s stale alert),
 * and surfaces background physical diagnostic badges (OCV drift, CE anomaly, EIS Lin-KK).
 */
export const LiveMonitorPanel: React.FC<LiveMonitorPanelProps> = ({
  channels,
  onInspectDataset,
  nowMsOverride,
}) => {
  const { t, dict } = useI18n();
  const [nowMs, setNowMs] = useState<number>(() => nowMsOverride ?? Date.now());

  useEffect(() => {
    if (nowMsOverride !== undefined) {
      setNowMs(nowMsOverride);
      return;
    }
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [nowMsOverride]);

  const effectiveNow = nowMsOverride ?? nowMs;

  return (
    <div data-testid="live-monitor-panel" className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 font-semibold text-[11px]">
          <Activity size={13} style={{ color: "var(--ec-accent)" }} />
          <span>{t("hub.liveBoardTitle")}</span>
        </div>
        <span className="text-[10px] font-mono" style={{ color: "var(--ec-text-muted)" }}>
          {channels.length}
        </span>
      </div>

      {channels.length === 0 ? (
        <div
          data-testid="live-monitor-empty"
          className="ec-panel-elevated rounded-lg border p-3 text-[11px]"
          style={{ color: "var(--ec-text-muted)" }}
        >
          {t("hub.liveBoardEmpty")}
        </div>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
          {channels.map((ch) => {
            const elapsedSec = Math.max(
              0,
              Math.floor((effectiveNow - ch.last_updated_epoch_ms) / 1000)
            );
            const isStale = elapsedSec > 10;
            const diags = ch.live_diagnostics ?? [];

            return (
              <div
                key={ch.channel_key}
                data-testid={`live-channel-card-${ch.channel_key}`}
                className="ec-panel-elevated rounded-lg border p-2.5 space-y-2 transition-colors"
                style={{
                  borderColor: isStale ? "#F59E0B" : "var(--ec-border)",
                }}
              >
                {/* Header: Channel Badge + Technique + Sync Mode */}
                <div className="flex items-center justify-between gap-1.5">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span
                      className="px-1.5 py-0.5 rounded font-bold text-[10px] shrink-0"
                      style={{
                        backgroundColor: "var(--ec-accent)",
                        color: "var(--ec-accent-fg)",
                      }}
                    >
                      {ch.channel_label}
                    </span>
                    <span className="px-1.5 py-0.5 rounded text-[10px] font-mono border shrink-0">
                      {ch.technique}
                    </span>
                    <span
                      className="px-1.5 py-0.5 rounded text-[9px] font-semibold shrink-0"
                      style={{
                        backgroundColor: ch.incremental_tail_used
                          ? "rgba(16, 185, 129, 0.15)"
                          : "rgba(59, 130, 246, 0.14)",
                        color: ch.incremental_tail_used ? "#10B981" : "#3B82F6",
                      }}
                    >
                      {ch.incremental_tail_used
                        ? t("hub.liveTailBadge")
                        : t("hub.liveFullBadge")}
                    </span>
                  </div>
                  {onInspectDataset && (
                    <button
                      type="button"
                      data-testid={`live-inspect-${ch.channel_key}`}
                      onClick={() => onInspectDataset(ch.dataset_id)}
                      className="ec-btn !py-0.5 !px-1.5 !text-[10px] shrink-0"
                      title={t("hub.liveOpenPlot")}
                    >
                      <ExternalLink size={10} />
                      <span>{t("hub.liveOpenPlot")}</span>
                    </button>
                  )}
                </div>

                {/* Dataset Name */}
                <div
                  className="text-[11px] font-mono truncate"
                  style={{ color: "var(--ec-text-muted)" }}
                  title={ch.dataset_name}
                >
                  {ch.dataset_name}
                </div>

                {/* Live Telemetry Grid: E_we & I */}
                <div className="grid grid-cols-2 gap-1.5 font-mono text-[11px]">
                  <div
                    className="rounded border px-2 py-1"
                    style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-bg)" }}
                  >
                    <div className="text-[9px] flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                      <Zap size={9} /> E_we
                    </div>
                    <div className="font-bold">{formatPotentialCompact(ch.current_e_we_v)}</div>
                  </div>
                  <div
                    className="rounded border px-2 py-1"
                    style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-bg)" }}
                  >
                    <div className="text-[9px] flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                      <Activity size={9} /> I
                    </div>
                    <div className="font-bold">{formatCurrentCompact(ch.current_i_a)}</div>
                  </div>
                </div>

                {/* Cycles / Points + Elapsed Time / Stale Alert */}
                <div className="flex items-center justify-between gap-2 text-[10px]">
                  <span
                    className="flex items-center gap-1 font-mono"
                    style={{ color: "var(--ec-text-muted)" }}
                  >
                    <Layers size={10} />
                    {t("hub.liveCycles")}: <strong>{ch.cycle_count}</strong> · {t("hub.livePoints")}:{" "}
                    <strong>{ch.point_count.toLocaleString()}</strong>
                  </span>

                  {isStale ? (
                    <span
                      data-testid={`live-stale-alert-${ch.channel_key}`}
                      className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded font-semibold"
                      style={{
                        backgroundColor: "rgba(245, 158, 11, 0.16)",
                        color: "#F59E0B",
                      }}
                    >
                      <AlertTriangle size={10} />
                      {t("hub.liveStaleAlert")} ({elapsedSec}
                      {t("hub.liveUpdatedAgo")})
                    </span>
                  ) : (
                    <span
                      className="inline-flex items-center gap-1 font-mono"
                      style={{ color: "#10B981" }}
                    >
                      <Clock size={10} />
                      {elapsedSec}
                      {t("hub.liveUpdatedAgo")}
                    </span>
                  )}
                </div>

                {/* Live Background Diagnostic Badges */}
                {diags.length > 0 && (
                  <div className="space-y-1 pt-1 border-t" style={{ borderColor: "var(--ec-border)" }}>
                    {diags.map((d, idx) => {
                      const fmt = formatDiagnostic(d, dict);
                      const isErr = d.severity === "Error";
                      const isWarn = d.severity === "Warning";
                      return (
                        <div
                          key={`${d.code}-${idx}`}
                          data-testid={`live-diag-${ch.channel_key}-${d.code}`}
                          className="rounded px-1.5 py-1 text-[10px] leading-snug flex items-start gap-1"
                          style={{
                            backgroundColor: isErr
                              ? "rgba(239, 68, 68, 0.14)"
                              : isWarn
                              ? "rgba(245, 158, 11, 0.14)"
                              : "rgba(59, 130, 246, 0.12)",
                            color: isErr ? "#EF4444" : isWarn ? "#F59E0B" : "#3B82F6",
                          }}
                        >
                          <AlertTriangle size={10} className="shrink-0 mt-0.5" />
                          <span>{fmt.message}</span>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};
