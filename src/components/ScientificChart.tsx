import React, { useEffect, useMemo, useRef, useState } from "react";
import type { ECharts, EChartsOption } from "echarts";
import { Crosshair, Lock, Move, RotateCcw, Slash, SquareDashed, Trash2 } from "lucide-react";
import { useI18n } from "../i18n";
import { useTheme } from "../theme";
import type {
  CvPeak,
  DatasetSummary,
  DisplayUnitPrefs,
  PhysicalMetadata,
} from "../types/electrochem";
import {
  classifyColumn,
  convertDisplayValueToSi,
  convertSiArrayToDisplay,
  convertSiValueToDisplay,
  getColumnDisplayLabel,
} from "../utils/units";
import { CvPeakManagerTable, getPeakGroupColor } from "./CvPeakManagerTable";
import { EChartCanvas, type EqualAspectSpec } from "./EChartCanvas";

export type InteractionTool = "pan" | "point" | "line" | "box";
export type PeakGroupId = string;

export interface PlotTrace {
  id: string;
  label: string;
  x: number[];
  y: number[];
  dashed?: boolean;
  colorIndex?: number;
}

interface ScientificChartProps {
  traces: PlotTrace[];
  availableColumns: string[];
  xCol: string;
  yCol: string;
  onChangeAxes: (xCol: string, yCol: string) => void;
  displayUnits: DisplayUnitPrefs;
  onChangeDisplayUnits: (units: DisplayUnitPrefs) => void;
  metadata?: PhysicalMetadata | null;
  equalAspect?: boolean;
  isCvMode?: boolean;
  cvDatasets?: DatasetSummary[];
  highlightedCurveId?: string | null;
  onHighlightCurve?: (curveId: string | null) => void;
  onLockAllCvCycle?: (mode: "last" | number) => void;
  activeCycles?: number[];
  activeCycleValue?: number | "all";
  onChangeActiveCycle?: (cyc: number | "all") => void;
  datasetNamesById?: Record<string, string>;
  peaks?: CvPeak[];
  peakGroup?: PeakGroupId;
  availablePeakGroups?: string[];
  onChangePeakGroup?: (g: PeakGroupId) => void;
  onChangePeakRowGroup?: (idx: number, newGroup: string) => void;
  onCreatePeakGroup?: (newGroup: string, assignToIdx?: number) => void;
  onRenamePeakGroup?: (oldName: string, newName: string) => void;
  onClearPeakGroup?: (groupName: string) => void;
  onBatchMovePeaks?: (indices: number[], targetGroup: string) => void;
  onBatchDeletePeaks?: (indices: number[]) => void;
  onClearPeaks?: () => void;
  onDeletePeak?: (index: number) => void;
  originalCount?: number;
  renderedCount?: number;
  renderStrategy?: string;
  onPickPoint?: (xSi: number, ySi: number, group: PeakGroupId) => void;
  onPickLine?: (x1Si: number, y1Si: number, x2Si: number, y2Si: number, group: PeakGroupId) => void;
  onPickBox?: (
    xminSi: number,
    xmaxSi: number,
    yminSi: number,
    ymaxSi: number,
    group: PeakGroupId
  ) => void;
}

