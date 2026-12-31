import React from "react";
import { FileUp, FolderOpen, Sparkles, Zap } from "lucide-react";
import { useI18n } from "../i18n";

export interface WelcomeEmptyStateProps {
  onImportFiles: () => void;
  onEnterLiveWorkbench: () => void;
  onLoadDemo: () => void;
  onOpenProject: () => void;
}

/**
 * Quiet Workstation v1.9.0 zero-file welcome state:
 * Clean 3-card centered onboarding canvas when no dataset is loaded.
 */
export const WelcomeEmptyState: React.FC<WelcomeEmptyStateProps> = ({
  onImportFiles,
  onEnterLiveWorkbench,
  onLoadDemo,
  onOpenProject,
}) => {
  const { t } = useI18n();

  return (
    <div
      data-testid="welcome-empty-state"
      className="h-full w-full flex flex-col items-center justify-center p-8 overflow-y-auto"
      style={{ backgroundColor: "var(--ec-bg)" }}
    >
      <div className="max-w-3xl w-full space-y-8">
        <div className="text-center space-y-1.5">
          <h1 className="text-xl font-semibold tracking-tight">{t("welcome.title")}</h1>
          {t("welcome.subtitle").trim() && (
            <p className="text-xs max-w-xl mx-auto" style={{ color: "var(--ec-text-muted)" }}>
              {t("welcome.subtitle")}
            </p>
          )}
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
          {/* Card 1: Open / Drop Files */}
          <button
            type="button"
            data-testid="welcome-card-import"
            onClick={onImportFiles}
            className="ec-surface-soft p-6 text-left flex flex-col gap-3 cursor-pointer transition-transform hover:-translate-y-0.5 hover:brightness-105"
          >
            <div
              className="w-9 h-9 rounded-lg flex items-center justify-center"
              style={{
                backgroundColor: "color-mix(in srgb, var(--ec-accent) 16%, transparent)",
                color: "var(--ec-accent)",
              }}
            >
              <FileUp size={18} />
            </div>
            <div className="space-y-1">
              <div className="text-sm font-semibold">{t("welcome.cardOpenTitle")}</div>
              <div className="text-xs leading-relaxed" style={{ color: "var(--ec-text-muted)" }}>
                {t("welcome.cardOpenDesc")}
              </div>
            </div>
          </button>

          {/* Card 2: Enter Live Workbench */}
          <button
            type="button"
            data-testid="welcome-card-live"
            onClick={onEnterLiveWorkbench}
            className="ec-surface-soft p-6 text-left flex flex-col gap-3 cursor-pointer transition-transform hover:-translate-y-0.5 hover:brightness-105"
          >
            <div
              className="w-9 h-9 rounded-lg flex items-center justify-center"
              style={{
                backgroundColor: "color-mix(in srgb, var(--ec-running) 16%, transparent)",
                color: "var(--ec-running)",
              }}
            >
              <Zap size={18} />
            </div>
            <div className="space-y-1">
              <div className="text-sm font-semibold">{t("welcome.cardLiveTitle")}</div>
              <div className="text-xs leading-relaxed" style={{ color: "var(--ec-text-muted)" }}>
                {t("welcome.cardLiveDesc")}
              </div>
            </div>
          </button>

          {/* Card 3: Demo / Recent Projects */}
          <div className="ec-surface-soft p-6 text-left flex flex-col gap-3">
            <div
              className="w-9 h-9 rounded-lg flex items-center justify-center"
              style={{
                backgroundColor: "color-mix(in srgb, var(--ec-text-muted) 16%, transparent)",
                color: "var(--ec-text)",
              }}
            >
              <Sparkles size={18} />
            </div>
            <div className="space-y-1 flex-1">
              <div className="text-sm font-semibold">{t("welcome.cardDemoTitle")}</div>
              <div className="text-xs leading-relaxed" style={{ color: "var(--ec-text-muted)" }}>
                {t("welcome.cardDemoDesc")}
              </div>
            </div>
            <div className="flex items-center gap-2 pt-1">
              <button
                type="button"
                data-testid="welcome-load-demo-btn"
                onClick={onLoadDemo}
                className="ec-btn ec-btn-primary !py-1 !px-2.5 !text-[11px]"
              >
                {t("welcome.loadDemo")}
              </button>
              <button
                type="button"
                data-testid="welcome-open-project-btn"
                onClick={onOpenProject}
                className="ec-btn !py-1 !px-2.5 !text-[11px]"
              >
                <FolderOpen size={12} />
                <span>{t("welcome.openProject")}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
