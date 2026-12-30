export type Technique =
  | "CV"
  | "LSV"
  | "GCD"
  | "PEIS"
  | "GEIS"
  | "ZIR"
  | "GITT"
  | "PITT"
  | "CA"
  | "CP"
  | "OCV"
  | "MottSchottky"
  | "Generic";

export type SegmentPhase =
  | "Charge"
  | "Discharge"
  | "Anodic"
  | "Cathodic"
  | "Rest"
  | "Pulse"
  | "Relaxation"
  | "ImpedanceSweep"
  | "Unknown";

export interface SegmentIndex {
  start_idx: number;
  end_idx: number;
  cycle_id: number;
  phase: SegmentPhase;
  step_id: number;
}

export type ParamSource =
  | "NativeHeader"
  | "CompanionMps"
  | "SignalInferred"
  | "LinkedTechnique"
  | "UserOverride";

export interface ModuloBatStep {
  step_index: number;
  ctrl_type: string;
  ctrl1_val: number | null;
  ctrl1_unit: string | null;
  current_a: number | null;
  lim1_type: string | null;
  lim1_val: number | null;
  lim1_unit: string | null;
  cutoff_v: number | null;
  ctrl_repeat: number | null;
}

export interface PhysicalMetadata {
  active_mass_g: number | null;
  electrode_area_cm2: number | null;
  reference_electrode: string | null;
  ref_potential_vs_she_v: number | null;
  electrolyte: string | null;
  scan_rate_v_s: number | null;
  applied_current_a: number | null;
  uncompensated_r_ohm: number | null;
  temperature_k: number | null;
  potential_min_v?: number | null;
  potential_max_v?: number | null;
  eis_freq_min_hz?: number | null;
  eis_freq_max_hz?: number | null;
  eis_amplitude_v?: number | null;
  ir_comp_pct?: number | null;
  ir_comp_r_ohm?: number | null;
  ir_comp_method?: string | null;
  i_range?: string | null;
  bandwidth?: string | null;
  drift_correction?: boolean | null;
  target_cycles?: number | null;
  modulo_bat_steps?: ModuloBatStep[];
  param_sources?: Record<string, ParamSource>;
  technique: Technique;
  instrument: string;
  source_format: string;
  source_sha256: string;
  timestamp_iso8601: string;
  comments: string | null;
  raw_header: string | null;
  extra: Record<string, string>;
}

export interface DisplayUnitPrefs {
  current_unit: "A" | "mA" | "uA" | "nA" | "mA/cm2" | "A/g";
  potential_unit: "V" | "mV";
  scan_rate_unit: "V/s" | "mV/s";
  capacity_unit: "mAh/g" | "mAh/cm2" | "mAh" | "C/g";
  capacitance_unit: "F/g" | "F/cm2" | "mF/cm2" | "F";
  time_unit: "s" | "min" | "h";
}

export interface DatasetSummary {
  id: string;
  name: string;
  source_path: string | null;
  paired_mps_path: string | null;
  linked_files: string[];
  row_count: number;
  available_columns: string[];
  default_x_col: string;
  default_y_col: string;
  segments: SegmentIndex[];
  cycles: number[];
  metadata: PhysicalMetadata;
  display_units: DisplayUnitPrefs;
  warnings: string[];
  ingest_diagnostics?: Diagnostic[];
}

export interface DownsampledSeries {
  x: number[];
  y: number[];
  original_count: number;
  rendered_count: number;
  strategy: string;
}

export interface Diagnostic {
  code: string;
  severity: "Info" | "Warning" | "Error";
  message: string;
  params?: Record<string, unknown>;
}

export interface CvPeak {
  curve_id: string;
  scan_rate_v_s: number;
  cycle_number?: number | null;
  group: string;
  polarity: "Anodic" | "Cathodic";
  potential_v: number;
  raw_current_a: number;
  baseline_current_a: number;
  corrected_current_a: number;
  baseline_slope: number;
  baseline_intercept: number;
}

