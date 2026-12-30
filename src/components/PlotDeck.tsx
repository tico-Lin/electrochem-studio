import React, { useEffect, useState } from "react";
import { Activity, Camera, Clock, Lock, Pause, Radio, Zap } from "lucide-react";
import { useI18n, type TranslationKey } from "../i18n";
import type {
  ChainAnalysisResult,
  DatasetSummary,
  DisplayUnitPrefs,
  EisBodeSpectrum,
  ExperimentChain,
  GcdNormBasis,
  LiveNowPlayingState,
  WysiwygFormat,
} from "../types/electrochem";
import type { AnalysisResultsBundle, AnalysisTab } from "./AnalysisWorkbench";
import { HelpTooltip } from "./HelpTooltip";
import { ScientificChart, type PeakGroupId, type PlotTrace } from "./ScientificChart";
import { ChainView } from "./views/ChainView";
import {
  GcdCyclingView,
  GcdDqDvView,
  GcdFullTableView,
  GcdIrDropView,
  GcdPlateauView,
  GcdRagoneRweView,
} from "./views/GcdViews";
import {
  CvBValueView,
  CvDunnView,
  CvLavironNicholsonView,
  CvRandlesView,
  CvTrasattiEcsaView,
} from "./views/CvViews";
import {
  EisBodeView,
  EisDrtView,
  EisLinKkView,
  EisNyquistView,
  GittDChemView,
  GittPulsesView,
  LsvPolarizationView,
  LsvTafelView,
} from "./views/EisLsvTransientViews";

