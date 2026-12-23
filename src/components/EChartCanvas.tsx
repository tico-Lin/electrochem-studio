import React, { useEffect, useMemo, useRef, useState } from "react";
import * as echarts from "echarts";
import type { ECharts, EChartsOption } from "echarts";
import { LOCALES, useI18n } from "../i18n";
import { useTheme } from "../theme";
import type { ThemeTokens } from "../theme/presets";
import { registerActiveChart, unregisterActiveChart } from "../utils/chartExport";

export interface EqualAspectSpec {
  xValues: number[];
  yValues: number[];
}

interface EChartCanvasProps {
  chartId?: string;
  option: EChartsOption;
  className?: string;
  style?: React.CSSProperties;
  equalAspect?: EqualAspectSpec | null;
  resetKey?: number;
  enableZoom?: boolean;
  instanceRef?: React.MutableRefObject<ECharts | null>;
}

/**
 * Build consistent theme- and locale-synchronized ECharts axis styling.
 * Always passes concrete OS CJK font stacks (never CSS var()) because HTML5 Canvas2D
 * cannot resolve CSS custom properties inside ctx.font.
 */
export function makeBaseAxisStyle(tokens: ThemeTokens, fontStack: string) {
  return {
    nameTextStyle: {
      color: tokens.plotText,
      fontFamily: fontStack,
      fontSize: 12,
      fontWeight: 600,
    },
    axisLine: { lineStyle: { color: tokens.plotAxis, width: 1.2 } },
    axisTick: { lineStyle: { color: tokens.plotAxis, width: 1 } },
    axisLabel: {
      color: tokens.plotText,
      fontFamily: fontStack,
      fontSize: 11,
    },
    splitLine: {
      show: true,
      lineStyle: { color: tokens.plotGrid, width: 1, type: "dashed" as const },
    },
  };
}

export function buildThemedOption(
  option: EChartsOption,
  tokens: ThemeTokens,
  fontStack: string,
  enableZoom: boolean,
  equalBounds?: { xMin: number; xMax: number; yMin: number; yMax: number } | null
): EChartsOption {
  const baseAxis = makeBaseAxisStyle(tokens, fontStack);

  const patchAxis = (
    axis: EChartsOption["xAxis"] | EChartsOption["yAxis"],
    isX: boolean
  ) => {
    const patchOne = (a: Record<string, unknown>, idx: number) => {
      const merged: Record<string, unknown> = {
        ...baseAxis,
        ...a,
        nameTextStyle: { ...baseAxis.nameTextStyle, ...(a.nameTextStyle as object | undefined) },
        axisLine: {
          ...baseAxis.axisLine,
          ...(a.axisLine as object | undefined),
          lineStyle: {
            ...baseAxis.axisLine.lineStyle,
            ...((a.axisLine as { lineStyle?: object } | undefined)?.lineStyle ?? {}),
          },
        },
        axisTick: {
          ...baseAxis.axisTick,
          ...(a.axisTick as object | undefined),
        },
        axisLabel: { ...baseAxis.axisLabel, ...(a.axisLabel as object | undefined) },
        splitLine: {
          ...baseAxis.splitLine,
          ...(a.splitLine as object | undefined),
          show: idx === 0 ? ((a.splitLine as { show?: boolean } | undefined)?.show ?? true) : false,
        },
      };
      if (equalBounds && idx === 0) {
        merged.min = isX ? equalBounds.xMin : equalBounds.yMin;
        merged.max = isX ? equalBounds.xMax : equalBounds.yMax;
      }
      return merged;
    };
    if (Array.isArray(axis)) {
      return axis.map((item, idx) => patchOne(item as Record<string, unknown>, idx));
    }
    if (axis && typeof axis === "object") {
      return patchOne(axis as Record<string, unknown>, 0);
    }
    return axis;
  };

  const defaultDataZoom: echarts.DataZoomComponentOption[] = enableZoom
    ? [
        {
          type: "inside" as const,
          xAxisIndex: [0],
          filterMode: "none" as const,
          zoomOnMouseWheel: true,
          moveOnMouseMove: true,
          moveOnMouseWheel: false,
        },
        {
          type: "inside" as const,
          yAxisIndex: [0],
          filterMode: "none" as const,
          zoomOnMouseWheel: true,
          moveOnMouseMove: true,
          moveOnMouseWheel: false,
        },
      ]
    : [];

  const mergedLegend: EChartsOption["legend"] = Array.isArray(option.legend)
    ? option.legend
    : {
        top: 4,
        type: "scroll",
        textStyle: {
          color: tokens.plotText,
          fontFamily: fontStack,
          fontSize: 11,
        },
        pageTextStyle: { color: tokens.plotText },
        ...(option.legend ?? {}),
      };

  return {
    animation: false,
    backgroundColor: tokens.plotBg,
    color: tokens.palette,
    textStyle: {
      fontFamily: fontStack,
      color: tokens.plotText,
      fontSize: 11,
    },
    tooltip: {
      trigger: "axis",
      confine: true,
      backgroundColor: tokens.surface,
      borderColor: tokens.border,
      borderWidth: 1,
      textStyle: {
        color: tokens.text,
        fontFamily: fontStack,
        fontSize: 11,
      },
      axisPointer: {
        type: "cross",
        lineStyle: { color: tokens.accent, width: 1, type: "dashed" },
        crossStyle: { color: tokens.accent, width: 1, type: "dashed" },
        label: {
          backgroundColor: tokens.surfaceElevated,
          color: tokens.text,
          fontFamily: fontStack,
          fontSize: 10,
        },
      },
      ...(option.tooltip && typeof option.tooltip === "object" && !Array.isArray(option.tooltip)
        ? option.tooltip
        : {}),
    },
    dataZoom: option.dataZoom ?? defaultDataZoom,
    ...option,
    legend: mergedLegend,
    xAxis: patchAxis(option.xAxis, true) as EChartsOption["xAxis"],
    yAxis: patchAxis(option.yAxis, false) as EChartsOption["yAxis"],
  };
}

