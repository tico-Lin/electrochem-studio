import * as echarts from "echarts";
import type { ECharts, EChartsOption } from "echarts";

export interface RegisteredChartEntry {
  chartId: string;
  chart: ECharts;
  option: EChartsOption;
  width: number;
  height: number;
  backgroundColor: string;
}

const activeCharts = new Map<string, RegisteredChartEntry>();

export function registerActiveChart(entry: RegisteredChartEntry): void {
  activeCharts.set(entry.chartId, entry);
}

export function unregisterActiveChart(chartId: string, chart: ECharts): void {
  const existing = activeCharts.get(chartId);
  if (existing && existing.chart === chart) {
    activeCharts.delete(chartId);
  }
}

export function listActiveCharts(): RegisteredChartEntry[] {
  return Array.from(activeCharts.values()).filter((e) => !e.chart.isDisposed());
}

function escapeXmlAttr(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/**
 * Render an ECharts option to a standalone vector SVG string via a hidden offscreen SVG instance.
 */
function renderOptionToSvgString(entry: RegisteredChartEntry): string | null {
  if (typeof document === "undefined") return null;
  const host = document.createElement("div");
  const w = Math.max(480, Math.round(entry.width));
  const h = Math.max(300, Math.round(entry.height));
  host.style.position = "fixed";
  host.style.left = "-99999px";
  host.style.top = "-99999px";
  host.style.width = `${w}px`;
  host.style.height = `${h}px`;
  document.body.appendChild(host);
  try {
    const svgChart = echarts.init(host, undefined, {
      renderer: "svg",
      width: w,
      height: h,
    });
    svgChart.setOption({ ...entry.option, animation: false }, { notMerge: true });
    const markup = svgChart.renderToSVGString();
    svgChart.dispose();
    return markup;
  } catch {
    return null;
  } finally {
    host.remove();
  }
}

/**
 * Capture the entire currently visible PlotDeck analysis view as a single vector SVG string
 * (stitching multi-panel views such as Dunn + K1/K2 + Stacked Bar vertically if >1 chart is mounted).
 */
export function captureActiveViewSvg(): string | null {
  const entries = listActiveCharts();
  if (entries.length === 0) return null;

  if (entries.length === 1) {
    return renderOptionToSvgString(entries[0]);
  }

  const gap = 16;
  const rendered: { svg: string; w: number; h: number }[] = [];
  for (const e of entries) {
    const svg = renderOptionToSvgString(e);
    if (svg) {
      rendered.push({
        svg,
        w: Math.max(480, Math.round(e.width)),
        h: Math.max(300, Math.round(e.height)),
      });
    }
  }
  if (rendered.length === 0) return null;
  const totalW = Math.max(...rendered.map((r) => r.w));
  const totalH = rendered.reduce((acc, r) => acc + r.h, 0) + gap * (rendered.length - 1);
  const bg = escapeXmlAttr(entries[0].backgroundColor || "#FFFFFF");

  let yCursor = 0;
  const blocks: string[] = [];
  for (const r of rendered) {
    const inner = r.svg
      .replace(/^<\?xml[^>]*\?>\s*/i, "")
      .replace(/<svg\b([^>]*)>/i, `<svg x="0" y="${yCursor}" width="${r.w}" height="${r.h}"$1>`);
    blocks.push(inner);
    yCursor += r.h + gap;
  }

  return `<svg xmlns="http://www.w3.org/2000/svg" width="${totalW}" height="${totalH}" viewBox="0 0 ${totalW} ${totalH}"><rect width="100%" height="100%" fill="${bg}"/>${blocks.join("")}</svg>`;
}

function loadImageElement(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = (e) => reject(e);
    img.src = src;
  });
}

/**
 * Capture the currently visible PlotDeck analysis view at publication-grade high DPI
 * (`pixelRatio = 4` -> ~600 DPI equivalent on 6-8 inch journal figures) as a PNG data URL.
 */
export async function captureActiveViewPngBase64(pixelRatio = 4): Promise<string | null> {
  const entries = listActiveCharts();
  if (entries.length === 0) return null;

  if (entries.length === 1) {
    const e = entries[0];
    return e.chart.getDataURL({
      type: "png",
      pixelRatio,
      backgroundColor: e.backgroundColor || "#FFFFFF",
      excludeComponents: ["toolbox"],
    });
  }

  // Composite multiple visible panels vertically at high DPI
  const imgs: { img: HTMLImageElement; bg: string }[] = [];
  for (const e of entries) {
    const url = e.chart.getDataURL({
      type: "png",
      pixelRatio,
      backgroundColor: e.backgroundColor || "#FFFFFF",
      excludeComponents: ["toolbox"],
    });
    const img = await loadImageElement(url);
    imgs.push({ img, bg: e.backgroundColor || "#FFFFFF" });
  }
  if (imgs.length === 0) return null;

  const gapPx = 16 * pixelRatio;
  const totalW = Math.max(...imgs.map((x) => x.img.width));
  const totalH = imgs.reduce((acc, x) => acc + x.img.height, 0) + gapPx * (imgs.length - 1);
  const canvas = document.createElement("canvas");
  canvas.width = totalW;
  canvas.height = totalH;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  ctx.fillStyle = imgs[0].bg;
  ctx.fillRect(0, 0, totalW, totalH);
  let y = 0;
  for (const x of imgs) {
    ctx.drawImage(x.img, 0, y);
    y += x.img.height + gapPx;
  }
  return canvas.toDataURL("image/png");
}

/** Browser-preview fallback download trigger when running outside the Tauri desktop shell. */
export function triggerBrowserDownload(filename: string, content: string | Blob, mimeType: string): void {
  if (typeof document === "undefined") return;
  const blob = content instanceof Blob ? content : new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
