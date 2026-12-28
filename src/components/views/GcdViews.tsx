import React, { useEffect, useMemo, useState } from "react";
import type { EChartsOption } from "echarts";
import { ArrowUpDown, Download } from "lucide-react";
import { backend, isTauriRuntime } from "../../api/bridge";
import { useI18n } from "../../i18n";
import { useTheme } from "../../theme";
import type {
  DatasetSummary,
  GcdAnalysisResult,
  GcdCycleIrProfile,
  GcdCycleMetrics,
  GcdNormBasis,
} from "../../types/electrochem";
import { EChartCanvas } from "../EChartCanvas";

function EmptyAnalysisPrompt() {
  const { t } = useI18n();
  return (
    <div
      className="flex items-center justify-center h-full text-xs px-6 text-center"
      style={{ color: "var(--ec-text-muted)" }}
    >
      {t("deck.emptyRunAnalysis")}
    </div>
  );
}

/** 1. GCD Cycle Life: Dual Y-axis (C_IEC/C_linear or Q or Retention vs CE%) + Stride + Mass/Area toggle */
export const GcdCyclingView: React.FC<{
  gcd: GcdAnalysisResult | null;
  normBasis?: GcdNormBasis;
  onChangeNormBasis?: (b: GcdNormBasis) => void;
}> = ({ gcd, normBasis = "mass", onChangeNormBasis }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();
  const [leftMetric, setLeftMetric] = useState<"cap" | "capacity" | "retention">("cap");
  const [stride, setStride] = useState<number>(1);
  const isArea = normBasis === "area";

  const sampledCycles = useMemo(() => {
    if (!gcd) return [];
    const s = Math.max(1, stride);
    return gcd.cycles.filter((_, idx) => idx % s === 0 || idx === gcd.cycles.length - 1);
  }, [gcd, stride]);

  const option: EChartsOption = useMemo(() => {
    const xData = sampledCycles.map((c) => c.cycle);
    const leftName =
      leftMetric === "cap"
        ? isArea
          ? t("gcd.metricCapArea")
          : t("gcd.metricCap")
        : leftMetric === "capacity"
        ? isArea
          ? t("gcd.metricCapacityArea")
          : t("gcd.metricCapacity")
        : t("gcd.metricRetention");

    const series: NonNullable<EChartsOption["series"]> = [];
    if (leftMetric === "cap") {
      series.push(
        {
          name: isArea ? `${t("gcd.cIec")} (mF/cm²)` : t("gcd.cIec"),
          type: "line",
          yAxisIndex: 0,
          symbolSize: sampledCycles.length > 60 ? 3 : 6,
          data: sampledCycles.map((c) => [
            c.cycle,
            Number((isArea ? c.c_area_iec_f_cm2 * 1000 : c.c_mass_iec_f_g).toFixed(3)),
          ]),
          lineStyle: { width: 2, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
        },
        {
          name: isArea ? `${t("gcd.cLinear")} (mF/cm²)` : t("gcd.cLinear"),
          type: "line",
          yAxisIndex: 0,
          symbolSize: sampledCycles.length > 60 ? 3 : 5,
          data: sampledCycles.map((c) => [
            c.cycle,
            Number((isArea ? c.c_area_linear_f_cm2 * 1000 : c.c_mass_linear_f_g).toFixed(3)),
          ]),
          lineStyle: { width: 1.6, type: "dashed", color: tokens.palette[2] },
          itemStyle: { color: tokens.palette[2] },
        }
      );
    } else if (leftMetric === "capacity") {
      series.push({
        name: isArea ? t("gcd.metricCapacityArea") : t("gcd.capacity"),
        type: "line",
        yAxisIndex: 0,
        symbolSize: sampledCycles.length > 60 ? 3 : 6,
        data: sampledCycles.map((c) => [
          c.cycle,
          Number((isArea ? c.q_discharge_mah_cm2 : c.q_discharge_mah_g).toFixed(5)),
        ]),
        lineStyle: { width: 2, color: tokens.palette[0] },
        itemStyle: { color: tokens.palette[0] },
      });
    } else {
      series.push({
        name: t("gcd.retention"),
        type: "line",
        yAxisIndex: 0,
        symbolSize: sampledCycles.length > 60 ? 3 : 6,
        data: sampledCycles.map((c) => [c.cycle, Number(c.retention_pct.toFixed(2))]),
        lineStyle: { width: 2, color: tokens.palette[0] },
        itemStyle: { color: tokens.palette[0] },
      });
    }

    series.push({
      name: t("gcd.ce"),
      type: "line",
      yAxisIndex: 1,
      symbolSize: sampledCycles.length > 60 ? 3 : 5,
      data: sampledCycles.map((c) => [c.cycle, Number(c.coulombic_efficiency_pct.toFixed(2))]),
      lineStyle: { width: 1.8, color: tokens.palette[1] },
      itemStyle: { color: tokens.palette[1] },
    });

    return {
      grid: { left: 76, right: 72, top: 42, bottom: 48 },
      xAxis: {
        type: "value",
        name: t("axis.cycle"),
        nameLocation: "middle",
        nameGap: 28,
        minInterval: 1,
        min: xData.length ? xData[0] : 1,
        max: xData.length ? xData[xData.length - 1] : 1,
      },
      yAxis: [
        {
          type: "value",
          name: leftName,
          nameLocation: "middle",
          nameGap: 54,
          scale: true,
        },
        {
          type: "value",
          name: t("gcd.ce"),
          nameLocation: "middle",
          nameGap: 50,
          scale: true,
          position: "right",
        },
      ],
      series,
    };
  }, [sampledCycles, leftMetric, isArea, tokens, t]);

  if (!gcd || gcd.cycles.length === 0) return <EmptyAnalysisPrompt />;

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      <div
        className="ec-panel border-b px-3 py-1.5 flex flex-wrap items-center justify-between gap-2 text-xs shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex items-center gap-2 flex-wrap">
          {onChangeNormBasis && (
            <div className="flex items-center gap-0.5 mr-1">
              <button
                type="button"
                onClick={() => onChangeNormBasis("mass")}
                className={`ec-btn !px-1.5 !py-0.5 !text-[10px] ${
                  !isArea ? "ec-btn-primary" : ""
                }`}
              >
                g
              </button>
              <button
                type="button"
                onClick={() => onChangeNormBasis("area")}
                className={`ec-btn !px-1.5 !py-0.5 !text-[10px] ${
                  isArea ? "ec-btn-primary" : ""
                }`}
              >
                cm²
              </button>
            </div>
          )}
          <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
            {t("gcd.leftMetric")}:
          </span>
          {(
            [
              ["cap", isArea ? t("gcd.metricCapArea") : t("gcd.metricCap")],
              ["capacity", isArea ? t("gcd.metricCapacityArea") : t("gcd.metricCapacity")],
              ["retention", t("gcd.metricRetention")],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => setLeftMetric(id)}
              className={`ec-btn !px-2 !py-0.5 !text-[11px] ${
                leftMetric === id ? "ec-btn-primary" : ""
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="flex items-center gap-3 text-[11px]">
          <span
            className="px-2 py-0.5 rounded font-mono"
            style={{ backgroundColor: "var(--ec-bg)", color: "var(--ec-accent)" }}
          >
            {t("gcd.retBaseBadge")}: #{gcd.retention_base_cycle} (
            {isArea
              ? `${(gcd.retention_base_q_mah_cm2 ?? 0).toFixed(4)} mAh/cm²`
              : `${gcd.retention_base_q_mah_g.toFixed(2)} mAh/g`}
            )
          </span>
          <label className="flex items-center gap-1.5">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("gcd.stride")}:</span>
            <input
              type="number"
              min={1}
              max={Math.max(1, Math.floor(gcd.cycles.length / 2))}
              value={stride}
              onChange={(e) => setStride(Math.max(1, Number(e.target.value) || 1))}
              className="ec-input w-16 !py-0.5 !text-[11px]"
            />
          </label>
        </div>
      </div>

      <div className="flex-1 min-h-0">
        <EChartCanvas chartId="gcd-cycling-chart" option={option} />
      </div>

      {gcd.rate_steps && gcd.rate_steps.length >= 2 && (
        <div
          data-testid="gcd-rate-capability-table"
          className="ec-panel border-t px-3 py-2 shrink-0 max-h-44 overflow-y-auto"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <div className="text-[11px] font-semibold mb-1.5 flex items-center justify-between">
            <span>{t("gcd.rateSummaryTitle")}</span>
            <span className="text-[10px] font-mono" style={{ color: "var(--ec-text-muted)" }}>
              {gcd.rate_steps.length} {t("gcd.rateStep")}
            </span>
          </div>
          <table className="w-full text-[11px] font-mono">
            <thead>
              <tr style={{ color: "var(--ec-text-muted)" }} className="border-b">
                <th className="text-left py-1 pr-2">{t("gcd.rateStep")}</th>
                <th className="text-left py-1 pr-2">{t("gcd.rateCycles")}</th>
                <th className="text-right py-1 px-2">{t("gcd.rateCurrentAg")}</th>
                <th className="text-right py-1 px-2">{t("gcd.rateCurrentArea")}</th>
                <th className="text-right py-1 px-2">
                  {isArea ? "C_IEC (mF/cm²)" : t("gcd.rateMeanCap")}
                </th>
                <th className="text-right py-1 px-2">
                  {isArea ? "Q (mAh/cm²)" : t("gcd.rateMeanQ")}
                </th>
                <th className="text-right py-1 px-2">{t("gcd.rateMeanCe")}</th>
                <th className="text-right py-1 pl-2">{t("gcd.rateRecovery")}</th>
              </tr>
            </thead>
            <tbody>
              {gcd.rate_steps.map((s) => (
                <tr key={s.step_index} className="border-b border-white/5">
                  <td className="py-1 pr-2">#{s.step_index}</td>
                  <td className="py-1 pr-2">
                    {s.start_cycle}–{s.end_cycle} ({s.cycle_count})
                  </td>
                  <td className="text-right py-1 px-2">{s.rate_a_g.toFixed(2)}</td>
                  <td className="text-right py-1 px-2">{s.rate_ma_cm2.toFixed(2)}</td>
                  <td className="text-right py-1 px-2">
                    {isArea
                      ? ((s.mean_c_iec_f_cm2 ?? 0) * 1000).toFixed(2)
                      : s.mean_c_iec_f_g.toFixed(1)}
                  </td>
                  <td className="text-right py-1 px-2">
                    {isArea
                      ? (s.mean_q_discharge_mah_cm2 ?? 0).toFixed(4)
                      : s.mean_q_discharge_mah_g.toFixed(2)}
                  </td>
                  <td className="text-right py-1 px-2">{s.mean_ce_pct.toFixed(1)}%</td>
                  <td
                    className="text-right py-1 pl-2 font-semibold"
                    style={{ color: s.recovery_pct !== null ? "var(--ec-accent)" : "var(--ec-text-muted)" }}
                  >
                    {s.recovery_pct !== null ? `${s.recovery_pct.toFixed(1)}%` : "—"}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
};

/** 2. Single-Cycle IR Drop View with Cycle Slider & 2%–15% Linear Extrapolation Line */
export const GcdIrDropView: React.FC<{
  dataset: DatasetSummary | null;
  gcd: GcdAnalysisResult | null;
}> = ({ dataset, gcd }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();
  const [cycleIdx, setCycleIdx] = useState(0);
  const [profile, setProfile] = useState<GcdCycleIrProfile | null>(null);

  const safeIdx = gcd ? Math.min(cycleIdx, Math.max(0, gcd.cycles.length - 1)) : 0;
  const activeCycle: GcdCycleMetrics | null = gcd?.cycles[safeIdx] ?? null;

  useEffect(() => {
    setCycleIdx(0);
  }, [dataset?.id, gcd?.cycles.length]);

  useEffect(() => {
    if (!dataset || !activeCycle) {
      setProfile(null);
      return;
    }
    let cancelled = false;
    if (isTauriRuntime()) {
      backend
        .getGcdCycleIrProfile(dataset.id, activeCycle)
        .then((p) => {
          if (!cancelled) setProfile(p);
        })
        .catch(() => {
          if (!cancelled) setProfile(null);
        });
    } else {
      // Synthetic fallback for unit tests / browser preview without Tauri backend
      const dt = Math.max(activeCycle.dt_discharge_s, 1);
      const tPeak = 0;
      const tFitStart = dt * 0.02;
      const tFitEnd = dt * 0.15;
      const slope =
        activeCycle.ir_fit_slope !== 0
          ? activeCycle.ir_fit_slope
          : -(activeCycle.v_extrap_v - activeCycle.v_valley_v) / dt;
      const intercept =
        activeCycle.ir_fit_slope !== 0
          ? activeCycle.ir_fit_intercept
          : activeCycle.v_extrap_v;
      const ts: number[] = [tPeak];
      const vs: number[] = [activeCycle.v_peak_v];
      for (let k = 1; k <= 40; k++) {
        const tk = (k / 40) * dt;
        ts.push(tk);
        vs.push(Math.max(activeCycle.v_valley_v, activeCycle.v_extrap_v + slope * tk));
      }
      setProfile({
        cycle: activeCycle.cycle,
        t_peak_s: tPeak,
        v_peak_v: activeCycle.v_peak_v,
        v_extrap_v: activeCycle.v_extrap_v,
        t_fit_start_s: tFitStart,
        t_fit_end_s: tFitEnd,
        ir_fit_slope: slope,
        ir_fit_intercept: intercept,
        ir_fit_r2: activeCycle.ir_fit_r2,
        ir_drop_v: activeCycle.ir_drop_v,
        esr_ohm: activeCycle.esr_ohm,
        ir_mode_used: activeCycle.ir_mode_used,
        time_s: ts,
        voltage_v: vs,
      });
    }
    return () => {
      cancelled = true;
    };
  }, [dataset, activeCycle]);

  const option: EChartsOption = useMemo(() => {
    if (!profile) return {};
    const t0 = profile.t_peak_s;
    const rawPts: [number, number][] = profile.time_s.map((ts, i) => [
      Number((ts - t0).toFixed(4)),
      profile.voltage_v[i],
    ]);

    const tEndRel = Math.max(0.01, profile.t_fit_end_s - t0);
    const vAtFitEnd = profile.ir_fit_slope * profile.t_fit_end_s + profile.ir_fit_intercept;
    const vAtPeakLin = profile.ir_fit_slope * profile.t_peak_s + profile.ir_fit_intercept;

    const extrapLine: [number, number][] = [
      [0, vAtPeakLin],
      [Number(tEndRel.toFixed(4)), vAtFitEnd],
    ];

    return {
      grid: { left: 72, right: 28, top: 40, bottom: 48 },
      xAxis: {
        type: "value",
        name: `Δ${t("axis.time")} (s)`,
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: `${t("axis.potential")} (V)`,
        nameLocation: "middle",
        nameGap: 50,
        scale: true,
      },
      series: [
        {
          name: t("gcd.rawDischarge"),
          type: "line",
          showSymbol: false,
          data: rawPts,
          lineStyle: { width: 2, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
        },
        {
          name: t("gcd.extrapLine"),
          type: "line",
          showSymbol: false,
          data: extrapLine,
          lineStyle: { width: 2.2, type: "dashed", color: tokens.palette[1] },
          itemStyle: { color: tokens.palette[1] },
        },
        {
          name: t("gcd.peakPoint"),
          type: "scatter",
          symbolSize: 10,
          data: [[0, profile.v_peak_v]],
          itemStyle: { color: "#EF4444" },
        },
        {
          name: t("gcd.extrapPoint"),
          type: "scatter",
          symbol: "diamond",
          symbolSize: 11,
          data: [[0, profile.v_extrap_v]],
          itemStyle: { color: "#10B981" },
        },
      ],
    };
  }, [profile, tokens, t]);

  if (!gcd || !activeCycle) return <EmptyAnalysisPrompt />;

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      <div
        className="ec-panel border-b px-3 py-1.5 flex flex-wrap items-center justify-between gap-2 text-xs shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex items-center gap-2">
          <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
            {t("gcd.cycleSlider")}:
          </span>
          <input
            aria-label={t("gcd.cycleSlider")}
            type="range"
            min={0}
            max={Math.max(0, gcd.cycles.length - 1)}
            value={safeIdx}
            onChange={(e) => setCycleIdx(Number(e.target.value))}
            className="w-36 accent-sky-400"
          />
          <span className="font-mono font-semibold">
            #{activeCycle.cycle} / {gcd.cycles.length}
          </span>
        </div>

        <div className="flex items-center gap-3 font-mono text-[11px] flex-wrap">
          <span>
            {t("gcd.irDrop")}:{" "}
            <strong>{(activeCycle.ir_drop_v * 1e3).toFixed(2)} mV</strong>
          </span>
          <span>
            R² = <strong>{activeCycle.ir_fit_r2.toFixed(4)}</strong>
          </span>
          <span>
            {t("gcd.esr")}: <strong>{activeCycle.esr_ohm.toFixed(2)} Ω</strong>
          </span>
          <span
            className="px-1.5 py-0.5 rounded text-[10px]"
            style={{ backgroundColor: "var(--ec-bg)", color: "var(--ec-accent)" }}
          >
            {activeCycle.ir_mode_used}
          </span>
        </div>
      </div>

      <div className="flex-1 min-h-0">
        <EChartCanvas chartId="gcd-ir-drop-chart" option={option} />
      </div>
    </div>
  );
};

/** 3. Voltage Plateau Evolution (Multi-cycle Gradient V vs Capacity) */
export const GcdPlateauView: React.FC<{
  gcd: GcdAnalysisResult | null;
  normBasis?: GcdNormBasis;
}> = ({ gcd, normBasis = "mass" }) => {
  const { t } = useI18n();
  const isArea = normBasis === "area";

  const option: EChartsOption = useMemo(() => {
    if (!gcd || !gcd.plateau_curves || gcd.plateau_curves.length === 0) return {};
    const curves = gcd.plateau_curves;
    const n = curves.length;
    const gradientColor = (i: number) => {
      const frac = n <= 1 ? 0 : i / (n - 1);
      const hue = Math.round(215 - frac * 210);
      return `hsl(${hue}, 78%, 48%)`;
    };

    const series: NonNullable<EChartsOption["series"]> = [];
    curves.forEach((c, idx) => {
      const color = gradientColor(idx);
      const label = `${t("axis.cycle")} #${c.cycle}`;
      const chgQ = isArea && c.charge_q_mah_cm2?.length ? c.charge_q_mah_cm2 : c.charge_q_mah_g;
      const disQ =
        isArea && c.discharge_q_mah_cm2?.length ? c.discharge_q_mah_cm2 : c.discharge_q_mah_g;
      series.push({
        name: `${label} (${t("gcd.chargeBranch")})`,
        type: "line",
        showSymbol: false,
        data: chgQ.map((q, k) => [q, c.charge_v[k]]),
        lineStyle: { width: 1.6, type: "dashed", color },
        itemStyle: { color },
      });
      series.push({
        name: `${label} (${t("gcd.dischargeBranch")})`,
        type: "line",
        showSymbol: false,
        data: disQ.map((q, k) => [q, c.discharge_v[k]]),
        lineStyle: { width: 2, color },
        itemStyle: { color },
      });
    });

    return {
      grid: { left: 72, right: 24, top: 44, bottom: 48 },
      xAxis: {
        type: "value",
        name: `${t("axis.capacity")} (${isArea ? "mAh/cm²" : "mAh/g"})`,
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: `${t("axis.potential")} (V)`,
        nameLocation: "middle",
        nameGap: 50,
        scale: true,
      },
      series,
    };
  }, [gcd, isArea, t]);

  if (!gcd || !gcd.plateau_curves?.length) return <EmptyAnalysisPrompt />;

  return (
    <div className="h-full w-full">
      <EChartCanvas chartId="gcd-plateau-chart" option={option} />
    </div>
  );
};

