import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider, LOCALES, SUPPORTED_LOCALES, type LocaleId } from "../i18n";
import { ALL_DIAGNOSTIC_CODES, formatDiagnostic } from "../i18n/diagnostics";
import { ThemeProvider } from "../theme";
import {
  addParallelElement,
  appendSeriesElement,
  deleteNodeAtPath,
  formatCircuitAst,
  moveNodeInParent,
  parseCircuitAst,
} from "../utils/circuitAst";
import { mergeDefaultCycles, EMPTY_RESULTS } from "../App";
import { CircuitPuzzleBuilder } from "../components/CircuitPuzzleBuilder";
import { CvPeakManagerTable } from "../components/CvPeakManagerTable";
import { HelpTooltip } from "../components/HelpTooltip";
import { InspectorPanel } from "../components/InspectorPanel";
import { LiveWorkbench } from "../components/LiveWorkbench";
import { INITIAL_HAL_STATUS } from "../hooks/useInstrumentSession";
import { ProjectExplorer } from "../components/ProjectExplorer";
import { DEFAULT_DISPLAY_UNITS } from "../utils/units";
import type {
  CvPeak,
  DatasetSummary,
  Diagnostic,
  EisCircuitRecommendation,
  EisInitialGuessResult,
} from "../types/electrochem";

const SAMPLE_DIAG_PARAMS: Record<string, Record<string, string | number>> = {
  "diag.LINKK_VALID": { rms_re: 0.12, rms_im: 0.15, max_res: 0.42 },
  "diag.LINKK_VIOLATION": { rms_re: 2.34, rms_im: 3.12, max_res: 5.8 },
  "diag.EIS_FIT_HIGH_RESIDUAL": { rms_pct: 7.4 },
  "diag.EIS_CIRCUIT_RECOMMENDED": { circuit: "R0-p(Q1,R1-W1)", semicircles: 1, slope: 0.98 },
  "diag.DRT_PEAKS_DETECTED": { count: 2, rms_pct: 0.85 },
  "diag.DRT_INDUCTIVE_FILTERED": { count: 3 },
  "diag.DRT_BOUNDARY_ARTIFACTS": { count: 1 },
  "diag.MOTT_SCHOTTKY_FIT": { semicon_type: "n-type", e_fb: -0.35, carrier_density: 1.2e19, r2: 0.996 },
  "diag.GCD_VOLTAGE_FALLBACK": {},
  "diag.GCD_CE_OVER_105": { cycle: 1, ce_pct: 112.4 },
  "diag.GCD_LOW_RETENTION": { last_cycle: 100, retention_pct: 68.5, base_cycle: 3 },
  "diag.DUNN_LOW_R2_POLARIZATION": { mean_r2: 0.78 },
  "diag.DUNN_OVER_100_PCT": {},
  "diag.KINETIC_MODEL_RECOMMENDATION": { group: "A", avg_b: 0.84, model: "Laviron" },
  "diag.CV_B_VALUE_OUT_OF_RANGE": { group: "A", b: 1.32 },
  "diag.CV_RANDLES_LOW_R2": { group: "A", r2: 0.891 },
  "diag.LAVIRON_DELTA_EP_BELOW_200MV": { min_delta_ep_mv: 120.5, required_delta_ep_mv: 200.0 },
  "diag.LAVIRON_ALPHA_OUT_OF_RANGE": { alpha_a: 1.12, alpha_c: -0.05 },
  "diag.NICHOLSON_REVERSIBLE_LIMIT": { scan_rate_v_s: 0.005, scaled_delta_ep_mv: 58.1 },
  "diag.TRASATTI_NONPOSITIVE_INTERCEPT": {},
  "diag.LSV_IR_COMPENSATED": { comp_pct: 90, rs_ohm: 4.5, effective_ohm: 4.05 },
  "diag.TAFEL_LOW_R2": { r2: 0.931 },
  "diag.GITT_SUMMARY": { pulses: 12, mean_d: 3.4e-10, min_d: 1.1e-10, max_d: 7.2e-10 },
  "diag.PITT_DECAY": { d_chem: 2.5e-10, r2: 0.988 },
  "diag.OCV_DRIFT_HIGH": { drift_mv_h: 95.4 },
  "diag.PARAM_INFERRED_FROM_SIGNAL": { param: "scan_rate", value: 50.0, unit: "mV/s" },
  "diag.PARAM_HEADER_MISMATCH": {
    param: "scan_rate",
    header_value: 100.0,
    signal_value: 20.0,
    unit: "mV/s",
    diff_pct: 400.0,
  },
  "diag.CHAIN_OHMIC_GROWTH": { delta_rs_ohm: 3.1, delta_rs_pct: 62.0 },
  "diag.CHAIN_INTERFACIAL_DEGRADATION": { delta_rct_ohm: 15.2, delta_rct_pct: 76.0 },
  "diag.CHAIN_STABLE_INTERFACE": { delta_rs_pct: 2.5, delta_rct_pct: 4.1 },
  "diag.CHAIN_RS_PROPAGATED": { rs_ohm: 5.25, source: "CellA_01_PEIS", count: 2 },
};

