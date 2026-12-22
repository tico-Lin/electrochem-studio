import React from "react";
import { AlertTriangle, CheckCircle2, Info, RefreshCw } from "lucide-react";
import { useI18n } from "../i18n";
import type { DatasetSummary, Diagnostic, PhysicalMetadata } from "../types/electrochem";
import type { AnalysisResultsBundle } from "./AnalysisWorkbench";

interface InspectorPanelProps {
  dataset: DatasetSummary | null;
  results: AnalysisResultsBundle;
  paramsDirty?: boolean;
  onUpdateMetadata: (meta: PhysicalMetadata) => void;
  onRecompute?: () => void;
  onJumpToGcdTable?: () => void;
}

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  dataset,
  results,
  paramsDirty = false,
  onUpdateMetadata,
  onRecompute,
  onJumpToGcdTable,
}) => {
  const { t } = useI18n();

  const allDiagnostics: Diagnostic[] = [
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

  const updateField = <K extends keyof PhysicalMetadata>(key: K, val: PhysicalMetadata[K]) => {
    if (!dataset) return;
    onUpdateMetadata({ ...dataset.metadata, [key]: val });
  };

  return (
    <div className="p-2.5 space-y-3 text-xs overflow-y-auto">
      {/* Parameters-Changed Recompute Banner */}
      {paramsDirty && onRecompute && (
        <div
          className="rounded-md border p-2 flex flex-col gap-1.5"
          style={{
            borderColor: "#F59E0B",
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

      {/* 1. Computed Metrics Section */}
      <section className="space-y-1.5">
        <div
          className="text-[10px] font-semibold uppercase tracking-wider"
          style={{ color: "var(--ec-text-muted)" }}
        >
          {t("inspector.metrics")}
        </div>

        {/* Dunn's Summary */}
        {results.dunn && (
          <div className="ec-panel-elevated rounded-md border p-2 space-y-1">
            <div className="font-semibold">
              {t("deck.cv.dunn")} (R² = {results.dunn.mean_r2.toFixed(4)})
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
          <div className="ec-panel-elevated rounded-md border p-2 space-y-1.5">
            {results.kinetics.map((g) => (
              <div key={g.group} className="space-y-0.5 font-mono text-[11px]">
                <div className="font-sans font-semibold">
                  {t("cv.peakGroup")} {g.group} · {g.recommended_model}
                </div>
                {g.b_anodic && (
                  <div>
                    b(+) = {g.b_anodic.b.toFixed(3)} (R²={g.b_anodic.r_squared.toFixed(4)})
                  </div>
                )}
                {g.randles_anodic && (
                  <div>
                    D(RS) = {g.randles_anodic.diffusion_coeff_cm2_s.toExponential(2)} cm²/s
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
          <div className="ec-panel-elevated rounded-md border p-2 font-mono text-[11px] space-y-0.5">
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
          <div className="ec-panel-elevated rounded-md border p-2 space-y-1.5">
            <div className="flex items-center justify-between gap-1">
              <span className="font-semibold">
                GCD ({results.gcd.cycles.length} {t("gcd.totalCycles")})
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
            <div className="max-h-48 overflow-y-auto">
              <table className="w-full text-[10px] font-mono">
                <thead className="sticky top-0 ec-panel-elevated">
                  <tr style={{ color: "var(--ec-text-muted)" }}>
                    <th className="text-left">#</th>
                    <th className="text-right">C_IEC</th>
                    <th className="text-right">CE%</th>
                    <th className="text-right">Ret%</th>
                    <th className="text-right">IR(mV)</th>
                  </tr>
                </thead>
                <tbody>
                  {results.gcd.cycles.map((c) => (
                    <tr key={c.cycle}>
                      <td>{c.cycle}</td>
                      <td className="text-right">{c.c_mass_iec_f_g.toFixed(1)}</td>
                      <td className="text-right">{c.coulombic_efficiency_pct.toFixed(1)}</td>
                      <td className="text-right">{c.retention_pct.toFixed(1)}</td>
                      <td className="text-right">{(c.ir_drop_v * 1e3).toFixed(1)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="text-[10px] font-mono" style={{ color: "var(--ec-text-muted)" }}>
              {t("gcd.retBaseBadge")}: #{results.gcd.retention_base_cycle} · E=
              {results.gcd.cycles[0].energy_wh_kg.toFixed(2)} Wh/kg · P=
              {results.gcd.cycles[0].power_w_kg.toFixed(1)} W/kg
            </div>
          </div>
        )}

        {/* EIS Lin-KK, Circuit Fit & DRT */}
        {results.linKk && (
          <div className="ec-panel-elevated rounded-md border p-2 font-mono text-[11px]">
            <span className="font-sans font-semibold">
              {results.linKk.is_valid ? t("eis.validKk") : t("eis.invalidKk")}
            </span>{" "}
            · RMS Re={results.linKk.rms_re_pct.toFixed(3)}%, Im=
            {results.linKk.rms_im_pct.toFixed(3)}%
          </div>
        )}
        {results.circuitFit && (
          <div className="ec-panel-elevated rounded-md border p-2 space-y-1">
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
          <div className="ec-panel-elevated rounded-md border p-2 font-mono text-[11px]">
            DRT: R_∞={results.drt.r_inf_ohm.toFixed(2)} Ω · {t("cv.peaksFound")}:{" "}
            {results.drt.peaks.length}
          </div>
        )}

        {/* LSV / Tafel */}
        {results.lsv && (
          <div className="ec-panel-elevated rounded-md border p-2 font-mono text-[11px] space-y-0.5">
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
          <div className="ec-panel-elevated rounded-md border p-2 font-mono text-[11px] space-y-0.5">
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

      {/* 2. Automated Physical Validity Diagnostics */}
      <section className="space-y-1.5">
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
          <div className="space-y-1">
            {allDiagnostics.map((d, idx) => (
              <div
                key={`${d.code}-${idx}`}
                className="ec-panel-elevated rounded border p-1.5 flex items-start gap-1.5 text-[11px]"
              >
                {d.severity === "Warning" || d.severity === "Error" ? (
                  <AlertTriangle size={13} className="text-amber-500 shrink-0 mt-0.5" />
                ) : (
                  <Info size={13} style={{ color: "var(--ec-accent)" }} className="shrink-0 mt-0.5" />
                )}
                <span>{d.message}</span>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 3. Editable Physical Metadata (including Applied Current in mA) & FAIR Provenance */}
      {dataset && (
        <section className="space-y-1.5 pt-1 border-t" style={{ borderColor: "var(--ec-border)" }}>
          <div
            className="text-[10px] font-semibold uppercase tracking-wider"
            style={{ color: "var(--ec-text-muted)" }}
          >
            {t("inspector.metadata")}
          </div>
          <div className="space-y-1.5">
            <label className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--ec-text-muted)" }}>{t("meta.activeMass")}</span>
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
                className="ec-input w-24"
              />
            </label>
            <label className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--ec-text-muted)" }}>{t("meta.area")}</span>
              <input
                type="number"
                step="0.1"
                value={dataset.metadata.electrode_area_cm2 ?? ""}
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  updateField("electrode_area_cm2", Number.isFinite(v) ? v : null);
                }}
                className="ec-input w-24"
              />
            </label>
            <label className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--ec-text-muted)" }}>{t("meta.appliedCurrent")}</span>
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
                className="ec-input w-24"
              />
            </label>
            <label className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--ec-text-muted)" }}>{t("meta.scanRate")}</span>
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
                className="ec-input w-24"
              />
            </label>
            <label className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--ec-text-muted)" }}>{t("meta.rs")}</span>
              <input
                type="number"
                step="0.1"
                value={dataset.metadata.uncompensated_r_ohm ?? ""}
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  updateField("uncompensated_r_ohm", Number.isFinite(v) ? v : null);
                }}
                className="ec-input w-24"
              />
            </label>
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
};
