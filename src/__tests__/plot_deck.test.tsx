import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider, LOCALES, SUPPORTED_LOCALES } from "../i18n";
import { ThemeProvider, THEME_PRESETS, type ThemeMode } from "../theme";
import { buildThemedOption } from "../components/EChartCanvas";
import { PlotDeck } from "../components/PlotDeck";
import { InspectorPanel } from "../components/InspectorPanel";
import { AnalysisWorkbench, type AnalysisResultsBundle } from "../components/AnalysisWorkbench";
import { DEFAULT_DISPLAY_UNITS, getColumnDisplayLabel } from "../utils/units";
import type { DatasetSummary, EisBodeSpectrum, GcdCycleMetrics } from "../types/electrochem";

function makeMockDataset(id: string, technique: DatasetSummary["metadata"]["technique"], rs: number | null = 5.0): DatasetSummary {
  return {
    id,
    name: `${id}.mpr`,
    source_path: `/tmp/${id}.mpr`,
    paired_mps_path: null,
    linked_files: [],
    row_count: 200,
    available_columns: ["time_s", "e_we_v", "current_a"],
    default_x_col: "time_s",
    default_y_col: "e_we_v",
    segments: [],
    cycles: [1, 2, 3],
    metadata: {
      active_mass_g: 2e-3,
      electrode_area_cm2: 1.0,
      reference_electrode: "Ag/AgCl",
      ref_potential_vs_she_v: 0.197,
      electrolyte: "1 M H2SO4",
      scan_rate_v_s: 0.01,
      applied_current_a: 2e-3,
      uncompensated_r_ohm: rs,
      temperature_k: 298.15,
      technique,
      instrument: "BioLogic",
      source_format: "mpr",
      source_sha256: "abcdef0123456789",
      timestamp_iso8601: "2026-12-22T00:00:00Z",
      comments: null,
      raw_header: null,
      extra: {},
    },
    display_units: DEFAULT_DISPLAY_UNITS,
    warnings: [],
  };
}

