import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  CircuitFitResult,
  CustomImportProfile,
  CvPeak,
  DatasetSummary,
  DownsampledSeries,
  DrtResult,
  DunnResult,
  EcsaResult,
  EisBodeSpectrum,
  ExportFormat,
  GcdAnalysisResult,
  GcdCycleIrProfile,
  GcdCycleMetrics,
  GittResult,
  GroupKineticsResult,
  LinKkResult,
  LsvTafelResult,
  PhysicalMetadata,
  PublicationPreset,
  RetentionBaseMode,
  TextPreview,
  TrasattiResult,
} from "../types/electrochem";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function pickFilesNative(): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  const selected = await open({
    multiple: true,
    filters: [
      {
        name: "Electrochemistry Files",
        extensions: [
          "mpr", "mps", "mpt", "mpl", "dta", "txt", "bin", "nox", "pssession",
          "idf", "ism", "z", "z60", "nda", "ndax", "res", "xlsx", "csv", "tsv",
          "h5", "hdf5", "parquet", "nc",
        ],
      },
    ],
  });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function pickSavePathNative(defaultName: string, ext: string): Promise<string | null> {
  if (!isTauriRuntime()) return defaultName;
  const chosen = await save({
    defaultPath: defaultName,
    filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
  });
  return chosen ?? null;
}

