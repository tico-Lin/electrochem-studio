import React, { useMemo } from "react";
import type { EChartsOption } from "echarts";
import { useI18n } from "../../i18n";
import { useTheme } from "../../theme";
import type {
  CircuitFitResult,
  DrtResult,
  EisBodeSpectrum,
  GittResult,
  LinKkResult,
  LsvTafelResult,
} from "../../types/electrochem";
import { EChartCanvas, type EqualAspectSpec } from "../EChartCanvas";
import type { PlotTrace } from "../ScientificChart";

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

// =========================================================================
// EIS Views: Nyquist (1:1), Bode (|Z| & Phase vs log f), Lin-KK, DRT
// =========================================================================

export const EisNyquistView: React.FC<{
  bode: EisBodeSpectrum | null;
  traces: PlotTrace[];
  circuitFit: CircuitFitResult | null;
  linKk: LinKkResult | null;
}> = ({ bode, traces, circuitFit, linKk }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const rawRe = bode?.z_re_ohm ?? traces[0]?.x ?? [];
  const rawNegIm = bode ? bode.z_im_ohm.map((v) => -v) : traces[0]?.y ?? [];

  const equalSpec: EqualAspectSpec | null = useMemo(() => {
    const xs = [...rawRe, ...(circuitFit?.z_fit_re ?? [])];
    const ys = [...rawNegIm, ...(circuitFit?.z_fit_im.map((v) => -v) ?? [])];
    return xs.length > 0 ? { xValues: xs, yValues: ys } : null;
  }, [rawRe, rawNegIm, circuitFit]);

  const option: EChartsOption = useMemo(() => {
    const series: NonNullable<EChartsOption["series"]> = [
      {
        name: t("deck.rawCurve"),
        type: "scatter",
        symbolSize: 7,
        data: rawRe.map((r, i) => [r, rawNegIm[i]]),
        itemStyle: { color: tokens.palette[0] },
      },
    ];
    if (circuitFit) {
      series.push({
        name: `${t("deck.fittedCurve")} (${circuitFit.circuit})`,
        type: "line",
        showSymbol: false,
        data: circuitFit.z_fit_re.map((r, i) => [r, -circuitFit.z_fit_im[i]]),
        lineStyle: { width: 2.2, color: tokens.palette[1] },
        itemStyle: { color: tokens.palette[1] },
      });
    }
    if (linKk) {
      series.push({
        name: "Lin-KK",
        type: "line",
        showSymbol: false,
        data: linKk.z_fit_re.map((r, i) => [r, -linKk.z_fit_im[i]]),
        lineStyle: { width: 1.6, type: "dashed", color: tokens.palette[2] },
        itemStyle: { color: tokens.palette[2] },
      });
    }
    return {
      grid: { left: 74, right: 26, top: 42, bottom: 48 },
      xAxis: {
        type: "value",
        name: `${t("axis.zRe")} (Ω)`,
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: `${t("axis.negZIm")} (Ω)`,
        nameLocation: "middle",
        nameGap: 52,
        scale: true,
      },
      series,
    };
  }, [rawRe, rawNegIm, circuitFit, linKk, tokens, t]);

  if (rawRe.length === 0) return <EmptyPrompt />;

  return (
    <div className="h-full w-full">
      <EChartCanvas chartId="eis-nyquist-chart" option={option} equalAspect={equalSpec} />
    </div>
  );
};