export interface CvPeakSearchOptions {
  prominence_frac?: number;
  e_min_v?: number | null;
  e_max_v?: number | null;
  min_peak_distance_mv?: number | null;
}

export interface DunnScanContribution {
  scan_rate_v_s: number;
  capacitive_pct: number;
  diffusion_pct: number;
  total_area: number;
  capacitive_area: number;
  i_total_anodic: number[];
  i_cap_anodic: number[];
  i_total_cathodic: number[];
  i_cap_cathodic: number[];
}

export interface DunnResult {
  v_grid_anodic: number[];
  v_grid_cathodic: number[];
  k1_anodic: number[];
  k2_anodic: number[];
  r2_anodic: number[];
  k1_cathodic: number[];
  k2_cathodic: number[];
  r2_cathodic: number[];
  mean_r2: number;
  contributions: DunnScanContribution[];
  diagnostics: Diagnostic[];
}

export interface BValueFit {
  b: number;
  a: number;
  r_squared: number;
  std_err: number;
  log_v: number[];
  log_abs_ip: number[];
  fitted_log_ip: number[];
  residuals: number[];
  regime: string;
}

export interface RandlesSevcikFit {
  slope: number;
  intercept: number;
  r_squared: number;
  diffusion_coeff_cm2_s: number;
  diffusion_coeff_m2_s: number;
  v_sqrt: number[];
  ip_a: number[];
  fitted_ip_a: number[];
  residuals: number[];
}

export interface LavironResult {
  alpha_a: number;
  alpha_c: number;
  alpha_avg: number;
  e0_formal_v: number;
  k0_s_inv: number;
  r2_anodic: number;
  r2_cathodic: number;
  delta_ep_valid: boolean;
  min_delta_ep_mv: number;
  required_delta_ep_mv: number;
  ln_v: number[];
  epa_v: number[];
  epc_v: number[];
  fitted_epa_v: number[];
  fitted_epc_v: number[];
  diagnostics: Diagnostic[];
}

export interface NicholsonResult {
  k0_cm_s: number;
  slope_psi_vs_inv_sqrt_v: number;
  r_squared: number;
  inv_sqrt_v: number[];
  psi_values: number[];
  delta_ep_mv: number[];
  fitted_psi: number[];
  diagnostics: Diagnostic[];
}

export interface GroupKineticsResult {
  group: string;
  recommended_model: "Laviron" | "Nicholson";
  b_anodic: BValueFit | null;
  b_cathodic: BValueFit | null;
  randles_anodic: RandlesSevcikFit | null;
  randles_cathodic: RandlesSevcikFit | null;
  laviron: LavironResult | null;
  nicholson: NicholsonResult | null;
  diagnostics: Diagnostic[];
}

export interface LinearFit {
  slope: number;
  intercept: number;
  r_squared: number;
  std_err: number;
  fitted_y: number[];
  residuals: number[];
}

export interface TrasattiResult {
  q_total_c: number;
  q_outer_c: number;
  q_inner_c: number;
  outer_pct: number;
  inner_pct: number;
  fit_inv_q_vs_sqrt_v?: LinearFit;
  fit_q_vs_inv_sqrt_v?: LinearFit;
  scan_rates_v_s: number[];
  charges_c: number[];
  diagnostics: Diagnostic[];
}

export interface EcsaResult {
  c_dl_f: number;
  c_dl_f_cm2: number;
  ecsa_cm2: number;
  roughness_factor: number;
  eval_potential_v: number;
  specific_capacitance_f_cm2: number;
  scan_rates_v_s?: number[];
  half_delta_i_a?: number[];
  fit?: LinearFit;
}

export type RetentionBaseMode = "cycle1" | "max_first5" | "custom_cycle";

