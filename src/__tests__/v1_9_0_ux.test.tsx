import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { enUS, I18nProvider, LOCALES, SUPPORTED_LOCALES } from "../i18n";
import { ThemeProvider } from "../theme";
import { THEME_PRESETS, applyThemeTokensToDocument } from "../theme/presets";
import { App } from "../App";
import { TopRibbon } from "../components/TopRibbon";
import { WelcomeEmptyState } from "../components/WelcomeEmptyState";
import { PlotDeck } from "../components/PlotDeck";
import { StyleExportPanel } from "../components/StyleExportPanel";
import { LiveWorkbench } from "../components/LiveWorkbench";
import { InstrumentSettingsDrawer } from "../components/InstrumentSettingsDrawer";
import { EMPTY_RESULTS } from "../hooks/useWorkspaceController";
import { INITIAL_HAL_STATUS, INITIAL_WATCH_STATUS } from "../hooks/useInstrumentSession";
import { DEFAULT_DISPLAY_UNITS } from "../utils/units";
import type {
  ExperimentCompletedEvent,
  HalEnvironmentProbe,
  HalHubStatus,
} from "../types/electrochem";

const MOCK_PROBE: HalEnvironmentProbe = {
  biologic: {
    platform: "windows",
    olecom_supported_platform: true,
    olecom_available: true,
    detected_eclab_exe: "C:\\Program Files (x86)\\EC-Lab\\EClab.exe",
    olecom_registered_64bit: true,
    olecom_registered_32bit: true,
    olecom_registered: true,
    olecom_clsid: "{00000000-0000-0000-0000-000000000001}",
    olecom_registered_server_path: "C:\\Program Files (x86)\\EC-Lab\\EClab.exe",
    eclab_process_running: true,
    olecom_preflight_detail: "ok",
    eclib_supported_platform: true,
    eclib_available: false,
    detected_eclib_dll: null,
  },
  autolab: {
    platform: "windows",
    sdk_supported_platform: true,
    sdk_available: false,
    detected_sdk_path: null,
    sdk_is_32bit: null,
    powershell_executable: null,
    available_hardware_setups: [],
    usb_release_notice_required: false,
    fallback_mode: "offline_and_watch",
  },
  plugins: [],
};

function makeRunningHal(technique: string): HalHubStatus {
  return {
    connected: true,
    driver_kind: "BioLogicOleCom",
    capabilities: {
      driver_id: "biologic_olecom",
      model: "SP-50e",
      vendor: "BioLogic",
      serial_number: "78020",
      supports_sequence: true,
      supports_pause: true,
      channels: [
        {
          channel_id: 1,
          label: "C01",
          e_min_v: -10,
          e_max_v: 10,
          i_max_a: 1,
          has_eis: true,
          state: "Running",
          active_technique: technique,
          elapsed_s: 12,
          points_streamed: 24,
          is_online: true,
        },
      ],
    },
    any_running: true,
    estop_latched: false,
    estop_log: [],
    last_error: null,
  };
}