/** 4. Differential Capacity dQ/dV with Plateau Peak Annotations */
export const GcdDqDvView: React.FC<{
  gcd: GcdAnalysisResult | null;
  normBasis?: GcdNormBasis;
}> = ({ gcd, normBasis = "mass" }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();
  const [selectedIdx, setSelectedIdx] = useState<number>(-1); // -1 = overlay all representative cycles
  const isArea = normBasis === "area";

  const option: EChartsOption = useMemo(() => {
    if (!gcd || gcd.dqdv_curves.length === 0) return {};
    const targetCurves =
      selectedIdx >= 0 && selectedIdx < gcd.dqdv_curves.length
        ? [gcd.dqdv_curves[selectedIdx]]
        : gcd.dqdv_curves;

    const series: NonNullable<EChartsOption["series"]> = [];
    targetCurves.forEach((curve, idx) => {
      const color = tokens.palette[idx % tokens.palette.length];
      const chgY =
        isArea && curve.charge_dq_dv_mah_cm2_v?.length
          ? curve.charge_dq_dv_mah_cm2_v
          : curve.charge_dq_dv;
      const disY =
        isArea && curve.discharge_dq_dv_mah_cm2_v?.length
          ? curve.discharge_dq_dv_mah_cm2_v
          : curve.discharge_dq_dv;
      const chargePeaks = curve.plateaus
        .filter((p) => p.phase === "charge")
        .map((p) => ({
          name: `${p.potential_v.toFixed(2)}V`,
          coord: [p.potential_v, isArea ? p.dq_dv_mah_cm2_v ?? p.dq_dv_mah_g_v : p.dq_dv_mah_g_v],
          value: `${p.potential_v.toFixed(2)}V`,
        }));
      const dischargePeaks = curve.plateaus
        .filter((p) => p.phase === "discharge")
        .map((p) => ({
          name: `${p.potential_v.toFixed(2)}V`,
          coord: [p.potential_v, isArea ? p.dq_dv_mah_cm2_v ?? p.dq_dv_mah_g_v : p.dq_dv_mah_g_v],
          value: `${p.potential_v.toFixed(2)}V`,
        }));

      series.push({
        name: `#${curve.cycle} ${t("gcd.chargeBranch")}`,
        type: "line",
        showSymbol: false,
        data: curve.charge_v.map((v, k) => [v, chgY[k]]),
        lineStyle: { width: 1.8, color },
        itemStyle: { color },
        markPoint:
          chargePeaks.length > 0 && targetCurves.length <= 2
            ? { symbolSize: 32, data: chargePeaks }
            : undefined,
      });
      series.push({
        name: `#${curve.cycle} ${t("gcd.dischargeBranch")}`,
        type: "line",
        showSymbol: false,
        data: curve.discharge_v.map((v, k) => [v, disY[k]]),
        lineStyle: { width: 1.8, type: "dashed", color },
        itemStyle: { color },
        markPoint:
          dischargePeaks.length > 0 && targetCurves.length <= 2
            ? { symbolSize: 32, data: dischargePeaks }
            : undefined,
      });
    });

    return {
      grid: { left: 78, right: 24, top: 42, bottom: 48 },
      xAxis: {
        type: "value",
        name: `${t("axis.potential")} (V)`,
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: isArea ? "dQ/dV (mAh·cm⁻²·V⁻¹)" : "dQ/dV (mAh·g⁻¹·V⁻¹)",
        nameLocation: "middle",
        nameGap: 56,
        scale: true,
      },
      series,
    };
  }, [gcd, selectedIdx, isArea, tokens, t]);

  if (!gcd || gcd.dqdv_curves.length === 0) return <EmptyAnalysisPrompt />;

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      <div
        className="ec-panel border-b px-3 py-1.5 flex items-center gap-2 text-xs shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
          {t("explorer.cycleSelector")}:
        </span>
        <select
          value={selectedIdx}
          onChange={(e) => setSelectedIdx(Number(e.target.value))}
          className="ec-input !py-0.5 !text-[11px]"
        >
          <option value={-1}>{t("explorer.allCycles")}</option>
          {gcd.dqdv_curves.map((c, idx) => (
            <option key={c.cycle} value={idx}>
              {t("axis.cycle")} #{c.cycle} ({c.plateaus.length})
            </option>
          ))}
        </select>
      </div>
      <div className="flex-1 min-h-0">
        <EChartCanvas chartId="gcd-dqdv-chart" option={option} />
      </div>
    </div>
  );
};

