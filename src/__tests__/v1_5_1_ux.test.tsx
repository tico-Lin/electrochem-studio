import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { enUS, I18nProvider, jaJP, LOCALES, SUPPORTED_LOCALES, zhCN, zhTW } from "../i18n";
import { ThemeProvider } from "../theme";
import { InspectorPanel } from "../components/InspectorPanel";
import { GcdFullTableView } from "../components/views/GcdViews";
import { PlotDeck } from "../components/PlotDeck";
import { LogConsoleDrawer } from "../components/LogConsoleDrawer";
import { TopRibbon } from "../components/TopRibbon";
import { formatDiagnosticLogText } from "../hooks/useAppLogs";
import { EMPTY_RESULTS } from "../hooks/useWorkspaceController";
import { DEFAULT_DISPLAY_UNITS } from "../utils/units";
import type {
  GcdAnalysisResult,
  GcdCycleMetrics,
  LiveNowPlayingState,
  LogEntry,
} from "../types/electrochem";

function buildSynthetic2000CycleGcd(): GcdAnalysisResult {
  const cycles: GcdCycleMetrics[] = [];
  for (let i = 1; i <= 2000; i++) {
    cycles.push({
      cycle: i,
      start_idx: (i - 1) * 20,
      peak_idx: (i - 1) * 20 + 10,
      valley_idx: i * 20,
      dt_charge_s: 20,
      dt_discharge_s: 19.6,
      applied_current_a: 0.002,
      v_peak_v: 1.0,
      v_valley_v: 0.0,
      v_extrap_v: 0.98,
      ir_drop_v: 0.02,
      ir_fit_r2: 0.99,
      ir_fit_slope: -0.05,
      ir_fit_intercept: 0.98,
      ir_fit_start_idx: (i - 1) * 20 + 11,
      ir_fit_end_idx: (i - 1) * 20 + 13,
      ir_mode_used: "linear",
      esr_ohm: 5.0,
      mean_r_we_ohm: 5.2,
      c_mass_linear_f_g: 200 - i * 0.01,
      c_mass_iec_f_g: 210 - i * 0.01,
      c_area_linear_f_cm2: 0.2,
      c_area_iec_f_cm2: 0.21,
      q_discharge_mah_g: 55 - i * 0.002,
      q_discharge_mah_cm2: 0.055,
      q_charge_mah_g: 55.2 - i * 0.002,
      coulombic_efficiency_pct: 99.6,
      energy_efficiency_pct: 91.5,
      energy_wh_kg: 27.5,
      power_w_kg: 5000,
      retention_pct: 100 - i * 0.004,
    });
  }
  return {
    segmentation_method: "current_step",
    retention_base_mode: "max_first5",
    retention_base_cycle: 3,
    retention_base_q_mah_g: 54.994,
    cycles,
    rate_steps: [],
    dqdv_curves: [],
    plateau_curves: [],
    diagnostics: [],
  };
}

describe("v1.5.1 4-Language i18n Key Parity", () => {
  it("keeps 100% identical keys across all 4 locales including v1.5.1 Live & Log keys", () => {
    const enKeys = Object.keys(enUS).sort();
    for (const loc of SUPPORTED_LOCALES) {
      const dict = LOCALES[loc].dict;
      expect(Object.keys(dict).sort()).toEqual(enKeys);
      expect(dict["live.badge"].trim().length).toBeGreaterThan(0);
      expect(dict["logs.title"].trim().length).toBeGreaterThan(0);
      expect(dict["logs.copyFull"].trim().length).toBeGreaterThan(0);
      expect(dict["gcd.summaryAvgCe"].trim().length).toBeGreaterThan(0);
    }
    expect(Object.keys(zhTW).length).toBe(enKeys.length);
    expect(Object.keys(zhCN).length).toBe(enKeys.length);
    expect(Object.keys(jaJP).length).toBe(enKeys.length);
  });
});

