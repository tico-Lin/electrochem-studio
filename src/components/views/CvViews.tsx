import React, { useMemo, useState } from "react";
import type { EChartsOption } from "echarts";
import { useI18n } from "../../i18n";
import { useTheme } from "../../theme";
import type {
  DunnResult,
  EcsaResult,
  GroupKineticsResult,
  TrasattiResult,
} from "../../types/electrochem";
import { EChartCanvas } from "../EChartCanvas";

function EmptyPrompt() {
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

/** 1. Dunn's Analysis: Area Envelope (with scan rate selector) + K1/K2 Params + Stacked Bar */
export const CvDunnView: React.FC<{ dunn: DunnResult | null }> = ({ dunn }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();
  const [scanIdx, setScanIdx] = useState(0);

  const safeIdx = dunn ? Math.min(scanIdx, Math.max(0, dunn.contributions.length - 1)) : 0;
  const activeContrib = dunn?.contributions[safeIdx] ?? null;

  const areaOption: EChartsOption = useMemo(() => {
    if (!dunn || !activeContrib) return {};
    const va = dunn.v_grid_anodic;
    const vc = dunn.v_grid_cathodic;

    const totalLoop: [number, number][] = [
      ...va.map((v, i) => [v, activeContrib.i_total_anodic[i] * 1e3] as [number, number]),
      ...vc
        .slice()
        .reverse()
        .map(
          (v, idx) =>
            [v, activeContrib.i_total_cathodic[vc.length - 1 - idx] * 1e3] as [number, number]
        ),
    ];
    const capAnodic: [number, number][] = va.map((v, i) => [
      v,
      activeContrib.i_cap_anodic[i] * 1e3,
    ]);
    const capCathodic: [number, number][] = vc.map((v, i) => [
      v,
      activeContrib.i_cap_cathodic[i] * 1e3,
    ]);

    return {
      title: {
        text: `${t("deck.dunnArea")} (${(activeContrib.scan_rate_v_s * 1e3).toFixed(1)} mV/s · ${t("cv.capacitive")} ${activeContrib.capacitive_pct.toFixed(1)}%)`,
        left: 10,
        top: 4,
        textStyle: { fontSize: 11, fontWeight: 600, color: tokens.plotText },
      },
      grid: { left: 66, right: 20, top: 44, bottom: 42 },
      legend: { top: 22 },
      xAxis: {
        type: "value",
        name: `${t("axis.potential")} (V)`,
        nameLocation: "middle",
        nameGap: 24,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: `${t("axis.current")} (mA)`,
        nameLocation: "middle",
        nameGap: 46,
        scale: true,
      },
      series: [
        {
          name: t("deck.totalCurrent"),
          type: "line",
          showSymbol: false,
          data: totalLoop,
          lineStyle: { width: 2, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
        },
        {
          name: `${t("deck.capacitiveCurrent")} (+)`,
          type: "line",
          showSymbol: false,
          data: capAnodic,
          lineStyle: { width: 1.5, color: tokens.palette[1] },
          itemStyle: { color: tokens.palette[1] },
          areaStyle: { color: tokens.palette[1], opacity: 0.25 },
        },
        {
          name: `${t("deck.capacitiveCurrent")} (-)`,
          type: "line",
          showSymbol: false,
          data: capCathodic,
          lineStyle: { width: 1.5, color: tokens.palette[1] },
          itemStyle: { color: tokens.palette[1] },
          areaStyle: { color: tokens.palette[1], opacity: 0.25 },
        },
      ],
    };
  }, [dunn, activeContrib, tokens, t]);

  const k1k2Option: EChartsOption = useMemo(() => {
    if (!dunn) return {};
    return {
      title: {
        text: t("deck.dunnK1K2"),
        left: 10,
        top: 4,
        textStyle: { fontSize: 11, fontWeight: 600, color: tokens.plotText },
      },
      grid: { left: 60, right: 60, top: 44, bottom: 40 },
      legend: { top: 22 },
      xAxis: {
        type: "value",
        name: `${t("axis.potential")} (V)`,
        nameLocation: "middle",
        nameGap: 22,
        scale: true,
      },
      yAxis: [
        { type: "value", name: "k₁ (F)", nameLocation: "middle", nameGap: 42, scale: true },
        {
          type: "value",
          name: "k₂ (A·s¹ᐟ²·V⁻¹ᐟ²)",
          nameLocation: "middle",
          nameGap: 42,
          scale: true,
          position: "right",
        },
      ],
      series: [
        {
          name: `k₁ (${t("cv.anodic")})`,
          type: "line",
          yAxisIndex: 0,
          showSymbol: false,
          data: dunn.v_grid_anodic.map((v, i) => [v, dunn.k1_anodic[i]]),
          lineStyle: { width: 1.8, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
        },
        {
          name: `k₂ (${t("cv.anodic")})`,
          type: "line",
          yAxisIndex: 1,
          showSymbol: false,
          data: dunn.v_grid_anodic.map((v, i) => [v, dunn.k2_anodic[i]]),
          lineStyle: { width: 1.8, type: "dashed", color: tokens.palette[2] },
          itemStyle: { color: tokens.palette[2] },
        },
      ],
    };
  }, [dunn, tokens, t]);

  const barOption: EChartsOption = useMemo(() => {
    if (!dunn) return {};
    const labels = dunn.contributions.map((c) => `${(c.scan_rate_v_s * 1e3).toFixed(1)}`);
    return {
      title: {
        text: t("deck.dunnBar"),
        left: 10,
        top: 4,
        textStyle: { fontSize: 11, fontWeight: 600, color: tokens.plotText },
      },
      grid: { left: 54, right: 16, top: 44, bottom: 40 },
      legend: { top: 22 },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" } },
      xAxis: {
        type: "category",
        name: `${t("axis.scanRate")} (mV/s)`,
        nameLocation: "middle",
        nameGap: 24,
        data: labels,
      },
      yAxis: {
        type: "value",
        name: "%",
        min: 0,
        max: 100,
      },
      series: [
        {
          name: t("cv.capacitive"),
          type: "bar",
          stack: "share",
          data: dunn.contributions.map((c) => Number(c.capacitive_pct.toFixed(1))),
          itemStyle: { color: tokens.palette[1] },
        },
        {
          name: t("cv.diffusion"),
          type: "bar",
          stack: "share",
          data: dunn.contributions.map((c) => Number(c.diffusion_pct.toFixed(1))),
          itemStyle: { color: tokens.palette[0] },
        },
      ],
    };
  }, [dunn, tokens, t]);

  if (!dunn || dunn.contributions.length === 0) return <EmptyPrompt />;

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      <div
        className="ec-panel border-b px-3 py-1.5 flex items-center justify-between gap-2 text-xs shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex items-center gap-2">
          <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
            {t("deck.dunnScanSelect")}:
          </span>
          <select
            value={safeIdx}
            onChange={(e) => setScanIdx(Number(e.target.value))}
            className="ec-input !py-0.5 !text-[11px]"
          >
            {dunn.contributions.map((c, idx) => (
              <option key={c.scan_rate_v_s} value={idx}>
                {(c.scan_rate_v_s * 1e3).toFixed(1)} mV/s ({c.capacitive_pct.toFixed(1)}%)
              </option>
            ))}
          </select>
        </div>
        <span className="font-mono text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
          R² = <strong>{dunn.mean_r2.toFixed(4)}</strong>
        </span>
      </div>

      <div className="flex-1 grid grid-cols-1 lg:grid-cols-2 grid-rows-2 gap-1 p-1 min-h-0 overflow-hidden">
        <div
          className="lg:col-span-2 border rounded overflow-hidden min-h-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <EChartCanvas chartId="cv-dunn-area-chart" option={areaOption} />
        </div>
        <div
          className="border rounded overflow-hidden min-h-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <EChartCanvas chartId="cv-dunn-k1k2-chart" option={k1k2Option} />
        </div>
        <div
          className="border rounded overflow-hidden min-h-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <EChartCanvas chartId="cv-dunn-bar-chart" option={barOption} enableZoom={false} />
        </div>
      </div>
    </div>
  );
};

/** 2. b-value Fit Plot (log|Ip| vs log v, per group scatter + linear fit line) */
export const CvBValueView: React.FC<{ kinetics: GroupKineticsResult[] | null }> = ({
  kinetics,
}) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    if (!kinetics || kinetics.length === 0) return {};
    const series: NonNullable<EChartsOption["series"]> = [];
    let cIdx = 0;

    for (const grp of kinetics) {
      const entries = [
        { label: `${grp.group} (${t("cv.anodic")})`, fit: grp.b_anodic },
        { label: `${grp.group} (${t("cv.cathodic")})`, fit: grp.b_cathodic },
      ];
      for (const { label, fit } of entries) {
        if (!fit) continue;
        const color = tokens.palette[cIdx % tokens.palette.length];
        cIdx++;
        series.push({
          name: `${label} b=${fit.b.toFixed(3)} (R²=${fit.r_squared.toFixed(4)})`,
          type: "scatter",
          symbolSize: 8,
          data: fit.log_v.map((x, i) => [x, fit.log_abs_ip[i]]),
          itemStyle: { color },
        });
        series.push({
          name: `${label} ${t("deck.fittedCurve")}`,
          type: "line",
          showSymbol: false,
          data: fit.log_v.map((x, i) => [x, fit.fitted_log_ip[i]]),
          lineStyle: { width: 2, type: "dashed", color },
          itemStyle: { color },
        });
      }
    }

    return {
      grid: { left: 74, right: 24, top: 44, bottom: 48 },
      xAxis: {
        type: "value",
        name: "log₁₀(v / V·s⁻¹)",
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: "log₁₀(|Iₚ| / A)",
        nameLocation: "middle",
        nameGap: 52,
        scale: true,
      },
      series,
    };
  }, [kinetics, tokens, t]);

  if (!kinetics || kinetics.length === 0) return <EmptyPrompt />;

  return (
    <div className="h-full w-full">
      <EChartCanvas chartId="cv-bvalue-chart" option={option} />
    </div>
  );
};

