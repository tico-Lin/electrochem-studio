import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  defaultGcdNormBasis,
  type AnalysisTab,
} from "../components/AnalysisWorkbench";
import type {
  GcdNormBasis,
  ProjectFile,
  ProjectLoadResult,
} from "../types/electrochem";
import {
  collectDiagnostics,
  EMPTY_RESULTS,
  useAnalysisRunner,
} from "./useAnalysisRunner";
import { useCvPeakManager } from "./useCvPeakManager";
import {
  AUTOSAVE_STORAGE_KEY,
  clearAutosaveSnapshot,
  mergeDefaultCycles,
  readAutosaveSnapshot,
  useDatasetStore,
  writeAutosaveSnapshot,
} from "./useDatasetStore";

export {
  AUTOSAVE_STORAGE_KEY,
  clearAutosaveSnapshot,
  collectDiagnostics,
  EMPTY_RESULTS,
  mergeDefaultCycles,
  readAutosaveSnapshot,
};

/**
 * Guard for global keyboard shortcuts (`Ctrl/Cmd+O/S/E/Z`):
 * automatically yields when the user is typing inside an input, textarea, select, or contentEditable.
 */
export function shouldIgnoreGlobalShortcut(target: EventTarget | null): boolean {
  if (!target || typeof target !== "object") return false;
  const el = target as { tagName?: string; isContentEditable?: boolean };
  if (el.isContentEditable) return true;
  const tag = (el.tagName ?? "").toUpperCase();
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";
}

/**
 * Slim workspace facade composing 3 cohesive hooks:
 * - `useDatasetStore`: dataset CRUD, `.mps` chain loading, `.ecproj` save/load/relocate, autosave recovery, plot traces
 * - `useAnalysisRunner`: per-dataset isolated analysis execution + single/batch/WYSIWYG exports
 * - `useCvPeakManager`: CV single-cycle locked peak picking, grouped peak cards, and live kinetics auto-recomputation
 */
