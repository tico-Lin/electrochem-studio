import React from "react";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider, LOCALES, SUPPORTED_LOCALES, type LocaleId } from "../i18n";
import { ThemeProvider } from "../theme";
import { App, shouldIgnoreGlobalShortcut } from "../App";
import { ExportModal } from "../components/ExportModal";
import { PlotDeck } from "../components/PlotDeck";
import { GcdCyclingView } from "../components/views/GcdViews";
import { InspectorPanel } from "../components/InspectorPanel";
import {
  AUTOSAVE_STORAGE_KEY,
  clearAutosaveSnapshot,
  EMPTY_RESULTS,
  readAutosaveSnapshot,
} from "../hooks/useWorkspaceController";
import { DEFAULT_DISPLAY_UNITS } from "../utils/units";
import type {
  DatasetSummary,
  GcdAnalysisResult,
  GcdCycleMetrics,
} from "../types/electrochem";

const makeCycle = (cycle: number, currentA: number, qMahG: number): GcdCycleMetrics => ({
  cycle,
  start_idx: 0,
  peak_idx: 50,
  valley_idx: 100,
  dt_charge_s: 100,
  dt_discharge_s: 99,
  applied_current_a: currentA,
  v_peak_v: 1.0,
  v_valley_v: 0.0,
  v_extrap_v: 0.98,
  ir_drop_v: 0.02,
  ir_fit_r2: 0.99,
  ir_fit_slope: -0.01,
  ir_fit_intercept: 1.0,
  ir_fit_start_idx: 51,
  ir_fit_end_idx: 60,
  ir_mode_used: "linear",
  esr_ohm: 5.0,
  mean_r_we_ohm: 5.0,
  c_mass_linear_f_g: 200,
  c_mass_iec_f_g: 198,
  c_area_linear_f_cm2: 0.4,
  c_area_iec_f_cm2: 0.39,
  q_discharge_mah_g: qMahG,
  q_discharge_mah_cm2: 0.1,
  q_charge_mah_g: qMahG * 1.01,
  coulombic_efficiency_pct: 99.1,
  energy_efficiency_pct: 91.0,
  energy_wh_kg: 27.5,
  power_w_kg: 500,
  retention_pct: 98.5,
});

const MOCK_GCD_DATASET: DatasetSummary = {
  id: "gcd_multi",
  name: "RateTest.mpr",
  source_path: "/tmp/RateTest.mpr",
  row_count: 2000,
  cycles: [1, 2, 3, 4, 5],
  segments: [],
  available_columns: ["time_s", "e_we_v", "current_a"],
  display_units: DEFAULT_DISPLAY_UNITS,
  default_x_col: "time_s",
  default_y_col: "e_we_v",
  paired_mps_path: null,
  linked_files: [],
  warnings: [],
  ingest_diagnostics: [],
  metadata: {
    active_mass_g: 0.002,
    electrode_area_cm2: 1.0,
    reference_electrode: null,
    ref_potential_vs_she_v: null,
    electrolyte: null,
    scan_rate_v_s: null,
    applied_current_a: 0.002,
    uncompensated_r_ohm: null,
    temperature_k: 298.15,
    technique: "GCD",
    instrument: "BioLogic EC-Lab",
    source_format: "biologic_mpr",
    source_sha256: "abc",
    timestamp_iso8601: "2026-01-01T00:00:00Z",
    comments: null,
    raw_header: null,
    extra: {},
    param_sources: {},
  },
};

function renderHtml(node: React.ReactNode): string {
  return renderToStaticMarkup(
    <I18nProvider>
      <ThemeProvider>{node}</ThemeProvider>
    </I18nProvider>
  );
}