export const EisBodeView: React.FC<{
  bode: EisBodeSpectrum | null;
  circuitFit: CircuitFitResult | null;
}> = ({ bode, circuitFit }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    if (!bode || bode.freq_hz.length === 0) return {};
    const series: NonNullable<EChartsOption["series"]> = [
      {
        name: `${t("deck.bodeMag")} (${t("deck.rawCurve")})`,
        type: "scatter",
        yAxisIndex: 0,
        symbolSize: 6,
        data: bode.freq_hz.map((f, i) => [f, bode.z_mag_ohm[i]]),
        itemStyle: { color: tokens.palette[0] },
      },
      {
        name: `${t("deck.bodePhase")} (${t("deck.rawCurve")})`,
        type: "scatter",
        yAxisIndex: 1,
        symbol: "triangle",
        symbolSize: 6,
        data: bode.freq_hz.map((f, i) => [f, -bode.phase_deg[i]]),
        itemStyle: { color: tokens.palette[1] },
      },
    ];

    if (circuitFit) {
      series.push(
        {
          name: `${t("deck.bodeMag")} (${t("deck.fittedCurve")})`,
          type: "line",
          yAxisIndex: 0,
          showSymbol: false,
          data: circuitFit.freq_hz.map((f, i) => [
            f,
            Math.hypot(circuitFit.z_fit_re[i], circuitFit.z_fit_im[i]),
          ]),
          lineStyle: { width: 2, color: tokens.palette[0] },
        },
        {
          name: `${t("deck.bodePhase")} (${t("deck.fittedCurve")})`,
          type: "line",
          yAxisIndex: 1,
          showSymbol: false,
          data: circuitFit.freq_hz.map((f, i) => [
            f,
            -(Math.atan2(circuitFit.z_fit_im[i], circuitFit.z_fit_re[i]) * 180) / Math.PI,
          ]),
          lineStyle: { width: 2, type: "dashed", color: tokens.palette[1] },
        }
      );
    }

    return {
      grid: { left: 74, right: 72, top: 44, bottom: 48 },
      xAxis: {
        type: "log",
        name: `${t("axis.frequency")} (Hz)`,
        nameLocation: "middle",
        nameGap: 28,
      },
      yAxis: [
        {
          type: "log",
          name: t("deck.bodeMag"),
          nameLocation: "middle",
          nameGap: 52,
        },
        {
          type: "value",
          name: `-${t("deck.bodePhase")}`,
          nameLocation: "middle",
          nameGap: 48,
          position: "right",
          scale: true,
        },
      ],
      series,
    };
  }, [bode, circuitFit, tokens, t]);

  if (!bode || bode.freq_hz.length === 0) return <EmptyPrompt />;

  return (
    <div className="h-full w-full">
      <EChartCanvas chartId="eis-bode-chart" option={option} />
    </div>
  );
};

export const EisLinKkView: React.FC<{ linKk: LinKkResult | null }> = ({ linKk }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    if (!linKk) return {};
    return {
      grid: { left: 72, right: 24, top: 44, bottom: 48 },
      xAxis: {
        type: "log",
        name: `${t("axis.frequency")} (Hz)`,
        nameLocation: "middle",
        nameGap: 28,
      },
      yAxis: {
        type: "value",
        name: t("axis.residualPct"),
        nameLocation: "middle",
        nameGap: 48,
        scale: true,
      },
      series: [
        {
          name: t("deck.deltaRe"),
          type: "line",
          symbolSize: 5,
          data: linKk.freq_hz.map((f, i) => [f, linKk.delta_re_pct[i]]),
          lineStyle: { width: 1.8, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
          markLine: {
            silent: true,
            symbol: "none",
            lineStyle: { type: "dashed", color: "#F59E0B", width: 1.2 },
            data: [{ yAxis: 1 }, { yAxis: -1 }],
          },
        },
        {
          name: t("deck.deltaIm"),
          type: "line",
          symbolSize: 5,
          data: linKk.freq_hz.map((f, i) => [f, linKk.delta_im_pct[i]]),
          lineStyle: { width: 1.8, color: tokens.palette[1] },
          itemStyle: { color: tokens.palette[1] },
        },
      ],
    };
  }, [linKk, tokens, t]);

  if (!linKk) return <EmptyPrompt />;

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      <div
        className="ec-panel border-b px-3 py-1.5 flex items-center justify-between text-xs font-mono shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <span className="font-sans font-semibold">
          {linKk.is_valid ? t("eis.validKk") : t("eis.invalidKk")}
        </span>
        <span>
          RMS Re={linKk.rms_re_pct.toFixed(3)}% · Im={linKk.rms_im_pct.toFixed(3)}% · Max=
          {linKk.max_residual_pct.toFixed(3)}%
        </span>
      </div>
      <div className="flex-1 min-h-0">
        <EChartCanvas chartId="eis-linkk-chart" option={option} />
      </div>
    </div>
  );
};

