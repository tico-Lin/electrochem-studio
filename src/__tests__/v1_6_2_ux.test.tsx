import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { enUS, I18nProvider, LOCALES, SUPPORTED_LOCALES } from "../i18n";
import { ALL_INSTRUMENT_ERROR_CODES, formatInstrumentError } from "../i18n/diagnostics";
import { ThemeProvider } from "../theme";
import { LiveWorkbench } from "../components/LiveWorkbench";
import { InstrumentSettingsDrawer } from "../components/InstrumentSettingsDrawer";
import {
  INITIAL_HAL_STATUS,
  INITIAL_WATCH_STATUS,
} from "../hooks/useInstrumentSession";
import type { HalEnvironmentProbe, HalHubStatus } from "../types/electrochem";

const WIN_UNREGISTERED_PROBE: HalEnvironmentProbe = {
  biologic: {
    platform: "windows",
    olecom_supported_platform: true,
    olecom_available: true,
    detected_eclab_exe: "C:\\Program Files (x86)\\EC-Lab\\EClab.exe",
    olecom_registered_64bit: false,
    olecom_registered_32bit: false,
    olecom_registered: false,
    olecom_clsid: null,
    olecom_registered_server_path: null,
    eclab_process_running: true,
    olecom_preflight_detail: "64bit=false;32bit=false;running=true",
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

describe("v1.6.2 BioLogic OLE-COM Pre-flight, UAC Wizard & Offline Demo Distinction", () => {
  it("keeps 100% 4-locale key parity including all new v1.6.2 OLE-COM instErr.* codes", () => {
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
  });

  it("renders Pre-flight pills, UAC registration wizard, and /unregserver button in all 4 locales without hardcoded English pills", () => {
    for (const loc of SUPPORTED_LOCALES) {
      const html = renderToStaticMarkup(
        <I18nProvider initialLocale={loc}>
          <ThemeProvider>
            <InstrumentSettingsDrawer
              open={true}
              onClose={vi.fn()}
              probe={WIN_UNREGISTERED_PROBE}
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
      expect(html).toContain('data-testid="instrument-settings-drawer"');
      expect(html).toContain('data-testid="preflight-pill-registered"');
      expect(html).toContain('data-testid="preflight-pill-process"');
      expect(html).toContain('data-testid="settings-enable-olecom-btn"');
      expect(html).toContain('data-testid="settings-disable-olecom-btn"');
      expect(html).not.toContain("EC-Lab Not Found");
      expect(html).not.toContain("EC-Lab OK");
    }
  });

  it("clearly distinguishes Offline Demo Simulator from EC-Lab potentiostats", () => {
    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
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
            initialDriver="VirtualPotentiostat"
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(html).toContain('data-testid="workbench-demo-banner"');
    expect(html).toContain("離線演示模擬器");
  });

  it("renders single-channel SP-50e accurately as exactly 1 channel card and displays Paused badge", () => {
    const sp50eHal: HalHubStatus = {
      connected: true,
      driver_kind: "BioLogicOleCom",
      capabilities: {
        driver_id: "biologic_olecom",
        model: "SP-50e (EC-Lab OLE-COM)",
        vendor: "BioLogic",
        serial_number: "4201",
        supports_sequence: true,
        supports_pause: false,
        channels: [
          {
            channel_id: 1,
            label: "C01 (SP-50e)",
            e_min_v: -10,
            e_max_v: 10,
            i_max_a: 1,
            has_eis: true,
            state: "Paused",
            device_index: 0,
            hardware_channel_index: 0,
            device_model: "SP-50e",
            device_serial: "4201",
            channel_serial: "9001",
            is_online: true,
          },
        ],
      },
      any_running: true,
      estop_latched: false,
      estop_log: [],
      last_error: null,
    };

    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={sp50eHal}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={null}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
            initialDriver="BioLogicOleCom"
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain('data-testid="workbench-channel-card-1"');
    expect(html).not.toContain('data-testid="workbench-channel-card-2"');
    expect(html).toContain("已暫停");
    expect(html).toContain("9001");
  });
});
