import { useCallback, useEffect, useMemo, useState } from "react";
import { backend, isTauriRuntime, pickSavePathNative } from "../api/bridge";
import type {
  AnalysisResultsBundle,
  AnalysisTab,
  CvKineticsParamsInput,
  GcdRunConfig,
} from "../components/AnalysisWorkbench";
import { defaultSubTabForModule } from "../components/PlotDeck";
import {
  captureActiveViewPngBase64,
  captureActiveViewSvg,
  triggerBrowserDownload,
} from "../utils/chartExport";
import type {
  BatchExportReport,
  CvPeak,
  DatasetSummary,
  Diagnostic,
  EisCircuitRecommendation,
  EisInitialGuessResult,
  ExportFormat,
  PublicationPreset,
  WysiwygFormat,
} from "../types/electrochem";

export const EMPTY_RESULTS: AnalysisResultsBundle = {
  peaks: [],
  dunn: null,
  kinetics: null,
  trasatti: null,
  ecsa: null,
  gcd: null,
  linKk: null,
  circuitFit: null,
  drt: null,
  lsv: null,
  gitt: null,
};

export function hasAnyComputedResult(r: AnalysisResultsBundle): boolean {
  return Boolean(
    r.dunn ||
      r.kinetics?.length ||
      r.trasatti ||
      r.ecsa ||
      r.gcd ||
      r.linKk ||
      r.circuitFit ||
      r.drt ||
      r.lsv ||
      r.gitt
  );
}

