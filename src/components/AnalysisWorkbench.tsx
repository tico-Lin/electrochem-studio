import React, { useEffect, useState } from "react";
import { ChevronDown, ChevronRight, Play } from "lucide-react";
import { useI18n } from "../i18n";
import type {
  CircuitFitResult,
  CvPeak,
  DatasetSummary,
  DrtResult,
  DunnResult,
  EcsaResult,
  GcdAnalysisResult,
  GittResult,
  GroupKineticsResult,
  LinKkResult,
  LsvTafelResult,
  RetentionBaseMode,
  TrasattiResult,
} from "../types/electrochem";

export type AnalysisTab = "cv" | "gcd" | "eis" | "lsv" | "transient";

export interface AnalysisResultsBundle {
  peaks: CvPeak[];
  dunn: DunnResult | null;
  kinetics: GroupKineticsResult[] | null;
  trasatti: TrasattiResult | null;
  ecsa: EcsaResult | null;
  gcd: GcdAnalysisResult | null;
  linKk: LinKkResult | null;
  circuitFit: CircuitFitResult | null;
  drt: DrtResult | null;
  lsv: LsvTafelResult | null;
  gitt: GittResult | null;
}

export interface GcdRunConfig {
  irMode: "Auto" | "ForcedLinear" | "Traditional";
  smoothWin: number;
  retentionBaseMode: RetentionBaseMode;
  retentionCustomCycle: number | null;
}

interface AnalysisWorkbenchProps {
  activeTab: AnalysisTab;
  onChangeTab: (tab: AnalysisTab) => void;
  activeDataset: DatasetSummary | null;
  selectedCvCount: number;
  busy: boolean;
  results: AnalysisResultsBundle;
  recomputeSignal?: number;
  onCvAutoPeaks: () => void;
  onCvDunn: (gridPoints: number, smoothWindow: number) => void;
  onCvKinetics: (params: {
    n_electrons: number;
    temperature_k: number;
    electrode_area_cm2: number;
    concentration_mol_cm3: number;
    use_baseline_corrected: boolean;
  }) => void;
  onCvTrasattiEcsa: () => void;
  onGcdAnalyze: (cfg: GcdRunConfig) => void;
  onEisLinKk: () => void;
  onEisFit: (circuit: string) => void;
  onEisDrt: (lambda: number) => void;
  onLsvAnalyze: (eqPotential: number, irFrac: number, rsOhm: number) => void;
  onGittAnalyze: (molarVol: number, molarMass: number) => void;
}