/** 5. Ragone Plot & Dynamic ESR / R_we Impedance Degradation */
export const GcdRagoneRweView: React.FC<{
  gcd: GcdAnalysisResult | null;
  normBasis?: GcdNormBasis;
}> = ({ gcd, normBasis = "mass" }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();
  const isArea = normBasis === "area";

  const ragoneOption: EChartsOption = useMemo(() => {
    if (!gcd) return {};
    const pName = isArea ? t("gcd.ragonePowerArea") : t("gcd.ragonePower");
    const eName = isArea ? t("gcd.ragoneEnergyArea") : t("gcd.ragoneEnergy");
    return {
      grid: { left: 76, right: 24, top: 36, bottom: 46 },
      xAxis: {
        type: "value",
        name: pName,
        nameLocation: "middle",
        nameGap: 26,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: eName,
        nameLocation: "middle",
        nameGap: 54,
        scale: true,
      },
      series: [
        {
          name: `${eName} vs ${pName}`,
          type: "scatter",
          symbolSize: 8,
          data: gcd.cycles.map((c) => [
            Number((isArea ? c.power_mw_cm2 ?? 0 : c.power_w_kg).toFixed(3)),
            Number((isArea ? c.energy_uwh_cm2 ?? 0 : c.energy_wh_kg).toFixed(3)),
          ]),
          itemStyle: { color: tokens.palette[0] },
        },
      ],
    };
  }, [gcd, isArea, tokens, t]);

  const rweOption: EChartsOption = useMemo(() => {
    if (!gcd) return {};
    const hasRwe = gcd.cycles.some((c) => c.mean_r_we_ohm !== null);
    const series: NonNullable<EChartsOption["series"]> = [
      {
        name: t("gcd.esr"),
        type: "line",
        data: gcd.cycles.map((c) => [c.cycle, Number(c.esr_ohm.toFixed(3))]),
        lineStyle: { width: 2, color: tokens.palette[1] },
        itemStyle: { color: tokens.palette[1] },
      },
    ];
    if (hasRwe) {
      series.push({
        name: `${t("axis.rWe")} (Ω)`,
        type: "line",
        data: gcd.cycles
          .filter((c) => c.mean_r_we_ohm !== null)
          .map((c) => [c.cycle, Number((c.mean_r_we_ohm ?? 0).toFixed(3))]),
        lineStyle: { width: 2, type: "dashed", color: tokens.palette[3] },
        itemStyle: { color: tokens.palette[3] },
      });
    }
    return {
      grid: { left: 72, right: 24, top: 36, bottom: 46 },
      xAxis: {
        type: "value",
        name: t("axis.cycle"),
        nameLocation: "middle",
        nameGap: 26,
        minInterval: 1,
      },
      yAxis: {
        type: "value",
        name: `${t("gcd.esr")} / R_we (Ω)`,
        nameLocation: "middle",
        nameGap: 50,
        scale: true,
      },
      series,
    };
  }, [gcd, tokens, t]);

  if (!gcd || gcd.cycles.length === 0) return <EmptyAnalysisPrompt />;

  return (
    <div className="grid grid-cols-1 lg:grid-cols-2 h-full w-full gap-1 p-1 overflow-hidden">
      <div className="border rounded overflow-hidden min-h-0" style={{ borderColor: "var(--ec-border)" }}>
        <EChartCanvas chartId="gcd-ragone-chart" option={ragoneOption} />
      </div>
      <div className="border rounded overflow-hidden min-h-0" style={{ borderColor: "var(--ec-border)" }}>
        <EChartCanvas chartId="gcd-rwe-chart" option={rweOption} />
      </div>
    </div>
  );
};