/** 3. Randles–Ševčík Plot (Ip vs v^0.5) */
export const CvRandlesView: React.FC<{ kinetics: GroupKineticsResult[] | null }> = ({
  kinetics,
}) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    if (!kinetics || kinetics.length === 0) return {};
    const series: NonNullable<EChartsOption["series"]> = [];
    let cIdx = 0;

    for (const grp of kinetics) {
      const entries = [
        { label: `${grp.group} (${t("cv.anodic")})`, fit: grp.randles_anodic },
        { label: `${grp.group} (${t("cv.cathodic")})`, fit: grp.randles_cathodic },
      ];
      for (const { label, fit } of entries) {
        if (!fit) continue;
        const color = tokens.palette[cIdx % tokens.palette.length];
        cIdx++;
        series.push({
          name: `${label} D=${fit.diffusion_coeff_cm2_s.toExponential(2)} cm²/s`,
          type: "scatter",
          symbolSize: 8,
          data: fit.v_sqrt.map((x, i) => [x, fit.ip_a[i] * 1e3]),
          itemStyle: { color },
        });
        series.push({
          name: `${label} ${t("deck.fittedCurve")} (R²=${fit.r_squared.toFixed(4)})`,
          type: "line",
          showSymbol: false,
          data: fit.v_sqrt.map((x, i) => [x, fit.fitted_ip_a[i] * 1e3]),
          lineStyle: { width: 2, type: "dashed", color },
          itemStyle: { color },
        });
      }
    }

    return {
      grid: { left: 74, right: 24, top: 44, bottom: 48 },
      xAxis: {
        type: "value",
        name: "v¹ᐟ² ((V/s)¹ᐟ²)",
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: "Iₚ (mA)",
        nameLocation: "middle",
        nameGap: 52,
        scale: true,
      },
      series,
    };
  }, [kinetics, tokens, t]);

  if (!kinetics || kinetics.length === 0) return <EmptyPrompt />;

  return (
    <div className="h-full w-full">
      <EChartCanvas chartId="cv-randles-chart" option={option} />
    </div>
  );
};

