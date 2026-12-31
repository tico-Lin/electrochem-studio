import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { CircuitNode } from "../utils/circuitAst";
import type {
  BatchExportReport,
  ChainAnalysisResult,
  ChainLoadResult,
  CircuitAstPayload,
  CircuitFitResult,
  ConnectionMode,
  CustomImportProfile,
  CvPeak,
  CvPeakSearchOptions,
  DatasetSummary,
  DownsampledSeries,
  DrtResult,
  DunnResult,
  EcsaResult,
  EisBodeSpectrum,
  EisCircuitRecommendation,
  EisInitialGuessResult,
  ExperimentChain,
  ExperimentSequence,
  ExportFormat,
  GcdAnalysisResult,
  GcdCycleIrProfile,
  GcdCycleMetrics,
  GittResult,
  GroupKineticsResult,
  HalConnectRequest,
  HalEnvironmentProbe,
  HalHubStatus,
  InstrumentBridgeStatus,
  InstrumentSessionStatus,
  LinKkResult,
  LiveMeasurementConfig,
  LogEntry,
  LsvTafelResult,
  MissingProjectFile,
  MpsTemplateSummary,
  OleComRegistrationResult,
  PhysicalMetadata,
  ProjectFile,
  ProjectLoadResult,
  PublicationPreset,
  RetentionBaseMode,
  SafetyCheckReport,
  TextPreview,
  TrasattiResult,
  UpdateCheckResult,
  UpdaterSettings,
  WatchFolderStatus,
  WysiwygFormat,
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
          "h5", "hdf5", "parquet", "nc", "ecproj",
        ],
      },
    ],
  });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function pickSingleDataFileNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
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
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
}

export async function pickProjectOpenNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [{ name: "ElectroChem Studio Project", extensions: ["ecproj"] }],
  });
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
}

export async function pickProjectSaveNative(defaultName = "workspace.ecproj"): Promise<string | null> {
  if (!isTauriRuntime()) return defaultName;
  const chosen = await save({
    defaultPath: defaultName,
    filters: [{ name: "ElectroChem Studio Project", extensions: ["ecproj"] }],
  });
  return chosen ?? null;
}

export async function pickRecipeOpenNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [{ name: "ElectroChem Recipe", extensions: ["json"] }],
  });
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
}

export async function pickRecipeSaveNative(
  defaultName = "experiment.ecrecipe.json"
): Promise<string | null> {
  if (!isTauriRuntime()) return defaultName;
  const chosen = await save({
    defaultPath: defaultName,
    filters: [{ name: "ElectroChem Recipe", extensions: ["json"] }],
  });
  return chosen ?? null;
}

export async function pickMpsFileNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [{ name: "BioLogic EC-Lab Setting File (.mps)", extensions: ["mps"] }],
  });
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
}

export async function pickDllFileNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [{ name: "BioLogic EClib64 DLL", extensions: ["dll"] }],
  });
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
}

export async function pickExeFileNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [{ name: "BioLogic EC-Lab Executable (EClab.exe)", extensions: ["exe"] }],
  });
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
}

export async function pickFolderNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    directory: true,
    multiple: false,
  });
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
}

export async function pickNoxFileNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [{ name: "Metrohm NOVA Procedure", extensions: ["nox"] }],
  });
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
}

