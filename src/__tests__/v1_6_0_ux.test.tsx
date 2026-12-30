import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { enUS, I18nProvider, jaJP, LOCALES, SUPPORTED_LOCALES, zhCN, zhTW } from "../i18n";
import { ThemeProvider } from "../theme";
import { ALL_DIAGNOSTIC_CODES, formatDiagnostic } from "../i18n/diagnostics";
import { defaultGcdNormBasis } from "../components/AnalysisWorkbench";
import { UpdaterModal } from "../components/UpdaterModal";
import { ProjectExplorer } from "../components/ProjectExplorer";
import { ChainView } from "../components/views/ChainView";
import { GcdFullTableView } from "../components/views/GcdViews";
import { CvPeakManagerTable } from "../components/CvPeakManagerTable";
import { TopRibbon } from "../components/TopRibbon";
import { DEFAULT_DISPLAY_UNITS } from "../utils/units";
import type {
  ChainAnalysisResult,
  CvPeak,
  DatasetSummary,
  ExperimentChain,
  GcdAnalysisResult,
} from "../types/electrochem";

function makeCvDataset(id: string, name: string, srV: number): DatasetSummary {
  return {
    id,
    name,
    source_path: null,
    row_count: 200,
    cycles: [1, 2, 3],
    available_columns: ["e_we_v", "current_a"],
    default_x_col: "e_we_v",
    default_y_col: "current_a",
    linked_files: [],
    paired_mps_path: null,
    segments: [],
    display_units: DEFAULT_DISPLAY_UNITS,
    warnings: [],
    metadata: {
      technique: "CV",
      instrument: "BioLogic EC-Lab",
      source_format: "biologic_mpr",
      source_sha256: "",
      timestamp_iso8601: "",
      active_mass_g: 0.002,
      electrode_area_cm2: 1.0,
      reference_electrode: "Ag/AgCl",
      ref_potential_vs_she_v: 0.197,
      electrolyte: "1 M H2SO4",
      scan_rate_v_s: srV,
      applied_current_a: null,
      uncompensated_r_ohm: null,
      potential_min_v: 0.0,
      potential_max_v: 1.0,
      temperature_k: 298.15,
      comments: "",
      raw_header: "",
      extra: {},
      param_sources: {},
    },
  };
}

describe("v1.6.0 4-Language i18n Parity & Chain Diagnostics", () => {
  it("keeps 100% identical keys across all 4 locales and localizes all chain diagnostic codes", () => {
    const enKeys = Object.keys(enUS).sort();
    for (const loc of SUPPORTED_LOCALES) {
      const dict = LOCALES[loc].dict;
      expect(Object.keys(dict).sort()).toEqual(enKeys);
      for (const code of ALL_DIAGNOSTIC_CODES) {
        expect(dict[`${code}.msg` as keyof typeof dict].trim().length).toBeGreaterThan(0);
        expect(dict[`${code}.hint` as keyof typeof dict].trim().length).toBeGreaterThan(0);
      }
      expect(dict["paramSource.LinkedTechnique"].trim().length).toBeGreaterThan(0);
    }
    const formatted = formatDiagnostic(
      {
        severity: "Warning",
        code: "diag.CHAIN_OHMIC_GROWTH",
        message: "fallback",
        params: { delta_rs_ohm: 3.0, delta_rs_pct: 60.0 },
      },
      zhTW
    );
    expect(formatted.localized).toBe(true);
    expect(formatted.message).toContain("Rs");
    expect(Object.keys(zhCN).length).toBe(enKeys.length);
    expect(Object.keys(jaJP).length).toBe(enKeys.length);
  });
});