function makeRichResults(): AnalysisResultsBundle {
  const gcdCycles: GcdCycleMetrics[] = Array.from({ length: 30 }, (_, idx) => ({
    cycle: idx + 1,
    start_idx: idx * 40,
    peak_idx: idx * 40 + 20,
    valley_idx: idx * 40 + 39,
    dt_charge_s: 100,
    dt_discharge_s: 98 - idx * 0.2,
    applied_current_a: 2e-3,
    v_peak_v: 1.0,
    v_valley_v: 0.0,
    v_extrap_v: 0.95,
    ir_drop_v: 0.05,
    ir_fit_r2: 0.995,
    ir_fit_slope: -0.01,
    ir_fit_intercept: 0.95,
    ir_fit_start_idx: idx * 40 + 21,
    ir_fit_end_idx: idx * 40 + 25,
    ir_mode_used: "Auto(Linear)",
    esr_ohm: 12.5 + idx * 0.1,
    mean_r_we_ohm: 11.0 + idx * 0.2,
    c_mass_linear_f_g: 103 - idx * 0.3,
    c_mass_iec_f_g: 108 - idx * 0.3,
    c_area_linear_f_cm2: 0.2,
    c_area_iec_f_cm2: 0.21,
    q_discharge_mah_g: 27.2 - idx * 0.05,
    q_discharge_mah_cm2: 0.05,
    q_charge_mah_g: 27.8,
    coulombic_efficiency_pct: 98.2,
    energy_efficiency_pct: 89.5,
    energy_wh_kg: 13.5,
    power_w_kg: 500.0,
    retention_pct: 100 - idx * 0.2,
  }));

  return {
    peaks: [
      {
        curve_id: "cv1",
        scan_rate_v_s: 0.01,
        group: "A",
        polarity: "Anodic",
        potential_v: 0.48,
        raw_current_a: 0.002,
        baseline_current_a: 0.0002,
        corrected_current_a: 0.0018,
        baseline_slope: 0.0001,
        baseline_intercept: 0.0001,
      },
      {
        curve_id: "cv1",
        scan_rate_v_s: 0.01,
        group: "B",
        polarity: "Cathodic",
        potential_v: 0.36,
        raw_current_a: -0.002,
        baseline_current_a: -0.0002,
        corrected_current_a: -0.0018,
        baseline_slope: 0.0001,
        baseline_intercept: -0.0001,
      },
    ],
    dunn: {
      v_grid_anodic: [0.1, 0.5, 0.9],
      v_grid_cathodic: [0.1, 0.5, 0.9],
      k1_anodic: [0.01, 0.02, 0.015],
      k2_anodic: [0.002, 0.004, 0.003],
      r2_anodic: [0.99, 0.99, 0.99],
      k1_cathodic: [-0.01, -0.02, -0.015],
      k2_cathodic: [-0.002, -0.004, -0.003],
      r2_cathodic: [0.99, 0.99, 0.99],
      mean_r2: 0.994,
      contributions: [
        {
          scan_rate_v_s: 0.01,
          capacitive_pct: 48.5,
          diffusion_pct: 51.5,
          total_area: 1.0,
          capacitive_area: 0.485,
          i_total_anodic: [0.001, 0.003, 0.002],
          i_cap_anodic: [0.0005, 0.0012, 0.001],
          i_total_cathodic: [-0.001, -0.003, -0.002],
          i_cap_cathodic: [-0.0005, -0.0012, -0.001],
        },
      ],
      diagnostics: [],
    },
    kinetics: [
      {
        group: "A",
        recommended_model: "Laviron",
        b_anodic: {
          b: 0.72,
          a: 0.01,
          r_squared: 0.998,
          std_err: 0.01,
          log_v: [-2, -1],
          log_abs_ip: [-3, -2.28],
          fitted_log_ip: [-3, -2.28],
          residuals: [0, 0],
          regime: "Mixed",
        },
        b_cathodic: null,
        randles_anodic: {
          slope: 0.015,
          intercept: 0,
          r_squared: 0.997,
          diffusion_coeff_cm2_s: 5.2e-6,
          diffusion_coeff_m2_s: 5.2e-10,
          v_sqrt: [0.1, 0.3],
          ip_a: [0.0015, 0.0045],
          fitted_ip_a: [0.0015, 0.0045],
          residuals: [0, 0],
        },
        randles_cathodic: null,
        laviron: {
          alpha_a: 0.45,
          alpha_c: 0.45,
          alpha_avg: 0.45,
          e0_formal_v: 0.42,
          k0_s_inv: 0.18,
          r2_anodic: 0.999,
          r2_cathodic: 0.999,
          delta_ep_valid: true,
          min_delta_ep_mv: 210,
          required_delta_ep_mv: 200,
          ln_v: [-2, -1],
          epa_v: [0.52, 0.56],
          epc_v: [0.31, 0.27],
          fitted_epa_v: [0.52, 0.56],
          fitted_epc_v: [0.31, 0.27],
          diagnostics: [],
        },
        nicholson: {
          k0_cm_s: 1.2e-3,
          slope_psi_vs_inv_sqrt_v: 0.1,
          r_squared: 0.995,
          inv_sqrt_v: [3, 10],
          psi_values: [0.3, 1.0],
          delta_ep_mv: [120, 84],
          fitted_psi: [0.3, 1.0],
          diagnostics: [],
        },
        diagnostics: [],
      },
    ],
    trasatti: {
      q_total_c: 0.05,
      q_outer_c: 0.03,
      q_inner_c: 0.02,
      outer_pct: 60,
      inner_pct: 40,
      scan_rates_v_s: [0.01, 0.05],
      charges_c: [0.045, 0.035],
      fit_inv_q_vs_sqrt_v: { slope: 1, intercept: 20, r_squared: 0.99, std_err: 0, fitted_y: [22, 28], residuals: [0, 0] },
      fit_q_vs_inv_sqrt_v: { slope: 0.001, intercept: 0.03, r_squared: 0.99, std_err: 0, fitted_y: [0.045, 0.035], residuals: [0, 0] },
      diagnostics: [],
    },
    ecsa: {
      c_dl_f: 0.01,
      c_dl_f_cm2: 0.01,
      ecsa_cm2: 250,
      roughness_factor: 250,
      eval_potential_v: 0.5,
      specific_capacitance_f_cm2: 40e-6,
      scan_rates_v_s: [0.01, 0.05],
      half_delta_i_a: [0.0001, 0.0005],
      fit: { slope: 0.01, intercept: 0, r_squared: 1, std_err: 0, fitted_y: [0.0001, 0.0005], residuals: [0, 0] },
    },
    gcd: {
      segmentation_method: "current_step_first_principles",
      retention_base_mode: "max_first5",
      retention_base_cycle: 3,
      retention_base_q_mah_g: 27.2,
      cycles: gcdCycles,
      dqdv_curves: [
        {
          cycle: 1,
          charge_v: [0.2, 0.5, 0.8],
          charge_dq_dv: [10, 45, 12],
          discharge_v: [0.8, 0.5, 0.2],
          discharge_dq_dv: [-12, -44, -10],
          plateaus: [{ potential_v: 0.5, dq_dv_mah_g_v: 45, phase: "charge" }],
        },
      ],
      plateau_curves: [
        {
          cycle: 1,
          charge_q_mah_g: [0, 14, 27],
          charge_v: [0.0, 0.5, 1.0],
          discharge_q_mah_g: [0, 13, 27],
          discharge_v: [0.95, 0.48, 0.0],
        },
      ],
      diagnostics: [],
    },
    linKk: {
      freq_hz: [1000, 100, 10],
      z_fit_re: [10, 25, 45],
      z_fit_im: [-2, -18, -12],
      delta_re_pct: [0.1, -0.2, 0.15],
      delta_im_pct: [-0.1, 0.2, -0.05],
      rms_re_pct: 0.15,
      rms_im_pct: 0.12,
      max_residual_pct: 0.2,
      mu: 0.5,
      n_voigt_elements: 10,
      is_valid: true,
      diagnostics: [],
    },
    circuitFit: {
      circuit: "R0-p(Q1,R1-W1)",
      parameters: [{ name: "R0", value: 10, std_err: 0.1, unit: "Ω" }],
      chi_squared: 1e-4,
      rms_rel_error_pct: 0.25,
      iterations: 20,
      converged: true,
      freq_hz: [1000, 100, 10],
      z_fit_re: [10, 25, 45],
      z_fit_im: [-2, -18, -12],
      residual_re: [0, 0, 0],
      residual_im: [0, 0, 0],
      diagnostics: [],
    },
    drt: {
      r_inf_ohm: 10,
      tau_s: [1e-3, 1e-2, 1e-1],
      ln_tau: [-6.9, -4.6, -2.3],
      gamma_ohm: [1, 18, 2],
      peaks: [{ tau_s: 1e-2, freq_hz: 15.9, gamma_ohm: 18, resistance_ohm: 40 }],
      freq_hz: [1000, 100, 10],
      z_recon_re: [10, 25, 45],
      z_recon_im: [-2, -18, -12],
      rms_residual_pct: 0.3,
      lambda: 0.01,
      diagnostics: [],
    },
    lsv: {
      e_raw_v: [1.30, 1.40, 1.50],
      e_corrected_v: [1.29, 1.38, 1.46],
      current_density_ma_cm2: [1, 10, 50],
      overpotential_v: [0.06, 0.15, 0.23],
      log10_abs_j: [0, 1, 1.7],
      tafel_slope_mv_dec: 60.0,
      tafel_intercept_v: 0.06,
      tafel_r_squared: 0.999,
      tafel_fit_log_j: [0, 1.7],
      tafel_fit_eta_v: [0.06, 0.162],
      exchange_current_density_ma_cm2: 1e-3,
      eta_10_mv: 150,
      eta_100_mv: null,
      e_corr_v: null,
      polarization_resistance_ohm_cm2: null,
      j_corr_ma_cm2: null,
      diagnostics: [],
    },
    gitt: {
      pulses: [
        {
          pulse_index: 1,
          soc_pct: 25,
          tau_s: 600,
          delta_e_s_v: 0.03,
          delta_e_t_v: 0.05,
          ir_drop_v: 0.01,
          d_chem_cm2_s: 2.5e-10,
          e_ocv_end_v: 3.72,
          pulse_start_time_s: 50,
          pulse_end_time_s: 650,
          relax_end_time_s: 1850,
        },
        {
          pulse_index: 2,
          soc_pct: 50,
          tau_s: 600,
          delta_e_s_v: 0.03,
          delta_e_t_v: 0.05,
          ir_drop_v: 0.01,
          d_chem_cm2_s: 2.1e-10,
          e_ocv_end_v: 3.76,
          pulse_start_time_s: 1900,
          pulse_end_time_s: 2500,
          relax_end_time_s: 3700,
        },
      ],
      mean_d_chem_cm2_s: 2.3e-10,
      min_d_chem_cm2_s: 2.1e-10,
      max_d_chem_cm2_s: 2.5e-10,
      diagnostics: [],
    },
  };
}