/** 6. Full Sortable / Scrollable GCD Cycle Data Table (Zero 20-Row Truncation) */
/** 6. Full Sortable / Paginated GCD Cycle Data Table (with Mass/Area basis switching) */
type SortKey =
  | "cycle"
  | "c_mass_iec_f_g"
  | "c_mass_linear_f_g"
  | "c_area_iec_f_cm2"
  | "c_area_linear_f_cm2"
  | "q_discharge_mah_g"
  | "q_discharge_mah_cm2"
  | "coulombic_efficiency_pct"
  | "energy_efficiency_pct"
  | "retention_pct"
  | "ir_drop_v"
  | "esr_ohm"
  | "energy_wh_kg"
  | "power_w_kg"
  | "energy_uwh_cm2"
  | "power_mw_cm2";

export const GcdFullTableView: React.FC<{
  gcd: GcdAnalysisResult | null;
  normBasis?: GcdNormBasis;
  onOpenExport: () => void;
}> = ({ gcd, normBasis = "mass", onOpenExport }) => {
  const { t } = useI18n();
  const isArea = normBasis === "area";
  const [sortKey, setSortKey] = useState<SortKey>("cycle");
  const [sortAsc, setSortAsc] = useState(true);
  const [filterText, setFilterText] = useState("");
  const [pageSize, setPageSize] = useState<number>(50);
  const [page, setPage] = useState<number>(1);
  const [jumpInput, setJumpInput] = useState<string>("");

  const rows = useMemo(() => {
    if (!gcd) return [];
    const q = filterText.trim();
    const filtered = q
      ? gcd.cycles.filter((c) => String(c.cycle).includes(q))
      : gcd.cycles;
    return [...filtered].sort((a, b) => {
      const av = Number(a[sortKey] ?? 0);
      const bv = Number(b[sortKey] ?? 0);
      const diff = av - bv;
      return sortAsc ? diff : -diff;
    });
  }, [gcd, sortKey, sortAsc, filterText]);

  const totalPages = Math.max(1, Math.ceil(rows.length / pageSize));
  const safePage = Math.min(Math.max(1, page), totalPages);
  const pageStart = (safePage - 1) * pageSize;
  const visibleRows = useMemo(
    () => rows.slice(pageStart, pageStart + pageSize),
    [rows, pageStart, pageSize]
  );

  useEffect(() => {
    setPage(1);
  }, [filterText, pageSize, gcd?.cycles.length]);

  const handleJumpCycle = () => {
    const target = Number(jumpInput.trim());
    if (!Number.isFinite(target) || target <= 0) return;
    const idx = rows.findIndex((r) => r.cycle === target);
    if (idx >= 0) {
      setPage(Math.floor(idx / pageSize) + 1);
    }
  };

  const toggleSort = (k: SortKey) => {
    if (sortKey === k) setSortAsc((v) => !v);
    else {
      setSortKey(k);
      setSortAsc(true);
    }
  };

  const downloadCsv = () => {
    if (!gcd) return;
    const headers = isArea
      ? [
          "Cycle",
          "C_IEC (mF/cm2)",
          "C_linear (mF/cm2)",
          "Q_discharge (mAh/cm2)",
          "CE (%)",
          "EE (%)",
          "Retention (%)",
          "IR_Drop (V)",
          "IR_R2",
          "ESR (Ohm)",
          "Energy (uWh/cm2)",
          "Power (mW/cm2)",
        ]
      : [
          "Cycle",
          "C_IEC (F/g)",
          "C_linear (F/g)",
          "Q_discharge (mAh/g)",
          "CE (%)",
          "EE (%)",
          "Retention (%)",
          "IR_Drop (V)",
          "IR_R2",
          "ESR (Ohm)",
          "Energy (Wh/kg)",
          "Power (W/kg)",
        ];
    const lines = [
      headers.join(","),
      ...rows.map((c) =>
        [
          c.cycle,
          (isArea ? c.c_area_iec_f_cm2 * 1000 : c.c_mass_iec_f_g).toFixed(4),
          (isArea ? c.c_area_linear_f_cm2 * 1000 : c.c_mass_linear_f_g).toFixed(4),
          (isArea ? c.q_discharge_mah_cm2 : c.q_discharge_mah_g).toFixed(5),
          c.coulombic_efficiency_pct.toFixed(3),
          c.energy_efficiency_pct.toFixed(3),
          c.retention_pct.toFixed(3),
          c.ir_drop_v.toFixed(6),
          c.ir_fit_r2.toFixed(5),
          c.esr_ohm.toFixed(4),
          (isArea ? c.energy_uwh_cm2 ?? 0 : c.energy_wh_kg).toFixed(4),
          (isArea ? c.power_mw_cm2 ?? 0 : c.power_w_kg).toFixed(3),
        ].join(",")
      ),
    ];
    const blob = new Blob([lines.join("\n")], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = isArea ? "gcd_full_cycle_metrics_area.csv" : "gcd_full_cycle_metrics.csv";
    a.click();
    URL.revokeObjectURL(url);
  };

  if (!gcd || gcd.cycles.length === 0) return <EmptyAnalysisPrompt />;

  const cols: { key: SortKey; label: string }[] = isArea
    ? [
        { key: "cycle", label: "#" },
        { key: "c_area_iec_f_cm2", label: "C_IEC (mF/cm²)" },
        { key: "c_area_linear_f_cm2", label: "C_lin (mF/cm²)" },
        { key: "q_discharge_mah_cm2", label: "Q (mAh/cm²)" },
        { key: "coulombic_efficiency_pct", label: "CE (%)" },
        { key: "energy_efficiency_pct", label: "EE (%)" },
        { key: "retention_pct", label: "Ret (%)" },
        { key: "ir_drop_v", label: "IR (mV)" },
        { key: "esr_ohm", label: "ESR (Ω)" },
        { key: "energy_uwh_cm2", label: "E (µWh/cm²)" },
        { key: "power_mw_cm2", label: "P (mW/cm²)" },
      ]
    : [
        { key: "cycle", label: "#" },
        { key: "c_mass_iec_f_g", label: "C_IEC (F/g)" },
        { key: "c_mass_linear_f_g", label: "C_lin (F/g)" },
        { key: "q_discharge_mah_g", label: "Q (mAh/g)" },
        { key: "coulombic_efficiency_pct", label: "CE (%)" },
        { key: "energy_efficiency_pct", label: "EE (%)" },
        { key: "retention_pct", label: "Ret (%)" },
        { key: "ir_drop_v", label: "IR (mV)" },
        { key: "esr_ohm", label: "ESR (Ω)" },
        { key: "energy_wh_kg", label: "E (Wh/kg)" },
        { key: "power_w_kg", label: "P (W/kg)" },
      ];

  return (
    <div data-testid="gcd-full-table-view" className="flex flex-col h-full w-full overflow-hidden text-xs">
      <div
        className="ec-panel border-b px-3 py-1.5 flex flex-wrap items-center justify-between gap-2 shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-semibold">
            {t("gcd.totalCycles")}: {rows.length} / {gcd.cycles.length}
          </span>
          <input
            type="text"
            value={filterText}
            onChange={(e) => setFilterText(e.target.value)}
            placeholder={t("gcd.searchCycle")}
            className="ec-input w-24 !py-0.5 !text-[11px]"
          />
          <div className="flex items-center gap-1">
            <input
              type="number"
              min={1}
              value={jumpInput}
              onChange={(e) => setJumpInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") handleJumpCycle();
              }}
              placeholder={t("gcd.jumpToCycle")}
              className="ec-input w-20 !py-0.5 !text-[11px] font-mono"
            />
            <button
              type="button"
              onClick={handleJumpCycle}
              className="ec-btn !py-0.5 !px-1.5 !text-[10px]"
            >
              Go
            </button>
          </div>
        </div>
        <div className="flex items-center gap-1.5">
          <select
            aria-label={t("gcd.rowsPerPage")}
            value={pageSize}
            onChange={(e) => setPageSize(Number(e.target.value))}
            className="ec-input !py-0.5 !text-[10px]"
          >
            <option value={50}>50 / pg</option>
            <option value={100}>100 / pg</option>
            <option value={200}>200 / pg</option>
          </select>
          <button type="button" onClick={downloadCsv} className="ec-btn !py-1 !text-[11px]">
            <Download size={12} />
            {t("gcd.exportCsv")}
          </button>
          <button
            type="button"
            onClick={onOpenExport}
            className="ec-btn ec-btn-primary !py-1 !text-[11px]"
          >
            {t("deck.openExport")}
          </button>
        </div>
      </div>

      <div className="flex-1 overflow-auto min-h-0">
        <table className="w-full text-[11px] font-mono border-collapse">
          <thead
            className="sticky top-0 z-10 ec-panel-elevated border-b"
            style={{ borderColor: "var(--ec-border)" }}
          >
            <tr>
              {cols.map((col) => (
                <th
                  key={col.key}
                  onClick={() => toggleSort(col.key)}
                  className="px-2 py-1.5 text-right first:text-left cursor-pointer select-none whitespace-nowrap"
                  style={{ color: sortKey === col.key ? "var(--ec-accent)" : "var(--ec-text-muted)" }}
                >
                  <span className="inline-flex items-center gap-1">
                    {col.label}
                    <ArrowUpDown size={10} />
                  </span>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {visibleRows.map((c) => (
              <tr
                key={c.cycle}
                data-testid={`gcd-cycle-row-${c.cycle}`}
                className="border-b hover:opacity-90"
                style={{ borderColor: "var(--ec-border)" }}
              >
                <td className="px-2 py-1 text-left font-semibold">{c.cycle}</td>
                <td className="px-2 py-1 text-right">
                  {(isArea ? c.c_area_iec_f_cm2 * 1000 : c.c_mass_iec_f_g).toFixed(2)}
                </td>
                <td className="px-2 py-1 text-right">
                  {(isArea ? c.c_area_linear_f_cm2 * 1000 : c.c_mass_linear_f_g).toFixed(2)}
                </td>
                <td className="px-2 py-1 text-right">
                  {(isArea ? c.q_discharge_mah_cm2 : c.q_discharge_mah_g).toFixed(isArea ? 4 : 3)}
                </td>
                <td className="px-2 py-1 text-right">{c.coulombic_efficiency_pct.toFixed(2)}</td>
                <td className="px-2 py-1 text-right">{c.energy_efficiency_pct.toFixed(2)}</td>
                <td className="px-2 py-1 text-right">{c.retention_pct.toFixed(2)}</td>
                <td className="px-2 py-1 text-right">{(c.ir_drop_v * 1e3).toFixed(2)}</td>
                <td className="px-2 py-1 text-right">{c.esr_ohm.toFixed(2)}</td>
                <td className="px-2 py-1 text-right">
                  {(isArea ? c.energy_uwh_cm2 ?? 0 : c.energy_wh_kg).toFixed(2)}
                </td>
                <td className="px-2 py-1 text-right">
                  {(isArea ? c.power_mw_cm2 ?? 0 : c.power_w_kg).toFixed(isArea ? 2 : 1)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {/* Pagination Bar (keeps DOM strictly bounded to <= pageSize rows even on 10,000 cycles) */}
      <div
        data-testid="gcd-table-pagination"
        className="ec-panel border-t px-3 py-1.5 flex items-center justify-between gap-2 text-[11px] shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <span className="font-mono" style={{ color: "var(--ec-text-muted)" }}>
          {rows.length > 0 ? `${pageStart + 1}–${Math.min(pageStart + pageSize, rows.length)}` : 0} /{" "}
          {rows.length} ({t("gcd.pageInfo")} {safePage}/{totalPages})
        </span>
        <div className="flex items-center gap-1">
          <button
            type="button"
            disabled={safePage <= 1}
            onClick={() => setPage(1)}
            className="ec-btn !py-0.5 !px-1.5 !text-[10px] disabled:opacity-40"
          >
            «
          </button>
          <button
            type="button"
            disabled={safePage <= 1}
            onClick={() => setPage((p) => Math.max(1, p - 1))}
            className="ec-btn !py-0.5 !px-2 !text-[10px] disabled:opacity-40"
          >
            {t("gcd.prevPage")}
          </button>
          <button
            type="button"
            disabled={safePage >= totalPages}
            onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
            className="ec-btn !py-0.5 !px-2 !text-[10px] disabled:opacity-40"
          >
            {t("gcd.nextPage")}
          </button>
          <button
            type="button"
            disabled={safePage >= totalPages}
            onClick={() => setPage(totalPages)}
            className="ec-btn !py-0.5 !px-1.5 !text-[10px] disabled:opacity-40"
          >
            »
          </button>
        </div>
      </div>
    </div>
  );
};