export function collectDiagnostics(
  dataset: DatasetSummary | null,
  results: AnalysisResultsBundle
): Diagnostic[] {
  return [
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
}

export interface UseAnalysisRunnerOptions {
  activeDataset: DatasetSummary | null;
  activeId: string | null;
  cvTargetIds: string[];
  cvCycleMap: Record<string, number>;
  xCol: string;
  yCol: string;
  runSafe: (fn: () => Promise<void>) => Promise<void>;
  onFocusPlot?: () => void;
  onSaveKineticsParams?: (p: CvKineticsParamsInput) => void;
}

export function useAnalysisRunner({
  activeDataset,
  activeId,
  cvTargetIds,
  cvCycleMap,
  xCol,
  yCol,
  runSafe,
  onFocusPlot,
  onSaveKineticsParams,
}: UseAnalysisRunnerOptions) {
  const [analysisTab, setAnalysisTab] = useState<AnalysisTab>("cv");
  const [activeSubTab, setActiveSubTab] = useState<string>("raw");
  const [resultsByDataset, setResultsByDataset] = useState<Record<string, AnalysisResultsBundle>>(
    {}
  );
  const [eisCircuitByDataset, setEisCircuitByDataset] = useState<Record<string, string>>({});
  const [eisRecByDataset, setEisRecByDataset] = useState<
    Record<string, EisCircuitRecommendation | null>
  >({});
  const [eisGuessByDataset, setEisGuessByDataset] = useState<
    Record<string, EisInitialGuessResult | null>
  >({});
  const [paramsDirtyByDataset, setParamsDirtyByDataset] = useState<Record<string, boolean>>({});
  const [recomputeSignal, setRecomputeSignal] = useState(0);
  const [eisUndoSignal, setEisUndoSignal] = useState(0);

  const results: AnalysisResultsBundle = useMemo(
    () => (activeId ? resultsByDataset[activeId] ?? EMPTY_RESULTS : EMPTY_RESULTS),
    [activeId, resultsByDataset]
  );

  const activeEisCircuit = activeId
    ? eisCircuitByDataset[activeId] ?? "R0-p(Q1,R1-W1)"
    : "R0-p(Q1,R1-W1)";
  const activeEisRec = activeId ? eisRecByDataset[activeId] ?? null : null;
  const activeEisGuess = activeId ? eisGuessByDataset[activeId] ?? null : null;
  const activeParamsDirty = activeId ? Boolean(paramsDirtyByDataset[activeId]) : false;

  const activeDiagnostics = useMemo(
    () => collectDiagnostics(activeDataset, results),
    [activeDataset, results]
  );

  const diagnosticAlertLevel: "error" | "warning" | null = useMemo(() => {
    if (activeDiagnostics.some((d) => d.severity === "Error")) return "error";
    if (activeDiagnostics.some((d) => d.severity === "Warning") || activeParamsDirty) {
      return "warning";
    }
    return null;
  }, [activeDiagnostics, activeParamsDirty]);

  // Auto-select technique-appropriate tab when active dataset switches
  useEffect(() => {
    if (!activeDataset) return;
    const tech = activeDataset.metadata.technique;
    let nextTab: AnalysisTab = "cv";
    if (tech === "CV") nextTab = "cv";
    else if (tech === "GCD") nextTab = "gcd";
    else if (tech === "PEIS" || tech === "GEIS" || tech === "MottSchottky") nextTab = "eis";
    else if (tech === "LSV") nextTab = "lsv";
    else if (tech === "GITT" || tech === "PITT" || tech === "CA" || tech === "CP" || tech === "OCV")
      nextTab = "transient";
    setAnalysisTab(nextTab);
    setActiveSubTab(defaultSubTabForModule(nextTab));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeDataset?.id]);

  const updateResultsForIds = useCallback(
    (ids: string[], updater: (prev: AnalysisResultsBundle) => AnalysisResultsBundle) => {
      if (ids.length === 0) return;
      setResultsByDataset((prev) => {
        const next = { ...prev };
        for (const id of ids) next[id] = updater(prev[id] ?? EMPTY_RESULTS);
        return next;
      });
      setParamsDirtyByDataset((prev) => {
        const next = { ...prev };
        for (const id of ids) next[id] = false;
        return next;
      });
    },
    []
  );

  const markParamsDirtyIfComputed = useCallback(
    (datasetId: string) => {
      if (hasAnyComputedResult(resultsByDataset[datasetId] ?? EMPTY_RESULTS)) {
        setParamsDirtyByDataset((prev) => ({ ...prev, [datasetId]: true }));
      }
    },
    [resultsByDataset]
  );

  const purgeDatasetAnalysis = useCallback((id: string) => {
    const omit = <T,>(prev: Record<string, T>): Record<string, T> => {
      const next = { ...prev };
      delete next[id];
      return next;
    };
    setResultsByDataset(omit);
    setEisCircuitByDataset(omit);
    setEisRecByDataset(omit);
    setEisGuessByDataset(omit);
    setParamsDirtyByDataset(omit);
  }, []);

  const resetAllAnalysis = useCallback(() => {
    setResultsByDataset({});
    setEisCircuitByDataset({});
    setEisRecByDataset({});
    setEisGuessByDataset({});
    setParamsDirtyByDataset({});
  }, []);

  const restoreProjectAnalysisState = useCallback(
    (opts: {
      activeModule?: string | null;
      activeSubTab?: string | null;
      datasetIds: string[];
      cvPeaks?: CvPeak[];
      eisCircuitExpr?: string | null;
      eisInitialGuess?: number[] | null;
      activeDatasetId?: string | null;
    }) => {
      resetAllAnalysis();
      if (
        opts.activeModule === "cv" ||
        opts.activeModule === "gcd" ||
        opts.activeModule === "eis" ||
        opts.activeModule === "lsv" ||
        opts.activeModule === "transient"
      ) {
        setAnalysisTab(opts.activeModule);
      }
      if (opts.activeSubTab) {
        setActiveSubTab(opts.activeSubTab);
      }
      if (opts.cvPeaks && opts.cvPeaks.length > 0 && opts.datasetIds.length > 0) {
        setResultsByDataset((prev) => {
          const next = { ...prev };
          for (const id of opts.datasetIds) {
            next[id] = { ...(next[id] ?? EMPTY_RESULTS), peaks: opts.cvPeaks ?? [] };
          }
          return next;
        });
      }
      const targetId = opts.activeDatasetId ?? opts.datasetIds[0];
      if (targetId && opts.eisCircuitExpr) {
        setEisCircuitByDataset((prev) => ({ ...prev, [targetId]: opts.eisCircuitExpr! }));
        if (opts.eisInitialGuess && opts.eisInitialGuess.length > 0) {
          setEisGuessByDataset((prev) => ({
            ...prev,
            [targetId]: {
              circuit: opts.eisCircuitExpr!,
              rs_est_ohm: opts.eisInitialGuess![0] ?? 0,
              rct_est_ohm: opts.eisInitialGuess![1] ?? 0,
              apex_freq_hz: 0,
              parameters: opts.eisInitialGuess!.map((v, i) => ({
                name: `p${i}`,
                value: v,
                unit: "",
              })),
              values: opts.eisInitialGuess!,
            },
          }));
        }
      }
    },
    [resetAllAnalysis]
  );

  const handleChangeAnalysisTab = useCallback((tab: AnalysisTab) => {
    setAnalysisTab(tab);
    setActiveSubTab(defaultSubTabForModule(tab));
  }, []);

  const handleCvDunn = useCallback(
    (gridPoints: number, smoothWindow: number) => {
      void runSafe(async () => {
        const dunn = await backend.cvRunDunn(cvTargetIds, gridPoints, smoothWindow, cvCycleMap);
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, dunn }));
        setActiveSubTab("dunn");
        onFocusPlot?.();
      });
    },
    [cvTargetIds, cvCycleMap, runSafe, updateResultsForIds, onFocusPlot]
  );

  const handleCvKinetics = useCallback(
    (p: CvKineticsParamsInput) => {
      onSaveKineticsParams?.(p);
      void runSafe(async () => {
        const kinetics = await backend.cvRunKinetics(results.peaks, {
          ...p,
          diffusion_coeff_cm2_s: null,
        });
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, kinetics }));
        setActiveSubTab("b_value");
        onFocusPlot?.();
      });
    },
    [results.peaks, cvTargetIds, runSafe, updateResultsForIds, onFocusPlot, onSaveKineticsParams]
  );

  const handleCvTrasattiEcsa = useCallback(() => {
    void runSafe(async () => {
      const trasatti = await backend.cvRunTrasatti(cvTargetIds, cvCycleMap);
      const ecsa = await backend.cvRunEcsa(
        cvTargetIds,
        null,
        activeDataset?.metadata.electrode_area_cm2 ?? 1.0,
        40e-6,
        cvCycleMap
      );
      updateResultsForIds(cvTargetIds, (r) => ({ ...r, trasatti, ecsa }));
      setActiveSubTab("trasatti_ecsa");
      onFocusPlot?.();
    });
  }, [cvTargetIds, cvCycleMap, activeDataset, runSafe, updateResultsForIds, onFocusPlot]);

  const handleGcdAnalyze = useCallback(
    (cfg: GcdRunConfig) => {
      if (!activeDataset) return;
      const targetId = activeDataset.id;
      void runSafe(async () => {
        const gcd = await backend.gcdAnalyze(targetId, {
          active_mass_g: activeDataset.metadata.active_mass_g ?? 1e-3,
          electrode_area_cm2: activeDataset.metadata.electrode_area_cm2 ?? 1.0,
          applied_current_a: activeDataset.metadata.applied_current_a,
          ir_drop_mode: cfg.irMode,
          dqdv_smooth_window: cfg.smoothWin,
          dqdv_poly_order: 3,
          retention_base_mode: cfg.retentionBaseMode,
          retention_custom_cycle: cfg.retentionCustomCycle,
        });
        updateResultsForIds([targetId], (r) => ({ ...r, gcd }));
        setActiveSubTab("cycling");
        onFocusPlot?.();
      });
    },
    [activeDataset, runSafe, updateResultsForIds, onFocusPlot]
  );

  const handleEisLinKk = useCallback(() => {
    if (!activeDataset) return;
    const targetId = activeDataset.id;
    void runSafe(async () => {
      const linKk = await backend.eisLinKk(targetId, null, 1e-6);
      updateResultsForIds([targetId], (r) => ({ ...r, linKk }));
      setActiveSubTab("linkk");
      onFocusPlot?.();
    });
  }, [activeDataset, runSafe, updateResultsForIds, onFocusPlot]);

  const handleEisRecommend = useCallback(() => {
    if (!activeDataset) return;
    const targetId = activeDataset.id;
    void runSafe(async () => {
      const rec = await backend.eisRecommendCircuit(targetId);
      setEisRecByDataset((prev) => ({ ...prev, [targetId]: rec }));
      setEisCircuitByDataset((prev) => ({ ...prev, [targetId]: rec.circuit }));
      setEisGuessByDataset((prev) => ({ ...prev, [targetId]: rec.initial_guess }));
    });
  }, [activeDataset, runSafe]);

  const handleEisEstimateGuess = useCallback(
    (expr: string) => {
      if (!activeDataset) return;
      const targetId = activeDataset.id;
      void runSafe(async () => {
        const guess = await backend.eisEstimateGuess(targetId, expr);
        setEisGuessByDataset((prev) => ({ ...prev, [targetId]: guess }));
      });
    },
    [activeDataset, runSafe]
  );

  const handleEisFit = useCallback(
    (circuit: string, initialGuess?: number[]) => {
      if (!activeDataset) return;
      const targetId = activeDataset.id;
      void runSafe(async () => {
        const circuitFit = await backend.eisFitCircuit(targetId, circuit, initialGuess);
        updateResultsForIds([targetId], (r) => ({ ...r, circuitFit }));
        setActiveSubTab("nyquist");
        onFocusPlot?.();
      });
    },
    [activeDataset, runSafe, updateResultsForIds, onFocusPlot]
  );

  const handleEisDrt = useCallback(
    (lambda: number) => {
      if (!activeDataset) return;
      const targetId = activeDataset.id;
      void runSafe(async () => {
        const drt = await backend.eisDrt(targetId, 60, lambda);
        updateResultsForIds([targetId], (r) => ({ ...r, drt }));
        setActiveSubTab("drt");
        onFocusPlot?.();
      });
    },
    [activeDataset, runSafe, updateResultsForIds, onFocusPlot]
  );

  const handleLsvAnalyze = useCallback(
    (eqPotential: number, irFrac: number, rsOhm: number) => {
      if (!activeDataset) return;
      const targetId = activeDataset.id;
      void runSafe(async () => {
        const lsv = await backend.lsvTafel(targetId, {
          electrode_area_cm2: activeDataset.metadata.electrode_area_cm2 ?? 1.0,
          uncompensated_r_ohm: rsOhm,
          ir_compensation_fraction: irFrac,
          equilibrium_potential_v: eqPotential,
          tafel_j_min_ma_cm2: null,
          tafel_j_max_ma_cm2: null,
        });
        updateResultsForIds([targetId], (r) => ({ ...r, lsv }));
        setActiveSubTab("tafel");
        onFocusPlot?.();
      });
    },
    [activeDataset, runSafe, updateResultsForIds, onFocusPlot]
  );

  const handleGittAnalyze = useCallback(
    (molarVol: number, molarMass: number) => {
      if (!activeDataset) return;
      const targetId = activeDataset.id;
      void runSafe(async () => {
        const gitt = await backend.transientGitt(targetId, {
          active_mass_g: activeDataset.metadata.active_mass_g ?? 5e-3,
          molar_volume_cm3_mol: molarVol,
          molar_mass_g_mol: molarMass,
          electrode_area_cm2: activeDataset.metadata.electrode_area_cm2 ?? 1.0,
          pulse_threshold_frac: 0.1,
        });
        updateResultsForIds([targetId], (r) => ({ ...r, gitt }));
        setActiveSubTab("dchem");
        onFocusPlot?.();
      });
    },
    [activeDataset, runSafe, updateResultsForIds, onFocusPlot]
  );

  const handleChangeEisCircuitExpr = useCallback(
    (expr: string) => {
      if (!activeId) return;
      setEisCircuitByDataset((prev) => ({ ...prev, [activeId]: expr }));
      setEisGuessByDataset((prev) => ({ ...prev, [activeId]: null }));
    },
    [activeId]
  );

  const buildAnalysisPayload = useCallback(() => {
    return analysisTab === "cv"
      ? { dunn: results.dunn, kinetics: results.kinetics, trasatti: results.trasatti }
      : analysisTab === "gcd"
      ? results.gcd
      : analysisTab === "eis"
      ? { linKk: results.linKk, circuitFit: results.circuitFit, drt: results.drt }
      : analysisTab === "lsv"
      ? results.lsv
      : results.gitt;
  }, [analysisTab, results]);

  const handleExport = useCallback(
    async (format: ExportFormat, targetPath: string, preset: PublicationPreset) => {
      if (!activeDataset) return;
      await backend.exportDataset(activeDataset.id, targetPath, {
        format,
        delimiter: null,
        precision: 9,
        x_col: xCol,
        y_col: yCol,
        title: activeDataset.name,
        publication_preset: preset,
        analysis_module: analysisTab,
        analysis_json: buildAnalysisPayload(),
      });
    },
    [activeDataset, analysisTab, buildAnalysisPayload, xCol, yCol]
  );

  const handleBatchExport = useCallback(
    async (
      datasetIds: string[],
      format: ExportFormat,
      outputDir: string,
      preset: PublicationPreset
    ): Promise<BatchExportReport> => {
      return backend.exportBatch(datasetIds, outputDir, {
        format,
        delimiter: null,
        precision: 9,
        x_col: xCol,
        y_col: yCol,
        title: null,
        publication_preset: preset,
        analysis_module: analysisTab,
        analysis_json: null,
      });
    },
    [analysisTab, xCol, yCol]
  );

  const handleWysiwygExport = useCallback(
    async (format: WysiwygFormat, explicitPath?: string): Promise<string | null> => {
      const ext = format === "svg" ? "svg" : format === "png600" ? "png" : "pdf";
      const stem = (activeDataset?.name ?? "analysis_view").replace(/\.[^.]+$/, "");
      const defaultName = `${stem}_${analysisTab}_${activeSubTab}.${ext}`;

      let svgMarkup: string | null = null;
      let pngBase64: string | null = null;

      if (format === "svg") {
        svgMarkup = captureActiveViewSvg();
        if (!svgMarkup) throw new Error("NO_ACTIVE_CHART");
      } else {
        pngBase64 = await captureActiveViewPngBase64(4);
        if (!pngBase64) throw new Error("NO_ACTIVE_CHART");
      }

      if (!isTauriRuntime()) {
        if (format === "svg" && svgMarkup) {
          triggerBrowserDownload(defaultName, svgMarkup, "image/svg+xml;charset=utf-8");
          return defaultName;
        }
        if (pngBase64) {
          const resp = await fetch(pngBase64);
          const blob = await resp.blob();
          triggerBrowserDownload(defaultName, blob, "image/png");
          return defaultName;
        }
        return null;
      }

      const targetPath = explicitPath ?? (await pickSavePathNative(defaultName, ext));
      if (!targetPath) return null;
      return backend.saveWysiwygExport(
        targetPath,
        format,
        svgMarkup,
        pngBase64,
        `${stem} - ${analysisTab.toUpperCase()} (${activeSubTab})`
      );
    },
    [activeDataset, analysisTab, activeSubTab]
  );

  return {
    analysisTab,
    setAnalysisTab,
    activeSubTab,
    setActiveSubTab,
    results,
    resultsByDataset,
    activeEisCircuit,
    activeEisRec,
    activeEisGuess,
    activeParamsDirty,
    diagnosticAlertLevel,
    recomputeSignal,
    triggerRecompute: () => setRecomputeSignal((n) => n + 1),
    eisUndoSignal,
    triggerEisUndo: () => setEisUndoSignal((n) => n + 1),
    updateResultsForIds,
    markParamsDirtyIfComputed,
    purgeDatasetAnalysis,
    resetAllAnalysis,
    restoreProjectAnalysisState,
    handleChangeAnalysisTab,
    handleCvDunn,
    handleCvKinetics,
    handleCvTrasattiEcsa,
    handleGcdAnalyze,
    handleEisLinKk,
    handleEisRecommend,
    handleEisEstimateGuess,
    handleEisFit,
    handleEisDrt,
    handleLsvAnalyze,
    handleGittAnalyze,
    handleChangeEisCircuitExpr,
    handleExport,
    handleBatchExport,
    handleWysiwygExport,
  };
}