const mockBode: EisBodeSpectrum = {
  freq_hz: [1000, 100, 10],
  z_re_ohm: [10, 25, 45],
  z_im_ohm: [-2, -18, -12],
  z_mag_ohm: [10.2, 30.8, 46.6],
  phase_deg: [-11.3, -35.8, -14.9],
};

describe("v1.1.0 Multi-View Plot Deck, Units, Theme Sync & Inspector", () => {
  const results = makeRichResults();
  const baseProps = {
    onChangeSubTab: vi.fn(),
    results,
    bodeSpectrum: mockBode,
    traces: [{ id: "t1", label: "Trace 1", x: [0, 1, 2], y: [0, 0.5, 1] }],
    xCol: "e_we_v",
    yCol: "current_a",
    onChangeAxes: vi.fn(),
    displayUnits: DEFAULT_DISPLAY_UNITS,
    onChangeDisplayUnits: vi.fn(),
    renderMeta: { original: 200, rendered: 200, strategy: "full" },
    peakGroup: "B" as const,
    onChangePeakGroup: vi.fn(),
    onClearPeaks: vi.fn(),
    onDeletePeak: vi.fn(),
    onPickPoint: vi.fn(),
    onPickLine: vi.fn(),
    onPickBox: vi.fn(),
    onOpenExport: vi.fn(),
  };

  it("renders all 7 GCD sub-tabs including full 30-cycle table without 20-row truncation", () => {
    const ds = makeMockDataset("gcd_demo", "GCD");
    const subTabs = ["raw", "cycling", "ir_drop", "plateaus", "dqdv", "ragone", "table"];
    for (const st of subTabs) {
      const html = renderToStaticMarkup(
        <I18nProvider>
          <ThemeProvider>
            <PlotDeck
              {...baseProps}
              analysisTab="gcd"
              activeSubTab={st}
              activeDataset={ds}
            />
          </ThemeProvider>
        </I18nProvider>
      );
      expect(html).toContain('role="tablist"');
      if (st === "table") {
        // Must contain cycle 30 (proving zero 20-row truncation!)
        expect(html).toContain(">30<");
        expect(html).toContain("30 / 30");
      } else {
        expect(html).toContain('data-echarts-renderer="canvas"');
      }
    }
  });

  it("renders all 6 CV sub-tabs including A/B/C peak group controls and Dunn/b/RS/Laviron/Trasatti views", () => {
    const ds = makeMockDataset("cv_demo", "CV");
    const subTabs = ["raw", "dunn", "b_value", "randles", "laviron_nicholson", "trasatti_ecsa"];
    for (const st of subTabs) {
      const html = renderToStaticMarkup(
        <I18nProvider>
          <ThemeProvider>
            <PlotDeck
              {...baseProps}
              analysisTab="cv"
              activeSubTab={st}
              activeDataset={ds}
            />
          </ThemeProvider>
        </I18nProvider>
      );
      expect(html).toContain('data-echarts-renderer="canvas"');
      if (st === "raw") {
        expect(html).toContain("Clear Peaks");
        expect(html).toContain("Potential (V)");
        expect(html).toContain("Current (mA)");
        expect(html).not.toContain("e_we_v vs current_a");
      }
      if (st === "dunn") {
        expect(html).toContain("cv-dunn-area-chart");
        expect(html).toContain("cv-dunn-k1k2-chart");
        expect(html).toContain("cv-dunn-bar-chart");
      }
    }
  });

  it("renders all EIS, LSV, and GITT analytical sub-tabs in ECharts canvas mode", () => {
    const cases: Array<["eis" | "lsv" | "transient", string, string]> = [
      ["eis", "nyquist", "eis-nyquist-chart"],
      ["eis", "bode", "eis-bode-chart"],
      ["eis", "linkk", "eis-linkk-chart"],
      ["eis", "drt", "eis-drt-chart"],
      ["lsv", "polarization", "lsv-polarization-chart"],
      ["lsv", "tafel", "lsv-tafel-chart"],
      ["transient", "pulses", "gitt-pulses-chart"],
      ["transient", "dchem", "gitt-dchem-chart"],
    ];
    for (const [mod, st, chartId] of cases) {
      const html = renderToStaticMarkup(
        <I18nProvider>
          <ThemeProvider>
            <PlotDeck
              {...baseProps}
              analysisTab={mod}
              activeSubTab={st}
              activeDataset={makeMockDataset(`${mod}_ds`, mod === "eis" ? "PEIS" : mod === "lsv" ? "LSV" : "GITT")}
            />
          </ThemeProvider>
        </I18nProvider>
      );
      expect(html).toContain(`data-chart-id="${chartId}"`);
      expect(html).toContain('data-echarts-renderer="canvas"');
    }
  });

  it("formats friendly physical axis labels across all 4 locales without raw internal column IDs", () => {
    for (const loc of SUPPORTED_LOCALES) {
      const dict = LOCALES[loc].dict;
      const t = (k: keyof typeof dict) => dict[k];
      const pot = getColumnDisplayLabel("e_we_v", DEFAULT_DISPLAY_UNITS, t);
      const cur = getColumnDisplayLabel("current_a", DEFAULT_DISPLAY_UNITS, t);
      const tim = getColumnDisplayLabel("time_s", DEFAULT_DISPLAY_UNITS, t);
      expect(pot).not.toContain("e_we_v");
      expect(pot).toContain("(V)");
      expect(cur).not.toContain("current_a");
      expect(cur).toContain("(mA)");
      expect(tim).not.toContain("time_s");
      expect(tim).toContain("(s)");
    }
  });

  it("synchronizes all 4 themes and all 4 locale CJK font stacks into ECharts options without CSS var()", () => {
    const modes: ThemeMode[] = ["pure-black", "pure-white", "hybrid", "custom"];
    for (const mode of modes) {
      const tokens = mode === "custom" ? THEME_PRESETS.hybrid : THEME_PRESETS[mode];
      for (const loc of SUPPORTED_LOCALES) {
        const fontStack = LOCALES[loc].fontStack;
        const opt = buildThemedOption(
          { xAxis: { type: "value", name: "X" }, yAxis: { type: "value", name: "Y" }, series: [] },
          tokens,
          fontStack,
          true
        );
        expect(opt.backgroundColor).toBe(tokens.plotBg);
        expect((opt.textStyle as { fontFamily?: string }).fontFamily).toBe(fontStack);
        expect((opt.textStyle as { fontFamily?: string }).fontFamily).not.toContain("var(");
      }
    }
  });

  it("renders applied_current_a (mA), dirty recompute banner, and retention mode selector", () => {
    const ds = makeMockDataset("gcd_1", "GCD", 7.5);
    const inspHtml = renderToStaticMarkup(
      <I18nProvider>
        <ThemeProvider>
          <InspectorPanel
            dataset={ds}
            results={results}
            paramsDirty={true}
            onUpdateMetadata={vi.fn()}
            onRecompute={vi.fn()}
          />
        </ThemeProvider>
      </I18nProvider>
    );
    expect(inspHtml).toContain("Applied Current (mA)");
    expect(inspHtml).toContain("Recompute Now");
    // Compact O(1) landmark summary shows latest cycle #30 without dumping all rows into Inspector DOM
    expect(inspHtml).toContain('data-testid="inspector-gcd-summary"');
    expect(inspHtml).toContain("(#30)");

    const wbHtml = renderToStaticMarkup(
      <I18nProvider>
        <ThemeProvider>
          <AnalysisWorkbench
            activeTab="gcd"
            onChangeTab={vi.fn()}
            activeDataset={ds}
            selectedCvCount={0}
            busy={false}
            results={results}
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
    expect(wbHtml).toContain("Max of First 5 Cycles");
    expect(wbHtml).toContain("Cycle 1");
    expect(wbHtml).toContain("Custom Cycle #");
  });
});