export interface GcdCycleMetrics {
  cycle: number;
  start_idx: number;
  peak_idx: number;
  valley_idx: number;
  dt_charge_s: number;
  dt_discharge_s: number;
  applied_current_a: number;
  v_peak_v: number;
  v_valley_v: number;
  v_extrap_v: number;
  ir_drop_v: number;
  ir_fit_r2: number;
  ir_fit_slope: number;
  ir_fit_intercept: number;
  ir_fit_start_idx: number;
  ir_fit_end_idx: number;
  ir_mode_used: string;
  esr_ohm: number;
  mean_r_we_ohm: number | null;
  c_mass_linear_f_g: number;
  c_mass_iec_f_g: number;
  c_area_linear_f_cm2: number;
  c_area_iec_f_cm2: number;
  q_discharge_mah_g: number;
  q_discharge_mah_cm2: number;
  q_charge_mah_g: number;
  q_charge_mah_cm2?: number;
  coulombic_efficiency_pct: number;
  energy_efficiency_pct: number;
  energy_wh_kg: number;
  power_w_kg: number;
  energy_uwh_cm2?: number;
  power_mw_cm2?: number;
  retention_pct: number;
}

export type GcdNormBasis = "mass" | "area";

export interface DqDvCurve {
  cycle: number;
  charge_v: number[];
  charge_dq_dv: number[];
  discharge_v: number[];
  discharge_dq_dv: number[];
  charge_dq_dv_mah_cm2_v?: number[];
  discharge_dq_dv_mah_cm2_v?: number[];
  plateaus: {
    potential_v: number;
    dq_dv_mah_g_v: number;
    dq_dv_mah_cm2_v?: number;
    phase: string;
  }[];
}

export interface GcdPlateauCurve {
  cycle: number;
  charge_q_mah_g: number[];
  charge_v: number[];
  discharge_q_mah_g: number[];
  discharge_v: number[];
  charge_q_mah_cm2?: number[];
  discharge_q_mah_cm2?: number[];
}

export interface GcdCycleIrProfile {
  cycle: number;
  t_peak_s: number;
  v_peak_v: number;
  v_extrap_v: number;
  t_fit_start_s: number;
  t_fit_end_s: number;
  ir_fit_slope: number;
  ir_fit_intercept: number;
  ir_fit_r2: number;
  ir_drop_v: number;
  esr_ohm: number;
  ir_mode_used: string;
  time_s: number[];
  voltage_v: number[];
}

export interface RateCapabilityStep {
  step_index: number;
  start_cycle: number;
  end_cycle: number;
  cycle_count: number;
  mean_current_a: number;
  rate_a_g: number;
  rate_ma_cm2: number;
  mean_c_linear_f_g: number;
  mean_c_iec_f_g: number;
  mean_c_linear_f_cm2?: number;
  mean_c_iec_f_cm2?: number;
  mean_q_discharge_mah_g: number;
  mean_q_discharge_mah_cm2?: number;
  mean_ce_pct: number;
  recovery_pct: number | null;
}

export interface GcdAnalysisResult {
  segmentation_method: string;
  retention_base_mode: RetentionBaseMode;
  retention_base_cycle: number;
  retention_base_q_mah_g: number;
  retention_base_q_mah_cm2?: number;
  active_mass_g?: number;
  electrode_area_cm2?: number;
  cycles: GcdCycleMetrics[];
  rate_steps?: RateCapabilityStep[];
  dqdv_curves: DqDvCurve[];
  plateau_curves: GcdPlateauCurve[];
  diagnostics: Diagnostic[];
}

export interface EisBodeSpectrum {
  freq_hz: number[];
  z_re_ohm: number[];
  z_im_ohm: number[];
  z_mag_ohm: number[];
  phase_deg: number[];
}

export interface LinKkResult {
  freq_hz: number[];
  z_fit_re: number[];
  z_fit_im: number[];
  delta_re_pct: number[];
  delta_im_pct: number[];
  rms_re_pct: number;
  rms_im_pct: number;
  max_residual_pct: number;
  mu: number;
  n_voigt_elements: number;
  is_valid: boolean;
  diagnostics: Diagnostic[];
}

export interface FittedParameter {
  name: string;
  value: number;
  std_err: number;
  unit: string;
}

export interface CircuitFitResult {
  circuit: string;
  parameters: FittedParameter[];
  chi_squared: number;
  rms_rel_error_pct: number;
  iterations: number;
  converged: boolean;
  freq_hz: number[];
  z_fit_re: number[];
  z_fit_im: number[];
  residual_re: number[];
  residual_im: number[];
  diagnostics: Diagnostic[];
}

