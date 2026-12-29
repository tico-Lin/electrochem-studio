import React, { useCallback, useEffect, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  AlertTriangle,
  FolderSearch,
  RotateCcw,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  UploadCloud,
} from "lucide-react";
import { isTauriRuntime } from "./api/bridge";
import { TopRibbon } from "./components/TopRibbon";
import { ProjectExplorer } from "./components/ProjectExplorer";
import { PlotDeck } from "./components/PlotDeck";
import { AnalysisWorkbench } from "./components/AnalysisWorkbench";
import { InspectorPanel } from "./components/InspectorPanel";
import { MobileNav, type MobileTab } from "./components/MobileNav";
import { ThemeStudioModal } from "./components/ThemeStudioModal";
import { ExportModal } from "./components/ExportModal";
import { FormatWizardModal } from "./components/FormatWizardModal";
import { InstrumentModal } from "./components/InstrumentModal";
import { LogConsoleDrawer } from "./components/LogConsoleDrawer";
import { LiveWorkbench } from "./components/LiveWorkbench";
import { UpdaterModal } from "./components/UpdaterModal";
import { useAppLogs } from "./hooks/useAppLogs";
import { useAutoUpdater } from "./hooks/useAutoUpdater";
import { useInstrumentSession } from "./hooks/useInstrumentSession";
import type { WorkspaceViewMode } from "./types/electrochem";
import {
  EMPTY_RESULTS,
  mergeDefaultCycles,
  shouldIgnoreGlobalShortcut,
  useWorkspaceController,
} from "./hooks/useWorkspaceController";
import { useI18n } from "./i18n";

export { EMPTY_RESULTS, mergeDefaultCycles, shouldIgnoreGlobalShortcut };

type RightPanelTab = "analyze" | "inspect";

