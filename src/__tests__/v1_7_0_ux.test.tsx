import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { enUS, I18nProvider, LOCALES, SUPPORTED_LOCALES } from "../i18n";
import { ALL_INSTRUMENT_ERROR_CODES, formatInstrumentError } from "../i18n/diagnostics";
import { ThemeProvider } from "../theme";
import { TopRibbon } from "../components/TopRibbon";
import { LiveWorkbench } from "../components/LiveWorkbench";
import { InstrumentSettingsDrawer } from "../components/InstrumentSettingsDrawer";
import { INITIAL_HAL_STATUS, INITIAL_WATCH_STATUS } from "../hooks/useInstrumentSession";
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
    detected_eclab_exe: "C:\\Program Files (x86)\\BioLogic\\EC-Lab\\EClab.exe",
    olecom_registered_64bit: false,
    olecom_registered_32bit: true,
    olecom_registered: true,
    olecom_clsid: "{12345678-1234-1234-1234-1234567890AB}",
    olecom_registered_server_path: "C:\\Program Files (x86)\\BioLogic\\EC-Lab\\EClab.exe",
    eclab_process_running: true,
    olecom_preflight_detail: null,
    eclib_supported_platform: true,
    eclib_available: false,
    detected_eclib_dll: null,
    default_data_dir: "C:\\Users\\lab\\Documents\\EC-Lab\\Data\\261229",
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

const SP50E_RUNNING_HAL: HalHubStatus = {
  ...INITIAL_HAL_STATUS,
  connected: true,
  driver_kind: "BioLogicOleCom",
  any_running: true,
  capabilities: {
    driver_id: "biologic-olecom",
    model: "SP-50e",
    vendor: "BioLogic",
    serial_number: "78020",
    supports_sequence: true,
    supports_pause: false,
    channels: [
      {
        channel_id: 1,
        label: "C01",
        e_min_v: -10,
        e_max_v: 10,
        i_max_a: 0.8,
        has_eis: false,
        state: "Running",
        active_dataset_id: "ds-1",
        points_streamed: 128,
        progress_pct: 50,
        channel_serial: "78020",
        is_online: true,
        active_technique: "OCV",
        active_file_path: "C:\\Users\\lab\\Documents\\EC-Lab\\Data\\261229\\0003_DUSB-4412_C01.mpr",
        current_e_we_v: 0.2456,
        current_i_a: 0.0012,
        current_q_mah: 0.042,
        elapsed_s: 65,
        current_cycle: 1,
        telemetry_source: "com+file",
      },
    ],
  },
};

function renderHtml(ui: React.ReactElement, locale: "zh-TW" | "zh-CN" | "ja-JP" | "en-US" = "zh-TW") {
  return renderToStaticMarkup(
    <I18nProvider initialLocale={locale}>
      <ThemeProvider>{ui}</ThemeProvider>
    </I18nProvider>
  );
}

