import React from "react";
import { AlertTriangle, CheckCircle2, Info, Lightbulb, RefreshCw } from "lucide-react";
import { useI18n, type TranslationKey } from "../i18n";
import { formatDiagnostic } from "../i18n/diagnostics";
import type {
  DatasetSummary,
  Diagnostic,
  GcdNormBasis,
  ParamSource,
  PhysicalMetadata,
} from "../types/electrochem";
import type { AnalysisResultsBundle } from "./AnalysisWorkbench";
import { HelpTooltip } from "./HelpTooltip";

interface InspectorPanelProps {
  dataset: DatasetSummary | null;
  results: AnalysisResultsBundle;
  gcdNormBasis?: GcdNormBasis;
  paramsDirty?: boolean;
  onUpdateMetadata: (meta: PhysicalMetadata) => void;
  onRecompute?: () => void;
  onJumpToGcdTable?: () => void;
}

const SOURCE_BADGE_STYLES: Record<ParamSource, { bg: string; fg: string }> = {
  NativeHeader: { bg: "rgba(16, 185, 129, 0.14)", fg: "#10B981" },
  CompanionMps: { bg: "rgba(59, 130, 246, 0.14)", fg: "#3B82F6" },
  SignalInferred: { bg: "rgba(245, 158, 11, 0.16)", fg: "#F59E0B" },
  LinkedTechnique: { bg: "rgba(20, 184, 166, 0.16)", fg: "#14B8A6" },
  UserOverride: { bg: "rgba(139, 92, 246, 0.16)", fg: "#8B5CF6" },
};

