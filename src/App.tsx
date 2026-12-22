import React, { useCallback, useEffect, useMemo, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { UploadCloud } from "lucide-react";
import { backend, isTauriRuntime, pickFilesNative } from "./api/bridge";
import { TopRibbon } from "./components/TopRibbon";
import { ProjectExplorer } from "./components/ProjectExplorer";
import type { PeakGroupId, PlotTrace } from "./components/ScientificChart";
import { PlotDeck, defaultSubTabForModule } from "./components/PlotDeck";
import {
  AnalysisWorkbench,
  type AnalysisResultsBundle,
  type AnalysisTab,
  type GcdRunConfig,
} from "./components/AnalysisWorkbench";
import { InspectorPanel } from "./components/InspectorPanel";
import { MobileNav, type MobileTab } from "./components/MobileNav";
import { ThemeStudioModal } from "./components/ThemeStudioModal";
import { ExportModal } from "./components/ExportModal";
import { FormatWizardModal } from "./components/FormatWizardModal";
import { useI18n } from "./i18n";
import { DEFAULT_DISPLAY_UNITS } from "./utils/units";
import type {
  CustomImportProfile,
  DatasetSummary,
  DisplayUnitPrefs,
  EisBodeSpectrum,
  ExportFormat,
  PhysicalMetadata,
  PublicationPreset,
} from "./types/electrochem";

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

export const App: React.FC = () => {
  const { t } = useI18n();
  const [datasets, setDatasets] = useState<DatasetSummary[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [selectedCycle, setSelectedCycle] = useState<number | null>(null);
  const [xCol, setXCol] = useState("e_we_v");
  const [yCol, setYCol] = useState("current_a");
  const [displayUnits, setDisplayUnits] = useState<DisplayUnitPrefs>(DEFAULT_DISPLAY_UNITS);
  const [traces, setTraces] = useState<PlotTrace[]>([]);
  const [renderMeta, setRenderMeta] = useState({ original: 0, rendered: 0, strategy: "" });

  const [analysisTab, setAnalysisTab] = useState<AnalysisTab>("cv");
  const [activeSubTab, setActiveSubTab] = useState<string>("raw");
  const [peakGroup, setPeakGroup] = useState<PeakGroupId>("A");

  // Strictly isolated per-dataset analysis results, EIS Bode cache, and dirty flags
  const [resultsByDataset, setResultsByDataset] = useState<Record<string, AnalysisResultsBundle>>(
    {}
  );
  const [bodeByDataset, setBodeByDataset] = useState<Record<string, EisBodeSpectrum>>({});
  const [paramsDirtyByDataset, setParamsDirtyByDataset] = useState<Record<string, boolean>>({});
  const [recomputeSignal, setRecomputeSignal] = useState(0);

  const [isDraggingFiles, setIsDraggingFiles] = useState(false);
  const [busy, setBusy] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  // Desktop collapsible 4-zone panels + iOS/Mobile active tab
  const [leftOpen, setLeftOpen] = useState(true);
  const [rightOpen, setRightOpen] = useState(true);
  const [mobileTab, setMobileTab] = useState<MobileTab>("plot");

  // Modals
  const [themeModalOpen, setThemeModalOpen] = useState(false);
  const [exportModalOpen, setExportModalOpen] = useState(false);
  const [wizardModalOpen, setWizardModalOpen] = useState(false);

  const activeDataset = useMemo(
    () => datasets.find((d) => d.id === activeId) ?? null,
    [datasets, activeId]
  );

  // Active dataset's isolated result bundle (never leaks results from another file!)
  const results: AnalysisResultsBundle = useMemo(
    () => (activeId ? resultsByDataset[activeId] ?? EMPTY_RESULTS : EMPTY_RESULTS),
    [activeId, resultsByDataset]
  );

  const activeBode: EisBodeSpectrum | null = useMemo(
    () => (activeId ? bodeByDataset[activeId] ?? null : null),
    [activeId, bodeByDataset]
  );

  const activeParamsDirty = activeId ? Boolean(paramsDirtyByDataset[activeId]) : false;

  const updateResultsForIds = useCallback(
    (ids: string[], updater: (prev: AnalysisResultsBundle) => AnalysisResultsBundle) => {
      if (ids.length === 0) return;
      setResultsByDataset((prev) => {
        const next = { ...prev };
        for (const id of ids) {
          next[id] = updater(prev[id] ?? EMPTY_RESULTS);
        }
        return next;
      });
      setParamsDirtyByDataset((prev) => {
        const next = { ...prev };
        for (const id of ids) {
          next[id] = false;
        }
        return next;
      });
    },
    []
  );

  const loadFilePaths = useCallback(async (paths: string[]) => {
    if (!paths.length) return;
    if (!isTauriRuntime()) {
      setErrorBanner(
        "Launch inside Tauri desktop/iOS runtime (`npm run tauri:dev`) to load local files."
      );
      return;
    }
    setBusy(true);
    setErrorBanner(null);
    try {
      const loaded: DatasetSummary[] = [];
      for (const p of paths) {
        loaded.push(await backend.loadFile(p));
      }
      const all = await backend.listDatasets();
      setDatasets(all);
      if (loaded.length > 0) {
        setActiveId(loaded[0].id);
        setSelectedIds(loaded.map((d) => d.id));
      }
    } catch (err) {
      setErrorBanner(String(err));
    } finally {
      setBusy(false);
    }
  }, []);

  // Native Tauri v2 OS Drag-and-Drop listener (getCurrentWebview().onDragDropEvent)
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let unlisten: (() => void) | null = null;
    let disposed = false;

    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setIsDraggingFiles(true);
        } else if (event.payload.type === "leave") {
          setIsDraggingFiles(false);
        } else if (event.payload.type === "drop") {
          setIsDraggingFiles(false);
          if (event.payload.paths.length > 0) {
            void loadFilePaths(event.payload.paths);
          }
        }
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Fallback HTML5 drag-drop still handles browser preview environments
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [loadFilePaths]);

  // Auto-select technique-appropriate analysis tab, axes, and sub-tab when active dataset switches
  useEffect(() => {
    if (!activeDataset) return;
    setXCol(activeDataset.default_x_col);
    setYCol(activeDataset.default_y_col);
    setSelectedCycle(null);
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

    // Preload EIS Bode spectrum when selecting an impedance dataset
    if (
      isTauriRuntime() &&
      (tech === "PEIS" || tech === "GEIS" || tech === "MottSchottky") &&
      !bodeByDataset[activeDataset.id]
    ) {
      backend
        .getEisBode(activeDataset.id)
        .then((spec) => {
          setBodeByDataset((prev) => ({ ...prev, [activeDataset.id]: spec }));
        })
        .catch(() => {
          // Non-fatal if dataset lacks impedance columns
        });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeDataset?.id]);

  // Fetch non-destructive LTTB/Min-Max visual proxy series whenever selection or axes change
  const refreshPlot = useCallback(async () => {
    if (!isTauriRuntime() || !activeDataset) return;
    const idsToPlot =
      analysisTab === "cv" && selectedIds.length > 1
        ? selectedIds
        : [activeDataset.id];
    try {
      const fetched: PlotTrace[] = [];
      let origTotal = 0;
      let rendTotal = 0;
      let strat = "";
      for (let i = 0; i < idsToPlot.length; i++) {
        const ds = datasets.find((d) => d.id === idsToPlot[i]);
        if (!ds) continue;
        const series = await backend.getPlotSeries(ds.id, xCol, yCol, selectedCycle, 4000);
        origTotal += series.original_count;
        rendTotal += series.rendered_count;
        strat = series.strategy;
        fetched.push({
          id: ds.id,
          label: ds.name,
          x: series.x,
          y: series.y,
          colorIndex: i,
        });
      }

      // Overlay EIS CNLS fitted Nyquist curve if active on raw view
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
    selectedCycle,
    results.circuitFit,
    t,
  ]);

  useEffect(() => {
    void refreshPlot();
  }, [refreshPlot]);

  const handleImportFiles = useCallback(async () => {
    try {
      const paths = await pickFilesNative();
      await loadFilePaths(paths);
    } catch (err) {
      setErrorBanner(String(err));
    }
  }, [loadFilePaths]);

  // Keyboard shortcuts on Windows desktop (Ctrl+O Import, Ctrl+E Export)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "o") {
        e.preventDefault();
        void handleImportFiles();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "e") {
        e.preventDefault();
        if (activeDataset) setExportModalOpen(true);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleImportFiles, activeDataset]);

  const handleImportWithProfile = async (path: string, profile: CustomImportProfile) => {
    setBusy(true);
    setErrorBanner(null);
    try {
      const ds = await backend.loadFile(path, profile);
      const all = await backend.listDatasets();
      setDatasets(all);
      setActiveId(ds.id);
      setSelectedIds([ds.id]);
    } catch (err) {
      setErrorBanner(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleLoadDemo = async () => {
    if (!isTauriRuntime()) {
      setErrorBanner(
        "Launch inside Tauri desktop/iOS runtime (`npm run tauri:dev`) to run native Rust core."
      );
      return;
    }
    setBusy(true);
    setErrorBanner(null);
    try {
      const loaded = await backend.loadDemoWorkspace();
      const all = await backend.listDatasets();
      setDatasets(all);
      const cvIds = loaded.filter((d) => d.metadata.technique === "CV").map((d) => d.id);
      setActiveId(loaded[0]?.id ?? null);
      setSelectedIds(cvIds.length ? cvIds : loaded.slice(0, 1).map((d) => d.id));
    } catch (err) {
      setErrorBanner(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleRemoveDataset = async (id: string) => {
    await backend.removeDataset(id);
    const all = await backend.listDatasets();
    setDatasets(all);
    setSelectedIds((prev) => prev.filter((x) => x !== id));
    setResultsByDataset((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    setBodeByDataset((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    setParamsDirtyByDataset((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    if (activeId === id) {
      setActiveId(all[0]?.id ?? null);
    }
  };

  const handleToggleMultiSelect = (id: string) => {
    setSelectedIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  const handleUpdateMetadata = async (meta: PhysicalMetadata) => {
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
  };

  const cvTargetIds = useMemo(() => {
    const cvSel = selectedIds.filter(
      (id) => datasets.find((d) => d.id === id)?.metadata.technique === "CV"
    );
    if (cvSel.length > 0) return cvSel;
    if (selectedIds.length > 0) return selectedIds;
    return activeId ? [activeId] : [];
  }, [selectedIds, datasets, activeId]);

  const runSafe = async (fn: () => Promise<void>) => {
    setBusy(true);
    setErrorBanner(null);
    try {
      await fn();
    } catch (err) {
      setErrorBanner(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleExport = async (
    format: ExportFormat,
    targetPath: string,
    preset: PublicationPreset
  ) => {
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
  };

  // HTML5 Drag-and-Drop Fallback (for browser dev/testing environments)
  const handleHtmlDragOver = (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    if (!isTauriRuntime()) setIsDraggingFiles(true);
  };
  const handleHtmlDragLeave = (e: React.DragEvent<HTMLDivElement>) => {
    if (e.currentTarget === e.target && !isTauriRuntime()) {
      setIsDraggingFiles(false);
    }
  };
  const handleHtmlDrop = (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setIsDraggingFiles(false);
    if (isTauriRuntime()) return;
    const files = Array.from(e.dataTransfer.files);
    const paths = files
      .map((f) => (f as File & { path?: string }).path ?? f.name)
      .filter(Boolean);
    if (paths.length > 0) {
      void loadFilePaths(paths);
    }
  };

  const handleChangeAnalysisTab = (tab: AnalysisTab) => {
    setAnalysisTab(tab);
    setActiveSubTab(defaultSubTabForModule(tab));
  };

  const handleGcdAnalyze = (cfg: GcdRunConfig) => {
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
      setMobileTab("plot");
    });
  };

  return (
    <div
      className="relative flex flex-col h-full w-full overflow-hidden"
      onDragOver={handleHtmlDragOver}
      onDragLeave={handleHtmlDragLeave}
      onDrop={handleHtmlDrop}
    >
      {/* Full-Window Drag-and-Drop Highlight Overlay */}
      {isDraggingFiles && (
        <div
          data-testid="drag-drop-overlay"
          className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-6"
          style={{ backgroundColor: "rgba(15, 23, 42, 0.72)" }}
        >
          <div
            className="ec-panel rounded-2xl border-2 border-dashed px-10 py-8 flex flex-col items-center gap-2 text-center shadow-2xl"
            style={{ borderColor: "var(--ec-accent)" }}
          >
            <UploadCloud size={42} style={{ color: "var(--ec-accent)" }} />
            <div className="text-base font-bold">{t("drop.overlayTitle")}</div>
            <div className="text-xs max-w-md" style={{ color: "var(--ec-text-muted)" }}>
              {t("drop.overlaySub")}
            </div>
          </div>
        </div>
      )}

      {/* Zone 1: Compact Top Ribbon */}
      <TopRibbon
        onImport={() => void handleImportFiles()}
        onOpenWizard={() => setWizardModalOpen(true)}
        onLoadDemo={() => void handleLoadDemo()}
        onOpenExport={() => setExportModalOpen(true)}
        onOpenThemeStudio={() => setThemeModalOpen(true)}
        leftOpen={leftOpen}
        rightOpen={rightOpen}
        onToggleLeft={() => setLeftOpen((v) => !v)}
        onToggleRight={() => setRightOpen((v) => !v)}
        hasActiveDataset={activeDataset !== null}
      />

      {errorBanner && (
        <div
          className="px-3 py-1.5 text-xs flex items-center justify-between border-b shrink-0"
          style={{
            backgroundColor: "#7F1D1D",
            color: "#FEF2F2",
            borderColor: "var(--ec-border)",
          }}
        >
          <span className="truncate">{errorBanner}</span>
          <button
            type="button"
            onClick={() => setErrorBanner(null)}
            className="underline ml-2 cursor-pointer"
          >
            {t("common.close")}
          </button>
        </div>
      )}

      {/* Main Responsive Workspace (Desktop 4-Zone / iOS Adaptive Tabbed View) */}
      <main className="flex-1 flex overflow-hidden min-h-0">
        {/* Zone 2: Collapsible Left Project Explorer */}
        <div
          className={`${
            mobileTab === "files" ? "flex w-full" : "hidden"
          } md:flex flex-col shrink-0 transition-all overflow-hidden ${
            leftOpen ? "md:w-64 lg:w-72" : "md:w-0 md:hidden"
          }`}
        >
          <ProjectExplorer
            datasets={datasets}
            activeId={activeId}
            selectedIds={selectedIds}
            selectedCycle={selectedCycle}
            isDragging={isDraggingFiles}
            onSelectActive={(id) => {
              setActiveId(id);
              setMobileTab("plot");
            }}
            onToggleMultiSelect={handleToggleMultiSelect}
            onRemoveDataset={(id) => void handleRemoveDataset(id)}
            onSelectCycle={setSelectedCycle}
            onLoadLinkedFile={(fp) => void loadFilePaths([fp])}
            onImportClick={() => void handleImportFiles()}
          />
        </div>

        {/* Zone 3: Central Multi-View ECharts Plot Deck */}
        <section
          className={`${
            mobileTab === "plot" ? "flex" : "hidden"
          } md:flex flex-1 flex-col min-w-0 overflow-hidden`}
        >
          <PlotDeck
            analysisTab={analysisTab}
            activeSubTab={activeSubTab}
            onChangeSubTab={setActiveSubTab}
            activeDataset={activeDataset}
            results={results}
            bodeSpectrum={activeBode}
            traces={traces}
            xCol={xCol}
            yCol={yCol}
            onChangeAxes={(nx, ny) => {
              setXCol(nx);
              setYCol(ny);
            }}
            displayUnits={displayUnits}
            onChangeDisplayUnits={setDisplayUnits}
            renderMeta={renderMeta}
            peakGroup={peakGroup}
            onChangePeakGroup={setPeakGroup}
            onClearPeaks={() => {
              const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
              updateResultsForIds(ids, (r) => ({ ...r, peaks: [] }));
            }}
            onDeletePeak={(idx) => {
              const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
              updateResultsForIds(ids, (r) => ({
                ...r,
                peaks: r.peaks.filter((_, i) => i !== idx),
              }));
            }}
            onPickPoint={(xv, yv, grp) => {
              if (!activeDataset) return;
              const ids = cvTargetIds.length ? cvTargetIds : [activeDataset.id];
              void runSafe(async () => {
                const p = await backend.cvPickPoint(activeDataset.id, xv, yv, grp);
                if (p) updateResultsForIds(ids, (r) => ({ ...r, peaks: [...r.peaks, p] }));
              });
            }}
            onPickLine={(x1, y1, x2, y2, grp) => {
              if (cvTargetIds.length === 0) return;
              void runSafe(async () => {
                const ps = await backend.cvPickLine(cvTargetIds, x1, y1, x2, y2, grp);
                updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: [...r.peaks, ...ps] }));
              });
            }}
            onPickBox={(xmin, xmax, ymin, ymax, grp) => {
              if (cvTargetIds.length === 0) return;
              void runSafe(async () => {
                const ps = await backend.cvPickBox(cvTargetIds, xmin, xmax, ymin, ymax, grp);
                updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: [...r.peaks, ...ps] }));
              });
            }}
            onOpenExport={() => setExportModalOpen(true)}
          />
        </section>

        {/* Zone 4: Collapsible Right Analysis Workbench & Diagnostics Inspector */}
        <aside
          className={`${
            mobileTab === "analyze" || mobileTab === "inspect" ? "flex w-full" : "hidden"
          } md:flex flex-col ec-panel border-l shrink-0 overflow-hidden ${
            rightOpen ? "md:w-80 lg:w-96" : "md:w-0 md:hidden"
          }`}
        >
          <div
            className={`${
              mobileTab === "inspect" ? "hidden md:block" : "block"
            } border-b shrink-0`}
            style={{ borderColor: "var(--ec-border)" }}
          >
            <AnalysisWorkbench
              activeTab={analysisTab}
              onChangeTab={handleChangeAnalysisTab}
              activeDataset={activeDataset}
              selectedCvCount={cvTargetIds.length}
              busy={busy}
              results={results}
              recomputeSignal={recomputeSignal}
              onCvAutoPeaks={() =>
                void runSafe(async () => {
                  const peaks = await backend.cvAutoPeaks(cvTargetIds, selectedCycle, 0.08);
                  updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks }));
                  setActiveSubTab("raw");
                })
              }
              onCvDunn={(gridPoints, smoothWindow) =>
                void runSafe(async () => {
                  const dunn = await backend.cvRunDunn(cvTargetIds, gridPoints, smoothWindow);
                  updateResultsForIds(cvTargetIds, (r) => ({ ...r, dunn }));
                  setActiveSubTab("dunn");
                  setMobileTab("plot");
                })
              }
              onCvKinetics={(p) =>
                void runSafe(async () => {
                  const kinetics = await backend.cvRunKinetics(results.peaks, {
                    ...p,
                    diffusion_coeff_cm2_s: null,
                  });
                  updateResultsForIds(cvTargetIds, (r) => ({ ...r, kinetics }));
                  setActiveSubTab("b_value");
                  setMobileTab("plot");
                })
              }
              onCvTrasattiEcsa={() =>
                void runSafe(async () => {
                  const trasatti = await backend.cvRunTrasatti(cvTargetIds);
                  const ecsa = await backend.cvRunEcsa(
                    cvTargetIds,
                    null,
                    activeDataset?.metadata.electrode_area_cm2 ?? 1.0,
                    40e-6
                  );
                  updateResultsForIds(cvTargetIds, (r) => ({ ...r, trasatti, ecsa }));
                  setActiveSubTab("trasatti_ecsa");
                  setMobileTab("plot");
                })
              }
              onGcdAnalyze={handleGcdAnalyze}
              onEisLinKk={() => {
                if (!activeDataset) return;
                const targetId = activeDataset.id;
                void runSafe(async () => {
                  const linKk = await backend.eisLinKk(targetId, null, 1e-6);
                  updateResultsForIds([targetId], (r) => ({ ...r, linKk }));
                  setActiveSubTab("linkk");
                  setMobileTab("plot");
                });
              }}
              onEisFit={(circuit) => {
                if (!activeDataset) return;
                const targetId = activeDataset.id;
                void runSafe(async () => {
                  const circuitFit = await backend.eisFitCircuit(targetId, circuit);
                  updateResultsForIds([targetId], (r) => ({ ...r, circuitFit }));
                  setActiveSubTab("nyquist");
                  setMobileTab("plot");
                });
              }}
              onEisDrt={(lambda) => {
                if (!activeDataset) return;
                const targetId = activeDataset.id;
                void runSafe(async () => {
                  const drt = await backend.eisDrt(targetId, 60, lambda);
                  updateResultsForIds([targetId], (r) => ({ ...r, drt }));
                  setActiveSubTab("drt");
                  setMobileTab("plot");
                });
              }}
              onLsvAnalyze={(eqPotential, irFrac, rsOhm) => {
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
                  setMobileTab("plot");
                });
              }}
              onGittAnalyze={(molarVol, molarMass) => {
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
                  setMobileTab("plot");
                });
              }}
            />
          </div>

          <div
            className={`${
              mobileTab === "analyze" ? "hidden md:block" : "block"
            } flex-1 overflow-y-auto`}
          >
            <InspectorPanel
              dataset={activeDataset}
              results={results}
              paramsDirty={activeParamsDirty}
              onUpdateMetadata={(m) => void handleUpdateMetadata(m)}
              onRecompute={() => setRecomputeSignal((n) => n + 1)}
              onJumpToGcdTable={() => {
                setAnalysisTab("gcd");
                setActiveSubTab("table");
                setMobileTab("plot");
              }}
            />
          </div>
        </aside>
      </main>

      {/* iOS / Mobile Adaptive Bottom Navigation */}
      <MobileNav activeTab={mobileTab} onChangeTab={setMobileTab} />

      {/* Modals */}
      <ThemeStudioModal open={themeModalOpen} onClose={() => setThemeModalOpen(false)} />
      <ExportModal
        open={exportModalOpen}
        datasetName={activeDataset?.name ?? "electrochem_dataset"}
        onClose={() => setExportModalOpen(false)}
        onExport={handleExport}
      />
      <FormatWizardModal
        open={wizardModalOpen}
        onClose={() => setWizardModalOpen(false)}
        onImportWithProfile={handleImportWithProfile}
      />
    </div>
  );
};

export default App;