export async function pickXmlFileNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [{ name: "HardwareSetup XML", extensions: ["xml"] }],
  });
  if (!selected) return null;
  return Array.isArray(selected) ? selected[0] ?? null : selected;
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
    prominenceFrac = 0.08,
    cycleByDataset?: Record<string, number>,
    opts?: CvPeakSearchOptions
  ): Promise<CvPeak[]> =>
    invoke("cv_auto_peaks_cmd", {
      datasetIds,
      cycleId,
      cycleByDataset: cycleByDataset ?? null,
      prominenceFrac,
      eMinV: opts?.e_min_v ?? null,
      eMaxV: opts?.e_max_v ?? null,
      minPeakDistanceMv: opts?.min_peak_distance_mv ?? null,
    }),

  cvPickPoint: (
    datasetId: string,
    targetV: number,
    targetI: number,
    group: string,
    cycleId?: number | null
  ): Promise<CvPeak | null> =>
    invoke("cv_pick_point_cmd", {
      datasetId,
      targetV,
      targetI,
      group,
      cycleId: cycleId ?? null,
    }),

  cvPickLine: (
    datasetIds: string[],
    x1: number,
    y1: number,
    x2: number,
    y2: number,
    group: string,
    cycleByDataset?: Record<string, number>
  ): Promise<CvPeak[]> =>
    invoke("cv_pick_line_cmd", {
      datasetIds,
      x1,
      y1,
      x2,
      y2,
      group,
      cycleByDataset: cycleByDataset ?? null,
    }),

  cvPickBox: (
    datasetIds: string[],
    xmin: number,
    xmax: number,
    ymin: number,
    ymax: number,
    group: string,
    cycleByDataset?: Record<string, number>
  ): Promise<CvPeak[]> =>
    invoke("cv_pick_box_cmd", {
      datasetIds,
      xmin,
      xmax,
      ymin,
      ymax,
      group,
      cycleByDataset: cycleByDataset ?? null,
    }),

  cvRunDunn: (
    datasetIds: string[],
    gridPoints = 200,
    smoothWindow = 11,
    cycleByDataset?: Record<string, number>
  ): Promise<DunnResult> =>
    invoke("cv_run_dunn_cmd", {
      datasetIds,
      gridPoints,
      smoothWindow,
      cycleByDataset: cycleByDataset ?? null,
    }),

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

  cvRunTrasatti: (
    datasetIds: string[],
    cycleByDataset?: Record<string, number>
  ): Promise<TrasattiResult> =>
    invoke("cv_run_trasatti_cmd", {
      datasetIds,
      cycleByDataset: cycleByDataset ?? null,
    }),

  cvRunEcsa: (
    datasetIds: string[],
    evalPotentialV: number | null,
    geometricAreaCm2: number,
    specificCapacitanceFCm2: number,
    cycleByDataset?: Record<string, number>
  ): Promise<EcsaResult> =>
    invoke("cv_run_ecsa_cmd", {
      datasetIds,
      evalPotentialV,
      geometricAreaCm2,
      specificCapacitanceFCm2,
      cycleByDataset: cycleByDataset ?? null,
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

  eisParseCircuit: (circuitExpr: string): Promise<CircuitAstPayload> =>
    invoke("eis_parse_circuit_cmd", { circuitExpr }),

  eisFormatCircuit: (ast: CircuitNode): Promise<string> =>
    invoke("eis_format_circuit_cmd", { ast }),

  eisRecommendCircuit: (datasetId: string): Promise<EisCircuitRecommendation> =>
    invoke("eis_recommend_circuit_cmd", { datasetId }),

  eisEstimateGuess: (
    datasetId: string,
    circuitExpr: string
  ): Promise<EisInitialGuessResult> =>
    invoke("eis_estimate_guess_cmd", { datasetId, circuitExpr }),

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

  exportBatch: (
    datasetIds: string[],
    outputDir: string,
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
  ): Promise<BatchExportReport> =>
    invoke("export_batch_cmd", { datasetIds, outputDir, options }),

  saveWysiwygExport: (
    targetPath: string,
    format: WysiwygFormat,
    svgMarkup: string | null,
    pngBase64: string | null,
    title: string | null
  ): Promise<string> =>
    invoke("save_wysiwyg_export_cmd", {
      targetPath,
      format,
      svgMarkup,
      pngBase64,
      title,
    }),

  saveProject: (targetPath: string, project: ProjectFile): Promise<string> =>
    invoke("save_project_cmd", { targetPath, project }),

  loadProject: (path: string): Promise<ProjectLoadResult> =>
    invoke("load_project_cmd", { path }),

  relocateProjectFile: (
    missing: MissingProjectFile,
    newPath: string
  ): Promise<DatasetSummary> =>
    invoke("relocate_project_file_cmd", { missing, newPath }),

  // --- Watch Folder & Metrohm Autolab SDK / Mock Simulator ---

  watchFolderStatus: (): Promise<WatchFolderStatus> =>
    invoke("watch_folder_status_cmd"),

  watchFolderStart: (folderPath: string): Promise<WatchFolderStatus> =>
    invoke("watch_folder_start_cmd", { folderPath }),

  watchFolderStop: (): Promise<WatchFolderStatus> =>
    invoke("watch_folder_stop_cmd"),

  instrumentProbeSdk: (customPath?: string | null): Promise<InstrumentBridgeStatus> =>
    invoke("instrument_probe_sdk_cmd", { customPath: customPath ?? null }),

  instrumentStatus: (): Promise<InstrumentSessionStatus> =>
    invoke("instrument_status_cmd"),

  instrumentConnect: (
    mode: ConnectionMode,
    customSdkPath?: string | null
  ): Promise<InstrumentSessionStatus> =>
    invoke("instrument_connect_cmd", { mode, customSdkPath: customSdkPath ?? null }),

  instrumentDisconnect: (): Promise<InstrumentSessionStatus> =>
    invoke("instrument_disconnect_cmd"),

  instrumentStartMeasurement: (
    config: LiveMeasurementConfig
  ): Promise<InstrumentSessionStatus> =>
    invoke("instrument_start_measurement_cmd", { config }),

  instrumentStopMeasurement: (): Promise<InstrumentSessionStatus> =>
    invoke("instrument_stop_measurement_cmd"),

  // --- Universal Open Instrument Hub (HAL) ---

  halProbeDrivers: (opts?: {
    eclabPath?: string | null;
    eclibDllPath?: string | null;
    autolabSdkPath?: string | null;
    pluginDir?: string | null;
    forceRefresh?: boolean;
  }): Promise<HalEnvironmentProbe> =>
    invoke("hal_probe_drivers_cmd", {
      eclabPath: opts?.eclabPath ?? null,
      eclibDllPath: opts?.eclibDllPath ?? null,
      autolabSdkPath: opts?.autolabSdkPath ?? null,
      pluginDir: opts?.pluginDir ?? null,
      forceRefresh: opts?.forceRefresh ?? false,
    }),

  halStatus: (): Promise<HalHubStatus> => invoke("hal_status_cmd"),

  halConnect: (request: HalConnectRequest): Promise<HalHubStatus> =>
    invoke("hal_connect_cmd", { request }),

  halDisconnect: (): Promise<HalHubStatus> => invoke("hal_disconnect_cmd"),

  halPreflightCheck: (
    channelId: number,
    sequence: ExperimentSequence
  ): Promise<SafetyCheckReport> =>
    invoke("hal_preflight_check_cmd", { channelId, sequence }),

  halStartSequence: (opts: {
    channelId: number;
    sequence: ExperimentSequence;
    olecomExportDir?: string | null;
    autolabNoxPath?: string | null;
    autolabHwSetupPath?: string | null;
    customFilePrefix?: string | null;
    allowEisOverride?: boolean;
  }): Promise<HalHubStatus> =>
    invoke("hal_start_sequence_cmd", {
      channelId: opts.channelId,
      sequence: opts.sequence,
      olecomExportDir: opts.olecomExportDir ?? null,
      autolabNoxPath: opts.autolabNoxPath ?? null,
      autolabHwSetupPath: opts.autolabHwSetupPath ?? null,
      customFilePrefix: opts.customFilePrefix ?? null,
      allowEisOverride: opts.allowEisOverride ?? false,
    }),

  halStopChannel: (channelId: number): Promise<HalHubStatus> =>
    invoke("hal_stop_channel_cmd", { channelId }),

  halEstop: (reason?: string | null): Promise<HalHubStatus> =>
    invoke("hal_estop_cmd", { reason: reason ?? null }),

  halResetEstop: (): Promise<HalHubStatus> => invoke("hal_reset_estop_cmd"),

  halBuiltinRecipes: (): Promise<ExperimentSequence[]> =>
    invoke("hal_builtin_recipes_cmd"),

  halSaveRecipe: (targetPath: string, sequence: ExperimentSequence): Promise<string> =>
    invoke("hal_save_recipe_cmd", { targetPath, sequence }),

  halLoadRecipe: (path: string): Promise<ExperimentSequence> =>
    invoke("hal_load_recipe_cmd", { path }),

  halInspectMpsTemplate: (path: string): Promise<MpsTemplateSummary> =>
    invoke("hal_inspect_mps_template_cmd", { path }),

  registerBiologicOlecom: (
    eclabExePath: string,
    unregister = false
  ): Promise<OleComRegistrationResult> =>
    invoke("register_biologic_olecom_cmd", { eclabExePath, unregister }),

  openPathInExplorer: (path: string): Promise<string> =>
    invoke("open_path_in_explorer_cmd", { path }),

  // --- Diagnostic & Performance Telemetry Logger ---

  getAppLogs: (): Promise<LogEntry[]> => invoke("get_app_logs_cmd"),

  clearAppLogs: (): Promise<boolean> => invoke("clear_app_logs_cmd"),

  exportAppLogs: (targetPath: string): Promise<string> =>
    invoke("export_app_logs_cmd", { targetPath }),

  // --- BioLogic .mps Experiment Chain & Coherent Analysis ---

  loadMpsChain: (mpsPath: string): Promise<ChainLoadResult> =>
    invoke("load_mps_chain_cmd", { mpsPath }),

  listExperimentChains: (): Promise<ExperimentChain[]> =>
    invoke("list_experiment_chains_cmd"),

  analyzeExperimentChain: (chainId: string, runCnls = true): Promise<ChainAnalysisResult> =>
    invoke("analyze_experiment_chain_cmd", { chainId, runCnls }),

  applyChainRs: (
    chainId: string,
    targetDatasetId: string | null,
    rsOhm: number
  ): Promise<DatasetSummary[]> =>
    invoke("apply_chain_rs_cmd", { chainId, targetDatasetId, rsOhm }),

  // --- GitHub Auto-Updater ---

  updaterGetSettings: (): Promise<UpdaterSettings> =>
    invoke("updater_get_settings_cmd"),

  updaterSaveSettings: (
    token: string | null,
    clearToken: boolean,
    autoCheckOnStartup: boolean
  ): Promise<UpdaterSettings> =>
    invoke("updater_save_settings_cmd", { token, clearToken, autoCheckOnStartup }),

  updaterCheck: (): Promise<UpdateCheckResult> => invoke("updater_check_cmd"),

  updaterDownloadInstaller: (
    url: string,
    apiAssetUrl: string | null,
    expectedSha256: string | null,
    targetPath: string
  ): Promise<string> =>
    invoke("updater_download_installer_cmd", {
      url,
      apiAssetUrl,
      expectedSha256,
      targetPath,
    }),

  updaterDownloadAndApplySilent: (opts: {
    url: string;
    apiAssetUrl: string | null;
    expectedSha256: string | null;
    sha256sumsUrl: string | null;
    assetName: string | null;
  }): Promise<boolean> =>
    invoke("updater_download_and_apply_silent_cmd", {
      url: opts.url,
      apiAssetUrl: opts.apiAssetUrl,
      expectedSha256: opts.expectedSha256,
      sha256sumsUrl: opts.sha256sumsUrl,
      assetName: opts.assetName,
    }),

  updaterInstallInPlace: (manifestUrl: string): Promise<boolean> =>
    invoke("updater_install_in_place_cmd", { manifestUrl }),

  updaterOpenUrl: (url: string): Promise<boolean> =>
    invoke("updater_open_url_cmd", { url }),
};

export async function pickLogSaveNative(defaultName = "electrochem-studio-diagnostic.log"): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await save({
    defaultPath: defaultName,
    filters: [{ name: "Diagnostic Log", extensions: ["log", "txt"] }],
  });
  return typeof selected === "string" ? selected : null;
}

export async function pickInstallerSaveNative(
  defaultName = "ElectroChem.Studio_latest_x64-setup.exe"
): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await save({
    defaultPath: defaultName,
    filters: [{ name: "Windows Installer", extensions: ["exe", "msi"] }],
  });
  return typeof selected === "string" ? selected : null;
}

