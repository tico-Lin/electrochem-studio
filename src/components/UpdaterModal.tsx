import React, { useState } from "react";
import {
  CheckCircle2,
  Download,
  ExternalLink,
  KeyRound,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import { useI18n } from "../i18n";
import type {
  UpdateCheckResult,
  UpdaterProgressEvent,
  UpdaterSettings,
} from "../types/electrochem";

interface UpdaterModalProps {
  open: boolean;
  onClose: () => void;
  settings: UpdaterSettings;
  checkResult: UpdateCheckResult | null;
  checking: boolean;
  downloading: boolean;
  progress: UpdaterProgressEvent | null;
  savedPath: string | null;
  error: string | null;
  onCheckNow: () => void;
  onSaveSettings: (token: string | null, clearToken: boolean, autoCheckOnStartup: boolean) => void;
  onDownloadInstaller: () => void;
  onInstallInPlace: () => void;
  onApplySeamlessUpdate?: () => void;
  onOpenReleasePage: () => void;
}

export const UpdaterModal: React.FC<UpdaterModalProps> = ({
  open,
  onClose,
  settings,
  checkResult,
  checking,
  downloading,
  progress,
  savedPath,
  error,
  onCheckNow,
  onSaveSettings,
  onDownloadInstaller,
  onInstallInPlace,
  onApplySeamlessUpdate,
  onOpenReleasePage,
}) => {
  const { t } = useI18n();
  const [tokenInput, setTokenInput] = useState("");
  const [showSettings, setShowSettings] = useState(false);

  if (!open) return null;

  const hasUpdate = Boolean(checkResult?.update_available && checkResult.latest_version);
  const canInPlace = Boolean(hasUpdate && checkResult?.has_in_place_signature && checkResult.manifest_url);
  const canSeamless = Boolean(
    hasUpdate && (canInPlace || (checkResult?.asset_download_url && onApplySeamlessUpdate))
  );
  const pct = progress?.percent ?? 0;
  const stageLabel =
    progress?.stage === "verifying"
      ? t("updater.stageVerifying")
      : progress?.stage === "restarting"
      ? t("updater.stageRestarting")
      : t("updater.stageDownloading");

  return (
    <div
      data-testid="updater-modal"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
      onClick={onClose}
    >
      <div
        className="ec-panel rounded-xl border shadow-2xl w-full max-w-lg max-h-[85vh] flex flex-col overflow-hidden"
        style={{ borderColor: "var(--ec-border)" }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div
          className="px-4 py-3 border-b flex items-center justify-between"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <div className="flex items-center gap-2">
            <Sparkles size={16} style={{ color: "var(--ec-accent)" }} />
            <h2 className="text-sm font-bold">{t("updater.title")}</h2>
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

        {/* Body */}
        <div className="p-4 space-y-3 overflow-y-auto text-xs">
          {/* Version Summary Card */}
          <div
            className="ec-panel-elevated rounded-lg border p-3 flex items-center justify-between gap-3"
            style={{ borderColor: "var(--ec-border)" }}
          >
            <div className="space-y-0.5">
              <div style={{ color: "var(--ec-text-muted)" }}>{t("updater.currentVersion")}</div>
              <div className="text-base font-mono font-bold">v{settings.current_version}</div>
            </div>
            {checkResult?.latest_version && (
              <div className="space-y-0.5 text-right">
                <div style={{ color: "var(--ec-text-muted)" }}>{t("updater.latestVersion")}</div>
                <div
                  className="text-base font-mono font-bold"
                  style={{ color: hasUpdate ? "#10B981" : "var(--ec-text)" }}
                >
                  v{checkResult.latest_version}
                </div>
              </div>
            )}
            <button
              type="button"
              data-testid="updater-check-btn"
              disabled={checking || downloading}
              onClick={onCheckNow}
              className="ec-btn ec-btn-primary shrink-0"
            >
              <RefreshCw size={13} className={checking ? "animate-spin" : ""} />
              {checking ? t("updater.checking") : t("updater.checkNow")}
            </button>
          </div>

          {/* Status Banner */}
          {checkResult && !checking && (
            <div
              className="rounded-lg border px-3 py-2 flex items-center gap-2"
              style={{
                borderColor: hasUpdate ? "#10B981" : "var(--ec-border)",
                backgroundColor: hasUpdate ? "rgba(16, 185, 129, 0.1)" : "var(--ec-surface-elevated)",
              }}
            >
              {hasUpdate ? (
                <Sparkles size={14} className="text-emerald-500 shrink-0" />
              ) : (
                <CheckCircle2 size={14} style={{ color: "var(--ec-accent)" }} className="shrink-0" />
              )}
              <span className="font-medium">
                {hasUpdate
                  ? t("updater.updateAvailable").replace(
                      "{version}",
                      `v${checkResult.latest_version}`
                    )
                  : checkResult.latest_version
                  ? t("updater.upToDate")
                  : t("updater.checkFailed")}
              </span>
            </div>
          )}

          {/* Release Notes */}
          {hasUpdate && checkResult?.release_notes && (
            <div className="space-y-1">
              <div className="font-semibold text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
                {t("updater.releaseNotes")}
              </div>
              <pre
                className="ec-panel-elevated rounded-md border p-2.5 text-[11px] whitespace-pre-wrap max-h-40 overflow-y-auto font-sans"
                style={{ borderColor: "var(--ec-border)" }}
              >
                {checkResult.release_notes}
              </pre>
            </div>
          )}

          {/* Multi-Stage Progress Bar (downloading -> verifying -> restarting) */}
          {downloading && (
            <div className="space-y-1.5" data-testid="updater-progress-bar">
              <div className="flex justify-between text-[11px] font-mono">
                <span data-testid="updater-progress-stage">{stageLabel}</span>
                <span>{progress?.percent != null ? `${pct.toFixed(1)}%` : "…"}</span>
              </div>
              <div className="h-2 rounded-full overflow-hidden bg-black/20">
                <div
                  className="h-full transition-all"
                  style={{
                    width: `${
                      progress?.stage === "restarting"
                        ? 100
                        : Math.max(4, Math.min(100, pct))
                    }%`,
                    backgroundColor:
                      progress?.stage === "restarting" ? "#10B981" : "var(--ec-accent)",
                  }}
                />
              </div>
              <div className="flex justify-between text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                <span className={progress?.stage === "downloading" ? "font-bold text-emerald-400" : ""}>
                  1. {t("updater.stageDownloading")}
                </span>
                <span className={progress?.stage === "verifying" ? "font-bold text-emerald-400" : ""}>
                  2. {t("updater.stageVerifying")}
                </span>
                <span className={progress?.stage === "restarting" ? "font-bold text-emerald-400" : ""}>
                  3. {t("updater.stageRestarting")}
                </span>
              </div>
            </div>
          )}

          {/* Saved path confirmation */}
          {savedPath && (
            <div
              className="rounded-md border px-2.5 py-1.5 text-[11px] font-mono break-all"
              style={{
                borderColor: "#10B981",
                backgroundColor: "rgba(16, 185, 129, 0.1)",
              }}
            >
              {t("updater.downloadedTo")}: {savedPath}
            </div>
          )}

          {/* Error message */}
          {error && (
            <div
              className="rounded-md border px-2.5 py-1.5 text-[11px]"
              style={{
                borderColor: "#EF4444",
                backgroundColor: "rgba(239, 68, 68, 0.12)",
                color: "#F87171",
              }}
            >
              {error}
            </div>
          )}

          {/* Action Buttons */}
          {hasUpdate && (
            <div className="flex flex-wrap gap-2">
              {canSeamless && (
                <button
                  type="button"
                  data-testid="updater-apply-seamless-btn"
                  disabled={downloading}
                  onClick={() =>
                    onApplySeamlessUpdate ? onApplySeamlessUpdate() : onInstallInPlace()
                  }
                  className="ec-btn ec-btn-primary flex-1 font-semibold"
                >
                  <ShieldCheck size={14} />
                  {t("updater.applySeamless")}
                </button>
              )}
              {checkResult?.asset_download_url && (
                <button
                  type="button"
                  data-testid="updater-download-btn"
                  disabled={downloading}
                  onClick={onDownloadInstaller}
                  className={`ec-btn flex-1 ${!canSeamless ? "ec-btn-primary" : ""}`}
                >
                  <Download size={14} />
                  {t("updater.downloadExe")}
                </button>
              )}
              <button
                type="button"
                data-testid="updater-open-release-btn"
                onClick={onOpenReleasePage}
                className="ec-btn"
              >
                <ExternalLink size={13} />
                {t("updater.openReleasePage")}
              </button>
            </div>
          )}

          {/* Private Repo Settings (local-only token, never written to .ecproj) */}
          <div className="border-t pt-2.5 space-y-2" style={{ borderColor: "var(--ec-border)" }}>
            <div className="flex items-center justify-between">
              <button
                type="button"
                onClick={() => setShowSettings((v) => !v)}
                className="flex items-center gap-1.5 text-[11px] font-medium cursor-pointer"
                style={{ color: "var(--ec-text-muted)" }}
              >
                <KeyRound size={12} />
                {t("updater.privateSettings")}
                {settings.has_token && (
                  <span className="px-1.5 py-0.2 rounded text-[9px] font-semibold bg-emerald-500/15 text-emerald-500">
                    {t("updater.tokenConfigured")}
                  </span>
                )}
              </button>
              <label className="flex items-center gap-1.5 text-[11px] cursor-pointer">
                <input
                  type="checkbox"
                  checked={settings.auto_check_on_startup}
                  onChange={(e) => onSaveSettings(null, false, e.target.checked)}
                />
                <span>{t("updater.autoCheck")}</span>
              </label>
            </div>

            {showSettings && (
              <div
                className="ec-panel-elevated rounded-md border p-2.5 space-y-2"
                style={{ borderColor: "var(--ec-border)" }}
              >
                <div className="text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                  {t("updater.tokenHint")}
                </div>
                <div className="flex items-center gap-1.5">
                  <input
                    type="password"
                    data-testid="updater-token-input"
                    value={tokenInput}
                    onChange={(e) => setTokenInput(e.target.value)}
                    placeholder={settings.has_token ? "••••••••••••••••" : "ghp_..."}
                    className="ec-input flex-1 !text-[11px]"
                  />
                  <button
                    type="button"
                    data-testid="updater-save-token-btn"
                    disabled={!tokenInput.trim()}
                    onClick={() => {
                      onSaveSettings(tokenInput.trim(), false, settings.auto_check_on_startup);
                      setTokenInput("");
                    }}
                    className="ec-btn ec-btn-primary !py-1 !text-[11px]"
                  >
                    {t("updater.saveToken")}
                  </button>
                  {settings.has_token && (
                    <button
                      type="button"
                      data-testid="updater-clear-token-btn"
                      onClick={() => onSaveSettings(null, true, settings.auto_check_on_startup)}
                      className="ec-btn !py-1 !text-[11px]"
                      title={t("updater.clearToken")}
                    >
                      <Trash2 size={12} />
                    </button>
                  )}
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
