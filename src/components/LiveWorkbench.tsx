import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ECharts, EChartsOption } from "echarts";
import {
  Activity,
  AlertOctagon,
  AlertTriangle,
  ArrowDown,
  ArrowRight,
  ArrowUp,
  CheckCircle2,
  Clock,
  Cpu,
  Download,
  FileCode2,
  FolderOpen,
  FolderSync,
  Layers,
  PanelLeftClose,
  PanelLeftOpen,
  Play,
  Plug,
  Plus,
  RotateCcw,
  Search,
  Settings,
  ShieldAlert,
  ShieldCheck,
  Square,
  Trash2,
  Unplug,
  Upload,
  X,
  Zap,
} from "lucide-react";
import {
  backend,
  isTauriRuntime,
  pickFolderNative,
  pickMpsFileNative,
  pickRecipeOpenNative,
  pickRecipeSaveNative,
} from "../api/bridge";
import { useAllLiveTelemetry } from "../hooks/useLiveTelemetryStore";
import { useI18n, type TranslationKey } from "../i18n";
import { formatInstrumentError } from "../i18n/diagnostics";
import type {
  ChannelCapabilities,
  ChannelTelemetrySnapshot,
  DatasetSummary,
  DownsampledSeries,
  DriverKind,
  ExperimentCompletedEvent,
  ExperimentSequence,
  ExperimentStep,
  HalEnvironmentProbe,
  HalHubStatus,
  InstrumentState,
  WatchFolderStatus,
} from "../types/electrochem";
import { EChartCanvas } from "./EChartCanvas";
import { InstrumentSettingsDrawer } from "./InstrumentSettingsDrawer";
import { LiveMonitorPanel } from "./LiveMonitorPanel";
import { StepParamEditor } from "./StepParamEditor";
import {
  COMMON_QUICK_TECHNIQUES,
  createDefaultStep,
  DEFAULT_RECIPE_PRESETS,
  evaluateClientSafetyPreflight,
  formatDurationHuman,
  formatStepChainLabel,
  presetTitleKey,
  RECIPE_CATEGORIES,
  type RecipeCategory,
  requiresEisTechnique,
  STEP_TECHNIQUES,
} from "./instrumentRecipes";

export type WorkbenchDriverSelection = DriverKind | "watch" | `plugin:${string}`;

export interface LiveWorkbenchProps {
  datasets: DatasetSummary[];
  watchStatus: WatchFolderStatus;
  onWatchStatusChange: (st: WatchFolderStatus) => void;
  halStatus: HalHubStatus;
  onHalStatusChange: (st: HalHubStatus) => void;
  lastCompletedEvent: ExperimentCompletedEvent | null;
  onDismissCompletedEvent: () => void;
  lastLiveDataset: DatasetSummary | null;
  autoFollowLive: boolean;
  onToggleAutoFollow: () => void;
  onTriggerEstop: () => void;
  onGoToAnalysis: (datasetId: string | null) => void;
  /** Controlled left control-column open state (synced with TopRibbon). */
  leftOpen?: boolean;
  /** Controlled left control-column toggle handler (synced with TopRibbon). */
  onToggleLeft?: () => void;
  /** Optional test/caller override for environment probe snapshot. */
  probeOverride?: HalEnvironmentProbe;
  /** Optional test/caller override for initial driver selection. */
  initialDriver?: WorkbenchDriverSelection;
  /** Optional test/caller override for initial left tab. */
  initialControlTab?: "quick" | "all" | "sequence" | "custom_mps";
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
    default_data_dir: null,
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
    case "Completed":
      return "hub.stateCompleted";
    case "Fault":
      return "hub.stateFault";
    default:
      return "hub.stateDisconnected";
  }
}

function stateBadgeColors(state: InstrumentState): { bg: string; fg: string; border: string } {
  switch (state) {
    case "Running":
      return {
        bg: "rgba(16, 185, 129, 0.16)",
        fg: "#10B981",
        border: "rgba(16, 185, 129, 0.45)",
      };
    case "Completed":
      return {
        bg: "rgba(59, 130, 246, 0.16)",
        fg: "#3B82F6",
        border: "rgba(59, 130, 246, 0.45)",
      };
    case "Paused":
    case "Armed":
      return {
        bg: "rgba(245, 158, 11, 0.16)",
        fg: "#F59E0B",
        border: "rgba(245, 158, 11, 0.45)",
      };
    case "Fault":
      return {
        bg: "rgba(239, 68, 68, 0.18)",
        fg: "#EF4444",
        border: "rgba(239, 68, 68, 0.5)",
      };
    case "Idle":
      return {
        bg: "rgba(16, 185, 129, 0.10)",
        fg: "#10B981",
        border: "var(--ec-border)",
      };
    default:
      return {
        bg: "rgba(148, 163, 184, 0.12)",
        fg: "var(--ec-text-muted)",
        border: "var(--ec-border)",
      };
  }
}

function formatAutoCurrent(amps: number | null | undefined): { value: string; unit: string } {
  if (amps === null || amps === undefined || !Number.isFinite(amps)) {
    return { value: "—", unit: "mA" };
  }
  const abs = Math.abs(amps);
  if (abs === 0) return { value: "0.000", unit: "mA" };
  if (abs < 1e-6) return { value: (amps * 1e9).toFixed(2), unit: "nA" };
  if (abs < 1e-3) return { value: (amps * 1e6).toFixed(2), unit: "µA" };
  if (abs < 1.0) return { value: (amps * 1e3).toFixed(3), unit: "mA" };
  return { value: amps.toFixed(4), unit: "A" };
}

function formatElapsedClock(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || !Number.isFinite(sec) || sec < 0) return "00:00";
  const total = Math.floor(sec);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

function basenameOfPath(p: string | null | undefined): string {
  if (!p) return "";
  const parts = p.split(/[\\/]/);
  return parts[parts.length - 1] || p;
}

function axesForTechnique(
  technique: string | undefined,
  availableCols: string[]
): { xCol: string; yCol: string; isNyquist: boolean } {
  const tech = (technique ?? "").toUpperCase();
  if (
    (tech === "PEIS" || tech === "GEIS" || tech === "EIS") &&
    availableCols.includes("z_re_ohm") &&
    availableCols.includes("z_im_ohm")
  ) {
    return { xCol: "z_re_ohm", yCol: "z_im_ohm", isNyquist: true };
  }
  if (
    (tech === "CV" || tech === "LSV") &&
    availableCols.includes("e_we_v") &&
    availableCols.includes("current_a")
  ) {
    return { xCol: "e_we_v", yCol: "current_a", isNyquist: false };
  }
  if (availableCols.includes("time_s") && availableCols.includes("e_we_v")) {
    return { xCol: "time_s", yCol: "e_we_v", isNyquist: false };
  }
  if (availableCols.includes("z_re_ohm") && availableCols.includes("z_im_ohm")) {
    return { xCol: "z_re_ohm", yCol: "z_im_ohm", isNyquist: true };
  }
  return {
    xCol: availableCols[0] ?? "time_s",
    yCol: availableCols[1] ?? "e_we_v",
    isNyquist: false,
  };
}

function getSourceBadgeText(
  source: string | null | undefined,
  t: (k: TranslationKey) => string
): string {
  switch (source) {
    case "com+file":
      return t("workbench.sourceComFile");
    case "com":
      return t("workbench.sourceCom");
    case "file":
      return t("workbench.sourceFile");
    case "simulator":
      return t("workbench.sourceSim");
    default:
      return source ? source.toUpperCase() : "—";
  }
}

