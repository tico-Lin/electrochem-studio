import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider, LOCALES, SUPPORTED_LOCALES, type LocaleId } from "../i18n";
import {
  ALL_DIAGNOSTIC_CODES,
  ALL_INSTRUMENT_ERROR_CODES,
  formatDiagnostic,
  formatInstrumentError,
} from "../i18n/diagnostics";
import { ThemeProvider } from "../theme";
import { App } from "../App";
import { AnalysisWorkbench } from "../components/AnalysisWorkbench";
import { CircuitPuzzleBuilder } from "../components/CircuitPuzzleBuilder";
import { CvPeakManagerTable } from "../components/CvPeakManagerTable";
import { LiveWorkbench } from "../components/LiveWorkbench";
import { INITIAL_HAL_STATUS, INITIAL_WATCH_STATUS } from "../hooks/useInstrumentSession";
import { ThemeStudioModal } from "../components/ThemeStudioModal";
import { EMPTY_RESULTS } from "../hooks/useWorkspaceController";
import type { CvPeak, Diagnostic, DisplayUnitPrefs, PhysicalMetadata } from "../types/electrochem";

describe("v1.3.0 Single-Source JSON i18n & Zero Hardcoded English Check", () => {
  it("translates all v1.3.0 diagnostics (incl. PARAM_HEADER_MISMATCH & DRT guardrails) in all 4 locales", () => {
    const newDiags: Diagnostic[] = [
      {
        severity: "Warning",
        code: "diag.PARAM_HEADER_MISMATCH",
        message: "UNTRANSLATED_FALLBACK",
        params: {
          param: "scan_rate",
          header_value: 100.0,
          signal_value: 20.0,
          unit: "mV/s",
          diff_pct: 400.0,
        },
      },
      {
        severity: "Info",
        code: "diag.DRT_INDUCTIVE_FILTERED",
        message: "UNTRANSLATED_FALLBACK",
        params: { count: 3 },
      },
      {
        severity: "Warning",
        code: "diag.DRT_BOUNDARY_ARTIFACTS",
        message: "UNTRANSLATED_FALLBACK",
        params: { count: 1 },
      },
    ];

    expect(ALL_DIAGNOSTIC_CODES).toContain("diag.PARAM_HEADER_MISMATCH");
    expect(ALL_DIAGNOSTIC_CODES).toContain("diag.DRT_INDUCTIVE_FILTERED");
    expect(ALL_DIAGNOSTIC_CODES).toContain("diag.DRT_BOUNDARY_ARTIFACTS");

    for (const d of newDiags) {
      for (const locale of SUPPORTED_LOCALES as LocaleId[]) {
        const res = formatDiagnostic(d, LOCALES[locale].dict);
        expect(res.localized).toBe(true);
        expect(res.message).not.toContain("UNTRANSLATED_FALLBACK");
        expect(res.message).not.toMatch(/\{[a-z0-9_]+\}/i);
        expect(res.actionHint).toBeTruthy();
        if (locale !== "en-US") {
          expect(res.message).toMatch(/[\u3040-\u30ff\u3400-\u9fff]/);
          expect(res.actionHint!).toMatch(/[\u3040-\u30ff\u3400-\u9fff]/);
        }
      }
    }
  });

  it("translates all canonical instErr.* Autolab/WatchFolder error codes across all 4 locales", () => {
    expect(ALL_INSTRUMENT_ERROR_CODES.length).toBeGreaterThanOrEqual(10);
    for (const code of ALL_INSTRUMENT_ERROR_CODES) {
      for (const locale of SUPPORTED_LOCALES as LocaleId[]) {
        const translated = formatInstrumentError(`${code}|detail123`, LOCALES[locale].dict);
        expect(translated).not.toContain("instErr.");
        expect(translated).toContain("detail123");
        if (locale !== "en-US") {
          expect(translated, `${locale} ${code} missing CJK`).toMatch(/[\u3040-\u30ff\u3400-\u9fff]/);
        }
      }
    }
  });

  it("renders ThemeStudioModal & InstrumentModal with zero hardcoded English status leaks", () => {
    const themeHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <ThemeStudioModal open={true} onClose={vi.fn()} />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(themeHtml).toContain("自訂主題視覺工作室");
    expect(themeHtml).not.toContain("JSON preset generated below");
    expect(themeHtml).not.toContain("Invalid preset JSON");

    const instHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={INITIAL_WATCH_STATUS}
            onWatchStatusChange={vi.fn()}
            halStatus={{
              ...INITIAL_HAL_STATUS,
              last_error: "instErr.SDK_LOAD_FAILED|USB busy",
            }}
            onHalStatusChange={vi.fn()}
            lastCompletedEvent={null}
            onDismissCompletedEvent={vi.fn()}
            lastLiveDataset={null}
            autoFollowLive={true}
            onToggleAutoFollow={vi.fn()}
            onTriggerEstop={vi.fn()}
            onGoToAnalysis={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(instHtml).toContain('data-testid="live-workbench"');
    const translatedErr = formatInstrumentError("instErr.SDK_LOAD_FAILED|USB busy", LOCALES["zh-TW"].dict);
    expect(translatedErr).not.toContain("instErr.SDK_LOAD_FAILED");
    expect(translatedErr).toContain("請先完全關閉 NOVA");
  });
});

describe("v1.3.0 EIS Puzzle Templates/Undo, Unified Right Panel Tabs & CV Peak Table Units", () => {
  it("renders 3 quick circuit templates, Undo button, and a single unified Fit CTA", () => {
    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <AnalysisWorkbench
            activeTab="eis"
            onChangeTab={vi.fn()}
            activeDataset={null}
            selectedCvCount={0}
            busy={false}
            results={EMPTY_RESULTS}
            eisCircuitExpr="R0-p(Q1,R1-W1)"
            eisInitialGuess={{
              circuit: "R0-p(Q1,R1-W1)",
              rs_est_ohm: 10,
              rct_est_ohm: 50,
              apex_freq_hz: 100,
              parameters: [{ name: "R0", value: 10, unit: "Ω" }],
              values: [10],
            }}
            onCvAutoPeaks={vi.fn()}
            onCvDunn={vi.fn()}
            onCvKinetics={vi.fn()}
            onCvTrasattiEcsa={vi.fn()}
            onGcdAnalyze={vi.fn()}
            onEisLinKk={vi.fn()}
            onEisFit={vi.fn()}
            onEisDrt={vi.fn()}
            onLsvAnalyze={vi.fn()}
            onGittAnalyze={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain('data-testid="puzzle-template-randles"');
    expect(html).toContain('data-testid="puzzle-template-seict"');
    expect(html).toContain('data-testid="puzzle-template-blocking"');
    expect(html).toContain('data-testid="puzzle-undo-btn"');
    // Exactly one unified Fit button (duplicate inside CircuitPuzzleBuilder removed)
    const fitLabel = LOCALES["zh-TW"].dict["eisPuzzle.applyGuessFit"];
    const fitLabelMatches = html.split(fitLabel).length - 1;
    expect(fitLabelMatches).toBe(1);
    expect(html).toContain('data-testid="eis-primary-fit-btn"');
  });

  it("renders CvPeakManagerTable with synced displayUnits (A/g & uA) and both Raw + Net peak currents", () => {
    const peaks: CvPeak[] = [
      {
        curve_id: "cv_1",
        scan_rate_v_s: 0.01,
        group: "A",
        polarity: "Anodic",
        potential_v: 0.5,
        raw_current_a: 0.004, // 4 mA -> 2.0 A/g (with 2 mg mass), 4000 uA
        baseline_current_a: 0.001,
        corrected_current_a: 0.003, // 3 mA -> 1.5 A/g (with 2 mg mass), 3000 uA
        baseline_slope: 0,
        baseline_intercept: 0,
      },
    ];
    const meta: PhysicalMetadata = {
      active_mass_g: 2e-3,
      electrode_area_cm2: 0.5,
      reference_electrode: "Ag/AgCl",
      ref_potential_vs_she_v: 0.197,
      electrolyte: null,
      scan_rate_v_s: 0.01,
      applied_current_a: null,
      uncompensated_r_ohm: null,
      temperature_k: 298.15,
      technique: "CV",
      instrument: "BioLogic",
      source_format: "mpr",
      source_sha256: "abc",
      timestamp_iso8601: "2026-12-23T00:00:00Z",
      comments: null,
      raw_header: null,
      extra: {},
    };
    const agUnits: DisplayUnitPrefs = {
      current_unit: "A/g",
      potential_unit: "mV",
      scan_rate_unit: "mV/s",
      capacity_unit: "mAh/g",
      capacitance_unit: "F/g",
      time_unit: "s",
    };

    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <CvPeakManagerTable
            peaks={peaks}
            datasetNamesById={{ cv_1: "CV_10mVs.mpr" }}
            displayUnits={agUnits}
            metadata={meta}
            availableGroups={["A", "B", "C"]}
            hoveredPeakIdx={null}
            selectedPeakIdx={null}
            onHoverPeak={vi.fn()}
            onSelectPeak={vi.fn()}
            onChangePeakGroup={vi.fn()}
            onCreateGroup={vi.fn()}
            onDeletePeak={vi.fn()}
            onClearPeaks={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain("Ep (mV)");
    expect(html).toContain("原始峰電流 (A/g)");
    expect(html).toContain("淨峰電流 (A/g)");
    expect(html).toContain("500.0"); // 0.5 V -> 500.0 mV
    expect(html).toContain("2.000"); // 0.004 A / 0.002 g = 2.000 A/g
    expect(html).toContain("1.500"); // 0.003 A / 0.002 g = 1.500 A/g
  });

  it("renders slimmed App with 2-tab right workspace panel (no nested dual scrollbars)", () => {
    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <App />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(html).toContain('data-testid="right-panel-tabs"');
    expect(html).toContain('data-testid="right-tab-analyze"');
    expect(html).toContain('data-testid="right-tab-inspect"');
    expect(html).toContain("分析與建模");
    expect(html).toContain("參數與診斷");
    expect(html).not.toContain("max-h-[58%]");
  });

  it("renders CircuitPuzzleBuilder cleanly without requiring onFitWithGuess", () => {
    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="en-US">
        <ThemeProvider>
          <CircuitPuzzleBuilder
            circuitExpr="R0-Q1"
            onChangeCircuit={vi.fn()}
            hasDataset={true}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(html).toContain('data-testid="circuit-schematic-svg"');
    expect(html).toContain("Blocking (R-Q)");
  });
});
