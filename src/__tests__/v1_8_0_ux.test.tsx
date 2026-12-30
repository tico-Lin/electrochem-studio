import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { enUS, I18nProvider, LOCALES, SUPPORTED_LOCALES } from "../i18n";
import { ALL_INSTRUMENT_ERROR_CODES, formatInstrumentError } from "../i18n/diagnostics";
import { ThemeProvider } from "../theme";
import { LiveWorkbench } from "../components/LiveWorkbench";
import { UpdaterModal } from "../components/UpdaterModal";
import {
  DEFAULT_RECIPE_PRESETS,
  evaluateClientSafetyPreflight,
  RECIPE_CATEGORIES,
  STEP_TECHNIQUES,
} from "../components/instrumentRecipes";
import {
  clearLiveTelemetry,
  getTelemetryStoreSnapshot,
  pushTelemetryBatch,
} from "../hooks/useLiveTelemetryStore";
import { INITIAL_WATCH_STATUS } from "../hooks/useInstrumentSession";
import type {
  ChannelTelemetrySnapshot,
  HalHubStatus,
  UpdateCheckResult,
} from "../types/electrochem";

const RUNNING_HAL: HalHubStatus = {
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
        has_eis: false,
        state: "Running",
        current_step_index: 0,
        progress_pct: 42.5,
        elapsed_s: 15,
        points_streamed: 120,
        active_technique: "OCV",
        is_online: true,
      },
    ],
  },
  any_running: true,
  estop_latched: false,
  estop_log: [],
  last_error: null,
};