export interface DrtPeak {
  tau_s: number;
  freq_hz: number;
  gamma_ohm: number;
  resistance_ohm: number;
  is_boundary_artifact?: boolean;
}

export interface DrtResult {
  r_inf_ohm: number;
  tau_s: number[];
  ln_tau: number[];
  gamma_ohm: number[];
  peaks: DrtPeak[];
  effective_peak_count?: number;
  inductive_points_filtered?: number;
  freq_hz: number[];
  z_recon_re: number[];
  z_recon_im: number[];
  rms_residual_pct: number;
  lambda: number;
  diagnostics: Diagnostic[];
}

export interface LsvTafelResult {
  e_raw_v: number[];
  e_corrected_v: number[];
  current_density_ma_cm2: number[];
  overpotential_v: number[];
  log10_abs_j: number[];
  tafel_slope_mv_dec: number;
  tafel_intercept_v: number;
  tafel_r_squared: number;
  tafel_fit_log_j: number[];
  tafel_fit_eta_v: number[];
  exchange_current_density_ma_cm2: number;
  eta_10_mv: number | null;
  eta_100_mv: number | null;
  e_corr_v: number | null;
  polarization_resistance_ohm_cm2: number | null;
  j_corr_ma_cm2: number | null;
  diagnostics: Diagnostic[];
}

export interface GittPulseMetric {
  pulse_index: number;
  soc_pct: number;
  tau_s: number;
  delta_e_s_v: number;
  delta_e_t_v: number;
  ir_drop_v: number;
  d_chem_cm2_s: number;
  e_ocv_end_v: number;
  pulse_start_idx?: number;
  pulse_end_idx?: number;
  relax_end_idx?: number;
  pulse_start_time_s?: number;
  pulse_end_time_s?: number;
  relax_end_time_s?: number;
}

export interface GittResult {
  pulses: GittPulseMetric[];
  mean_d_chem_cm2_s: number;
  min_d_chem_cm2_s: number;
  max_d_chem_cm2_s: number;
  diagnostics: Diagnostic[];
}

export interface CustomImportProfile {
  profile_name: string;
  delimiter: string | null;
  decimal_separator: string | null;
  encoding: string | null;
  skip_lines: number | null;
  has_header: boolean;
  hdf5_group_path: string | null;
  column_mapping: Record<string, string>;
  unit_scales: Record<string, number>;
  technique_override: Technique | null;
  active_mass_g: number | null;
  electrode_area_cm2: number | null;
  scan_rate_v_s: number | null;
}

export interface TextPreview {
  detected_encoding: string;
  detected_delimiter: string;
  detected_decimal: string;
  suggested_skip_lines: number;
  headers: string[];
  sample_rows: string[][];
  raw_lines: string[];
}

export type ExportFormat =
  | "Txt"
  | "Csv"
  | "Tsv"
  | "OriginTsv"
  | "OriginOpjuScript"
  | "BioLogicMpt"
  | "ZViewZ"
  | "Hdf5Fair"
  | "Parquet"
  | "NetCdf4"
  | "MatlabV5"
  | "MatlabV73"
  | "ExcelXlsx"
  | "OriginXlsx"
  | "Svg"
  | "Pdf"
  | "Eps"
  | "Png600"
  | "Tiff600"
  | "HtmlReport"
  | "FairJson"
  | "FairYaml";

export type PublicationPreset = "OriginClassic" | "NatureScience" | "Acs";

export interface EisParamGuess {
  name: string;
  value: number;
  unit: string;
}

export interface EisInitialGuessResult {
  circuit: string;
  rs_est_ohm: number;
  rct_est_ohm: number;
  apex_freq_hz: number;
  parameters: EisParamGuess[];
  values: number[];
}

export interface EisCircuitRecommendation {
  circuit: string;
  ast: import("../utils/circuitAst").CircuitNode;
  reason_code: string;
  semicircle_count: number;
  has_diffusion_tail: boolean;
  low_freq_slope: number;
  initial_guess: EisInitialGuessResult;
  diagnostics: Diagnostic[];
}

