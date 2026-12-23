import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { backend, isTauriRuntime, pickFilesNative } from "../api/bridge";
import type {
  AnalysisResultsBundle,
  AnalysisTab,
  CvKineticsParamsInput,
  GcdRunConfig,
} from "../components/AnalysisWorkbench";
import { defaultSubTabForModule } from "../components/PlotDeck";
import type { PeakGroupId, PlotTrace } from "../components/ScientificChart";
import { useI18n } from "../i18n";
import { DEFAULT_DISPLAY_UNITS } from "../utils/units";
import type {
  CustomImportProfile,
  CvPeak,
  DatasetSummary,
  Diagnostic,
  DisplayUnitPrefs,
  EisBodeSpectrum,
  EisCircuitRecommendation,
  EisInitialGuessResult,
  ExportFormat,
  PhysicalMetadata,
  PublicationPreset,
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

function hasAnyComputedResult(r: AnalysisResultsBundle): boolean {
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

/**
 * Computes per-dataset default cycle selections:
 * - Newly imported CV datasets with multiple cycles automatically select their last (most stable) cycle.
 * - Non-CV datasets default to "all".
 * - Existing valid user choices are preserved.
 */
export function mergeDefaultCycles(
  prev: Record<string, number | "all">,
  list: DatasetSummary[]
): Record<string, number | "all"> {
  const next: Record<string, number | "all"> = {};
  for (const ds of list) {
    const existing = prev[ds.id];
    if (existing !== undefined && (existing === "all" || ds.cycles.includes(existing))) {
      next[ds.id] = existing;
    } else if (ds.metadata.technique === "CV" && ds.cycles.length > 0) {
      next[ds.id] = ds.cycles[ds.cycles.length - 1];
    } else {
      next[ds.id] = "all";
    }
  }
  return next;
}

function hasAnyGroupWithTwoPeaks(peaks: CvPeak[]): boolean {
  const counts = new Map<string, number>();
  for (const p of peaks) {
    counts.set(p.group, (counts.get(p.group) ?? 0) + 1);
  }
  for (const c of counts.values()) {
    if (c >= 2) return true;
  }
  return false;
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

/**
 * Core workspace state controller: manages datasets, per-dataset isolated analysis bundles,
 * per-dataset CV cycle selections, peak-group auto-recomputation, EIS puzzle state, and plot traces.
 */
export function useWorkspaceController(onFocusPlot?: () => void) {
  const { t } = useI18n();
  const [datasets, setDatasets] = useState<DatasetSummary[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [activeCycleByDataset, setActiveCycleByDataset] = useState<
    Record<string, number | "all">
  >({});
  const [xCol, setXCol] = useState("e_we_v");
  const [yCol, setYCol] = useState("current_a");
  const [displayUnits, setDisplayUnits] = useState<DisplayUnitPrefs>(DEFAULT_DISPLAY_UNITS);
  const [traces, setTraces] = useState<PlotTrace[]>([]);
  const [renderMeta, setRenderMeta] = useState({ original: 0, rendered: 0, strategy: "" });
  const [liveRefreshTick, setLiveRefreshTick] = useState(0);

  const [analysisTab, setAnalysisTab] = useState<AnalysisTab>("cv");
  const [activeSubTab, setActiveSubTab] = useState<string>("raw");
  const [peakGroup, setPeakGroup] = useState<PeakGroupId>("A");
  const [customPeakGroups, setCustomPeakGroups] = useState<string[]>(["A", "B", "C"]);

  const lastCvKineticsParamsRef = useRef<CvKineticsParamsInput>({
    n_electrons: 1,
    temperature_k: 298.15,
    electrode_area_cm2: 1.0,
    concentration_mol_cm3: 1e-6,
    use_baseline_corrected: true,
  });

  const [resultsByDataset, setResultsByDataset] = useState<Record<string, AnalysisResultsBundle>>(
    {}
  );
  const [bodeByDataset, setBodeByDataset] = useState<Record<string, EisBodeSpectrum>>({});
  const [eisCircuitByDataset, setEisCircuitByDataset] = useState<Record<string, string>>({});
  const [eisRecByDataset, setEisRecByDataset] = useState<
    Record<string, EisCircuitRecommendation | null>
  >({});
  const [eisGuessByDataset, setEisGuessByDataset] = useState<
    Record<string, EisInitialGuessResult | null>
  >({});
  const [paramsDirtyByDataset, setParamsDirtyByDataset] = useState<Record<string, boolean>>({});
  const [recomputeSignal, setRecomputeSignal] = useState(0);

  const [busy, setBusy] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  const activeIdRef = useRef<string | null>(null);
  activeIdRef.current = activeId;

  const activeDataset = useMemo(
    () => datasets.find((d) => d.id === activeId) ?? null,
    [datasets, activeId]
  );

  const results: AnalysisResultsBundle = useMemo(
    () => (activeId ? resultsByDataset[activeId] ?? EMPTY_RESULTS : EMPTY_RESULTS),
    [activeId, resultsByDataset]
  );

  const activeBode: EisBodeSpectrum | null = useMemo(
    () => (activeId ? bodeByDataset[activeId] ?? null : null),
    [activeId, bodeByDataset]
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

  const datasetNamesById = useMemo(() => {
    const map: Record<string, string> = {};
    for (const ds of datasets) map[ds.id] = ds.name;
    return map;
  }, [datasets]);

  const availablePeakGroups = useMemo(() => {
    const set = new Set<string>(customPeakGroups);
    for (const p of results.peaks) {
      if (p.group) set.add(p.group);
    }
    return Array.from(set);
  }, [customPeakGroups, results.peaks]);

  const cvTargetIds = useMemo(() => {
    const cvSel = selectedIds.filter(
      (id) => datasets.find((d) => d.id === id)?.metadata.technique === "CV"
    );
    if (cvSel.length > 0) return cvSel;
    if (selectedIds.length > 0) return selectedIds;
    return activeId ? [activeId] : [];
  }, [selectedIds, datasets, activeId]);

  const cvCycleMap = useMemo(() => {
    const map: Record<string, number> = {};
    for (const id of cvTargetIds) {
      const val = activeCycleByDataset[id];
      if (typeof val === "number") map[id] = val;
    }
    return map;
  }, [cvTargetIds, activeCycleByDataset]);

  const activeCycleVal = activeId ? activeCycleByDataset[activeId] ?? "all" : "all";
  const activeCycleParam = typeof activeCycleVal === "number" ? activeCycleVal : null;

  const preloadBodeIfEis = useCallback((ds: DatasetSummary) => {
    const tech = ds.metadata.technique;
    if (isTauriRuntime() && (tech === "PEIS" || tech === "GEIS" || tech === "MottSchottky")) {
      backend
        .getEisBode(ds.id)
        .then((spec) => setBodeByDataset((prev) => ({ ...prev, [ds.id]: spec })))
        .catch(() => {});
    }
  }, []);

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

  // Instrument & Watch Folder live callbacks
  const handleWatchSync = useCallback(
    (all: DatasetSummary[], updatedDataset: DatasetSummary | null) => {
      setDatasets(all);
      setActiveCycleByDataset((prev) => mergeDefaultCycles(prev, all));
      if (updatedDataset) {
        if (!activeIdRef.current) {
          setActiveId(updatedDataset.id);
          setSelectedIds([updatedDataset.id]);
        }
        preloadBodeIfEis(updatedDataset);
        setLiveRefreshTick((n) => n + 1);
      }
    },
    [preloadBodeIfEis]
  );

  const handleStreamDataset = useCallback(
    (dataset: DatasetSummary) => {
      setDatasets((prev) => {
        const exists = prev.some((d) => d.id === dataset.id);
        const next = exists
          ? prev.map((d) => (d.id === dataset.id ? dataset : d))
          : [...prev, dataset];
        setActiveCycleByDataset((cPrev) => mergeDefaultCycles(cPrev, next));
        return next;
      });
      if (!activeIdRef.current || activeIdRef.current === dataset.id) {
        setActiveId(dataset.id);
        setSelectedIds((prev) => (prev.includes(dataset.id) ? prev : [dataset.id]));
      }
      preloadBodeIfEis(dataset);
      setLiveRefreshTick((n) => n + 1);
    },
    [preloadBodeIfEis]
  );

  // Auto-select technique-appropriate tab & axes when active dataset switches
  useEffect(() => {
    if (!activeDataset) return;
    setXCol(activeDataset.default_x_col);
    setYCol(activeDataset.default_y_col);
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

    if (!bodeByDataset[activeDataset.id]) {
      preloadBodeIfEis(activeDataset);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeDataset?.id]);

  // Fetch non-destructive LTTB/Min-Max visual proxy series
  const refreshPlot = useCallback(async () => {
    if (!isTauriRuntime() || !activeDataset) return;
    const idsToPlot =
      analysisTab === "cv" && selectedIds.length > 1 ? selectedIds : [activeDataset.id];
    try {
      const fetched: PlotTrace[] = [];
      let origTotal = 0;
      let rendTotal = 0;
      let strat = "";
      for (let i = 0; i < idsToPlot.length; i++) {
        const ds = datasets.find((d) => d.id === idsToPlot[i]);
        if (!ds) continue;
        const cycSetting = activeCycleByDataset[ds.id] ?? "all";
        const cycParam = cycSetting === "all" ? null : cycSetting;
        const series = await backend.getPlotSeries(ds.id, xCol, yCol, cycParam, 4000);
        origTotal += series.original_count;
        rendTotal += series.rendered_count;
        strat = series.strategy;
        const cycleSuffix = cycParam !== null ? ` [C${cycParam}]` : "";
        fetched.push({
          id: ds.id,
          label: `${ds.name}${cycleSuffix}`,
          x: series.x,
          y: series.y,
          colorIndex: i,
        });
      }

      if (analysisTab === "eis" && results.circuitFit && xCol === "z_re_ohm") {
        fetched.push({
          id: "eis_fit_overlay",
          label: `${t("deck.fittedCurve")} (${results.circuitFit.circuit})`,
          x: results.circuitFit.z_fit_re,
          y:
            yCol === "neg_z_im_ohm"
              ? results.circuitFit.z_fit_im.map((v) => -v)
              : results.circuitFit.z_fit_im,
          dashed: true,
          colorIndex: 1,
        });
      }

      setTraces(fetched);
      setRenderMeta({ original: origTotal, rendered: rendTotal, strategy: strat });
    } catch (err) {
      setErrorBanner(String(err));
    }
  }, [
    activeDataset,
    analysisTab,
    selectedIds,
    datasets,
    xCol,
    yCol,
    activeCycleByDataset,
    results.circuitFit,
    liveRefreshTick,
    t,
  ]);

  useEffect(() => {
    void refreshPlot();
  }, [refreshPlot]);

  const loadFilePaths = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return;
      if (!isTauriRuntime()) {
        setErrorBanner(t("app.desktopRequired"));
        return;
      }
      await runSafe(async () => {
        const loaded: DatasetSummary[] = [];
        for (const p of paths) loaded.push(await backend.loadFile(p));
        const all = await backend.listDatasets();
        setDatasets(all);
        setActiveCycleByDataset((prev) => mergeDefaultCycles(prev, all));
        if (loaded.length > 0) {
          setActiveId(loaded[0].id);
          setSelectedIds(loaded.map((d) => d.id));
        }
      });
    },
    [runSafe, t]
  );

  const handleImportFiles = useCallback(async () => {
    try {
      const paths = await pickFilesNative();
      await loadFilePaths(paths);
    } catch (err) {
      setErrorBanner(String(err));
    }
  }, [loadFilePaths]);

  const handleImportWithProfile = useCallback(
    async (path: string, profile: CustomImportProfile) => {
      await runSafe(async () => {
        const ds = await backend.loadFile(path, profile);
        const all = await backend.listDatasets();
        setDatasets(all);
        setActiveCycleByDataset((prev) => mergeDefaultCycles(prev, all));
        setActiveId(ds.id);
        setSelectedIds([ds.id]);
      });
    },
    [runSafe]
  );

  const handleLoadDemo = useCallback(async () => {
    if (!isTauriRuntime()) {
      setErrorBanner(t("app.desktopRequired"));
      return;
    }
    await runSafe(async () => {
      const loaded = await backend.loadDemoWorkspace();
      const all = await backend.listDatasets();
      setDatasets(all);
      setActiveCycleByDataset((prev) => mergeDefaultCycles(prev, all));
      const cvIds = loaded.filter((d) => d.metadata.technique === "CV").map((d) => d.id);
      setActiveId(loaded[0]?.id ?? null);
      setSelectedIds(cvIds.length ? cvIds : loaded.slice(0, 1).map((d) => d.id));
    });
  }, [runSafe, t]);

  const handleRemoveDataset = useCallback(
    async (id: string) => {
      await backend.removeDataset(id);
      const all = await backend.listDatasets();
      setDatasets(all);
      setSelectedIds((prev) => prev.filter((x) => x !== id));
      const omit = <T,>(prev: Record<string, T>): Record<string, T> => {
        const next = { ...prev };
        delete next[id];
        return next;
      };
      setActiveCycleByDataset(omit);
      setResultsByDataset(omit);
      setBodeByDataset(omit);
      setEisCircuitByDataset(omit);
      setEisRecByDataset(omit);
      setEisGuessByDataset(omit);
      setParamsDirtyByDataset(omit);
      if (activeId === id) setActiveId(all[0]?.id ?? null);
    },
    [activeId]
  );

  const handleToggleMultiSelect = useCallback((id: string) => {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  }, []);

  const handleSelectDatasetCycle = useCallback((datasetId: string, cycle: number | "all") => {
    setActiveCycleByDataset((prev) => ({ ...prev, [datasetId]: cycle }));
  }, []);

  const handleUpdateMetadata = useCallback(
    async (meta: PhysicalMetadata) => {
      if (!activeDataset) return;
      try {
        const updated = isTauriRuntime()
          ? await backend.updateMetadata(activeDataset.id, meta)
          : { ...activeDataset, metadata: meta };
        setDatasets((prev) => prev.map((d) => (d.id === updated.id ? updated : d)));
        if (hasAnyComputedResult(resultsByDataset[updated.id] ?? EMPTY_RESULTS)) {
          setParamsDirtyByDataset((prev) => ({ ...prev, [updated.id]: true }));
        }
      } catch (err) {
        setErrorBanner(String(err));
      }
    },
    [activeDataset, resultsByDataset]
  );

  const syncKineticsAfterPeakEdit = useCallback(
    (nextPeaks: CvPeak[], ids: string[]) => {
      if (!isTauriRuntime()) return;
      if (!hasAnyGroupWithTwoPeaks(nextPeaks)) {
        updateResultsForIds(ids, (r) => ({ ...r, kinetics: null }));
        return;
      }
      const p = lastCvKineticsParamsRef.current;
      backend
        .cvRunKinetics(nextPeaks, {
          n_electrons: p.n_electrons,
          temperature_k: activeDataset?.metadata.temperature_k ?? p.temperature_k,
          electrode_area_cm2: activeDataset?.metadata.electrode_area_cm2 ?? p.electrode_area_cm2,
          concentration_mol_cm3: p.concentration_mol_cm3,
          diffusion_coeff_cm2_s: null,
          use_baseline_corrected: p.use_baseline_corrected,
        })
        .then((kinetics) => updateResultsForIds(ids, (r) => ({ ...r, kinetics })))
        .catch(() => {});
    },
    [activeDataset, updateResultsForIds]
  );

  const handleChangePeakRowGroup = useCallback(
    (idx: number, newGroup: string) => {
      const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
      const nextPeaks = results.peaks.map((p, i) => (i === idx ? { ...p, group: newGroup } : p));
      updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
      syncKineticsAfterPeakEdit(nextPeaks, ids);
    },
    [cvTargetIds, activeId, results.peaks, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleCreatePeakGroup = useCallback(
    (newGroup: string, assignToIdx?: number) => {
      const trimmed = newGroup.trim();
      if (!trimmed) return;
      setCustomPeakGroups((prev) => (prev.includes(trimmed) ? prev : [...prev, trimmed]));
      setPeakGroup(trimmed);
      if (assignToIdx !== undefined) handleChangePeakRowGroup(assignToIdx, trimmed);
    },
    [handleChangePeakRowGroup]
  );

  const handleDeletePeak = useCallback(
    (idx: number) => {
      const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
      const nextPeaks = results.peaks.filter((_, i) => i !== idx);
      updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
      syncKineticsAfterPeakEdit(nextPeaks, ids);
    },
    [cvTargetIds, activeId, results.peaks, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleClearPeaks = useCallback(() => {
    const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
    updateResultsForIds(ids, (r) => ({ ...r, peaks: [], kinetics: null }));
  }, [cvTargetIds, activeId, updateResultsForIds]);

  const handlePickPoint = useCallback(
    (xv: number, yv: number, grp: PeakGroupId) => {
      if (!activeDataset) return;
      const ids = cvTargetIds.length ? cvTargetIds : [activeDataset.id];
      void runSafe(async () => {
        const p = await backend.cvPickPoint(activeDataset.id, xv, yv, grp, activeCycleParam);
        if (p) {
          const nextPeaks = [...results.peaks, p];
          updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
          syncKineticsAfterPeakEdit(nextPeaks, ids);
        }
      });
    },
    [activeDataset, cvTargetIds, activeCycleParam, results.peaks, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handlePickLine = useCallback(
    (x1: number, y1: number, x2: number, y2: number, grp: PeakGroupId) => {
      if (cvTargetIds.length === 0) return;
      void runSafe(async () => {
        const ps = await backend.cvPickLine(cvTargetIds, x1, y1, x2, y2, grp, cvCycleMap);
        const nextPeaks = [...results.peaks, ...ps];
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: nextPeaks }));
        syncKineticsAfterPeakEdit(nextPeaks, cvTargetIds);
      });
    },
    [cvTargetIds, cvCycleMap, results.peaks, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handlePickBox = useCallback(
    (xmin: number, xmax: number, ymin: number, ymax: number, grp: PeakGroupId) => {
      if (cvTargetIds.length === 0) return;
      void runSafe(async () => {
        const ps = await backend.cvPickBox(cvTargetIds, xmin, xmax, ymin, ymax, grp, cvCycleMap);
        const nextPeaks = [...results.peaks, ...ps];
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: nextPeaks }));
        syncKineticsAfterPeakEdit(nextPeaks, cvTargetIds);
      });
    },
    [cvTargetIds, cvCycleMap, results.peaks, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleChangeAnalysisTab = useCallback((tab: AnalysisTab) => {
    setAnalysisTab(tab);
    setActiveSubTab(defaultSubTabForModule(tab));
  }, []);

  // Module analysis actions
  const handleCvAutoPeaks = useCallback(() => {
    void runSafe(async () => {
      const peaks = await backend.cvAutoPeaks(cvTargetIds, null, 0.08, cvCycleMap);
      updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks }));
      setActiveSubTab("raw");
      syncKineticsAfterPeakEdit(peaks, cvTargetIds);
    });
  }, [cvTargetIds, cvCycleMap, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]);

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
      lastCvKineticsParamsRef.current = p;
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
    [results.peaks, cvTargetIds, runSafe, updateResultsForIds, onFocusPlot]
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

  const handleExport = useCallback(
    async (format: ExportFormat, targetPath: string, preset: PublicationPreset) => {
      if (!activeDataset) return;
      const analysisPayload =
        analysisTab === "cv"
          ? { dunn: results.dunn, kinetics: results.kinetics, trasatti: results.trasatti }
          : analysisTab === "gcd"
          ? results.gcd
          : analysisTab === "eis"
          ? { linKk: results.linKk, circuitFit: results.circuitFit, drt: results.drt }
          : analysisTab === "lsv"
          ? results.lsv
          : results.gitt;

      await backend.exportDataset(activeDataset.id, targetPath, {
        format,
        delimiter: null,
        precision: 9,
        x_col: xCol,
        y_col: yCol,
        title: activeDataset.name,
        publication_preset: preset,
        analysis_module: analysisTab,
        analysis_json: analysisPayload,
      });
    },
    [activeDataset, analysisTab, results, xCol, yCol]
  );

  const handleChangeEisCircuitExpr = useCallback(
    (expr: string) => {
      if (!activeId) return;
      setEisCircuitByDataset((prev) => ({ ...prev, [activeId]: expr }));
      setEisGuessByDataset((prev) => ({ ...prev, [activeId]: null }));
    },
    [activeId]
  );

  return {
    datasets,
    activeId,
    setActiveId,
    selectedIds,
    activeDataset,
    activeCycleByDataset,
    activeCycleVal,
    datasetNamesById,
    xCol,
    yCol,
    setXCol,
    setYCol,
    displayUnits,
    setDisplayUnits,
    traces,
    renderMeta,
    analysisTab,
    setAnalysisTab,
    activeSubTab,
    setActiveSubTab,
    peakGroup,
    setPeakGroup,
    availablePeakGroups,
    cvTargetIds,
    results,
    activeBode,
    activeEisCircuit,
    activeEisRec,
    activeEisGuess,
    activeParamsDirty,
    diagnosticAlertLevel,
    recomputeSignal,
    triggerRecompute: () => setRecomputeSignal((n) => n + 1),
    busy,
    errorBanner,
    setErrorBanner,
    loadFilePaths,
    handleImportFiles,
    handleImportWithProfile,
    handleLoadDemo,
    handleRemoveDataset,
    handleToggleMultiSelect,
    handleSelectDatasetCycle,
    handleUpdateMetadata,
    handleChangePeakRowGroup,
    handleCreatePeakGroup,
    handleDeletePeak,
    handleClearPeaks,
    handlePickPoint,
    handlePickLine,
    handlePickBox,
    handleChangeAnalysisTab,
    handleCvAutoPeaks,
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
    handleExport,
    handleChangeEisCircuitExpr,
    handleWatchSync,
    handleStreamDataset,
  };
}