describe("v1.8.0 i18n parity, 18-technique ecosystem, Focus Mode, Telemetry Store & Seamless Updater", () => {
  it("maintains 100% 4-locale key parity and translates all instErr.* codes", () => {
    const enKeys = Object.keys(enUS).sort();
    for (const loc of SUPPORTED_LOCALES) {
      const dict = LOCALES[loc].dict;
      expect(Object.keys(dict).sort()).toEqual(enKeys);
      for (const code of ALL_INSTRUMENT_ERROR_CODES) {
        const msg = formatInstrumentError(code, dict);
        expect(msg.trim().length).toBeGreaterThan(4);
        expect(msg).not.toContain(code);
      }
      expect(dict["updater.applySeamless"].length).toBeGreaterThan(2);
      expect(dict["workbench.customMpsBtn"].length).toBeGreaterThan(2);
      expect(dict["workbench.focusModeEnter"].length).toBeGreaterThan(2);
      expect(dict["workbench.advancedHardwareParams"].length).toBeGreaterThan(2);
      expect(dict["instErr.MPS_TEMPLATE_INVALID"].length).toBeGreaterThan(4);
      expect(dict["instErr.INVALID_STEP_PARAM"].length).toBeGreaterThan(4);
    }
  });

  it("exposes 13 categorized presets, 18 technique types, and strict v1.8.0 safety preflight", () => {
    expect(DEFAULT_RECIPE_PRESETS).toHaveLength(13);
    expect(STEP_TECHNIQUES).toHaveLength(18);
    expect(RECIPE_CATEGORIES).toEqual(["all", "basic", "storage", "impedance", "catalysis"]);
    const cats = new Set(DEFAULT_RECIPE_PRESETS.map((p) => p.category));
    expect(cats.has("basic")).toBe(true);
    expect(cats.has("storage")).toBe(true);
    expect(cats.has("impedance")).toBe(true);
    expect(cats.has("catalysis")).toBe(true);

    const dcChannel = {
      ...RUNNING_HAL.capabilities!.channels[0],
      state: "Idle" as const,
      has_eis: false,
    };

    // ZIR requires EIS
    const zirCheck = evaluateClientSafetyPreflight(
      dcChannel,
      {
        schema_version: "1.8.0",
        name: "ZIR check",
        description: "",
        steps: [
          {
            technique: "ZIR",
            dc_potential_v: 0,
            amplitude_mv: 10,
            freq_hz: 100000,
          },
        ],
        created_at_iso8601: "",
      },
      false
    );
    expect(zirCheck.ok).toBe(false);
    expect(zirCheck.violations.some((v) => v.code === "instErr.SAFETY_EIS_UNSUPPORTED")).toBe(true);

    // Advanced safety limit clamp
    const clampedCv = evaluateClientSafetyPreflight(
      dcChannel,
      {
        schema_version: "1.8.0",
        name: "Clamped CV",
        description: "",
        steps: [
          {
            technique: "CV",
            e_start_v: 0,
            e_vertex1_v: 2.0,
            e_vertex2_v: 0,
            e_end_v: 0,
            scan_rate_v_s: 0.05,
            cycles: 1,
            advanced: { e_safety_max_v: 1.5 },
          },
        ],
        created_at_iso8601: "",
      },
      false
    );
    expect(clampedCv.ok).toBe(false);
    expect(clampedCv.violations.some((v) => v.code === "instErr.SAFETY_VOLTAGE_LIMIT")).toBe(true);

    // Invalid CUSTOM_MPS path
    const badMps = evaluateClientSafetyPreflight(
      dcChannel,
      {
        schema_version: "1.8.0",
        name: "Bad MPS",
        description: "",
        steps: [{ technique: "CUSTOM_MPS", template_path: "not_an_mps.txt" }],
        created_at_iso8601: "",
      },
      false
    );
    expect(badMps.ok).toBe(false);
    expect(badMps.violations.some((v) => v.code === "instErr.MPS_TEMPLATE_INVALID")).toBe(true);
  });

  it("renders Focus Mode toggle, Custom .mps button, category pills, and Live Progress Bar", () => {
    const allHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={RUNNING_HAL}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={null}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
            initialControlTab="all"
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(allHtml).toContain('data-testid="workbench-focus-toggle-btn"');
    expect(allHtml).toContain('data-testid="workbench-cat-all"');
    expect(allHtml).toContain('data-testid="workbench-cat-storage"');
    expect(allHtml).toContain('data-testid="workbench-cat-impedance"');
    expect(allHtml).toContain('data-testid="workbench-cat-catalysis"');
    expect(allHtml).toContain('data-testid="workbench-progress-bar"');
    expect(allHtml).toContain("42.5%");
    expect(allHtml).toContain('data-testid="step-advanced-toggle"');

    const mpsHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={RUNNING_HAL}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={null}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
            initialControlTab="custom_mps"
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(mpsHtml).toContain('data-testid="workbench-custom-mps-btn"');
  });

  it("renders UpdaterModal primary seamless update CTA and multi-stage progress bar", () => {
    const update: UpdateCheckResult = {
      current_version: "1.7.0",
      latest_version: "1.8.0",
      update_available: true,
      release_notes: "v1.8.0 release",
      pub_date: "2026-12-30",
      release_url: "https://github.com/tico-Lin/electrochem-studio/releases/tag/v1.8.0",
      asset_name: "ElectroChem.Studio_1.8.0_x64-setup.exe",
      asset_download_url: "https://example.com/setup.exe",
      asset_api_url: null,
      asset_sha256: null,
      sha256sums_url: "https://example.com/SHA256SUMS.txt",
      signature: null,
      has_in_place_signature: false,
      manifest_url: null,
      source: "github_api",
      error: null,
    };

    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <UpdaterModal
            open={true}
            onClose={vi.fn()}
            settings={{
              has_token: false,
              auto_check_on_startup: true,
              repo: "tico-Lin/electrochem-studio",
              current_version: "1.7.0",
            }}
            checkResult={update}
            checking={false}
            downloading={true}
            progress={{
              stage: "verifying",
              downloaded_bytes: 8000,
              total_bytes: 8000,
              percent: 100,
            }}
            savedPath={null}
            error={null}
            onCheckNow={vi.fn()}
            onSaveSettings={vi.fn()}
            onDownloadInstaller={vi.fn()}
            onInstallInPlace={vi.fn()}
            onApplySeamlessUpdate={vi.fn()}
            onOpenReleasePage={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain('data-testid="updater-apply-seamless-btn"');
    expect(html).toContain("立即更新並自動重啟");
    expect(html).toContain('data-testid="updater-progress-bar"');
    expect(html).toContain('data-testid="updater-progress-stage"');
    expect(html).toContain("SHA-256 校驗");
  });

  it("handles both single and array telemetry payloads in external telemetry store", () => {
    clearLiveTelemetry();
    const snap1: ChannelTelemetrySnapshot = {
      channel_id: 1,
      device_index: 0,
      hardware_channel_index: 0,
      state: "Running",
      active_technique: "OCV",
      active_file_path: null,
      active_dataset_id: null,
      e_we_v: 0.123,
      current_a: 0.001,
      charge_mah: 0,
      elapsed_s: 5,
      point_count: 10,
      cycle_number: 1,
      safety_flag: 0,
      telemetry_source: "com",
      timestamp_iso8601: "2026-12-30T00:00:00Z",
    };
    const snap2: ChannelTelemetrySnapshot = {
      ...snap1,
      channel_id: 2,
      e_we_v: 0.456,
    };

    pushTelemetryBatch(snap1);
    expect(getTelemetryStoreSnapshot()[1]?.e_we_v).toBe(0.123);

    pushTelemetryBatch([{ ...snap1, e_we_v: 0.789 }, snap2]);
    expect(getTelemetryStoreSnapshot()[1]?.e_we_v).toBe(0.789);
    expect(getTelemetryStoreSnapshot()[2]?.e_we_v).toBe(0.456);

    clearLiveTelemetry();
    expect(Object.keys(getTelemetryStoreSnapshot())).toHaveLength(0);
  });
});