export const LiveWorkbench: React.FC<LiveWorkbenchProps> = ({
  datasets,
  watchStatus,
  onWatchStatusChange,
  halStatus,
  onHalStatusChange,
  lastCompletedEvent,
  onDismissCompletedEvent,
  lastLiveDataset,
  autoFollowLive,
  onToggleAutoFollow,
  onTriggerEstop,
  onGoToAnalysis,
  leftOpen: controlledLeftOpen,
  onToggleLeft: controlledOnToggleLeft,
  probeOverride,
  initialDriver,
  initialControlTab = "quick",
}) => {
  const { t, dict } = useI18n();
  const telemetryByChannel = useAllLiveTelemetry();
  const chartInstanceRef = useRef<ECharts | null>(null);
  const probedOnceRef = useRef(false);
  const seriesFetchTimerRef = useRef<number | null>(null);
  const lastSeriesFetchMsRef = useRef<number>(0);

  const [probe, setProbe] = useState<HalEnvironmentProbe>(probeOverride ?? DEFAULT_PROBE);
  const [probing, setProbing] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [internalFocusMode, setInternalFocusMode] = useState(false);
  const focusMode =
    controlledLeftOpen !== undefined ? !controlledLeftOpen : internalFocusMode;
  const toggleLeftSidebar = () => {
    if (controlledOnToggleLeft) controlledOnToggleLeft();
    else setInternalFocusMode((v) => !v);
  };
  const [allowEisOverride, setAllowEisOverride] = useState(false);
  const [leftWidth, setLeftWidth] = useState(352);
  const [recipeCategory, setRecipeCategory] = useState<RecipeCategory>("all");
  const [recipeSearch, setRecipeSearch] = useState("");

  const [driverSel, setDriverSel] = useState<WorkbenchDriverSelection>(
    initialDriver ?? (halStatus.driver_kind ?? "BioLogicOleCom")
  );
  const [controlTab, setControlTab] = useState<"quick" | "all" | "sequence" | "custom_mps">(
    initialControlTab
  );
  const [showRecipeLibrary, setShowRecipeLibrary] = useState(false);
  const [selectedChannelId, setSelectedChannelId] = useState<number>(1);
  const [busy, setBusy] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // Driver path settings (managed inside InstrumentSettingsDrawer)
  const [eclabPath, setEclabPath] = useState("");
  const [eclibDllPath, setEclibDllPath] = useState("");
  const [autolabSdkPath, setAutolabSdkPath] = useState("");
  const [autolabHwSetupPath, setAutolabHwSetupPath] = useState("");
  const [autolabNoxPath, setAutolabNoxPath] = useState("");

  // Watch folder local input
  const [watchFolderInput, setWatchFolderInput] = useState(watchStatus.folder_path ?? "");

  // Experiment sequence & Quick Run metadata (OCV rest safe default)
  const [sequence, setSequence] = useState<ExperimentSequence>(() => ({
    ...DEFAULT_RECIPE_PRESETS[0],
    steps: DEFAULT_RECIPE_PRESETS[0].steps.map((s) => ({ ...s })),
  }));
  const [customFilePrefix, setCustomFilePrefix] = useState("");
  const [olecomExportDir, setOlecomExportDir] = useState("");

  // Drag-resize handler for left control column (280-520px)
  const startResizeLeft = useCallback(
    (e: React.MouseEvent) => {
      e.preventDefault();
      const startX = e.clientX;
      const startW = leftWidth;
      const onMove = (ev: MouseEvent) => {
        const next = Math.max(280, Math.min(520, startW + (ev.clientX - startX)));
        setLeftWidth(next);
      };
      const onUp = () => {
        window.removeEventListener("mousemove", onMove);
        window.removeEventListener("mouseup", onUp);
      };
      window.addEventListener("mousemove", onMove);
      window.addEventListener("mouseup", onUp);
    },
    [leftWidth]
  );

  // Live chart dataset selection & fetched series
  const [viewedDatasetId, setViewedDatasetId] = useState<string | null>(null);
  const [chartCleared, setChartCleared] = useState(false);
  const [chartResetKey, setChartResetKey] = useState(0);
  const [liveSeries, setLiveSeries] = useState<{
    series: DownsampledSeries;
    xCol: string;
    yCol: string;
    isNyquist: boolean;
    label: string;
    technique: string;
  } | null>(null);

  // Sync probeOverride if supplied (tests)
  useEffect(() => {
    if (probeOverride) setProbe(probeOverride);
  }, [probeOverride]);

  const runProbe = useCallback(
    async (forceRefresh: boolean) => {
      if (!isTauriRuntime() || probeOverride) return;
      setProbing(true);
      try {
        const res = await backend.halProbeDrivers({
          eclabPath: eclabPath.trim() || null,
          eclibDllPath: eclibDllPath.trim() || null,
          autolabSdkPath: autolabSdkPath.trim() || null,
          forceRefresh,
        });
        setProbe(res);
        if (res.biologic.default_data_dir) {
          setOlecomExportDir((prev) => prev || res.biologic.default_data_dir || "");
          setWatchFolderInput((prev) => prev || res.biologic.default_data_dir || "");
        }
      } catch (err) {
        setErrorMsg(formatInstrumentError(String(err), dict));
      } finally {
        setProbing(false);
      }
    },
    [probeOverride, eclabPath, eclibDllPath, autolabSdkPath, dict]
  );

  // Probe EXACTLY ONCE on mount (uses backend cache — never spams PowerShell)
  useEffect(() => {
    if (probedOnceRef.current || probeOverride) return;
    probedOnceRef.current = true;
    void runProbe(false);
  }, [probeOverride, runProbe]);

  // Keep watch folder input synchronized when backend auto-locks onto EC-Lab output dir
  useEffect(() => {
    if (watchStatus.folder_path && !watchFolderInput) {
      setWatchFolderInput(watchStatus.folder_path);
    }
  }, [watchStatus.folder_path, watchFolderInput]);

  // Channels & selected channel
  const channels = halStatus.capabilities?.channels ?? [];
  useEffect(() => {
    if (channels.length === 0) return;
    if (!channels.some((c) => c.channel_id === selectedChannelId)) {
      setSelectedChannelId(channels[0].channel_id);
    }
  }, [channels, selectedChannelId]);

  const activeChannel: ChannelCapabilities | null =
    channels.find((c) => c.channel_id === selectedChannelId) ?? channels[0] ?? null;

  const activeTelemetry: ChannelTelemetrySnapshot | null = activeChannel
    ? telemetryByChannel[activeChannel.channel_id] ?? null
    : null;

  const effectiveChannelState: InstrumentState =
    activeTelemetry?.state ?? activeChannel?.state ?? "Disconnected";

  // Resolve target dataset for the full-size live chart
  const activeDatasetId = useMemo(() => {
    if (autoFollowLive) {
      return (
        activeTelemetry?.active_dataset_id ??
        activeChannel?.active_dataset_id ??
        lastCompletedEvent?.dataset_id ??
        lastLiveDataset?.id ??
        viewedDatasetId ??
        datasets[0]?.id ??
        null
      );
    }
    return viewedDatasetId ?? activeChannel?.active_dataset_id ?? datasets[0]?.id ?? null;
  }, [
    autoFollowLive,
    activeTelemetry,
    activeChannel,
    lastCompletedEvent,
    lastLiveDataset,
    viewedDatasetId,
    datasets,
  ]);

  const activeDataset: DatasetSummary | null = useMemo(() => {
    if (!activeDatasetId) return null;
    if (lastLiveDataset && lastLiveDataset.id === activeDatasetId) return lastLiveDataset;
    return datasets.find((d) => d.id === activeDatasetId) ?? null;
  }, [activeDatasetId, datasets, lastLiveDataset]);

  // Fetch live series whenever active dataset or its row count updates
  const activeDatasetRows = activeDataset?.row_count ?? 0;
  const activeDatasetTech =
    activeTelemetry?.active_technique ??
    activeChannel?.active_technique ??
    activeDataset?.metadata.technique ??
    "OCV";

  useEffect(() => {
    if (!isTauriRuntime() || !activeDataset || chartCleared) return;
    let cancelled = false;
    const { xCol, yCol, isNyquist } = axesForTechnique(
      activeDatasetTech,
      activeDataset.available_columns
    );
    const executeFetch = () => {
      lastSeriesFetchMsRef.current = Date.now();
      backend
        .getPlotSeries(activeDataset.id, xCol, yCol, null, 3000)
        .then((series) => {
          if (cancelled) return;
          setLiveSeries({
            series,
            xCol,
            yCol,
            isNyquist,
            label: activeDataset.name,
            technique: activeDatasetTech,
          });
        })
        .catch(() => {});
    };

    const elapsed = Date.now() - lastSeriesFetchMsRef.current;
    if (elapsed >= 300) {
      executeFetch();
    } else {
      if (seriesFetchTimerRef.current !== null) {
        window.clearTimeout(seriesFetchTimerRef.current);
      }
      seriesFetchTimerRef.current = window.setTimeout(() => {
        seriesFetchTimerRef.current = null;
        if (!cancelled) executeFetch();
      }, Math.max(20, 300 - elapsed));
    }

    return () => {
      cancelled = true;
      if (seriesFetchTimerRef.current !== null) {
        window.clearTimeout(seriesFetchTimerRef.current);
        seriesFetchTimerRef.current = null;
      }
    };
  }, [activeDataset, activeDatasetRows, activeDatasetTech, chartCleared]);

  const isWatchOnly = driverSel === "watch";
  const isVirtual = driverSel === "VirtualPotentiostat" || halStatus.driver_kind === "VirtualPotentiostat";
  const needsOleComRegistration =
    probe.biologic.olecom_supported_platform &&
    !probe.biologic.olecom_registered &&
    driverSel === "BioLogicOleCom";

  const isOleComDriver = driverSel === "BioLogicOleCom";
  const sequenceUsesEis = useMemo(
    () => sequence.steps.some((s) => requiresEisTechnique(s.technique)),
    [sequence.steps]
  );
  const showOleComEisOverride = Boolean(
    isOleComDriver && activeChannel && !activeChannel.has_eis && sequenceUsesEis
  );
  const effectiveAllowEisOverride = isOleComDriver && allowEisOverride;

  // Reset manual EIS override whenever active channel or driver changes.
  useEffect(() => {
    setAllowEisOverride(false);
  }, [activeChannel?.channel_id, driverSel]);

  // Client-side safety preflight check
  const safetyReport = useMemo(
    () =>
      evaluateClientSafetyPreflight(activeChannel, sequence, halStatus.estop_latched, {
        allowEisOverride: effectiveAllowEisOverride,
      }),
    [activeChannel, sequence, halStatus.estop_latched, effectiveAllowEisOverride]
  );

  // Handlers
  const handleConnect = async () => {
    if (isWatchOnly) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const isPlugin = driverSel.startsWith("plugin:");
      const driverKind: DriverKind = isPlugin
        ? "ExternalPlugin"
        : (driverSel as DriverKind);
      const st = await backend.halConnect({
        driver_kind: driverKind,
        eclab_path: eclabPath.trim() || null,
        eclib_dll_path: eclibDllPath.trim() || null,
        autolab_sdk_path: autolabSdkPath.trim() || null,
        plugin_id: isPlugin ? driverSel.slice("plugin:".length) : null,
      });
      onHalStatusChange(st);
      if (st.last_error) {
        setErrorMsg(formatInstrumentError(st.last_error, dict));
      }
      // Refresh watch status too in case backend auto-locked onto a running EC-Lab file
      backend.watchFolderStatus().then(onWatchStatusChange).catch(() => {});
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    } finally {
      setBusy(false);
    }
  };

  const handleDisconnect = async () => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const st = await backend.halDisconnect();
      onHalStatusChange(st);
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    } finally {
      setBusy(false);
    }
  };

  const handleStartExperiment = async () => {
    if (!activeChannel) return;
    setBusy(true);
    setErrorMsg(null);
    setChartCleared(false);
    onDismissCompletedEvent();
    try {
      const st = await backend.halStartSequence({
        channelId: activeChannel.channel_id,
        sequence,
        olecomExportDir: olecomExportDir.trim() || probe.biologic.default_data_dir || null,
        autolabNoxPath: autolabNoxPath.trim() || null,
        autolabHwSetupPath: autolabHwSetupPath.trim() || null,
        customFilePrefix: customFilePrefix.trim() || null,
        allowEisOverride: effectiveAllowEisOverride,
      });
      onHalStatusChange(st);
      backend.watchFolderStatus().then(onWatchStatusChange).catch(() => {});
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    } finally {
      setBusy(false);
    }
  };

  const handleStopChannel = async (channelId: number) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const st = await backend.halStopChannel(channelId);
      onHalStatusChange(st);
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    } finally {
      setBusy(false);
    }
  };

  const handleResetEstop = async () => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const st = await backend.halResetEstop();
      onHalStatusChange(st);
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    } finally {
      setBusy(false);
    }
  };

  const handleStartWatch = async () => {
    const dir = watchFolderInput.trim() || probe.biologic.default_data_dir || "";
    if (!dir) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const st = await backend.watchFolderStart(dir);
      onWatchStatusChange(st);
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    } finally {
      setBusy(false);
    }
  };

  const handleStopWatch = async () => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const st = await backend.watchFolderStop();
      onWatchStatusChange(st);
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenFolder = async (path: string) => {
    try {
      await backend.openPathInExplorer(path);
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    }
  };

  const handleLoadRecipe = async () => {
    if (!isTauriRuntime()) return;
    const p = await pickRecipeOpenNative();
    if (!p) return;
    try {
      const loaded = await backend.halLoadRecipe(p);
      setSequence(loaded);
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    }
  };

  const handleSaveRecipe = async () => {
    if (!isTauriRuntime()) return;
    const p = await pickRecipeSaveNative(`${sequence.preset_id ?? "experiment"}.ecrecipe.json`);
    if (!p) return;
    try {
      await backend.halSaveRecipe(p, sequence);
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    }
  };

  const handleLoadCustomMps = async () => {
    if (!isTauriRuntime()) return;
    const p = await pickMpsFileNative();
    if (!p) return;
    setErrorMsg(null);
    try {
      const summary = await backend.halInspectMpsTemplate(p);
      setSequence({
        schema_version: "1.8.0",
        name: summary.file_name,
        description: summary.techniques.join(" → ") || "Custom EC-Lab .mps template",
        preset_id: null,
        category: "basic",
        steps: [
          {
            technique: "CUSTOM_MPS",
            template_path: summary.path,
            summary_techniques: summary.techniques,
          },
        ],
        created_at_iso8601: new Date().toISOString(),
      });
    } catch (err) {
      setErrorMsg(formatInstrumentError(String(err), dict));
    }
  };

  const filteredPresets = useMemo(() => {
    const q = recipeSearch.trim().toLowerCase();
    return DEFAULT_RECIPE_PRESETS.filter((preset) => {
      if (recipeCategory !== "all" && preset.category !== recipeCategory) return false;
      if (!q) return true;
      const key = presetTitleKey(preset.preset_id);
      const localName = key ? t(key as TranslationKey) : preset.name;
      const chainLabel = formatStepChainLabel(preset.steps);
      return (
        localName.toLowerCase().includes(q) ||
        preset.name.toLowerCase().includes(q) ||
        preset.description.toLowerCase().includes(q) ||
        chainLabel.toLowerCase().includes(q) ||
        preset.steps.some((s) => s.technique.toLowerCase().includes(q))
      );
    });
  }, [recipeCategory, recipeSearch, t]);

  const updateStep = (idx: number, next: ExperimentStep) => {
    setSequence((prev) => ({
      ...prev,
      steps: prev.steps.map((s, i) => (i === idx ? next : s)),
    }));
  };

  const moveStep = (idx: number, dir: -1 | 1) => {
    setSequence((prev) => {
      const target = idx + dir;
      if (target < 0 || target >= prev.steps.length) return prev;
      const arr = [...prev.steps];
      [arr[idx], arr[target]] = [arr[target], arr[idx]];
      return { ...prev, steps: arr };
    });
  };

  // Digital meter values (prioritize 1 Hz COM telemetry, fallback to watch channel or dataset)
  const watchChannelMatch = useMemo(() => {
    const list = watchStatus.channels ?? [];
    if (list.length === 0) return null;
    return [...list].sort((a, b) => b.last_updated_epoch_ms - a.last_updated_epoch_ms)[0];
  }, [watchStatus.channels]);

  const meterEweV =
    activeTelemetry?.e_we_v ??
    activeChannel?.current_e_we_v ??
    watchChannelMatch?.current_e_we_v ??
    null;
  const meterIA =
    activeTelemetry?.current_a ??
    activeChannel?.current_i_a ??
    watchChannelMatch?.current_i_a ??
    null;
  const meterCurrentFmt = formatAutoCurrent(meterIA);
  const meterQMah = activeTelemetry?.charge_mah ?? activeChannel?.current_q_mah ?? null;
  const meterCycle =
    activeTelemetry?.cycle_number ??
    activeChannel?.current_cycle ??
    watchChannelMatch?.cycle_count ??
    activeDataset?.cycles.length ??
    null;
  const meterElapsed = activeTelemetry?.elapsed_s ?? activeChannel?.elapsed_s ?? 0;
  const meterPoints =
    activeTelemetry?.point_count ??
    activeChannel?.points_streamed ??
    watchChannelMatch?.point_count ??
    activeDataset?.row_count ??
    0;
  const meterSource =
    activeTelemetry?.telemetry_source ??
    activeChannel?.telemetry_source ??
    (watchStatus.active ? "file" : null);

  const realActiveFilePath =
    activeTelemetry?.active_file_path ??
    activeChannel?.active_file_path ??
    watchStatus.locked_file_path ??
    activeDataset?.source_path ??
    null;

  // Completion banner payload
  const showCompletedBanner =
    Boolean(lastCompletedEvent) || effectiveChannelState === "Completed";
  const completedFilePath =
    lastCompletedEvent?.final_file_path ?? realActiveFilePath;
  const completedDatasetId =
    lastCompletedEvent?.dataset_id ?? activeChannel?.active_dataset_id ?? activeDatasetId;

  // Build ECharts option for live trace
  const chartOption: EChartsOption = useMemo(() => {
    if (!liveSeries || liveSeries.series.x.length === 0) return {};
    const { x, y } = liveSeries.series;
    const isNyquist = liveSeries.isNyquist;
    const isCurrentY = liveSeries.yCol === "current_a";
    const data: [number, number][] = x.map((xv, i) => [
      xv,
      isNyquist ? -y[i] : isCurrentY ? y[i] * 1e3 : y[i],
    ]);

    const xName = isNyquist
      ? t("workbench.axisZre")
      : liveSeries.xCol === "e_we_v"
      ? t("workbench.axisPotential")
      : t("workbench.axisTime");
    const yName = isNyquist
      ? t("workbench.axisNegZim")
      : isCurrentY
      ? t("workbench.axisCurrent")
      : t("workbench.axisPotential");

    return {
      animation: false,
      grid: { left: 66, right: 24, top: 28, bottom: 48 },
      tooltip: {
        trigger: isNyquist ? "item" : "axis",
      },
      xAxis: {
        type: "value",
        name: xName,
        nameLocation: "middle",
        nameGap: 30,
        scale: true,
      },
      yAxis: {
        type: "value",
        name: yName,
        nameLocation: "middle",
        nameGap: 48,
        scale: true,
      },
      series: [
        {
          name: `${liveSeries.label} (${liveSeries.technique})`,
          type: isNyquist ? "scatter" : "line",
          showSymbol: isNyquist,
          symbolSize: isNyquist ? 6 : 3,
          smooth: false,
          large: true,
          largeThreshold: 500,
          sampling: "lttb",
          lineStyle: { width: 2 },
          data,
        },
      ],
    };
  }, [liveSeries, t]);

  const equalAspect = useMemo(() => {
    if (!liveSeries || !liveSeries.isNyquist || liveSeries.series.x.length === 0) return null;
    return {
      xValues: liveSeries.series.x,
      yValues: liveSeries.series.y.map((v) => -v),
    };
  }, [liveSeries]);

  const showProgressBar =
    effectiveChannelState === "Running" ||
    effectiveChannelState === "Armed" ||
    effectiveChannelState === "Paused" ||
    (activeChannel?.progress_pct ?? 0) > 0;
  const totalSteps = Math.max(1, sequence.steps.length);
  const currentStepIdx = Math.min(
    totalSteps - 1,
    Math.max(0, activeChannel?.current_step_index ?? 0)
  );
  const progressPct = (() => {
    if (activeChannel?.progress_pct != null && activeChannel.progress_pct > 0) {
      return Math.min(100, Math.max(0, activeChannel.progress_pct));
    }
    if (safetyReport.estimated_duration_s > 0 && meterElapsed > 0) {
      return Math.min(99, (meterElapsed / safetyReport.estimated_duration_s) * 100);
    }
    return 0;
  })();
  const etaSeconds = Math.max(0, safetyReport.estimated_duration_s - meterElapsed);

  return (
    <div
      data-testid="live-workbench"
      className="flex-1 flex flex-col min-h-0 overflow-hidden"
      style={{ backgroundColor: "var(--ec-bg)" }}
    >
      {/* Zone 1: Single-line Top Control Bar */}
      <div
        className="ec-panel border-b px-3 py-2 flex items-center justify-between gap-2 shrink-0 flex-wrap"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex items-center gap-2 flex-wrap min-w-0">
          <div className="flex items-center gap-1.5 text-xs font-semibold shrink-0">
            <Cpu size={14} style={{ color: "var(--ec-accent)" }} />
            <span className="hidden sm:inline">{t("workbench.driverLabel")}</span>
          </div>
          <select
            data-testid="workbench-driver-select"
            value={driverSel}
            onChange={(e) => setDriverSel(e.target.value as WorkbenchDriverSelection)}
            disabled={halStatus.connected}
            className="ec-input !py-1 !text-xs min-w-[200px] disabled:opacity-60"
          >
            <option value="BioLogicOleCom">{t("workbench.driverBioLogicOleCom")}</option>
            <option value="BioLogicEcLib">{t("workbench.driverBioLogicEcLib")}</option>
            <option value="MetrohmAutolab">{t("workbench.driverAutolabSdk")}</option>
            <option value="watch">{t("workbench.driverWatchOnly")}</option>
            {probe.plugins.map((pl) => (
              <option key={pl.id} value={`plugin:${pl.id}`}>
                {pl.vendor}: {pl.name}
              </option>
            ))}
            <option value="VirtualPotentiostat">{t("workbench.driverVirtual")}</option>
          </select>

          {!isWatchOnly && (
            <>
              {halStatus.connected ? (
                <button
                  type="button"
                  data-testid="workbench-disconnect-btn"
                  disabled={busy}
                  onClick={() => void handleDisconnect()}
                  className="ec-btn !py-1 !px-2.5 !text-xs"
                >
                  <Unplug size={13} />
                  <span>{t("workbench.disconnect")}</span>
                </button>
              ) : (
                <button
                  type="button"
                  data-testid="workbench-connect-btn"
                  disabled={busy}
                  onClick={() => void handleConnect()}
                  className="ec-btn ec-btn-primary !py-1 !px-2.5 !text-xs"
                >
                  <Plug size={13} />
                  <span>{busy ? t("workbench.connecting") : t("workbench.connect")}</span>
                </button>
              )}
            </>
          )}

          {halStatus.connected && halStatus.capabilities && (
            <span
              data-testid="workbench-connected-badge"
              className="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-mono"
              style={{
                backgroundColor: "color-mix(in srgb, var(--ec-running) 14%, transparent)",
                color: "var(--ec-running)",
              }}
            >
              <span
                className="inline-block w-1.5 h-1.5 rounded-full shrink-0"
                style={{ backgroundColor: "var(--ec-running)" }}
              />
              <span className="truncate max-w-[180px]">{halStatus.capabilities.model}</span>
            </span>
          )}
          {isVirtual && (
            <span
              data-testid="workbench-demo-banner"
              className="px-2 py-0.5 rounded-full text-[10px] font-mono"
              style={{
                backgroundColor: "var(--ec-surface-elevated)",
                color: "var(--ec-text-muted)",
              }}
              title={t("workbench.demoNotice")}
            >
              {t("workbench.demoTag")}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            data-testid="workbench-focus-toggle-btn"
            onClick={toggleLeftSidebar}
            className={`ec-btn !py-1 !px-2 !text-xs ${focusMode ? "ec-btn-primary" : ""}`}
            title={focusMode ? t("workbench.focusModeExit") : t("workbench.focusModeEnter")}
          >
            {focusMode ? <PanelLeftOpen size={13} /> : <PanelLeftClose size={13} />}
            <span className="hidden xl:inline">
              {focusMode ? t("workbench.focusModeExit") : t("workbench.focusModeEnter")}
            </span>
          </button>

          <button
            type="button"
            data-testid="workbench-settings-btn"
            onClick={() => setSettingsOpen(true)}
            className="ec-btn !py-1 !px-2.5 !text-xs relative"
          >
            <Settings size={13} />
            <span className="hidden md:inline">{t("workbench.settingsBtn")}</span>
            {needsOleComRegistration && (
              <span
                data-testid="workbench-settings-alert-dot"
                className="inline-block w-2 h-2 rounded-full bg-amber-500 animate-pulse"
              />
            )}
          </button>

          {halStatus.estop_latched && (
            <button
              type="button"
              data-testid="workbench-reset-estop-btn"
              onClick={() => void handleResetEstop()}
              className="ec-btn !py-1 !px-2.5 !text-xs"
            >
              <RotateCcw size={13} />
              <span>{t("workbench.resetEstop")}</span>
            </button>
          )}

          <button
            type="button"
            data-testid="workbench-estop-btn"
            onClick={onTriggerEstop}
            className="ec-btn !py-1 !px-3 !text-xs font-bold !border-red-500 !bg-red-600 !text-white hover:!bg-red-700"
          >
            <AlertOctagon size={13} />
            <span>{t("workbench.estopBtn")}</span>
          </button>
        </div>
      </div>

      {/* Inline non-blocking error or registration prompt */}
      {needsOleComRegistration && !errorMsg && (
        <div
          className="px-3 py-1.5 text-[11px] flex items-center justify-between gap-2 border-b shrink-0"
          style={{
            backgroundColor: "rgba(245, 158, 11, 0.12)",
            borderColor: "var(--ec-border)",
            color: "#F59E0B",
          }}
        >
          <span className="flex items-center gap-1.5">
            <AlertTriangle size={13} />
            {t("workbench.preflightNeedAction")}
          </span>
          <button
            type="button"
            onClick={() => setSettingsOpen(true)}
            className="ec-btn !py-0.5 !px-2 !text-[10px]"
          >
            {t("workbench.settingsBtn")}
          </button>
        </div>
      )}

      {errorMsg && (
        <div
          data-testid="workbench-error-banner"
          className="px-3 py-1.5 text-xs flex items-center justify-between gap-2 border-b shrink-0"
          style={{
            backgroundColor: "#7F1D1D",
            color: "#FEF2F2",
            borderColor: "var(--ec-border)",
          }}
        >
          <span className="truncate font-mono">{errorMsg}</span>
          <button
            type="button"
            onClick={() => setErrorMsg(null)}
            className="underline shrink-0 cursor-pointer"
          >
            {t("common.close")}
          </button>
        </div>
      )}

      {/* Main 2-Column Content: Resizable Left Control Column + Right Full-Size Live Area */}
      <div className="flex-1 flex flex-col lg:flex-row min-h-0 overflow-hidden">
        {/* Zone 2: Left Control Column */}
        {!focusMode && (
        <>
        <aside
          data-testid="workbench-left-column"
          className="ec-panel w-full lg:shrink-0 border-b lg:border-b-0 lg:border-r flex flex-col overflow-hidden"
          style={{
            borderColor: "var(--ec-border-subtle)",
            width: typeof window !== "undefined" && window.innerWidth >= 1024 ? `${leftWidth}px` : undefined,
          }}
        >
          {isWatchOnly ? (
            /* Occam's Razor Watch-Folder-Only Mode */
            <div data-testid="workbench-watch-only-panel" className="flex-1 overflow-y-auto p-3.5 space-y-3">
              <div className="flex items-center gap-1.5 text-xs font-semibold">
                <FolderSync size={14} style={{ color: "var(--ec-accent)" }} />
                <span>{t("workbench.watchPanelTitle")}</span>
              </div>

              <div className="space-y-1.5">
                <label className="text-[10px] font-medium" style={{ color: "var(--ec-text-muted)" }}>
                  {t("workbench.watchFolderLabel")}
                </label>
                <div className="flex items-center gap-1.5">
                  <input
                    type="text"
                    value={watchFolderInput}
                    onChange={(e) => setWatchFolderInput(e.target.value)}
                    placeholder={probe.biologic.default_data_dir ?? "Documents\\EC-Lab\\Data"}
                    className="ec-input flex-1 !py-1 !text-[11px] font-mono min-w-0"
                  />
                  <button
                    type="button"
                    disabled={!isTauriRuntime()}
                    onClick={async () => {
                      const p = await pickFolderNative();
                      if (p) setWatchFolderInput(p);
                    }}
                    className="ec-btn !py-1 !px-2 shrink-0 disabled:opacity-40"
                    title={t("workbench.browse")}
                  >
                    <FolderOpen size={12} />
                  </button>
                </div>

                <div className="flex flex-wrap gap-1.5">
                  {watchStatus.active ? (
                    <button
                      type="button"
                      data-testid="workbench-watch-stop-btn"
                      onClick={() => void handleStopWatch()}
                      className="ec-btn !py-1 !px-2.5 !text-xs flex-1 justify-center"
                    >
                      <Square size={12} />
                      <span>{t("workbench.watchStop")}</span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      data-testid="workbench-watch-start-btn"
                      disabled={busy || !watchFolderInput.trim()}
                      onClick={() => void handleStartWatch()}
                      className="ec-btn ec-btn-primary !py-1 !px-2.5 !text-xs flex-1 justify-center disabled:opacity-40"
                    >
                      <Play size={12} />
                      <span>{t("workbench.watchStart")}</span>
                    </button>
                  )}
                  {probe.biologic.default_data_dir && (
                    <button
                      type="button"
                      onClick={() => setWatchFolderInput(probe.biologic.default_data_dir ?? "")}
                      className="ec-btn ec-btn-ghost !py-1 !px-2 !text-[10px]"
                    >
                      {t("workbench.watchUseDefault")}
                    </button>
                  )}
                </div>
              </div>

              {watchStatus.locked_file_path && (
                <div className="ec-surface-soft px-2.5 py-2 text-[10px] font-mono break-all">
                  <div className="font-sans font-semibold mb-0.5" style={{ color: "var(--ec-accent)" }}>
                    {t("workbench.watchLockedFile")}
                  </div>
                  {watchStatus.locked_file_path}
                </div>
              )}

              <p className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("workbench.watchEmptyHint")}
              </p>

              <LiveMonitorPanel
                channels={watchStatus.channels ?? []}
                onInspectDataset={(did) => onGoToAnalysis(did)}
              />
            </div>
          ) : (
            /* Direct Control Mode — Quiet 3-Step Flow (1. Channel | 2. 4-Tab Setup | 3. Sticky Run Footer) */
            <>
              <div className="flex-1 min-h-0 overflow-y-auto p-3.5 space-y-4">
                {/* Step 1: Channel (compact single-line cards, no nested solid borders) */}
                <section className="space-y-1.5">
                  <div
                    className="text-[10px] font-semibold uppercase tracking-wider flex items-center justify-between"
                    style={{ color: "var(--ec-text-muted)" }}
                  >
                    <span>{t("workbench.step1Channel")}</span>
                    <span className="font-mono">{channels.length}</span>
                  </div>

                  {channels.length === 0 ? (
                    <div
                      className="ec-surface-soft p-3 text-[11px]"
                      style={{ color: "var(--ec-text-muted)" }}
                    >
                      {t("workbench.noChannels")}
                    </div>
                  ) : (
                    <div className="space-y-1.5">
                      {channels.map((ch) => {
                        const snap = telemetryByChannel[ch.channel_id];
                        const st = snap?.state ?? ch.state;
                        const colors = stateBadgeColors(st);
                        const isSelected = ch.channel_id === activeChannel?.channel_id;
                        const filePath = snap?.active_file_path ?? ch.active_file_path ?? null;
                        const dsId = snap?.active_dataset_id ?? ch.active_dataset_id ?? null;

                        return (
                          <div
                            key={ch.channel_id}
                            data-testid={`workbench-channel-card-${ch.channel_id}`}
                            onClick={() => setSelectedChannelId(ch.channel_id)}
                            className="ec-surface-soft px-2.5 py-2 cursor-pointer transition-colors"
                            style={{
                              boxShadow: isSelected
                                ? "inset 2px 0 0 var(--ec-accent)"
                                : undefined,
                            }}
                          >
                            <div className="flex items-center justify-between gap-2">
                              <div className="flex items-center gap-2 min-w-0">
                                <span
                                  className="inline-block w-2 h-2 rounded-full shrink-0"
                                  style={{ backgroundColor: colors.fg }}
                                />
                                <span className="font-mono text-xs font-semibold truncate">
                                  {ch.label}
                                </span>
                                {ch.channel_serial && (
                                  <span
                                    className="text-[10px] font-mono truncate"
                                    style={{ color: "var(--ec-text-muted)" }}
                                  >
                                    {ch.channel_serial}
                                  </span>
                                )}
                              </div>

                              <div className="flex items-center gap-1 shrink-0">
                                <span
                                  data-testid={`workbench-channel-state-${ch.channel_id}`}
                                  className="text-[10px] font-medium"
                                  style={{ color: colors.fg }}
                                >
                                  {t(stateLabelKey(st))}
                                </span>
                                {filePath && (
                                  <button
                                    type="button"
                                    data-testid={`workbench-open-folder-${ch.channel_id}`}
                                    onClick={(e) => {
                                      e.stopPropagation();
                                      void handleOpenFolder(filePath);
                                    }}
                                    title={basenameOfPath(filePath)}
                                    className="ec-btn ec-btn-ghost !p-1"
                                  >
                                    <FolderOpen size={11} />
                                  </button>
                                )}
                                {dsId && (
                                  <button
                                    type="button"
                                    data-testid={`workbench-send-analysis-${ch.channel_id}`}
                                    onClick={(e) => {
                                      e.stopPropagation();
                                      onGoToAnalysis(dsId);
                                    }}
                                    title={t("workbench.sendToAnalysis")}
                                    className="ec-btn ec-btn-ghost !p-1"
                                  >
                                    <ArrowRight size={11} />
                                  </button>
                                )}
                              </div>
                            </div>
                            {filePath && (
                              <div
                                className="text-[10px] font-mono truncate mt-0.5 pl-4"
                                style={{ color: "var(--ec-text-muted)" }}
                                title={filePath}
                              >
                                {basenameOfPath(filePath)}
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  )}
                </section>

                {/* Step 2: Experiment Setup (4 clear tabs: Quick | All Techniques | Sequence | .mps) */}
                <section className="space-y-2.5">
                  <div
                    className="text-[10px] font-semibold uppercase tracking-wider"
                    style={{ color: "var(--ec-text-muted)" }}
                  >
                    {t("workbench.step2Setup")}
                  </div>

                  <div
                    role="tablist"
                    data-testid="workbench-mode-tabs"
                    className="ec-segmented w-full grid grid-cols-4"
                  >
                    {(
                      [
                        ["quick", "workbench-tab-quick", t("workbench.tabCommon")],
                        ["all", "workbench-tab-all", t("workbench.tabAllTech")],
                        ["sequence", "workbench-tab-sequence", t("workbench.tabSequence")],
                        ["custom_mps", "workbench-tab-custom-mps", t("workbench.tabCustomMps")],
                      ] as const
                    ).map(([id, testId, label]) => {
                      const active = controlTab === id;
                      return (
                        <button
                          key={id}
                          type="button"
                          role="tab"
                          data-testid={testId}
                          aria-selected={active}
                          onClick={() => setControlTab(id)}
                          className="rounded-md py-1 px-1 text-[10px] font-medium cursor-pointer truncate transition-colors"
                          style={
                            active
                              ? {
                                  backgroundColor: "var(--ec-surface-elevated)",
                                  color: "var(--ec-text)",
                                }
                              : { color: "var(--ec-text-muted)" }
                          }
                        >
                          {label}
                        </button>
                      );
                    })}
                  </div>

                  {controlTab === "quick" && (
                    <div className="space-y-3">
                      {/* 6 Clear Single-Technique Buttons (Localized Name + Abbreviation) */}
                      <div
                        data-testid="workbench-common-techniques"
                        className="grid grid-cols-2 gap-1.5"
                      >
                        {COMMON_QUICK_TECHNIQUES.map((item) => {
                          const { technique: tech, labelKey } = item;
                          const active =
                            sequence.steps.length === 1 && sequence.steps[0].technique === tech;
                          const eisFlagFalse =
                            requiresEisTechnique(tech) &&
                            activeChannel !== null &&
                            !activeChannel.has_eis;
                          // Only hard-disable EIS on non-OLE-COM drivers; OLE-COM shows a yellow warning + override option.
                          const eisBlocked = eisFlagFalse && !isOleComDriver;
                          return (
                            <button
                              key={tech}
                              type="button"
                              data-testid={`workbench-quick-${tech.toLowerCase()}`}
                              disabled={eisBlocked}
                              onClick={() =>
                                setSequence({
                                  schema_version: "1.9.1",
                                  name: t(labelKey as TranslationKey),
                                  description: "",
                                  preset_id: null,
                                  category: "basic",
                                  steps: [createDefaultStep(tech)],
                                  created_at_iso8601: "",
                                })
                              }
                              title={
                                eisFlagFalse
                                  ? t("workbench.noEisWarning")
                                  : t(labelKey as TranslationKey)
                              }
                              className={`ec-btn !py-2 !px-2 !text-[11px] font-medium justify-center text-center leading-tight disabled:opacity-35 ${
                                active ? "ec-btn-primary" : ""
                              }`}
                            >
                              <span className="truncate">{t(labelKey as TranslationKey)}</span>
                            </button>
                          );
                        })}
                      </div>

                      {sequence.steps.length > 0 && (
                        <div className="ec-surface-soft p-3 space-y-2">
                          <div className="flex items-center justify-between text-[11px] font-semibold">
                            <span>{t("workbench.primaryParams")}</span>
                            <span
                              className="font-mono text-[10px]"
                              style={{ color: "var(--ec-text-muted)" }}
                            >
                              {sequence.steps[0].technique}
                            </span>
                          </div>
                          <StepParamEditor
                            step={sequence.steps[0]}
                            compact
                            onChange={(next) => updateStep(0, next)}
                            onPickCustomMps={() => void handleLoadCustomMps()}
                          />
                        </div>
                      )}

                      {/* Collapsible Experiment Templates (full 4-locale titles + step chain subtitle) */}
                      <div className="pt-0.5">
                        <button
                          type="button"
                          data-testid="workbench-recipe-library-toggle"
                          onClick={() => setShowRecipeLibrary((v) => !v)}
                          className="ec-btn ec-btn-ghost w-full justify-between !px-1 !py-1 !text-[11px]"
                          style={{ color: "var(--ec-text-muted)" }}
                        >
                          <span>{t("workbench.recipeLibraryToggle")}</span>
                          <span className="font-mono text-[10px]">
                            {showRecipeLibrary ? "−" : `+ ${DEFAULT_RECIPE_PRESETS.length}`}
                          </span>
                        </button>
                        {showRecipeLibrary && (
                          <div className="mt-1.5 space-y-1.5">
                            <div className="flex flex-wrap gap-1">
                              {RECIPE_CATEGORIES.map((cat) => {
                                const catKey: TranslationKey =
                                  cat === "basic"
                                    ? "workbench.catBasic"
                                    : cat === "storage"
                                    ? "workbench.catStorage"
                                    : cat === "impedance"
                                    ? "workbench.catImpedance"
                                    : cat === "catalysis"
                                    ? "workbench.catCatalysis"
                                    : "workbench.catAll";
                                return (
                                  <button
                                    key={cat}
                                    type="button"
                                    data-testid={`workbench-cat-${cat}`}
                                    onClick={() => setRecipeCategory(cat)}
                                    className={`ec-btn !py-0.5 !px-2 !text-[10px] ${
                                      recipeCategory === cat ? "ec-btn-primary" : ""
                                    }`}
                                  >
                                    {t(catKey)}
                                  </button>
                                );
                              })}
                            </div>
                            <div className="relative">
                              <Search
                                size={11}
                                className="absolute left-2 top-1/2 -translate-y-1/2 pointer-events-none"
                                style={{ color: "var(--ec-text-muted)" }}
                              />
                              <input
                                type="text"
                                value={recipeSearch}
                                onChange={(e) => setRecipeSearch(e.target.value)}
                                placeholder={t("workbench.recipeSearchPlaceholder")}
                                className="ec-input w-full !pl-6 !py-1 !text-[11px]"
                              />
                            </div>
                            <div
                              data-testid="workbench-recipe-list"
                              className="grid grid-cols-1 gap-1 max-h-52 overflow-y-auto"
                            >
                              {filteredPresets.map((preset) => {
                                const key = presetTitleKey(preset.preset_id);
                                const localTitle = key ? t(key as TranslationKey) : preset.name;
                                const chainLabel = formatStepChainLabel(preset.steps);
                                return (
                                  <button
                                    key={preset.preset_id}
                                    type="button"
                                    data-testid={`workbench-recipe-${preset.preset_id}`}
                                    onClick={() =>
                                      setSequence({
                                        ...preset,
                                        name: localTitle,
                                        steps: preset.steps.map((s) => ({ ...s })),
                                      })
                                    }
                                    className={`ec-btn !py-1.5 !px-2.5 flex-col !items-start !gap-0.5 text-left ${
                                      sequence.preset_id === preset.preset_id ? "ec-btn-primary" : ""
                                    }`}
                                    title={`${localTitle} (${chainLabel})`}
                                  >
                                    <span className="text-[11px] font-medium truncate w-full">
                                      {localTitle}
                                    </span>
                                    <span className="text-[9px] font-mono opacity-75 truncate w-full">
                                      {chainLabel}
                                    </span>
                                  </button>
                                );
                              })}
                            </div>
                          </div>
                        )}
                      </div>
                    </div>
                  )}

                  {controlTab === "all" && (
                    <div className="space-y-2.5">
                      <div className="flex flex-wrap gap-1">
                        {RECIPE_CATEGORIES.map((cat) => {
                          const catKey: TranslationKey =
                            cat === "basic"
                              ? "workbench.catBasic"
                              : cat === "storage"
                              ? "workbench.catStorage"
                              : cat === "impedance"
                              ? "workbench.catImpedance"
                              : cat === "catalysis"
                              ? "workbench.catCatalysis"
                              : "workbench.catAll";
                          return (
                            <button
                              key={cat}
                              type="button"
                              data-testid={`workbench-cat-${cat}`}
                              onClick={() => setRecipeCategory(cat)}
                              className={`ec-btn !py-0.5 !px-2 !text-[10px] ${
                                recipeCategory === cat ? "ec-btn-primary" : ""
                              }`}
                            >
                              {t(catKey)}
                            </button>
                          );
                        })}
                      </div>
                      <div className="relative">
                        <Search
                          size={11}
                          className="absolute left-2 top-1/2 -translate-y-1/2 pointer-events-none"
                          style={{ color: "var(--ec-text-muted)" }}
                        />
                        <input
                          type="text"
                          value={recipeSearch}
                          onChange={(e) => setRecipeSearch(e.target.value)}
                          placeholder={t("workbench.recipeSearchPlaceholder")}
                          className="ec-input w-full !pl-6 !py-1 !text-[11px]"
                        />
                      </div>
                      <div className="flex flex-wrap gap-1">
                        {STEP_TECHNIQUES.filter((tech) => {
                          if (tech === "CUSTOM_MPS") return false;
                          const q = recipeSearch.trim().toLowerCase();
                          return !q || tech.toLowerCase().includes(q);
                        }).map((tech) => {
                          const eisFlagFalse =
                            requiresEisTechnique(tech) &&
                            activeChannel !== null &&
                            !activeChannel.has_eis;
                          const eisBlocked = eisFlagFalse && !isOleComDriver;
                          const active =
                            sequence.steps.length === 1 && sequence.steps[0].technique === tech;
                          return (
                            <button
                              key={tech}
                              type="button"
                              disabled={eisBlocked}
                              onClick={() =>
                                setSequence({
                                  schema_version: "1.9.1",
                                  name: tech,
                                  description: "",
                                  preset_id: null,
                                  category: "basic",
                                  steps: [createDefaultStep(tech)],
                                  created_at_iso8601: "",
                                })
                              }
                              title={eisFlagFalse ? t("workbench.noEisWarning") : tech}
                              className={`ec-btn !py-1 !px-2 !text-[10px] font-mono disabled:opacity-35 ${
                                active ? "ec-btn-primary" : ""
                              }`}
                            >
                              {tech}
                            </button>
                          );
                        })}
                      </div>
                      {sequence.steps.length > 0 && (
                        <div className="ec-surface-soft p-3 space-y-2">
                          <div className="text-[11px] font-semibold font-mono">
                            {sequence.steps[0].technique}
                          </div>
                          <StepParamEditor
                            step={sequence.steps[0]}
                            compact
                            onChange={(next) => updateStep(0, next)}
                            onPickCustomMps={() => void handleLoadCustomMps()}
                          />
                        </div>
                      )}
                    </div>
                  )}

                  {controlTab === "sequence" && (
                    <div className="space-y-2">
                      <div className="flex items-center justify-between gap-1">
                        <span className="text-[10px] font-mono" style={{ color: "var(--ec-text-muted)" }}>
                          {t("workbench.estimatedTime")}:{" "}
                          <strong>{formatDurationHuman(safetyReport.estimated_duration_s)}</strong>
                        </span>
                        <div className="flex items-center gap-1">
                          <button
                            type="button"
                            onClick={() => void handleLoadRecipe()}
                            className="ec-btn ec-btn-ghost !p-1"
                            title={t("workbench.loadRecipe")}
                          >
                            <Upload size={12} />
                          </button>
                          <button
                            type="button"
                            onClick={() => void handleSaveRecipe()}
                            className="ec-btn ec-btn-ghost !p-1"
                            title={t("workbench.saveRecipe")}
                          >
                            <Download size={12} />
                          </button>
                        </div>
                      </div>

                      <div className="space-y-1.5">
                        {sequence.steps.map((step, idx) => (
                          <div key={idx} className="ec-surface-soft p-2.5 space-y-1.5">
                            <div className="flex items-center justify-between gap-1">
                              <div className="flex items-center gap-1.5 text-[11px] font-semibold">
                                <span
                                  className="font-mono text-[10px]"
                                  style={{ color: "var(--ec-text-muted)" }}
                                >
                                  #{idx + 1}
                                </span>
                                <span>{step.technique}</span>
                              </div>
                              <div className="flex items-center gap-0.5">
                                <button
                                  type="button"
                                  onClick={() => moveStep(idx, -1)}
                                  disabled={idx === 0}
                                  className="ec-btn ec-btn-ghost !p-0.5 disabled:opacity-30"
                                >
                                  <ArrowUp size={11} />
                                </button>
                                <button
                                  type="button"
                                  onClick={() => moveStep(idx, 1)}
                                  disabled={idx === sequence.steps.length - 1}
                                  className="ec-btn ec-btn-ghost !p-0.5 disabled:opacity-30"
                                >
                                  <ArrowDown size={11} />
                                </button>
                                <button
                                  type="button"
                                  onClick={() =>
                                    setSequence((prev) => ({
                                      ...prev,
                                      steps: prev.steps.filter((_, i) => i !== idx),
                                    }))
                                  }
                                  className="ec-btn ec-btn-ghost !p-0.5"
                                >
                                  <Trash2 size={11} />
                                </button>
                              </div>
                            </div>
                            <StepParamEditor
                              step={step}
                              compact={false}
                              onChange={(next) => updateStep(idx, next)}
                              onPickCustomMps={() => void handleLoadCustomMps()}
                            />
                          </div>
                        ))}
                      </div>

                      <div className="flex flex-wrap gap-1">
                        {STEP_TECHNIQUES.map((tech) => {
                          const eisFlagFalse =
                            requiresEisTechnique(tech) &&
                            activeChannel !== null &&
                            !activeChannel.has_eis;
                          const eisBlocked = eisFlagFalse && !isOleComDriver;
                          return (
                            <button
                              key={tech}
                              type="button"
                              disabled={eisBlocked}
                              onClick={() => {
                                if (tech === "CUSTOM_MPS" && isTauriRuntime()) {
                                  void handleLoadCustomMps();
                                  return;
                                }
                                setSequence((prev) => ({
                                  ...prev,
                                  preset_id: null,
                                  steps: [...prev.steps, createDefaultStep(tech)],
                                }));
                              }}
                              title={eisFlagFalse ? t("workbench.noEisWarning") : t("workbench.addStep")}
                              className="ec-btn !py-0.5 !px-1.5 !text-[10px] disabled:opacity-35"
                            >
                              <Plus size={10} />
                              <span>{tech}</span>
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  )}

                  {controlTab === "custom_mps" && (
                    <div className="ec-surface-soft p-3 space-y-2.5">
                      <p className="text-[11px] leading-relaxed" style={{ color: "var(--ec-text-muted)" }}>
                        {t("workbench.pickMpsPrompt")}
                      </p>
                      <button
                        type="button"
                        data-testid="workbench-custom-mps-btn"
                        disabled={!isTauriRuntime()}
                        onClick={() => void handleLoadCustomMps()}
                        className="ec-btn w-full !py-2 !text-xs justify-center disabled:opacity-50"
                      >
                        <FileCode2 size={14} />
                        <span>{t("workbench.customMpsBtn")}</span>
                      </button>
                      {sequence.steps[0]?.technique === "CUSTOM_MPS" && (
                        <StepParamEditor
                          step={sequence.steps[0]}
                          compact
                          onChange={(next) => updateStep(0, next)}
                          onPickCustomMps={() => void handleLoadCustomMps()}
                        />
                      )}
                    </div>
                  )}
                </section>
              </div>

              {/* Step 3: Sticky Run Footer (always reachable without scrolling) */}
              <div
                data-testid="workbench-sticky-footer"
                className="shrink-0 border-t p-3 space-y-2 ec-panel"
                style={{ borderColor: "var(--ec-border-subtle)" }}
              >
                <div className="grid grid-cols-2 gap-1.5">
                  <input
                    type="text"
                    value={customFilePrefix}
                    onChange={(e) => setCustomFilePrefix(e.target.value)}
                    placeholder={t("workbench.customPrefixPlaceholder")}
                    title={t("workbench.customPrefix")}
                    className="ec-input !py-1 !text-[10px] font-mono min-w-0"
                  />
                  <div className="flex items-center gap-1 min-w-0">
                    <input
                      type="text"
                      value={olecomExportDir}
                      onChange={(e) => setOlecomExportDir(e.target.value)}
                      placeholder={t("workbench.saveDirAutoHint")}
                      title={t("workbench.saveDir")}
                      className="ec-input flex-1 !py-1 !text-[10px] font-mono min-w-0"
                    />
                    <button
                      type="button"
                      disabled={!isTauriRuntime()}
                      onClick={async () => {
                        const p = await pickFolderNative();
                        if (p) setOlecomExportDir(p);
                      }}
                      className="ec-btn ec-btn-ghost !p-1 shrink-0 disabled:opacity-40"
                    >
                      <FolderOpen size={12} />
                    </button>
                  </div>
                </div>

                {showOleComEisOverride && (
                  <label
                    data-testid="workbench-eis-override-box"
                    className="flex items-start gap-2 rounded-lg px-2.5 py-2 text-[10px] leading-snug cursor-pointer"
                    style={{
                      backgroundColor: "rgba(245, 158, 11, 0.14)",
                      color: "var(--ec-warning)",
                    }}
                  >
                    <input
                      type="checkbox"
                      data-testid="workbench-eis-override-checkbox"
                      checked={allowEisOverride}
                      onChange={(e) => setAllowEisOverride(e.target.checked)}
                      className="mt-0.5 shrink-0"
                    />
                    <span>
                      <strong className="block">{t("workbench.eisOverrideHint")}</strong>
                      <span>{t("workbench.allowEisOverride")}</span>
                    </span>
                  </label>
                )}

                <div className="flex items-center justify-between text-[10px]">
                  <span
                    className="inline-flex items-center gap-1 font-medium"
                    style={{
                      color: safetyReport.ok ? "var(--ec-running)" : "var(--ec-warning)",
                    }}
                  >
                    {safetyReport.ok ? <ShieldCheck size={12} /> : <ShieldAlert size={12} />}
                    {safetyReport.ok ? t("workbench.safetyOk") : t("workbench.safetyBlocked")}
                  </span>
                  <span className="font-mono" style={{ color: "var(--ec-text-muted)" }}>
                    {formatDurationHuman(safetyReport.estimated_duration_s)}
                  </span>
                </div>

                {!safetyReport.ok && safetyReport.violations.length > 0 && (
                  <div className="text-[10px] leading-snug" style={{ color: "var(--ec-warning)" }}>
                    {formatInstrumentError(safetyReport.violations[0].code, dict)}
                  </div>
                )}

                {effectiveChannelState === "Running" || effectiveChannelState === "Armed" ? (
                  <button
                    type="button"
                    data-testid="workbench-stop-btn"
                    disabled={busy || !activeChannel}
                    onClick={() => activeChannel && void handleStopChannel(activeChannel.channel_id)}
                    className="ec-btn !py-2 !text-xs font-bold w-full justify-center !border-red-500 !bg-red-600 !text-white hover:!bg-red-700"
                  >
                    <Square size={13} />
                    <span>{t("workbench.stopExperiment")}</span>
                  </button>
                ) : (
                  <button
                    type="button"
                    data-testid="workbench-start-btn"
                    disabled={busy || !safetyReport.ok || !activeChannel}
                    onClick={() => void handleStartExperiment()}
                    className="ec-btn ec-btn-primary !py-2 !text-xs font-bold w-full justify-center disabled:opacity-40"
                  >
                    <Play size={13} />
                    <span>{t("workbench.startExperiment")}</span>
                  </button>
                )}
              </div>
            </>
          )}
        </aside>
        <div
          role="separator"
          aria-orientation="vertical"
          onMouseDown={startResizeLeft}
          className="hidden lg:block w-1 shrink-0 cursor-col-resize hover:bg-blue-500/40 transition-colors"
          style={{ backgroundColor: "transparent" }}
        />
        </>
        )}

        {/* Zone 3: Right Full-Size Digital Meters & Live ECharts Viewport */}
        <section className="flex-1 min-w-0 flex flex-col overflow-hidden p-3.5 gap-3">
          {/* 4 High-Contrast Large Digital Meters (+ dynamic 5th Q/Cycle for cycling techniques) */}
          {(() => {
            const upperTech = (activeDatasetTech || "").toUpperCase();
            const showChargeCycle =
              upperTech.includes("GCD") ||
              upperTech.includes("GCPL") ||
              upperTech.includes("GITT") ||
              upperTech.includes("MODULO") ||
              upperTech === "CP" ||
              upperTech === "CA";
            return (
              <div
                data-testid="workbench-digital-meters"
                className={`grid grid-cols-2 gap-2.5 shrink-0 ${
                  showChargeCycle ? "xl:grid-cols-5" : "xl:grid-cols-4"
                }`}
              >
                <div className="ec-surface-soft px-3.5 py-2.5">
                  <div className="text-[10px] flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                    <Zap size={11} />
                    <span>{t("workbench.meterEwe")}</span>
                  </div>
                  <div className="text-xl font-bold font-mono tabular-nums mt-0.5 truncate">
                    {meterEweV !== null && Number.isFinite(meterEweV)
                      ? meterEweV.toFixed(4)
                      : "—"}
                    <span className="text-xs font-normal ml-1" style={{ color: "var(--ec-text-muted)" }}>
                      V
                    </span>
                  </div>
                </div>

                <div className="ec-surface-soft px-3.5 py-2.5">
                  <div className="text-[10px] flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                    <Activity size={11} />
                    <span>{t("workbench.meterCurrent")}</span>
                  </div>
                  <div className="text-xl font-bold font-mono tabular-nums mt-0.5 truncate">
                    {meterCurrentFmt.value}
                    <span className="text-xs font-normal ml-1" style={{ color: "var(--ec-text-muted)" }}>
                      {meterCurrentFmt.unit}
                    </span>
                  </div>
                </div>

                {showChargeCycle && (
                  <div
                    data-testid="workbench-meter-charge-cycle"
                    className="ec-surface-soft px-3.5 py-2.5"
                  >
                    <div className="text-[10px] flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                      <Layers size={11} />
                      <span>{t("workbench.meterChargeCycle")}</span>
                    </div>
                    <div className="text-xl font-bold font-mono tabular-nums mt-0.5 truncate">
                      {meterQMah !== null && Number.isFinite(meterQMah)
                        ? `${meterQMah.toFixed(3)}`
                        : "—"}
                      <span className="text-[11px] font-normal ml-1" style={{ color: "var(--ec-text-muted)" }}>
                        mAh · #{meterCycle ?? 0}
                      </span>
                    </div>
                  </div>
                )}

                <div className="ec-surface-soft px-3.5 py-2.5">
                  <div className="text-[10px] flex items-center gap-1" style={{ color: "var(--ec-text-muted)" }}>
                    <Clock size={11} />
                    <span>{t("workbench.meterElapsed")}</span>
                  </div>
                  <div className="text-xl font-bold font-mono tabular-nums mt-0.5 truncate">
                    {formatElapsedClock(meterElapsed)}
                  </div>
                </div>

                <div className="ec-surface-soft px-3.5 py-2.5">
                  <div className="text-[10px] flex items-center justify-between gap-1" style={{ color: "var(--ec-text-muted)" }}>
                    <span>{t("workbench.meterPoints")}</span>
                    <span className="text-[9px] font-mono opacity-75">
                      {getSourceBadgeText(meterSource, t)}
                    </span>
                  </div>
                  <div className="text-xl font-bold font-mono tabular-nums mt-0.5 truncate">
                    {meterPoints.toLocaleString()}
                  </div>
                </div>
              </div>
            );
          })()}

          {/* Quiet Thin Live Experiment Progress Bar */}
          {showProgressBar && (
            <div
              data-testid="workbench-progress-bar"
              className="ec-surface-soft px-3 py-1.5 space-y-1 shrink-0"
            >
              <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] font-mono">
                <span className="font-medium">
                  {t("workbench.progressStep")} {currentStepIdx + 1}/{totalSteps} · {activeDatasetTech}
                </span>
                <span style={{ color: "var(--ec-text-muted)" }}>
                  {progressPct.toFixed(1)}% · {formatElapsedClock(meterElapsed)} · {t("workbench.progressEta")}{" "}
                  {formatDurationHuman(etaSeconds)}
                </span>
              </div>
              <div className="h-1.5 rounded-full overflow-hidden bg-black/20">
                <div
                  className="h-full transition-all duration-300"
                  style={{
                    width: `${Math.max(2, Math.min(100, progressPct))}%`,
                    backgroundColor:
                      effectiveChannelState === "Paused" ? "var(--ec-warning)" : "var(--ec-running)",
                  }}
                />
              </div>
            </div>
          )}

          {/* Central Full-Height Live ECharts Canvas + Quiet Single-Line Toolbar */}
          <div className="ec-panel rounded-xl flex-1 min-h-[280px] flex flex-col overflow-hidden">
            <div
              className="flex flex-wrap items-center justify-between gap-2 px-3 py-1.5 border-b shrink-0 text-xs"
              style={{ borderColor: "var(--ec-border-subtle)" }}
            >
              <div className="flex items-center gap-2 min-w-0">
                <span className="font-mono font-medium text-[11px] truncate">
                  {activeDataset ? activeDataset.name : "—"}
                </span>
                {activeDataset && (
                  <span
                    className="px-1.5 py-0.5 rounded text-[10px] font-mono shrink-0"
                    style={{
                      backgroundColor: "var(--ec-surface-elevated)",
                      color: "var(--ec-text-muted)",
                    }}
                  >
                    {activeDatasetTech}
                  </span>
                )}
              </div>

              <div className="flex items-center gap-1 flex-wrap">
                {datasets.length > 0 && (
                  <select
                    aria-label={t("workbench.historyFile")}
                    value={activeDatasetId ?? ""}
                    onChange={(e) => {
                      setChartCleared(false);
                      setViewedDatasetId(e.target.value || null);
                    }}
                    className="ec-input !py-0.5 !text-[11px] max-w-[180px]"
                  >
                    {datasets.map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name}
                      </option>
                    ))}
                  </select>
                )}

                <button
                  type="button"
                  data-testid="workbench-autofollow-btn"
                  onClick={onToggleAutoFollow}
                  className={`ec-btn ec-btn-ghost !py-0.5 !px-2 !text-[11px] ${
                    autoFollowLive ? "!text-emerald-400" : ""
                  }`}
                >
                  {autoFollowLive ? t("workbench.autoFollowOn") : t("workbench.autoFollowOff")}
                </button>

                <button
                  type="button"
                  onClick={() => {
                    setChartResetKey((k) => k + 1);
                    chartInstanceRef.current?.dispatchAction({
                      type: "dataZoom",
                      start: 0,
                      end: 100,
                    });
                  }}
                  className="ec-btn ec-btn-ghost !py-0.5 !px-2 !text-[11px]"
                >
                  <RotateCcw size={11} />
                  <span className="hidden sm:inline">{t("workbench.resetZoom")}</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    setChartCleared(true);
                    setLiveSeries(null);
                  }}
                  className="ec-btn ec-btn-ghost !py-0.5 !px-2 !text-[11px]"
                >
                  <span>{t("workbench.clearPlot")}</span>
                </button>
              </div>
            </div>

            <div className="flex-1 min-h-0 relative">
              {/* Floating Completion Capsule Pill (top-right inside chart area, never shifts layout) */}
              {showCompletedBanner && (
                <div
                  data-testid="workbench-completion-banner"
                  className="absolute top-3 right-3 z-20 inline-flex items-center gap-2 rounded-full pl-3 pr-1.5 py-1.5 shadow-xl border text-xs backdrop-blur-md"
                  style={{
                    backgroundColor: "color-mix(in srgb, var(--ec-surface-elevated) 92%, transparent)",
                    borderColor: "var(--ec-completed)",
                  }}
                >
                  <CheckCircle2 size={14} style={{ color: "var(--ec-completed)" }} className="shrink-0" />
                  <span className="font-semibold whitespace-nowrap">
                    {lastCompletedEvent?.stopped_manually
                      ? t("workbench.completedStoppedManually")
                      : t("workbench.completedBannerTitle")}
                  </span>
                  {completedFilePath && (
                    <span
                      className="hidden sm:inline text-[10px] font-mono max-w-[140px] truncate"
                      style={{ color: "var(--ec-text-muted)" }}
                      title={completedFilePath}
                    >
                      {basenameOfPath(completedFilePath)}
                    </span>
                  )}
                  <button
                    type="button"
                    data-testid="workbench-completion-analyze-btn"
                    onClick={() => onGoToAnalysis(completedDatasetId)}
                    className="ec-btn ec-btn-primary !rounded-full !py-0.5 !px-2.5 !text-[11px] font-semibold"
                  >
                    <span>{t("workbench.goToAnalysis")}</span>
                    <ArrowRight size={11} />
                  </button>
                  {completedFilePath && (
                    <button
                      type="button"
                      onClick={() => void handleOpenFolder(completedFilePath)}
                      className="ec-btn ec-btn-ghost !rounded-full !p-1"
                      title={t("workbench.openFolder")}
                    >
                      <FolderOpen size={12} />
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={onDismissCompletedEvent}
                    className="ec-btn ec-btn-ghost !rounded-full !p-1"
                    aria-label={t("common.close")}
                  >
                    <X size={12} />
                  </button>
                </div>
              )}

              {liveSeries && liveSeries.series.x.length > 0 ? (
                <EChartCanvas
                  chartId="live-workbench-chart"
                  option={chartOption}
                  equalAspect={equalAspect}
                  resetKey={chartResetKey}
                  instanceRef={chartInstanceRef}
                />
              ) : (
                <div className="h-full w-full flex flex-col items-center justify-center p-6 text-center gap-2">
                  <Activity size={32} style={{ color: "var(--ec-text-muted)", opacity: 0.45 }} />
                  <div className="text-sm font-medium">
                    {t("workbench.liveChartEmptyTitle")}
                  </div>
                  <div className="text-xs max-w-md" style={{ color: "var(--ec-text-muted)" }}>
                    {t("workbench.liveChartEmptySub")}
                  </div>
                </div>
              )}
            </div>
          </div>
        </section>
      </div>

      {/* Low-Frequency Instrument Settings Slide-Over Drawer */}
      <InstrumentSettingsDrawer
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        probe={probe}
        probing={probing}
        onForceReprobe={() => void runProbe(true)}
        onProbeUpdated={(next) => setProbe(next)}
        eclabPath={eclabPath}
        onChangeEclabPath={setEclabPath}
        eclibDllPath={eclibDllPath}
        onChangeEclibDllPath={setEclibDllPath}
        autolabSdkPath={autolabSdkPath}
        onChangeAutolabSdkPath={setAutolabSdkPath}
        autolabHwSetupPath={autolabHwSetupPath}
        onChangeAutolabHwSetupPath={setAutolabHwSetupPath}
        autolabNoxPath={autolabNoxPath}
        onChangeAutolabNoxPath={setAutolabNoxPath}
      />
    </div>
  );
};