describe("v1.5.1 Zero-Lag Large GCD Rendering (O(1) Inspector Summary + 50-Row Paginated Table)", () => {
  it("renders at most 3 landmark rows in InspectorPanel and 50 paginated rows in GcdFullTableView for 2,000 cycles", () => {
    const gcd2000 = buildSynthetic2000CycleGcd();

    const inspectorHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <InspectorPanel
            dataset={null}
            results={{ ...EMPTY_RESULTS, gcd: gcd2000 }}
            onUpdateMetadata={vi.fn()}
            onJumpToGcdTable={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(inspectorHtml).toContain('data-testid="inspector-gcd-summary"');
    expect(inspectorHtml).toContain('data-testid="inspector-gcd-row-first"');
    expect(inspectorHtml).toContain('data-testid="inspector-gcd-row-base"');
    expect(inspectorHtml).toContain('data-testid="inspector-gcd-row-latest"');
    expect(inspectorHtml).toContain("2000");
    expect(inspectorHtml).toContain("99.60%");
    // Must NEVER dump intermediate cycle rows into Inspector DOM
    expect(inspectorHtml).not.toContain("#500");

    const tableHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <GcdFullTableView gcd={gcd2000} onOpenExport={vi.fn()} />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(tableHtml).toContain('data-testid="gcd-table-pagination"');
    expect(tableHtml).toContain("1–50 / 2000");
    expect(tableHtml).toContain('data-testid="gcd-cycle-row-1"');
    expect(tableHtml).toContain('data-testid="gcd-cycle-row-50"');
    expect(tableHtml).not.toContain('data-testid="gcd-cycle-row-51"');
    expect(tableHtml).not.toContain('data-testid="gcd-cycle-row-2000"');
  });
});

describe("v1.5.1 Live Now Playing Banner & Auto-Follow Live Controls", () => {
  const basePlotProps = {
    analysisTab: "cv" as const,
    activeSubTab: "raw",
    onChangeSubTab: vi.fn(),
    activeDataset: null,
    results: EMPTY_RESULTS,
    bodeSpectrum: null,
    traces: [],
    xCol: "e_we_v",
    yCol: "current_a",
    onChangeAxes: vi.fn(),
    displayUnits: DEFAULT_DISPLAY_UNITS,
    onChangeDisplayUnits: vi.fn(),
    renderMeta: { original: 0, rendered: 0, strategy: "" },
    peakGroup: "A",
    onChangePeakGroup: vi.fn(),
    onClearPeaks: vi.fn(),
    onDeletePeak: vi.fn(),
    onPickPoint: vi.fn(),
    onPickLine: vi.fn(),
    onPickBox: vi.fn(),
    onOpenExport: vi.fn(),
  };

  it("hides LIVE bar when offline and displays full telemetry + Auto-Follow toggle when live", () => {
    const offlineHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <PlotDeck {...basePlotProps} liveNowPlaying={null} />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(offlineHtml).not.toContain('data-testid="live-now-playing-bar"');

    const now = 1_760_000_125_000;
    const liveState: LiveNowPlayingState = {
      source: "watch",
      driverName: "Live View (Watch Folder)",
      channelLabel: "Ch01",
      datasetId: "ds_live_1",
      datasetName: "supercap_live_C01.mpr",
      technique: "CV",
      running: true,
      startedAtMs: now - 125_000, // 02:05 elapsed
      lastUpdatedMs: now - 2_000, // 2s ago
      currentEWeV: 0.4125,
      currentIA: 0.0025,
      pointCount: 1250,
      cycleCount: 4,
    };

    const liveHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <PlotDeck
            {...basePlotProps}
            liveNowPlaying={liveState}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onRelockLiveLatest={vi.fn()}
            nowMsOverride={now}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(liveHtml).toContain('data-testid="live-now-playing-bar"');
    expect(liveHtml).toContain("LIVE 進行中");
    expect(liveHtml).toContain("Ch01");
    expect(liveHtml).toContain("supercap_live_C01.mpr");
    expect(liveHtml).toContain("02:05");
    expect(liveHtml).toContain("0.4125 V");
    expect(liveHtml).toContain("2.50 mA");
    expect(liveHtml).toContain('data-testid="live-autofollow-toggle"');
    expect(liveHtml).toContain("暫停追隨");

    const pausedHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <PlotDeck
            {...basePlotProps}
            liveNowPlaying={liveState}
            autoFollowLive={false}
            onToggleAutoFollow={vi.fn()}
            onRelockLiveLatest={vi.fn()}
            nowMsOverride={now}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(pausedHtml).toContain("重新鎖定最新");
  });
});

describe("v1.5.1 Collapsible Diagnostic Log & Performance Telemetry Console", () => {
  const sampleLogs: LogEntry[] = [
    {
      id: 1,
      timestamp: "2026-12-24T09:30:01.123Z",
      level: "INFO",
      category: "GCD",
      duration_ms: 42.5,
      message: "GCD analyzed 'long_life.mpr' (2000 cycles)",
      detail: null,
    },
    {
      id: 2,
      timestamp: "2026-12-24T09:30:05.456Z",
      level: "ERROR",
      category: "INSTRUMENT",
      duration_ms: 12.1,
      message: "Autolab SDK DLL not found",
      detail: "checked C:\\Program Files\\Metrohm Autolab\\autolabsdk",
    },
  ];

  it("renders zero footprint when closed, full controls when open, diagnostic report formatter, and TopRibbon badge", () => {
    const closedHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LogConsoleDrawer
            open={false}
            logs={sampleLogs}
            onClose={vi.fn()}
            onClear={vi.fn()}
            onExport={vi.fn().mockResolvedValue(null)}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(closedHtml).toBe("");

    const openHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LogConsoleDrawer
            open={true}
            logs={sampleLogs}
            onClose={vi.fn()}
            onClear={vi.fn()}
            onExport={vi.fn().mockResolvedValue(null)}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(openHtml).toContain('data-testid="log-console-drawer"');
    expect(openHtml).toContain('data-testid="log-level-filter"');
    expect(openHtml).toContain('data-testid="log-category-filter"');
    expect(openHtml).toContain('data-testid="log-copy-btn"');
    expect(openHtml).toContain('data-testid="log-export-btn"');
    expect(openHtml).toContain("[42.5 ms]");
    expect(openHtml).toContain("Autolab SDK DLL not found");

    const report = formatDiagnosticLogText(sampleLogs);
    expect(report).toContain("ElectroChem Studio");
    expect(report).toContain("1.5.1");
    expect(report).toContain("Performance Summary (Timed Operations)");
    expect(report).toContain("GCD");
    expect(report).toContain("Autolab SDK DLL not found");

    const ribbonHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <TopRibbon
            onImport={vi.fn()}
            onOpenWizard={vi.fn()}
            onLoadDemo={vi.fn()}
            onOpenExport={vi.fn()}
            onOpenThemeStudio={vi.fn()}
            logsOpen={false}
            logErrorCount={3}
            onToggleLogs={vi.fn()}
            leftOpen={true}
            rightOpen={true}
            onToggleLeft={vi.fn()}
            onToggleRight={vi.fn()}
            hasActiveDataset={false}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(ribbonHtml).toContain('data-testid="ribbon-logs-btn"');
    expect(ribbonHtml).toContain('data-testid="ribbon-logs-error-badge"');
    expect(ribbonHtml).toContain(">3<");
  });
});
