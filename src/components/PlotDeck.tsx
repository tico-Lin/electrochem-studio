import React, { useState } from "react";
import { Camera } from "lucide-react";
import { useI18n, type TranslationKey } from "../i18n";
import type {
  DatasetSummary,
  DisplayUnitPrefs,
  EisBodeSpectrum,
  WysiwygFormat,
} from "../types/electrochem";
import type { AnalysisResultsBundle, AnalysisTab } from "./AnalysisWorkbench";
import { HelpTooltip } from "./HelpTooltip";
import { ScientificChart, type PeakGroupId, type PlotTrace } from "./ScientificChart";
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
  activeCycleValue?: number | "all";
  onChangeActiveCycle?: (cyc: number | "all") => void;
  datasetNamesById?: Record<string, string>;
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
  onClearPeaks: () => void;
  onDeletePeak: (idx: number) => void;
  onPickPoint: (xv: number, yv: number, g: PeakGroupId) => void;
  onPickLine: (x1: number, y1: number, x2: number, y2: number, g: PeakGroupId) => void;
  onPickBox: (xmin: number, xmax: number, ymin: number, ymax: number, g: PeakGroupId) => void;
  onOpenExport: () => void;
  onExportWysiwyg?: (fmt: WysiwygFormat) => Promise<string | null>;
}

export const PlotDeck: React.FC<PlotDeckProps> = ({
  analysisTab,
  activeSubTab,
  onChangeSubTab,
  activeDataset,
  activeCycleValue = "all",
  onChangeActiveCycle,
  datasetNamesById = {},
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
  onClearPeaks,
  onDeletePeak,
  onPickPoint,
  onPickLine,
  onPickBox,
  onOpenExport,
  onExportWysiwyg,
}) => {
  const { t } = useI18n();
  const [exportMenuOpen, setExportMenuOpen] = useState(false);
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
    if (analysisTab === "gcd") {
      switch (resolvedTab) {
        case "cycling":
          return <GcdCyclingView gcd={results.gcd} />;
        case "ir_drop":
          return <GcdIrDropView dataset={activeDataset} gcd={results.gcd} />;
        case "plateaus":
          return <GcdPlateauView gcd={results.gcd} />;
        case "dqdv":
          return <GcdDqDvView gcd={results.gcd} />;
        case "ragone":
          return <GcdRagoneRweView gcd={results.gcd} />;
        case "table":
          return <GcdFullTableView gcd={results.gcd} onOpenExport={onOpenExport} />;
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
      {/* Multi-View Plot Deck Sub-Tab Strip */}
      <div
        role="tablist"
        className="ec-panel-elevated border-b px-2 py-1 flex items-center gap-1 overflow-x-auto shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        {subTabs.map((st) => {
          const active = st.id === resolvedTab;
          return (
            <button
              key={st.id}
              type="button"
              role="tab"
              aria-selected={active}
              onClick={() => onChangeSubTab(st.id)}
              className={`ec-btn !px-2.5 !py-1 !text-[11px] shrink-0 ${
                active ? "ec-btn-primary" : ""
              }`}
            >
              <span>{t(st.labelKey)}</span>
              {st.hasData && st.id !== "raw" && st.id !== "nyquist" && st.id !== "bode" && (
                <span
                  className="inline-block w-1.5 h-1.5 rounded-full"
                  style={{
                    backgroundColor: active ? "var(--ec-accent-fg)" : "#10B981",
                  }}
                />
              )}
            </button>
          );
        })}

        <div className="ml-auto shrink-0 flex items-center gap-1.5">
          {onExportWysiwyg && resolvedTab !== "table" && (
            <div className="relative flex items-center gap-1">
              <button
                type="button"
                data-testid="deck-wysiwyg-trigger"
                onClick={() => setExportMenuOpen((v) => !v)}
                className="ec-btn !px-2 !py-1 !text-[11px]"
                title={t("export.wysiwygTitle")}
              >
                <Camera size={12} />
                <span className="hidden sm:inline">{t("deck.exportView")}</span>
              </button>
              {exportMenuOpen && (
                <div
                  data-testid="deck-wysiwyg-menu"
                  className="flex items-center gap-1"
                >
                  <button
                    type="button"
                    onClick={() => triggerWysiwyg("svg")}
                    className="ec-btn !px-2 !py-0.5 !text-[10px]"
                  >
                    SVG
                  </button>
                  <button
                    type="button"
                    onClick={() => triggerWysiwyg("png600")}
                    className="ec-btn !px-2 !py-0.5 !text-[10px]"
                  >
                    600 DPI PNG
                  </button>
                  <button
                    type="button"
                    onClick={() => triggerWysiwyg("pdf")}
                    className="ec-btn !px-2 !py-0.5 !text-[10px]"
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
};