export const AnalysisWorkbench: React.FC<AnalysisWorkbenchProps> = ({
  activeTab,
  onChangeTab,
  activeDataset,
  selectedCvCount,
  busy,
  results,
  recomputeSignal = 0,
  onCvAutoPeaks,
  onCvDunn,
  onCvKinetics,
  onCvTrasattiEcsa,
  onGcdAnalyze,
  onEisLinKk,
  onEisFit,
  onEisDrt,
  onLsvAnalyze,
  onGittAnalyze,
}) => {
  const { t } = useI18n();
  const [showAdv, setShowAdv] = useState(false);

  // CV parameters
  const [nElectrons, setNElectrons] = useState(1);
  const [concMolCm3, setConcMolCm3] = useState(1e-6);
  const [useBaseline, setUseBaseline] = useState(true);
  const [dunnGrid, setDunnGrid] = useState(200);

  // GCD parameters (default MaxFirst5 to avoid initial activation distortion)
  const [irMode, setIrMode] = useState<"Auto" | "ForcedLinear" | "Traditional">("Auto");
  const [dqdvSmooth, setDqdvSmooth] = useState(11);
  const [retentionBaseMode, setRetentionBaseMode] = useState<RetentionBaseMode>("max_first5");
  const [retentionCustomCycle, setRetentionCustomCycle] = useState<number>(1);

  // EIS parameters
  const [circuitExpr, setCircuitExpr] = useState("R0-p(Q1,R1-W1)");
  const [drtLambda, setDrtLambda] = useState(0.01);

  // LSV parameters — synchronized with activeDataset whenever file or Rs metadata changes
  const [eqPotential, setEqPotential] = useState(1.23);
  const [irFrac, setIrFrac] = useState(100);
  const [manualRs, setManualRs] = useState(
    activeDataset?.metadata.uncompensated_r_ohm ?? 5.0
  );

  // GITT parameters
  const [molarVol, setMolarVol] = useState(30.0);
  const [molarMass, setMolarMass] = useState(100.0);

  // Sync manualRs whenever active dataset or its uncompensated_r_ohm metadata changes
  useEffect(() => {
    setManualRs(activeDataset?.metadata.uncompensated_r_ohm ?? 5.0);
  }, [activeDataset?.id, activeDataset?.metadata.uncompensated_r_ohm]);

  // Respond to one-click Recompute triggered from InspectorPanel after metadata edits
  useEffect(() => {
    if (recomputeSignal <= 0 || !activeDataset) return;
    if (activeTab === "gcd") {
      onGcdAnalyze({
        irMode,
        smoothWin: dqdvSmooth,
        retentionBaseMode,
        retentionCustomCycle: retentionBaseMode === "custom_cycle" ? retentionCustomCycle : null,
      });
    } else if (activeTab === "lsv") {
      onLsvAnalyze(eqPotential, irFrac / 100, manualRs);
    } else if (activeTab === "transient") {
      onGittAnalyze(molarVol, molarMass);
    } else if (activeTab === "eis") {
      onEisFit(circuitExpr);
    } else if (activeTab === "cv") {
      if (results.peaks.length >= 2) {
        onCvKinetics({
          n_electrons: nElectrons,
          temperature_k: activeDataset.metadata.temperature_k ?? 298.15,
          electrode_area_cm2: activeDataset.metadata.electrode_area_cm2 ?? 1.0,
          concentration_mol_cm3: concMolCm3,
          use_baseline_corrected: useBaseline,
        });
      } else if (selectedCvCount >= 2) {
        onCvDunn(dunnGrid, 11);
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recomputeSignal]);

  const tabs: { id: AnalysisTab; label: string }[] = [
    { id: "cv", label: t("analysis.cv") },
    { id: "gcd", label: t("analysis.gcd") },
    { id: "eis", label: t("analysis.eis") },
    { id: "lsv", label: t("analysis.lsv") },
    { id: "transient", label: t("analysis.transient") },
  ];

  return (
    <div className="flex flex-col gap-2.5 p-2.5 text-xs">
      {/* Module Selector Pills */}
      <div className="flex flex-wrap gap-1">
        {tabs.map((tb) => (
          <button
            key={tb.id}
            type="button"
            onClick={() => onChangeTab(tb.id)}
            className={`ec-btn !px-2 !py-1 !text-[11px] ${
              activeTab === tb.id ? "ec-btn-primary" : ""
            }`}
          >
            {tb.label}
          </button>
        ))}
      </div>

      {/* CV & Kinetics Controls */}
      {activeTab === "cv" && (
        <div className="space-y-2">
          <div className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
            {t("cv.selectedCurves")}: <strong>{selectedCvCount}</strong> · {t("cv.peaksFound")}:{" "}
            <strong>{results.peaks.length}</strong>
          </div>
          <div className="grid grid-cols-1 gap-1.5">
            <button
              type="button"
              disabled={busy || selectedCvCount === 0}
              onClick={onCvAutoPeaks}
              className="ec-btn w-full justify-start"
            >
              <Play size={13} />
              {t("cv.autoPeaks")}
            </button>
            <button
              type="button"
              disabled={busy || selectedCvCount < 2}
              onClick={() => onCvDunn(dunnGrid, 11)}
              className="ec-btn ec-btn-primary w-full justify-start"
            >
              <Play size={13} />
              {t("cv.runDunn")}
            </button>
            <button
              type="button"
              disabled={busy || results.peaks.length < 2}
              onClick={() =>
                onCvKinetics({
                  n_electrons: nElectrons,
                  temperature_k: activeDataset?.metadata.temperature_k ?? 298.15,
                  electrode_area_cm2: activeDataset?.metadata.electrode_area_cm2 ?? 1.0,
                  concentration_mol_cm3: concMolCm3,
                  use_baseline_corrected: useBaseline,
                })
              }
              className="ec-btn w-full justify-start"
            >
              <Play size={13} />
              {t("cv.runKinetics")}
            </button>
            <button
              type="button"
              disabled={busy || selectedCvCount < 2}
              onClick={onCvTrasattiEcsa}
              className="ec-btn w-full justify-start"
            >
              <Play size={13} />
              {t("cv.runTrasatti")}
            </button>
          </div>

          {/* Progressive Disclosure Advanced Kinetics */}
          <button
            type="button"
            onClick={() => setShowAdv((s) => !s)}
            className="flex items-center gap-1 text-[11px] font-medium cursor-pointer pt-1"
            style={{ color: "var(--ec-text-muted)" }}
          >
            {showAdv ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
            {t("inspector.advanced")}
          </button>
          {showAdv && (
            <div className="space-y-1.5 pl-2 border-l" style={{ borderColor: "var(--ec-border)" }}>
              <label className="flex items-center justify-between gap-2">
                <span>{t("cv.electrons")}</span>
                <input
                  type="number"
                  min={1}
                  max={6}
                  value={nElectrons}
                  onChange={(e) => setNElectrons(Number(e.target.value) || 1)}
                  className="ec-input w-20"
                />
              </label>
              <label className="flex items-center justify-between gap-2">
                <span>C (mol/cm³)</span>
                <input
                  type="number"
                  step="1e-7"
                  value={concMolCm3}
                  onChange={(e) => setConcMolCm3(Number(e.target.value) || 1e-6)}
                  className="ec-input w-24"
                />
              </label>
              <label className="flex items-center justify-between gap-2">
                <span>{t("cv.dunnGridPts")}</span>
                <input
                  type="number"
                  min={50}
                  max={1000}
                  value={dunnGrid}
                  onChange={(e) => setDunnGrid(Number(e.target.value) || 200)}
                  className="ec-input w-20"
                />
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={useBaseline}
                  onChange={(e) => setUseBaseline(e.target.checked)}
                />
                <span>{t("cv.baselineSub")}</span>
              </label>
            </div>
          )}
        </div>
      )}

      {/* GCD & Battery Controls (with Retention Reference Mode) */}
      {activeTab === "gcd" && (
        <div className="space-y-2">
          <label className="block">
            <span className="text-[11px] block mb-1" style={{ color: "var(--ec-text-muted)" }}>
              {t("gcd.irMode")}
            </span>
            <select
              value={irMode}
              onChange={(e) =>
                setIrMode(e.target.value as "Auto" | "ForcedLinear" | "Traditional")
              }
              className="ec-input w-full"
            >
              <option value="Auto">{t("gcd.irAuto")}</option>
              <option value="ForcedLinear">{t("gcd.irLinear")}</option>
              <option value="Traditional">{t("gcd.irTrad")}</option>
            </select>
          </label>
          <label className="block">
            <span className="text-[11px] block mb-1" style={{ color: "var(--ec-text-muted)" }}>
              {t("gcd.retentionBase")}
            </span>
            <select
              value={retentionBaseMode}
              onChange={(e) => setRetentionBaseMode(e.target.value as RetentionBaseMode)}
              className="ec-input w-full"
            >
              <option value="max_first5">{t("gcd.retMaxFirst5")}</option>
              <option value="cycle1">{t("gcd.retCycle1")}</option>
              <option value="custom_cycle">{t("gcd.retCustom")}</option>
            </select>
          </label>
          {retentionBaseMode === "custom_cycle" && (
            <label className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--ec-text-muted)" }}>{t("gcd.retCustom")}</span>
              <input
                type="number"
                min={1}
                value={retentionCustomCycle}
                onChange={(e) => setRetentionCustomCycle(Math.max(1, Number(e.target.value) || 1))}
                className="ec-input w-20"
              />
            </label>
          )}
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>dQ/dV Savitzky-Golay</span>
            <input
              type="number"
              min={5}
              max={51}
              step={2}
              value={dqdvSmooth}
              onChange={(e) => setDqdvSmooth(Number(e.target.value) || 11)}
              className="ec-input w-20"
            />
          </label>
          <button
            type="button"
            disabled={busy || !activeDataset}
            onClick={() =>
              onGcdAnalyze({
                irMode,
                smoothWin: dqdvSmooth,
                retentionBaseMode,
                retentionCustomCycle:
                  retentionBaseMode === "custom_cycle" ? retentionCustomCycle : null,
              })
            }
            className="ec-btn ec-btn-primary w-full"
          >
            <Play size={13} />
            {t("gcd.run")}
          </button>
        </div>
      )}

      {/* EIS / DRT Controls */}
      {activeTab === "eis" && (
        <div className="space-y-2">
          <label className="block">
            <span className="text-[11px] block mb-1" style={{ color: "var(--ec-text-muted)" }}>
              {t("eis.circuitExpr")}
            </span>
            <select
              value={circuitExpr}
              onChange={(e) => setCircuitExpr(e.target.value)}
              className="ec-input w-full mb-1"
            >
              <option value="R0-p(C1,R1)">{t("eis.presetRandles")}</option>
              <option value="R0-p(Q1,R1-W1)">{t("eis.presetRandlesWarburg")}</option>
              <option value="R0-p(Q1,R1)-p(Q2,R2)">{t("eis.presetDual")}</option>
            </select>
            <input
              type="text"
              value={circuitExpr}
              onChange={(e) => setCircuitExpr(e.target.value)}
              className="ec-input w-full font-mono"
              placeholder="R0-p(Q1,R1-W1)"
            />
          </label>
          <div className="grid grid-cols-1 gap-1.5">
            <button
              type="button"
              disabled={busy || !activeDataset}
              onClick={onEisLinKk}
              className="ec-btn w-full"
            >
              <Play size={13} />
              {t("eis.linKk")}
            </button>
            <button
              type="button"
              disabled={busy || !activeDataset}
              onClick={() => onEisFit(circuitExpr)}
              className="ec-btn ec-btn-primary w-full"
            >
              <Play size={13} />
              {t("eis.fitCircuit")}
            </button>
          </div>
          <label className="flex items-center justify-between gap-2 pt-1">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("eis.drtLambda")}</span>
            <input
              type="number"
              step="0.005"
              min={1e-6}
              value={drtLambda}
              onChange={(e) => setDrtLambda(Number(e.target.value) || 0.01)}
              className="ec-input w-24"
            />
          </label>
          <button
            type="button"
            disabled={busy || !activeDataset}
            onClick={() => onEisDrt(drtLambda)}
            className="ec-btn w-full"
          >
            <Play size={13} />
            {t("eis.runDrt")}
          </button>
        </div>
      )}

      {/* LSV / Tafel Controls */}
      {activeTab === "lsv" && (
        <div className="space-y-2">
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("lsv.eqPotential")}</span>
            <input
              type="number"
              step="0.01"
              value={eqPotential}
              onChange={(e) => setEqPotential(Number(e.target.value))}
              className="ec-input w-24"
            />
          </label>
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("meta.rs")}</span>
            <input
              type="number"
              step="0.1"
              value={manualRs}
              onChange={(e) => setManualRs(Number(e.target.value))}
              className="ec-input w-24"
            />
          </label>
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("lsv.irFrac")}</span>
            <input
              type="number"
              min={0}
              max={100}
              value={irFrac}
              onChange={(e) => setIrFrac(Number(e.target.value))}
              className="ec-input w-24"
            />
          </label>
          <button
            type="button"
            disabled={busy || !activeDataset}
            onClick={() => onLsvAnalyze(eqPotential, irFrac / 100, manualRs)}
            className="ec-btn ec-btn-primary w-full"
          >
            <Play size={13} />
            {t("lsv.run")}
          </button>
        </div>
      )}

      {/* GITT / Transient Controls */}
      {activeTab === "transient" && (
        <div className="space-y-2">
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("transient.molarVol")}</span>
            <input
              type="number"
              step="1"
              value={molarVol}
              onChange={(e) => setMolarVol(Number(e.target.value) || 30)}
              className="ec-input w-24"
            />
          </label>
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("transient.molarMass")}</span>
            <input
              type="number"
              step="1"
              value={molarMass}
              onChange={(e) => setMolarMass(Number(e.target.value) || 100)}
              className="ec-input w-24"
            />
          </label>
          <button
            type="button"
            disabled={busy || !activeDataset}
            onClick={() => onGittAnalyze(molarVol, molarMass)}
            className="ec-btn ec-btn-primary w-full"
          >
            <Play size={13} />
            {t("transient.runGitt")}
          </button>
        </div>
      )}
    </div>
  );
};