export const EisDrtView: React.FC<{ drt: DrtResult | null }> = ({ drt }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    if (!drt) return {};
    return {
      grid: { left: 74, right: 24, top: 44, bottom: 48 },
      xAxis: {
        type: "log",
        name: `${t("axis.tau")} (s)`,
        nameLocation: "middle",
        nameGap: 28,
      },
      yAxis: {
        type: "value",
        name: `${t("axis.gamma")} (Ω)`,
        nameLocation: "middle",
        nameGap: 52,
        scale: true,
      },
      series: [
        {
          name: t("axis.gamma"),
          type: "line",
          showSymbol: false,
          data: drt.tau_s.map((tau, i) => [tau, drt.gamma_ohm[i]]),
          lineStyle: { width: 2.2, color: tokens.palette[4] },
          itemStyle: { color: tokens.palette[4] },
          areaStyle: { color: tokens.palette[4], opacity: 0.16 },
          markPoint: {
            symbolSize: 38,
            data: drt.peaks.map((pk) => ({
              name: pk.is_boundary_artifact
                ? `${t("eis.drtBoundaryArtifact")} (${pk.tau_s.toExponential(1)}s)`
                : `${pk.tau_s.toExponential(1)}s`,
              coord: [pk.tau_s, pk.gamma_ohm],
              value: pk.is_boundary_artifact
                ? t("eis.drtBoundaryArtifact")
                : `${pk.freq_hz.toFixed(1)}Hz`,
              itemStyle: pk.is_boundary_artifact
                ? { color: "#F59E0B", opacity: 0.72 }
                : undefined,
            })),
          },
        },
      ],
    };
  }, [drt, tokens, t]);

  if (!drt) return <EmptyPrompt />;

  const effectiveCount =
    drt.effective_peak_count ?? drt.peaks.filter((p) => !p.is_boundary_artifact).length;
  const inductiveFiltered = drt.inductive_points_filtered ?? 0;

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      <div
        className="ec-panel border-b px-3 py-1.5 flex flex-wrap items-center justify-between gap-2 text-xs font-mono shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <span>
          R_∞ = <strong>{drt.r_inf_ohm.toFixed(2)} Ω</strong> · λ = {drt.lambda}
          {inductiveFiltered > 0 && (
            <span className="ml-2 text-amber-500">
              · {t("eis.drtInductiveFiltered")}: {inductiveFiltered}
            </span>
          )}
        </span>
        <span>
          {t("eis.drtEffectivePeaks")}: <strong>{effectiveCount}</strong> · RMS ={" "}
          {drt.rms_residual_pct.toFixed(2)}%
        </span>
      </div>
      <div className="flex-1 min-h-0">
        <EChartCanvas chartId="eis-drt-chart" option={option} />
      </div>
    </div>
  );
};

// =========================================================================
// LSV Views: Raw vs iR-Comp Overlay & Tafel Fit (η vs log|j|)
// =========================================================================

