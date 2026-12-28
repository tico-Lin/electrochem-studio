import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  backend,
  isTauriRuntime,
  pickFilesNative,
  pickProjectOpenNative,
  pickProjectSaveNative,
  pickSingleDataFileNative,
} from "../api/bridge";
import type { AnalysisTab } from "../components/AnalysisWorkbench";
import type { PlotTrace } from "../components/ScientificChart";
import { useI18n } from "../i18n";
import { DEFAULT_DISPLAY_UNITS } from "../utils/units";
import type {
  ChainAnalysisResult,
  CircuitFitResult,
  CustomImportProfile,
  DatasetSummary,
  DisplayUnitPrefs,
  EisBodeSpectrum,
  ExperimentChain,
  MissingProjectFile,
  PhysicalMetadata,
  ProjectFile,
  ProjectLoadResult,
} from "../types/electrochem";

export const AUTOSAVE_STORAGE_KEY = "electrochem_studio_autosave_v1";

export interface AutosaveSnapshot {
  savedAt: string;
  project: ProjectFile;
  lastProjectPath?: string | null;
}

export function readAutosaveSnapshot(): AutosaveSnapshot | null {
  if (typeof window === "undefined") return null;
  try {
    const raw = window.localStorage.getItem(AUTOSAVE_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as AutosaveSnapshot;
    if (!parsed || !parsed.project || !Array.isArray(parsed.project.datasets)) return null;
    if (parsed.project.datasets.length === 0) return null;
    return parsed;
  } catch {
    return null;
  }
}

export function writeAutosaveSnapshot(snapshot: AutosaveSnapshot): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(AUTOSAVE_STORAGE_KEY, JSON.stringify(snapshot));
  } catch {
    // Ignore storage quota errors
  }
}

export function clearAutosaveSnapshot(): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(AUTOSAVE_STORAGE_KEY);
  } catch {
    // Ignore storage errors
  }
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

export interface UseDatasetStoreOptions {
  analysisTab: AnalysisTab;
  activeCircuitFit: CircuitFitResult | null;
  runSafe: (fn: () => Promise<void>) => Promise<void>;
  setErrorBanner: (msg: string | null) => void;
  onDatasetRemoved?: (id: string) => void;
  onMetadataUpdated?: (id: string) => void;
  onProjectRestored?: (result: ProjectLoadResult) => void;
  onWorkspaceReset?: () => void;
  buildProjectPayload: () => ProjectFile;
}