/** 4. Laviron (Ep vs ln v) & Nicholson (ψ vs v^-0.5) Kinetics Plots */
export const CvLavironNicholsonView: React.FC<{ kinetics: GroupKineticsResult[] | null }> = ({
  kinetics,
}) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const lavironGroup = kinetics?.find((g) => g.laviron !== null) ?? null;
  const nicholsonGroup = kinetics?.find((g) => g.nicholson !== null) ?? null;

  const lavironOption: EChartsOption = useMemo(() => {
    const lav = lavironGroup?.laviron;
    if (!lav) return {};
    return {
      title: {
        text: `${t("cv.laviron")} (α=${lav.alpha_avg.toFixed(3)}, k⁰=${lav.k0_s_inv.toExponential(2)} s⁻¹)`,
        left: 10,
        top: 4,
        textStyle: { fontSize: 11, fontWeight: 600, color: tokens.plotText },
      },
      grid: { left: 72, right: 24, top: 46, bottom: 46 },
      legend: { top: 22 },
      xAxis: {
        type: "value",
        name: "ln(v / V·s⁻¹)",
        nameLocation: "middle",
        nameGap: 26,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: `Eₚ (${t("axis.potential")}, V)`,
        nameLocation: "middle",
        nameGap: 50,
        scale: true,
      },
      series: [
        {
          name: "Eₚₐ",
          type: "scatter",
          symbolSize: 8,
          data: lav.ln_v.map((x, i) => [x, lav.epa_v[i]]),
          itemStyle: { color: tokens.palette[1] },
        },
        {
          name: `Eₚₐ ${t("deck.fittedCurve")} (R²=${lav.r2_anodic.toFixed(4)})`,
          type: "line",
          showSymbol: false,
          data: lav.ln_v.map((x, i) => [x, lav.fitted_epa_v[i]]),
          lineStyle: { width: 2, type: "dashed", color: tokens.palette[1] },
        },
        {
          name: "Eₚc",
          type: "scatter",
          symbolSize: 8,
          data: lav.ln_v.map((x, i) => [x, lav.epc_v[i]]),
          itemStyle: { color: tokens.palette[0] },
        },
        {
          name: `Eₚc ${t("deck.fittedCurve")} (R²=${lav.r2_cathodic.toFixed(4)})`,
          type: "line",
          showSymbol: false,
          data: lav.ln_v.map((x, i) => [x, lav.fitted_epc_v[i]]),
          lineStyle: { width: 2, type: "dashed", color: tokens.palette[0] },
        },
      ],
    };
  }, [lavironGroup, tokens, t]);

  const nicholsonOption: EChartsOption = useMemo(() => {
    const nich = nicholsonGroup?.nicholson;
    if (!nich) return {};
    return {
      title: {
        text: `${t("cv.nicholson")} (k⁰=${nich.k0_cm_s.toExponential(2)} cm/s, R²=${nich.r_squared.toFixed(4)})`,
        left: 10,
        top: 4,
        textStyle: { fontSize: 11, fontWeight: 600, color: tokens.plotText },
      },
      grid: { left: 72, right: 24, top: 46, bottom: 46 },
      legend: { top: 22 },
      xAxis: {
        type: "value",
        name: "v⁻¹ᐟ² ((V/s)⁻¹ᐟ²)",
        nameLocation: "middle",
        nameGap: 26,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: "ψ (Nicholson)",
        nameLocation: "middle",
        nameGap: 50,
        scale: true,
      },
      series: [
        {
          name: "ψ(ΔEₚ)",
          type: "scatter",
          symbolSize: 8,
          data: nich.inv_sqrt_v.map((x, i) => [x, nich.psi_values[i]]),
          itemStyle: { color: tokens.palette[2] },
        },
        {
          name: t("deck.fittedCurve"),
          type: "line",
          showSymbol: false,
          data: nich.inv_sqrt_v.map((x, i) => [x, nich.fitted_psi[i]]),
          lineStyle: { width: 2, type: "dashed", color: tokens.palette[2] },
        },
      ],
    };
  }, [nicholsonGroup, tokens, t]);

  if (!lavironGroup && !nicholsonGroup) return <EmptyPrompt />;

  return (
    <div className="grid grid-cols-1 lg:grid-cols-2 h-full w-full gap-1 p-1 overflow-hidden">
      {lavironGroup?.laviron && (
        <div
          className="border rounded overflow-hidden min-h-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <EChartCanvas chartId="cv-laviron-chart" option={lavironOption} />
        </div>
      )}
      {nicholsonGroup?.nicholson && (
        <div
          className="border rounded overflow-hidden min-h-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <EChartCanvas chartId="cv-nicholson-chart" option={nicholsonOption} />
        </div>
      )}
    </div>
  );
};