describe("v1.9.0 Quiet Workstation UX, Zero-File Welcome, 3-Step Live & 4-Theme Parity", () => {
  it("keeps 100% 4-locale key parity for all Quiet Workstation v1.9.0 keys", () => {
    const enKeys = Object.keys(enUS).sort();
    for (const loc of SUPPORTED_LOCALES) {
      const dict = LOCALES[loc].dict;
      expect(Object.keys(dict).sort()).toEqual(enKeys);
      expect(dict["ribbon.systemMenu"].length).toBeGreaterThan(1);
      expect(dict["welcome.cardOpenTitle"].length).toBeGreaterThan(1);
      expect(dict["panel.analyzeParamsTab"].length).toBeGreaterThan(1);
      expect(dict["panel.styleExportTab"].length).toBeGreaterThan(1);
      expect(dict["workbench.step1Channel"].length).toBeGreaterThan(1);
      expect(dict["workbench.openSourceNote"].length).toBeGreaterThan(10);
    }
  });

  it("renders minimal 3-zone TopRibbon with blue update dot on gear & full System Menu", () => {
    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <TopRibbon
            workspaceView="analysis"
            onChangeWorkspaceView={vi.fn()}
            activeContextLabel="Supercap_CV_50mVs.mpr"
            onImport={vi.fn()}
            onOpenProject={vi.fn()}
            onSaveProject={vi.fn()}
            onOpenWizard={vi.fn()}
            onLoadDemo={vi.fn()}
            onOpenExport={vi.fn()}
            onOpenBatchExport={vi.fn()}
            onOpenThemeStudio={vi.fn()}
            onOpenUpdater={vi.fn()}
            updateAvailable={true}
            latestVersion="1.9.1"
            currentVersion="1.9.0"
            leftOpen={true}
            rightOpen={true}
            onToggleLeft={vi.fn()}
            onToggleRight={vi.fn()}
            hasActiveDataset={true}
            initialSystemMenuOpen={true}
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain('data-testid="quiet-top-ribbon"');
    expect(html).toContain('data-testid="ribbon-context-label"');
    expect(html).toContain("Supercap_CV_50mVs.mpr");
    expect(html).toContain('data-testid="ribbon-import-btn"');
    expect(html).toContain('data-testid="ribbon-export-btn"');
    expect(html).toContain('data-testid="ribbon-system-menu-btn"');
    expect(html).toContain('data-testid="ribbon-system-update-dot"');
    expect(html).toContain('data-testid="ribbon-system-menu"');
    expect(html).toContain('data-testid="ribbon-open-project-btn"');
    expect(html).toContain('data-testid="ribbon-save-project-btn"');
    expect(html).toContain('data-testid="ribbon-batch-export-btn"');
    expect(html).toContain("v1.9.0");
  });

  it("renders zero-file WelcomeEmptyState hiding empty Inspector & shows floating bottom LOG pill", () => {
    const appHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <App />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(appHtml).toContain('data-testid="welcome-empty-state"');
    expect(appHtml).toContain('data-testid="welcome-card-import"');
    expect(appHtml).toContain('data-testid="welcome-card-live"');
    expect(appHtml).toContain('data-testid="welcome-load-demo-btn"');
    expect(appHtml).toContain('data-testid="welcome-open-project-btn"');
    // Empty right inspector & plot deck toolbar must NOT render on zero-file state
    expect(appHtml).not.toContain('data-testid="right-workspace-panel"');
    expect(appHtml).not.toContain('data-testid="plot-deck-toolbar"');
    // Bottom LOG console is completely collapsed into floating pill
    expect(appHtml).not.toContain('data-testid="log-console-drawer"');
    expect(appHtml).toContain('data-testid="bottom-log-pill"');

    const welcomeEn = renderToStaticMarkup(
      <I18nProvider initialLocale="en-US">
        <ThemeProvider>
          <WelcomeEmptyState
            onImportFiles={vi.fn()}
            onEnterLiveWorkbench={vi.fn()}
            onLoadDemo={vi.fn()}
            onOpenProject={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(welcomeEn).toContain("Open or drop files");
  });

  it("renders single-line PlotDeck toolbar with inline g/cm² toggle & StyleExportPanel", () => {
    const deckHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <PlotDeck
            analysisTab="gcd"
            activeSubTab="raw"
            onChangeSubTab={vi.fn()}
            activeDataset={null}
            gcdNormBasis="mass"
            onChangeGcdNormBasis={vi.fn()}
            results={EMPTY_RESULTS}
            bodeSpectrum={null}
            traces={[]}
            xCol="time_s"
            yCol="e_we_v"
            onChangeAxes={vi.fn()}
            displayUnits={DEFAULT_DISPLAY_UNITS}
            onChangeDisplayUnits={vi.fn()}
            renderMeta={{ original: 0, rendered: 0, strategy: "" }}
            peakGroup="A"
            onChangePeakGroup={vi.fn()}
            onClearPeaks={vi.fn()}
            onDeletePeak={vi.fn()}
            onPickPoint={vi.fn()}
            onPickLine={vi.fn()}
            onPickBox={vi.fn()}
            onOpenExport={vi.fn()}
            onExportWysiwyg={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(deckHtml).toContain('data-testid="plot-deck-toolbar"');
    expect(deckHtml).toContain('data-testid="deck-gcd-unit-toggle"');

    const styleHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <StyleExportPanel
            displayUnits={DEFAULT_DISPLAY_UNITS}
            onChangeDisplayUnits={vi.fn()}
            hasActiveDataset={true}
            selectedCount={2}
            onOpenThemeStudio={vi.fn()}
            onOpenExport={vi.fn()}
            onOpenWizard={vi.fn()}
            onExportWysiwyg={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(styleHtml).toContain('data-testid="style-export-panel"');
    expect(styleHtml).toContain("(2)");
  });

  it("renders LiveWorkbench 3-step sticky footer, 4 tabs, dynamic 4 vs 5 meters, floating completion pill & settings open-source footer", () => {
    const completedEvent: ExperimentCompletedEvent = {
      channel_id: 1,
      channel_label: "C01",
      technique: "OCV",
      completed_at_iso8601: "2026-12-30T10:00:00Z",
      total_elapsed_s: 30,
      total_points: 60,
      final_file_path: "C:\\EC-Lab\\Data\\0001_C01.mpr",
      dataset_id: "ds-1",
      stopped_manually: false,
    };

    // OCV -> 4 meters (no Q/Cycle)
    const ocvHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={makeRunningHal("OCV")}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={completedEvent}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
            probeOverride={MOCK_PROBE}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(ocvHtml).toContain('data-testid="workbench-mode-tabs"');
    expect(ocvHtml).toContain('data-testid="workbench-tab-quick"');
    expect(ocvHtml).toContain('data-testid="workbench-tab-all"');
    expect(ocvHtml).toContain('data-testid="workbench-tab-sequence"');
    expect(ocvHtml).toContain('data-testid="workbench-tab-custom-mps"');
    expect(ocvHtml).toContain('data-testid="workbench-common-techniques"');
    expect(ocvHtml).toContain('data-testid="workbench-sticky-footer"');
    expect(ocvHtml).not.toContain('data-testid="workbench-meter-charge-cycle"');
    expect(ocvHtml).toContain('data-testid="workbench-completion-banner"');
    expect(ocvHtml).toContain('data-testid="workbench-completion-analyze-btn"');

    // GCD -> dynamic 5th Q/Cycle meter appears!
    const gcdHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={makeRunningHal("GCD")}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={null}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
            probeOverride={MOCK_PROBE}
            initialControlTab="custom_mps"
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(gcdHtml).toContain('data-testid="workbench-meter-charge-cycle"');
    expect(gcdHtml).toContain('data-testid="workbench-custom-mps-btn"');

    // Open-source notice lives inside InstrumentSettingsDrawer footer
    const drawerHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <InstrumentSettingsDrawer
            open={true}
            onClose={vi.fn()}
            probe={MOCK_PROBE}
            probing={false}
            onForceReprobe={vi.fn()}
            onProbeUpdated={vi.fn()}
            eclabPath=""
            onChangeEclabPath={vi.fn()}
            eclibDllPath=""
            onChangeEclibDllPath={vi.fn()}
            autolabSdkPath=""
            onChangeAutolabSdkPath={vi.fn()}
            autolabHwSetupPath=""
            onChangeAutolabHwSetupPath={vi.fn()}
            autolabNoxPath=""
            onChangeAutolabNoxPath={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(drawerHtml).toContain('data-testid="settings-open-source-footer"');
    expect(drawerHtml).toContain("零夾帶任何原廠專有 DLL");

    // Ensure disconnected state stays calm
    const idleHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="en-US">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={INITIAL_HAL_STATUS}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={null}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
            probeOverride={MOCK_PROBE}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(idleHtml).toContain('data-testid="workbench-sticky-footer"');
  });

  it("applies all 4 theme mode tokens cleanly", () => {
    for (const [mode, tokens] of Object.entries(THEME_PRESETS) as [
      "pure-black" | "pure-white" | "hybrid",
      (typeof THEME_PRESETS)["pure-black"]
    ][]) {
      applyThemeTokensToDocument(mode, tokens, document);
      expect(document.documentElement.getAttribute("data-theme")).toBe(mode);
      expect(document.documentElement.style.getPropertyValue("--ec-bg")).toBe(tokens.bg);
      expect(document.documentElement.style.getPropertyValue("--ec-border")).toBe(tokens.border);
    }
  });
});