export function useWorkspaceController(onFocusPlot?: () => void) {
  const [busy, setBusy] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [gcdNormBasisByDataset, setGcdNormBasisByDataset] = useState<
    Record<string, GcdNormBasis>
  >({});

  const runSafe = useCallback(async (fn: () => Promise<void>) => {
    setBusy(true);
    setErrorBanner(null);
    try {
      await fn();
    } catch (err) {
      setErrorBanner(String(err));
    } finally {
      setBusy(false);
    }
  }, []);

  // Bridge refs break circular dependencies cleanly across the 3 hooks
  const analysisTabRef = useRef<AnalysisTab>("cv");
  const activeSubTabRef = useRef<string>("raw");
  const activeCircuitFitRef = useRef<ReturnType<typeof useAnalysisRunner>["results"]["circuitFit"]>(
    null
  );
  const buildProjectRef = useRef<() => ProjectFile>(() => ({
    schema_version: "1.6.0",
    saved_at_iso8601: new Date().toISOString(),
    active_dataset_id: null,
    active_module: "cv",
    active_sub_tab: "raw",
    datasets: [],
    active_cycle_by_dataset: {},
    cv_peaks: [],
    cv_custom_groups: ["A", "B", "C"],
    eis_circuit_expr: null,
    eis_initial_guess: null,
    display_units: null,
  }));
  const onRemoveRef = useRef<(id: string) => void>(() => {});
  const onMetaUpdatedRef = useRef<(id: string) => void>(() => {});
  const onProjectRestoredRef = useRef<(res: ProjectLoadResult) => void>(() => {});
  const onResetRef = useRef<() => void>(() => {});

  const store = useDatasetStore({
    analysisTab: analysisTabRef.current,
    activeCircuitFit: activeCircuitFitRef.current,
    runSafe,
    setErrorBanner,
    onDatasetRemoved: (id) => onRemoveRef.current(id),
    onMetadataUpdated: (id) => onMetaUpdatedRef.current(id),
    onProjectRestored: (res) => onProjectRestoredRef.current(res),
    onWorkspaceReset: () => onResetRef.current(),
    buildProjectPayload: () => buildProjectRef.current(),
  });

  const gcdNormBasis: GcdNormBasis = useMemo(() => {
    if (!store.activeId) return "mass";
    return (
      gcdNormBasisByDataset[store.activeId] ??
      defaultGcdNormBasis(store.activeDataset?.metadata)
    );
  }, [store.activeId, store.activeDataset?.metadata, gcdNormBasisByDataset]);

  const setGcdNormBasis = useCallback(
    (basis: GcdNormBasis) => {
      if (!store.activeId) return;
      setGcdNormBasisByDataset((prev) => ({ ...prev, [store.activeId as string]: basis }));
    },
    [store.activeId]
  );

  const cvTargetIds = useMemo(() => {
    const cvSel = store.selectedIds.filter(
      (id) => store.datasets.find((d) => d.id === id)?.metadata.technique === "CV"
    );
    if (cvSel.length > 0) return cvSel;
    if (store.selectedIds.length > 0) return store.selectedIds;
    return store.activeId ? [store.activeId] : [];
  }, [store.selectedIds, store.datasets, store.activeId]);

  const cvDatasets = useMemo(
    () =>
      store.datasets.filter(
        (d) => d.metadata.technique === "CV" && cvTargetIds.includes(d.id)
      ),
    [store.datasets, cvTargetIds]
  );

  const cvCycleMap = useMemo(() => {
    const map: Record<string, number> = {};
    for (const id of cvTargetIds) {
      const val = store.activeCycleByDataset[id];
      if (typeof val === "number") map[id] = val;
    }
    return map;
  }, [cvTargetIds, store.activeCycleByDataset]);

  const saveKineticsParamsRef = useRef<
    ((p: Parameters<ReturnType<typeof useAnalysisRunner>["handleCvKinetics"]>[0]) => void) | null
  >(null);

  const runner = useAnalysisRunner({
    activeDataset: store.activeDataset,
    activeId: store.activeId,
    cvTargetIds,
    cvCycleMap,
    xCol: store.xCol,
    yCol: store.yCol,
    runSafe,
    onFocusPlot,
    onSaveKineticsParams: (p) => saveKineticsParamsRef.current?.(p),
  });

  const peaksMgr = useCvPeakManager({
    datasets: store.datasets,
    activeDataset: store.activeDataset,
    activeId: store.activeId,
    cvTargetIds,
    cvCycleMap,
    activeCycleVal: store.activeCycleVal,
    peaks: runner.results.peaks,
    runSafe,
    updateResultsForIds: runner.updateResultsForIds,
    setActiveSubTab: runner.setActiveSubTab,
    onBatchSetCycles: store.handleBatchSelectDatasetCycles,
  });

  // Wire bridge refs on each render (zero extra re-renders)
  analysisTabRef.current = runner.analysisTab;
  activeSubTabRef.current = runner.activeSubTab;
  activeCircuitFitRef.current = runner.results.circuitFit;
  saveKineticsParamsRef.current = (p) => {
    peaksMgr.lastCvKineticsParamsRef.current = p;
  };
  onRemoveRef.current = runner.purgeDatasetAnalysis;
  onMetaUpdatedRef.current = runner.markParamsDirtyIfComputed;
  onResetRef.current = () => {
    runner.resetAllAnalysis();
    setGcdNormBasisByDataset({});
    peaksMgr.setCustomPeakGroups(["A", "B", "C"]);
    peaksMgr.setPeakGroup("A");
    peaksMgr.setHighlightedCurveId(null);
  };
  onProjectRestoredRef.current = (res) => {
    if (res.project.cv_custom_groups?.length) {
      peaksMgr.setCustomPeakGroups(res.project.cv_custom_groups);
    }
    runner.restoreProjectAnalysisState({
      activeModule: res.project.active_module,
      activeSubTab: res.project.active_sub_tab,
      datasetIds: res.loaded_datasets.map((d) => d.id),
      cvPeaks: res.project.cv_peaks,
      eisCircuitExpr: res.project.eis_circuit_expr,
      eisInitialGuess: res.project.eis_initial_guess,
      activeDatasetId: res.project.active_dataset_id,
    });
  };

  buildProjectRef.current = (): ProjectFile => ({
    schema_version: "1.6.0",
    saved_at_iso8601: new Date().toISOString(),
    active_dataset_id: store.activeId,
    active_module: runner.analysisTab,
    active_sub_tab: runner.activeSubTab,
    datasets: store.datasets.map((d) => ({
      dataset_id: d.id,
      name: d.name,
      source_path: d.source_path,
      source_sha256: d.metadata.source_sha256 || null,
      metadata: d.metadata,
      active_cycle: store.activeCycleByDataset[d.id] ?? "all",
      selected: store.selectedIds.includes(d.id),
    })),
    active_cycle_by_dataset: store.activeCycleByDataset,
    cv_peaks: runner.results.peaks,
    cv_custom_groups: peaksMgr.customPeakGroups,
    eis_circuit_expr: runner.activeEisCircuit,
    eis_initial_guess: runner.activeEisGuess?.values ?? null,
    display_units: store.displayUnits,
  });

  // Debounced workspace autosave to localStorage for startup auto-recovery
  useEffect(() => {
    if (store.datasets.length === 0) return;
    const timer = window.setTimeout(() => {
      writeAutosaveSnapshot({
        savedAt: new Date().toISOString(),
        project: buildProjectRef.current(),
        lastProjectPath: store.lastProjectPath,
      });
    }, 500);
    return () => window.clearTimeout(timer);
  }, [
    store.datasets,
    store.activeId,
    store.selectedIds,
    store.activeCycleByDataset,
    store.displayUnits,
    store.lastProjectPath,
    runner.analysisTab,
    runner.activeSubTab,
    runner.results.peaks,
    runner.activeEisCircuit,
    peaksMgr.customPeakGroups,
  ]);

  return {
    ...store,
    ...runner,
    ...peaksMgr,
    cvTargetIds,
    cvDatasets,
    gcdNormBasis,
    setGcdNormBasis,
    busy,
    errorBanner,
    setErrorBanner,
  };
}
