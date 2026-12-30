pub mod autolab_bridge;
pub mod biologic_bridge;
pub mod hal;
pub mod hub;
pub mod plugin_driver;
pub mod watcher;

pub use autolab_bridge::{
    AutolabBridgeManager, ConnectionMode, InstrumentBridgeStatus, InstrumentSessionStatus,
    LiveMeasurementConfig, LiveStreamUpdate,
};
pub use biologic_bridge::{
    biologic_probe_execution_count, build_olecom_capabilities_from_discovery,
    classify_stop_channel_outcome, collect_olecom_devices, detect_default_eclab_data_dir,
    detect_default_eclab_data_dir_in_home, extract_olecom_status_code, extract_server_exe_path,
    filter_plugged_channel_serials, format_mps_duration, generate_biologic_mps,
    generate_biologic_mps_for_device, inspect_mps_template, invalidate_biologic_probe_cache,
    is_virtual_eclab_device, normalize_windows_com_path, probe_biologic_environment,
    probe_biologic_environment_cached, push_executable_candidates, query_biologic_active_data_file,
    query_biologic_olecom_capabilities, register_biologic_olecom, sanitize_mps_ascii,
    spawn_biologic_olecom_telemetry_loop, validate_eclab_exe_path,
    virtual_potentiostat_capabilities, BioLogicProbeResult, MpsTemplateSummary,
    OleComChannelTelemetry, OleComDiscoveredChannel, OleComDiscoveredDevice,
    OleComDiscoveryPayload, OleComRegistrationResult, StopChannelOutcome, POWERSHELL_UTF8_PREFIX,
};
pub use hal::{
    builtin_recipe_presets, evaluate_channel_transition, load_recipe_file,
    map_eclab_technique_code, save_recipe_file, ChannelCapabilities, ChannelTelemetrySnapshot,
    DeviceCapabilities, DriverKind, EStopEvent, ExperimentCompletedEvent, ExperimentSequence,
    ExperimentStep, InstrumentState, ModuloBatSegment, SafetyCheckReport, SafetyInterlock,
    SafetyViolation, StepAdvancedConfig,
};
pub use hub::{
    HalConnectRequest, HalEnvironmentProbe, HalHubStatus, HalStreamUpdate, InstrumentHubManager,
};
pub use plugin_driver::{
    default_plugin_search_dirs, discover_driver_plugins, DriverPluginManifest, PluginDataPoint,
    PluginSidecarClient, PluginStreamEvent,
};
pub use watcher::{
    extract_channel_identity, is_ignored_temp_watch_file, open_path_in_file_manager,
    retry_with_backoff, IncrementalReader, IncrementalSyncOutcome, LiveChannelSnapshot, WatchEvent,
    WatchFolderManager, WatchFolderStatus,
};