export interface CircuitAstPayload {
  circuit: string;
  ast: import("../utils/circuitAst").CircuitNode;
  param_names: string[];
  param_units: string[];
}

export interface WatchEvent {
  path: string;
  dataset_id: string;
  dataset_name: string;
  action: "created" | "updated" | "error";
  error: string | null;
  timestamp_iso8601: string;
}

export interface LiveChannelSnapshot {
  channel_key: string;
  channel_label: string;
  dataset_id: string;
  dataset_name: string;
  source_path: string;
  technique: string;
  current_e_we_v: number | null;
  current_i_a: number | null;
  cycle_count: number;
  point_count: number;
  last_updated_iso8601: string;
  last_updated_epoch_ms: number;
  incremental_tail_used: boolean;
  live_diagnostics?: Diagnostic[];
}

export interface WatchFolderStatus {
  supported: boolean;
  active: boolean;
  folder_path: string | null;
  watched_files_count: number;
  recent_events: WatchEvent[];
  channels?: LiveChannelSnapshot[];
  locked_file_path?: string | null;
}

export type ConnectionMode = "AutolabSdk" | "MockSimulator";

export interface InstrumentBridgeStatus {
  platform: string;
  sdk_supported_platform: boolean;
  sdk_available: boolean;
  detected_sdk_path: string | null;
  sdk_is_32bit?: boolean | null;
  powershell_executable?: string | null;
  available_hardware_setups?: string[];
  usb_release_notice_required: boolean;
  fallback_mode: string;
}

export interface LiveMeasurementConfig {
  technique: "CV" | "EIS";
  nox_procedure_path: string | null;
  hardware_setup_path?: string | null;
  e_min_v: number;
  e_max_v: number;
  scan_rate_v_s: number;
  cycles: number;
  f_start_hz: number;
  f_end_hz: number;
  amplitude_mv: number;
}

export interface InstrumentSessionStatus {
  connected: boolean;
  running: boolean;
  mode: ConnectionMode | null;
  sdk_path: string | null;
  active_dataset_id: string | null;
  points_streamed: number;
  progress_pct: number;
  last_error: string | null;
}

export interface LiveStreamUpdate {
  status: InstrumentSessionStatus;
  dataset: DatasetSummary | null;
}

export type WysiwygFormat = "svg" | "png600" | "pdf";

export interface BatchExportFailure {
  dataset_id: string;
  dataset_name: string;
  target_path: string;
  error: string;
}

export interface BatchExportReport {
  output_dir: string;
  total: number;
  succeeded: number;
  failed: number;
  exported_paths: string[];
  failures: BatchExportFailure[];
}

export interface ProjectDatasetEntry {
  dataset_id: string;
  name: string;
  source_path: string | null;
  source_sha256: string | null;
  metadata: PhysicalMetadata;
  active_cycle?: number | "all" | null;
  selected: boolean;
}

export interface ProjectFile {
  schema_version: string;
  saved_at_iso8601: string;
  active_dataset_id: string | null;
  active_module: string | null;
  active_sub_tab: string | null;
  datasets: ProjectDatasetEntry[];
  active_cycle_by_dataset: Record<string, number | "all">;
  cv_peaks: CvPeak[];
  cv_custom_groups: string[];
  eis_circuit_expr: string | null;
  eis_initial_guess: number[] | null;
  display_units: DisplayUnitPrefs | null;
}

export interface MissingProjectFile {
  dataset_id: string;
  name: string;
  original_path: string;
  source_sha256: string | null;
  metadata: PhysicalMetadata;
  active_cycle?: number | "all" | null;
  selected: boolean;
  reason: string;
}

export interface ProjectLoadResult {
  project: ProjectFile;
  loaded_datasets: DatasetSummary[];
  missing_files: MissingProjectFile[];
  hash_mismatches: string[];
}

// =========================================================================
// v1.5.0 Universal Open Instrument Hub (HAL) Types
// =========================================================================