describe("v1.6.0 GitHub Auto-Updater UI", () => {
  it("renders TopRibbon update badge and UpdaterModal release notes & Private token controls", () => {
    const ribbonHtml = renderToStaticMarkup(
      <ThemeProvider>
        <I18nProvider initialLocale="zh-TW">
          <TopRibbon
            onImport={vi.fn()}
            onOpenWizard={vi.fn()}
            onLoadDemo={vi.fn()}
            onOpenExport={vi.fn()}
            onOpenThemeStudio={vi.fn()}
            updateAvailable={true}
            latestVersion="1.6.0"
            onOpenUpdater={vi.fn()}
            leftOpen={true}
            rightOpen={true}
            onToggleLeft={vi.fn()}
            onToggleRight={vi.fn()}
            hasActiveDataset={false}
            initialSystemMenuOpen={true}
          />
        </I18nProvider>
      </ThemeProvider>
    );
    expect(ribbonHtml).toContain("ribbon-system-update-dot");
    expect(ribbonHtml).toContain("ribbon-updater-btn");
    expect(ribbonHtml).toContain("v1.6.0");

    const modalHtml = renderToStaticMarkup(
      <ThemeProvider>
        <I18nProvider initialLocale="en-US">
          <UpdaterModal
            open={true}
            onClose={vi.fn()}
            settings={{
              has_token: true,
              auto_check_on_startup: true,
              repo: "tico-Lin/electrochem-studio",
              current_version: "1.5.1",
            }}
            checkResult={{
              current_version: "1.5.1",
              latest_version: "1.6.0",
              update_available: true,
              release_notes: "Experiment Chain + GCD Area Norm",
              pub_date: "2026-12-28T06:00:00Z",
              release_url: "https://github.com/tico-Lin/electrochem-studio/releases/tag/v1.6.0",
              asset_name: "ElectroChem.Studio_1.6.0_x64-setup.exe",
              asset_download_url: "https://example.com/setup.exe",
              asset_api_url: null,
              asset_sha256: null,
              signature: null,
              has_in_place_signature: false,
              manifest_url: null,
              source: "github_api",
              error: null,
            }}
            checking={false}
            downloading={false}
            progress={null}
            savedPath={null}
            error={null}
            onCheckNow={vi.fn()}
            onSaveSettings={vi.fn()}
            onDownloadInstaller={vi.fn()}
            onInstallInPlace={vi.fn()}
            onOpenReleasePage={vi.fn()}
          />
        </I18nProvider>
      </ThemeProvider>
    );
    expect(modalHtml).toContain("updater-modal");
    expect(modalHtml).toContain("1.6.0");
    expect(modalHtml).toContain("Experiment Chain + GCD Area Norm");
    expect(modalHtml).toContain("updater-download-btn");
  });
});

describe("v1.6.0 GCD Area Normalization (cm²)", () => {
  it("smart-defaults to area when active_mass_g is missing and renders cm² units in GcdFullTableView", () => {
    const noMassMeta = makeCvDataset("d", "d", 0.01).metadata;
    noMassMeta.active_mass_g = null;
    noMassMeta.electrode_area_cm2 = 2.0;
    expect(defaultGcdNormBasis(noMassMeta)).toBe("area");
    expect(defaultGcdNormBasis(makeCvDataset("d2", "d2", 0.01).metadata)).toBe("mass");

    const gcd: GcdAnalysisResult = {
      segmentation_method: "current_step",
      retention_base_mode: "max_first5",
      retention_base_cycle: 1,
      retention_base_q_mah_g: 50,
      retention_base_q_mah_cm2: 0.05,
      active_mass_g: 0.002,
      electrode_area_cm2: 2.0,
      cycles: [
        {
          cycle: 1,
          start_idx: 0,
          peak_idx: 10,
          valley_idx: 20,
          dt_charge_s: 10,
          dt_discharge_s: 9.8,
          applied_current_a: 0.002,
          v_peak_v: 1.0,
          v_valley_v: 0.0,
          v_extrap_v: 0.99,
          ir_drop_v: 0.01,
          ir_fit_r2: 0.99,
          ir_fit_slope: -0.05,
          ir_fit_intercept: 0.99,
          ir_fit_start_idx: 11,
          ir_fit_end_idx: 13,
          ir_mode_used: "linear",
          esr_ohm: 2.5,
          mean_r_we_ohm: 2.6,
          c_mass_linear_f_g: 200,
          c_mass_iec_f_g: 210,
          c_area_linear_f_cm2: 0.2,
          c_area_iec_f_cm2: 0.21,
          q_discharge_mah_g: 50,
          q_discharge_mah_cm2: 0.05,
          q_charge_mah_cm2: 0.051,
          q_charge_mah_g: 51,
          coulombic_efficiency_pct: 98.0,
          energy_efficiency_pct: 90.0,
          energy_wh_kg: 25.0,
          power_w_kg: 5000.0,
          energy_uwh_cm2: 25.0,
          power_mw_cm2: 5.0,
          retention_pct: 100.0,
        },
      ],
      rate_steps: [],
      dqdv_curves: [],
      plateau_curves: [],
      diagnostics: [],
    };
    const html = renderToStaticMarkup(
      <ThemeProvider>
        <I18nProvider initialLocale="en-US">
          <GcdFullTableView gcd={gcd} normBasis="area" onOpenExport={vi.fn()} />
        </I18nProvider>
      </ThemeProvider>
    );
    expect(html).toContain("F/cm²");
    expect(html).toContain("mAh/cm²");
    expect(html).toContain("µWh/cm²");
  });
});