describe("v1.4.0 Commercial Features & UX Regression Suite", () => {
  beforeEach(() => {
    clearAutosaveSnapshot();
  });

  it("maintains 100% 4-locale parity across all v1.4.0 translation keys", () => {
    const v14Keys = [
      "ribbon.openProject",
      "ribbon.saveProject",
      "project.saved",
      "project.loaded",
      "project.missingBannerTitle",
      "project.missingRelocate",
      "project.recoveryPrompt",
      "project.recoveryRestore",
      "project.recoveryReset",
      "deck.exportView",
      "export.modeSingle",
      "export.modeBatch",
      "export.modeWysiwyg",
      "export.wysiwygSvg",
      "export.wysiwygPng600",
      "export.wysiwygPdf",
      "export.batchRun",
      "gcd.rateSummaryTitle",
      "gcd.rateRecovery",
    ] as const;

    const baseKeys = Object.keys(LOCALES["en-US"].dict).sort();
    for (const loc of SUPPORTED_LOCALES as LocaleId[]) {
      expect(Object.keys(LOCALES[loc].dict).sort()).toEqual(baseKeys);
      for (const k of v14Keys) {
        expect(LOCALES[loc].dict[k]).toBeTruthy();
      }
    }
  });

  it("renders Rate Capability summary table ONLY when multi-rate steps (>= 2) are detected", () => {
    const multiGcd: GcdAnalysisResult = {
      segmentation_method: "current_step_first_principles",
      retention_base_mode: "max_first5",
      retention_base_cycle: 1,
      retention_base_q_mah_g: 55.0,
      cycles: [makeCycle(1, 0.002, 55.0), makeCycle(2, 0.01, 40.0), makeCycle(3, 0.002, 53.0)],
      rate_steps: [
        {
          step_index: 1,
          start_cycle: 1,
          end_cycle: 1,
          cycle_count: 1,
          mean_current_a: 0.002,
          rate_a_g: 1.0,
          rate_ma_cm2: 2.0,
          mean_c_linear_f_g: 200,
          mean_c_iec_f_g: 198,
          mean_q_discharge_mah_g: 55.0,
          mean_ce_pct: 99.1,
          recovery_pct: null,
        },
        {
          step_index: 2,
          start_cycle: 2,
          end_cycle: 2,
          cycle_count: 1,
          mean_current_a: 0.01,
          rate_a_g: 5.0,
          rate_ma_cm2: 10.0,
          mean_c_linear_f_g: 150,
          mean_c_iec_f_g: 148,
          mean_q_discharge_mah_g: 40.0,
          mean_ce_pct: 99.5,
          recovery_pct: null,
        },
        {
          step_index: 3,
          start_cycle: 3,
          end_cycle: 3,
          cycle_count: 1,
          mean_current_a: 0.002,
          rate_a_g: 1.0,
          rate_ma_cm2: 2.0,
          mean_c_linear_f_g: 193,
          mean_c_iec_f_g: 191,
          mean_q_discharge_mah_g: 53.0,
          mean_ce_pct: 99.4,
          recovery_pct: 96.4,
        },
      ],
      dqdv_curves: [],
      plateau_curves: [],
      diagnostics: [],
    };

    const multiHtml = renderHtml(
      <>
        <GcdCyclingView gcd={multiGcd} />
        <InspectorPanel
          dataset={MOCK_GCD_DATASET}
          results={{ ...EMPTY_RESULTS, gcd: multiGcd }}
          onUpdateMetadata={() => {}}
        />
      </>
    );
    expect(multiHtml).toContain("gcd-rate-capability-table");
    expect(multiHtml).toContain("inspector-rate-capability-table");
    expect(multiHtml).toContain("96.4%");

    // Single-rate cycling MUST hide both rate tables cleanly
    const singleGcd: GcdAnalysisResult = { ...multiGcd, rate_steps: [] };
    const singleHtml = renderHtml(
      <>
        <GcdCyclingView gcd={singleGcd} />
        <InspectorPanel
          dataset={MOCK_GCD_DATASET}
          results={{ ...EMPTY_RESULTS, gcd: singleGcd }}
          onUpdateMetadata={() => {}}
        />
      </>
    );
    expect(singleHtml).not.toContain("gcd-rate-capability-table");
    expect(singleHtml).not.toContain("inspector-rate-capability-table");
  });

  it("renders Single, Parallel Batch, and WYSIWYG modes in ExportModal and PlotDeck toolbar", () => {
    const noop = vi.fn(async () => {});
    const noopWysiwyg = vi.fn(async () => "/tmp/out.svg");

    const singleHtml = renderHtml(
      <ExportModal
        open={true}
        datasetName="Demo.mpr"
        selectedDatasetIds={["d1", "d2"]}
        initialMode="single"
        onClose={() => {}}
        onExport={noop}
        onWysiwygExport={noopWysiwyg}
      />
    );
    expect(singleHtml).toContain("export-tab-single");
    expect(singleHtml).toContain("export-tab-batch");
    expect(singleHtml).toContain("export-tab-wysiwyg");
    expect(singleHtml).toContain("(2)");

    const batchHtml = renderHtml(
      <ExportModal
        open={true}
        datasetName="Demo.mpr"
        selectedDatasetIds={["d1", "d2"]}
        initialMode="batch"
        onClose={() => {}}
        onExport={noop}
      />
    );
    expect(batchHtml).toContain("export-batch-panel");
    expect(batchHtml).toContain("export-run-batch-btn");

    const wysiwygHtml = renderHtml(
      <ExportModal
        open={true}
        datasetName="Demo.mpr"
        selectedDatasetIds={["d1"]}
        initialMode="wysiwyg"
        onClose={() => {}}
        onExport={noop}
        onWysiwygExport={noopWysiwyg}
      />
    );
    expect(wysiwygHtml).toContain("wysiwyg-export-svg");
    expect(wysiwygHtml).toContain("wysiwyg-export-png600");
    expect(wysiwygHtml).toContain("wysiwyg-export-pdf");

    const deckHtml = renderHtml(
      <PlotDeck
        analysisTab="cv"
        activeSubTab="raw"
        onChangeSubTab={() => {}}
        activeDataset={MOCK_GCD_DATASET}
        results={EMPTY_RESULTS}
        bodeSpectrum={null}
        traces={[]}
        xCol="e_we_v"
        yCol="current_a"
        onChangeAxes={() => {}}
        displayUnits={DEFAULT_DISPLAY_UNITS}
        onChangeDisplayUnits={() => {}}
        renderMeta={{ original: 100, rendered: 100, strategy: "passthrough" }}
        peakGroup="A"
        onChangePeakGroup={() => {}}
        onClearPeaks={() => {}}
        onDeletePeak={() => {}}
        onPickPoint={() => {}}
        onPickLine={() => {}}
        onPickBox={() => {}}
        onOpenExport={() => {}}
        onExportWysiwyg={noopWysiwyg}
      />
    );
    expect(deckHtml).toContain("deck-wysiwyg-trigger");
  });

  it("renders startup auto-recovery banner and project open/save buttons in App", () => {
    window.localStorage.setItem(
      AUTOSAVE_STORAGE_KEY,
      JSON.stringify({
        savedAt: "2026-12-23T00:00:00Z",
        project: {
          schema_version: "1.4.0",
          saved_at_iso8601: "2026-12-23T00:00:00Z",
          active_dataset_id: "d1",
          active_module: "cv",
          active_sub_tab: "raw",
          datasets: [
            {
              dataset_id: "d1",
              name: "Saved_CV.mpr",
              source_path: "/tmp/Saved_CV.mpr",
              source_sha256: null,
              metadata: MOCK_GCD_DATASET.metadata,
              selected: true,
            },
          ],
          active_cycle_by_dataset: {},
          cv_peaks: [],
          cv_custom_groups: ["A", "B", "C"],
          eis_circuit_expr: null,
          eis_initial_guess: null,
          display_units: null,
        },
      })
    );

    expect(readAutosaveSnapshot()?.project.datasets.length).toBe(1);
    const appHtml = renderHtml(<App />);
    expect(appHtml).toContain("ribbon-open-project-btn");
    expect(appHtml).toContain("ribbon-save-project-btn");
    expect(appHtml).toContain("autosave-recovery-banner");
    expect(appHtml).toContain("autosave-restore-btn");
    expect(appHtml).toContain("autosave-reset-btn");

    clearAutosaveSnapshot();
    expect(readAutosaveSnapshot()).toBeNull();
  });

  it("yields global keyboard shortcuts when an input, textarea, select, or contentEditable has focus", () => {
    const input = document.createElement("input");
    const textarea = document.createElement("textarea");
    const select = document.createElement("select");
    const editable = document.createElement("div");
    Object.defineProperty(editable, "isContentEditable", { value: true });
    const div = document.createElement("div");

    expect(shouldIgnoreGlobalShortcut(input)).toBe(true);
    expect(shouldIgnoreGlobalShortcut(textarea)).toBe(true);
    expect(shouldIgnoreGlobalShortcut(select)).toBe(true);
    expect(shouldIgnoreGlobalShortcut(editable)).toBe(true);
    expect(shouldIgnoreGlobalShortcut(div)).toBe(false);
    expect(shouldIgnoreGlobalShortcut(null)).toBe(false);
  });
});
