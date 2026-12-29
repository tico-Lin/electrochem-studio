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
    build_olecom_capabilities_from_discovery, classify_stop_channel_outcome,
    extract_olecom_status_code, extract_server_exe_path, filter_plugged_channel_serials,
    format_mps_duration, generate_biologic_mps, generate_biologic_mps_for_device,
    is_virtual_eclab_device, normalize_windows_com_path, probe_biologic_environment,
    push_executable_candidates, query_biologic_olecom_capabilities, register_biologic_olecom,
    sanitize_mps_ascii, validate_eclab_exe_path, virtual_potentiostat_capabilities,
    BioLogicProbeResult, OleComDiscoveredChannel, OleComDiscoveredDevice, OleComDiscoveryPayload,
    OleComRegistrationResult, StopChannelOutcome, POWERSHELL_UTF8_PREFIX,
};
pub use hal::{
    builtin_recipe_presets, load_recipe_file, save_recipe_file, ChannelCapabilities,
    DeviceCapabilities, DriverKind, EStopEvent, ExperimentSequence, ExperimentStep,
    InstrumentState, SafetyCheckReport, SafetyInterlock, SafetyViolation,
};
pub use hub::{
    HalConnectRequest, HalEnvironmentProbe, HalHubStatus, HalStreamUpdate, InstrumentHubManager,
};
pub use plugin_driver::{
    default_plugin_search_dirs, discover_driver_plugins, DriverPluginManifest, PluginDataPoint,
    PluginSidecarClient, PluginStreamEvent,
};
pub use watcher::{
    extract_channel_identity, retry_with_backoff, IncrementalReader, IncrementalSyncOutcome,
    LiveChannelSnapshot, WatchEvent, WatchFolderManager, WatchFolderStatus,
};
