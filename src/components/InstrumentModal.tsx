import React, { useEffect, useMemo, useState } from "react";
import {
  Activity,
  AlertOctagon,
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  Cpu,
  Download,
  FolderOpen,
  FolderSync,
  Play,
  Plug,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Square,
  Trash2,
  Unplug,
  Upload,
  X,
} from "lucide-react";
import {
  backend,
  isTauriRuntime,
  pickDllFileNative,
  pickExeFileNative,
  pickFolderNative,
  pickNoxFileNative,
  pickRecipeOpenNative,
  pickRecipeSaveNative,
  pickXmlFileNative,
} from "../api/bridge";
import { useI18n, type TranslationKey } from "../i18n";
import { formatInstrumentError } from "../i18n/diagnostics";
import type {
  DriverKind,
  ExperimentSequence,
  ExperimentStep,
  HalEnvironmentProbe,
  HalHubStatus,
  InstrumentSessionStatus,
  InstrumentState,
  WatchFolderStatus,
} from "../types/electrochem";
import { INITIAL_HAL_STATUS } from "../hooks/useInstrumentSession";
import { HelpTooltip } from "./HelpTooltip";
import { LiveMonitorPanel } from "./LiveMonitorPanel";
import {
  createDefaultStep,
  DEFAULT_RECIPE_PRESETS,
  evaluateClientSafetyPreflight,
  formatDurationHuman,
} from "./instrumentRecipes";

export interface InstrumentModalProps {
  open: boolean;
  onClose: () => void;
  watchStatus: WatchFolderStatus;
  onWatchStatusChange: (st: WatchFolderStatus) => void;
  sessionStatus: InstrumentSessionStatus;
  onSessionStatusChange: (st: InstrumentSessionStatus) => void;
  halStatus?: HalHubStatus;
  onHalStatusChange?: (st: HalHubStatus) => void;
  onSelectDataset?: (datasetId: string) => void;
  /** Optional test/caller override for initial tab ("live" | "control"). */
  initialTab?: "live" | "control";
  /** Optional test/caller override for initial driver selection. */
  initialDriver?: DriverKind;
  /** Optional test/caller override for environment probe snapshot. */
  probeOverride?: HalEnvironmentProbe;
}

const DEFAULT_PROBE: HalEnvironmentProbe = {
  biologic: {
    platform: "web",
    olecom_supported_platform: false,
    olecom_available: false,
    detected_eclab_exe: null,
    olecom_registered_64bit: false,
    olecom_registered_32bit: false,
    olecom_registered: false,
    olecom_clsid: null,
    olecom_registered_server_path: null,
    eclab_process_running: false,
    olecom_preflight_detail: null,
    eclib_supported_platform: false,
    eclib_available: false,
    detected_eclib_dll: null,
  },
  autolab: {
    platform: "web",
    sdk_supported_platform: false,
    sdk_available: false,
    detected_sdk_path: null,
    sdk_is_32bit: null,
    powershell_executable: null,
    available_hardware_setups: [],
    usb_release_notice_required: false,
    fallback_mode: "offline_and_watch",
  },
  plugins: [],
};

const STEP_TECHNIQUES: ExperimentStep["technique"][] = [
  "OCV",
  "CV",
  "LSV",
  "GCD",
  "PEIS",
  "GEIS",
];

function stateLabelKey(state: InstrumentState): TranslationKey {
  switch (state) {
    case "Idle":
      return "hub.stateIdle";
    case "Armed":
      return "hub.stateArmed";
    case "Running":
      return "hub.stateRunning";
    case "Paused":
      return "hub.statePaused";
    case "Fault":
      return "hub.stateFault";
    default:
      return "hub.stateDisconnected";
  }
}

function stateBadgeStyle(state: InstrumentState): { bg: string; fg: string } {
  switch (state) {
    case "Idle":
      return { bg: "rgba(16, 185, 129, 0.14)", fg: "#10B981" };
    case "Armed":
      return { bg: "rgba(245, 158, 11, 0.16)", fg: "#F59E0B" };
    case "Running":
      return { bg: "rgba(59, 130, 246, 0.18)", fg: "#3B82F6" };
    case "Paused":
      return { bg: "rgba(245, 158, 11, 0.2)", fg: "#F59E0B" };
    case "Fault":
      return { bg: "rgba(239, 68, 68, 0.18)", fg: "#EF4444" };
    default:
      return { bg: "var(--ec-bg)", fg: "var(--ec-text-muted)" };
  }
}

function recipeLabelKey(presetId?: string | null): TranslationKey | null {
  switch (presetId) {
    case "supercap_cv":
      return "hub.recipe.supercap_cv";
    case "battery_gcd":
      return "hub.recipe.battery_gcd";
    case "battery_rate":
      return "hub.recipe.battery_rate";
    case "standard_peis":
      return "hub.recipe.standard_peis";
    case "catalysis_lsv":
      return "hub.recipe.catalysis_lsv";
    case "ocv_rest":
      return "hub.recipe.ocv_rest";
    default:
      return null;
  }
}