export type WorkspaceViewMode = "analysis" | "live";

export type InstrumentState =
  | "Disconnected"
  | "Idle"
  | "Armed"
  | "Running"
  | "Paused"
  | "Completed"
  | "Fault";

export type DriverKind =
  | "VirtualPotentiostat"
  | "BioLogicOleCom"
  | "BioLogicEcLib"
  | "MetrohmAutolab"
  | "ExternalPlugin";

export interface ChannelCapabilities {
  channel_id: number;
  label: string;
  e_min_v: number;
  e_max_v: number;
  i_max_a: number;
  has_eis: boolean;
  state: InstrumentState;
  active_dataset_id?: string | null;
  current_step_index?: number | null;
  points_streamed?: number;
  progress_pct?: number;
  device_index?: number | null;
  hardware_channel_index?: number | null;
  device_model?: string | null;
  device_serial?: string | null;
  channel_serial?: string | null;
  is_online?: boolean | null;
  active_technique?: string | null;
  active_file_path?: string | null;
  current_e_we_v?: number | null;
  current_i_a?: number | null;
  current_q_mah?: number | null;
  elapsed_s?: number;
  current_cycle?: number | null;
  safety_flag?: number | null;
  telemetry_source?: string | null;
  completed_at_iso8601?: string | null;
}

export interface ChannelTelemetrySnapshot {
  channel_id: number;
  device_index: number | null;
  hardware_channel_index: number | null;
  state: InstrumentState;
  active_technique: string | null;
  active_file_path: string | null;
  active_dataset_id: string | null;
  e_we_v: number | null;
  current_a: number | null;
  charge_mah: number | null;
  elapsed_s: number;
  point_count: number;
  cycle_number: number | null;
  safety_flag: number | null;
  telemetry_source: string | null;
  timestamp_iso8601: string;
}

export interface ExperimentCompletedEvent {
  channel_id: number;
  channel_label: string;
  technique: string | null;
  completed_at_iso8601: string;
  total_elapsed_s: number;
  total_points: number;
  final_file_path: string | null;
  dataset_id: string | null;
  stopped_manually: boolean;
}

export interface DeviceCapabilities {
  driver_id: string;
  model: string;
  vendor: string;
  serial_number: string | null;
  channels: ChannelCapabilities[];
  supports_sequence: boolean;
  supports_pause: boolean;
}

export interface StepAdvancedConfig {
  i_range?: string | null;
  bandwidth?: number | null;
  vs_eoc?: boolean | null;
  e_safety_min_v?: number | null;
  e_safety_max_v?: number | null;
  i_safety_max_a?: number | null;
}

export interface ModuloBatSegment {
  mode: "CC" | "CV" | "REST" | string;
  value: number;
  cutoff_v?: number | null;
  duration_s: number;
}

export interface MpsTemplateSummary {
  path: string;
  file_name: string;
  declared_count: number;
  techniques: string[];
}