export function useDatasetStore({
  analysisTab,
  activeCircuitFit,
  runSafe,
  setErrorBanner,
  onDatasetRemoved,
  onMetadataUpdated,
  onProjectRestored,
  onWorkspaceReset,
  buildProjectPayload,
}: UseDatasetStoreOptions) {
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
  const [bodeByDataset, setBodeByDataset] = useState<Record<string, EisBodeSpectrum>>({});
  const [liveRefreshTick, setLiveRefreshTick] = useState(0);

  const [missingProjectFiles, setMissingProjectFiles] = useState<MissingProjectFile[]>([]);
  const [hashMismatches, setHashMismatches] = useState<string[]>([]);
  const [projectStatusMessage, setProjectStatusMessage] = useState<string | null>(null);
  const [lastProjectPath, setLastProjectPath] = useState<string | null>(null);
  const [pendingRecovery, setPendingRecovery] = useState<AutosaveSnapshot | null>(() =>
    readAutosaveSnapshot()
  );
  const [chains, setChains] = useState<ExperimentChain[]>([]);
  const [activeChainId, setActiveChainId] = useState<string | null>(null);
  const [chainAnalysisById, setChainAnalysisById] = useState<Record<string, ChainAnalysisResult>>({});

  const activeIdRef = useRef<string | null>(null);
  activeIdRef.current = activeId;

  const activeDataset = useMemo(
    () => datasets.find((d) => d.id === activeId) ?? null,
    [datasets, activeId]
  );

  const activeChain = useMemo(
    () => chains.find((c) => c.id === activeChainId) ?? null,
    [chains, activeChainId]
  );

  const activeChainAnalysis = useMemo(
    () => (activeChainId ? chainAnalysisById[activeChainId] ?? null : null),
    [activeChainId, chainAnalysisById]
  );

  const activeBode: EisBodeSpectrum | null = useMemo(
    () => (activeId ? bodeByDataset[activeId] ?? null : null),
    [activeId, bodeByDataset]
  );

  const datasetNamesById = useMemo(() => {
    const map: Record<string, string> = {};
    for (const ds of datasets) map[ds.id] = ds.name;
    return map;
  }, [datasets]);

  const activeCycleVal = activeId ? activeCycleByDataset[activeId] ?? "all" : "all";

  const preloadBodeIfEis = useCallback((ds: DatasetSummary) => {
    const tech = ds.metadata.technique;
    if (isTauriRuntime() && (tech === "PEIS" || tech === "GEIS" || tech === "MottSchottky")) {
      backend
        .getEisBode(ds.id)
        .then((spec) => setBodeByDataset((prev) => ({ ...prev, [ds.id]: spec })))
        .catch(() => {});
    }
  }, []);

  // Preload Bode when switching active dataset
  useEffect(() => {
    if (!activeDataset) return;
    setXCol(activeDataset.default_x_col);
    setYCol(activeDataset.default_y_col);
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

      if (analysisTab === "eis" && activeCircuitFit && xCol === "z_re_ohm") {
        fetched.push({
          id: "eis_fit_overlay",
          label: `${t("deck.fittedCurve")} (${activeCircuitFit.circuit})`,
          x: activeCircuitFit.z_fit_re,
          y:
            yCol === "neg_z_im_ohm"
              ? activeCircuitFit.z_fit_im.map((v) => -v)
              : activeCircuitFit.z_fit_im,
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
    activeCircuitFit,
    liveRefreshTick,
    setErrorBanner,
    t,
  ]);

  useEffect(() => {
    void refreshPlot();
  }, [refreshPlot]);

  const applyProjectLoadResult = useCallback(
    (res: ProjectLoadResult, projectPath?: string | null) => {
      const loaded = res.loaded_datasets;
      setDatasets(loaded);
      const savedCycles = res.project.active_cycle_by_dataset ?? {};
      setActiveCycleByDataset(mergeDefaultCycles(savedCycles, loaded));
      if (res.project.display_units) {
        setDisplayUnits(res.project.display_units);
      }
      const restoredSelected = res.project.datasets
        .filter((d) => d.selected && loaded.some((l) => l.id === d.dataset_id))
        .map((d) => d.dataset_id);
      const nextActive =
        res.project.active_dataset_id &&
        loaded.some((l) => l.id === res.project.active_dataset_id)
          ? res.project.active_dataset_id
          : loaded[0]?.id ?? null;
      setActiveId(nextActive);
      setSelectedIds(
        restoredSelected.length > 0 ? restoredSelected : nextActive ? [nextActive] : []
      );
      setMissingProjectFiles(res.missing_files ?? []);
      setHashMismatches(res.hash_mismatches ?? []);
      setPendingRecovery(null);
      if (projectPath) setLastProjectPath(projectPath);
      loaded.forEach(preloadBodeIfEis);
      onProjectRestored?.(res);
      setProjectStatusMessage(
        `${t("project.loaded")} (${loaded.length}/${res.project.datasets.length})`
      );
    },
    [onProjectRestored, preloadBodeIfEis, t]
  );

  const loadProjectFromPath = useCallback(
    async (projectPath: string) => {
      if (!isTauriRuntime()) {
        setErrorBanner(t("app.desktopRequired"));
        return;
      }
      await runSafe(async () => {
        const res = await backend.loadProject(projectPath);
        applyProjectLoadResult(res, projectPath);
      });
    },
    [applyProjectLoadResult, runSafe, setErrorBanner, t]
  );

  const loadFilePaths = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return;
      // Direct drag-and-drop or file-picker restoration of `.ecproj`
      const projPath = paths.find((p) => p.toLowerCase().endsWith(".ecproj"));
      if (projPath) {
        await loadProjectFromPath(projPath);
        return;
      }
      if (!isTauriRuntime()) {
        setErrorBanner(t("app.desktopRequired"));
        return;
      }
      await runSafe(async () => {
        const loaded: DatasetSummary[] = [];
        let lastChainId: string | null = null;
        for (const p of paths) {
          if (p.toLowerCase().endsWith(".mps")) {
            const res = await backend.loadMpsChain(p);
            setChains((prev) => {
              const filtered = prev.filter((c) => c.id !== res.chain.id);
              return [...filtered, res.chain];
            });
            lastChainId = res.chain.id;
            loaded.push(...res.loaded_datasets);
            backend
              .analyzeExperimentChain(res.chain.id, true)
              .then((analysis) =>
                setChainAnalysisById((prev) => ({ ...prev, [res.chain.id]: analysis }))
              )
              .catch(() => {});
          } else {
            loaded.push(await backend.loadFile(p));
          }
        }
        const all = await backend.listDatasets();
        setDatasets(all);
        setActiveCycleByDataset((prev) => mergeDefaultCycles(prev, all));
        setPendingRecovery(null);
        loaded.forEach(preloadBodeIfEis);
        if (lastChainId) {
          setActiveChainId(lastChainId);
        } else {
          setActiveChainId(null);
        }
        if (loaded.length > 0) {
          setActiveId(loaded[0].id);
          setSelectedIds(loaded.map((d) => d.id));
        }
      });
    },
    [loadProjectFromPath, runSafe, setErrorBanner, t]
  );

  const handleImportFiles = useCallback(async () => {
    try {
      const paths = await pickFilesNative();
      await loadFilePaths(paths);
    } catch (err) {
      setErrorBanner(String(err));
    }
  }, [loadFilePaths, setErrorBanner]);

  const handleImportWithProfile = useCallback(
    async (path: string, profile: CustomImportProfile) => {
      await runSafe(async () => {
        const ds = await backend.loadFile(path, profile);
        const all = await backend.listDatasets();
        setDatasets(all);
        setActiveCycleByDataset((prev) => mergeDefaultCycles(prev, all));
        setPendingRecovery(null);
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
      setPendingRecovery(null);
      setMissingProjectFiles([]);
      const cvIds = loaded.filter((d) => d.metadata.technique === "CV").map((d) => d.id);
      setActiveId(loaded[0]?.id ?? null);
      setSelectedIds(cvIds.length ? cvIds : loaded.slice(0, 1).map((d) => d.id));
    });
  }, [runSafe, setErrorBanner, t]);

  const handleSaveProject = useCallback(async () => {
    if (datasets.length === 0) return;
    const project = buildProjectPayload();
    if (!isTauriRuntime()) {
      writeAutosaveSnapshot({ savedAt: new Date().toISOString(), project, lastProjectPath });
      setProjectStatusMessage(t("project.saved"));
      return;
    }
    await runSafe(async () => {
      const defaultFile = lastProjectPath ?? "workspace.ecproj";
      const targetPath = await pickProjectSaveNative(defaultFile);
      if (!targetPath) return;
      const savedPath = await backend.saveProject(targetPath, project);
      setLastProjectPath(savedPath);
      writeAutosaveSnapshot({ savedAt: new Date().toISOString(), project, lastProjectPath: savedPath });
      setProjectStatusMessage(`${t("project.saved")}: ${savedPath}`);
    });
  }, [datasets.length, buildProjectPayload, lastProjectPath, runSafe, t]);

  const handleOpenProject = useCallback(async () => {
    if (!isTauriRuntime()) {
      setErrorBanner(t("app.desktopRequired"));
      return;
    }
    try {
      const chosen = await pickProjectOpenNative();
      if (chosen) await loadProjectFromPath(chosen);
    } catch (err) {
      setErrorBanner(String(err));
    }
  }, [loadProjectFromPath, setErrorBanner, t]);

  const handleRelocateMissingFile = useCallback(
    async (missing: MissingProjectFile) => {
      if (!isTauriRuntime()) {
        setErrorBanner(t("app.desktopRequired"));
        return;
      }
      await runSafe(async () => {
        const newPath = await pickSingleDataFileNative();
        if (!newPath) return;
        const restored = await backend.relocateProjectFile(missing, newPath);
        const all = await backend.listDatasets();
        setDatasets(all);
        setActiveCycleByDataset((prev) => mergeDefaultCycles(prev, all));
        setMissingProjectFiles((prev) => prev.filter((m) => m.dataset_id !== missing.dataset_id));
        if (!activeIdRef.current) setActiveId(restored.id);
        setSelectedIds((prev) => (prev.includes(restored.id) ? prev : [...prev, restored.id]));
        preloadBodeIfEis(restored);
      });
    },
    [preloadBodeIfEis, runSafe, setErrorBanner, t]
  );

  const handleRestoreAutosave = useCallback(async () => {
    const snap = pendingRecovery;
    if (!snap) return;
    setPendingRecovery(null);
    if (snap.lastProjectPath && isTauriRuntime()) {
      await loadProjectFromPath(snap.lastProjectPath);
      return;
    }
    if (!isTauriRuntime()) return;
    await runSafe(async () => {
      const loaded: DatasetSummary[] = [];
      const missing: MissingProjectFile[] = [];
      for (const entry of snap.project.datasets) {
        if (!entry.source_path) continue;
        try {
          const ds = await backend.loadFile(entry.source_path);
          const updated = await backend.updateMetadata(ds.id, entry.metadata);
          loaded.push(updated);
        } catch (err) {
          missing.push({
            dataset_id: entry.dataset_id,
            name: entry.name,
            original_path: entry.source_path,
            source_sha256: entry.source_sha256,
            metadata: entry.metadata,
            active_cycle: entry.active_cycle,
            selected: entry.selected,
            reason: String(err),
          });
        }
      }
      applyProjectLoadResult({
        project: snap.project,
        loaded_datasets: loaded,
        missing_files: missing,
        hash_mismatches: [],
      });
    });
  }, [pendingRecovery, loadProjectFromPath, runSafe, applyProjectLoadResult]);

  const handleClearAndResetWorkspace = useCallback(async () => {
    clearAutosaveSnapshot();
    setPendingRecovery(null);
    setMissingProjectFiles([]);
    setHashMismatches([]);
    setLastProjectPath(null);
    if (isTauriRuntime()) {
      for (const ds of datasets) {
        await backend.removeDataset(ds.id).catch(() => {});
      }
    }
    setDatasets([]);
    setChains([]);
    setActiveChainId(null);
    setChainAnalysisById({});
    setActiveId(null);
    setSelectedIds([]);
    setActiveCycleByDataset({});
    setTraces([]);
    setBodeByDataset({});
    onWorkspaceReset?.();
    setProjectStatusMessage(t("project.resetDone"));
  }, [datasets, onWorkspaceReset, t]);

  const handleRemoveDataset = useCallback(
    async (id: string) => {
      if (isTauriRuntime()) {
        await backend.removeDataset(id);
      }
      const all = isTauriRuntime() ? await backend.listDatasets() : datasets.filter((d) => d.id !== id);
      setDatasets(all);
      setSelectedIds((prev) => prev.filter((x) => x !== id));
      setActiveCycleByDataset((prev) => {
        const next = { ...prev };
        delete next[id];
        return next;
      });
      setBodeByDataset((prev) => {
        const next = { ...prev };
        delete next[id];
        return next;
      });
      onDatasetRemoved?.(id);
      if (activeId === id) setActiveId(all[0]?.id ?? null);
    },
    [activeId, datasets, onDatasetRemoved]
  );

  const handleToggleMultiSelect = useCallback((id: string) => {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  }, []);

  const handleSelectDatasetCycle = useCallback((datasetId: string, cycle: number | "all") => {
    setActiveCycleByDataset((prev) => ({ ...prev, [datasetId]: cycle }));
  }, []);

  const handleBatchSelectDatasetCycles = useCallback((updates: Record<string, number | "all">) => {
    setActiveCycleByDataset((prev) => ({ ...prev, ...updates }));
  }, []);

  const handleAnalyzeChain = useCallback(
    async (chainId: string, runCnls = true) => {
      if (!isTauriRuntime()) return;
      await runSafe(async () => {
        const analysis = await backend.analyzeExperimentChain(chainId, runCnls);
        setChainAnalysisById((prev) => ({ ...prev, [chainId]: analysis }));
      });
    },
    [runSafe]
  );

  const handleApplyChainRs = useCallback(
    async (chainId: string, targetDatasetId: string | null, rsOhm: number) => {
      if (!isTauriRuntime()) return;
      await runSafe(async () => {
        const updated = await backend.applyChainRs(chainId, targetDatasetId, rsOhm);
        if (updated.length > 0) {
          setDatasets((prev) =>
            prev.map((d) => updated.find((u) => u.id === d.id) ?? d)
          );
          for (const u of updated) {
            onMetadataUpdated?.(u.id);
          }
          setProjectStatusMessage(
            `${t("chain.rsApplied")} (${updated.length}, Rs=${rsOhm.toFixed(3)} Ω)`
          );
        }
      });
    },
    [onMetadataUpdated, runSafe, t]
  );

  const handleUpdateMetadata = useCallback(
    async (meta: PhysicalMetadata) => {
      if (!activeDataset) return;
      try {
        const updated = isTauriRuntime()
          ? await backend.updateMetadata(activeDataset.id, meta)
          : { ...activeDataset, metadata: meta };
        setDatasets((prev) => prev.map((d) => (d.id === updated.id ? updated : d)));
        onMetadataUpdated?.(updated.id);
      } catch (err) {
        setErrorBanner(String(err));
      }
    },
    [activeDataset, onMetadataUpdated, setErrorBanner]
  );

  const handleWatchSync = useCallback(
    (
      all: DatasetSummary[],
      updatedDataset: DatasetSummary | null,
      autoFollow = true
    ) => {
      setDatasets(all);
      setActiveCycleByDataset((prev) => mergeDefaultCycles(prev, all));
      if (updatedDataset) {
        if (autoFollow || !activeIdRef.current) {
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
    (dataset: DatasetSummary, autoFollow = true) => {
      setDatasets((prev) => {
        const exists = prev.some((d) => d.id === dataset.id);
        const next = exists
          ? prev.map((d) => (d.id === dataset.id ? dataset : d))
          : [...prev, dataset];
        setActiveCycleByDataset((cPrev) => mergeDefaultCycles(cPrev, next));
        return next;
      });
      if (autoFollow || !activeIdRef.current || activeIdRef.current === dataset.id) {
        setActiveId(dataset.id);
        setSelectedIds((prev) => (prev.includes(dataset.id) ? prev : [dataset.id]));
      }
      preloadBodeIfEis(dataset);
      setLiveRefreshTick((n) => n + 1);
    },
    [preloadBodeIfEis]
  );

  return {
    datasets,
    chains,
    activeChainId,
    setActiveChainId,
    activeChain,
    activeChainAnalysis,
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
    activeBode,
    missingProjectFiles,
    dismissMissingFiles: () => setMissingProjectFiles([]),
    hashMismatches,
    projectStatusMessage,
    setProjectStatusMessage,
    lastProjectPath,
    pendingRecovery,
    dismissPendingRecovery: () => setPendingRecovery(null),
    loadFilePaths,
    loadProjectFromPath,
    handleImportFiles,
    handleImportWithProfile,
    handleLoadDemo,
    handleSaveProject,
    handleOpenProject,
    handleRelocateMissingFile,
    handleRestoreAutosave,
    handleClearAndResetWorkspace,
    handleRemoveDataset,
    handleToggleMultiSelect,
    handleSelectDatasetCycle,
    handleBatchSelectDatasetCycles,
    handleAnalyzeChain,
    handleApplyChainRs,
    handleUpdateMetadata,
    handleWatchSync,
    handleStreamDataset,
  };
}
