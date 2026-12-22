import React, { useMemo, useRef, useState } from "react";
import type { ECharts, EChartsOption } from "echarts";
import { Crosshair, Move, RotateCcw, Slash, SquareDashed, Trash2, X } from "lucide-react";
import { useI18n } from "../i18n";
import { useTheme } from "../theme";
import type { CvPeak, DisplayUnitPrefs, PhysicalMetadata } from "../types/electrochem";
import {
  classifyColumn,
  convertDisplayValueToSi,
  convertSiArrayToDisplay,
  convertSiValueToDisplay,
  getColumnDisplayLabel,
} from "../utils/units";
import { EChartCanvas, type EqualAspectSpec } from "./EChartCanvas";

export type InteractionTool = "pan" | "point" | "line" | "box";
export type PeakGroupId = "A" | "B" | "C";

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
  peaks?: CvPeak[];
  peakGroup?: PeakGroupId;
  onChangePeakGroup?: (g: PeakGroupId) => void;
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

const PEAK_GROUP_COLORS: Record<PeakGroupId, string> = {
  A: "#EF4444",
  B: "#2563EB",
  C: "#10B981",
};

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
  peaks = [],
  peakGroup = "A",
  onChangePeakGroup,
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
  const [dragState, setDragState] = useState<{
    x0: number;
    y0: number;
    x1: number;
    y1: number;
  } | null>(null);

  const xLabel = getColumnDisplayLabel(xCol, displayUnits, t);
  const yLabel = getColumnDisplayLabel(yCol, displayUnits, t);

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
      return {
        name: tr.label,
        type: "line",
        data: pairs,
        showSymbol: false,
        sampling: undefined,
        large: pairs.length > 2000,
        lineStyle: {
          width: tr.dashed ? 2.2 : 1.8,
          type: tr.dashed ? "dashed" : "solid",
          color: tokens.palette[(tr.colorIndex ?? idx) % tokens.palette.length],
        },
        itemStyle: {
          color: tokens.palette[(tr.colorIndex ?? idx) % tokens.palette.length],
        },
      };
    });

    if (isCvMode && peaks.length > 0) {
      const groups: PeakGroupId[] = ["A", "B", "C"];
      for (const grp of groups) {
        const gp = peaks.filter((p) => p.group === grp);
        if (gp.length === 0) continue;
        series.push({
          name: `${t("cv.peakGroup")} ${grp}`,
          type: "scatter",
          symbolSize: 9,
          z: 10,
          itemStyle: {
            color: PEAK_GROUP_COLORS[grp],
            borderColor: tokens.plotBg,
            borderWidth: 1.5,
          },
          label: {
            show: true,
            position: "top",
            formatter: () => grp,
            fontSize: 10,
            fontWeight: 700,
            color: PEAK_GROUP_COLORS[grp],
          },
          data: gp.map((p) => [
            convertSiValueToDisplay(xCol, p.potential_v, displayUnits, metadata),
            convertSiValueToDisplay(yCol, p.raw_current_a, displayUnits, metadata),
          ]),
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
  }, [convertedTraces, tokens, isCvMode, peaks, xCol, yCol, displayUnits, metadata, xLabel, yLabel, t]);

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
  const showPotentialUnit = xKind === "potential" || yKind === "potential" || xKind === "counter_potential" || yKind === "counter_potential";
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

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      {/* Compact Plot Toolbar: Physical Axes, Units, CV Peak Group & Pickers */}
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

          {equalAspect && (
            <span
              className="px-1.5 py-0.5 rounded text-[10px] font-semibold"
              style={{ backgroundColor: "var(--ec-bg)", color: "var(--ec-accent)" }}
            >
              {t("chart.nyquistEqual")}
            </span>
          )}
        </div>

        {/* Interactive Tools + CV Peak Group Selector (A/B/C) + Clear */}
        <div className="flex items-center gap-1 flex-wrap">
          {isCvMode && onChangePeakGroup && (
            <div className="flex items-center gap-1 mr-1">
              <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("cv.peakGroup")}:
              </span>
              {(["A", "B", "C"] as PeakGroupId[]).map((g) => (
                <button
                  key={g}
                  type="button"
                  onClick={() => onChangePeakGroup(g)}
                  className="ec-btn !px-2 !py-0.5 !text-[11px] font-bold"
                  style={{
                    borderColor: peakGroup === g ? PEAK_GROUP_COLORS[g] : "var(--ec-border)",
                    color: peakGroup === g ? PEAK_GROUP_COLORS[g] : "var(--ec-text-muted)",
                  }}
                >
                  {g}
                </button>
              ))}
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

      {/* Selected CV Peaks Bar (Delete Single Peak) */}
      {isCvMode && peaks.length > 0 && (
        <div
          className="ec-panel-elevated border-b px-3 py-1 flex items-center gap-1.5 overflow-x-auto text-[11px] shrink-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <span className="font-semibold shrink-0" style={{ color: "var(--ec-text-muted)" }}>
            {t("cv.peaksFound")} ({peaks.length}):
          </span>
          {peaks.map((p, idx) => {
            const grp = (["A", "B", "C"].includes(p.group) ? p.group : "A") as PeakGroupId;
            return (
              <span
                key={`${p.curve_id}-${p.group}-${p.polarity}-${idx}`}
                className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded border shrink-0 font-mono text-[10px]"
                style={{
                  borderColor: PEAK_GROUP_COLORS[grp],
                  backgroundColor: "var(--ec-bg)",
                }}
              >
                <span className="font-bold" style={{ color: PEAK_GROUP_COLORS[grp] }}>
                  {p.group}
                </span>
                <span>
                  {p.polarity === "Anodic" ? t("cv.anodic") : t("cv.cathodic")} ·{" "}
                  {(p.scan_rate_v_s * 1e3).toFixed(0)}mV/s · {p.potential_v.toFixed(3)}V
                </span>
                {onDeletePeak && (
                  <button
                    type="button"
                    aria-label={t("cv.deletePeak")}
                    onClick={() => onDeletePeak(idx)}
                    className="hover:opacity-100 opacity-70 cursor-pointer ml-0.5"
                    title={t("cv.deletePeak")}
                  >
                    <X size={11} />
                  </button>
                )}
              </span>
            );
          })}
        </div>
      )}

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
              borderColor: PEAK_GROUP_COLORS[peakGroup],
              backgroundColor: `${PEAK_GROUP_COLORS[peakGroup]}22`,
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
              stroke={PEAK_GROUP_COLORS[peakGroup]}
              strokeWidth={2}
              strokeDasharray="6 4"
            />
          </svg>
        )}
      </div>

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