function formatLiveElapsed(ms: number): string {
  const sec = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

function formatLiveCurrent(amps: number | null): string {
  if (amps === null || !Number.isFinite(amps)) return "—";
  const abs = Math.abs(amps);
  if (abs === 0) return "0.00 mA";
  if (abs < 1e-3) return `${(amps * 1e6).toFixed(1)} µA`;
  if (abs < 1.0) return `${(amps * 1e3).toFixed(2)} mA`;
  return `${amps.toFixed(3)} A`;
}

export interface SubTabSpec {
  id: string;
  labelKey: TranslationKey;
  hasData?: boolean;
}

export function getSubTabsForModule(
  module: AnalysisTab,
  results: AnalysisResultsBundle
): SubTabSpec[] {
  switch (module) {
    case "gcd":
      return [
        { id: "raw", labelKey: "deck.gcd.raw", hasData: true },
        { id: "cycling", labelKey: "deck.gcd.cycling", hasData: Boolean(results.gcd) },
        { id: "ir_drop", labelKey: "deck.gcd.irDrop", hasData: Boolean(results.gcd) },
        { id: "plateaus", labelKey: "deck.gcd.plateaus", hasData: Boolean(results.gcd?.plateau_curves?.length) },
        { id: "dqdv", labelKey: "deck.gcd.dqdv", hasData: Boolean(results.gcd?.dqdv_curves?.length) },
        { id: "ragone", labelKey: "deck.gcd.ragone", hasData: Boolean(results.gcd) },
        { id: "table", labelKey: "deck.gcd.table", hasData: Boolean(results.gcd) },
      ];
    case "cv":
      return [
        { id: "raw", labelKey: "deck.cv.raw", hasData: true },
        { id: "dunn", labelKey: "deck.cv.dunn", hasData: Boolean(results.dunn) },
        { id: "b_value", labelKey: "deck.cv.bValue", hasData: Boolean(results.kinetics?.length) },
        { id: "randles", labelKey: "deck.cv.randles", hasData: Boolean(results.kinetics?.length) },
        {
          id: "laviron_nicholson",
          labelKey: "deck.cv.lavironNicholson",
          hasData: Boolean(results.kinetics?.some((g) => g.laviron || g.nicholson)),
        },
        {
          id: "trasatti_ecsa",
          labelKey: "deck.cv.trasattiEcsa",
          hasData: Boolean(results.trasatti || results.ecsa),
        },
      ];
    case "eis":
      return [
        { id: "nyquist", labelKey: "deck.eis.nyquist", hasData: true },
        { id: "bode", labelKey: "deck.eis.bode", hasData: true },
        { id: "linkk", labelKey: "deck.eis.linkk", hasData: Boolean(results.linKk) },
        { id: "drt", labelKey: "deck.eis.drt", hasData: Boolean(results.drt) },
      ];
    case "lsv":
      return [
        { id: "raw", labelKey: "deck.gcd.raw", hasData: true },
        { id: "polarization", labelKey: "deck.lsv.polarization", hasData: Boolean(results.lsv) },
        { id: "tafel", labelKey: "deck.lsv.tafel", hasData: Boolean(results.lsv) },
      ];
    case "transient":
      return [
        { id: "raw", labelKey: "deck.gcd.raw", hasData: true },
        { id: "pulses", labelKey: "deck.transient.pulses", hasData: Boolean(results.gitt) },
        { id: "dchem", labelKey: "deck.transient.dchem", hasData: Boolean(results.gitt) },
      ];
  }
}

export function defaultSubTabForModule(module: AnalysisTab): string {
  return module === "eis" ? "nyquist" : "raw";
}

interface PlotDeckProps {
  analysisTab: AnalysisTab;
  activeSubTab: string;
  onChangeSubTab: (subTab: string) => void;
  activeDataset: DatasetSummary | null;
  activeChain?: ExperimentChain | null;
  activeChainAnalysis?: ChainAnalysisResult | null;
  chainBusy?: boolean;
  onRunChainAnalysis?: (chainId: string, runCnls: boolean) => void;
  onApplyChainRs?: (chainId: string, targetDatasetId: string | null, rsOhm: number) => void;
  onSelectChainDataset?: (datasetId: string) => void;
  gcdNormBasis?: GcdNormBasis;
  onChangeGcdNormBasis?: (basis: GcdNormBasis) => void;
  activeCycleValue?: number | "all";
  onChangeActiveCycle?: (cyc: number | "all") => void;
  datasetNamesById?: Record<string, string>;
  cvDatasets?: DatasetSummary[];
  highlightedCurveId?: string | null;
  onHighlightCurve?: (curveId: string | null) => void;
  onLockAllCvCycle?: (mode: "last" | number) => void;
  results: AnalysisResultsBundle;
  bodeSpectrum: EisBodeSpectrum | null;
  traces: PlotTrace[];
  xCol: string;
  yCol: string;
  onChangeAxes: (nx: string, ny: string) => void;
  displayUnits: DisplayUnitPrefs;
  onChangeDisplayUnits: (u: DisplayUnitPrefs) => void;
  renderMeta: { original: number; rendered: number; strategy: string };
  peakGroup: PeakGroupId;
  availablePeakGroups?: string[];
  onChangePeakGroup: (g: PeakGroupId) => void;
  onChangePeakRowGroup?: (idx: number, newGroup: string) => void;
  onCreatePeakGroup?: (newGroup: string, assignToIdx?: number) => void;
  onRenamePeakGroup?: (oldName: string, newName: string) => void;
  onClearPeakGroup?: (groupName: string) => void;
  onBatchMovePeaks?: (indices: number[], targetGroup: string) => void;
  onBatchDeletePeaks?: (indices: number[]) => void;
  onClearPeaks: () => void;
  onDeletePeak: (idx: number) => void;
  onPickPoint: (xv: number, yv: number, g: PeakGroupId) => void;
  onPickLine: (x1: number, y1: number, x2: number, y2: number, g: PeakGroupId) => void;
  onPickBox: (xmin: number, xmax: number, ymin: number, ymax: number, g: PeakGroupId) => void;
  onOpenExport: () => void;
  onExportWysiwyg?: (fmt: WysiwygFormat) => Promise<string | null>;
  liveNowPlaying?: LiveNowPlayingState | null;
  autoFollowLive?: boolean;
  onToggleAutoFollow?: () => void;
  onRelockLiveLatest?: () => void;
  nowMsOverride?: number;
}

export const PlotDeck: React.FC<PlotDeckProps> = React.memo(({
  analysisTab,
  activeSubTab,
  onChangeSubTab,
  activeDataset,
  activeChain = null,
  activeChainAnalysis = null,
  chainBusy = false,
  onRunChainAnalysis,
  onApplyChainRs,
  onSelectChainDataset,
  gcdNormBasis = "mass",
  onChangeGcdNormBasis,
  activeCycleValue = "all",
  onChangeActiveCycle,
  datasetNamesById = {},
  cvDatasets = [],
  highlightedCurveId = null,
  onHighlightCurve,
  onLockAllCvCycle,
  results,
  bodeSpectrum,
  traces,
  xCol,
  yCol,
  onChangeAxes,
  displayUnits,
  onChangeDisplayUnits,
  renderMeta,
  peakGroup,
  availablePeakGroups = ["A", "B", "C"],
  onChangePeakGroup,
  onChangePeakRowGroup,
  onCreatePeakGroup,
  onRenamePeakGroup,
  onClearPeakGroup,
  onBatchMovePeaks,
  onBatchDeletePeaks,
  onClearPeaks,
  onDeletePeak,
  onPickPoint,
  onPickLine,
  onPickBox,
  onOpenExport,
  onExportWysiwyg,
  liveNowPlaying = null,
  autoFollowLive = true,
  onToggleAutoFollow,
  onRelockLiveLatest,
  nowMsOverride,
}) => {
  const { t } = useI18n();
  const [exportMenuOpen, setExportMenuOpen] = useState(false);
  const [nowMs, setNowMs] = useState<number>(() => nowMsOverride ?? Date.now());

  useEffect(() => {
    if (!liveNowPlaying || nowMsOverride !== undefined) return;
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [liveNowPlaying, nowMsOverride]);

  const effectiveNow = nowMsOverride ?? nowMs;
  const subTabs = getSubTabsForModule(analysisTab, results);
  const resolvedTab = subTabs.some((st) => st.id === activeSubTab)
    ? activeSubTab
    : subTabs[0].id;

  const equalAspect =
    xCol === "z_re_ohm" && (yCol === "neg_z_im_ohm" || yCol === "z_im_ohm");

  const renderRawScientific = () => (
    <ScientificChart
      traces={traces}
      availableColumns={activeDataset?.available_columns ?? [xCol, yCol]}
      xCol={xCol}
      yCol={yCol}
      onChangeAxes={onChangeAxes}
      displayUnits={displayUnits}
      onChangeDisplayUnits={onChangeDisplayUnits}
      metadata={activeDataset?.metadata ?? null}
      equalAspect={equalAspect}
      isCvMode={analysisTab === "cv"}
      cvDatasets={cvDatasets}
      highlightedCurveId={highlightedCurveId}
      onHighlightCurve={onHighlightCurve}
      onLockAllCvCycle={onLockAllCvCycle}
      activeCycles={activeDataset?.cycles ?? []}
      activeCycleValue={activeCycleValue}
      onChangeActiveCycle={onChangeActiveCycle}
      datasetNamesById={datasetNamesById}
      peaks={analysisTab === "cv" ? results.peaks : []}
      peakGroup={peakGroup}
      availablePeakGroups={availablePeakGroups}
      onChangePeakGroup={onChangePeakGroup}
      onChangePeakRowGroup={onChangePeakRowGroup}
      onCreatePeakGroup={onCreatePeakGroup}
      onRenamePeakGroup={onRenamePeakGroup}
      onClearPeakGroup={onClearPeakGroup}
      onBatchMovePeaks={onBatchMovePeaks}
      onBatchDeletePeaks={onBatchDeletePeaks}
      onClearPeaks={onClearPeaks}
      onDeletePeak={onDeletePeak}
      originalCount={renderMeta.original}
      renderedCount={renderMeta.rendered}
      renderStrategy={renderMeta.strategy}
      onPickPoint={onPickPoint}
      onPickLine={onPickLine}
      onPickBox={onPickBox}
    />
  );

  const renderDeckBody = () => {
    if (activeChain) {
      return (
        <ChainView
          chain={activeChain}
          analysis={activeChainAnalysis}
          busy={chainBusy}
          onRunAnalysis={(cid, runCnls) => onRunChainAnalysis?.(cid, runCnls)}
          onApplyRs={(cid, tid, rs) => onApplyChainRs?.(cid, tid, rs)}
          onSelectDataset={(did) => onSelectChainDataset?.(did)}
        />
      );
    }

    if (analysisTab === "gcd") {
      switch (resolvedTab) {
        case "cycling":
          return <GcdCyclingView gcd={results.gcd} normBasis={gcdNormBasis} />;
        case "ir_drop":
          return <GcdIrDropView dataset={activeDataset} gcd={results.gcd} />;
        case "plateaus":
          return <GcdPlateauView gcd={results.gcd} normBasis={gcdNormBasis} />;
        case "dqdv":
          return <GcdDqDvView gcd={results.gcd} normBasis={gcdNormBasis} />;
        case "ragone":
          return <GcdRagoneRweView gcd={results.gcd} normBasis={gcdNormBasis} />;
        case "table":
          return (
            <GcdFullTableView
              gcd={results.gcd}
              normBasis={gcdNormBasis}
              onOpenExport={onOpenExport}
            />
          );
        default:
          return renderRawScientific();
      }
    }

    if (analysisTab === "cv") {
      switch (resolvedTab) {
        case "dunn":
          return <CvDunnView dunn={results.dunn} />;
        case "b_value":
          return <CvBValueView kinetics={results.kinetics} />;
        case "randles":
          return <CvRandlesView kinetics={results.kinetics} />;
        case "laviron_nicholson":
          return <CvLavironNicholsonView kinetics={results.kinetics} />;
        case "trasatti_ecsa":
          return <CvTrasattiEcsaView trasatti={results.trasatti} ecsa={results.ecsa} />;
        default:
          return renderRawScientific();
      }
    }

    if (analysisTab === "eis") {
      switch (resolvedTab) {
        case "nyquist":
          return (
            <EisNyquistView
              bode={bodeSpectrum}
              traces={traces}
              circuitFit={results.circuitFit}
              linKk={results.linKk}
            />
          );
        case "bode":
          return <EisBodeView bode={bodeSpectrum} circuitFit={results.circuitFit} />;
        case "linkk":
          return <EisLinKkView linKk={results.linKk} />;
        case "drt":
          return <EisDrtView drt={results.drt} />;
        default:
          return renderRawScientific();
      }
    }

    if (analysisTab === "lsv") {
      switch (resolvedTab) {
        case "polarization":
          return <LsvPolarizationView lsv={results.lsv} />;
        case "tafel":
          return <LsvTafelView lsv={results.lsv} />;
        default:
          return renderRawScientific();
      }
    }

    // Transient / GITT
    switch (resolvedTab) {
      case "pulses":
        return <GittPulsesView traces={traces} gitt={results.gitt} />;
      case "dchem":
        return <GittDChemView gitt={results.gitt} />;
      default:
        return renderRawScientific();
    }
  };

  const triggerWysiwyg = (fmt: WysiwygFormat) => {
    setExportMenuOpen(false);
    if (onExportWysiwyg) {
      void onExportWysiwyg(fmt).catch(() => {});
    }
  };

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      {/* LIVE Now Playing Status Bar (visible only while Watch Folder or Direct Control is active) */}
      {liveNowPlaying && (
        <div
          data-testid="live-now-playing-bar"
          className="border-b px-3 py-1.5 flex flex-wrap items-center justify-between gap-2 text-[11px] shrink-0"
          style={{
            borderColor: "var(--ec-border)",
            backgroundColor: liveNowPlaying.running
              ? "rgba(16, 185, 129, 0.10)"
              : "rgba(59, 130, 246, 0.10)",
          }}
        >
          <div className="flex flex-wrap items-center gap-2 min-w-0">
            <span
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded font-bold text-[10px] shrink-0"
              style={{
                backgroundColor: liveNowPlaying.running ? "#DC2626" : "#2563EB",
                color: "#FFFFFF",
              }}
            >
              <Radio size={11} className={liveNowPlaying.running ? "animate-pulse" : ""} />
              {liveNowPlaying.running ? t("live.badge") : t("live.watching")}
            </span>

            <span className="font-semibold truncate max-w-[180px]" title={liveNowPlaying.driverName}>
              {liveNowPlaying.driverName}
            </span>

            {liveNowPlaying.datasetId ? (
              <>
                <span
                  className="px-1.5 py-0.5 rounded font-mono font-bold text-[10px] shrink-0"
                  style={{ backgroundColor: "var(--ec-accent)", color: "var(--ec-accent-fg)" }}
                >
                  {liveNowPlaying.channelLabel}
                </span>
                <span className="font-mono truncate max-w-[200px]" title={liveNowPlaying.datasetName}>
                  {liveNowPlaying.datasetName}
                </span>
                <span className="px-1.5 py-0.5 rounded border font-mono text-[10px] shrink-0">
                  {liveNowPlaying.technique}
                </span>
              </>
            ) : (
              <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("live.waitingData")}
              </span>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2.5 font-mono text-[10px]">
            <span className="inline-flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
              <Clock size={11} />
              {t("live.elapsed")}:{" "}
              <strong>{formatLiveElapsed(effectiveNow - liveNowPlaying.startedAtMs)}</strong>
            </span>

            {liveNowPlaying.currentEWeV !== null && (
              <span className="inline-flex items-center gap-0.5">
                <Zap size={10} style={{ color: "var(--ec-accent)" }} />
                <strong>{liveNowPlaying.currentEWeV.toFixed(4)} V</strong>
              </span>
            )}
            {liveNowPlaying.currentIA !== null && (
              <span className="inline-flex items-center gap-0.5">
                <Activity size={10} style={{ color: "var(--ec-accent)" }} />
                <strong>{formatLiveCurrent(liveNowPlaying.currentIA)}</strong>
              </span>
            )}

            {liveNowPlaying.datasetId && (
              <span>
                <strong>{liveNowPlaying.pointCount.toLocaleString()}</strong> {t("hub.livePoints")}
                {liveNowPlaying.cycleCount > 0 && (
                  <>
                    {" "}· <strong>{liveNowPlaying.cycleCount}</strong> {t("hub.liveCycles")}
                  </>
                )}
              </span>
            )}

            <span style={{ color: "var(--ec-text-muted)" }}>
              {Math.max(0, Math.floor((effectiveNow - liveNowPlaying.lastUpdatedMs) / 1000))}
              {t("hub.liveUpdatedAgo")}
            </span>

            {(onToggleAutoFollow || onRelockLiveLatest) && (
              <button
                type="button"
                data-testid="live-autofollow-toggle"
                onClick={() => {
                  if (autoFollowLive) {
                    onToggleAutoFollow?.();
                  } else {
                    if (onRelockLiveLatest) onRelockLiveLatest();
                    else onToggleAutoFollow?.();
                  }
                }}
                className={`ec-btn !py-0.5 !px-2 !text-[10px] font-sans ${
                  autoFollowLive ? "" : "ec-btn-primary"
                }`}
              >
                {autoFollowLive ? <Pause size={10} /> : <Lock size={10} />}
                <span>
                  {autoFollowLive ? t("live.pauseFollow") : t("live.relockLatest")}
                </span>
              </button>
            )}
          </div>
        </div>
      )}

      {/* Single Quiet Toolbar Row: Sub-View Tabs + Key Unit Toggle (g/cm²) + Export Image */}
      <div
        role="tablist"
        data-testid="plot-deck-toolbar"
        className="ec-panel border-b px-3 py-1.5 flex items-center gap-2 overflow-x-auto shrink-0"
        style={{ borderColor: "var(--ec-border-subtle)" }}
      >
        <div className="ec-segmented shrink-0">
          {subTabs.map((st) => {
            const active = st.id === resolvedTab;
            return (
              <button
                key={st.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => onChangeSubTab(st.id)}
                className="inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer shrink-0 transition-colors"
                style={
                  active
                    ? {
                        backgroundColor: "var(--ec-surface-elevated)",
                        color: "var(--ec-text)",
                      }
                    : { color: "var(--ec-text-muted)" }
                }
              >
                <span>{t(st.labelKey)}</span>
                {st.hasData && st.id !== "raw" && st.id !== "nyquist" && st.id !== "bode" && (
                  <span
                    className="inline-block w-1.5 h-1.5 rounded-full"
                    style={{
                      backgroundColor: active ? "var(--ec-running)" : "var(--ec-text-muted)",
                      opacity: active ? 1 : 0.65,
                    }}
                  />
                )}
              </button>
            );
          })}
        </div>

        <div className="ml-auto shrink-0 flex items-center gap-1.5">
          {analysisTab === "gcd" && onChangeGcdNormBasis && (
            <div
              data-testid="deck-gcd-unit-toggle"
              className="ec-segmented shrink-0"
            >
              <button
                type="button"
                aria-pressed={gcdNormBasis === "mass"}
                onClick={() => onChangeGcdNormBasis("mass")}
                className="px-2 py-0.5 rounded text-[11px] font-mono cursor-pointer"
                style={
                  gcdNormBasis === "mass"
                    ? {
                        backgroundColor: "var(--ec-surface-elevated)",
                        color: "var(--ec-text)",
                      }
                    : { color: "var(--ec-text-muted)" }
                }
              >
                g
              </button>
              <button
                type="button"
                aria-pressed={gcdNormBasis === "area"}
                onClick={() => onChangeGcdNormBasis("area")}
                className="px-2 py-0.5 rounded text-[11px] font-mono cursor-pointer"
                style={
                  gcdNormBasis === "area"
                    ? {
                        backgroundColor: "var(--ec-surface-elevated)",
                        color: "var(--ec-text)",
                      }
                    : { color: "var(--ec-text-muted)" }
                }
              >
                cm²
              </button>
            </div>
          )}

          {onExportWysiwyg && resolvedTab !== "table" && (
            <div className="relative flex items-center gap-1">
              <button
                type="button"
                data-testid="deck-wysiwyg-trigger"
                onClick={() => setExportMenuOpen((v) => !v)}
                className="ec-btn ec-btn-ghost !px-2 !py-1 !text-[11px]"
                title={t("export.wysiwygTitle")}
              >
                <Camera size={12} />
                <span className="hidden sm:inline">{t("deck.exportView")}</span>
              </button>
              {exportMenuOpen && (
                <div
                  data-testid="deck-wysiwyg-menu"
                  className="ec-panel rounded-lg border shadow-lg px-1 py-0.5 flex items-center gap-1"
                  style={{ borderColor: "var(--ec-border)" }}
                >
                  <button
                    type="button"
                    onClick={() => triggerWysiwyg("svg")}
                    className="ec-btn ec-btn-ghost !px-2 !py-0.5 !text-[10px]"
                  >
                    SVG
                  </button>
                  <button
                    type="button"
                    onClick={() => triggerWysiwyg("png600")}
                    className="ec-btn ec-btn-ghost !px-2 !py-0.5 !text-[10px]"
                  >
                    PNG
                  </button>
                  <button
                    type="button"
                    onClick={() => triggerWysiwyg("pdf")}
                    className="ec-btn ec-btn-ghost !px-2 !py-0.5 !text-[10px]"
                  >
                    PDF
                  </button>
                </div>
              )}
            </div>
          )}

          {analysisTab === "eis" && (
            <HelpTooltip
              title={t("help.eis.nyquistBode.title")}
              definition={t("help.eis.nyquistBode.def")}
              physics={t("help.eis.nyquistBode.phys")}
              interpret={t("help.eis.nyquistBode.interp")}
            />
          )}
        </div>
      </div>

      {/* Active Sub-Tab Viewport */}
      <div className="flex-1 min-h-0 overflow-hidden">{renderDeckBody()}</div>
    </div>
  );
});