export const LsvPolarizationView: React.FC<{ lsv: LsvTafelResult | null }> = ({ lsv }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    if (!lsv) return {};
    const rawSeries =
      lsv.e_raw_v && lsv.e_raw_v.length === lsv.current_density_ma_cm2.length
        ? [
            {
              name: t("deck.rawCurve"),
              type: "line" as const,
              showSymbol: false,
              data: lsv.e_raw_v.map((e, i) => [e, lsv.current_density_ma_cm2[i]]),
              lineStyle: { width: 1.8, type: "dashed" as const, color: tokens.palette[3] },
              itemStyle: { color: tokens.palette[3] },
            },
          ]
        : [];

    return {
      grid: { left: 74, right: 24, top: 42, bottom: 48 },
      xAxis: {
        type: "value",
        name: `${t("axis.potential")} (V)`,
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: `${t("axis.currentDensity")} (mA/cm²)`,
        nameLocation: "middle",
        nameGap: 52,
        scale: true,
      },
      series: [
        ...rawSeries,
        {
          name: t("deck.irCompCurve"),
          type: "line",
          showSymbol: false,
          data: lsv.e_corrected_v.map((e, i) => [e, lsv.current_density_ma_cm2[i]]),
          lineStyle: { width: 2.2, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
          markLine: {
            silent: true,
            symbol: "none",
            lineStyle: { type: "dotted", color: tokens.palette[1], width: 1.2 },
            data: [{ yAxis: 10 }, { yAxis: 100 }],
          },
        },
      ],
    };
  }, [lsv, tokens, t]);

  if (!lsv) return <EmptyPrompt />;

  return (
    <div className="h-full w-full">
      <EChartCanvas chartId="lsv-polarization-chart" option={option} />
    </div>
  );
};

export const LsvTafelView: React.FC<{ lsv: LsvTafelResult | null }> = ({ lsv }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    if (!lsv) return {};
    const allPts: [number, number][] = [];
    for (let i = 0; i < lsv.log10_abs_j.length; i++) {
      const lx = lsv.log10_abs_j[i];
      const etaMv = lsv.overpotential_v[i] * 1e3;
      if (Number.isFinite(lx) && Number.isFinite(etaMv)) {
        allPts.push([lx, etaMv]);
      }
    }
    const fitPts: [number, number][] = lsv.tafel_fit_log_j.map((lx, i) => [
      lx,
      lsv.tafel_fit_eta_v[i] * 1e3,
    ]);

    return {
      grid: { left: 74, right: 24, top: 44, bottom: 48 },
      xAxis: {
        type: "value",
        name: "log₁₀(|j| / mA·cm⁻²)",
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: `${t("axis.overpotential")} (mV)`,
        nameLocation: "middle",
        nameGap: 52,
        scale: true,
      },
      series: [
        {
          name: t("deck.irCompCurve"),
          type: "line",
          showSymbol: false,
          data: allPts,
          lineStyle: { width: 1.8, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
        },
        {
          name: `${t("deck.tafelFit")} (${lsv.tafel_slope_mv_dec.toFixed(1)} mV/dec, R²=${lsv.tafel_r_squared.toFixed(4)})`,
          type: "line",
          showSymbol: false,
          data: fitPts,
          lineStyle: { width: 2.6, type: "dashed", color: tokens.palette[1] },
          itemStyle: { color: tokens.palette[1] },
        },
      ],
    };
  }, [lsv, tokens, t]);

  if (!lsv) return <EmptyPrompt />;

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      <div
        className="ec-panel border-b px-3 py-1.5 flex flex-wrap items-center gap-4 text-xs font-mono shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <span>
          {t("lsv.tafelSlope")}: <strong>{lsv.tafel_slope_mv_dec.toFixed(2)}</strong>
        </span>
        <span>
          R² = <strong>{lsv.tafel_r_squared.toFixed(4)}</strong>
        </span>
        {lsv.eta_10_mv !== null && (
          <span>
            {t("lsv.eta10")}: <strong>{lsv.eta_10_mv.toFixed(1)}</strong>
          </span>
        )}
        <span>
          {t("lsv.j0")}: <strong>{lsv.exchange_current_density_ma_cm2.toExponential(2)}</strong>
        </span>
      </div>
      <div className="flex-1 min-h-0">
        <EChartCanvas chartId="lsv-tafel-chart" option={option} />
      </div>
    </div>
  );
};

// =========================================================================
// GITT / Transient Views: Pulse Segmentation & D_chem vs SOC
// =========================================================================