describe("ElectroChem Studio v1.7.0 Live Workbench & i18n parity", () => {
  it("keeps 100% key parity across all 4 locales including v1.7.0 workbench & completion keys", () => {
    const enKeys = Object.keys(enUS).sort();
    for (const loc of SUPPORTED_LOCALES) {
      const dict = LOCALES[loc].dict;
      expect(Object.keys(dict).sort()).toEqual(enKeys);
      for (const code of ALL_INSTRUMENT_ERROR_CODES) {
        const msg = formatInstrumentError(code, dict);
        expect(msg.trim().length).toBeGreaterThan(4);
        expect(msg).not.toContain(code);
      }
    }
    expect(enKeys).toContain("hub.stateCompleted");
    expect(enKeys).toContain("instErr.EXPLORER_UNSUPPORTED_IOS");
    expect(enKeys).toContain("workbench.modeLive");
    expect(enKeys).toContain("workbench.completedBannerTitle");
  });

  it("renders dual-mode workspace switcher in TopRibbon with live and completed indicators", () => {
    const liveHtml = renderHtml(
      <TopRibbon
        workspaceView="analysis"
        onChangeWorkspaceView={vi.fn()}
        liveInstrumentActive={true}
        liveCompletedBadge={false}
        onImport={vi.fn()}
        onOpenWizard={vi.fn()}
        onLoadDemo={vi.fn()}
        onOpenExport={vi.fn()}
        onOpenThemeStudio={vi.fn()}
        leftOpen={true}
        rightOpen={true}
        onToggleLeft={vi.fn()}
        onToggleRight={vi.fn()}
        hasActiveDataset={false}
      />
    );
    expect(liveHtml).toContain('data-testid="workspace-mode-switcher"');
    expect(liveHtml).toContain('data-testid="workspace-tab-analysis"');
    expect(liveHtml).toContain('data-testid="workspace-tab-live"');
    expect(liveHtml).toContain('data-testid="workspace-live-dot"');

    const completedHtml = renderHtml(
      <TopRibbon
        workspaceView="analysis"
        onChangeWorkspaceView={vi.fn()}
        liveInstrumentActive={false}
        liveCompletedBadge={true}
        onImport={vi.fn()}
        onOpenWizard={vi.fn()}
        onLoadDemo={vi.fn()}
        onOpenExport={vi.fn()}
        onOpenThemeStudio={vi.fn()}
        leftOpen={true}
        rightOpen={true}
        onToggleLeft={vi.fn()}
        onToggleRight={vi.fn()}
        hasActiveDataset={false}
      />
    );
    expect(completedHtml).toContain('data-testid="workspace-completed-dot"');
  });

  it("renders 3-zone LiveWorkbench with SP-50e card, 5 digital meters, real .mpr filename, and completion banner CTA in all 4 locales", () => {
    const completedEvent: ExperimentCompletedEvent = {
      channel_id: 1,
      channel_label: "C01",
      technique: "OCV",
      completed_at_iso8601: "2026-12-29T09:00:00Z",
      total_elapsed_s: 120,
      total_points: 240,
      final_file_path: "C:\\Users\\lab\\Documents\\EC-Lab\\Data\\261229\\0003_DUSB-4412_C01.mpr",
      dataset_id: "ds-1",
      stopped_manually: false,
    };

    for (const loc of SUPPORTED_LOCALES) {
      const html = renderHtml(
        <LiveWorkbench
          datasets={[]}
          watchStatus={INITIAL_WATCH_STATUS}
          onWatchStatusChange={vi.fn()}
          halStatus={SP50E_RUNNING_HAL}
          onHalStatusChange={vi.fn()}
          telemetryByChannel={{}}
          lastCompletedEvent={completedEvent}
          onDismissCompletedEvent={vi.fn()}
          lastLiveDataset={null}
          autoFollowLive={true}
          onToggleAutoFollow={vi.fn()}
          onTriggerEstop={vi.fn()}
          onGoToAnalysis={vi.fn()}
          probeOverride={MOCK_PROBE}
        />,
        loc
      );
      expect(html).toContain('data-testid="live-workbench"');
      expect(html).toContain('data-testid="workbench-connected-badge"');
      expect(html).toContain("SP-50e");
      expect(html).toContain('data-testid="workbench-channel-card-1"');
      expect(html).toContain("78020");
      expect(html).toContain("0003_DUSB-4412_C01.mpr");
      expect(html).toContain('data-testid="workbench-digital-meters"');
      expect(html).toContain("0.2456");
      expect(html).toContain("1.200");
      expect(html).toContain('data-testid="workbench-completion-banner"');
      expect(html).toContain('data-testid="workbench-completion-analyze-btn"');
    }
  });

  it("hides direct control clutter in watch-only mode and renders settings drawer pre-flight pills", () => {
    const watchHtml = renderHtml(
      <LiveWorkbench
        datasets={[]}
        watchStatus={INITIAL_WATCH_STATUS}
        onWatchStatusChange={vi.fn()}
        halStatus={INITIAL_HAL_STATUS}
        onHalStatusChange={vi.fn()}
        telemetryByChannel={{}}
        lastCompletedEvent={null}
        onDismissCompletedEvent={vi.fn()}
        lastLiveDataset={null}
        autoFollowLive={true}
        onToggleAutoFollow={vi.fn()}
        onTriggerEstop={vi.fn()}
        onGoToAnalysis={vi.fn()}
        probeOverride={MOCK_PROBE}
        initialDriver="watch"
      />
    );
    expect(watchHtml).toContain('data-testid="workbench-watch-only-panel"');
    expect(watchHtml).not.toContain('data-testid="workbench-start-btn"');
    expect(watchHtml).not.toContain('data-testid="instrument-settings-drawer"');

    const drawerHtml = renderHtml(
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
    );
    expect(drawerHtml).toContain('data-testid="instrument-settings-drawer"');
    expect(drawerHtml).toContain('data-testid="preflight-pill-registered"');
    expect(drawerHtml).toContain('data-testid="preflight-pill-process"');
    expect(drawerHtml).toContain('data-testid="settings-enable-olecom-btn"');
    expect(drawerHtml).toContain('data-testid="settings-force-reprobe-btn"');
  });
});
