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
    generate_biologic_mps, probe_biologic_environment, virtual_potentiostat_capabilities,
    BioLogicProbeResult,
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