export const GittPulsesView: React.FC<{
  traces: PlotTrace[];
  gitt: GittResult | null;
}> = ({ traces, gitt }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    const raw = traces[0];
    if (!raw || raw.x.length === 0) return {};
    const pulseBands =
      gitt?.pulses
        .filter(
          (p) =>
            p.pulse_start_time_s !== undefined &&
            p.pulse_end_time_s !== undefined
        )
        .map((p) => [
          {
            name: `P${p.pulse_index}`,
            xAxis: p.pulse_start_time_s!,
            itemStyle: { color: "rgba(239, 68, 68, 0.16)" },
          },
          { xAxis: p.pulse_end_time_s! },
        ]) ?? [];

    return {
      grid: { left: 74, right: 24, top: 42, bottom: 48 },
      xAxis: {
        type: "value",
        name: `${t("axis.time")} (s)`,
        nameLocation: "middle",
        nameGap: 28,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: `${t("axis.potential")} (V)`,
        nameLocation: "middle",
        nameGap: 52,
        scale: true,
      },
      series: [
        {
          name: `${t("axis.potential")} (${t("deck.pulseWindow")})`,
          type: "line",
          showSymbol: false,
          data: raw.x.map((x, i) => [x, raw.y[i]]),
          lineStyle: { width: 1.8, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
          markArea:
            pulseBands.length > 0
              ? {
                  silent: true,
                  label: { show: pulseBands.length <= 12, fontSize: 10 },
                  data: pulseBands as never,
                }
              : undefined,
        },
      ],
    };
  }, [traces, gitt, tokens, t]);

  if (!traces[0] || traces[0].x.length === 0) return <EmptyPrompt />;

  return (
    <div className="h-full w-full">
      <EChartCanvas chartId="gitt-pulses-chart" option={option} />
    </div>
  );
};

export const GittDChemView: React.FC<{ gitt: GittResult | null }> = ({ gitt }) => {
  const { t } = useI18n();
  const { tokens } = useTheme();

  const option: EChartsOption = useMemo(() => {
    if (!gitt || gitt.pulses.length === 0) return {};
    return {
      grid: { left: 78, right: 72, top: 42, bottom: 48 },
      xAxis: {
        type: "value",
        name: `${t("axis.soc")} (%)`,
        nameLocation: "middle",
        nameGap: 28,
        min: 0,
        max: 100,
      },
      yAxis: [
        {
          type: "log",
          name: `${t("axis.dChem")} (cm²/s)`,
          nameLocation: "middle",
          nameGap: 56,
        },
        {
          type: "value",
          name: `OCV (${t("axis.potential")}, V)`,
          nameLocation: "middle",
          nameGap: 48,
          position: "right",
          scale: true,
        },
      ],
      series: [
        {
          name: `${t("axis.dChem")} (cm²/s)`,
          type: "line",
          yAxisIndex: 0,
          symbolSize: 8,
          data: gitt.pulses.map((p) => [Number(p.soc_pct.toFixed(2)), p.d_chem_cm2_s]),
          lineStyle: { width: 2.2, color: tokens.palette[0] },
          itemStyle: { color: tokens.palette[0] },
        },
        {
          name: `OCV (V)`,
          type: "line",
          yAxisIndex: 1,
          symbolSize: 6,
          data: gitt.pulses.map((p) => [Number(p.soc_pct.toFixed(2)), p.e_ocv_end_v]),
          lineStyle: { width: 1.8, type: "dashed", color: tokens.palette[3] },
          itemStyle: { color: tokens.palette[3] },
        },
      ],
    };
  }, [gitt, tokens, t]);

  if (!gitt || gitt.pulses.length === 0) return <EmptyPrompt />;

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      <div
        className="ec-panel border-b px-3 py-1.5 flex items-center justify-between text-xs font-mono shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <span>
          {t("transient.meanD")}: <strong>{gitt.mean_d_chem_cm2_s.toExponential(3)}</strong>
        </span>
        <span>
          {t("transient.pulses")}: {gitt.pulses.length}
        </span>
      </div>
      <div className="flex-1 min-h-0">
        <EChartCanvas chartId="gitt-dchem-chart" option={option} />
      </div>
    </div>
  );
};