function computeEqualAspectBounds(
  spec: EqualAspectSpec | null | undefined,
  width: number,
  height: number
): { xMin: number; xMax: number; yMin: number; yMax: number } | null {
  if (!spec || spec.xValues.length === 0 || spec.yValues.length === 0) return null;
  let xMin = Infinity;
  let xMax = -Infinity;
  let yMin = Infinity;
  let yMax = -Infinity;
  const n = Math.min(spec.xValues.length, spec.yValues.length);
  for (let i = 0; i < n; i++) {
    const xv = spec.xValues[i];
    const yv = spec.yValues[i];
    if (Number.isFinite(xv) && Number.isFinite(yv)) {
      if (xv < xMin) xMin = xv;
      if (xv > xMax) xMax = xv;
      if (yv < yMin) yMin = yv;
      if (yv > yMax) yMax = yv;
    }
  }
  if (!Number.isFinite(xMin) || !Number.isFinite(yMin)) return null;
  const dx = Math.max(1e-6, xMax - xMin);
  const dy = Math.max(1e-6, yMax - yMin);
  xMin -= dx * 0.05;
  xMax += dx * 0.05;
  yMin -= dy * 0.05;
  yMax += dy * 0.05;

  const plotW = Math.max(120, width - 110);
  const plotH = Math.max(100, height - 88);
  const unitsPerPx = Math.max((xMax - xMin) / plotW, (yMax - yMin) / plotH);
  const spanX = unitsPerPx * plotW;
  const spanY = unitsPerPx * plotH;
  const xCenter = 0.5 * (xMin + xMax);
  const yCenter = 0.5 * (yMin + yMax);
  return {
    xMin: Number((xCenter - 0.5 * spanX).toPrecision(5)),
    xMax: Number((xCenter + 0.5 * spanX).toPrecision(5)),
    yMin: Number((yCenter - 0.5 * spanY).toPrecision(5)),
    yMax: Number((yCenter + 0.5 * spanY).toPrecision(5)),
  };
}

export const EChartCanvas: React.FC<EChartCanvasProps> = ({
  chartId = "ec-chart",
  option,
  className = "",
  style,
  equalAspect = null,
  resetKey = 0,
  enableZoom = true,
  instanceRef,
}) => {
  const { locale } = useI18n();
  const { tokens } = useTheme();
  const hostRef = useRef<HTMLDivElement | null>(null);
  const chartRef = useRef<ECharts | null>(null);
  const [dims, setDims] = useState({ width: 640, height: 360 });

  const fontStack = LOCALES[locale].fontStack;

  const equalBounds = useMemo(
    () => computeEqualAspectBounds(equalAspect, dims.width, dims.height),
    [equalAspect, dims.width, dims.height]
  );

  const finalOption = useMemo(
    () => buildThemedOption(option, tokens, fontStack, enableZoom, equalBounds),
    [option, tokens, fontStack, enableZoom, equalBounds]
  );

  const seriesCount = Array.isArray(option.series) ? option.series.length : option.series ? 1 : 0;

  useEffect(() => {
    const el = hostRef.current;
    if (!el) return;

    // Gracefully skip canvas init in jsdom environments lacking 2D canvas bindings
    let canRenderCanvas = true;
    try {
      const probe = document.createElement("canvas");
      canRenderCanvas = typeof probe.getContext === "function" && probe.getContext("2d") !== null;
    } catch {
      canRenderCanvas = false;
    }

    if (!canRenderCanvas) return;

    const chart = echarts.init(el, undefined, {
      renderer: "canvas",
      useDirtyRect: false,
    });
    chartRef.current = chart;
    if (instanceRef) instanceRef.current = chart;

    const updateSize = () => {
      const rect = el.getBoundingClientRect();
      if (rect.width > 20 && rect.height > 20) {
        setDims({ width: Math.floor(rect.width), height: Math.floor(rect.height) });
        chart.resize();
      }
    };
    updateSize();

    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      ro = new ResizeObserver(() => updateSize());
      ro.observe(el);
    }

    return () => {
      ro?.disconnect();
      unregisterActiveChart(chartId, chart);
      chart.dispose();
      chartRef.current = null;
      if (instanceRef) instanceRef.current = null;
    };
  }, [chartId, instanceRef]);

  useEffect(() => {
    const chart = chartRef.current;
    if (!chart) return;
    chart.setOption(finalOption, { notMerge: true, lazyUpdate: false });
    registerActiveChart({
      chartId,
      chart,
      option: finalOption,
      width: dims.width,
      height: dims.height,
      backgroundColor: tokens.plotBg,
    });
  }, [chartId, finalOption, resetKey, dims.width, dims.height, tokens.plotBg]);

  return (
    <div
      ref={hostRef}
      data-chart-id={chartId}
      data-echarts-renderer="canvas"
      data-series-count={seriesCount}
      data-theme-plot-bg={tokens.plotBg}
      className={`w-full h-full min-h-[180px] ${className}`}
      style={{ backgroundColor: tokens.plotBg, ...style }}
    />
  );
};
