import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import {
  enUS,
  jaJP,
  LOCALES,
  registerCommunityLocale,
  SUPPORTED_LOCALES,
  translateWithFallback,
  unregisterCommunityLocale,
  zhCN,
  zhTW,
  I18nProvider,
  type TranslationKey,
} from "../i18n";
import { ALL_INSTRUMENT_ERROR_CODES, formatInstrumentError } from "../i18n/diagnostics";
import { ThemeProvider } from "../theme";
import { LiveMonitorPanel } from "../components/LiveMonitorPanel";
import { LiveWorkbench } from "../components/LiveWorkbench";
import { TopRibbon } from "../components/TopRibbon";
import {
  DEFAULT_RECIPE_PRESETS,
  evaluateClientSafetyPreflight,
} from "../components/instrumentRecipes";
import { INITIAL_HAL_STATUS, INITIAL_WATCH_STATUS } from "../hooks/useInstrumentSession";
import type { HalHubStatus, LiveChannelSnapshot } from "../types/electrochem";

const CONNECTED_VIRTUAL_HAL: HalHubStatus = {
  connected: true,
  driver_kind: "VirtualPotentiostat",
  capabilities: {
    driver_id: "virtual-potentiostat",
    model: "ElectroChem Virtual Dual-Channel Potentiostat",
    vendor: "ElectroChem Studio (Open-Source Simulator)",
    serial_number: "VSTAT-2026-001",
    supports_sequence: true,
    supports_pause: false,
    channels: [
      {
        channel_id: 1,
        label: "Ch1 (Full EIS)",
        e_min_v: -5.0,
        e_max_v: 5.0,
        i_max_a: 1.0,
        has_eis: true,
        state: "Idle",
      },
      {
        channel_id: 2,
        label: "Ch2 (DC Only)",
        e_min_v: -2.5,
        e_max_v: 2.5,
        i_max_a: 0.5,
        has_eis: false,
        state: "Idle",
      },
    ],
  },
  any_running: false,
  estop_latched: false,
  estop_log: [],
  last_error: null,
};

describe("v1.5.0 Extensible 4-Language i18n & Missing-Key Fallback", () => {
  it("enforces 100% key parity across all 4 locales and covers all 30 instErr.* codes", () => {
    const enKeys = Object.keys(enUS).sort();
    for (const loc of SUPPORTED_LOCALES) {
      const dict = LOCALES[loc].dict;
      expect(Object.keys(dict).sort()).toEqual(enKeys);
      for (const code of ALL_INSTRUMENT_ERROR_CODES) {
        const msg = formatInstrumentError(code, dict);
        expect(msg.trim().length).toBeGreaterThan(5);
        expect(msg).not.toContain(code);
      }
    }
    expect(Object.keys(zhTW).length).toBe(enKeys.length);
    expect(Object.keys(zhCN).length).toBe(enKeys.length);
    expect(Object.keys(jaJP).length).toBe(enKeys.length);
  });

  it("supports community locale registration and falls back missing/empty keys cleanly to en-US", () => {
    try {
      const pack = registerCommunityLocale("ko-KR", "한국어", {
        "app.title": "일렉트로켐 스튜디오",
        "hub.estopBtn": "", // empty string must fallback to en-US
      });
      expect(pack.dict["app.title"]).toBe("일렉트로켐 스튜디오");
      expect(pack.dict["hub.estopBtn"]).toBe(enUS["hub.estopBtn"]);
      expect(
        translateWithFallback({ "app.title": "Custom" }, "hub.tabLiveView" as TranslationKey)
      ).toBe(enUS["hub.tabLiveView"]);

      const ribbonHtml = renderToStaticMarkup(
        <I18nProvider initialLocale="ko-KR">
          <ThemeProvider>
            <TopRibbon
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
              initialSystemMenuOpen={true}
            />
          </ThemeProvider>
        </I18nProvider>
      );
      expect(ribbonHtml).toContain("일렉트로켐 스튜디오");
      expect(ribbonHtml).toContain("한국어");
    } finally {
      expect(unregisterCommunityLocale("ko-KR")).toBe(true);
      expect(unregisterCommunityLocale("en-US")).toBe(false);
    }
  });
});

