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
  EisCircuitRecommendation,
  EisInitialGuessResult,
  GcdAnalysisResult,
  GcdNormBasis,
  GittResult,
  GroupKineticsResult,
  LinKkResult,
  LsvTafelResult,
  PhysicalMetadata,
  RetentionBaseMode,
  TrasattiResult,
} from "../types/electrochem";
import { CircuitPuzzleBuilder } from "./CircuitPuzzleBuilder";
import { HelpTooltip } from "./HelpTooltip";

/** Smart default normalization basis: pick `area` if active_mass_g is missing or non-positive. */
export function defaultGcdNormBasis(meta?: PhysicalMetadata | null): GcdNormBasis {
  if (!meta) return "mass";
  const hasMass = typeof meta.active_mass_g === "number" && meta.active_mass_g > 0;
  const hasArea = typeof meta.electrode_area_cm2 === "number" && meta.electrode_area_cm2 > 0;
  if (!hasMass && hasArea) return "area";
  if (!hasMass) return "area";
  return "mass";
}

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

export interface CvKineticsParamsInput {
  n_electrons: number;
  temperature_k: number;
  electrode_area_cm2: number;
  concentration_mol_cm3: number;
  use_baseline_corrected: boolean;
}

export interface CvPeakSearchInput {
  eMinV: number | null;
  eMaxV: number | null;
  minPeakDistanceMv: number | null;
}

interface AnalysisWorkbenchProps {
  activeTab: AnalysisTab;
  onChangeTab: (tab: AnalysisTab) => void;
  activeDataset: DatasetSummary | null;
  selectedCvCount: number;
  busy: boolean;
  results: AnalysisResultsBundle;
  gcdNormBasis?: GcdNormBasis;
  onChangeGcdNormBasis?: (basis: GcdNormBasis) => void;
  recomputeSignal?: number;
  eisUndoSignal?: number;
  eisCircuitExpr?: string;
  onChangeEisCircuitExpr?: (expr: string) => void;
  eisRecommendation?: EisCircuitRecommendation | null;
  eisInitialGuess?: EisInitialGuessResult | null;
  onCvAutoPeaks: (searchOpts?: CvPeakSearchInput) => void;
  onCvDunn: (gridPoints: number, smoothWindow: number) => void;
  onCvKinetics: (params: CvKineticsParamsInput) => void;
  onCvTrasattiEcsa: () => void;
  onGcdAnalyze: (cfg: GcdRunConfig) => void;
  onEisLinKk: () => void;
  onEisRecommend?: () => void;
  onEisEstimateGuess?: (circuit: string) => void;
  onEisFit: (circuit: string, initialGuess?: number[]) => void;
  onEisDrt: (lambda: number) => void;
  onLsvAnalyze: (eqPotential: number, irFrac: number, rsOhm: number) => void;
  onGittAnalyze: (molarVol: number, molarMass: number) => void;
}

