import React, { useEffect, useRef, useState } from "react";
import uPlot from "uplot";
import { Crosshair, Move, RotateCcw, Slash, SquareDashed } from "lucide-react";
import { LOCALES, useI18n } from "../i18n";
import { useTheme } from "../theme";
import type { CvPeak } from "../types/electrochem";

export type InteractionTool = "pan" | "point" | "line" | "box";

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
  xLabel: string;
  yLabel: string;
  availableColumns: string[];
  xCol: string;
  yCol: string;
  onChangeAxes: (xCol: string, yCol: string) => void;
  equalAspect?: boolean;
  peaks?: CvPeak[];
  originalCount?: number;
  renderedCount?: number;
  renderStrategy?: string;
  onPickPoint?: (x: number, y: number) => void;
  onPickLine?: (x1: number, y1: number, x2: number, y2: number) => void;
  onPickBox?: (xmin: number, xmax: number, ymin: number, ymax: number) => void;
}

export const ScientificChart: React.FC<ScientificChartProps> = ({
  traces,
  xLabel,
  yLabel,
  availableColumns,
  xCol,
  yCol,
  onChangeAxes,
  equalAspect = false,
  peaks = [],
  originalCount = 0,
  renderedCount = 0,
  renderStrategy = "",
  onPickPoint,
  onPickLine,
  onPickBox,
}) => {
  const { locale, t } = useI18n();
  const { tokens } = useTheme();
  const containerRef = useRef<HTMLDivElement | null>(null);
  const plotRef = useRef<uPlot | null>(null);
  const [tool, setTool] = useState<InteractionTool>("pan");
  const [dragState, setDragState] = useState<{
    x0: number;
    y0: number;
    x1: number;
    y1: number;
  } | null>(null);
  const [cursorInfo, setCursorInfo] = useState<{ x: number; y: number } | null>(null);
  const [zoomKey, setZoomKey] = useState(0);

  // Build unified X/Y aligned uPlot matrix + scatter overlay rendering via draw hook
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    if (plotRef.current) {
      plotRef.current.destroy();
      plotRef.current = null;
    }

    const rect = el.getBoundingClientRect();
    const width = Math.max(280, Math.floor(rect.width - 12));
    const height = Math.max(240, Math.floor(rect.height - 12));

    let xMin = Infinity;
    let xMax = -Infinity;
    let yMin = Infinity;
    let yMax = -Infinity;
    for (const tr of traces) {
      for (let i = 0; i < tr.x.length; i++) {
        const xv = tr.x[i];
        const yv = tr.y[i];
        if (Number.isFinite(xv) && Number.isFinite(yv)) {
          if (xv < xMin) xMin = xv;
          if (xv > xMax) xMax = xv;
          if (yv < yMin) yMin = yv;
          if (yv > yMax) yMax = yv;
        }
      }
    }
    if (!Number.isFinite(xMin)) {
      xMin = 0;
      xMax = 1;
      yMin = 0;
      yMax = 1;
    }
    const dx = Math.max(1e-9, xMax - xMin);
    const dy = Math.max(1e-9, yMax - yMin);
    xMin -= dx * 0.04;
    xMax += dx * 0.04;
    yMin -= dy * 0.06;
    yMax += dy * 0.06;

    if (equalAspect) {
      const plotW = Math.max(100, width - 90);
      const plotH = Math.max(100, height - 80);
      const scale = Math.max((xMax - xMin) / plotW, (yMax - yMin) / plotH);
      xMax = xMin + scale * plotW;
      yMax = yMin + scale * plotH;
    }

    // Use lightweight uPlot coordinate frame + custom high-FPS Canvas2D path hook
    // (supports non-monotonic CV loops & Nyquist curves natively at >=60 FPS!)
    const data: uPlot.AlignedData = [
      [xMin, xMax],
      [yMin, yMax],
    ];

    const fontStack = LOCALES[locale].fontStack;

    const opts: uPlot.Options = {
      width,
      height,
      scales: {
        x: { time: false, range: (_u, min, max) => [min, max] },
        y: { range: (_u, min, max) => [min, max] },
      },
      cursor: {
        drag: { x: tool === "pan", y: tool === "pan", uni: 10 },
      },
      legend: { show: false },
      axes: [
        {
          label: xLabel,
          stroke: tokens.plotText,
          grid: { stroke: tokens.plotGrid, width: 1 },
          ticks: { stroke: tokens.plotAxis, width: 1 },
          font: `11px ${fontStack}`,
          labelFont: `600 12px ${fontStack}`,
        },
        {
          label: yLabel,
          stroke: tokens.plotText,
          grid: { stroke: tokens.plotGrid, width: 1 },
          ticks: { stroke: tokens.plotAxis, width: 1 },
          font: `11px ${fontStack}`,
          labelFont: `600 12px ${fontStack}`,
          size: 64,
        },
      ],
      series: [{}, { show: false }],
      hooks: {
        draw: [
          (u) => {
            const ctx = u.ctx;
            ctx.save();
            ctx.beginPath();
            ctx.rect(u.bbox.left, u.bbox.top, u.bbox.width, u.bbox.height);
            ctx.clip();

            traces.forEach((tr, tIdx) => {
              const color = tokens.palette[(tr.colorIndex ?? tIdx) % tokens.palette.length];
              ctx.strokeStyle = color;
              ctx.lineWidth = tr.dashed ? 2 * devicePixelRatio : 1.75 * devicePixelRatio;
              ctx.setLineDash(tr.dashed ? [6 * devicePixelRatio, 4 * devicePixelRatio] : []);
              ctx.beginPath();
              let started = false;
              for (let i = 0; i < tr.x.length; i++) {
                const xv = tr.x[i];
                const yv = tr.y[i];
                if (!Number.isFinite(xv) || !Number.isFinite(yv)) {
                  started = false;
                  continue;
                }
                const px = u.valToPos(xv, "x", true);
                const py = u.valToPos(yv, "y", true);
                if (!started) {
                  ctx.moveTo(px, py);
                  started = true;
                } else {
                  ctx.lineTo(px, py);
                }
              }
              ctx.stroke();
            });

            // Draw picked CV peaks & baseline annotations
            ctx.setLineDash([]);
            for (const p of peaks) {
              const px = u.valToPos(p.potential_v, "x", true);
              const py = u.valToPos(p.raw_current_a, "y", true);
              ctx.fillStyle = p.polarity === "Anodic" ? "#EF4444" : "#3B82F6";
              ctx.beginPath();
              ctx.arc(px, py, 4.5 * devicePixelRatio, 0, Math.PI * 2);
              ctx.fill();
              ctx.font = `600 ${10 * devicePixelRatio}px ${fontStack}`;
              ctx.fillText(p.group, px + 6 * devicePixelRatio, py - 5 * devicePixelRatio);
            }

            ctx.restore();
          },
        ],
        setCursor: [
          (u) => {
            const left = u.cursor.left;
            const top = u.cursor.top;
            if (left != null && top != null && left >= 0 && top >= 0) {
              const xv = u.posToVal(left, "x");
              const yv = u.posToVal(top, "y");
              if (Number.isFinite(xv) && Number.isFinite(yv)) {
                setCursorInfo({ x: xv, y: yv });
              }
            }
          },
        ],
      },
    };

    const u = new uPlot(opts, data, el);
    plotRef.current = u;

    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const w = Math.max(280, Math.floor(entry.contentRect.width - 12));
        const h = Math.max(240, Math.floor(entry.contentRect.height - 12));
        u.setSize({ width: w, height: h });
      }
    });
    ro.observe(el);

    return () => {
      ro.disconnect();
      u.destroy();
      plotRef.current = null;
    };
  }, [traces, xLabel, yLabel, equalAspect, peaks, tokens, tool, zoomKey, locale]);

  const toDataCoords = (clientX: number, clientY: number): [number, number] | null => {
    const u = plotRef.current;
    if (!u) return null;
    const over = u.over.getBoundingClientRect();
    const cssX = clientX - over.left;
    const cssY = clientY - over.top;
    const xv = u.posToVal(cssX, "x");
    const yv = u.posToVal(cssY, "y");
    if (!Number.isFinite(xv) || !Number.isFinite(yv)) return null;
    return [xv, yv];
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (tool === "pan") return;
    if (tool === "point") {
      const coords = toDataCoords(e.clientX, e.clientY);
      if (coords && onPickPoint) onPickPoint(coords[0], coords[1]);
      return;
    }
    const rect = containerRef.current?.getBoundingClientRect();
    if (!rect) return;
    const x0 = e.clientX - rect.left;
    const y0 = e.clientY - rect.top;
    setDragState({ x0, y0, x1: x0, y1: y0 });
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragState) return;
    const rect = containerRef.current?.getBoundingClientRect();
    if (!rect) return;
    setDragState({
      ...dragState,
      x1: e.clientX - rect.left,
      y1: e.clientY - rect.top,
    });
  };

  const handlePointerUp = () => {
    if (!dragState || !containerRef.current) return;
    const rect = containerRef.current.getBoundingClientRect();
    const p0 = toDataCoords(rect.left + dragState.x0, rect.top + dragState.y0);
    const p1 = toDataCoords(rect.left + dragState.x1, rect.top + dragState.y1);
    setDragState(null);
    if (!p0 || !p1) return;
    if (tool === "line" && onPickLine) {
      onPickLine(p0[0], p0[1], p1[0], p1[1]);
    } else if (tool === "box" && onPickBox) {
      onPickBox(
        Math.min(p0[0], p1[0]),
        Math.max(p0[0], p1[0]),
        Math.min(p0[1], p1[1]),
        Math.max(p0[1], p1[1])
      );
    }
  };

  return (
    <div className="flex flex-col h-full w-full overflow-hidden">
      {/* Compact Plot Toolbar */}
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
              value={xCol}
              onChange={(e) => onChangeAxes(e.target.value, yCol)}
              className="ec-input !py-0.5 !text-[11px]"
            >
              {availableColumns.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          </div>
          <div className="flex items-center gap-1">
            <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
              {t("chart.yAxis")}:
            </span>
            <select
              value={yCol}
              onChange={(e) => onChangeAxes(xCol, e.target.value)}
              className="ec-input !py-0.5 !text-[11px]"
            >
              {availableColumns.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          </div>
          {equalAspect && (
            <span
              className="px-1.5 py-0.5 rounded text-[10px] font-semibold"
              style={{ backgroundColor: "var(--ec-surface-elevated)", color: "var(--ec-accent)" }}
            >
              {t("chart.nyquistEqual")}
            </span>
          )}
        </div>

        {/* Interactive ROI & Zoom Tools */}
        <div className="flex items-center gap-1">
          {(
            [
              ["pan", Move, t("chart.toolPan")],
              ["point", Crosshair, t("chart.toolPoint")],
              ["line", Slash, t("chart.toolLine")],
              ["box", SquareDashed, t("chart.toolBox")],
            ] as const
          ).map(([id, Icon, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTool(id)}
              className={`ec-btn !px-2 !py-1 ${tool === id ? "ec-btn-primary" : ""}`}
              title={label}
            >
              <Icon size={13} />
              <span className="hidden xl:inline text-[11px]">{label}</span>
            </button>
          ))}
          <button
            type="button"
            onClick={() => setZoomKey((k) => k + 1)}
            className="ec-btn !px-2 !py-1"
            title={t("chart.resetZoom")}
          >
            <RotateCcw size={13} />
          </button>
        </div>
      </div>

      {/* Synchronized Theme Plot Canvas */}
      <div
        ref={containerRef}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        className="relative flex-1 w-full overflow-hidden p-1.5 touch-none"
        style={{ backgroundColor: tokens.plotBg }}
      >
        {/* Trace legend overlay */}
        {traces.length > 0 && (
          <div
            className="pointer-events-none absolute top-2 right-3 z-10 flex flex-wrap gap-2 px-2 py-1 rounded text-[11px] border"
            style={{
              backgroundColor: tokens.plotBg,
              borderColor: tokens.plotGrid,
              color: tokens.plotText,
              opacity: 0.92,
            }}
          >
            {traces.map((tr, idx) => (
              <span key={tr.id} className="inline-flex items-center gap-1">
                <span
                  className="inline-block w-2.5 h-0.5"
                  style={{
                    backgroundColor:
                      tokens.palette[(tr.colorIndex ?? idx) % tokens.palette.length],
                  }}
                />
                {tr.label}
              </span>
            ))}
          </div>
        )}

        {/* Drag overlay for Line / Box ROI pickers */}
        {dragState && (
          <svg className="pointer-events-none absolute inset-0 w-full h-full z-20">
            {tool === "line" ? (
              <line
                x1={dragState.x0}
                y1={dragState.y0}
                x2={dragState.x1}
                y2={dragState.y1}
                stroke={tokens.accent}
                strokeWidth={2}
                strokeDasharray="5,3"
              />
            ) : (
              <rect
                x={Math.min(dragState.x0, dragState.x1)}
                y={Math.min(dragState.y0, dragState.y1)}
                width={Math.abs(dragState.x1 - dragState.x0)}
                height={Math.abs(dragState.y1 - dragState.y0)}
                fill={tokens.accent}
                fillOpacity={0.14}
                stroke={tokens.accent}
                strokeWidth={1.5}
              />
            )}
          </svg>
        )}
      </div>

      {/* Status bar: Crosshair coordinates & Non-destructive proxy stats */}
      <div
        className="ec-panel border-t px-3 py-1 flex items-center justify-between text-[11px] font-mono shrink-0"
        style={{ borderColor: "var(--ec-border)", color: "var(--ec-text-muted)" }}
      >
        <div>
          {cursorInfo
            ? `X: ${cursorInfo.x.toPrecision(5)}   Y: ${cursorInfo.y.toPrecision(5)}`
            : `${xLabel} vs ${yLabel}`}
        </div>
        <div>
          {originalCount > 0 && (
            <span>
              {t("chart.renderStats")}: {renderedCount.toLocaleString()} /{" "}
              {originalCount.toLocaleString()} ({renderStrategy || t("chart.fullRes")})
            </span>
          )}
        </div>
      </div>
    </div>
  );
};
