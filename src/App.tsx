import React, { useCallback, useEffect, useMemo, useState } from "react";
import { backend, isTauriRuntime, pickFilesNative } from "./api/bridge";
import { TopRibbon } from "./components/TopRibbon";
import { ProjectExplorer } from "./components/ProjectExplorer";
import { ScientificChart, type PlotTrace } from "./components/ScientificChart";
import {
  AnalysisWorkbench,
  type AnalysisResultsBundle,
  type AnalysisTab,
} from "./components/AnalysisWorkbench";
import { InspectorPanel } from "./components/InspectorPanel";
import { MobileNav, type MobileTab } from "./components/MobileNav";
import { ThemeStudioModal } from "./components/ThemeStudioModal";
import { ExportModal } from "./components/ExportModal";
import { FormatWizardModal } from "./components/FormatWizardModal";
import { useI18n } from "./i18n";
import type {
  CustomImportProfile,
  DatasetSummary,
  ExportFormat,
  PhysicalMetadata,
  PublicationPreset,
} from "./types/electrochem";

const EMPTY_RESULTS: AnalysisResultsBundle = {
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

export const App: React.FC = () => {
  const { t } = useI18n();
  const [datasets, setDatasets] = useState<DatasetSummary[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [selectedCycle, setSelectedCycle] = useState<number | null>(null);
  const [xCol, setXCol] = useState("e_we_v");
  const [yCol, setYCol] = useState("current_a");
  const [traces, setTraces] = useState<PlotTrace[]>([]);
  const [renderMeta, setRenderMeta] = useState({ original: 0, rendered: 0, strategy: "" });

  const [analysisTab, setAnalysisTab] = useState<AnalysisTab>("cv");
  const [results, setResults] = useState<AnalysisResultsBundle>(EMPTY_RESULTS);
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

  // Auto-select technique-appropriate analysis tab & axes when active dataset switches
  useEffect(() => {
    if (!activeDataset) return;
    setXCol(activeDataset.default_x_col);
    setYCol(activeDataset.default_y_col);
    setSelectedCycle(null);
    const tech = activeDataset.metadata.technique;
    if (tech === "CV") setAnalysisTab("cv");
    else if (tech === "GCD") setAnalysisTab("gcd");
    else if (tech === "PEIS" || tech === "GEIS" || tech === "MottSchottky") setAnalysisTab("eis");
    else if (tech === "LSV") setAnalysisTab("lsv");
    else if (tech === "GITT" || tech === "PITT" || tech === "CA" || tech === "CP" || tech === "OCV")
      setAnalysisTab("transient");
  }, [activeDataset]);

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

      // Overlay EIS CNLS fitted Nyquist curve if active
      if (analysisTab === "eis" && results.circuitFit && xCol === "z_re_ohm") {
        fetched.push({
          id: "eis_fit_overlay",
          label: `Fit (${results.circuitFit.circuit})`,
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
  }, [activeDataset, analysisTab, selectedIds, datasets, xCol, yCol, selectedCycle, results.circuitFit]);

  useEffect(() => {
    void refreshPlot();
  }, [refreshPlot]);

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
  });

  const handleImportFiles = async () => {
    try {
      const paths = await pickFilesNative();
      if (!paths.length) return;
      setBusy(true);
      setErrorBanner(null);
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
  };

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
      setErrorBanner("Launch inside Tauri desktop/iOS runtime (`npm run tauri:dev`) to run native Rust core.");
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
      const updated = await backend.updateMetadata(activeDataset.id, meta);
      setDatasets((prev) => prev.map((d) => (d.id === updated.id ? updated : d)));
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

  const equalAspect =
    xCol === "z_re_ohm" && (yCol === "neg_z_im_ohm" || yCol === "z_im_ohm");

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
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
            onSelectActive={(id) => {
              setActiveId(id);
              setMobileTab("plot");
            }}
            onToggleMultiSelect={handleToggleMultiSelect}
            onRemoveDataset={(id) => void handleRemoveDataset(id)}
            onSelectCycle={setSelectedCycle}
            onLoadLinkedFile={(fp) =>
              void runSafe(async () => {
                const ds = await backend.loadFile(fp);
                setDatasets(await backend.listDatasets());
                setActiveId(ds.id);
              })
            }
            onImportClick={() => void handleImportFiles()}
          />
        </div>

        {/* Zone 3: Central High-FPS uPlot Scientific Viewport */}
        <section
          className={`${
            mobileTab === "plot" ? "flex" : "hidden"
          } md:flex flex-1 flex-col min-w-0 overflow-hidden`}
        >
          <ScientificChart
            traces={traces}
            xLabel={xCol}
            yLabel={yCol}
            availableColumns={activeDataset?.available_columns ?? [xCol, yCol]}
            xCol={xCol}
            yCol={yCol}
            onChangeAxes={(nx, ny) => {
              setXCol(nx);
              setYCol(ny);
            }}
            equalAspect={equalAspect}
            peaks={analysisTab === "cv" ? results.peaks : []}
            originalCount={renderMeta.original}
            renderedCount={renderMeta.rendered}
            renderStrategy={renderMeta.strategy}
            onPickPoint={(xv, yv) => {
              if (!activeDataset) return;
              void runSafe(async () => {
                const p = await backend.cvPickPoint(activeDataset.id, xv, yv, "A");
                if (p) setResults((r) => ({ ...r, peaks: [...r.peaks, p] }));
              });
            }}
            onPickLine={(x1, y1, x2, y2) => {
              if (cvTargetIds.length === 0) return;
              void runSafe(async () => {
                const ps = await backend.cvPickLine(cvTargetIds, x1, y1, x2, y2, "A");
                setResults((r) => ({ ...r, peaks: [...r.peaks, ...ps] }));
              });
            }}
            onPickBox={(xmin, xmax, ymin, ymax) => {
              if (cvTargetIds.length === 0) return;
              void runSafe(async () => {
                const ps = await backend.cvPickBox(cvTargetIds, xmin, xmax, ymin, ymax, "A");
                setResults((r) => ({ ...r, peaks: [...r.peaks, ...ps] }));
              });
            }}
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
              onChangeTab={setAnalysisTab}
              activeDataset={activeDataset}
              selectedCvCount={cvTargetIds.length}
              busy={busy}
              results={results}
              onCvAutoPeaks={() =>
                void runSafe(async () => {
                  const peaks = await backend.cvAutoPeaks(cvTargetIds, selectedCycle, 0.08);
                  setResults((r) => ({ ...r, peaks }));
                })
              }
              onCvDunn={(gridPoints, smoothWindow) =>
                void runSafe(async () => {
                  const dunn = await backend.cvRunDunn(cvTargetIds, gridPoints, smoothWindow);
                  setResults((r) => ({ ...r, dunn }));
                })
              }
              onCvKinetics={(p) =>
                void runSafe(async () => {
                  const kinetics = await backend.cvRunKinetics(results.peaks, {
                    ...p,
                    diffusion_coeff_cm2_s: null,
                  });
                  setResults((r) => ({ ...r, kinetics }));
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
                  setResults((r) => ({ ...r, trasatti, ecsa }));
                })
              }
              onGcdAnalyze={(irMode, smoothWin) => {
                if (!activeDataset) return;
                void runSafe(async () => {
                  const gcd = await backend.gcdAnalyze(activeDataset.id, {
                    active_mass_g: activeDataset.metadata.active_mass_g ?? 1e-3,
                    electrode_area_cm2: activeDataset.metadata.electrode_area_cm2 ?? 1.0,
                    applied_current_a: activeDataset.metadata.applied_current_a,
                    ir_drop_mode: irMode,
                    dqdv_smooth_window: smoothWin,
                    dqdv_poly_order: 3,
                  });
                  setResults((r) => ({ ...r, gcd }));
                });
              }}
              onEisLinKk={() => {
                if (!activeDataset) return;
                void runSafe(async () => {
                  const linKk = await backend.eisLinKk(activeDataset.id, null, 1e-6);
                  setResults((r) => ({ ...r, linKk }));
                });
              }}
              onEisFit={(circuit) => {
                if (!activeDataset) return;
                void runSafe(async () => {
                  const circuitFit = await backend.eisFitCircuit(activeDataset.id, circuit);
                  setResults((r) => ({ ...r, circuitFit }));
                });
              }}
              onEisDrt={(lambda) => {
                if (!activeDataset) return;
                void runSafe(async () => {
                  const drt = await backend.eisDrt(activeDataset.id, 60, lambda);
                  setResults((r) => ({ ...r, drt }));
                });
              }}
              onLsvAnalyze={(eqPotential, irFrac, rsOhm) => {
                if (!activeDataset) return;
                void runSafe(async () => {
                  const lsv = await backend.lsvTafel(activeDataset.id, {
                    electrode_area_cm2: activeDataset.metadata.electrode_area_cm2 ?? 1.0,
                    uncompensated_r_ohm: rsOhm,
                    ir_compensation_fraction: irFrac,
                    equilibrium_potential_v: eqPotential,
                    tafel_j_min_ma_cm2: null,
                    tafel_j_max_ma_cm2: null,
                  });
                  setResults((r) => ({ ...r, lsv }));
                });
              }}
              onGittAnalyze={(molarVol, molarMass) => {
                if (!activeDataset) return;
                void runSafe(async () => {
                  const gitt = await backend.transientGitt(activeDataset.id, {
                    active_mass_g: activeDataset.metadata.active_mass_g ?? 5e-3,
                    molar_volume_cm3_mol: molarVol,
                    molar_mass_g_mol: molarMass,
                    electrode_area_cm2: activeDataset.metadata.electrode_area_cm2 ?? 1.0,
                    pulse_threshold_frac: 0.1,
                  });
                  setResults((r) => ({ ...r, gitt }));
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
              onUpdateMetadata={(m) => void handleUpdateMetadata(m)}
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