export const InstrumentModal: React.FC<InstrumentModalProps> = ({
  open,
  onClose,
  watchStatus,
  onWatchStatusChange,
  sessionStatus,
  onSessionStatusChange,
  halStatus,
  onHalStatusChange,
  onSelectDataset,
  initialTab = "live",
  initialDriver = "VirtualPotentiostat",
  probeOverride,
}) => {
  const { t, dict } = useI18n();
  const effectiveHal = halStatus ?? INITIAL_HAL_STATUS;
  const updateHal = (st: HalHubStatus) => {
    onHalStatusChange?.(st);
  };

  const [tab, setTab] = useState<"live" | "control">(initialTab);
  const [driverSelection, setDriverSelection] = useState<string>(initialDriver);
  const [folderPath, setFolderPath] = useState(watchStatus.folder_path ?? "");
  const [probe, setProbe] = useState<HalEnvironmentProbe>(probeOverride ?? DEFAULT_PROBE);

  // Driver-specific connection inputs
  const [deviceAddress, setDeviceAddress] = useState("USB0");
  const [eclabPath, setEclabPath] = useState(
    probeOverride?.biologic.detected_eclab_exe ??
      probeOverride?.biologic.olecom_registered_server_path ??
      ""
  );
  const [olecomRegistering, setOlecomRegistering] = useState(false);
  const [olecomExportDir, setOlecomExportDir] = useState(watchStatus.folder_path ?? "");
  const [eclibDllPath, setEclibDllPath] = useState("");
  const [autolabSdkPath, setAutolabSdkPath] = useState("");
  const [hwSetupPath, setHwSetupPath] = useState("");
  const [noxPath, setNoxPath] = useState("");

  // Channel, recipes & sequencer state
  const [selectedChannelId, setSelectedChannelId] = useState<number>(1);
  const [presets, setPresets] = useState<ExperimentSequence[]>(DEFAULT_RECIPE_PRESETS);
  const [sequence, setSequence] = useState<ExperimentSequence>(() =>
    structuredClone(DEFAULT_RECIPE_PRESETS[0])
  );
  const [addStepType, setAddStepType] = useState<ExperimentStep["technique"]>("CV");

  const [errRaw, setErrRaw] = useState<string | null>(null);
  const [infoNotice, setInfoNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const selectedDriverKind: DriverKind = driverSelection.startsWith("plugin:")
    ? "ExternalPlugin"
    : (driverSelection as DriverKind);
  const selectedPluginId = driverSelection.startsWith("plugin:")
    ? driverSelection.slice("plugin:".length)
    : null;
  const selectedPlugin = useMemo(
    () => probe.plugins.find((p) => p.id === selectedPluginId) ?? null,
    [probe.plugins, selectedPluginId]
  );

  const refreshProbe = async () => {
    if (!isTauriRuntime()) return;
    try {
      const [envProbe, wSt, hSt, sSt, builtinRecs] = await Promise.all([
        backend.halProbeDrivers({
          eclabPath: eclabPath.trim() || null,
          eclibDllPath: eclibDllPath.trim() || null,
          autolabSdkPath: autolabSdkPath.trim() || null,
        }),
        backend.watchFolderStatus(),
        backend.halStatus(),
        backend.instrumentStatus(),
        backend.halBuiltinRecipes(),
      ]);
      setProbe(envProbe);
      if (builtinRecs && builtinRecs.length > 0) {
        setPresets(builtinRecs);
      }
      if (envProbe.biologic.detected_eclab_exe && !eclabPath) {
        setEclabPath(envProbe.biologic.detected_eclab_exe);
      }
      if (envProbe.biologic.detected_eclib_dll && !eclibDllPath) {
        setEclibDllPath(envProbe.biologic.detected_eclib_dll);
      }
      if (
        !hwSetupPath &&
        envProbe.autolab.available_hardware_setups &&
        envProbe.autolab.available_hardware_setups.length > 0
      ) {
        setHwSetupPath(envProbe.autolab.available_hardware_setups[0]);
      }
      onWatchStatusChange(wSt);
      updateHal(hSt);
      onSessionStatusChange(sSt);
      if (wSt.folder_path && !folderPath) setFolderPath(wSt.folder_path);
      if (wSt.folder_path && !olecomExportDir) setOlecomExportDir(wSt.folder_path);
    } catch (err) {
      setErrRaw(String(err));
    }
  };

  useEffect(() => {
    if (open) {
      void refreshProbe();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const channels = effectiveHal.capabilities?.channels ?? [];
  const activeChannel =
    channels.find((c) => c.channel_id === selectedChannelId) ?? channels[0] ?? null;

  const safetyReport = useMemo(
    () => evaluateClientSafetyPreflight(activeChannel, sequence, effectiveHal.estop_latched),
    [activeChannel, sequence, effectiveHal.estop_latched]
  );

  if (!open) return null;

  const displayedError = errRaw
    ? formatInstrumentError(errRaw, dict)
    : effectiveHal.last_error
    ? formatInstrumentError(effectiveHal.last_error, dict)
    : sessionStatus.last_error
    ? formatInstrumentError(sessionStatus.last_error, dict)
    : null;

  const discoveredSetups = probe.autolab.available_hardware_setups ?? [];

  // --- Scheme A: Live View Handlers ---
  const handleBrowseFolder = async () => {
    const picked = await pickFolderNative();
    if (picked) setFolderPath(picked);
  };

  const handleStartWatch = async () => {
    if (!folderPath.trim()) return;
    setBusy(true);
    setErrRaw(null);
    try {
      const st = await backend.watchFolderStart(folderPath.trim());
      onWatchStatusChange(st);
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleStopWatch = async () => {
    setBusy(true);
    try {
      const st = await backend.watchFolderStop();
      onWatchStatusChange(st);
    } finally {
      setBusy(false);
    }
  };

  // --- Scheme B: Direct Control HAL Handlers ---
  const handleHalConnect = async () => {
    setBusy(true);
    setErrRaw(null);
    setInfoNotice(null);
    try {
      const st = await backend.halConnect({
        driver_kind: selectedDriverKind,
        address: deviceAddress.trim() || null,
        eclab_path: eclabPath.trim() || null,
        eclib_dll_path: eclibDllPath.trim() || null,
        autolab_sdk_path: autolabSdkPath.trim() || null,
        plugin_id: selectedPluginId,
      });
      updateHal(st);
      if (st.capabilities?.channels?.length) {
        setSelectedChannelId(st.capabilities.channels[0].channel_id);
      }
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleHalDisconnect = async () => {
    setBusy(true);
    setErrRaw(null);
    try {
      const st = await backend.halDisconnect();
      updateHal(st);
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleOlecomRegister = async (unregister: boolean) => {
    const target = eclabPath.trim();
    if (!target) {
      setErrRaw("instErr.OLECOM_INVALID_EXE_PATH");
      return;
    }
    setBusy(true);
    setOlecomRegistering(true);
    setErrRaw(null);
    setInfoNotice(null);
    try {
      const res = await backend.registerBiologicOlecom(target, unregister);
      setProbe((prev) => ({ ...prev, biologic: res.probe }));
      if (res.probe.detected_eclab_exe && !eclabPath.trim()) {
        setEclabPath(res.probe.detected_eclab_exe);
      }
      if (res.cancelled_by_user) {
        setInfoNotice(formatInstrumentError(res.message_code, dict));
      } else if (res.ok) {
        setInfoNotice(formatInstrumentError(res.message_code, dict));
      } else {
        setErrRaw(res.detail ? `${res.message_code}|${res.detail}` : res.message_code);
      }
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setOlecomRegistering(false);
      setBusy(false);
    }
  };

  const handleStartSequence = async () => {
    if (!activeChannel) return;
    setBusy(true);
    setErrRaw(null);
    setInfoNotice(null);
    try {
      const st = await backend.halStartSequence({
        channelId: activeChannel.channel_id,
        sequence,
        olecomExportDir: olecomExportDir.trim() || folderPath.trim() || null,
        autolabNoxPath: noxPath.trim() || null,
        autolabHwSetupPath: hwSetupPath.trim() || null,
      });
      updateHal(st);
      if (selectedDriverKind === "BioLogicOleCom") {
        // Refresh watch folder status since backend auto-links OLECOM export folder to Scheme A
        const wSt = await backend.watchFolderStatus().catch(() => null);
        if (wSt) onWatchStatusChange(wSt);
      }
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleStopChannel = async (channelId: number) => {
    setBusy(true);
    setErrRaw(null);
    try {
      const st = await backend.halStopChannel(channelId);
      updateHal(st);
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleEstop = async () => {
    setBusy(true);
    setErrRaw(null);
    try {
      const st = await backend.halEstop("User E-STOP from Instrument Hub");
      updateHal(st);
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleResetEstop = async () => {
    setBusy(true);
    setErrRaw(null);
    try {
      const st = await backend.halResetEstop();
      updateHal(st);
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  // --- Recipe Import / Export & Step Editing ---
  const handleApplyPreset = (preset: ExperimentSequence) => {
    setSequence(structuredClone(preset));
    setInfoNotice(null);
    setErrRaw(null);
  };

  const handleExportRecipe = async () => {
    setErrRaw(null);
    try {
      const safeName = `${sequence.preset_id ?? "custom_recipe"}.ecrecipe.json`;
      const target = await pickRecipeSaveNative(safeName);
      if (!target) return;
      const saved = await backend.halSaveRecipe(target, sequence);
      setInfoNotice(`${t("hub.recipeSaved")}: ${saved}`);
    } catch (err) {
      setErrRaw(String(err));
    }
  };

  const handleImportRecipe = async () => {
    setErrRaw(null);
    try {
      const path = await pickRecipeOpenNative();
      if (!path) return;
      const loaded = await backend.halLoadRecipe(path);
      setSequence(loaded);
      setInfoNotice(`${t("hub.recipeLoaded")}: ${loaded.name}`);
    } catch (err) {
      setErrRaw(String(err));
    }
  };

  const handleAddStep = () => {
    setSequence((prev) => ({
      ...prev,
      preset_id: null,
      steps: [...prev.steps, createDefaultStep(addStepType)],
    }));
  };

  const handleMoveStep = (idx: number, delta: -1 | 1) => {
    const target = idx + delta;
    if (target < 0 || target >= sequence.steps.length) return;
    setSequence((prev) => {
      const next = [...prev.steps];
      const [item] = next.splice(idx, 1);
      next.splice(target, 0, item);
      return { ...prev, preset_id: null, steps: next };
    });
  };

  const handleDeleteStep = (idx: number) => {
    setSequence((prev) => ({
      ...prev,
      preset_id: null,
      steps: prev.steps.filter((_, i) => i !== idx),
    }));
  };

  const handlePatchStep = (idx: number, patch: Record<string, number>) => {
    setSequence((prev) => ({
      ...prev,
      preset_id: null,
      steps: prev.steps.map((s, i) =>
        i === idx ? ({ ...s, ...patch } as ExperimentStep) : s
      ),
    }));
  };

  const renderStepTooltip = (tech: ExperimentStep["technique"]) => {
    if (tech === "OCV") {
      return (
        <HelpTooltip
          title={t("hub.helpStepOcv.title")}
          definition={t("hub.helpStepOcv.def")}
          physics={t("hub.helpStepOcv.phys")}
          interpret={t("hub.helpStepOcv.interp")}
        />
      );
    }
    if (tech === "CV") {
      return (
        <HelpTooltip
          title={t("hub.helpStepCv.title")}
          definition={t("hub.helpStepCv.def")}
          physics={t("hub.helpStepCv.phys")}
          interpret={t("hub.helpStepCv.interp")}
        />
      );
    }
    if (tech === "GCD") {
      return (
        <HelpTooltip
          title={t("hub.helpStepGcd.title")}
          definition={t("hub.helpStepGcd.def")}
          physics={t("hub.helpStepGcd.phys")}
          interpret={t("hub.helpStepGcd.interp")}
        />
      );
    }
    if (tech === "PEIS" || tech === "GEIS") {
      return (
        <HelpTooltip
          title={t("hub.helpStepPeis.title")}
          definition={t("hub.helpStepPeis.def")}
          physics={t("hub.helpStepPeis.phys")}
          interpret={t("hub.helpStepPeis.interp")}
        />
      );
    }
    return (
      <HelpTooltip
        title={t("help.cv.scanRate.title")}
        definition={t("help.cv.scanRate.def")}
        physics={t("help.cv.scanRate.phys")}
        interpret={t("help.cv.scanRate.interp")}
      />
    );
  };

  return (
    <div
      data-testid="instrument-modal"
      className="fixed inset-0 z-50 flex items-center justify-center p-3 sm:p-4"
      style={{ backgroundColor: "rgba(0,0,0,0.68)" }}
    >
      <div
        className="ec-panel w-full max-w-3xl rounded-xl border shadow-2xl overflow-hidden flex flex-col max-h-[90vh]"
        style={{ borderColor: "var(--ec-border)" }}
      >
        {/* Modal Header */}
        <div
          className="px-4 py-3 border-b flex items-center justify-between gap-2"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <div className="flex items-center gap-2 font-bold text-sm min-w-0">
            <Cpu size={16} style={{ color: "var(--ec-accent)" }} />
            <span className="truncate">{t("inst.modalTitle")}</span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="ec-btn !p-1"
            aria-label={t("common.close")}
          >
            <X size={15} />
          </button>
        </div>

        {/* Unified 2-Tab Navigation + Single Top Driver Source Dropdown */}
        <div
          className="px-4 py-2 border-b flex flex-wrap items-center justify-between gap-2"
          style={{
            borderColor: "var(--ec-border)",
            backgroundColor: "var(--ec-surface-elevated)",
          }}
        >
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              data-testid="hub-tab-live"
              onClick={() => setTab("live")}
              className={`ec-btn !text-xs ${tab === "live" ? "ec-btn-primary" : ""}`}
            >
              <FolderSync size={13} />
              <span>{t("hub.tabLiveView")}</span>
              {watchStatus.active && (
                <span className="inline-block w-2 h-2 rounded-full bg-emerald-400" />
              )}
            </button>
            <button
              type="button"
              data-testid="hub-tab-control"
              onClick={() => setTab("control")}
              className={`ec-btn !text-xs ${tab === "control" ? "ec-btn-primary" : ""}`}
            >
              <Activity size={13} />
              <span>{t("hub.tabDirectControl")}</span>
              {(effectiveHal.any_running || sessionStatus.running) && (
                <span className="inline-block w-2 h-2 rounded-full bg-emerald-400 animate-pulse" />
              )}
            </button>
          </div>

          <div className="flex items-center gap-1.5 min-w-0">
            <label
              htmlFor="hub-driver-source-select"
              className="text-[11px] font-medium shrink-0"
              style={{ color: "var(--ec-text-muted)" }}
            >
              {t("hub.driverSource")}:
            </label>
            <select
              id="hub-driver-source-select"
              data-testid="hub-driver-select"
              value={driverSelection}
              disabled={effectiveHal.connected}
              onChange={(e) => {
                setDriverSelection(e.target.value);
                setTab("control");
              }}
              className="ec-input !py-1 !text-[11px] max-w-[260px]"
            >
              <option value="VirtualPotentiostat">{t("hub.driverVirtual")}</option>
              <option value="BioLogicOleCom">{t("hub.driverBioLogicOle")}</option>
              <option value="BioLogicEcLib">{t("hub.driverBioLogicEcLib")}</option>
              <option value="MetrohmAutolab">{t("hub.driverAutolab")}</option>
              {probe.plugins.map((p) => (
                <option key={p.id} value={`plugin:${p.id}`}>
                  {t("hub.driverPluginPrefix")}: {p.name} ({p.vendor})
                </option>
              ))}
            </select>
          </div>
        </div>

        {/* Scrollable Modal Body */}
        <div className="p-4 overflow-y-auto space-y-3 text-xs flex-1">
          {displayedError && (
            <div
              data-testid="instrument-error-banner"
              className="rounded-md border border-red-500/60 bg-red-500/10 px-3 py-2 text-red-400 flex items-start gap-2"
            >
              <AlertTriangle size={14} className="shrink-0 mt-0.5" />
              <span>{displayedError}</span>
            </div>
          )}

          {infoNotice && (
            <div
              className="rounded-md border px-3 py-2 flex items-center gap-2"
              style={{
                borderColor: "var(--ec-accent)",
                backgroundColor: "var(--ec-surface-elevated)",
                color: "var(--ec-accent)",
              }}
            >
              <CheckCircle2 size={14} className="shrink-0" />
              <span className="truncate font-mono text-[11px]">{infoNotice}</span>
            </div>
          )}

          {/* ================================================================= */}
          {/* TAB 1: SCHEME A — UNIVERSAL LIVE VIEW (ALL VENDORS, ZERO LICENSE) */}
          {/* ================================================================= */}
          {tab === "live" && (
            <div data-testid="hub-live-view-pane" className="space-y-3">
              <div className="space-y-1">
                <div className="font-semibold text-xs">{t("inst.tabWatch")}</div>
                <p style={{ color: "var(--ec-text-muted)" }}>{t("inst.watchDesc")}</p>
              </div>

              {!watchStatus.supported ? (
                <div
                  className="rounded-lg border p-3 flex items-start gap-2"
                  style={{
                    borderColor: "#F59E0B",
                    backgroundColor: "rgba(245, 158, 11, 0.1)",
                  }}
                >
                  <AlertTriangle size={15} className="text-amber-500 shrink-0 mt-0.5" />
                  <span>{t("inst.watchUnsupportedIos")}</span>
                </div>
              ) : (
                <>
                  <div className="space-y-1">
                    <label className="block font-medium">{t("inst.watchFolderPath")}</label>
                    <div className="flex gap-2">
                      <input
                        type="text"
                        value={folderPath}
                        onChange={(e) => setFolderPath(e.target.value)}
                        placeholder="C:\EC-Lab\Data  /  C:\NOVA\Exports"
                        className="ec-input flex-1 font-mono"
                      />
                      <button
                        type="button"
                        onClick={() => void handleBrowseFolder()}
                        className="ec-btn shrink-0"
                      >
                        <FolderOpen size={13} />
                        {t("inst.pickFolder")}
                      </button>
                    </div>
                  </div>

                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span
                        className="px-2 py-0.5 rounded font-semibold text-[11px]"
                        style={{
                          backgroundColor: watchStatus.active
                            ? "rgba(16, 185, 129, 0.15)"
                            : "var(--ec-surface-elevated)",
                          color: watchStatus.active ? "#10B981" : "var(--ec-text-muted)",
                        }}
                      >
                        {watchStatus.active ? t("inst.watchActive") : t("inst.watchStopped")}
                      </span>
                      <span style={{ color: "var(--ec-text-muted)" }}>
                        {t("inst.watchedCount")}:{" "}
                        <strong>{watchStatus.watched_files_count}</strong>
                      </span>
                    </div>

                    {watchStatus.active ? (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void handleStopWatch()}
                        className="ec-btn"
                      >
                        <Square size={12} />
                        {t("inst.stopWatch")}
                      </button>
                    ) : (
                      <button
                        type="button"
                        disabled={busy || !folderPath.trim() || !isTauriRuntime()}
                        onClick={() => void handleStartWatch()}
                        className="ec-btn ec-btn-primary"
                      >
                        <Play size={12} />
                        {t("inst.startWatch")}
                      </button>
                    )}
                  </div>

                  {/* Multi-Channel Live Status Cards */}
                  <div className="pt-2 border-t" style={{ borderColor: "var(--ec-border)" }}>
                    <LiveMonitorPanel
                      channels={watchStatus.channels ?? []}
                      onInspectDataset={
                        onSelectDataset
                          ? (datasetId) => {
                              onSelectDataset(datasetId);
                              onClose();
                            }
                          : undefined
                      }
                    />
                  </div>

                  {/* Recent Auto-Import Log */}
                  <div className="space-y-1 pt-2 border-t" style={{ borderColor: "var(--ec-border)" }}>
                    <div className="font-semibold text-[11px]">{t("inst.recentEvents")}</div>
                    {watchStatus.recent_events.length === 0 ? (
                      <div className="text-[11px] py-2" style={{ color: "var(--ec-text-muted)" }}>
                        {t("inst.noEvents")}
                      </div>
                    ) : (
                      <div className="max-h-32 overflow-y-auto space-y-1 font-mono text-[11px]">
                        {watchStatus.recent_events.map((ev, i) => (
                          <div
                            key={`${ev.timestamp_iso8601}-${i}`}
                            className="ec-panel-elevated rounded border px-2 py-1 flex items-center justify-between gap-2"
                          >
                            <span className="truncate">{ev.dataset_name}</span>
                            <span
                              className="font-sans text-[10px] font-semibold shrink-0"
                              style={{
                                color:
                                  ev.action === "error"
                                    ? "#EF4444"
                                    : ev.action === "updated"
                                    ? "#3B82F6"
                                    : "#10B981",
                              }}
                            >
                              {ev.action === "created"
                                ? t("inst.actionCreated")
                                : ev.action === "updated"
                                ? t("inst.actionUpdated")
                                : t("inst.actionError")}
                            </span>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                </>
              )}
            </div>
          )}

          {/* ================================================================= */}
          {/* TAB 2: SCHEME B — UNIFIED HAL DIRECT CONTROL & RECIPE SEQUENCER  */}
          {/* ================================================================= */}
          {tab === "control" && (
            <div data-testid="hub-direct-control-pane" className="space-y-3">
              {/* Zero-Proprietary-DLL Open-Source Guarantee */}
              <div
                className="rounded-lg border px-3 py-2 text-[11px]"
                style={{
                  borderColor: "var(--ec-border)",
                  backgroundColor: "var(--ec-surface-elevated)",
                  color: "var(--ec-text-muted)",
                }}
              >
                {t("hub.zeroDllNotice")}
              </div>

              {/* E-STOP Latched Alert Banner */}
              {effectiveHal.estop_latched && (
                <div
                  data-testid="hub-estop-latched-banner"
                  className="rounded-lg border border-red-500 bg-red-600/15 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2"
                >
                  <div className="flex items-center gap-2 text-red-400 font-semibold text-[11px]">
                    <AlertOctagon size={16} className="shrink-0" />
                    <span>{t("hub.estopLatchedBanner")}</span>
                  </div>
                  <button
                    type="button"
                    data-testid="hub-reset-estop-btn"
                    disabled={busy}
                    onClick={() => void handleResetEstop()}
                    className="ec-btn !py-1 !px-2.5 !text-[11px]"
                  >
                    <RotateCcw size={12} />
                    {t("hub.estopReset")}
                  </button>
                </div>
              )}

              {/* Driver-Specific Configuration + Connect / Disconnect / E-STOP */}
              <div className="ec-panel-elevated rounded-lg border p-3 space-y-2.5">
                {selectedDriverKind === "VirtualPotentiostat" && (
                  <div
                    data-testid="hub-offline-demo-banner"
                    className="rounded-md border p-2.5 flex items-start gap-2 text-[11px]"
                    style={{
                      borderColor: "rgba(59, 130, 246, 0.5)",
                      backgroundColor: "rgba(59, 130, 246, 0.08)",
                    }}
                  >
                    <Cpu size={14} className="text-blue-400 shrink-0 mt-0.5" />
                    <span>{t("hub.virtualDemoNotice")}</span>
                  </div>
                )}

                {selectedDriverKind === "BioLogicOleCom" && (
                  <div className="space-y-2.5">
                    {/* Pre-flight Status Strip (64-bit / 32-bit WOW6432Node Registry + Running EC-Lab Process) */}
                    <div
                      data-testid="olecom-preflight-strip"
                      className="flex flex-wrap items-center justify-between gap-2 text-[11px]"
                    >
                      <span className="font-semibold">{t("hub.olecomPreflightTitle")}</span>
                      <div className="flex flex-wrap items-center gap-1.5">
                        {!probe.biologic.olecom_supported_platform ? (
                          <span
                            data-testid="olecom-platform-pill"
                            className="px-2 py-0.5 rounded text-[10px] font-semibold"
                            style={{
                              backgroundColor: "var(--ec-bg)",
                              color: "var(--ec-text-muted)",
                            }}
                          >
                            {t("hub.olecomWindowsOnly")}
                          </span>
                        ) : (
                          <>
                            <span
                              data-testid="olecom-reg-pill"
                              className="px-2 py-0.5 rounded text-[10px] font-semibold"
                              style={{
                                backgroundColor: probe.biologic.olecom_registered
                                  ? "rgba(16, 185, 129, 0.15)"
                                  : "rgba(245, 158, 11, 0.18)",
                                color: probe.biologic.olecom_registered ? "#10B981" : "#F59E0B",
                              }}
                            >
                              {probe.biologic.olecom_registered
                                ? `${t("hub.olecomRegOk")}${
                                    probe.biologic.olecom_registered_64bit ||
                                    probe.biologic.olecom_registered_32bit
                                      ? ` (${[
                                          probe.biologic.olecom_registered_64bit
                                            ? t("hub.olecomRegView64")
                                            : null,
                                          probe.biologic.olecom_registered_32bit
                                            ? t("hub.olecomRegView32")
                                            : null,
                                        ]
                                          .filter(Boolean)
                                          .join(" / ")})`
                                      : ""
                                  }`
                                : t("hub.olecomRegMissing")}
                            </span>
                            <span
                              data-testid="olecom-process-pill"
                              className="px-2 py-0.5 rounded text-[10px] font-semibold"
                              style={{
                                backgroundColor: probe.biologic.eclab_process_running
                                  ? "rgba(16, 185, 129, 0.15)"
                                  : "rgba(239, 68, 68, 0.14)",
                                color: probe.biologic.eclab_process_running
                                  ? "#10B981"
                                  : "#EF4444",
                              }}
                            >
                              {probe.biologic.eclab_process_running
                                ? t("hub.olecomProcessRunning")
                                : t("hub.olecomProcessStopped")}
                            </span>
                          </>
                        )}
                      </div>
                    </div>

                    {/* EClab.exe path input + manual file picker */}
                    <div className="space-y-1">
                      <label className="block text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                        {t("hub.eclabPathLabel")}
                      </label>
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={eclabPath}
                          onChange={(e) => setEclabPath(e.target.value)}
                          placeholder="C:\Program Files (x86)\EC-Lab\EClab.exe"
                          className="ec-input flex-1 font-mono text-[11px]"
                        />
                        <button
                          type="button"
                          data-testid="olecom-pick-exe-btn"
                          onClick={async () => {
                            const p = await pickExeFileNative();
                            if (p) setEclabPath(p);
                          }}
                          className="ec-btn shrink-0 !px-2 !text-[11px]"
                        >
                          <FolderOpen size={12} />
                          {t("hub.olecomPickExe")}
                        </button>
                      </div>
                    </div>

                    {/* One-Click One-Time UAC Admin Registration Wizard (shown prominently when unregistered) */}
                    {probe.biologic.olecom_supported_platform &&
                      !probe.biologic.olecom_registered && (
                        <div
                          data-testid="olecom-uac-wizard"
                          className="rounded-lg border p-2.5 space-y-2"
                          style={{
                            borderColor: "#F59E0B",
                            backgroundColor: "rgba(245, 158, 11, 0.1)",
                          }}
                        >
                          <div className="flex items-start gap-2 text-[11px]">
                            <ShieldAlert size={15} className="text-amber-500 shrink-0 mt-0.5" />
                            <div className="space-y-0.5">
                              <div className="font-bold">{t("hub.olecomWizardTitle")}</div>
                              <p style={{ color: "var(--ec-text-muted)" }}>
                                {t("hub.olecomWizardDesc")}
                              </p>
                            </div>
                          </div>
                          <div className="flex flex-wrap items-center gap-2">
                            <button
                              type="button"
                              data-testid="olecom-register-btn"
                              disabled={busy || !eclabPath.trim() || !isTauriRuntime()}
                              onClick={() => void handleOlecomRegister(false)}
                              className="ec-btn ec-btn-primary !text-[11px]"
                            >
                              <ShieldCheck size={13} />
                              {olecomRegistering
                                ? t("hub.olecomRegistering")
                                : t("hub.olecomEnableBtn")}
                            </button>
                          </div>
                        </div>
                      )}

                    <div className="space-y-1">
                      <label className="block text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                        {t("hub.olecomExportDir")}
                      </label>
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={olecomExportDir}
                          onChange={(e) => setOlecomExportDir(e.target.value)}
                          placeholder="C:\EC-Lab\Data"
                          className="ec-input flex-1 font-mono text-[11px]"
                        />
                        <button
                          type="button"
                          onClick={async () => {
                            const p = await pickFolderNative();
                            if (p) setOlecomExportDir(p);
                          }}
                          className="ec-btn shrink-0 !px-2"
                        >
                          <FolderOpen size={12} />
                        </button>
                      </div>
                    </div>

                    {/* Advanced / Unregister action (/unregserver) */}
                    {probe.biologic.olecom_supported_platform && (
                      <div className="flex justify-end">
                        <button
                          type="button"
                          data-testid="olecom-unregister-btn"
                          disabled={busy || !eclabPath.trim() || !isTauriRuntime()}
                          onClick={() => void handleOlecomRegister(true)}
                          className="ec-btn !py-0.5 !px-2 !text-[10px] opacity-80 hover:opacity-100"
                        >
                          {t("hub.olecomUnregisterBtn")}
                        </button>
                      </div>
                    )}
                  </div>
                )}

                {selectedDriverKind === "BioLogicEcLib" && (
                  <div className="space-y-2">
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      <label className="space-y-1">
                        <span className="block text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                          {t("hub.addressLabel")}
                        </span>
                        <input
                          type="text"
                          value={deviceAddress}
                          onChange={(e) => setDeviceAddress(e.target.value)}
                          placeholder="USB0 / 192.168.1.10"
                          className="ec-input w-full font-mono text-[11px]"
                        />
                      </label>
                      <label className="space-y-1">
                        <span className="block text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                          {t("hub.eclibDllLabel")}
                        </span>
                        <div className="flex gap-1">
                          <input
                            type="text"
                            value={eclibDllPath}
                            onChange={(e) => setEclibDllPath(e.target.value)}
                            placeholder="C:\EC-Lab Development Package\EClib64.dll"
                            className="ec-input flex-1 font-mono text-[11px]"
                          />
                          <button
                            type="button"
                            onClick={async () => {
                              const p = await pickDllFileNative();
                              if (p) setEclibDllPath(p);
                            }}
                            className="ec-btn shrink-0 !px-2"
                          >
                            {t("hub.pickDll")}
                          </button>
                        </div>
                      </label>
                    </div>
                  </div>
                )}

                {selectedDriverKind === "MetrohmAutolab" && (
                  <div className="space-y-2">
                    <div
                      data-testid="autolab-usb-notice"
                      className="rounded-md border p-2 flex items-start gap-2"
                      style={{
                        borderColor: "#F59E0B",
                        backgroundColor: "rgba(245, 158, 11, 0.12)",
                      }}
                    >
                      <AlertTriangle size={14} className="text-amber-500 shrink-0 mt-0.5" />
                      <div className="text-[11px]">
                        <strong>{t("inst.usbNoticeTitle")}: </strong>
                        <span>{t("inst.usbNoticeBody")}</span>
                      </div>
                    </div>

                    <div className="flex items-center justify-between gap-2 text-[11px]">
                      <span className="font-semibold">{t("inst.sdkStatus")}:</span>
                      <div className="flex items-center gap-1.5">
                        {probe.autolab.sdk_available &&
                          probe.autolab.sdk_is_32bit !== null &&
                          probe.autolab.sdk_is_32bit !== undefined && (
                            <span
                              className="px-1.5 py-0.5 rounded text-[10px] font-mono"
                              style={{
                                backgroundColor: "rgba(59, 130, 246, 0.14)",
                                color: "#3B82F6",
                              }}
                            >
                              {probe.autolab.sdk_is_32bit
                                ? t("inst.sdkArch32")
                                : t("inst.sdkArch64")}
                            </span>
                          )}
                        <span
                          className="px-2 py-0.5 rounded font-semibold text-[10px]"
                          style={{
                            backgroundColor: probe.autolab.sdk_available
                              ? "rgba(16, 185, 129, 0.15)"
                              : "var(--ec-bg)",
                            color: probe.autolab.sdk_available
                              ? "#10B981"
                              : "var(--ec-text-muted)",
                          }}
                        >
                          {probe.autolab.sdk_available
                            ? t("inst.sdkDetected")
                            : probe.autolab.sdk_supported_platform
                            ? t("inst.sdkNotFound")
                            : t("inst.sdkWindowsOnly")}
                        </span>
                      </div>
                    </div>

                    <input
                      type="text"
                      value={autolabSdkPath}
                      onChange={(e) => setAutolabSdkPath(e.target.value)}
                      placeholder="C:\Program Files\Metrohm Autolab\autolabsdk"
                      className="ec-input w-full font-mono text-[11px]"
                      aria-label={t("inst.sdkPathLabel")}
                    />

                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      <div className="space-y-1">
                        <span className="block text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                          {t("inst.hwSetupLabel")}
                        </span>
                        {discoveredSetups.length > 0 && (
                          <select
                            data-testid="hw-setup-select"
                            value={discoveredSetups.includes(hwSetupPath) ? hwSetupPath : ""}
                            onChange={(e) => setHwSetupPath(e.target.value)}
                            className="ec-input w-full font-mono text-[11px]"
                          >
                            <option value="">{t("inst.hwSetupAuto")}</option>
                            {discoveredSetups.map((p) => (
                              <option key={p} value={p}>
                                {p.split(/[\\/]/).slice(-2).join("/")}
                              </option>
                            ))}
                          </select>
                        )}
                        <div className="flex gap-1">
                          <input
                            type="text"
                            value={hwSetupPath}
                            onChange={(e) => setHwSetupPath(e.target.value)}
                            placeholder="HardwareSetup.xml"
                            className="ec-input flex-1 font-mono text-[11px]"
                          />
                          <button
                            type="button"
                            onClick={async () => {
                              const p = await pickXmlFileNative();
                              if (p) setHwSetupPath(p);
                            }}
                            className="ec-btn shrink-0 !px-2"
                          >
                            {t("inst.pickXml")}
                          </button>
                        </div>
                      </div>
                      <div className="space-y-1">
                        <span className="block text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                          {t("inst.noxProcedure")}
                        </span>
                        <div className="flex gap-1">
                          <input
                            type="text"
                            value={noxPath}
                            onChange={(e) => setNoxPath(e.target.value)}
                            placeholder="procedure.nox"
                            className="ec-input flex-1 font-mono text-[11px]"
                          />
                          <button
                            type="button"
                            onClick={async () => {
                              const p = await pickNoxFileNative();
                              if (p) setNoxPath(p);
                            }}
                            className="ec-btn shrink-0 !px-2"
                          >
                            {t("inst.pickNox")}
                          </button>
                        </div>
                      </div>
                    </div>
                  </div>
                )}

                {selectedDriverKind === "ExternalPlugin" && selectedPlugin && (
                  <div className="text-[11px] space-y-1">
                    <div className="font-semibold">
                      {selectedPlugin.name} v{selectedPlugin.version} ({selectedPlugin.vendor})
                    </div>
                    <div className="font-mono text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                      {selectedPlugin.executable} {selectedPlugin.args.join(" ")}
                    </div>
                    {selectedPlugin.description && (
                      <div style={{ color: "var(--ec-text-muted)" }}>
                        {selectedPlugin.description}
                      </div>
                    )}
                  </div>
                )}

                {/* Connect / Disconnect / Rescan / Red E-STOP Action Bar */}
                <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => void refreshProbe()}
                      className="ec-btn !text-[11px]"
                    >
                      <RefreshCw size={12} />
                      {t("inst.recheckSdk")}
                    </button>
                    {effectiveHal.connected && effectiveHal.capabilities && (
                      <span className="text-[11px] font-mono text-emerald-400">
                        {effectiveHal.capabilities.model} ({effectiveHal.capabilities.channels.length} ch)
                      </span>
                    )}
                  </div>

                  <div className="flex items-center gap-1.5">
                    {(effectiveHal.connected || effectiveHal.any_running) && (
                      <button
                        type="button"
                        data-testid="hub-modal-estop-btn"
                        disabled={busy}
                        onClick={() => void handleEstop()}
                        className="ec-btn !text-[11px] font-bold !border-red-500 !bg-red-600 !text-white hover:!bg-red-700"
                        title={t("hub.estopTitle")}
                      >
                        <AlertOctagon size={13} />
                        {t("hub.estopBtn")}
                      </button>
                    )}

                    {effectiveHal.connected ? (
                      <button
                        type="button"
                        data-testid="hub-disconnect-btn"
                        disabled={busy}
                        onClick={() => void handleHalDisconnect()}
                        className="ec-btn !text-[11px]"
                      >
                        <Unplug size={13} />
                        {t("inst.disconnect")}
                      </button>
                    ) : (
                      <button
                        type="button"
                        data-testid="hub-connect-btn"
                        disabled={busy || !isTauriRuntime()}
                        onClick={() => void handleHalConnect()}
                        className="ec-btn ec-btn-primary !text-[11px]"
                      >
                        <Plug size={13} />
                        {t("inst.connect")}
                      </button>
                    )}
                  </div>
                </div>
              </div>

              {/* Channels & Hardware Capabilities Grid */}
              {channels.length > 0 && (
                <div className="space-y-1.5">
                  <div className="font-semibold text-[11px]">{t("hub.channelsTitle")}</div>
                  <div
                    data-testid="hub-channels-grid"
                    className="grid grid-cols-1 sm:grid-cols-2 gap-2"
                  >
                    {channels.map((ch) => {
                      const selected = ch.channel_id === activeChannel?.channel_id;
                      const badge = stateBadgeStyle(ch.state);
                      return (
                        <button
                          key={ch.channel_id}
                          type="button"
                          data-testid={`hub-channel-btn-${ch.channel_id}`}
                          onClick={() => setSelectedChannelId(ch.channel_id)}
                          className="ec-panel-elevated text-left rounded-lg border p-2.5 space-y-1.5 transition-all cursor-pointer"
                          style={{
                            borderColor: selected ? "var(--ec-accent)" : "var(--ec-border)",
                          }}
                        >
                          <div className="flex items-center justify-between gap-1.5">
                            <span className="font-bold text-[11px]">{ch.label}</span>
                            <div className="flex items-center gap-1">
                              <span
                                className="px-1.5 py-0.5 rounded text-[9px] font-semibold"
                                style={{
                                  backgroundColor: ch.has_eis
                                    ? "rgba(59, 130, 246, 0.14)"
                                    : "var(--ec-bg)",
                                  color: ch.has_eis ? "#3B82F6" : "var(--ec-text-muted)",
                                }}
                              >
                                {ch.has_eis ? t("hub.eisCapable") : t("hub.dcOnly")}
                              </span>
                              <span
                                className="px-1.5 py-0.5 rounded text-[9px] font-semibold"
                                style={{ backgroundColor: badge.bg, color: badge.fg }}
                              >
                                {t(stateLabelKey(ch.state))}
                              </span>
                            </div>
                          </div>
                          <div
                            className="text-[10px] font-mono flex flex-wrap items-center justify-between gap-1"
                            style={{ color: "var(--ec-text-muted)" }}
                          >
                            <span>
                              E: [{ch.e_min_v.toFixed(1)}, {ch.e_max_v.toFixed(1)}] V · |I| ≤{" "}
                              {ch.i_max_a.toFixed(2)} A
                            </span>
                            {(ch.device_serial || ch.channel_serial) && (
                              <span>
                                {t("hub.channelDeviceSerial")}:{" "}
                                {[ch.device_serial, ch.channel_serial].filter(Boolean).join(" / ")}
                              </span>
                            )}
                            {ch.is_online === false && (
                              <span className="text-amber-500 font-sans font-semibold">
                                {t("hub.channelOffline")}
                              </span>
                            )}
                          </div>
                          {ch.state === "Running" && (
                            <div className="space-y-1">
                              <div className="text-[10px] font-mono text-emerald-400">
                                {ch.points_streamed ?? 0} pts ({(ch.progress_pct ?? 0).toFixed(0)}%)
                              </div>
                              <div
                                className="w-full h-1.5 rounded-full overflow-hidden"
                                style={{ backgroundColor: "var(--ec-bg)" }}
                              >
                                <div
                                  className="h-full transition-all"
                                  style={{
                                    width: `${ch.progress_pct ?? 0}%`,
                                    backgroundColor: "var(--ec-accent)",
                                  }}
                                />
                              </div>
                            </div>
                          )}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              {/* 6 Classic Experiment Recipes (1-Click Apply) + .ecrecipe.json Share */}
              <div className="ec-panel-elevated rounded-lg border p-3 space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 font-semibold text-[11px]">
                    <Sparkles size={13} style={{ color: "var(--ec-accent)" }} />
                    <span>{t("hub.recipesTitle")}</span>
                  </div>
                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      data-testid="hub-recipe-import-btn"
                      onClick={() => void handleImportRecipe()}
                      disabled={!isTauriRuntime()}
                      className="ec-btn !py-0.5 !px-2 !text-[10px] disabled:opacity-40"
                    >
                      <Upload size={11} />
                      {t("hub.recipeImport")}
                    </button>
                    <button
                      type="button"
                      data-testid="hub-recipe-export-btn"
                      onClick={() => void handleExportRecipe()}
                      disabled={!isTauriRuntime()}
                      className="ec-btn !py-0.5 !px-2 !text-[10px] disabled:opacity-40"
                    >
                      <Download size={11} />
                      {t("hub.recipeExport")}
                    </button>
                  </div>
                </div>

                <div
                  data-testid="hub-recipe-presets"
                  className="grid grid-cols-2 sm:grid-cols-3 gap-1.5"
                >
                  {presets.map((preset) => {
                    const key = recipeLabelKey(preset.preset_id);
                    const isActive = sequence.preset_id && sequence.preset_id === preset.preset_id;
                    return (
                      <button
                        key={preset.preset_id ?? preset.name}
                        type="button"
                        data-testid={`recipe-preset-${preset.preset_id ?? preset.name}`}
                        onClick={() => handleApplyPreset(preset)}
                        className={`ec-btn !text-[11px] !py-1.5 justify-start truncate ${
                          isActive ? "ec-btn-primary" : ""
                        }`}
                        title={preset.description}
                      >
                        <span className="truncate">{key ? t(key) : preset.name}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Visual Step Sequencer */}
              <div
                data-testid="hub-step-sequencer"
                className="ec-panel-elevated rounded-lg border p-3 space-y-2.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="font-semibold text-[11px]">
                    {t("hub.sequencerTitle")} ({sequence.steps.length})
                  </div>
                  <div className="flex items-center gap-1">
                    <select
                      aria-label={t("hub.addStep")}
                      value={addStepType}
                      onChange={(e) =>
                        setAddStepType(e.target.value as ExperimentStep["technique"])
                      }
                      className="ec-input !py-0.5 !text-[11px]"
                    >
                      {STEP_TECHNIQUES.map((tech) => (
                        <option key={tech} value={tech}>
                          {tech}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      data-testid="hub-add-step-btn"
                      onClick={handleAddStep}
                      className="ec-btn !py-0.5 !px-2 !text-[11px]"
                    >
                      <Plus size={12} />
                      {t("hub.addStep")}
                    </button>
                  </div>
                </div>

                <div className="space-y-1.5 max-h-56 overflow-y-auto pr-0.5">
                  {sequence.steps.map((step, idx) => (
                    <div
                      key={`${step.technique}-${idx}`}
                      data-testid={`hub-step-row-${idx}`}
                      className="rounded-md border p-2 space-y-1.5"
                      style={{
                        borderColor: "var(--ec-border)",
                        backgroundColor: "var(--ec-bg)",
                      }}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-1.5">
                          <span className="font-mono text-[10px] font-bold px-1.5 py-0.5 rounded bg-slate-500/20">
                            #{idx + 1}
                          </span>
                          <span
                            className="font-bold text-[11px]"
                            style={{ color: "var(--ec-accent)" }}
                          >
                            {step.technique}
                          </span>
                          {renderStepTooltip(step.technique)}
                        </div>
                        <div className="flex items-center gap-1">
                          <button
                            type="button"
                            disabled={idx === 0}
                            onClick={() => handleMoveStep(idx, -1)}
                            className="ec-btn !p-1 disabled:opacity-30"
                            aria-label="Move Up"
                          >
                            <ArrowUp size={11} />
                          </button>
                          <button
                            type="button"
                            disabled={idx === sequence.steps.length - 1}
                            onClick={() => handleMoveStep(idx, 1)}
                            className="ec-btn !p-1 disabled:opacity-30"
                            aria-label="Move Down"
                          >
                            <ArrowDown size={11} />
                          </button>
                          <button
                            type="button"
                            onClick={() => handleDeleteStep(idx)}
                            className="ec-btn !p-1 text-red-400"
                            aria-label="Delete Step"
                          >
                            <Trash2 size={11} />
                          </button>
                        </div>
                      </div>

                      {/* Concise Inline Technique Parameter Editors */}
                      <div className="grid grid-cols-2 sm:grid-cols-4 gap-1.5 text-[10px]">
                        {step.technique === "OCV" && (
                          <>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>Duration (s)</span>
                              <input
                                type="number"
                                step="1"
                                value={step.duration_s}
                                onChange={(e) =>
                                  handlePatchStep(idx, { duration_s: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>dt (s)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.sample_interval_s}
                                onChange={(e) =>
                                  handlePatchStep(idx, {
                                    sample_interval_s: Number(e.target.value),
                                  })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                          </>
                        )}

                        {step.technique === "CV" && (
                          <>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>E_min (V)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.e_vertex2_v}
                                onChange={(e) => {
                                  const v = Number(e.target.value);
                                  handlePatchStep(idx, {
                                    e_start_v: v,
                                    e_vertex2_v: v,
                                    e_end_v: v,
                                  });
                                }}
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>E_max (V)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.e_vertex1_v}
                                onChange={(e) =>
                                  handlePatchStep(idx, { e_vertex1_v: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>Scan (mV/s)</span>
                              <input
                                type="number"
                                step="5"
                                value={Number((step.scan_rate_v_s * 1000).toFixed(3))}
                                onChange={(e) =>
                                  handlePatchStep(idx, {
                                    scan_rate_v_s: Number(e.target.value) / 1000,
                                  })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>Cycles</span>
                              <input
                                type="number"
                                min={1}
                                step="1"
                                value={step.cycles}
                                onChange={(e) =>
                                  handlePatchStep(idx, { cycles: Math.max(1, Number(e.target.value)) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                          </>
                        )}

                        {step.technique === "LSV" && (
                          <>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>E_start (V)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.e_start_v}
                                onChange={(e) =>
                                  handlePatchStep(idx, { e_start_v: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>E_end (V)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.e_end_v}
                                onChange={(e) =>
                                  handlePatchStep(idx, { e_end_v: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>Scan (mV/s)</span>
                              <input
                                type="number"
                                step="1"
                                value={Number((step.scan_rate_v_s * 1000).toFixed(3))}
                                onChange={(e) =>
                                  handlePatchStep(idx, {
                                    scan_rate_v_s: Number(e.target.value) / 1000,
                                  })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                          </>
                        )}

                        {step.technique === "GCD" && (
                          <>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>I (mA)</span>
                              <input
                                type="number"
                                step="0.5"
                                value={Number((step.current_a * 1000).toFixed(4))}
                                onChange={(e) =>
                                  handlePatchStep(idx, {
                                    current_a: Number(e.target.value) / 1000,
                                  })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>E_min (V)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.e_min_v}
                                onChange={(e) =>
                                  handlePatchStep(idx, { e_min_v: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>E_max (V)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.e_max_v}
                                onChange={(e) =>
                                  handlePatchStep(idx, { e_max_v: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>Cycles</span>
                              <input
                                type="number"
                                min={1}
                                step="1"
                                value={step.cycles}
                                onChange={(e) =>
                                  handlePatchStep(idx, { cycles: Math.max(1, Number(e.target.value)) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                          </>
                        )}

                        {step.technique === "PEIS" && (
                          <>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>f_hi (Hz)</span>
                              <input
                                type="number"
                                value={step.f_start_hz}
                                onChange={(e) =>
                                  handlePatchStep(idx, { f_start_hz: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>f_lo (Hz)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.f_end_hz}
                                onChange={(e) =>
                                  handlePatchStep(idx, { f_end_hz: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>AC (mV)</span>
                              <input
                                type="number"
                                step="1"
                                value={step.amplitude_mv}
                                onChange={(e) =>
                                  handlePatchStep(idx, { amplitude_mv: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>E_dc (V)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.dc_potential_v}
                                onChange={(e) =>
                                  handlePatchStep(idx, { dc_potential_v: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                          </>
                        )}

                        {step.technique === "GEIS" && (
                          <>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>f_hi (Hz)</span>
                              <input
                                type="number"
                                value={step.f_start_hz}
                                onChange={(e) =>
                                  handlePatchStep(idx, { f_start_hz: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>f_lo (Hz)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={step.f_end_hz}
                                onChange={(e) =>
                                  handlePatchStep(idx, { f_end_hz: Number(e.target.value) })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>I_ac (mA)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={Number((step.amplitude_a * 1000).toFixed(4))}
                                onChange={(e) =>
                                  handlePatchStep(idx, {
                                    amplitude_a: Number(e.target.value) / 1000,
                                  })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                            <label className="space-y-0.5">
                              <span style={{ color: "var(--ec-text-muted)" }}>I_dc (mA)</span>
                              <input
                                type="number"
                                step="0.1"
                                value={Number((step.dc_current_a * 1000).toFixed(4))}
                                onChange={(e) =>
                                  handlePatchStep(idx, {
                                    dc_current_a: Number(e.target.value) / 1000,
                                  })
                                }
                                className="ec-input w-full !py-0.5 font-mono"
                              />
                            </label>
                          </>
                        )}
                      </div>
                    </div>
                  ))}
                </div>

                {/* Estimated Time + Live SafetyInterlock Lamp + Start/Stop CTA */}
                <div
                  className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t"
                  style={{ borderColor: "var(--ec-border)" }}
                >
                  <div className="space-y-0.5 min-w-0">
                    <div className="flex items-center gap-2 text-[11px]">
                      <span style={{ color: "var(--ec-text-muted)" }}>
                        {t("hub.estDuration")}:{" "}
                        <strong className="font-mono">
                          {formatDurationHuman(safetyReport.estimated_duration_s)}
                        </strong>
                      </span>
                      <span
                        data-testid="hub-safety-lamp"
                        className="inline-flex items-center gap-1 px-2 py-0.5 rounded font-semibold text-[10px]"
                        style={{
                          backgroundColor: safetyReport.ok
                            ? "rgba(16, 185, 129, 0.15)"
                            : "rgba(239, 68, 68, 0.15)",
                          color: safetyReport.ok ? "#10B981" : "#EF4444",
                        }}
                      >
                        {safetyReport.ok ? <ShieldCheck size={11} /> : <ShieldAlert size={11} />}
                        {safetyReport.ok ? t("hub.safetyPass") : t("hub.safetyFail")}
                      </span>
                    </div>
                    {!safetyReport.ok && safetyReport.violations.length > 0 && (
                      <div className="text-[10px] text-red-400 truncate max-w-md">
                        {formatInstrumentError(
                          safetyReport.violations[0].detail
                            ? `${safetyReport.violations[0].code}|${safetyReport.violations[0].detail}`
                            : safetyReport.violations[0].code,
                          dict
                        )}
                      </div>
                    )}
                  </div>

                  {activeChannel?.state === "Running" ? (
                    <button
                      type="button"
                      data-testid="hub-stop-channel-btn"
                      disabled={busy}
                      onClick={() => void handleStopChannel(activeChannel.channel_id)}
                      className="ec-btn"
                    >
                      <Square size={12} />
                      {t("hub.stopChannel")}
                    </button>
                  ) : (
                    <button
                      type="button"
                      data-testid="hub-start-sequence-btn"
                      disabled={
                        busy ||
                        !effectiveHal.connected ||
                        !safetyReport.ok ||
                        !isTauriRuntime()
                      }
                      onClick={() => void handleStartSequence()}
                      className="ec-btn ec-btn-primary disabled:opacity-40"
                    >
                      <Play size={12} />
                      {t("hub.startSequence")}
                    </button>
                  )}
                </div>
              </div>

              {/* E-STOP Event Audit Log */}
              {effectiveHal.estop_log.length > 0 && (
                <div className="space-y-1 pt-1">
                  <div className="font-semibold text-[11px] text-red-400">
                    {t("hub.estopLogTitle")}
                  </div>
                  <div className="max-h-24 overflow-y-auto space-y-1 font-mono text-[10px]">
                    {effectiveHal.estop_log.map((ev, i) => (
                      <div
                        key={`${ev.timestamp_iso8601}-${i}`}
                        className="rounded border border-red-500/40 bg-red-500/5 px-2 py-1 flex items-center justify-between gap-2"
                      >
                        <span className="truncate">
                          [{ev.driver_id}] {ev.reason}
                        </span>
                        <span className="shrink-0 opacity-75">{ev.timestamp_iso8601}</span>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
