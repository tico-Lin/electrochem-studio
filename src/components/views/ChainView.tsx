import React from "react";
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  GitBranch,
  Info,
  Lightbulb,
  RefreshCw,
  Zap,
} from "lucide-react";
import type { EChartsOption } from "echarts";
import { useI18n } from "../../i18n";
import { formatDiagnostic } from "../../i18n/diagnostics";
import { useTheme } from "../../theme";
import type {
  ChainAnalysisResult,
  ExperimentChain,
} from "../../types/electrochem";
import { EChartCanvas } from "../EChartCanvas";

interface ChainViewProps {
  chain: ExperimentChain;
  analysis: ChainAnalysisResult | null;
  busy: boolean;
  onRunAnalysis: (chainId: string, runCnls: boolean) => void;
  onApplyRs: (chainId: string, targetDatasetId: string | null, rsOhm: number) => void;
  onSelectDataset: (datasetId: string) => void;
}

export const ChainView: React.FC<ChainViewProps> = ({
  chain,
  analysis,
  busy,
  onRunAnalysis,
  onApplyRs,
  onSelectDataset,
}) => {
  const { t, dict } = useI18n();
  const { tokens } = useTheme();
  const cmp = analysis?.eis_comparison ?? null;
  const cyc = analysis?.cycling_bridge ?? null;

  const nyquistOption: EChartsOption = cmp
    ? {
        grid: { left: 68, right: 24, top: 38, bottom: 46 },
        xAxis: {
          type: "value",
          name: "Z' (Ω)",
          nameLocation: "middle",
          nameGap: 26,
          scale: true,
        },
        yAxis: {
          type: "value",
          name: "-Z'' (Ω)",
          nameLocation: "middle",
          nameGap: 48,
          scale: true,
        },
        series: [
          {
            name: `${t("chain.before")} (${cmp.before.label})`,
            type: "line",
            symbolSize: 5,
            data: cmp.before.z_re_ohm.map((r, i) => [r, cmp.before.neg_z_im_ohm[i]]),
            lineStyle: { width: 2, color: tokens.palette[0] },
            itemStyle: { color: tokens.palette[0] },
          },
          {
            name: `${t("chain.after")} (${cmp.after.label})`,
            type: "line",
            symbolSize: 5,
            data: cmp.after.z_re_ohm.map((r, i) => [r, cmp.after.neg_z_im_ohm[i]]),
            lineStyle: { width: 2, type: "dashed", color: "#EF4444" },
            itemStyle: { color: "#EF4444" },
          },
        ],
      }
    : {};

  const bodeOption: EChartsOption = cmp
    ? {
        grid: { left: 68, right: 64, top: 38, bottom: 46 },
        xAxis: {
          type: "log",
          name: "f (Hz)",
          nameLocation: "middle",
          nameGap: 26,
        },
        yAxis: [
          { type: "log", name: "|Z| (Ω)", nameLocation: "middle", nameGap: 48 },
          { type: "value", name: "Phase (°)", nameLocation: "middle", nameGap: 44, position: "right" },
        ],
        series: [
          {
            name: `|Z| ${t("chain.before")}`,
            type: "line",
            yAxisIndex: 0,
            showSymbol: false,
            data: cmp.before.freq_hz.map((f, i) => [f, cmp.before.z_mag_ohm[i]]),
            lineStyle: { width: 2, color: tokens.palette[0] },
          },
          {
            name: `|Z| ${t("chain.after")}`,
            type: "line",
            yAxisIndex: 0,
            showSymbol: false,
            data: cmp.after.freq_hz.map((f, i) => [f, cmp.after.z_mag_ohm[i]]),
            lineStyle: { width: 2, type: "dashed", color: "#EF4444" },
          },
          {
            name: `Phase ${t("chain.before")}`,
            type: "line",
            yAxisIndex: 1,
            showSymbol: false,
            data: cmp.before.freq_hz.map((f, i) => [f, cmp.before.phase_deg[i]]),
            lineStyle: { width: 1.5, color: tokens.palette[2] },
          },
          {
            name: `Phase ${t("chain.after")}`,
            type: "line",
            yAxisIndex: 1,
            showSymbol: false,
            data: cmp.after.freq_hz.map((f, i) => [f, cmp.after.phase_deg[i]]),
            lineStyle: { width: 1.5, type: "dashed", color: "#F59E0B" },
          },
        ],
      }
    : {};

  const bridgeOption: EChartsOption = cyc
    ? {
        grid: { left: 60, right: 60, top: 36, bottom: 42 },
        xAxis: { type: "value", name: t("axis.cycle"), nameLocation: "middle", nameGap: 24, minInterval: 1 },
        yAxis: [
          { type: "value", name: t("gcd.retention"), scale: true },
          { type: "value", name: `${t("gcd.esr")} (Ω)`, scale: true, position: "right" },
        ],
        series: [
          {
            name: t("gcd.retention"),
            type: "line",
            yAxisIndex: 0,
            showSymbol: false,
            data: cyc.cycles.map((c, i) => [c, cyc.retention_series_pct[i]]),
            lineStyle: { width: 2, color: tokens.palette[0] },
          },
          {
            name: t("gcd.esr"),
            type: "line",
            yAxisIndex: 1,
            showSymbol: false,
            data: cyc.cycles.map((c, i) => [c, cyc.esr_series_ohm[i]]),
            lineStyle: { width: 1.8, type: "dashed", color: "#EF4444" },
          },
        ],
      }
    : {};

  const fmtDelta = (val: number, pct: number) =>
    `${val >= 0 ? "+" : ""}${val.toFixed(2)} Ω (${pct >= 0 ? "+" : ""}${pct.toFixed(1)}%)`;

  return (
    <div
      data-testid="chain-view"
      className="flex flex-col h-full w-full overflow-y-auto p-3 gap-3 text-xs"
    >
      {/* Header & Ordered Pipeline Bar */}
      <div
        className="ec-panel-elevated rounded-lg border p-3 space-y-2.5 shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <GitBranch size={16} style={{ color: "var(--ec-accent)" }} className="shrink-0" />
            <div className="min-w-0">
              <div className="text-sm font-bold truncate">{chain.name}</div>
              <div className="text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("chain.subtitle").replace("{count}", String(chain.nodes.length))}
              </div>
            </div>
          </div>
          <button
            type="button"
            data-testid="chain-analyze-btn"
            disabled={busy}
            onClick={() => onRunAnalysis(chain.id, true)}
            className="ec-btn ec-btn-primary shrink-0"
          >
            <RefreshCw size={13} className={busy ? "animate-spin" : ""} />
            {t("chain.runAnalysis")}
          </button>
        </div>

        {/* Interactive Technique Pipeline */}
        <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
          {chain.nodes.map((node, i) => (
            <React.Fragment key={`${node.technique_index}-${node.raw_name}`}>
              <button
                type="button"
                disabled={!node.dataset_id}
                onClick={() => node.dataset_id && onSelectDataset(node.dataset_id)}
                className="rounded-md border px-2.5 py-1.5 text-left shrink-0 cursor-pointer disabled:opacity-50"
                style={{
                  borderColor: node.has_data ? "var(--ec-accent)" : "var(--ec-border)",
                  backgroundColor: "var(--ec-bg)",
                }}
              >
                <div className="flex items-center gap-1.5">
                  <span className="font-mono text-[10px] font-bold" style={{ color: "var(--ec-accent)" }}>
                    #{node.technique_index}
                  </span>
                  <span className="font-semibold text-[11px]">{node.technique}</span>
                </div>
                <div className="text-[10px] truncate max-w-[140px]" style={{ color: "var(--ec-text-muted)" }}>
                  {node.file_name ?? node.raw_name}
                </div>
              </button>
              {i < chain.nodes.length - 1 && (
                <ArrowRight size={13} className="shrink-0 opacity-50" />
              )}
            </React.Fragment>
          ))}
        </div>
      </div>

      {/* Rs Propagation Banner (from ZIR / PEIS -> CV / LSV / GCD) */}
      {analysis && analysis.rs_propagations.length > 0 && (
        <div
          data-testid="chain-rs-propagation-banner"
          className="rounded-lg border px-3 py-2 flex flex-wrap items-center justify-between gap-2 shrink-0"
          style={{ borderColor: "#14B8A6", backgroundColor: "rgba(20, 184, 166, 0.1)" }}
        >
          <div className="flex items-center gap-2 min-w-0">
            <Zap size={14} className="text-teal-500 shrink-0" />
            <span className="text-[11px]">
              {t("chain.rsPropSummary")
                .replace("{rs}", analysis.rs_propagations[0].rs_ohm.toFixed(3))
                .replace("{source}", analysis.rs_propagations[0].source_label)
                .replace("{count}", String(analysis.rs_propagations.length))}
            </span>
          </div>
          <button
            type="button"
            data-testid="chain-apply-rs-btn"
            onClick={() =>
              onApplyRs(chain.id, null, analysis.rs_propagations[0].rs_ohm)
            }
            className="ec-btn ec-btn-primary !py-1 !text-[11px] shrink-0"
          >
            {t("chain.applyRsAll")}
          </button>
        </div>
      )}

      {/* Before vs After EIS KPI Cards */}
      {(cmp || cyc) && (
        <div className="grid grid-cols-2 lg:grid-cols-4 gap-2 shrink-0">
          {cmp && (
            <>
              <div
                className="ec-panel-elevated rounded-lg border p-2.5"
                style={{ borderColor: "var(--ec-border)" }}
              >
                <div className="text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                  ΔRs ({cmp.before.rs_ohm.toFixed(2)} → {cmp.after.rs_ohm.toFixed(2)} Ω)
                </div>
                <div
                  className="text-sm font-mono font-bold mt-0.5"
                  style={{ color: cmp.delta_rs_pct > 20 ? "#F59E0B" : "#10B981" }}
                >
                  {fmtDelta(cmp.delta_rs_ohm, cmp.delta_rs_pct)}
                </div>
              </div>
              <div
                className="ec-panel-elevated rounded-lg border p-2.5"
                style={{ borderColor: "var(--ec-border)" }}
              >
                <div className="text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                  ΔRct ({cmp.before.rct_ohm.toFixed(2)} → {cmp.after.rct_ohm.toFixed(2)} Ω)
                </div>
                <div
                  className="text-sm font-mono font-bold mt-0.5"
                  style={{ color: cmp.delta_rct_pct > 25 ? "#EF4444" : "#10B981" }}
                >
                  {fmtDelta(cmp.delta_rct_ohm, cmp.delta_rct_pct)}
                </div>
              </div>
            </>
          )}
          {cyc && (
            <>
              <div
                className="ec-panel-elevated rounded-lg border p-2.5"
                style={{ borderColor: "var(--ec-border)" }}
              >
                <div className="text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                  {t("gcd.retention")} ({cyc.total_cycles} {t("gcd.totalCycles")})
                </div>
                <div className="text-sm font-mono font-bold mt-0.5">
                  {cyc.retention_pct.toFixed(1)}%
                </div>
              </div>
              <div
                className="ec-panel-elevated rounded-lg border p-2.5"
                style={{ borderColor: "var(--ec-border)" }}
              >
                <div className="text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                  ESR ({cyc.initial_esr_ohm.toFixed(2)} → {cyc.final_esr_ohm.toFixed(2)} Ω)
                </div>
                <div
                  className="text-sm font-mono font-bold mt-0.5"
                  style={{ color: cyc.esr_growth_pct > 25 ? "#F59E0B" : "var(--ec-text)" }}
                >
                  {cyc.esr_growth_pct >= 0 ? "+" : ""}
                  {cyc.esr_growth_pct.toFixed(1)}%
                </div>
              </div>
            </>
          )}
        </div>
      )}

      {/* Charts: Before vs After Nyquist & Bode Overlay */}
      {cmp && (
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-2 min-h-[280px] shrink-0">
          <div
            className="ec-panel rounded-lg border overflow-hidden h-[280px]"
            style={{ borderColor: "var(--ec-border)" }}
          >
            <EChartCanvas
              chartId="chain-nyquist-compare"
              option={nyquistOption}
              equalAspect={{
                xValues: [...cmp.before.z_re_ohm, ...cmp.after.z_re_ohm],
                yValues: [...cmp.before.neg_z_im_ohm, ...cmp.after.neg_z_im_ohm],
              }}
            />
          </div>
          <div
            className="ec-panel rounded-lg border overflow-hidden h-[280px]"
            style={{ borderColor: "var(--ec-border)" }}
          >
            <EChartCanvas chartId="chain-bode-compare" option={bodeOption} />
          </div>
        </div>
      )}

      {/* Cycling Bridge Chart */}
      {cyc && (
        <div
          className="ec-panel rounded-lg border overflow-hidden h-[240px] shrink-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <EChartCanvas chartId="chain-cycling-bridge" option={bridgeOption} />
        </div>
      )}

      {/* Coherent Diagnostics */}
      {analysis && analysis.diagnostics.length > 0 && (
        <div className="space-y-1.5 shrink-0">
          {analysis.diagnostics.map((d, idx) => {
            const formatted = formatDiagnostic(d, dict);
            return (
              <div
                key={`${d.code}-${idx}`}
                className="ec-panel-elevated rounded border p-2 text-[11px] space-y-1"
                style={{ borderColor: "var(--ec-border)" }}
              >
                <div className="flex items-start gap-1.5">
                  {d.severity === "Warning" || d.severity === "Error" ? (
                    <AlertTriangle size={13} className="text-amber-500 shrink-0 mt-0.5" />
                  ) : (
                    <Info size={13} style={{ color: "var(--ec-accent)" }} className="shrink-0 mt-0.5" />
                  )}
                  <span>{formatted.message}</span>
                </div>
                {formatted.actionHint && (
                  <div className="pl-5 text-[10px] flex items-start gap-1" style={{ color: "var(--ec-text-muted)" }}>
                    <Lightbulb size={11} className="shrink-0 mt-0.5" style={{ color: "var(--ec-accent)" }} />
                    <span>{formatted.actionHint}</span>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {!analysis && (
        <div
          className="flex flex-col items-center justify-center py-8 gap-2"
          style={{ color: "var(--ec-text-muted)" }}
        >
          <CheckCircle2 size={20} style={{ color: "var(--ec-accent)" }} />
          <span>{t("chain.emptyHint")}</span>
        </div>
      )}
    </div>
  );
};
