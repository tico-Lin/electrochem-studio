import React, { useEffect, useState } from "react";
import {
  Activity,
  AlertTriangle,
  Cpu,
  FolderOpen,
  FolderSync,
  Play,
  Plug,
  RefreshCw,
  Square,
  Unplug,
  X,
} from "lucide-react";
import {
  backend,
  isTauriRuntime,
  pickFolderNative,
  pickNoxFileNative,
  pickXmlFileNative,
} from "../api/bridge";
import { useI18n } from "../i18n";
import { formatInstrumentError } from "../i18n/diagnostics";
import type {
  ConnectionMode,
  InstrumentBridgeStatus,
  InstrumentSessionStatus,
  WatchFolderStatus,
} from "../types/electrochem";

interface InstrumentModalProps {
  open: boolean;
  onClose: () => void;
  watchStatus: WatchFolderStatus;
  onWatchStatusChange: (st: WatchFolderStatus) => void;
  sessionStatus: InstrumentSessionStatus;
  onSessionStatusChange: (st: InstrumentSessionStatus) => void;
}

export const InstrumentModal: React.FC<InstrumentModalProps> = ({
  open,
  onClose,
  watchStatus,
  onWatchStatusChange,
  sessionStatus,
  onSessionStatusChange,
}) => {
  const { t, dict } = useI18n();
  const [tab, setTab] = useState<"watch" | "autolab">("watch");
  const [folderPath, setFolderPath] = useState(watchStatus.folder_path ?? "");
  const [sdkPath, setSdkPath] = useState("");
  const [hwSetupPath, setHwSetupPath] = useState("");
  const [bridgeStatus, setBridgeStatus] = useState<InstrumentBridgeStatus>({
    platform: "web",
    sdk_supported_platform: false,
    sdk_available: false,
    detected_sdk_path: null,
    sdk_is_32bit: null,
    powershell_executable: null,
    available_hardware_setups: [],
    usb_release_notice_required: false,
    fallback_mode: "offline_and_watch",
  });
  const [mode, setMode] = useState<ConnectionMode>("MockSimulator");
  const [technique, setTechnique] = useState<"CV" | "EIS">("CV");
  const [noxPath, setNoxPath] = useState("");
  const [errRaw, setErrRaw] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const refreshProbe = async (overridePath?: string) => {
    if (!isTauriRuntime()) return;
    try {
      const [probe, wSt, sSt] = await Promise.all([
        backend.instrumentProbeSdk(overridePath ?? (sdkPath || null)),
        backend.watchFolderStatus(),
        backend.instrumentStatus(),
      ]);
      setBridgeStatus(probe);
      if (probe.sdk_available && !sessionStatus.connected) {
        setMode("AutolabSdk");
      }
      if (
        !hwSetupPath &&
        probe.available_hardware_setups &&
        probe.available_hardware_setups.length > 0
      ) {
        setHwSetupPath(probe.available_hardware_setups[0]);
      }
      onWatchStatusChange(wSt);
      onSessionStatusChange(sSt);
      if (wSt.folder_path && !folderPath) setFolderPath(wSt.folder_path);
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

  if (!open) return null;

  const displayedError = errRaw
    ? formatInstrumentError(errRaw, dict)
    : sessionStatus.last_error
    ? formatInstrumentError(sessionStatus.last_error, dict)
    : null;

  const discoveredSetups = bridgeStatus.available_hardware_setups ?? [];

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

  const handleConnect = async () => {
    setBusy(true);
    setErrRaw(null);
    try {
      const st = await backend.instrumentConnect(mode, sdkPath.trim() || null);
      onSessionStatusChange(st);
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDisconnect = async () => {
    setBusy(true);
    try {
      const st = await backend.instrumentDisconnect();
      onSessionStatusChange(st);
    } finally {
      setBusy(false);
    }
  };

  const handleStartMeas = async () => {
    setBusy(true);
    setErrRaw(null);
    try {
      const st = await backend.instrumentStartMeasurement({
        technique,
        nox_procedure_path: noxPath.trim() || null,
        hardware_setup_path: hwSetupPath.trim() || null,
        e_min_v: 0.0,
        e_max_v: 1.0,
        scan_rate_v_s: 0.05,
        cycles: 2,
        f_start_hz: 100000,
        f_end_hz: 0.1,
        amplitude_mv: 10,
      });
      onSessionStatusChange(st);
    } catch (err) {
      setErrRaw(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleStopMeas = async () => {
    setBusy(true);
    try {
      const st = await backend.instrumentStopMeasurement();
      onSessionStatusChange(st);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      data-testid="instrument-modal"
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      style={{ backgroundColor: "rgba(0,0,0,0.65)" }}
    >
      <div
        className="ec-panel w-full max-w-2xl rounded-xl border shadow-2xl overflow-hidden flex flex-col max-h-[88vh]"
        style={{ borderColor: "var(--ec-border)" }}
      >
        {/* Modal Header */}
        <div
          className="px-4 py-3 border-b flex items-center justify-between"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <div className="flex items-center gap-2 font-bold text-sm">
            <Cpu size={16} style={{ color: "var(--ec-accent)" }} />
            <span>{t("inst.modalTitle")}</span>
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

        {/* Sub-Tabs */}
        <div
          className="px-4 py-2 border-b flex items-center gap-2"
          style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-surface-elevated)" }}
        >
          <button
            type="button"
            onClick={() => setTab("watch")}
            className={`ec-btn !text-xs ${tab === "watch" ? "ec-btn-primary" : ""}`}
          >
            <FolderSync size={13} />
            {t("inst.tabWatch")}
            {watchStatus.active && (
              <span className="inline-block w-2 h-2 rounded-full bg-emerald-400" />
            )}
          </button>
          <button
            type="button"
            onClick={() => setTab("autolab")}
            className={`ec-btn !text-xs ${tab === "autolab" ? "ec-btn-primary" : ""}`}
          >
            <Activity size={13} />
            {t("inst.tabAutolab")}
            {sessionStatus.running && (
              <span className="inline-block w-2 h-2 rounded-full bg-emerald-400 animate-pulse" />
            )}
          </button>
        </div>

        {/* Body */}
        <div className="p-4 overflow-y-auto space-y-3 text-xs flex-1">
          {displayedError && (
            <div
              data-testid="instrument-error-banner"
              className="rounded-md border border-red-500/60 bg-red-500/10 px-3 py-2 text-red-400"
            >
              {displayedError}
            </div>
          )}

          {/* TAB 1: WATCH FOLDER */}
          {tab === "watch" && (
            <div className="space-y-3">
              <p style={{ color: "var(--ec-text-muted)" }}>{t("inst.watchDesc")}</p>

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
                        {t("inst.watchedCount")}: <strong>{watchStatus.watched_files_count}</strong>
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

                  {/* Recent Auto-Import Log */}
                  <div className="space-y-1 pt-2 border-t" style={{ borderColor: "var(--ec-border)" }}>
                    <div className="font-semibold text-[11px]">{t("inst.recentEvents")}</div>
                    {watchStatus.recent_events.length === 0 ? (
                      <div className="text-[11px] py-3" style={{ color: "var(--ec-text-muted)" }}>
                        {t("inst.noEvents")}
                      </div>
                    ) : (
                      <div className="max-h-40 overflow-y-auto space-y-1 font-mono text-[11px]">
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

          {/* TAB 2: METROHM AUTOLAB SDK BRIDGE + MOCK SIMULATOR */}
          {tab === "autolab" && (
            <div className="space-y-3">
              <p style={{ color: "var(--ec-text-muted)" }}>{t("inst.autolabDesc")}</p>

              {/* Prominent USB Release Warning */}
              <div
                data-testid="autolab-usb-notice"
                className="rounded-lg border p-2.5 flex items-start gap-2"
                style={{
                  borderColor: "#F59E0B",
                  backgroundColor: "rgba(245, 158, 11, 0.12)",
                }}
              >
                <AlertTriangle size={15} className="text-amber-500 shrink-0 mt-0.5" />
                <div>
                  <div className="font-bold text-[11px]">{t("inst.usbNoticeTitle")}</div>
                  <div className="text-[11px]">{t("inst.usbNoticeBody")}</div>
                </div>
              </div>

              {/* SDK Detection & Architecture Status */}
              <div className="ec-panel-elevated rounded-lg border p-3 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-semibold">{t("inst.sdkStatus")}:</span>
                  <div className="flex items-center gap-1.5">
                    {bridgeStatus.sdk_available && bridgeStatus.sdk_is_32bit !== null && bridgeStatus.sdk_is_32bit !== undefined && (
                      <span
                        className="px-1.5 py-0.5 rounded text-[10px] font-mono"
                        style={{
                          backgroundColor: "rgba(59, 130, 246, 0.14)",
                          color: "#3B82F6",
                        }}
                      >
                        {bridgeStatus.sdk_is_32bit ? t("inst.sdkArch32") : t("inst.sdkArch64")}
                      </span>
                    )}
                    <span
                      className="px-2 py-0.5 rounded font-semibold text-[11px]"
                      style={{
                        backgroundColor: bridgeStatus.sdk_available
                          ? "rgba(16, 185, 129, 0.15)"
                          : "var(--ec-bg)",
                        color: bridgeStatus.sdk_available ? "#10B981" : "var(--ec-text-muted)",
                      }}
                    >
                      {bridgeStatus.sdk_available
                        ? t("inst.sdkDetected")
                        : bridgeStatus.sdk_supported_platform
                        ? t("inst.sdkNotFound")
                        : t("inst.sdkWindowsOnly")}
                    </span>
                  </div>
                </div>

                {!bridgeStatus.sdk_available && (
                  <div className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                    {t("inst.offlineFallbackBanner")}
                  </div>
                )}

                <div className="flex gap-2">
                  <input
                    type="text"
                    value={sdkPath}
                    onChange={(e) => setSdkPath(e.target.value)}
                    placeholder="C:\Program Files\Metrohm Autolab\autolabsdk"
                    className="ec-input flex-1 font-mono"
                    aria-label={t("inst.sdkPathLabel")}
                  />
                  <button
                    type="button"
                    onClick={() => void refreshProbe(sdkPath)}
                    className="ec-btn shrink-0"
                  >
                    <RefreshCw size={12} />
                    {t("inst.recheckSdk")}
                  </button>
                </div>
              </div>

              {/* Mode Selection & Connect / Disconnect */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    disabled={!bridgeStatus.sdk_available || sessionStatus.connected}
                    onClick={() => setMode("AutolabSdk")}
                    className={`ec-btn !text-[11px] disabled:opacity-40 ${
                      mode === "AutolabSdk" ? "ec-btn-primary" : ""
                    }`}
                  >
                    {t("inst.modeSdk")}
                  </button>
                  <button
                    type="button"
                    disabled={sessionStatus.connected}
                    onClick={() => setMode("MockSimulator")}
                    className={`ec-btn !text-[11px] ${
                      mode === "MockSimulator" ? "ec-btn-primary" : ""
                    }`}
                  >
                    {t("inst.modeMock")}
                  </button>
                </div>

                {sessionStatus.connected ? (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleDisconnect()}
                    className="ec-btn"
                  >
                    <Unplug size={13} />
                    {t("inst.disconnect")}
                  </button>
                ) : (
                  <button
                    type="button"
                    disabled={busy || !isTauriRuntime()}
                    onClick={() => void handleConnect()}
                    className="ec-btn ec-btn-primary"
                  >
                    <Plug size={13} />
                    {t("inst.connect")}
                  </button>
                )}
              </div>

              {/* Measurement Configuration & Live Streaming Controls */}
              <div className="ec-panel-elevated rounded-lg border p-3 space-y-2.5">
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                  <label className="space-y-1">
                    <span className="block" style={{ color: "var(--ec-text-muted)" }}>
                      {t("inst.technique")}
                    </span>
                    <select
                      value={technique}
                      onChange={(e) => setTechnique(e.target.value as "CV" | "EIS")}
                      className="ec-input w-full"
                    >
                      <option value="CV">{t("analysis.cv")} (CV)</option>
                      <option value="EIS">{t("analysis.eis")} (EIS)</option>
                    </select>
                  </label>

                  <label className="space-y-1">
                    <span className="block" style={{ color: "var(--ec-text-muted)" }}>
                      {t("inst.noxProcedure")}
                    </span>
                    <div className="flex gap-1">
                      <input
                        type="text"
                        value={noxPath}
                        onChange={(e) => setNoxPath(e.target.value)}
                        placeholder="procedure.nox"
                        className="ec-input flex-1 font-mono"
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
                  </label>
                </div>

                {/* HardwareSetup*.xml Selector (Discovered Dropdown + Manual Path) */}
                <div className="space-y-1">
                  <span className="block" style={{ color: "var(--ec-text-muted)" }}>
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
                      {discoveredSetups.map((p) => {
                        const shortLabel = p.split(/[\\/]/).slice(-2).join("/");
                        return (
                          <option key={p} value={p}>
                            {shortLabel}
                          </option>
                        );
                      })}
                    </select>
                  )}
                  <div className="flex gap-1">
                    <input
                      type="text"
                      value={hwSetupPath}
                      onChange={(e) => setHwSetupPath(e.target.value)}
                      placeholder="Hardware Setup Files\PGSTAT302N\HardwareSetup.FRA32M.xml"
                      className="ec-input flex-1 font-mono text-[11px]"
                      aria-label={t("inst.hwSetupLabel")}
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

                <div className="flex items-center justify-between gap-2 pt-1">
                  <div className="text-[11px] font-mono">
                    {sessionStatus.running ? (
                      <span className="text-emerald-400 font-semibold">
                        {t("inst.streaming")} · {sessionStatus.points_streamed}{" "}
                        {t("inst.pointsStreamed")} ({sessionStatus.progress_pct.toFixed(0)}%)
                      </span>
                    ) : (
                      <span style={{ color: "var(--ec-text-muted)" }}>
                        {sessionStatus.connected ? t("inst.connected") : t("inst.disconnected")}
                        {sessionStatus.points_streamed > 0
                          ? ` · ${sessionStatus.points_streamed} ${t("inst.pointsStreamed")}`
                          : ""}
                      </span>
                    )}
                  </div>

                  {sessionStatus.running ? (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleStopMeas()}
                      className="ec-btn"
                    >
                      <Square size={12} />
                      {t("inst.stopMeas")}
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={busy || !sessionStatus.connected}
                      onClick={() => void handleStartMeas()}
                      className="ec-btn ec-btn-primary"
                    >
                      <Play size={12} />
                      {t("inst.startMeas")}
                    </button>
                  )}
                </div>

                {sessionStatus.running && (
                  <div
                    className="w-full h-1.5 rounded-full overflow-hidden"
                    style={{ backgroundColor: "var(--ec-bg)" }}
                  >
                    <div
                      className="h-full transition-all"
                      style={{
                        width: `${sessionStatus.progress_pct}%`,
                        backgroundColor: "var(--ec-accent)",
                      }}
                    />
                  </div>
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