export const App: React.FC = () => {
  const { t } = useI18n();

  // Top-level workspace mode: Analysis Studio vs Independent Full-Page Live Workbench
  const [workspaceView, setWorkspaceView] = useState<WorkspaceViewMode>("analysis");

  // Desktop collapsible panels + right-panel 2-tab switcher (zero nested scrollbars!) + iOS mobile tab
  const [leftOpen, setLeftOpen] = useState(true);
  const [rightOpen, setRightOpen] = useState(true);
  const [rightTab, setRightTab] = useState<RightPanelTab>("analyze");
  const [mobileTab, setMobileTab] = useState<MobileTab>("plot");
  const [isDraggingFiles, setIsDraggingFiles] = useState(false);
  const [logsOpen, setLogsOpen] = useState(false);

  // Modals
  const [themeModalOpen, setThemeModalOpen] = useState(false);
  const [exportModalOpen, setExportModalOpen] = useState(false);
  const [wizardModalOpen, setWizardModalOpen] = useState(false);
  const [instrumentModalOpen, setInstrumentModalOpen] = useState(false);
  const [updaterModalOpen, setUpdaterModalOpen] = useState(false);

  const focusPlot = useCallback(() => setMobileTab("plot"), []);
  const ws = useWorkspaceController(focusPlot);
  const appLogs = useAppLogs();
  const updater = useAutoUpdater();

  const inst = useInstrumentSession({
    onWatchSync: ws.handleWatchSync,
    onStreamDataset: ws.handleStreamDataset,
  });

  // Native Tauri v2 OS Drag-and-Drop listener (supports data files AND `.ecproj` project files)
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
            void ws.loadFilePaths(event.payload.paths);
          }
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [ws.loadFilePaths]);

  // Global desktop keyboard shortcuts (auto-yield when an input/textarea/select has focus):
  // Ctrl/Cmd+O Import | Ctrl/Cmd+S Save Project | Ctrl/Cmd+E Export | Ctrl/Cmd+Z Undo EIS circuit
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      if (shouldIgnoreGlobalShortcut(e.target)) return;
      const key = e.key.toLowerCase();
      if (key === "o") {
        e.preventDefault();
        void ws.handleImportFiles();
      } else if (key === "s") {
        e.preventDefault();
        void ws.handleSaveProject();
      } else if (key === "e") {
        e.preventDefault();
        if (ws.activeDataset) setExportModalOpen(true);
      } else if (key === "z" && !e.shiftKey && ws.analysisTab === "eis") {
        e.preventDefault();
        ws.triggerEisUndo();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    ws.handleImportFiles,
    ws.handleSaveProject,
    ws.activeDataset,
    ws.analysisTab,
    ws.triggerEisUndo,
  ]);

  // HTML5 Drag-and-Drop Fallback for browser preview/testing
  const handleHtmlDragOver = (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    if (!isTauriRuntime()) setIsDraggingFiles(true);
  };
  const handleHtmlDragLeave = (e: React.DragEvent<HTMLDivElement>) => {
    if (e.currentTarget === e.target && !isTauriRuntime()) setIsDraggingFiles(false);
  };
  const handleHtmlDrop = (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setIsDraggingFiles(false);
    if (isTauriRuntime()) return;
    const paths = Array.from(e.dataTransfer.files)
      .map((f) => (f as File & { path?: string }).path ?? f.name)
      .filter(Boolean);
    if (paths.length > 0) void ws.loadFilePaths(paths);
  };

  // Sync mobile tab selection with right-panel tab
  const effectiveRightTab: RightPanelTab =
    mobileTab === "inspect" ? "inspect" : mobileTab === "analyze" ? "analyze" : rightTab;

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
        workspaceView={workspaceView}
        onChangeWorkspaceView={setWorkspaceView}
        liveCompletedBadge={Boolean(inst.lastCompletedEvent)}
        onImport={() => void ws.handleImportFiles()}
        onOpenProject={() => void ws.handleOpenProject()}
        onSaveProject={() => void ws.handleSaveProject()}
        onOpenWizard={() => setWizardModalOpen(true)}
        onLoadDemo={() => void ws.handleLoadDemo()}
        onOpenExport={() => setExportModalOpen(true)}
        onOpenThemeStudio={() => setThemeModalOpen(true)}
        onOpenInstrument={() => setWorkspaceView("live")}
        liveInstrumentActive={inst.liveInstrumentActive}
        halConnected={inst.halConnected}
        halAnyRunning={inst.halAnyRunning}
        estopLatched={inst.estopLatched}
        onTriggerEstop={() => void inst.triggerGlobalEstop()}
        logsOpen={logsOpen}
        logErrorCount={appLogs.errorCount}
        onToggleLogs={() => setLogsOpen((v) => !v)}
        updateAvailable={Boolean(updater.checkResult?.update_available)}
        latestVersion={updater.checkResult?.latest_version ?? null}
        onOpenUpdater={() => setUpdaterModalOpen(true)}
        leftOpen={leftOpen}
        rightOpen={rightOpen}
        onToggleLeft={() => setLeftOpen((v) => !v)}
        onToggleRight={() => setRightOpen((v) => !v)}
        hasActiveDataset={ws.activeDataset !== null}
      />

      {/* Startup Workspace Auto-Recovery Banner */}
      {ws.pendingRecovery && ws.datasets.length === 0 && (
        <div
          data-testid="autosave-recovery-banner"
          className="px-3 py-1.5 text-xs flex flex-wrap items-center justify-between gap-2 border-b shrink-0 ec-panel-elevated"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <div className="flex items-center gap-2">
            <RotateCcw size={13} style={{ color: "var(--ec-accent)" }} />
            <span>
              {t("project.recoveryPrompt")} ({ws.pendingRecovery.project.datasets.length})
            </span>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              data-testid="autosave-restore-btn"
              onClick={() => void ws.handleRestoreAutosave()}
              className="ec-btn ec-btn-primary !py-0.5 !px-2 !text-[11px]"
            >
              {t("project.recoveryRestore")}
            </button>
            <button
              type="button"
              data-testid="autosave-reset-btn"
              onClick={() => void ws.handleClearAndResetWorkspace()}
              className="ec-btn !py-0.5 !px-2 !text-[11px]"
            >
              <Trash2 size={11} />
              {t("project.recoveryReset")}
            </button>
          </div>
        </div>
      )}

      {/* Missing Project Files Relocation Banner (non-blocking graceful degradation) */}
      {ws.missingProjectFiles.length > 0 && (
        <div
          data-testid="missing-project-files-banner"
          className="px-3 py-2 text-xs border-b shrink-0 space-y-1.5"
          style={{
            backgroundColor: "rgba(245, 158, 11, 0.12)",
            borderColor: "var(--ec-border)",
          }}
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 font-semibold text-amber-400">
              <AlertTriangle size={14} />
              <span>
                {t("project.missingBannerTitle")} ({ws.missingProjectFiles.length})
              </span>
            </div>
            <button
              type="button"
              onClick={ws.dismissMissingFiles}
              className="ec-btn !py-0.5 !px-2 !text-[10px]"
            >
              {t("project.missingDismiss")}
            </button>
          </div>
          <div className="space-y-1">
            {ws.missingProjectFiles.map((mf) => (
              <div
                key={mf.dataset_id}
                className="flex items-center justify-between gap-2 text-[11px] font-mono"
              >
                <span className="truncate">
                  <strong>{mf.name}</strong>
                  {mf.original_path ? ` — ${mf.original_path}` : ""}
                </span>
                <button
                  type="button"
                  data-testid={`relocate-file-${mf.dataset_id}`}
                  onClick={() => void ws.handleRelocateMissingFile(mf)}
                  className="ec-btn !py-0.5 !px-2 !text-[10px] shrink-0"
                >
                  <FolderSearch size={11} />
                  {t("project.missingRelocate")}
                </button>
              </div>
            ))}
          </div>
        </div>
      )}

      {ws.projectStatusMessage && !ws.errorBanner && (
        <div
          className="px-3 py-1 text-[11px] flex items-center justify-between border-b shrink-0 ec-panel-elevated"
          style={{ borderColor: "var(--ec-border)", color: "var(--ec-accent)" }}
        >
          <span className="truncate font-mono">{ws.projectStatusMessage}</span>
          <button
            type="button"
            onClick={() => ws.setProjectStatusMessage(null)}
            className="underline ml-2 cursor-pointer"
          >
            {t("common.close")}
          </button>
        </div>
      )}

      {ws.errorBanner && (
        <div
          className="px-3 py-1.5 text-xs flex items-center justify-between border-b shrink-0"
          style={{
            backgroundColor: "#7F1D1D",
            color: "#FEF2F2",
            borderColor: "var(--ec-border)",
          }}
        >
          <span className="truncate">{ws.errorBanner}</span>
          <button
            type="button"
            onClick={() => ws.setErrorBanner(null)}
            className="underline ml-2 cursor-pointer"
          >
            {t("common.close")}
          </button>
        </div>
      )}

      {/* Independent Full-Page Live Workbench (keeps Analysis state mounted in background) */}
      {workspaceView === "live" && (
        <LiveWorkbench
          datasets={ws.datasets}
          watchStatus={inst.watchStatus}
          onWatchStatusChange={inst.setWatchStatus}
          halStatus={inst.halStatus}
          onHalStatusChange={inst.setHalStatus}
          telemetryByChannel={inst.telemetryByChannel}
          lastCompletedEvent={inst.lastCompletedEvent}
          onDismissCompletedEvent={inst.dismissCompletedEvent}
          lastLiveDataset={inst.lastLiveDataset}
          autoFollowLive={inst.autoFollowLive}
          onToggleAutoFollow={() => inst.setAutoFollowLive((v) => !v)}
          onTriggerEstop={() => void inst.triggerGlobalEstop()}
          onGoToAnalysis={(datasetId) => {
            if (datasetId) {
              ws.setActiveChainId(null);
              ws.setActiveId(datasetId);
              setMobileTab("plot");
            }
            setWorkspaceView("analysis");
          }}
        />
      )}

      {/* Main Responsive Workspace (Desktop 4-Zone / iOS Adaptive Tabbed View) */}
      <main className={`flex-1 flex overflow-hidden min-h-0 ${workspaceView === "live" ? "hidden" : ""}`}>
        {/* Zone 2: Collapsible Left Project Explorer */}
        <div
          className={`${
            mobileTab === "files" ? "flex w-full" : "hidden"
          } md:flex flex-col shrink-0 transition-all overflow-hidden ${
            leftOpen ? "md:w-64 lg:w-72" : "md:w-0 md:hidden"
          }`}
        >
          <ProjectExplorer
            datasets={ws.datasets}
            chains={ws.chains}
            activeChainId={ws.activeChainId}
            activeId={ws.activeId}
            selectedIds={ws.selectedIds}
            activeCycleByDataset={ws.activeCycleByDataset}
            isDragging={isDraggingFiles}
            onSelectActive={(id) => {
              ws.setActiveChainId(null);
              ws.setActiveId(id);
              setMobileTab("plot");
            }}
            onSelectChain={(cid) => {
              ws.setActiveChainId(cid);
              setMobileTab("plot");
            }}
            onToggleMultiSelect={ws.handleToggleMultiSelect}
            onRemoveDataset={(id) => void ws.handleRemoveDataset(id)}
            onSelectDatasetCycle={ws.handleSelectDatasetCycle}
            onLoadLinkedFile={(fp) => void ws.loadFilePaths([fp])}
            onImportClick={() => void ws.handleImportFiles()}
          />
        </div>

        {/* Zone 3: Central Multi-View ECharts Plot Deck */}
        <section
          className={`${
            mobileTab === "plot" ? "flex" : "hidden"
          } md:flex flex-1 flex-col min-w-0 overflow-hidden`}
        >
          <PlotDeck
            analysisTab={ws.analysisTab}
            activeSubTab={ws.activeSubTab}
            onChangeSubTab={ws.setActiveSubTab}
            activeDataset={ws.activeDataset}
            activeChain={ws.activeChain}
            activeChainAnalysis={ws.activeChainAnalysis}
            chainBusy={ws.busy}
            onRunChainAnalysis={(cid, runCnls) => void ws.handleAnalyzeChain(cid, runCnls)}
            onApplyChainRs={(cid, tid, rs) => void ws.handleApplyChainRs(cid, tid, rs)}
            onSelectChainDataset={(did) => {
              ws.setActiveChainId(null);
              ws.setActiveId(did);
            }}
            gcdNormBasis={ws.gcdNormBasis}
            activeCycleValue={ws.activeCycleVal}
            onChangeActiveCycle={(cyc) => {
              if (ws.activeId) ws.handleSelectDatasetCycle(ws.activeId, cyc);
            }}
            datasetNamesById={ws.datasetNamesById}
            cvDatasets={ws.cvDatasets}
            highlightedCurveId={ws.highlightedCurveId}
            onHighlightCurve={ws.setHighlightedCurveId}
            onLockAllCvCycle={ws.handleLockAllCvCycle}
            results={ws.results}
            bodeSpectrum={ws.activeBode}
            traces={ws.traces}
            xCol={ws.xCol}
            yCol={ws.yCol}
            onChangeAxes={(nx, ny) => {
              ws.setXCol(nx);
              ws.setYCol(ny);
            }}
            displayUnits={ws.displayUnits}
            onChangeDisplayUnits={ws.setDisplayUnits}
            renderMeta={ws.renderMeta}
            peakGroup={ws.peakGroup}
            availablePeakGroups={ws.availablePeakGroups}
            onChangePeakGroup={ws.setPeakGroup}
            onChangePeakRowGroup={ws.handleChangePeakRowGroup}
            onCreatePeakGroup={ws.handleCreatePeakGroup}
            onRenamePeakGroup={ws.handleRenamePeakGroup}
            onClearPeakGroup={ws.handleClearPeakGroup}
            onBatchMovePeaks={ws.handleBatchMovePeaks}
            onBatchDeletePeaks={ws.handleBatchDeletePeaks}
            onClearPeaks={ws.handleClearPeaks}
            onDeletePeak={ws.handleDeletePeak}
            onPickPoint={ws.handlePickPoint}
            onPickLine={ws.handlePickLine}
            onPickBox={ws.handlePickBox}
            onOpenExport={() => setExportModalOpen(true)}
            onExportWysiwyg={ws.handleWysiwygExport}
            liveNowPlaying={inst.liveNowPlaying}
            autoFollowLive={inst.autoFollowLive}
            onToggleAutoFollow={() => inst.setAutoFollowLive((v) => !v)}
            onRelockLiveLatest={() => {
              inst.setAutoFollowLive(true);
              if (inst.liveNowPlaying?.datasetId) {
                ws.setActiveChainId(null);
                ws.setActiveId(inst.liveNowPlaying.datasetId);
              }
            }}
          />
        </section>

        {/* Zone 4: Collapsible Right Inspector with Unified 2-Tab Header (Zero Nested Scrollbars) */}
        <aside
          data-testid="right-workspace-panel"
          className={`${
            mobileTab === "analyze" || mobileTab === "inspect" ? "flex w-full" : "hidden"
          } md:flex flex-col ec-panel border-l shrink-0 overflow-hidden ${
            rightOpen ? "md:w-80 lg:w-96" : "md:w-0 md:hidden"
          }`}
        >
          {/* Clean Top 2-Tab Switcher: Analyze & Model | Parameters & Diagnostics */}
          <div
            role="tablist"
            data-testid="right-panel-tabs"
            className="hidden md:grid grid-cols-2 border-b shrink-0 p-1 gap-1"
            style={{
              borderColor: "var(--ec-border)",
              backgroundColor: "var(--ec-surface-elevated)",
            }}
          >
            <button
              type="button"
              role="tab"
              data-testid="right-tab-analyze"
              aria-selected={effectiveRightTab === "analyze"}
              onClick={() => setRightTab("analyze")}
              className={`ec-btn !py-1.5 !px-2 !text-[11px] justify-center ${
                effectiveRightTab === "analyze" ? "ec-btn-primary" : ""
              }`}
            >
              <Sparkles size={12} />
              <span className="truncate">{t("panel.analyzeTab")}</span>
            </button>
            <button
              type="button"
              role="tab"
              data-testid="right-tab-inspect"
              aria-selected={effectiveRightTab === "inspect"}
              onClick={() => setRightTab("inspect")}
              className={`ec-btn !py-1.5 !px-2 !text-[11px] justify-center relative ${
                effectiveRightTab === "inspect" ? "ec-btn-primary" : ""
              }`}
            >
              <SlidersHorizontal size={12} />
              <span className="truncate">{t("panel.inspectTab")}</span>
              {ws.diagnosticAlertLevel && (
                <span
                  data-testid="diagnostic-alert-dot"
                  className="inline-block w-2 h-2 rounded-full shrink-0"
                  style={{
                    backgroundColor:
                      ws.diagnosticAlertLevel === "error" ? "#EF4444" : "#F59E0B",
                  }}
                />
              )}
            </button>
          </div>

          {/* Single Full-Height Scroll Region (No 58%/42% Dual Scrollbar) */}
          <div className="flex-1 min-h-0 overflow-y-auto">
            {effectiveRightTab === "analyze" ? (
              <AnalysisWorkbench
                activeTab={ws.analysisTab}
                onChangeTab={(tab) => {
                  ws.setActiveChainId(null);
                  ws.handleChangeAnalysisTab(tab);
                }}
                activeDataset={ws.activeDataset}
                selectedCvCount={ws.cvTargetIds.length}
                busy={ws.busy}
                results={ws.results}
                gcdNormBasis={ws.gcdNormBasis}
                onChangeGcdNormBasis={ws.setGcdNormBasis}
                recomputeSignal={ws.recomputeSignal}
                eisUndoSignal={ws.eisUndoSignal}
                eisCircuitExpr={ws.activeEisCircuit}
                onChangeEisCircuitExpr={ws.handleChangeEisCircuitExpr}
                eisRecommendation={ws.activeEisRec}
                eisInitialGuess={ws.activeEisGuess}
                onCvAutoPeaks={ws.handleCvAutoPeaks}
                onCvDunn={ws.handleCvDunn}
                onCvKinetics={ws.handleCvKinetics}
                onCvTrasattiEcsa={ws.handleCvTrasattiEcsa}
                onGcdAnalyze={ws.handleGcdAnalyze}
                onEisLinKk={ws.handleEisLinKk}
                onEisRecommend={ws.handleEisRecommend}
                onEisEstimateGuess={ws.handleEisEstimateGuess}
                onEisFit={ws.handleEisFit}
                onEisDrt={ws.handleEisDrt}
                onLsvAnalyze={ws.handleLsvAnalyze}
                onGittAnalyze={ws.handleGittAnalyze}
              />
            ) : (
              <InspectorPanel
                dataset={ws.activeDataset}
                results={ws.results}
                gcdNormBasis={ws.gcdNormBasis}
                paramsDirty={ws.activeParamsDirty}
                onUpdateMetadata={(m) => void ws.handleUpdateMetadata(m)}
                onRecompute={ws.triggerRecompute}
                onJumpToGcdTable={() => {
                  ws.setActiveChainId(null);
                  ws.setAnalysisTab("gcd");
                  ws.setActiveSubTab("table");
                  setMobileTab("plot");
                }}
              />
            )}
          </div>
        </aside>
      </main>

      {/* Collapsible Bottom Diagnostic LOG & Performance Telemetry Drawer (0px footprint when closed) */}
      <LogConsoleDrawer
        open={logsOpen}
        logs={appLogs.logs}
        onClose={() => setLogsOpen(false)}
        onClear={() => void appLogs.clearLogs()}
        onExport={appLogs.exportLogs}
      />

      {/* iOS / Mobile Adaptive Bottom Navigation */}
      {workspaceView === "analysis" && (
        <MobileNav activeTab={mobileTab} onChangeTab={setMobileTab} />
      )}

      {/* Modals */}
      <ThemeStudioModal open={themeModalOpen} onClose={() => setThemeModalOpen(false)} />
      <ExportModal
        open={exportModalOpen}
        datasetName={ws.activeDataset?.name ?? "electrochem_dataset"}
        selectedDatasetIds={ws.selectedIds}
        onClose={() => setExportModalOpen(false)}
        onExport={ws.handleExport}
        onBatchExport={ws.handleBatchExport}
        onWysiwygExport={ws.handleWysiwygExport}
      />
      <FormatWizardModal
        open={wizardModalOpen}
        onClose={() => setWizardModalOpen(false)}
        onImportWithProfile={ws.handleImportWithProfile}
      />
      <InstrumentModal
        open={instrumentModalOpen}
        onClose={() => setInstrumentModalOpen(false)}
        watchStatus={inst.watchStatus}
        onWatchStatusChange={inst.setWatchStatus}
        sessionStatus={inst.sessionStatus}
        onSessionStatusChange={inst.setSessionStatus}
        halStatus={inst.halStatus}
        onHalStatusChange={inst.setHalStatus}
        onSelectDataset={(datasetId) => {
          ws.setActiveChainId(null);
          ws.setActiveId(datasetId);
          setMobileTab("plot");
        }}
      />
      <UpdaterModal
        open={updaterModalOpen}
        onClose={() => setUpdaterModalOpen(false)}
        settings={updater.settings}
        checkResult={updater.checkResult}
        checking={updater.checking}
        downloading={updater.downloading}
        progress={updater.progress}
        savedPath={updater.savedPath}
        error={updater.error}
        onCheckNow={() => void updater.checkNow()}
        onSaveSettings={(tok, clear, auto) => void updater.saveSettings(tok, clear, auto)}
        onDownloadInstaller={() => void updater.downloadInstaller()}
        onInstallInPlace={() => void updater.installInPlace()}
        onOpenReleasePage={() => void updater.openReleasePage()}
      />
    </div>
  );
};

export default App;
