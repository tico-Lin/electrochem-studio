import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { enUS, I18nProvider, LOCALES, SUPPORTED_LOCALES, zhTW } from "../i18n";
import { ThemeProvider } from "../theme";
import { TopRibbon } from "../components/TopRibbon";
import { LiveWorkbench } from "../components/LiveWorkbench";
import {
  COMMON_QUICK_TECHNIQUES,
  DEFAULT_RECIPE_PRESETS,
  evaluateClientSafetyPreflight,
  formatStepChainLabel,
  presetTitleKey,
} from "../components/instrumentRecipes";
import { INITIAL_WATCH_STATUS } from "../hooks/useInstrumentSession";
import type { HalEnvironmentProbe, HalHubStatus } from "../types/electrochem";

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

function makeSp50eHal(hasEis: boolean): HalHubStatus {
  return {
    connected: true,
    driver_kind: "BioLogicOleCom",
    capabilities: {
      driver_id: "biologic_olecom",
      model: "SP-50e (EC-Lab OLE-COM)",
      vendor: "BioLogic",
      serial_number: "78020",
      supports_sequence: true,
      supports_pause: true,
      channels: [
        {
          channel_id: 1,
          label: "C01 (SP-50e)",
          e_min_v: -10,
          e_max_v: 10,
          i_max_a: 1,
          has_eis: hasEis,
          state: "Idle",
          points_streamed: 0,
          progress_pct: 0,
          channel_serial: "78020",
          is_online: true,
        },
      ],
    },
    any_running: false,
    estop_latched: false,
    estop_log: [],
    last_error: null,
  };
}

describe("v1.9.1 SP-50e EIS Detection, Naming, Independent Sidebars & Plain Wording", () => {
  it("exposes 6 localized common technique buttons and localized multi-step template labels", () => {
    expect(COMMON_QUICK_TECHNIQUES.map((t) => t.technique)).toEqual([
      "OCV",
      "CV",
      "GCD",
      "PEIS",
      "LSV",
      "MODULO_BAT",
    ]);

    for (const preset of DEFAULT_RECIPE_PRESETS) {
      const key = presetTitleKey(preset.preset_id);
      expect(key).not.toBeNull();
      const chain = formatStepChainLabel(preset.steps);
      expect(chain.length).toBeGreaterThan(0);
      for (const loc of SUPPORTED_LOCALES) {
        const title = (LOCALES[loc].dict as Record<string, string>)[key!];
        expect(title).toBeTruthy();
        expect(title).not.toMatch(/^OCV\s*·/);
      }
    }

    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={makeSp50eHal(true)}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={null}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
            probeOverride={MOCK_PROBE}
            initialDriver="BioLogicOleCom"
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain("OCV 開路電位");
    expect(html).toContain("CV 循環伏安");
    expect(html).toContain("GCD 恆流充放電");
    expect(html).toContain("PEIS 交流阻抗");
    expect(html).toContain("LSV 線性掃描");
    expect(html).toContain("Modulo Bat 循環");
    expect(html).not.toContain("OCV · Supercapacitor");
    expect(html).not.toContain("OCV · Battery");
  });

  it("allows EIS override via client preflight without bypassing E-STOP", () => {
    const ch = makeSp50eHal(false).capabilities!.channels[0];
    const peisPreset = DEFAULT_RECIPE_PRESETS.find((p) => p.preset_id === "standard_peis")!;
    const blocked = evaluateClientSafetyPreflight(ch, peisPreset, false);
    expect(blocked.ok).toBe(false);
    expect(blocked.violations.some((v) => v.code === "instErr.SAFETY_EIS_UNSUPPORTED")).toBe(true);

    const overridden = evaluateClientSafetyPreflight(ch, peisPreset, false, {
      allowEisOverride: true,
    });
    expect(overridden.ok).toBe(true);

    const estopBlocked = evaluateClientSafetyPreflight(ch, peisPreset, true, {
      allowEisOverride: true,
    });
    expect(estopBlocked.ok).toBe(false);
    expect(estopBlocked.violations.some((v) => v.code === "instErr.ESTOP_ACTIVE")).toBe(true);
  });

  it("keeps TopRibbon left/right toggles scoped per tab and eliminates duplicate E-STOP in Live mode", () => {
    const liveHeader = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <TopRibbon
            workspaceView="live"
            onChangeWorkspaceView={vi.fn()}
            onImport={vi.fn()}
            onOpenWizard={vi.fn()}
            onLoadDemo={vi.fn()}
            onOpenExport={vi.fn()}
            onOpenThemeStudio={vi.fn()}
            halConnected={true}
            halAnyRunning={true}
            onTriggerEstop={vi.fn()}
            leftOpen={true}
            rightOpen={true}
            onToggleLeft={vi.fn()}
            onToggleRight={vi.fn()}
            hasActiveDataset={true}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(liveHeader).toContain('data-testid="ribbon-toggle-left-btn"');
    expect(liveHeader).not.toContain('data-testid="ribbon-toggle-right-btn"');
    // LiveWorkbench owns the single E-STOP button on the Live tab
    expect(liveHeader).not.toContain('data-testid="global-estop-btn"');

    const analysisHeader = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <TopRibbon
            workspaceView="analysis"
            onChangeWorkspaceView={vi.fn()}
            onImport={vi.fn()}
            onOpenWizard={vi.fn()}
            onLoadDemo={vi.fn()}
            onOpenExport={vi.fn()}
            onOpenThemeStudio={vi.fn()}
            halConnected={true}
            halAnyRunning={true}
            onTriggerEstop={vi.fn()}
            leftOpen={false}
            rightOpen={true}
            onToggleLeft={vi.fn()}
            onToggleRight={vi.fn()}
            hasActiveDataset={true}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(analysisHeader).toContain('data-testid="ribbon-toggle-left-btn"');
    expect(analysisHeader).toContain('data-testid="ribbon-toggle-right-btn"');
    expect(analysisHeader).toContain('data-testid="global-estop-btn"');
  });

  it("uses plain, professional Taiwan lab terminology across locales with 100% key parity", () => {
    const enKeys = Object.keys(enUS).sort();
    for (const loc of SUPPORTED_LOCALES) {
      expect(Object.keys(LOCALES[loc].dict).sort()).toEqual(enKeys);
    }
    expect(zhTW["workbench.modeLive"]).toBe("儀器控制");
    expect(zhTW["workbench.modeAnalysis"]).toBe("數據分析");
    expect(zhTW["ribbon.wizard"]).toBe("匯入設定");
    expect(zhTW["ribbon.demo"]).toBe("載入範例");
    expect(zhTW["ribbon.export"]).toBe("匯出");
    expect(zhTW["theme.custom"]).toBe("主題設定");
    expect(zhTW["workbench.recipePresets"]).toBe("實驗範本");
    expect(zhTW["workbench.focusModeEnter"]).toBe("隱藏側欄");
    expect(zhTW["workbench.allowEisOverride"]).toBe("仍交由 EC-Lab 驗證執行");
  });
});