export const AnalysisWorkbench: React.FC<AnalysisWorkbenchProps> = React.memo(({
  activeTab,
  onChangeTab,
  activeDataset,
  selectedCvCount,
  busy,
  results,
  gcdNormBasis = "mass",
  onChangeGcdNormBasis,
  recomputeSignal = 0,
  eisUndoSignal = 0,
  eisCircuitExpr,
  onChangeEisCircuitExpr,
  eisRecommendation = null,
  eisInitialGuess = null,
  onCvAutoPeaks,
  onCvDunn,
  onCvKinetics,
  onCvTrasattiEcsa,
  onGcdAnalyze,
  onEisLinKk,
  onEisRecommend,
  onEisEstimateGuess,
  onEisFit,
  onEisDrt,
  onLsvAnalyze,
  onGittAnalyze,
}) => {
  const { t } = useI18n();
  const [showAdv, setShowAdv] = useState(false);

  // CV parameters + optional single-cycle peak search window & min peak distance
  const [nElectrons, setNElectrons] = useState(1);
  const [concMolCm3, setConcMolCm3] = useState(1e-6);
  const [useBaseline, setUseBaseline] = useState(true);
  const [dunnGrid, setDunnGrid] = useState(200);
  const [peakEMin, setPeakEMin] = useState<string>("");
  const [peakEMax, setPeakEMax] = useState<string>("");
  const [peakMinDistMv, setPeakMinDistMv] = useState<string>("50");

  // GCD parameters (default MaxFirst5 to avoid initial activation distortion)
  const [irMode, setIrMode] = useState<"Auto" | "ForcedLinear" | "Traditional">("Auto");
  const [dqdvSmooth, setDqdvSmooth] = useState(11);
  const [retentionBaseMode, setRetentionBaseMode] = useState<RetentionBaseMode>("max_first5");
  const [retentionCustomCycle, setRetentionCustomCycle] = useState<number>(1);

  // EIS parameters (supports controlled or uncontrolled circuitExpr)
  const [localCircuitExpr, setLocalCircuitExpr] = useState("R0-p(Q1,R1-W1)");
  const circuitExpr = eisCircuitExpr ?? localCircuitExpr;
  const setCircuitExpr = (next: string) => {
    setLocalCircuitExpr(next);
    onChangeEisCircuitExpr?.(next);
  };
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
      onEisFit(circuitExpr, eisInitialGuess?.values);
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
      {/* Module Selector Segmented Strip */}
      <div className="ec-segmented w-full flex-wrap">
        {tabs.map((tb) => {
          const active = activeTab === tb.id;
          return (
            <button
              key={tb.id}
              type="button"
              onClick={() => onChangeTab(tb.id)}
              className="flex-1 min-w-fit rounded-md px-2 py-1 text-[11px] font-medium cursor-pointer transition-colors"
              style={
                active
                  ? {
                      backgroundColor: "var(--ec-surface-elevated)",
                      color: "var(--ec-text)",
                    }
                  : { color: "var(--ec-text-muted)" }
              }
            >
              {tb.label}
            </button>
          );
        })}
      </div>

      {/* CV & Kinetics Controls */}
      {activeTab === "cv" && (
        <div className="space-y-2">
          <div className="flex items-center justify-between text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
            <span>
              {t("cv.selectedCurves")}: <strong>{selectedCvCount}</strong> · {t("cv.peaksFound")}:{" "}
              <strong>{results.peaks.length}</strong>
            </span>
            <HelpTooltip
              title={t("help.cv.peaks.title")}
              definition={t("help.cv.peaks.def")}
              physics={t("help.cv.peaks.phys")}
              interpret={t("help.cv.peaks.interp")}
            />
          </div>
          {/* Optional Single-Cycle Peak Search Window & Minimum Distance */}
          <div className="ec-surface-soft p-2.5 space-y-1.5">
            <div className="text-[10px] font-semibold" style={{ color: "var(--ec-text-muted)" }}>
              {t("cv.searchWindowTitle")}
            </div>
            <div className="grid grid-cols-3 gap-1">
              <label className="block">
                <span className="text-[9px] block" style={{ color: "var(--ec-text-muted)" }}>
                  E_min (V)
                </span>
                <input
                  type="number"
                  step="0.05"
                  data-testid="cv-peak-emin-input"
                  value={peakEMin}
                  onChange={(e) => setPeakEMin(e.target.value)}
                  placeholder="auto"
                  className="ec-input w-full !py-0.5 !px-1 !text-[10px]"
                />
              </label>
              <label className="block">
                <span className="text-[9px] block" style={{ color: "var(--ec-text-muted)" }}>
                  E_max (V)
                </span>
                <input
                  type="number"
                  step="0.05"
                  data-testid="cv-peak-emax-input"
                  value={peakEMax}
                  onChange={(e) => setPeakEMax(e.target.value)}
                  placeholder="auto"
                  className="ec-input w-full !py-0.5 !px-1 !text-[10px]"
                />
              </label>
              <label className="block">
                <span className="text-[9px] block" style={{ color: "var(--ec-text-muted)" }}>
                  {t("cv.minPeakDistMv")}
                </span>
                <input
                  type="number"
                  step="10"
                  min={0}
                  data-testid="cv-peak-mindist-input"
                  value={peakMinDistMv}
                  onChange={(e) => setPeakMinDistMv(e.target.value)}
                  className="ec-input w-full !py-0.5 !px-1 !text-[10px]"
                />
              </label>
            </div>
          </div>
          <div className="grid grid-cols-1 gap-1.5">
            <button
              type="button"
              disabled={busy || selectedCvCount === 0}
              onClick={() => {
                const eMinV = peakEMin.trim() === "" ? null : Number(peakEMin);
                const eMaxV = peakEMax.trim() === "" ? null : Number(peakEMax);
                const minDist = peakMinDistMv.trim() === "" ? null : Number(peakMinDistMv);
                onCvAutoPeaks({
                  eMinV: eMinV !== null && Number.isFinite(eMinV) ? eMinV : null,
                  eMaxV: eMaxV !== null && Number.isFinite(eMaxV) ? eMaxV : null,
                  minPeakDistanceMv: minDist !== null && Number.isFinite(minDist) ? minDist : null,
                });
              }}
              className="ec-btn w-full justify-start"
            >
              <Play size={13} />
              {t("cv.autoPeaks")}
            </button>
            <div className="flex items-center gap-1">
              <button
                type="button"
                disabled={busy || selectedCvCount < 2}
                onClick={() => onCvDunn(dunnGrid, 11)}
                className="ec-btn ec-btn-primary flex-1 justify-start"
              >
                <Play size={13} />
                {t("cv.runDunn")}
              </button>
              <HelpTooltip
                title={t("help.cv.dunn.title")}
                definition={t("help.cv.dunn.def")}
                physics={t("help.cv.dunn.phys")}
                interpret={t("help.cv.dunn.interp")}
              />
            </div>
            <div className="flex items-center gap-1">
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
                className="ec-btn flex-1 justify-start"
              >
                <Play size={13} />
                {t("cv.runKinetics")}
              </button>
              <HelpTooltip
                title={t("help.cv.bValue.title")}
                definition={t("help.cv.bValue.def")}
                physics={t("help.cv.bValue.phys")}
                interpret={t("help.cv.bValue.interp")}
              />
              <HelpTooltip
                title={t("help.cv.randles.title")}
                definition={t("help.cv.randles.def")}
                physics={t("help.cv.randles.phys")}
                interpret={t("help.cv.randles.interp")}
              />
            </div>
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

      {/* GCD & Battery Controls (with Normalization Basis Toggle, Retention Reference Mode & HelpTooltips) */}
      {activeTab === "gcd" && (
        <div className="space-y-2">
          {onChangeGcdNormBasis && (
            <div
              data-testid="gcd-norm-toggle"
              className="ec-surface-soft p-2.5 space-y-1.5"
            >
              <div className="text-[10px] font-semibold" style={{ color: "var(--ec-text-muted)" }}>
                {t("gcd.normBasisLabel")}
              </div>
              <div className="grid grid-cols-2 gap-1">
                <button
                  type="button"
                  data-testid="gcd-norm-mass-btn"
                  aria-pressed={gcdNormBasis === "mass"}
                  onClick={() => onChangeGcdNormBasis("mass")}
                  className={`ec-btn !py-1 !text-[11px] justify-center ${
                    gcdNormBasis === "mass" ? "ec-btn-primary" : ""
                  }`}
                >
                  {t("gcd.normMass")}
                </button>
                <button
                  type="button"
                  data-testid="gcd-norm-area-btn"
                  aria-pressed={gcdNormBasis === "area"}
                  onClick={() => onChangeGcdNormBasis("area")}
                  className={`ec-btn !py-1 !text-[11px] justify-center ${
                    gcdNormBasis === "area" ? "ec-btn-primary" : ""
                  }`}
                >
                  {t("gcd.normArea")}
                </button>
              </div>
            </div>
          )}
          <div className="block">
            <div className="flex items-center justify-between mb-1">
              <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("gcd.irMode")}
              </span>
              <HelpTooltip
                title={t("help.gcd.irDrop.title")}
                definition={t("help.gcd.irDrop.def")}
                physics={t("help.gcd.irDrop.phys")}
                interpret={t("help.gcd.irDrop.interp")}
              />
            </div>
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
          </div>
          <div className="block">
            <div className="flex items-center justify-between mb-1">
              <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("gcd.retentionBase")}
              </span>
              <HelpTooltip
                title={t("help.gcd.retentionBase.title")}
                definition={t("help.gcd.retentionBase.def")}
                physics={t("help.gcd.retentionBase.phys")}
                interpret={t("help.gcd.retentionBase.interp")}
              />
            </div>
            <select
              value={retentionBaseMode}
              onChange={(e) => setRetentionBaseMode(e.target.value as RetentionBaseMode)}
              className="ec-input w-full"
            >
              <option value="max_first5">{t("gcd.retMaxFirst5")}</option>
              <option value="cycle1">{t("gcd.retCycle1")}</option>
              <option value="custom_cycle">{t("gcd.retCustom")}</option>
            </select>
          </div>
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
          <div className="flex items-center gap-1">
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
              className="ec-btn ec-btn-primary flex-1"
            >
              <Play size={13} />
              {t("gcd.run")}
            </button>
            <HelpTooltip
              title={t("help.gcd.capacitance.title")}
              definition={t("help.gcd.capacitance.def")}
              physics={t("help.gcd.capacitance.phys")}
              interpret={t("help.gcd.capacitance.interp")}
            />
            <HelpTooltip
              title={t("help.gcd.ce.title")}
              definition={t("help.gcd.ce.def")}
              physics={t("help.gcd.ce.phys")}
              interpret={t("help.gcd.ce.interp")}
            />
          </div>
        </div>
      )}

      {/* EIS / Puzzle Equivalent Circuit Builder / DRT Controls */}
      {activeTab === "eis" && (
        <div className="space-y-2">
          <div className="flex items-center gap-1">
            <button
              type="button"
              disabled={busy || !activeDataset}
              onClick={onEisLinKk}
              className="ec-btn flex-1"
            >
              <Play size={13} />
              {t("eis.linKk")}
            </button>
            <HelpTooltip
              title={t("help.eis.linKk.title")}
              definition={t("help.eis.linKk.def")}
              physics={t("help.eis.linKk.phys")}
              interpret={t("help.eis.linKk.interp")}
            />
          </div>

          <CircuitPuzzleBuilder
            circuitExpr={circuitExpr}
            onChangeCircuit={setCircuitExpr}
            busy={busy}
            hasDataset={Boolean(activeDataset)}
            undoTrigger={eisUndoSignal}
            recommendation={eisRecommendation}
            initialGuess={eisInitialGuess}
            onAutoRecommend={onEisRecommend}
            onAutoGuess={onEisEstimateGuess}
          />

          <button
            type="button"
            data-testid="eis-primary-fit-btn"
            disabled={busy || !activeDataset}
            onClick={() => onEisFit(circuitExpr, eisInitialGuess?.values)}
            className="ec-btn ec-btn-primary w-full"
          >
            <Play size={13} />
            {eisInitialGuess ? t("eisPuzzle.applyGuessFit") : t("eis.fitCircuit")}
          </button>

          <label className="flex items-center justify-between gap-2 pt-1">
            <span className="inline-flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
              {t("eis.drtLambda")}
              <HelpTooltip
                title={t("help.eis.drt.title")}
                definition={t("help.eis.drt.def")}
                physics={t("help.eis.drt.phys")}
                interpret={t("help.eis.drt.interp")}
              />
            </span>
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
});