describe("v1.2.0 Structured 4-Language Diagnostics Engine", () => {
  it("covers all 24 canonical diag.* codes with .msg and .hint in all 4 locales", () => {
    expect(ALL_DIAGNOSTIC_CODES.length).toBeGreaterThanOrEqual(24);

    for (const code of ALL_DIAGNOSTIC_CODES) {
      for (const locale of SUPPORTED_LOCALES as LocaleId[]) {
        const dict = LOCALES[locale].dict as Record<string, string>;
        expect(dict[`${code}.msg`]?.trim().length, `Missing ${locale}:${code}.msg`).toBeGreaterThan(0);
        expect(dict[`${code}.hint`]?.trim().length, `Missing ${locale}:${code}.hint`).toBeGreaterThan(0);
      }
    }
  });

  it("interpolates all diagnostic params cleanly with zero leftover placeholders or English leaks", () => {
    for (const code of ALL_DIAGNOSTIC_CODES) {
      const diag: Diagnostic = {
        severity: "Warning",
        code,
        message: "UNTRANSLATED_ENGLISH_FALLBACK",
        params: SAMPLE_DIAG_PARAMS[code] ?? {},
      };

      for (const locale of SUPPORTED_LOCALES as LocaleId[]) {
        const formatted = formatDiagnostic(diag, LOCALES[locale].dict);
        expect(formatted.message).not.toContain("UNTRANSLATED_ENGLISH_FALLBACK");
        expect(formatted.message).not.toMatch(/\{[a-z0-9_]+\}/i);
        expect(formatted.actionHint).toBeTruthy();
        expect(formatted.actionHint).not.toMatch(/\{[a-z0-9_]+\}/i);

        // Verify CJK locales genuinely translate (contain CJK/Hiragana/Katakana characters)
        if (locale !== "en-US") {
          expect(formatted.message, `${locale} ${code} message missing CJK`).toMatch(
            /[\u3040-\u30ff\u3400-\u9fff]/
          );
          expect(formatted.actionHint, `${locale} ${code} hint missing CJK`).toMatch(
            /[\u3040-\u30ff\u3400-\u9fff]/
          );
        }
      }
    }
  });
});