export const ScientificChart: React.FC<ScientificChartProps> = ({
  traces,
  availableColumns,
  xCol,
  yCol,
  onChangeAxes,
  displayUnits,
  onChangeDisplayUnits,
  metadata = null,
  equalAspect = false,
  isCvMode = false,
  cvDatasets = [],
  highlightedCurveId = null,
  onHighlightCurve,
  onLockAllCvCycle,
  activeCycles = [],
  activeCycleValue = "all",
  onChangeActiveCycle,
  datasetNamesById = {},
  peaks = [],
  peakGroup = "A",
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
  originalCount = 0,
  renderedCount = 0,
  renderStrategy = "",
  onPickPoint,
  onPickLine,
  onPickBox,
}) => {
  const { t } = useI18n();
  const { tokens } = useTheme();
  const overlayHostRef = useRef<HTMLDivElement | null>(null);
  const chartInstanceRef = useRef<ECharts | null>(null);
  const [tool, setTool] = useState<InteractionTool>("pan");
  const [resetKey, setResetKey] = useState(0);
  const [hoveredPeakIdx, setHoveredPeakIdx] = useState<number | null>(null);
  const [selectedPeakIdx, setSelectedPeakIdx] = useState<number | null>(null);
  const [dragState, setDragState] = useState<{
    x0: number;
    y0: number;
    x1: number;
    y1: number;
  } | null>(null);

  const xLabel = getColumnDisplayLabel(xCol, displayUnits, t);
  const yLabel = getColumnDisplayLabel(yCol, displayUnits, t);

  const allGroups = useMemo(() => {
    const s = new Set<string>(["A", "B", "C", ...availablePeakGroups]);
    for (const p of peaks) {
      if (p.group) s.add(p.group);
    }
    return Array.from(s);
  }, [availablePeakGroups, peaks]);

  const convertedTraces = useMemo(
    () =>
      traces.map((tr) => ({
        ...tr,
        xDisp: convertSiArrayToDisplay(xCol, tr.x, displayUnits, metadata),
        yDisp: convertSiArrayToDisplay(yCol, tr.y, displayUnits, metadata),
      })),
    [traces, xCol, yCol, displayUnits, metadata]
  );

  const equalAspectSpec: EqualAspectSpec | null = useMemo(() => {
    if (!equalAspect || convertedTraces.length === 0) return null;
    const xs: number[] = [];
    const ys: number[] = [];
    for (const tr of convertedTraces) {
      for (let i = 0; i < tr.xDisp.length; i++) {
        xs.push(tr.xDisp[i]);
        ys.push(tr.yDisp[i]);
      }
    }
    return { xValues: xs, yValues: ys };
  }, [equalAspect, convertedTraces]);

  // Attach ECharts scatter click handler so clicking a peak marker selects its row in the Peak Manager Table
  useEffect(() => {
    const chart = chartInstanceRef.current;
    if (!chart || !isCvMode) return;
    const onChartClick = (params: { data?: unknown }) => {
      if (params?.data && typeof params.data === "object" && "peakIdx" in (params.data as Record<string, unknown>)) {
        const idx = Number((params.data as { peakIdx: number }).peakIdx);
        if (Number.isInteger(idx)) {
          setSelectedPeakIdx((prev) => (prev === idx ? null : idx));
        }
      }
    };
    chart.on("click", onChartClick);
    return () => {
      chart.off("click", onChartClick);
    };
  }, [isCvMode, peaks.length, resetKey]);

  const chartOption: EChartsOption = useMemo(() => {
    const series: NonNullable<EChartsOption["series"]> = convertedTraces.map((tr, idx) => {
      const pairs: [number, number][] = [];
      const n = Math.min(tr.xDisp.length, tr.yDisp.length);
      for (let i = 0; i < n; i++) {
        const xv = tr.xDisp[i];
        const yv = tr.yDisp[i];
        if (Number.isFinite(xv) && Number.isFinite(yv)) {
          pairs.push([xv, yv]);
        }
      }
      const isHighlighted = Boolean(highlightedCurveId && tr.id === highlightedCurveId);
      const isDimmed = Boolean(highlightedCurveId && tr.id !== highlightedCurveId && !tr.dashed);
      return {
        name: tr.label,
        type: "line",
        data: pairs,
        showSymbol: false,
        sampling: undefined,
        large: pairs.length > 2000,
        z: isHighlighted ? 8 : 2,
        lineStyle: {
          width: isHighlighted ? 3.4 : tr.dashed ? 2.2 : 1.8,
          type: tr.dashed ? "dashed" : "solid",
          opacity: isDimmed ? 0.35 : 1,
          color: tokens.palette[(tr.colorIndex ?? idx) % tokens.palette.length],
        },
        itemStyle: {
          color: tokens.palette[(tr.colorIndex ?? idx) % tokens.palette.length],
          opacity: isDimmed ? 0.35 : 1,
        },
      };
    });

    if (isCvMode && peaks.length > 0) {
      for (const grp of allGroups) {
        const gp = peaks
          .map((p, idx) => ({ p, idx }))
          .filter(({ p }) => p.group === grp);
        if (gp.length === 0) continue;
        const grpColor = getPeakGroupColor(grp);
        series.push({
          name: `${t("cv.peakGroup")} ${grp}`,
          type: "scatter",
          z: 10,
          itemStyle: {
            color: grpColor,
            borderColor: tokens.plotBg,
            borderWidth: 1.5,
          },
          label: {
            show: true,
            position: "top",
            formatter: () => grp,
            fontSize: 10,
            fontWeight: 700,
            color: grpColor,
          },
          data: gp.map(({ p, idx }) => {
            const emphasized = hoveredPeakIdx === idx || selectedPeakIdx === idx;
            return {
              value: [
                convertSiValueToDisplay(xCol, p.potential_v, displayUnits, metadata),
                convertSiValueToDisplay(yCol, p.raw_current_a, displayUnits, metadata),
              ],
              peakIdx: idx,
              symbolSize: emphasized ? 17 : 9,
              itemStyle: emphasized
                ? {
                    color: grpColor,
                    borderColor: "#FFFFFF",
                    borderWidth: 3,
                    shadowBlur: 12,
                    shadowColor: grpColor,
                  }
                : undefined,
            };
          }),
        });
      }
    }

    return {
      grid: { left: 72, right: 24, top: 38, bottom: 52, containLabel: false },
      xAxis: {
        type: "value",
        name: xLabel,
        nameLocation: "middle",
        nameGap: 30,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: yLabel,
        nameLocation: "middle",
        nameGap: 52,
        scale: true,
      },
      series,
    };
  }, [
    convertedTraces,
    tokens,
    isCvMode,
    peaks,
    allGroups,
    hoveredPeakIdx,
    selectedPeakIdx,
    highlightedCurveId,
    xCol,
    yCol,
    displayUnits,
    metadata,
    xLabel,
    yLabel,
    t,
  ]);

  const toSiCoords = (clientX: number, clientY: number): [number, number] | null => {
    const chart = chartInstanceRef.current;
    const host = overlayHostRef.current;
    if (!chart || !host) return null;
    const rect = host.getBoundingClientRect();
    const px = clientX - rect.left;
    const py = clientY - rect.top;
    const pt = chart.convertFromPixel({ seriesIndex: 0 }, [px, py]);
    if (!Array.isArray(pt) || pt.length < 2) return null;
    const xDisp = Number(pt[0]);
    const yDisp = Number(pt[1]);
    if (!Number.isFinite(xDisp) || !Number.isFinite(yDisp)) return null;
    return [
      convertDisplayValueToSi(xCol, xDisp, displayUnits, metadata),
      convertDisplayValueToSi(yCol, yDisp, displayUnits, metadata),
    ];
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (tool === "pan") return;
    if (tool === "point") {
      const coords = toSiCoords(e.clientX, e.clientY);
      if (coords && onPickPoint) onPickPoint(coords[0], coords[1], peakGroup);
      return;
    }
    const rect = overlayHostRef.current?.getBoundingClientRect();
    if (!rect) return;
    const x0 = e.clientX - rect.left;
    const y0 = e.clientY - rect.top;
    setDragState({ x0, y0, x1: x0, y1: y0 });
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragState || !overlayHostRef.current) return;
    const rect = overlayHostRef.current.getBoundingClientRect();
    setDragState({
      ...dragState,
      x1: e.clientX - rect.left,
      y1: e.clientY - rect.top,
    });
  };

  const handlePointerUp = () => {
    if (!dragState || !overlayHostRef.current) return;
    const rect = overlayHostRef.current.getBoundingClientRect();
    const p0 = toSiCoords(rect.left + dragState.x0, rect.top + dragState.y0);
    const p1 = toSiCoords(rect.left + dragState.x1, rect.top + dragState.y1);
    setDragState(null);
    if (!p0 || !p1) return;
    if (tool === "line" && onPickLine) {
      onPickLine(p0[0], p0[1], p1[0], p1[1], peakGroup);
    } else if (tool === "box" && onPickBox) {
      onPickBox(
        Math.min(p0[0], p1[0]),
        Math.max(p0[0], p1[0]),
        Math.min(p0[1], p1[1]),
        Math.max(p0[1], p1[1]),
        peakGroup
      );
    }
  };

  const xKind = classifyColumn(xCol);
  const yKind = classifyColumn(yCol);
  const showPotentialUnit =
    xKind === "potential" ||
    yKind === "potential" ||
    xKind === "counter_potential" ||
    yKind === "counter_potential";
  const showCurrentUnit = xKind === "current" || yKind === "current";
  const showTimeUnit = xKind === "time" || yKind === "time";

  const tools: { id: InteractionTool; label: string; Icon: typeof Move }[] = isCvMode
    ? [
        { id: "pan", label: t("chart.toolPan"), Icon: Move },
        { id: "point", label: t("chart.toolPoint"), Icon: Crosshair },
        { id: "line", label: t("chart.toolLine"), Icon: Slash },
        { id: "box", label: t("chart.toolBox"), Icon: SquareDashed },
      ]
    : [{ id: "pan", label: t("chart.toolPan"), Icon: Move }];

  const lastCycle = activeCycles.length > 0 ? activeCycles[activeCycles.length - 1] : null;
  const activeGroupColor = getPeakGroupColor(peakGroup);

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      {/* Compact Plot Toolbar: Physical Axes, Units, Active Cycle, CV Peak Group & Pickers */}
      <div
        className="ec-panel flex flex-wrap items-center justify-between gap-2 px-3 py-1.5 border-b text-xs shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex items-center gap-2 flex-wrap">
          <div className="flex items-center gap-1">
            <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
              {t("chart.xAxis")}:
            </span>
            <select
              aria-label={t("chart.xAxis")}
              value={xCol}
              onChange={(e) => onChangeAxes(e.target.value, yCol)}
              className="ec-input !py-0.5 !text-[11px]"
            >
              {availableColumns.map((c) => (
                <option key={c} value={c}>
                  {getColumnDisplayLabel(c, displayUnits, t)}
                </option>
              ))}
            </select>
          </div>
          <div className="flex items-center gap-1">
            <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
              {t("chart.yAxis")}:
            </span>
            <select
              aria-label={t("chart.yAxis")}
              value={yCol}
              onChange={(e) => onChangeAxes(xCol, e.target.value)}
              className="ec-input !py-0.5 !text-[11px]"
            >
              {availableColumns.map((c) => (
                <option key={c} value={c}>
                  {getColumnDisplayLabel(c, displayUnits, t)}
                </option>
              ))}
            </select>
          </div>

          {/* Interactive Physical Display Unit Selectors */}
          {showPotentialUnit && (
            <select
              aria-label={`${t("axis.potential")} ${t("axis.unit")}`}
              value={displayUnits.potential_unit}
              onChange={(e) =>
                onChangeDisplayUnits({
                  ...displayUnits,
                  potential_unit: e.target.value as DisplayUnitPrefs["potential_unit"],
                })
              }
              className="ec-input !py-0.5 !text-[11px]"
            >
              <option value="V">V</option>
              <option value="mV">mV</option>
            </select>
          )}
          {showCurrentUnit && (
            <select
              aria-label={`${t("axis.current")} ${t("axis.unit")}`}
              value={displayUnits.current_unit}
              onChange={(e) =>
                onChangeDisplayUnits({
                  ...displayUnits,
                  current_unit: e.target.value as DisplayUnitPrefs["current_unit"],
                })
              }
              className="ec-input !py-0.5 !text-[11px]"
            >
              <option value="mA">mA</option>
              <option value="A">A</option>
              <option value="uA">µA</option>
              <option value="mA/cm2">mA/cm²</option>
              <option value="A/g">A/g</option>
            </select>
          )}
          {showTimeUnit && (
            <select
              aria-label={`${t("axis.time")} ${t("axis.unit")}`}
              value={displayUnits.time_unit}
              onChange={(e) =>
                onChangeDisplayUnits({
                  ...displayUnits,
                  time_unit: e.target.value as DisplayUnitPrefs["time_unit"],
                })
              }
              className="ec-input !py-0.5 !text-[11px]"
            >
              <option value="s">s</option>
              <option value="min">min</option>
              <option value="h">h</option>
            </select>
          )}

          {/* Active Dataset Cycle Quick Selector */}
          {activeCycles.length > 1 && onChangeActiveCycle && (
            <select
              aria-label={t("explorer.cycleSelector")}
              value={activeCycleValue === "all" ? "all" : String(activeCycleValue)}
              onChange={(e) =>
                onChangeActiveCycle(
                  e.target.value === "all" ? "all" : Number(e.target.value)
                )
              }
              className="ec-input !py-0.5 !text-[11px]"
            >
              <option value="all">{t("explorer.allCycles")}</option>
              {activeCycles.map((c) => (
                <option key={c} value={String(c)}>
                  {t("axis.cycle")} #{c}
                  {c === lastCycle ? ` (${t("cv.cycleAutoStable")})` : ""}
                </option>
              ))}
            </select>
          )}

          {equalAspect && (
            <span
              className="px-1.5 py-0.5 rounded text-[10px] font-semibold"
              style={{ backgroundColor: "var(--ec-bg)", color: "var(--ec-accent)" }}
            >
              {t("chart.nyquistEqual")}
            </span>
          )}
        </div>

        {/* Interactive Tools + CV Peak Group Selector (A/B/C/Custom) + Clear */}
        <div className="flex items-center gap-1 flex-wrap">
          {isCvMode && onLockAllCvCycle && (
            <div className="flex items-center gap-1 mr-1">
              <button
                type="button"
                data-testid="cv-lock-last-cycle-btn"
                onClick={() => onLockAllCvCycle("last")}
                className="ec-btn !px-2 !py-0.5 !text-[10px]"
                title={t("cv.lockAllLastCycle")}
              >
                <Lock size={11} />
                <span>{t("cv.lockAllLastCycle")}</span>
              </button>
              {activeCycles.length > 1 && (
                <select
                  aria-label={t("cv.lockCycleN")}
                  defaultValue=""
                  onChange={(e) => {
                    if (e.target.value) {
                      onLockAllCvCycle(Number(e.target.value));
                      e.target.value = "";
                    }
                  }}
                  className="ec-input !py-0.5 !px-1 !text-[10px]"
                >
                  <option value="">{t("cv.lockCycleN")}</option>
                  {activeCycles.map((c) => (
                    <option key={c} value={String(c)}>
                      #{c}
                    </option>
                  ))}
                </select>
              )}
            </div>
          )}

          {isCvMode && onChangePeakGroup && (
            <div className="flex items-center gap-1 mr-1">
              <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("cv.peakGroup")}:
              </span>
              {allGroups.map((g) => {
                const c = getPeakGroupColor(g);
                return (
                  <button
                    key={g}
                    type="button"
                    onClick={() => onChangePeakGroup(g)}
                    className="ec-btn !px-2 !py-0.5 !text-[11px] font-bold"
                    style={{
                      borderColor: peakGroup === g ? c : "var(--ec-border)",
                      color: peakGroup === g ? c : "var(--ec-text-muted)",
                    }}
                  >
                    {g}
                  </button>
                );
              })}
            </div>
          )}

          {tools.map(({ id, label, Icon }) => (
            <button
              key={id}
              type="button"
              onClick={() => setTool(id)}
              className={`ec-btn !px-2 !py-1 !text-[11px] ${tool === id ? "ec-btn-primary" : ""}`}
              title={label}
            >
              <Icon size={13} />
              <span className="hidden xl:inline">{label}</span>
            </button>
          ))}

          {isCvMode && peaks.length > 0 && onClearPeaks && (
            <button
              type="button"
              onClick={onClearPeaks}
              className="ec-btn !px-2 !py-1 !text-[11px]"
              title={t("cv.clearPeaks")}
            >
              <Trash2 size={13} />
              <span className="hidden xl:inline">{t("cv.clearPeaks")}</span>
            </button>
          )}

          <button
            type="button"
            onClick={() => setResetKey((k) => k + 1)}
            className="ec-btn !px-2 !py-1 !text-[11px]"
            title={t("chart.resetZoom")}
          >
            <RotateCcw size={13} />
          </button>
        </div>
      </div>

      {/* High-FPS ECharts Canvas Viewport + Optional CV ROI Selection Overlay */}
      <div
        ref={overlayHostRef}
        className="relative flex-1 w-full min-h-0 overflow-hidden select-none"
        style={{
          backgroundColor: tokens.plotBg,
          cursor: tool === "pan" ? "grab" : "crosshair",
        }}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
      >
        <EChartCanvas
          chartId="raw-scientific-chart"
          option={chartOption}
          equalAspect={equalAspectSpec}
          resetKey={resetKey}
          enableZoom={tool === "pan"}
          instanceRef={chartInstanceRef}
        />

        {/* Visual Line / Box ROI Drag Overlay */}
        {dragState && tool === "box" && (
          <div
            className="pointer-events-none absolute border-2 border-dashed"
            style={{
              left: Math.min(dragState.x0, dragState.x1),
              top: Math.min(dragState.y0, dragState.y1),
              width: Math.abs(dragState.x1 - dragState.x0),
              height: Math.abs(dragState.y1 - dragState.y0),
              borderColor: activeGroupColor,
              backgroundColor: `${activeGroupColor}22`,
            }}
          />
        )}
        {dragState && tool === "line" && (
          <svg className="pointer-events-none absolute inset-0 w-full h-full">
            <line
              x1={dragState.x0}
              y1={dragState.y0}
              x2={dragState.x1}
              y2={dragState.y1}
              stroke={activeGroupColor}
              strokeWidth={2}
              strokeDasharray="6 4"
            />
          </svg>
        )}
      </div>

      {/* Structured Interactive CV Peak & Group Manager Table (Bi-directionally linked with chart!) */}
      {isCvMode && onDeletePeak && onClearPeaks && (
        <CvPeakManagerTable
          peaks={peaks}
          cvDatasets={cvDatasets}
          datasetNamesById={datasetNamesById}
          displayUnits={displayUnits}
          metadata={metadata}
          availableGroups={allGroups}
          hoveredPeakIdx={hoveredPeakIdx}
          selectedPeakIdx={selectedPeakIdx}
          onHoverPeak={setHoveredPeakIdx}
          onSelectPeak={setSelectedPeakIdx}
          onHighlightCurve={onHighlightCurve}
          onChangePeakGroup={(idx, g) => onChangePeakRowGroup?.(idx, g)}
          onCreateGroup={(g, idx) => onCreatePeakGroup?.(g, idx)}
          onRenameGroup={onRenamePeakGroup}
          onClearGroup={onClearPeakGroup}
          onBatchMovePeaks={onBatchMovePeaks}
          onBatchDeletePeaks={onBatchDeletePeaks}
          onDeletePeak={onDeletePeak}
          onClearPeaks={onClearPeaks}
        />
      )}

      {/* Status Footer */}
      <div
        className="ec-panel border-t px-3 py-1 flex items-center justify-between text-[11px] font-mono shrink-0"
        style={{ borderColor: "var(--ec-border)", color: "var(--ec-text-muted)" }}
      >
        <span>
          {xLabel} vs {yLabel}
        </span>
        <span>
          {originalCount > renderedCount && renderedCount > 0
            ? `${t("chart.renderStats")}: ${renderedCount.toLocaleString()} / ${originalCount.toLocaleString()} (${renderStrategy})`
            : originalCount > 0
            ? `${t("chart.fullRes")}: ${originalCount.toLocaleString()}`
            : t("explorer.empty")}
        </span>
      </div>
    </div>
  );
};
