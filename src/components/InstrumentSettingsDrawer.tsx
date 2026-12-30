import React, { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  FolderOpen,
  Plug,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  X,
} from "lucide-react";
import {
  backend,
  isTauriRuntime,
  pickDllFileNative,
  pickExeFileNative,
  pickFolderNative,
  pickNoxFileNative,
  pickXmlFileNative,
} from "../api/bridge";
import { useI18n } from "../i18n";
import { formatInstrumentError } from "../i18n/diagnostics";
import type { HalEnvironmentProbe } from "../types/electrochem";

export interface InstrumentSettingsDrawerProps {
  open: boolean;
  onClose: () => void;
  probe: HalEnvironmentProbe;
  probing: boolean;
  onForceReprobe: () => void;
  onProbeUpdated: (next: HalEnvironmentProbe) => void;
  eclabPath: string;
  onChangeEclabPath: (val: string) => void;
  eclibDllPath: string;
  onChangeEclibDllPath: (val: string) => void;
  autolabSdkPath: string;
  onChangeAutolabSdkPath: (val: string) => void;
  autolabHwSetupPath: string;
  onChangeAutolabHwSetupPath: (val: string) => void;
  autolabNoxPath: string;
  onChangeAutolabNoxPath: (val: string) => void;
}

/**
 * Low-frequency instrument setup slide-over drawer (collapsed by default in LiveWorkbench).
 * Houses BioLogic OLE-COM Pre-flight pills, one-click Admin UAC /regserver & /unregserver wizard,
 * SDK/DLL/HardwareSetup/NOVA path pickers, external JSON-RPC driver manifests, and explicit re-probe.
 */