/** 5. Trasatti (q^-1 vs v^0.5, q vs v^-0.5) & ECSA (ΔI/2 vs v) Deck */
export const CvTrasattiEcsaView: React.FC<{
  trasatti: TrasattiResult | null;
  ecsa: EcsaResult | null;
}> = ({ trasatti, ecsa }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const totalOption: EChartsOption = useMemo(() => {
    if (!trasatti) return {};
    const xs = trasatti.scan_rates_v_s.map((v) => Math.sqrt(v));
    const ys = trasatti.charges_c.map((q) => (q > 0 ? 1 / q : 0));
    const fitYs = trasatti.fit_inv_q_vs_sqrt_v?.fitted_y;
    return {
      title: {
        text: `${t("deck.trasattiTotal")} · q_total=${trasatti.q_total_c.toExponential(2)} C`,
        left: 10,
        top: 4,
        textStyle: { fontSize: 11, fontWeight: 600, color: tokens.plotText },
      },
      grid: { left: 66, right: 18, top: 36, bottom: 40 },
      legend: { show: false },
      xAxis: { type: "value", name: "v¹ᐟ²", nameLocation: "middle", nameGap: 22, scale: true },
      yAxis: { type: "value", name: "q⁻¹ (C⁻¹)", nameLocation: "middle", nameGap: 48, scale: true },
      series: [
        {
          name: "q⁻¹",
          type: "scatter",
          symbolSize: 8,
          data: xs.map((x, i) => [x, ys[i]]),
          itemStyle: { color: tokens.palette[0] },
        },
        ...(fitYs
          ? [
              {
                name: t("deck.fittedCurve"),
                type: "line" as const,
                showSymbol: false,
                data: xs.map((x, i) => [x, fitYs[i]]),
                lineStyle: { width: 2, type: "dashed" as const, color: tokens.palette[1] },
              },
            ]
          : []),
      ],
    };
  }, [trasatti, tokens, t]);

  const outerOption: EChartsOption = useMemo(() => {
    if (!trasatti) return {};
    const xs = trasatti.scan_rates_v_s.map((v) => 1 / Math.sqrt(v));
    const ys = trasatti.charges_c;
    const fitYs = trasatti.fit_q_vs_inv_sqrt_v?.fitted_y;
    return {
      title: {
        text: `${t("deck.trasattiOuter")} · Outer=${trasatti.outer_pct.toFixed(1)}%`,
        left: 10,
        top: 4,
        textStyle: { fontSize: 11, fontWeight: 600, color: tokens.plotText },
      },
      grid: { left: 66, right: 18, top: 36, bottom: 40 },
      legend: { show: false },
      xAxis: { type: "value", name: "v⁻¹ᐟ²", nameLocation: "middle", nameGap: 22, scale: true },
      yAxis: { type: "value", name: "q (C)", nameLocation: "middle", nameGap: 48, scale: true },
      series: [
        {
          name: "q",
          type: "scatter",
          symbolSize: 8,
          data: xs.map((x, i) => [x, ys[i]]),
          itemStyle: { color: tokens.palette[2] },
        },
        ...(fitYs
          ? [
              {
                name: t("deck.fittedCurve"),
                type: "line" as const,
                showSymbol: false,
                data: xs.map((x, i) => [x, fitYs[i]]),
                lineStyle: { width: 2, type: "dashed" as const, color: tokens.palette[1] },
              },
            ]
          : []),
      ],
    };
  }, [trasatti, tokens, t]);

  const ecsaOption: EChartsOption = useMemo(() => {
    if (!ecsa || !ecsa.scan_rates_v_s || !ecsa.half_delta_i_a) return {};
    const xs = ecsa.scan_rates_v_s.map((v) => v * 1e3);
    const ys = ecsa.half_delta_i_a.map((i) => i * 1e3);
    const fitYs = ecsa.fit?.fitted_y.map((i) => i * 1e3);
    return {
      title: {
        text: `${t("deck.ecsaFit")} · C_dl=${ecsa.c_dl_f_cm2.toExponential(2)} F/cm² · ECSA=${ecsa.ecsa_cm2.toFixed(2)} cm²`,
        left: 10,
        top: 4,
        textStyle: { fontSize: 11, fontWeight: 600, color: tokens.plotText },
      },
      grid: { left: 68, right: 20, top: 36, bottom: 40 },
      legend: { show: false },
      xAxis: {
        type: "value",
        name: `${t("axis.scanRate")} (mV/s)`,
        nameLocation: "middle",
        nameGap: 22,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: "ΔI / 2 (mA)",
        nameLocation: "middle",
        nameGap: 48,
        scale: true,
      },
      series: [
        {
          name: "ΔI/2",
          type: "scatter",
          symbolSize: 8,
          data: xs.map((x, i) => [x, ys[i]]),
          itemStyle: { color: tokens.palette[4] },
        },
        ...(fitYs
          ? [
              {
                name: t("deck.fittedCurve"),
                type: "line" as const,
                showSymbol: false,
                data: xs.map((x, i) => [x, fitYs[i]]),
                lineStyle: { width: 2, type: "dashed" as const, color: tokens.palette[1] },
              },
            ]
          : []),
      ],
    };
  }, [ecsa, tokens, t]);

  if (!trasatti && !ecsa) return <EmptyPrompt />;

  return (
    <div className="grid grid-cols-1 lg:grid-cols-2 grid-rows-2 gap-1 p-1 h-full w-full overflow-hidden">
      {trasatti && (
        <>
          <div className="border rounded overflow-hidden min-h-0" style={{ borderColor: "var(--ec-border)" }}>
            <EChartCanvas chartId="cv-trasatti-total-chart" option={totalOption} />
          </div>
          <div className="border rounded overflow-hidden min-h-0" style={{ borderColor: "var(--ec-border)" }}>
            <EChartCanvas chartId="cv-trasatti-outer-chart" option={outerOption} />
          </div>
        </>
      )}
      {ecsa && (
        <div
          className="lg:col-span-2 border rounded overflow-hidden min-h-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <EChartCanvas chartId="cv-ecsa-chart" option={ecsaOption} />
        </div>
      )}
    </div>
  );
};