export type ExperimentStep =
  | {
      technique: "OCV";
      duration_s: number;
      sample_interval_s: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "CV";
      e_start_v: number;
      e_vertex1_v: number;
      e_vertex2_v: number;
      e_end_v: number;
      scan_rate_v_s: number;
      cycles: number;
      vs_eoc?: boolean | null;
      reverse_scan?: boolean | null;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "LSV";
      e_start_v: number;
      e_end_v: number;
      scan_rate_v_s: number;
      vs_eoc?: boolean | null;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "GCD";
      current_a: number;
      e_min_v: number;
      e_max_v: number;
      cycles: number;
      rest_s: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "PEIS";
      dc_potential_v: number;
      amplitude_mv: number;
      f_start_hz: number;
      f_end_hz: number;
      points_per_decade: number;
      vs_eoc?: boolean | null;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "GEIS";
      dc_current_a: number;
      amplitude_a: number;
      f_start_hz: number;
      f_end_hz: number;
      points_per_decade: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "CA";
      e_step_v: number;
      duration_s: number;
      sample_interval_s: number;
      e_step2_v?: number | null;
      duration2_s?: number | null;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "CP";
      current_a: number;
      duration_s: number;
      sample_interval_s: number;
      e_min_v?: number | null;
      e_max_v?: number | null;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "MODULO_BAT";
      segments: ModuloBatSegment[];
      cycles: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "GITT";
      current_a: number;
      pulse_duration_s: number;
      relax_duration_s: number;
      e_min_v: number;
      e_max_v: number;
      cycles: number;
      sample_interval_s?: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "PITT";
      e_start_v: number;
      e_end_v: number;
      step_v: number;
      step_duration_s: number;
      i_cutoff_a: number;
      relax_duration_s: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "ZIR";
      dc_potential_v: number;
      amplitude_mv: number;
      freq_hz: number;
      comp_level_pct?: number;
      average_n?: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "MOTT_SCHOTTKY";
      e_start_v: number;
      e_end_v: number;
      step_count: number;
      f_start_hz: number;
      f_end_hz: number;
      amplitude_mv: number;
      points_per_decade: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "DPV";
      e_start_v: number;
      e_end_v: number;
      pulse_height_mv: number;
      pulse_width_ms: number;
      step_height_mv: number;
      step_time_ms: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "SWV";
      e_start_v: number;
      e_end_v: number;
      pulse_height_mv: number;
      pulse_width_ms: number;
      step_height_mv: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "TAFEL";
      e_start_vs_ocv_v: number;
      e_end_vs_ocv_v: number;
      scan_rate_v_s: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "WAIT";
      duration_s: number;
      advanced?: StepAdvancedConfig;
    }
  | {
      technique: "CUSTOM_MPS";
      template_path: string;
      summary_techniques?: string[];
      advanced?: StepAdvancedConfig;
    };

export interface ExperimentSequence {
  schema_version: string;
  name: string;
  description: string;
  preset_id?: string | null;
  category?: string | null;
  steps: ExperimentStep[];
  created_at_iso8601: string;
}

export interface SafetyViolation {
  step_index: number | null;
  code: string;
  detail: string;
}

export interface SafetyCheckReport {
  ok: boolean;
  estimated_duration_s: number;
  violations: SafetyViolation[];
}

export interface EStopEvent {
  timestamp_iso8601: string;
  driver_id: string;
  stopped_channels: number[];
  reason: string;
}

export interface BioLogicProbeResult {
  platform: string;
  olecom_supported_platform: boolean;
  olecom_available: boolean;
  detected_eclab_exe: string | null;
  olecom_registered_64bit: boolean;
  olecom_registered_32bit: boolean;
  olecom_registered: boolean;
  olecom_clsid: string | null;
  olecom_registered_server_path: string | null;
  eclab_process_running: boolean;
  olecom_preflight_detail: string | null;
  eclib_supported_platform: boolean;
  eclib_available: boolean;
  detected_eclib_dll: string | null;
  default_data_dir?: string | null;
}

export interface OleComRegistrationResult {
  ok: boolean;
  cancelled_by_user: boolean;
  action: "register" | "unregister" | string;
  target_path: string;
  message_code: string;
  detail: string | null;
  probe: BioLogicProbeResult;
}

export interface DriverPluginManifest {
  id: string;
  name: string;
  vendor: string;
  version: string;
  protocol_version: string;
  executable: string;
  args: string[];
  description?: string | null;
  manifest_dir?: string | null;
  manifest_path?: string | null;
}

export interface HalEnvironmentProbe {
  biologic: BioLogicProbeResult;
  autolab: InstrumentBridgeStatus;
  plugins: DriverPluginManifest[];
}

export interface HalConnectRequest {
  driver_kind?: DriverKind;
  address?: string | null;
  eclab_path?: string | null;
  eclib_dll_path?: string | null;
  autolab_sdk_path?: string | null;
  plugin_id?: string | null;
  plugin_dir?: string | null;
}

export interface HalHubStatus {
  connected: boolean;
  driver_kind: DriverKind | null;
  capabilities: DeviceCapabilities | null;
  any_running: boolean;
  estop_latched: boolean;
  estop_log: EStopEvent[];
  last_error: string | null;
}