export const InstrumentSettingsDrawer: React.FC<InstrumentSettingsDrawerProps> = React.memo(({
  open,
  onClose,
  probe,
  probing,
  onForceReprobe,
  onProbeUpdated,
  eclabPath,
  onChangeEclabPath,
  eclibDllPath,
  onChangeEclibDllPath,
  autolabSdkPath,
  onChangeAutolabSdkPath,
  autolabHwSetupPath,
  onChangeAutolabHwSetupPath,
  autolabNoxPath,
  onChangeAutolabNoxPath,
}) => {
  const { t, dict } = useI18n();
  const [uacBusy, setUacBusy] = useState(false);
  const [uacMessage, setUacMessage] = useState<{ ok: boolean; text: string } | null>(null);

  if (!open) return null;

  const targetExe = eclabPath.trim() || probe.biologic.detected_eclab_exe || "";
  const isRegistered = probe.biologic.olecom_registered;
  const isRunning = probe.biologic.eclab_process_running;
  const winSupported = probe.biologic.olecom_supported_platform;

  const handleRegister = async (unregister: boolean) => {
    if (!targetExe) {
      setUacMessage({
        ok: false,
        text: formatInstrumentError("instErr.OLECOM_ECLAB_NOT_FOUND", dict),
      });
      return;
    }
    setUacBusy(true);
    setUacMessage(null);
    try {
      const res = await backend.registerBiologicOlecom(targetExe, unregister);
      onProbeUpdated({ ...probe, biologic: res.probe });
      setUacMessage({
        ok: res.ok,
        text: formatInstrumentError(
          res.detail ? `${res.message_code}|${res.detail}` : res.message_code,
          dict
        ),
      });
    } catch (err) {
      setUacMessage({ ok: false, text: formatInstrumentError(String(err), dict) });
    } finally {
      setUacBusy(false);
    }
  };

  return (
    <div
      data-testid="instrument-settings-drawer"
      className="fixed inset-0 z-50 flex justify-end"
      style={{ backgroundColor: "rgba(0, 0, 0, 0.45)" }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="ec-panel h-full w-full max-w-md border-l flex flex-col shadow-2xl"
        style={{ borderColor: "var(--ec-border)" }}
      >
        {/* Header */}
        <div
          className="flex items-start justify-between gap-2 px-4 py-3 border-b shrink-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <div className="min-w-0">
            <h2 className="text-sm font-bold truncate">{t("workbench.settingsTitle")}</h2>
            <p className="text-[11px] mt-0.5" style={{ color: "var(--ec-text-muted)" }}>
              {t("workbench.settingsSubtitle")}
            </p>
          </div>
          <button
            type="button"
            data-testid="settings-drawer-close"
            onClick={onClose}
            className="ec-btn !p-1.5 shrink-0"
            aria-label={t("common.close")}
          >
            <X size={15} />
          </button>
        </div>

        {/* Scrollable Content */}
        <div className="flex-1 overflow-y-auto p-4 space-y-4 text-xs">
          {/* Re-probe button */}
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] font-mono" style={{ color: "var(--ec-text-muted)" }}>
              {probe.biologic.platform}
            </span>
            <button
              type="button"
              data-testid="settings-force-reprobe-btn"
              disabled={probing}
              onClick={onForceReprobe}
              className="ec-btn !py-1 !px-2.5 !text-[11px]"
            >
              <RefreshCw size={12} className={probing ? "animate-spin" : ""} />
              <span>{probing ? t("workbench.probing") : t("workbench.reprobeBtn")}</span>
            </button>
          </div>

          {/* BioLogic OLE-COM Pre-flight & UAC Wizard */}
          <section
            className="ec-panel-elevated rounded-lg border p-3 space-y-2.5"
            style={{ borderColor: "var(--ec-border)" }}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 font-semibold">
                {isRegistered ? (
                  <ShieldCheck size={14} className="text-emerald-500" />
                ) : (
                  <ShieldAlert size={14} className="text-amber-500" />
                )}
                <span>{t("workbench.preflightTitle")}</span>
              </div>
            </div>

            <div className="flex flex-wrap gap-1.5">
              <span
                data-testid="preflight-pill-registered"
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-semibold"
                style={{
                  backgroundColor: isRegistered
                    ? "rgba(16, 185, 129, 0.14)"
                    : "rgba(245, 158, 11, 0.14)",
                  color: isRegistered ? "#10B981" : "#F59E0B",
                }}
              >
                {isRegistered ? <CheckCircle2 size={11} /> : <AlertTriangle size={11} />}
                {isRegistered ? t("workbench.preflightRegOk") : t("workbench.preflightRegMissing")}
              </span>
              <span
                data-testid="preflight-pill-process"
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-semibold"
                style={{
                  backgroundColor: isRunning
                    ? "rgba(16, 185, 129, 0.14)"
                    : "rgba(148, 163, 184, 0.16)",
                  color: isRunning ? "#10B981" : "var(--ec-text-muted)",
                }}
              >
                {isRunning ? <CheckCircle2 size={11} /> : <AlertTriangle size={11} />}
                {isRunning ? t("workbench.preflightProcOk") : t("workbench.preflightProcMissing")}
              </span>
            </div>

            {/* EClab.exe path */}
            <div className="space-y-1">
              <label className="text-[10px] font-semibold" style={{ color: "var(--ec-text-muted)" }}>
                {t("workbench.eclabExePath")}
              </label>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  value={eclabPath}
                  onChange={(e) => onChangeEclabPath(e.target.value)}
                  placeholder={probe.biologic.detected_eclab_exe ?? "C:\\Program Files (x86)\\BioLogic\\EC-Lab\\EClab.exe"}
                  className="ec-input flex-1 !py-1 !text-[11px] font-mono min-w-0"
                />
                <button
                  type="button"
                  disabled={!isTauriRuntime()}
                  onClick={async () => {
                    const p = await pickExeFileNative();
                    if (p) onChangeEclabPath(p);
                  }}
                  className="ec-btn !py-1 !px-2 !text-[11px] shrink-0 disabled:opacity-40"
                >
                  <FolderOpen size={12} />
                </button>
              </div>
            </div>

            {/* One-click Admin UAC buttons */}
            {winSupported && (
              <div className="flex flex-wrap items-center gap-1.5 pt-1">
                <button
                  type="button"
                  data-testid="settings-enable-olecom-btn"
                  disabled={uacBusy || !targetExe}
                  onClick={() => void handleRegister(false)}
                  className="ec-btn ec-btn-primary !py-1 !px-2.5 !text-[11px] disabled:opacity-40"
                >
                  <ShieldCheck size={12} />
                  <span>{t("workbench.enableOleCom")}</span>
                </button>
                <button
                  type="button"
                  data-testid="settings-disable-olecom-btn"
                  disabled={uacBusy || !targetExe}
                  onClick={() => void handleRegister(true)}
                  className="ec-btn !py-1 !px-2 !text-[10px] disabled:opacity-40"
                >
                  <span>{t("workbench.disableOleCom")}</span>
                </button>
              </div>
            )}

            {uacMessage && (
              <div
                className="rounded px-2 py-1.5 text-[11px] leading-snug"
                style={{
                  backgroundColor: uacMessage.ok
                    ? "rgba(16, 185, 129, 0.14)"
                    : "rgba(239, 68, 68, 0.14)",
                  color: uacMessage.ok ? "#10B981" : "#EF4444",
                }}
              >
                {uacMessage.text}
              </div>
            )}
          </section>

          {/* Driver File Paths (EClib64 / Autolab SDK) */}
          <section
            className="ec-panel-elevated rounded-lg border p-3 space-y-2.5"
            style={{ borderColor: "var(--ec-border)" }}
          >
            <div className="space-y-1">
              <label className="text-[10px] font-semibold" style={{ color: "var(--ec-text-muted)" }}>
                {t("workbench.eclibDllPath")}
              </label>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  value={eclibDllPath}
                  onChange={(e) => onChangeEclibDllPath(e.target.value)}
                  placeholder={probe.biologic.detected_eclib_dll ?? "EClib64.dll"}
                  className="ec-input flex-1 !py-1 !text-[11px] font-mono min-w-0"
                />
                <button
                  type="button"
                  disabled={!isTauriRuntime()}
                  onClick={async () => {
                    const p = await pickDllFileNative();
                    if (p) onChangeEclibDllPath(p);
                  }}
                  className="ec-btn !py-1 !px-2 !text-[11px] shrink-0 disabled:opacity-40"
                >
                  <FolderOpen size={12} />
                </button>
              </div>
            </div>

            <div className="space-y-1">
              <label className="text-[10px] font-semibold" style={{ color: "var(--ec-text-muted)" }}>
                {t("workbench.autolabSdkPath")}
              </label>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  value={autolabSdkPath}
                  onChange={(e) => onChangeAutolabSdkPath(e.target.value)}
                  placeholder={probe.autolab.detected_sdk_path ?? "C:\\Program Files\\Metrohm Autolab\\autolabsdk"}
                  className="ec-input flex-1 !py-1 !text-[11px] font-mono min-w-0"
                />
                <button
                  type="button"
                  disabled={!isTauriRuntime()}
                  onClick={async () => {
                    const p = await pickFolderNative();
                    if (p) onChangeAutolabSdkPath(p);
                  }}
                  className="ec-btn !py-1 !px-2 !text-[11px] shrink-0 disabled:opacity-40"
                >
                  <FolderOpen size={12} />
                </button>
              </div>
            </div>

            <div className="space-y-1">
              <label className="text-[10px] font-semibold" style={{ color: "var(--ec-text-muted)" }}>
                {t("workbench.autolabHwSetup")}
              </label>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  value={autolabHwSetupPath}
                  onChange={(e) => onChangeAutolabHwSetupPath(e.target.value)}
                  placeholder="HardwareSetup.xml"
                  className="ec-input flex-1 !py-1 !text-[11px] font-mono min-w-0"
                />
                <button
                  type="button"
                  disabled={!isTauriRuntime()}
                  onClick={async () => {
                    const p = await pickXmlFileNative();
                    if (p) onChangeAutolabHwSetupPath(p);
                  }}
                  className="ec-btn !py-1 !px-2 !text-[11px] shrink-0 disabled:opacity-40"
                >
                  <FolderOpen size={12} />
                </button>
              </div>
            </div>

            <div className="space-y-1">
              <label className="text-[10px] font-semibold" style={{ color: "var(--ec-text-muted)" }}>
                {t("workbench.autolabNoxPath")}
              </label>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  value={autolabNoxPath}
                  onChange={(e) => onChangeAutolabNoxPath(e.target.value)}
                  placeholder="procedure.nox"
                  className="ec-input flex-1 !py-1 !text-[11px] font-mono min-w-0"
                />
                <button
                  type="button"
                  disabled={!isTauriRuntime()}
                  onClick={async () => {
                    const p = await pickNoxFileNative();
                    if (p) onChangeAutolabNoxPath(p);
                  }}
                  className="ec-btn !py-1 !px-2 !text-[11px] shrink-0 disabled:opacity-40"
                >
                  <FolderOpen size={12} />
                </button>
              </div>
            </div>
          </section>

          {/* External JSON-RPC Plugins */}
          <section
            className="ec-panel-elevated rounded-lg border p-3 space-y-2"
            style={{ borderColor: "var(--ec-border)" }}
          >
            <div className="flex items-center gap-1.5 font-semibold">
              <Plug size={13} style={{ color: "var(--ec-accent)" }} />
              <span>{t("workbench.pluginsTitle")}</span>
            </div>
            {probe.plugins.length === 0 ? (
              <p className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("workbench.noPlugins")}
              </p>
            ) : (
              <div className="space-y-1.5">
                {probe.plugins.map((pl) => (
                  <div
                    key={pl.id}
                    className="rounded border px-2.5 py-1.5 text-[11px]"
                    style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-bg)" }}
                  >
                    <div className="font-semibold flex items-center justify-between">
                      <span>{pl.name}</span>
                      <span className="font-mono text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                        v{pl.version}
                      </span>
                    </div>
                    <div className="text-[10px] font-mono" style={{ color: "var(--ec-text-muted)" }}>
                      {pl.vendor} · {pl.id}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>

          {/* Open-Source Zero-Proprietary-DLL Notice (moved out of main LiveWorkbench) */}
          <footer
            data-testid="settings-open-source-footer"
            className="text-[11px] leading-relaxed pt-3 border-t"
            style={{ borderColor: "var(--ec-border-subtle)", color: "var(--ec-text-muted)" }}
          >
            {t("workbench.openSourceNote")}
          </footer>
        </div>
      </div>
    </div>
  );
});