describe("v1.2.0 EIS Puzzle Builder & Circuit AST Bidirectional Sync", () => {
  it("parses, mutates, reorders, wraps parallel, and round-trips formulas cleanly", () => {
    const base = parseCircuitAst("R0-p(Q1,R1-W1)");
    expect(formatCircuitAst(base)).toBe("R0-p(Q1,R1-W1)");

    // Append series L element at root
    const withL = appendSeriesElement(base, "L", []);
    expect(formatCircuitAst(withL)).toBe("R0-p(Q1,R1-W1)-L1");

    // Reorder last element left
    const reordered = moveNodeInParent(withL, [2], -1);
    expect(formatCircuitAst(reordered)).toBe("R0-L1-p(Q1,R1-W1)");

    // Delete L1 cleanly
    const deleted = deleteNodeAtPath(reordered, [1]);
    expect(formatCircuitAst(deleted)).toBe("R0-p(Q1,R1-W1)");

    // Wrap R0 in parallel with C
    const wrapped = addParallelElement(base, "C", [0]);
    expect(formatCircuitAst(wrapped)).toBe("p(R0,C1)-p(Q1,R1-W1)");
  });

  it("renders CircuitPuzzleBuilder SVG schematic, 5 palette blocks, intuition card, and assistants", () => {
    const guess: EisInitialGuessResult = {
      circuit: "R0-p(Q1,R1-W1)",
      rs_est_ohm: 10.2,
      rct_est_ohm: 55.0,
      apex_freq_hz: 120.0,
      parameters: [
        { name: "R0", value: 10.2, unit: "Ω" },
        { name: "Q1_Q", value: 2.5e-5, unit: "S·s^n" },
        { name: "Q1_n", value: 0.88, unit: "" },
        { name: "R1", value: 55.0, unit: "Ω" },
        { name: "W1_sigma", value: 14.0, unit: "Ω·s^-0.5" },
      ],
      values: [10.2, 2.5e-5, 0.88, 55.0, 14.0],
    };
    const rec: EisCircuitRecommendation = {
      circuit: "R0-p(Q1,R1-W1)",
      ast: parseCircuitAst("R0-p(Q1,R1-W1)"),
      reason_code: "randles_warburg",
      semicircle_count: 1,
      has_diffusion_tail: true,
      low_freq_slope: 0.96,
      initial_guess: guess,
      diagnostics: [],
    };

    const html = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <CircuitPuzzleBuilder
            circuitExpr="R0-p(Q1,R1-W1)"
            onChangeCircuit={vi.fn()}
            hasDataset={true}
            recommendation={rec}
            initialGuess={guess}
            onAutoRecommend={vi.fn()}
            onAutoGuess={vi.fn()}
            onFitWithGuess={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(html).toContain('data-testid="circuit-schematic-svg"');
    expect(html).toContain('data-testid="puzzle-add-series-R"');
    expect(html).toContain('data-testid="puzzle-add-series-C"');
    expect(html).toContain('data-testid="puzzle-add-series-Q"');
    expect(html).toContain('data-testid="puzzle-add-series-W"');
    expect(html).toContain('data-testid="puzzle-add-series-L"');
    expect(html).toContain('data-testid="eis-element-intuition-card"');
    expect(html).toContain('data-testid="eis-recommendation-banner"');
    expect(html).toContain('data-testid="eis-initial-guess-card"');
    expect(html).toContain("R0-p(Q1,R1-W1)");
    expect(html).toContain("45°");
  });
});

describe("v1.2.0 CV Per-Dataset Cycles, Interactive Peak Table, HelpTooltip, Provenance Badges & Instrument Modal", () => {
  const cvDs: DatasetSummary = {
    id: "cv_10mv",
    name: "CV_10mVs.mpr",
    source_path: "/tmp/CV_10mVs.mpr",
    paired_mps_path: "/tmp/CV_10mVs.mps",
    linked_files: [],
    row_count: 1500,
    available_columns: ["time_s", "e_we_v", "current_a"],
    default_x_col: "e_we_v",
    default_y_col: "current_a",
    segments: [],
    cycles: [1, 2, 3],
    metadata: {
      active_mass_g: 2e-3,
      electrode_area_cm2: 1.0,
      reference_electrode: "Ag/AgCl",
      ref_potential_vs_she_v: 0.197,
      electrolyte: "1 M KOH",
      scan_rate_v_s: 0.01,
      applied_current_a: null,
      uncompensated_r_ohm: 3.2,
      temperature_k: 298.15,
      potential_min_v: -0.2,
      potential_max_v: 0.8,
      eis_freq_min_hz: null,
      eis_freq_max_hz: null,
      eis_amplitude_v: null,
      param_sources: {
        scan_rate_v_s: "SignalInferred",
        potential_window: "CompanionMps",
        active_mass_g: "NativeHeader",
      },
      technique: "CV",
      instrument: "BioLogic",
      source_format: "mpr",
      source_sha256: "abc123",
      timestamp_iso8601: "2026-12-22T00:00:00Z",
      comments: null,
      raw_header: null,
      extra: {},
    },
    display_units: DEFAULT_DISPLAY_UNITS,
    warnings: [],
    ingest_diagnostics: [
      {
        severity: "Info",
        code: "diag.PARAM_INFERRED_FROM_SIGNAL",
        message: "English fallback",
        params: { param: "scan_rate", value: 10.0, unit: "mV/s" },
      },
    ],
  };

  it("auto-defaults newly imported CV files to their last (most stable) cycle and non-CV to 'all'", () => {
    const gcdDs: DatasetSummary = {
      ...cvDs,
      id: "gcd_1",
      metadata: { ...cvDs.metadata, technique: "GCD" },
      cycles: [1, 2, 3, 4, 5],
    };
    const merged = mergeDefaultCycles({}, [cvDs, gcdDs]);
    expect(merged[cvDs.id]).toBe(3); // last cycle of [1, 2, 3]
    expect(merged[gcdDs.id]).toBe("all");

    // Preserves explicit user selection on subsequent reloads
    const preserved = mergeDefaultCycles({ [cvDs.id]: 2 }, [cvDs, gcdDs]);
    expect(preserved[cvDs.id]).toBe(2);
  });

  it("renders per-dataset cycle selectors in ProjectExplorer and interactive CvPeakManagerTable", () => {
    const peaks: CvPeak[] = [
      {
        curve_id: "cv_10mv",
        scan_rate_v_s: 0.01,
        group: "A",
        polarity: "Anodic",
        potential_v: 0.482,
        raw_current_a: 0.0025,
        baseline_current_a: 0.0002,
        corrected_current_a: 0.0023,
        baseline_slope: 0,
        baseline_intercept: 0,
      },
    ];

    const explorerHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <ProjectExplorer
            datasets={[cvDs]}
            activeId={cvDs.id}
            selectedIds={[cvDs.id]}
            activeCycleByDataset={{ [cvDs.id]: 3 }}
            onSelectActive={vi.fn()}
            onToggleMultiSelect={vi.fn()}
            onRemoveDataset={vi.fn()}
            onSelectDatasetCycle={vi.fn()}
            onLoadLinkedFile={vi.fn()}
            onImportClick={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(explorerHtml).toContain(`data-testid="dataset-cycle-select-${cvDs.id}"`);
    expect(explorerHtml).toContain("最後一圈");

    const tableHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <CvPeakManagerTable
            peaks={peaks}
            datasetNamesById={{ cv_10mv: "CV_10mVs.mpr" }}
            availableGroups={["A", "B", "C"]}
            hoveredPeakIdx={null}
            selectedPeakIdx={0}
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
    expect(tableHtml).toContain('data-testid="cv-peak-manager-table"');
    expect(tableHtml).toContain("CV_10mVs.mpr");
    expect(tableHtml).toContain("0.4820");
    expect(tableHtml).toContain("2.500");
  });

  it("renders ParamSource badges, localized diagnostics (zero English fallback), HelpTooltip & InstrumentModal", () => {
    const inspectorHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="ja-JP">
        <ThemeProvider>
          <InspectorPanel
            dataset={cvDs}
            results={EMPTY_RESULTS}
            onUpdateMetadata={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );

    expect(inspectorHtml).toContain('data-testid="param-source-badge-scan_rate_v_s"');
    expect(inspectorHtml).toContain('data-testid="param-source-badge-potential_window"');
    expect(inspectorHtml).toContain('data-testid="param-source-badge-active_mass_g"');
    expect(inspectorHtml).toContain("信号推定");
    expect(inspectorHtml).not.toContain("English fallback");
    expect(inspectorHtml).toContain("推奨対応");

    const helpHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-CN">
        <ThemeProvider>
          <HelpTooltip
            title="扫速"
            definition="电位随时间的线性变化速率"
            physics="控制扩散层厚度"
            interpret="高扫速放大电容电流"
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(helpHtml).toContain("科学说明: 扫速");

    const workbenchHtml = renderToStaticMarkup(
      <I18nProvider initialLocale="zh-TW">
        <ThemeProvider>
          <LiveWorkbench
            datasets={[]}
            watchStatus={{
              supported: true,
              active: false,
              folder_path: null,
              watched_files_count: 0,
              recent_events: [],
            }}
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
            initialDriver="watch"
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(workbenchHtml).toContain('data-testid="live-workbench"');
    expect(workbenchHtml).toContain("資料夾即時監看");
    expect(workbenchHtml).toContain("Metrohm Autolab");
  });
});