describe("v1.6.0 Experiment Chain Tree & ChainView", () => {
  it("renders collapsible .mps sequence tree and coherent Before/After EIS ChainView", () => {
    const chain: ExperimentChain = {
      id: "chain_1",
      name: "CellA.mps",
      mps_path: "/data/CellA.mps",
      linked_technique_count: 3,
      nodes: [
        {
          technique_index: 1,
          raw_name: "PEIS",
          technique: "PEIS",
          file_path: "/data/CellA_01_PEIS.mpr",
          file_name: "CellA_01_PEIS.mpr",
          dataset_id: "ds1",
          row_count: 32,
          has_data: true,
          ir_comp_method: null,
          ir_comp_r_ohm: null,
          target_cycles: null,
        },
        {
          technique_index: 2,
          raw_name: "Modulo Bat",
          technique: "GCD",
          file_path: "/data/CellA_02_MB.mpr",
          file_name: "CellA_02_MB.mpr",
          dataset_id: "ds2",
          row_count: 200,
          has_data: true,
          ir_comp_method: null,
          ir_comp_r_ohm: null,
          target_cycles: 1000,
        },
        {
          technique_index: 3,
          raw_name: "PEIS",
          technique: "PEIS",
          file_path: "/data/CellA_03_PEIS.mpr",
          file_name: "CellA_03_PEIS.mpr",
          dataset_id: "ds3",
          row_count: 32,
          has_data: true,
          ir_comp_method: null,
          ir_comp_r_ohm: null,
          target_cycles: null,
        },
      ],
    };

    const explorerHtml = renderToStaticMarkup(
      <ThemeProvider>
        <I18nProvider initialLocale="en-US">
          <ProjectExplorer
            datasets={[]}
            chains={[chain]}
            activeChainId="chain_1"
            activeId={null}
            selectedIds={[]}
            activeCycleByDataset={{}}
            onSelectActive={vi.fn()}
            onSelectChain={vi.fn()}
            onToggleMultiSelect={vi.fn()}
            onRemoveDataset={vi.fn()}
            onSelectDatasetCycle={vi.fn()}
            onLoadLinkedFile={vi.fn()}
            onImportClick={vi.fn()}
          />
        </I18nProvider>
      </ThemeProvider>
    );
    expect(explorerHtml).toContain("chain-tree-chain_1");
    expect(explorerHtml).toContain("CellA.mps");

    const analysis: ChainAnalysisResult = {
      chain_id: "chain_1",
      chain_name: "CellA.mps",
      eis_comparison: {
        before: {
          technique_index: 1,
          dataset_id: "ds1",
          label: "Before PEIS",
          rs_ohm: 5.0,
          rct_ohm: 20.0,
          apex_freq_hz: 100,
          fit_method: "cnls",
          freq_hz: [1000, 100, 10],
          z_re_ohm: [5, 15, 25],
          neg_z_im_ohm: [1, 10, 2],
          phase_deg: [-10, -35, -5],
          z_mag_ohm: [5.1, 18, 25.1],
        },
        after: {
          technique_index: 3,
          dataset_id: "ds3",
          label: "After PEIS",
          rs_ohm: 8.0,
          rct_ohm: 35.0,
          apex_freq_hz: 80,
          fit_method: "cnls",
          freq_hz: [1000, 100, 10],
          z_re_ohm: [8, 25, 43],
          neg_z_im_ohm: [2, 17, 3],
          phase_deg: [-14, -34, -4],
          z_mag_ohm: [8.2, 30.2, 43.1],
        },
        delta_rs_ohm: 3.0,
        delta_rs_pct: 60.0,
        delta_rct_ohm: 15.0,
        delta_rct_pct: 75.0,
      },
      cycling_bridge: null,
      rs_propagations: [
        {
          source_technique_index: 1,
          source_label: "Before PEIS",
          source_technique: "PEIS",
          rs_ohm: 5.0,
          target_technique_index: 2,
          target_dataset_id: "ds2",
          target_label: "Modulo Bat",
          target_technique: "GCD",
        },
      ],
      diagnostics: [
        {
          severity: "Warning",
          code: "diag.CHAIN_OHMIC_GROWTH",
          message: "Ohmic rise",
          params: { delta_rs_ohm: 3.0, delta_rs_pct: 60.0 },
        },
      ],
    };

    const viewHtml = renderToStaticMarkup(
      <ThemeProvider>
        <I18nProvider initialLocale="zh-TW">
          <ChainView
            chain={chain}
            analysis={analysis}
            busy={false}
            onRunAnalysis={vi.fn()}
            onApplyRs={vi.fn()}
            onSelectDataset={vi.fn()}
          />
        </I18nProvider>
      </ThemeProvider>
    );
    expect(viewHtml).toContain("chain-view");
    expect(viewHtml).toContain("chain-apply-rs-btn");
    expect(viewHtml).toContain("+3.00 Ω");
    expect(viewHtml).toContain("+60.0%");
    expect(viewHtml).toContain("循環後歐姆電阻");
  });
});