export const backend = {
  loadFile: (path: string, profile?: CustomImportProfile): Promise<DatasetSummary> =>
    invoke("load_file_cmd", { path, profile: profile ?? null }),

  inspectTextPreview: (path: string): Promise<TextPreview> =>
    invoke("inspect_text_preview_cmd", { path }),

  loadDemoWorkspace: (): Promise<DatasetSummary[]> =>
    invoke("load_demo_workspace_cmd"),

  listDatasets: (): Promise<DatasetSummary[]> =>
    invoke("list_datasets_cmd"),

  removeDataset: (id: string): Promise<boolean> =>
    invoke("remove_dataset_cmd", { id }),

  updateMetadata: (id: string, metadata: PhysicalMetadata): Promise<DatasetSummary> =>
    invoke("update_metadata_cmd", { id, metadata }),

  getPlotSeries: (
    id: string,
    xCol: string,
    yCol: string,
    cycleId: number | null,
    targetPoints = 4000
  ): Promise<DownsampledSeries> =>
    invoke("get_plot_series_cmd", {
      id,
      xCol,
      yCol,
      cycleId,
      targetPoints,
    }),

  cvAutoPeaks: (
    datasetIds: string[],
    cycleId: number | null,
    prominenceFrac = 0.08
  ): Promise<CvPeak[]> =>
    invoke("cv_auto_peaks_cmd", { datasetIds, cycleId, prominenceFrac }),

  cvPickPoint: (
    datasetId: string,
    targetV: number,
    targetI: number,
    group: string
  ): Promise<CvPeak | null> =>
    invoke("cv_pick_point_cmd", { datasetId, targetV, targetI, group }),

  cvPickLine: (
    datasetIds: string[],
    x1: number,
    y1: number,
    x2: number,
    y2: number,
    group: string
  ): Promise<CvPeak[]> =>
    invoke("cv_pick_line_cmd", { datasetIds, x1, y1, x2, y2, group }),

  cvPickBox: (
    datasetIds: string[],
    xmin: number,
    xmax: number,
    ymin: number,
    ymax: number,
    group: string
  ): Promise<CvPeak[]> =>
    invoke("cv_pick_box_cmd", { datasetIds, xmin, xmax, ymin, ymax, group }),

  cvRunDunn: (
    datasetIds: string[],
    gridPoints = 200,
    smoothWindow = 11
  ): Promise<DunnResult> =>
    invoke("cv_run_dunn_cmd", { datasetIds, gridPoints, smoothWindow }),

  cvRunKinetics: (
    peaks: CvPeak[],
    params: {
      n_electrons: number;
      temperature_k: number;
      electrode_area_cm2: number;
      concentration_mol_cm3: number;
      diffusion_coeff_cm2_s: number | null;
      use_baseline_corrected: boolean;
    }
  ): Promise<GroupKineticsResult[]> =>
    invoke("cv_run_kinetics_cmd", { peaks, params }),

  cvRunTrasatti: (datasetIds: string[]): Promise<TrasattiResult> =>
    invoke("cv_run_trasatti_cmd", { datasetIds }),

  cvRunEcsa: (
    datasetIds: string[],
    evalPotentialV: number | null,
    geometricAreaCm2: number,
    specificCapacitanceFCm2: number
  ): Promise<EcsaResult> =>
    invoke("cv_run_ecsa_cmd", {
      datasetIds,
      evalPotentialV,
      geometricAreaCm2,
      specificCapacitanceFCm2,
    }),

  gcdAnalyze: (
    datasetId: string,
    params: {
      active_mass_g: number;
      electrode_area_cm2: number;
      applied_current_a: number | null;
      ir_drop_mode: "Auto" | "ForcedLinear" | "Traditional";
      dqdv_smooth_window: number;
      dqdv_poly_order: number;
      retention_base_mode: RetentionBaseMode;
      retention_custom_cycle: number | null;
    }
  ): Promise<GcdAnalysisResult> =>
    invoke("gcd_analyze_cmd", { datasetId, params }),

  getGcdCycleIrProfile: (
    datasetId: string,
    cycleMetrics: GcdCycleMetrics
  ): Promise<GcdCycleIrProfile> =>
    invoke("get_gcd_cycle_ir_profile_cmd", { datasetId, cycleMetrics }),

  getEisBode: (datasetId: string): Promise<EisBodeSpectrum> =>
    invoke("get_eis_bode_cmd", { datasetId }),

  eisLinKk: (datasetId: string, nVoigt: number | null, lambda = 1e-6): Promise<LinKkResult> =>
    invoke("eis_lin_kk_cmd", { datasetId, nVoigt, lambda }),

  eisFitCircuit: (
    datasetId: string,
    circuitExpr: string,
    initialGuess?: number[]
  ): Promise<CircuitFitResult> =>
    invoke("eis_fit_circuit_cmd", {
      datasetId,
      circuitExpr,
      initialGuess: initialGuess ?? null,
    }),

  eisDrt: (datasetId: string, nTau = 60, lambda = 1e-2): Promise<DrtResult> =>
    invoke("eis_drt_cmd", { datasetId, nTau, lambda }),

  eisMottSchottky: (
    datasetId: string,
    params: {
      frequency_hz: number;
      electrode_area_cm2: number;
      relative_permittivity: number;
      temperature_k: number;
      fit_v_min: number | null;
      fit_v_max: number | null;
    }
  ): Promise<unknown> => invoke("eis_mott_schottky_cmd", { datasetId, params }),

  lsvTafel: (
    datasetId: string,
    params: {
      electrode_area_cm2: number;
      uncompensated_r_ohm: number;
      ir_compensation_fraction: number;
      equilibrium_potential_v: number;
      tafel_j_min_ma_cm2: number | null;
      tafel_j_max_ma_cm2: number | null;
    }
  ): Promise<LsvTafelResult> =>
    invoke("lsv_tafel_cmd", { datasetId, params }),

  transientGitt: (
    datasetId: string,
    params: {
      active_mass_g: number;
      molar_volume_cm3_mol: number;
      molar_mass_g_mol: number;
      electrode_area_cm2: number;
      pulse_threshold_frac: number;
    }
  ): Promise<GittResult> =>
    invoke("transient_gitt_cmd", { datasetId, params }),

  transientPitt: (datasetId: string, diffusionLengthCm: number): Promise<unknown> =>
    invoke("transient_pitt_cmd", { datasetId, diffusionLengthCm }),

  transientCaOcv: (
    datasetId: string,
    params: {
      n_electrons: number;
      electrode_area_cm2: number;
      concentration_mol_cm3: number;
    }
  ): Promise<unknown> => invoke("transient_ca_ocv_cmd", { datasetId, params }),

  exportDataset: (
    datasetId: string,
    targetPath: string,
    options: {
      format: ExportFormat;
      delimiter: string | null;
      precision: number;
      x_col: string | null;
      y_col: string | null;
      title: string | null;
      publication_preset: PublicationPreset;
      analysis_module: string | null;
      analysis_json: unknown | null;
    }
  ): Promise<string> =>
    invoke("export_dataset_cmd", { datasetId, targetPath, options }),
};