export const InspectorPanel: React.FC<InspectorPanelProps> = React.memo(({
  dataset,
  results,
  gcdNormBasis = "mass",
  paramsDirty = false,
  onUpdateMetadata,
  onRecompute,
  onJumpToGcdTable,
}) => {
  const { t, dict } = useI18n();

  const allDiagnostics: Diagnostic[] = [
    ...(dataset?.ingest_diagnostics ?? []),
    ...(results.dunn?.diagnostics ?? []),
    ...(results.kinetics?.flatMap((g) => [
      ...g.diagnostics,
      ...(g.laviron?.diagnostics ?? []),
      ...(g.nicholson?.diagnostics ?? []),
    ]) ?? []),
    ...(results.trasatti?.diagnostics ?? []),
    ...(results.gcd?.diagnostics ?? []),
    ...(results.linKk?.diagnostics ?? []),
    ...(results.circuitFit?.diagnostics ?? []),
    ...(results.drt?.diagnostics ?? []),
    ...(results.lsv?.diagnostics ?? []),
    ...(results.gitt?.diagnostics ?? []),
  ];

  const updateField = <K extends keyof PhysicalMetadata>(
    key: K,
    val: PhysicalMetadata[K],
    sourceKey?: string
  ) => {
    if (!dataset) return;
    const nextSources: Record<string, ParamSource> = {
      ...(dataset.metadata.param_sources ?? {}),
      [sourceKey ?? String(key)]: "UserOverride",
    };
    onUpdateMetadata({
      ...dataset.metadata,
      [key]: val,
      param_sources: nextSources,
    });
  };

  const renderSourceBadge = (fieldKey: string) => {
    const src = dataset?.metadata.param_sources?.[fieldKey];
    if (!src) return null;
    const st = SOURCE_BADGE_STYLES[src];
    const labelKey = `paramSource.${src}` as TranslationKey;
    return (
      <span
        data-testid={`param-source-badge-${fieldKey}`}
        className="inline-block px-1.5 py-0.2 rounded text-[9px] font-semibold leading-4 shrink-0"
        style={{ backgroundColor: st.bg, color: st.fg }}
      >
        {t(labelKey)}
      </span>
    );
  };

  const hasMetrics = Boolean(
    results.dunn ||
      (results.kinetics && results.kinetics.length > 0) ||
      results.trasatti ||
      results.ecsa ||
      (results.gcd && results.gcd.cycles.length > 0) ||
      results.linKk ||
      results.circuitFit ||
      results.drt ||
      results.lsv ||
      results.gitt
  );

  return (
    <div className="p-2.5 space-y-3 text-xs overflow-y-auto">
      {/* Parameters-Changed Recompute Banner */}
      {paramsDirty && onRecompute && (
        <div
          className="rounded-lg p-2.5 flex flex-col gap-1.5"
          style={{
            backgroundColor: "rgba(245, 158, 11, 0.12)",
          }}
        >
          <div className="flex items-start gap-1.5 text-[11px] font-medium">
            <AlertTriangle size={14} className="text-amber-500 shrink-0 mt-0.5" />
            <span>{t("meta.paramsChanged")}</span>
          </div>
          <button
            type="button"
            onClick={onRecompute}
            className="ec-btn ec-btn-primary w-full !py-1 !text-[11px]"
          >
            <RefreshCw size={12} />
            {t("meta.recompute")}
          </button>
        </div>
      )}

      {/* 1. Computed Metrics Section (only rendered when relevant metrics exist) */}
      {hasMetrics && (
      <section className="space-y-1.5">
        <div
          className="text-[10px] font-semibold uppercase tracking-wider"
          style={{ color: "var(--ec-text-muted)" }}
        >
          {t("inspector.metrics")}
        </div>

        {/* Dunn's Summary */}
        {results.dunn && (
          <div className="ec-surface-soft p-2.5 space-y-1">
            <div className="font-semibold flex items-center gap-1">
              <span>
                {t("deck.cv.dunn")} (R² = {results.dunn.mean_r2.toFixed(4)})
              </span>
              <HelpTooltip
                title={t("help.cv.dunn.title")}
                definition={t("help.cv.dunn.def")}
                physics={t("help.cv.dunn.phys")}
                interpret={t("help.cv.dunn.interp")}
              />
            </div>
            <table className="w-full text-[11px] font-mono">
              <thead>
                <tr style={{ color: "var(--ec-text-muted)" }}>
                  <th className="text-left">v (mV/s)</th>
                  <th className="text-right">{t("cv.capacitive")}</th>
                  <th className="text-right">{t("cv.diffusion")}</th>
                </tr>
              </thead>
              <tbody>
                {results.dunn.contributions.map((c) => (
                  <tr key={c.scan_rate_v_s}>
                    <td>{(c.scan_rate_v_s * 1e3).toFixed(1)}</td>
                    <td className="text-right">{c.capacitive_pct.toFixed(1)}%</td>
                    <td className="text-right">{c.diffusion_pct.toFixed(1)}%</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}

        {/* Kinetics b-value / RS / Laviron / Nicholson */}
        {results.kinetics && results.kinetics.length > 0 && (
          <div className="ec-surface-soft p-2.5 space-y-1.5">
            {results.kinetics.map((g) => (
              <div key={g.group} className="space-y-0.5 font-mono text-[11px]">
                <div className="font-sans font-semibold flex items-center gap-1">
                  <span>
                    {t("cv.peakGroup")} {g.group} · {g.recommended_model}
                  </span>
                  <HelpTooltip
                    title={t("help.cv.bValue.title")}
                    definition={t("help.cv.bValue.def")}
                    physics={t("help.cv.bValue.phys")}
                    interpret={t("help.cv.bValue.interp")}
                  />
                </div>
                {g.b_anodic && (
                  <div>
                    b(+) = {g.b_anodic.b.toFixed(3)} (R²={g.b_anodic.r_squared.toFixed(4)})
                  </div>
                )}
                {g.randles_anodic && (
                  <div className="flex items-center gap-1">
                    <span>
                      D(RS) = {g.randles_anodic.diffusion_coeff_cm2_s.toExponential(2)} cm²/s
                    </span>
                    <HelpTooltip
                      title={t("help.cv.randles.title")}
                      definition={t("help.cv.randles.def")}
                      physics={t("help.cv.randles.phys")}
                      interpret={t("help.cv.randles.interp")}
                      size={11}
                    />
                  </div>
                )}
                {g.laviron && (
                  <div>
                    Laviron: α={g.laviron.alpha_avg.toFixed(3)}, k⁰=
                    {g.laviron.k0_s_inv.toExponential(2)} s⁻¹
                  </div>
                )}
                {g.nicholson && (
                  <div>Nicholson: k⁰={g.nicholson.k0_cm_s.toExponential(2)} cm/s</div>
                )}
              </div>
            ))}
          </div>
        )}

        {/* Trasatti & ECSA */}
        {(results.trasatti || results.ecsa) && (
          <div className="ec-surface-soft p-2.5 font-mono text-[11px] space-y-0.5">
            {results.trasatti && (
              <div>
                Trasatti: q_tot={results.trasatti.q_total_c.toExponential(2)} C, Outer=
                {results.trasatti.outer_pct.toFixed(1)}%
              </div>
            )}
            {results.ecsa && (
              <div>
                ECSA: C_dl={results.ecsa.c_dl_f_cm2.toExponential(2)} F/cm², ECSA=
                {results.ecsa.ecsa_cm2.toFixed(2)} cm²
              </div>
            )}
          </div>
        )}

        {/* GCD Full Scrollable Cycle Summary (No 20-Row Truncation!) */}
        {results.gcd && results.gcd.cycles.length > 0 && (
          <div className="ec-surface-soft p-2.5 space-y-1.5">
            <div className="flex items-center justify-between gap-1">
              <span className="font-semibold flex items-center gap-1">
                <span>
                  GCD ({results.gcd.cycles.length} {t("gcd.totalCycles")})
                </span>
                <HelpTooltip
                  title={t("help.gcd.capacitance.title")}
                  definition={t("help.gcd.capacitance.def")}
                  physics={t("help.gcd.capacitance.phys")}
                  interpret={t("help.gcd.capacitance.interp")}
                  size={12}
                />
              </span>
              {onJumpToGcdTable && (
                <button
                  type="button"
                  onClick={onJumpToGcdTable}
                  className="text-[10px] underline cursor-pointer"
                  style={{ color: "var(--ec-accent)" }}
                >
                  {t("deck.gcd.table")}
                </button>
              )}
            </div>
            {(() => {
              const cycles = results.gcd.cycles;
              const firstC = cycles[0];
              const lastC = cycles[cycles.length - 1];
              const baseC =
                cycles.find((c) => c.cycle === results.gcd!.retention_base_cycle) ?? firstC;
              const avgCe =
                cycles.reduce((acc, c) => acc + c.coulombic_efficiency_pct, 0) /
                Math.max(1, cycles.length);

              const landmarks: { key: string; label: string; row: typeof firstC }[] = [
                { key: "first", label: t("gcd.summaryFirst"), row: firstC },
              ];
              if (baseC && baseC.cycle !== firstC.cycle) {
                landmarks.push({ key: "base", label: t("gcd.summaryBase"), row: baseC });
              }
              if (lastC && lastC.cycle !== firstC.cycle && lastC.cycle !== baseC.cycle) {
                landmarks.push({ key: "latest", label: t("gcd.summaryLatest"), row: lastC });
              }

              return (
                <div data-testid="inspector-gcd-summary" className="space-y-1.5">
                  <div className="grid grid-cols-2 gap-1 font-mono text-[10px]">
                    <div
                      className="rounded border px-1.5 py-1"
                      style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-bg)" }}
                    >
                      <span style={{ color: "var(--ec-text-muted)" }}>{t("gcd.totalCycles")}: </span>
                      <strong>{cycles.length}</strong>
                    </div>
                    <div
                      className="rounded border px-1.5 py-1"
                      style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-bg)" }}
                    >
                      <span style={{ color: "var(--ec-text-muted)" }}>{t("gcd.summaryAvgCe")}: </span>
                      <strong>{avgCe.toFixed(2)}%</strong>
                    </div>
                  </div>
                  <table className="w-full text-[10px] font-mono">
                    <thead>
                      <tr style={{ color: "var(--ec-text-muted)" }}>
                        <th className="text-left">#</th>
                        <th className="text-right">
                          {gcdNormBasis === "area" ? "C_IEC(mF/cm²)" : "C_IEC(F/g)"}
                        </th>
                        <th className="text-right">CE%</th>
                        <th className="text-right">Ret%</th>
                        <th className="text-right">IR(mV)</th>
                      </tr>
                    </thead>
                    <tbody>
                      {landmarks.map(({ key, label, row }) => (
                        <tr key={key} data-testid={`inspector-gcd-row-${key}`}>
                          <td className="whitespace-nowrap">
                            {label} (#{row.cycle})
                          </td>
                          <td className="text-right">
                            {gcdNormBasis === "area"
                              ? (row.c_area_iec_f_cm2 * 1000).toFixed(1)
                              : row.c_mass_iec_f_g.toFixed(1)}
                          </td>
                          <td className="text-right">{row.coulombic_efficiency_pct.toFixed(1)}</td>
                          <td className="text-right">{row.retention_pct.toFixed(1)}</td>
                          <td className="text-right">{(row.ir_drop_v * 1e3).toFixed(1)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              );
            })()}
            <div className="text-[10px] font-mono flex items-center gap-1 flex-wrap" style={{ color: "var(--ec-text-muted)" }}>
              <span>
                {t("gcd.retBaseBadge")}: #{results.gcd.retention_base_cycle} ·{" "}
                {gcdNormBasis === "area"
                  ? `E=${(results.gcd.cycles[0].energy_uwh_cm2 ?? 0).toFixed(2)} µWh/cm² · P=${(results.gcd.cycles[0].power_mw_cm2 ?? 0).toFixed(2)} mW/cm²`
                  : `E=${results.gcd.cycles[0].energy_wh_kg.toFixed(2)} Wh/kg · P=${results.gcd.cycles[0].power_w_kg.toFixed(1)} W/kg`}
              </span>
              <HelpTooltip
                title={t("help.gcd.ce.title")}
                definition={t("help.gcd.ce.def")}
                physics={t("help.gcd.ce.phys")}
                interpret={t("help.gcd.ce.interp")}
                size={11}
              />
            </div>

            {results.gcd.rate_steps && results.gcd.rate_steps.length >= 2 && (
              <div
                data-testid="inspector-rate-capability-table"
                className="pt-1.5 mt-1.5 border-t space-y-1"
                style={{ borderColor: "var(--ec-border)" }}
              >
                <div className="text-[10px] font-semibold">{t("gcd.rateSummaryTitle")}</div>
                <table className="w-full text-[10px] font-mono">
                  <thead>
                    <tr style={{ color: "var(--ec-text-muted)" }}>
                      <th className="text-left">
                        {gcdNormBasis === "area" ? "mA/cm²" : "A/g"}
                      </th>
                      <th className="text-left">#</th>
                      <th className="text-right">
                        {gcdNormBasis === "area" ? "mAh/cm²" : "mAh/g"}
                      </th>
                      <th className="text-right">CE%</th>
                      <th className="text-right">Rec%</th>
                    </tr>
                  </thead>
                  <tbody>
                    {results.gcd.rate_steps.map((s) => (
                      <tr key={s.step_index}>
                        <td>
                          {gcdNormBasis === "area"
                            ? s.rate_ma_cm2.toFixed(2)
                            : s.rate_a_g.toFixed(2)}
                        </td>
                        <td>
                          {s.start_cycle}-{s.end_cycle}
                        </td>
                        <td className="text-right">
                          {gcdNormBasis === "area"
                            ? (s.mean_q_discharge_mah_cm2 ?? 0).toFixed(4)
                            : s.mean_q_discharge_mah_g.toFixed(1)}
                        </td>
                        <td className="text-right">{s.mean_ce_pct.toFixed(1)}</td>
                        <td
                          className="text-right font-semibold"
                          style={{ color: s.recovery_pct !== null ? "var(--ec-accent)" : undefined }}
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
        )}

        {/* EIS Lin-KK, Circuit Fit & DRT */}
        {results.linKk && (
          <div className="ec-surface-soft p-2.5 font-mono text-[11px] flex items-center gap-1 flex-wrap">
            <span className="font-sans font-semibold">
              {results.linKk.is_valid ? t("eis.validKk") : t("eis.invalidKk")}
            </span>{" "}
            · RMS Re={results.linKk.rms_re_pct.toFixed(3)}%, Im=
            {results.linKk.rms_im_pct.toFixed(3)}%
            <HelpTooltip
              title={t("help.eis.linKk.title")}
              definition={t("help.eis.linKk.def")}
              physics={t("help.eis.linKk.phys")}
              interpret={t("help.eis.linKk.interp")}
              size={11}
            />
          </div>
        )}
        {results.circuitFit && (
          <div className="ec-surface-soft p-2.5 space-y-1">
            <div className="font-semibold font-mono text-[11px]">
              {results.circuitFit.circuit} (RMS {results.circuitFit.rms_rel_error_pct.toFixed(2)}%)
            </div>
            <div className="space-y-0.5 font-mono text-[11px]">
              {results.circuitFit.parameters.map((p) => (
                <div key={p.name} className="flex justify-between">
                  <span>{p.name}</span>
                  <span>
                    {p.value.toPrecision(4)} {p.unit}
                  </span>
                </div>
              ))}
            </div>
          </div>
        )}
        {results.drt && (
          <div className="ec-surface-soft p-2.5 font-mono text-[11px] flex items-center gap-1">
            <span>
              DRT: R_∞={results.drt.r_inf_ohm.toFixed(2)} Ω · {t("cv.peaksFound")}:{" "}
              {results.drt.peaks.length}
            </span>
            <HelpTooltip
              title={t("help.eis.drt.title")}
              definition={t("help.eis.drt.def")}
              physics={t("help.eis.drt.phys")}
              interpret={t("help.eis.drt.interp")}
              size={11}
            />
          </div>
        )}

        {/* LSV / Tafel */}
        {results.lsv && (
          <div className="ec-surface-soft p-2.5 font-mono text-[11px] space-y-0.5">
            <div>
              {t("lsv.tafelSlope")}: <strong>{results.lsv.tafel_slope_mv_dec.toFixed(2)}</strong>{" "}
              (R²={results.lsv.tafel_r_squared.toFixed(4)})
            </div>
            {results.lsv.eta_10_mv !== null && (
              <div>
                {t("lsv.eta10")}: {results.lsv.eta_10_mv.toFixed(1)} mV
              </div>
            )}
            {results.lsv.eta_100_mv !== null && (
              <div>
                {t("lsv.eta100")}: {results.lsv.eta_100_mv.toFixed(1)} mV
              </div>
            )}
            <div>
              {t("lsv.j0")}: {results.lsv.exchange_current_density_ma_cm2.toExponential(2)}
            </div>
          </div>
        )}

        {/* GITT */}
        {results.gitt && (
          <div className="ec-surface-soft p-2.5 font-mono text-[11px] space-y-0.5">
            <div>
              {t("transient.meanD")}:{" "}
              <strong>{results.gitt.mean_d_chem_cm2_s.toExponential(3)}</strong>
            </div>
            <div>
              {t("transient.pulses")}: {results.gitt.pulses.length}
            </div>
          </div>
        )}
      </section>
      )}

      {/* 2. Structured 4-Language Automated Physical Validity Diagnostics */}
      <section className="space-y-1.5" data-testid="diagnostics-section">
        <div
          className="text-[10px] font-semibold uppercase tracking-wider"
          style={{ color: "var(--ec-text-muted)" }}
        >
          {t("inspector.diagnostics")}
        </div>
        {allDiagnostics.length === 0 ? (
          <div
            className="flex items-center gap-1.5 text-[11px]"
            style={{ color: "var(--ec-text-muted)" }}
          >
            <CheckCircle2 size={13} className="text-emerald-500 shrink-0" />
            <span>{t("common.noDiagnostics")}</span>
          </div>
        ) : (
          <div className="space-y-1.5">
            {allDiagnostics.map((d, idx) => {
              const formatted = formatDiagnostic(d, dict);
              return (
                <div
                  key={`${d.code}-${idx}`}
                  data-testid={`diagnostic-item-${d.code}`}
                  className="ec-surface-soft p-2.5 space-y-1 text-[11px]"
                >
                  <div className="flex items-start gap-1.5">
                    {d.severity === "Warning" || d.severity === "Error" ? (
                      <AlertTriangle size={13} className="text-amber-500 shrink-0 mt-0.5" />
                    ) : (
                      <Info
                        size={13}
                        style={{ color: "var(--ec-accent)" }}
                        className="shrink-0 mt-0.5"
                      />
                    )}
                    <span className="leading-snug">{formatted.message}</span>
                  </div>
                  {formatted.actionHint && (
                    <div
                      className="pl-5 text-[10px] leading-snug flex items-start gap-1"
                      style={{ color: "var(--ec-text-muted)" }}
                    >
                      <Lightbulb size={11} className="shrink-0 mt-0.5" style={{ color: "var(--ec-accent)" }} />
                      <span>
                        <strong>{t("diag.actionHint")}: </strong>
                        {formatted.actionHint}
                      </span>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* 3. Editable Physical Metadata with 3-Tier Provenance Badges & FAIR Provenance */}
      {dataset && (
        <section className="space-y-1.5 pt-1 border-t" style={{ borderColor: "var(--ec-border)" }}>
          <div className="flex items-center justify-between">
            <div
              className="text-[10px] font-semibold uppercase tracking-wider flex items-center gap-1"
              style={{ color: "var(--ec-text-muted)" }}
            >
              <span>{t("inspector.metadata")}</span>
              <HelpTooltip
                title={t("help.meta.paramSource.title")}
                definition={t("help.meta.paramSource.def")}
                physics={t("help.meta.paramSource.phys")}
                interpret={t("help.meta.paramSource.interp")}
                size={12}
              />
            </div>
            <span className="text-[10px] truncate max-w-[140px]" style={{ color: "var(--ec-text-muted)" }}>
              {dataset.metadata.instrument}
            </span>
          </div>

          <div className="space-y-1.5">
            <label className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1 min-w-0" style={{ color: "var(--ec-text-muted)" }}>
                <span className="truncate">{t("meta.activeMass")}</span>
                {renderSourceBadge("active_mass_g")}
              </span>
              <input
                type="number"
                step="0.1"
                value={
                  dataset.metadata.active_mass_g !== null
                    ? Number((dataset.metadata.active_mass_g * 1e3).toFixed(4))
                    : ""
                }
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  updateField("active_mass_g", Number.isFinite(v) ? v * 1e-3 : null);
                }}
                className="ec-input w-24 shrink-0"
              />
            </label>

            <label className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1 min-w-0" style={{ color: "var(--ec-text-muted)" }}>
                <span className="truncate">{t("meta.area")}</span>
                {renderSourceBadge("electrode_area_cm2")}
              </span>
              <input
                type="number"
                step="0.1"
                value={dataset.metadata.electrode_area_cm2 ?? ""}
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  updateField("electrode_area_cm2", Number.isFinite(v) ? v : null);
                }}
                className="ec-input w-24 shrink-0"
              />
            </label>

            <label className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1 min-w-0" style={{ color: "var(--ec-text-muted)" }}>
                <span className="truncate">{t("meta.appliedCurrent")}</span>
                {renderSourceBadge("applied_current_a")}
              </span>
              <input
                type="number"
                step="0.1"
                value={
                  dataset.metadata.applied_current_a !== null
                    ? Number((dataset.metadata.applied_current_a * 1e3).toFixed(4))
                    : ""
                }
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  updateField("applied_current_a", Number.isFinite(v) ? v * 1e-3 : null);
                }}
                className="ec-input w-24 shrink-0"
              />
            </label>

            <label className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1 min-w-0" style={{ color: "var(--ec-text-muted)" }}>
                <span className="truncate">{t("meta.scanRate")}</span>
                <HelpTooltip
                  title={t("help.cv.scanRate.title")}
                  definition={t("help.cv.scanRate.def")}
                  physics={t("help.cv.scanRate.phys")}
                  interpret={t("help.cv.scanRate.interp")}
                  size={11}
                />
                {renderSourceBadge("scan_rate_v_s")}
              </span>
              <input
                type="number"
                step="1"
                value={
                  dataset.metadata.scan_rate_v_s !== null
                    ? Number((dataset.metadata.scan_rate_v_s * 1e3).toFixed(4))
                    : ""
                }
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  updateField("scan_rate_v_s", Number.isFinite(v) ? v * 1e-3 : null);
                }}
                className="ec-input w-24 shrink-0"
              />
            </label>

            <label className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1 min-w-0" style={{ color: "var(--ec-text-muted)" }}>
                <span className="truncate">{t("meta.rs")}</span>
                {renderSourceBadge("uncompensated_r_ohm")}
              </span>
              <input
                type="number"
                step="0.1"
                value={dataset.metadata.uncompensated_r_ohm ?? ""}
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  updateField("uncompensated_r_ohm", Number.isFinite(v) ? v : null);
                }}
                className="ec-input w-24 shrink-0"
              />
            </label>

            {/* Read-only / Provenance-tagged Potential Window & EIS Summary */}
            {dataset.metadata.potential_min_v != null &&
              dataset.metadata.potential_max_v != null && (
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                    <span>{t("meta.potentialWindow")}</span>
                    {renderSourceBadge("potential_window")}
                  </span>
                  <span className="font-mono">
                    [{dataset.metadata.potential_min_v.toFixed(2)},{" "}
                    {dataset.metadata.potential_max_v.toFixed(2)}]
                  </span>
                </div>
              )}

            {dataset.metadata.eis_freq_min_hz != null &&
              dataset.metadata.eis_freq_max_hz != null && (
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                    <span>{t("meta.eisFreqRange")}</span>
                    {renderSourceBadge("eis_freq_range")}
                  </span>
                  <span className="font-mono">
                    {dataset.metadata.eis_freq_min_hz.toPrecision(2)}–
                    {dataset.metadata.eis_freq_max_hz.toPrecision(2)}
                  </span>
                </div>
              )}

            {dataset.metadata.eis_amplitude_v != null && (
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                  <span>{t("meta.eisAmplitude")}</span>
                  {renderSourceBadge("eis_amplitude_v")}
                </span>
                <span className="font-mono">
                  {(dataset.metadata.eis_amplitude_v * 1e3).toFixed(1)}
                </span>
              </div>
            )}

            {(dataset.metadata.ir_comp_method ||
              dataset.metadata.ir_comp_r_ohm != null ||
              dataset.metadata.ir_comp_pct != null) && (
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                  <span>{t("meta.irComp")}</span>
                  {renderSourceBadge("ir_comp_r_ohm") ?? renderSourceBadge("ir_comp_method")}
                </span>
                <span className="font-mono">
                  {[
                    dataset.metadata.ir_comp_method,
                    dataset.metadata.ir_comp_r_ohm != null
                      ? `${dataset.metadata.ir_comp_r_ohm.toFixed(2)} Ω`
                      : null,
                    dataset.metadata.ir_comp_pct != null
                      ? `${dataset.metadata.ir_comp_pct.toFixed(0)}%`
                      : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </div>
            )}

            {dataset.metadata.i_range && (
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                  <span>{t("meta.iRange")}</span>
                  {renderSourceBadge("i_range")}
                </span>
                <span className="font-mono">{dataset.metadata.i_range}</span>
              </div>
            )}

            {dataset.metadata.bandwidth && (
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                  <span>{t("meta.bandwidth")}</span>
                  {renderSourceBadge("bandwidth")}
                </span>
                <span className="font-mono">{dataset.metadata.bandwidth}</span>
              </div>
            )}

            {dataset.metadata.target_cycles != null && (
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                  <span>{t("meta.targetCycles")}</span>
                  {renderSourceBadge("target_cycles")}
                </span>
                <span className="font-mono">{dataset.metadata.target_cycles}</span>
              </div>
            )}

            <div
              className="text-[10px] font-mono break-all pt-1"
              style={{ color: "var(--ec-text-muted)" }}
            >
              {t("meta.sha256")}: {dataset.metadata.source_sha256.slice(0, 16) || "in-memory"}
            </div>
          </div>
        </section>
      )}
    </div>
  );
});