export interface HalStreamUpdate {
  status: HalHubStatus;
  dataset: DatasetSummary | null;
}

// =========================================================================
// v1.5.1 Diagnostic Telemetry Logger & Live Now Playing Types
// =========================================================================

export type LogLevel = "DEBUG" | "INFO" | "WARN" | "ERROR";

export type LogCategory =
  | "INGEST"
  | "GCD"
  | "CV"
  | "EIS"
  | "WATCHER"
  | "INSTRUMENT"
  | "IPC";

export interface LogEntry {
  id: number;
  timestamp: string;
  level: LogLevel;
  category: LogCategory;
  duration_ms?: number | null;
  message: string;
  detail?: string | null;
}

export interface LiveNowPlayingState {
  source: "watch" | "hal" | "autolab";
  driverName: string;
  channelLabel: string;
  datasetId: string | null;
  datasetName: string;
  technique: string;
  running: boolean;
  startedAtMs: number;
  lastUpdatedMs: number;
  currentEWeV: number | null;
  currentIA: number | null;
  pointCount: number;
  cycleCount: number;
}

// =========================================================================
// v1.6.0 Experiment Chain (.mps Linked Sequence) & GitHub Auto-Updater Types
// =========================================================================

export interface ExperimentChainNode {
  technique_index: number;
  raw_name: string;
  technique: Technique;
  dataset_id: string | null;
  file_path: string | null;
  file_name: string | null;
  row_count: number;
  has_data: boolean;
  ir_comp_method: string | null;
  ir_comp_r_ohm: number | null;
  target_cycles: number | null;
}

export interface ExperimentChain {
  id: string;
  name: string;
  mps_path: string;
  linked_technique_count: number;
  nodes: ExperimentChainNode[];
}

export interface ChainLoadResult {
  chain: ExperimentChain;
  loaded_datasets: DatasetSummary[];
}

export interface EisSnapshotSummary {
  technique_index: number;
  dataset_id: string;
  label: string;
  rs_ohm: number;
  rct_ohm: number;
  apex_freq_hz: number | null;
  fit_method: string;
  freq_hz: number[];
  z_re_ohm: number[];
  neg_z_im_ohm: number[];
  phase_deg: number[];
  z_mag_ohm: number[];
}

export interface EisComparisonDelta {
  before: EisSnapshotSummary;
  after: EisSnapshotSummary;
  delta_rs_ohm: number;
  delta_rs_pct: number;
  delta_rct_ohm: number;
  delta_rct_pct: number;
}

export interface CyclingBridgeSummary {
  technique_index: number;
  dataset_id: string;
  label: string;
  total_cycles: number;
  retention_pct: number;
  initial_esr_ohm: number;
  final_esr_ohm: number;
  esr_growth_pct: number;
  cycles: number[];
  retention_series_pct: number[];
  esr_series_ohm: number[];
}

export interface RsPropagationEntry {
  source_technique_index: number;
  source_label: string;
  source_technique: Technique;
  rs_ohm: number;
  target_technique_index: number;
  target_dataset_id: string;
  target_label: string;
  target_technique: Technique;
}

export interface ChainAnalysisResult {
  chain_id: string;
  chain_name: string;
  eis_comparison: EisComparisonDelta | null;
  cycling_bridge: CyclingBridgeSummary | null;
  rs_propagations: RsPropagationEntry[];
  diagnostics: Diagnostic[];
}

export interface UpdaterSettings {
  has_token: boolean;
  auto_check_on_startup: boolean;
  repo: string;
  current_version: string;
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string | null;
  update_available: boolean;
  release_notes: string;
  pub_date: string | null;
  release_url: string;
  asset_name: string | null;
  asset_download_url: string | null;
  asset_api_url: string | null;
  asset_sha256: string | null;
  sha256sums_url?: string | null;
  signature: string | null;
  has_in_place_signature: boolean;
  manifest_url: string | null;
  source: string;
  error: string | null;
}

export interface UpdaterProgressEvent {
  stage: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number | null;
}