describe("v1.6.0 Grouped CV Peak Manager & Completeness Badge", () => {
  it("renders grouped cards view with cycle_number column and clickable missing scan-rate chips", () => {
    const cv5 = makeCvDataset("cv5", "CV_5mVs", 0.005);
    const cv20 = makeCvDataset("cv20", "CV_20mVs", 0.02);
    const peaks: CvPeak[] = [
      {
        curve_id: "cv5",
        scan_rate_v_s: 0.005,
        cycle_number: 3,
        group: "A",
        polarity: "Anodic",
        potential_v: 0.42,
        raw_current_a: 0.005,
        baseline_current_a: 0.001,
        corrected_current_a: 0.004,
        baseline_slope: 0,
        baseline_intercept: 0.001,
      },
    ];
    const html = renderToStaticMarkup(
      <ThemeProvider>
        <I18nProvider initialLocale="en-US">
          <CvPeakManagerTable
            peaks={peaks}
            cvDatasets={[cv5, cv20]}
            datasetNamesById={{ cv5: "CV_5mVs", cv20: "CV_20mVs" }}
            availableGroups={["A", "B", "C"]}
            hoveredPeakIdx={null}
            selectedPeakIdx={null}
            onHoverPeak={vi.fn()}
            onSelectPeak={vi.fn()}
            onHighlightCurve={vi.fn()}
            onChangePeakGroup={vi.fn()}
            onCreateGroup={vi.fn()}
            onRenameGroup={vi.fn()}
            onClearGroup={vi.fn()}
            onBatchMovePeaks={vi.fn()}
            onBatchDeletePeaks={vi.fn()}
            onDeletePeak={vi.fn()}
            onClearPeaks={vi.fn()}
          />
        </I18nProvider>
      </ThemeProvider>
    );
    expect(html).toContain("cv-peak-grouped-view");
    expect(html).toContain("cv-group-completeness-A");
    expect(html).toContain("1/2");
    expect(html).toContain("cv-missing-chip-cv20");
    expect(html).toContain("20 mV/s");
    expect(html).toContain("C3");
    expect(html).toContain("cv-rename-group-btn");
    expect(html).toContain("cv-clear-group-btn");
  });
});