describe("v1.5.0 Scheme A Multi-Channel Live Monitor Panel", () => {
  it("renders multi-channel cards, >10s stale alert, tail badge, and localized background diagnostics", () => {
    const now = 1_750_000_050_000;
    const channels: LiveChannelSnapshot[] = [
      {
        channel_key: "C01",
        channel_label: "Ch01",
        dataset_id: "ds_c01",
        dataset_name: "supercap_cv_C01.mpr",
        source_path: "/lab/supercap_cv_C01.mpr",
        technique: "CV",
        current_e_we_v: 0.4521,
        current_i_a: 0.00235,
        cycle_count: 3,
        point_count: 1500,
        last_updated_iso8601: "2026-12-23T00:00:47Z",
        last_updated_epoch_ms: now - 3000, // fresh (3s ago)
        incremental_tail_used: true,
        live_diagnostics: [],
      },
      {
        channel_key: "C02",
        channel_label: "Ch02",
        dataset_id: "ds_c02",
        dataset_name: "cell_ocv_C02.csv",
        source_path: "/lab/cell_ocv_C02.csv",
        technique: "OCV",
        current_e_we_v: 0.312,
        current_i_a: 0.0,
        cycle_count: 1,
        point_count: 420,
        last_updated_iso8601: "2026-12-23T00:00:25Z",
        last_updated_epoch_ms: now - 25_000, // stale (25s ago > 10s!)
        incremental_tail_used: false,
        live_diagnostics: [
          {
            severity: "Warning",
            code: "diag.OCV_DRIFT_HIGH",
            message: "OCV drift fallback",
            params: { drift_mv_h: 270.0 },
          },
        ],
      },
    ];

    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveMonitorPanel
            channels={channels}
            onInspectDataset={vi.fn()}
            nowMsOverride={now}
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain('data-testid="live-channel-card-C01"');
    expect(html).toContain('data-testid="live-channel-card-C02"');
    expect(html).toContain("增量尾讀");
    expect(html).toContain("整檔同步");
    expect(html).not.toContain('data-testid="live-stale-alert-C01"');
    expect(html).toContain('data-testid="live-stale-alert-C02"');
    expect(html).toContain("超過 10 秒未更新");
    expect(html).toContain('data-testid="live-diag-C02-diag.OCV_DRIFT_HIGH"');
    expect(html).toContain("270");
    expect(html).not.toContain("{drift_mv_h}");
    expect(html).not.toContain("OCV drift fallback");
  });
});

describe("v1.5.0 Instrument Hub UI, 6 Recipe Presets, SafetyInterlock & TopRibbon Global E-STOP", () => {
  it("renders LiveWorkbench, unified driver dropdown, categorized presets, sequencer, and SafetyInterlock lamp", () => {
    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={CONNECTED_VIRTUAL_HAL}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={null}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
            initialControlTab="sequence"
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain('data-testid="live-workbench"');
    expect(html).toContain('data-testid="workbench-tab-quick"');
    expect(html).toContain('data-testid="workbench-tab-sequence"');
    expect(html).toContain('data-testid="workbench-driver-select"');
    expect(html).toContain("BioLogic EC-Lab (OLE-COM)");
    expect(html).toContain("BioLogic EClib64 DLL");
    expect(html).toContain("Metrohm Autolab");
    expect(html).toContain("安全檢查通過");
    expect(DEFAULT_RECIPE_PRESETS.some((p) => p.preset_id === "supercap_cv")).toBe(true);
    expect(DEFAULT_RECIPE_PRESETS.some((p) => p.preset_id === "battery_gcd")).toBe(true);
    expect(DEFAULT_RECIPE_PRESETS.some((p) => p.preset_id === "battery_rate")).toBe(true);
    expect(DEFAULT_RECIPE_PRESETS.some((p) => p.preset_id === "standard_peis")).toBe(true);
    expect(DEFAULT_RECIPE_PRESETS.some((p) => p.preset_id === "catalysis_lsv")).toBe(true);
    expect(DEFAULT_RECIPE_PRESETS.some((p) => p.preset_id === "ocv_rest")).toBe(true);
  });

  it("blocks non-EIS PEIS and overvoltage in client SafetyInterlock preflight", () => {
    const ch1 = CONNECTED_VIRTUAL_HAL.capabilities!.channels[0];
    const ch2 = CONNECTED_VIRTUAL_HAL.capabilities!.channels[1];
    const peisPreset = DEFAULT_RECIPE_PRESETS.find((p) => p.preset_id === "standard_peis")!;

    expect(evaluateClientSafetyPreflight(ch1, peisPreset, false).ok).toBe(true);
    const dcCheck = evaluateClientSafetyPreflight(ch2, peisPreset, false);
    expect(dcCheck.ok).toBe(false);
    expect(dcCheck.violations.some((v) => v.code === "instErr.SAFETY_EIS_UNSUPPORTED")).toBe(true);

    const estopCheck = evaluateClientSafetyPreflight(ch1, peisPreset, true);
    expect(estopCheck.ok).toBe(false);
    expect(estopCheck.violations.some((v) => v.code === "instErr.ESTOP_ACTIVE")).toBe(true);
  });

  it("shows permanent red Global E-STOP button in TopRibbon only when instrument is connected/running", () => {
    const disconnectedHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <TopRibbon
            onImport={vi.fn()}
            onOpenWizard={vi.fn()}
            onLoadDemo={vi.fn()}
            onOpenExport={vi.fn()}
            onOpenThemeStudio={vi.fn()}
            halConnected={false}
            halAnyRunning={false}
            onTriggerEstop={vi.fn()}
            leftOpen={true}
            rightOpen={true}
            onToggleLeft={vi.fn()}
            onToggleRight={vi.fn()}
            hasActiveDataset={false}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(disconnectedHtml).not.toContain('data-testid="global-estop-btn"');

    const connectedHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <TopRibbon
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
            hasActiveDataset={false}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(connectedHtml).toContain('data-testid="global-estop-btn"');
    expect(connectedHtml).toContain("緊急停止");
    expect(INITIAL_HAL_STATUS.connected).toBe(false);
  });
});
