import React from "react";
import {
  AlertOctagon,
  BarChart3,
  Contrast,
  Cpu,
  Download,
  FileUp,
  FlaskConical,
  FolderOpen,
  Globe,
  Palette,
  PanelLeft,
  PanelRight,
  Save,
  ScrollText,
  Sliders,
  Sparkles,
  Zap,
} from "lucide-react";
import { LOCALES, useI18n, type LocaleId } from "../i18n";
import { useTheme, type ThemeMode } from "../theme";
import type { WorkspaceViewMode } from "../types/electrochem";

interface TopRibbonProps {
  workspaceView?: WorkspaceViewMode;
  onChangeWorkspaceView?: (mode: WorkspaceViewMode) => void;
  liveCompletedBadge?: boolean;
  onImport: () => void;
  onOpenProject?: () => void;
  onSaveProject?: () => void;
  onOpenWizard: () => void;
  onLoadDemo: () => void;
  onOpenExport: () => void;
  onOpenThemeStudio: () => void;
  onOpenInstrument?: () => void;
  liveInstrumentActive?: boolean;
  halConnected?: boolean;
  halAnyRunning?: boolean;
  estopLatched?: boolean;
  onTriggerEstop?: () => void;
  logsOpen?: boolean;
  logErrorCount?: number;
  onToggleLogs?: () => void;
  updateAvailable?: boolean;
  latestVersion?: string | null;
  onOpenUpdater?: () => void;
  leftOpen: boolean;
  rightOpen: boolean;
  onToggleLeft: () => void;
  onToggleRight: () => void;
  hasActiveDataset: boolean;
}

export const TopRibbon: React.FC<TopRibbonProps> = ({
  workspaceView = "analysis",
  onChangeWorkspaceView,
  liveCompletedBadge = false,
  onImport,
  onOpenProject,
  onSaveProject,
  onOpenWizard,
  onLoadDemo,
  onOpenExport,
  onOpenThemeStudio,
  onOpenInstrument,
  liveInstrumentActive = false,
  halConnected = false,
  halAnyRunning = false,
  estopLatched = false,
  onTriggerEstop,
  logsOpen = false,
  logErrorCount = 0,
  onToggleLogs,
  updateAvailable = false,
  latestVersion = null,
  onOpenUpdater,
  leftOpen,
  rightOpen,
  onToggleLeft,
  onToggleRight,
  hasActiveDataset,
}) => {
  const { locale, availableLocales, setLocale, t } = useI18n();
  const { mode, setMode, toggleHybridCanvasInvert } = useTheme();
  const showGlobalEstop = Boolean(
    onTriggerEstop && (halConnected || halAnyRunning || estopLatched)
  );

  return (
    <header
      className="ec-panel flex items-center justify-between gap-2 border-b px-3 py-1.5 select-none shrink-0"
      style={{ minHeight: 44 }}
    >
      {/* Left: Brand & Panel Toggles */}
      <div className="flex items-center gap-2 min-w-0">
        <button
          type="button"
          onClick={onToggleLeft}
          className="ec-btn hidden md:inline-flex !p-1.5"
          title={t("explorer.title")}
          aria-pressed={leftOpen}
        >
          <PanelLeft size={15} />
        </button>

        <div className="flex items-center gap-1.5 min-w-0">
          <div
            className="flex items-center justify-center rounded-md shrink-0"
            style={{
              width: 26,
              height: 26,
              backgroundColor: "var(--ec-accent)",
              color: "var(--ec-accent-fg)",
            }}
          >
            <FlaskConical size={15} />
          </div>
          <div className="leading-tight truncate">
            <div className="text-xs font-bold tracking-tight truncate">{t("app.title")}</div>
            <div
              className="text-[10px] hidden lg:block truncate"
              style={{ color: "var(--ec-text-muted)" }}
            >
              {t("app.subtitle")}
            </div>
          </div>
        </div>
      </div>

      {/* Center: Primary Workspace Switcher + Actions + Persistent Global Red E-STOP */}
      <div className="flex items-center gap-1.5 overflow-x-auto">
        {onChangeWorkspaceView && (
          <div
            role="tablist"
            data-testid="workspace-mode-switcher"
            className="inline-flex items-center rounded-md border p-0.5 shrink-0 mr-1"
            style={{
              borderColor: "var(--ec-border)",
              backgroundColor: "var(--ec-bg)",
            }}
          >
            <button
              type="button"
              role="tab"
              data-testid="workspace-tab-analysis"
              aria-selected={workspaceView === "analysis"}
              onClick={() => onChangeWorkspaceView("analysis")}
              className={`ec-btn !py-0.5 !px-2 !text-[11px] !border-0 ${
                workspaceView === "analysis" ? "ec-btn-primary" : ""
              }`}
            >
              <BarChart3 size={13} />
              <span className="hidden sm:inline">{t("workbench.modeAnalysis")}</span>
            </button>
            <button
              type="button"
              role="tab"
              data-testid="workspace-tab-live"
              aria-selected={workspaceView === "live"}
              onClick={() => onChangeWorkspaceView("live")}
              className={`ec-btn !py-0.5 !px-2 !text-[11px] !border-0 relative ${
                workspaceView === "live" ? "ec-btn-primary" : ""
              }`}
            >
              <Zap size={13} />
              <span className="hidden sm:inline">{t("workbench.modeLive")}</span>
              {liveInstrumentActive && (
                <span
                  data-testid="workspace-live-dot"
                  className="inline-block w-2 h-2 rounded-full bg-emerald-400 animate-pulse"
                />
              )}
              {!liveInstrumentActive && liveCompletedBadge && (
                <span
                  data-testid="workspace-completed-dot"
                  className="inline-block w-2 h-2 rounded-full bg-blue-400"
                />
              )}
            </button>
          </div>
        )}

        <button
          type="button"
          onClick={onImport}
          className="ec-btn ec-btn-primary"
          title={`${t("ribbon.import")} (Ctrl/Cmd+O)`}
        >
          <FileUp size={14} />
          <span className="hidden sm:inline">{t("ribbon.import")}</span>
        </button>
        {onOpenProject && (
          <button
            type="button"
            data-testid="ribbon-open-project-btn"
            onClick={onOpenProject}
            className="ec-btn"
            title={t("ribbon.openProject")}
          >
            <FolderOpen size={14} />
            <span className="hidden xl:inline">{t("ribbon.openProject")}</span>
          </button>
        )}
        {onSaveProject && (
          <button
            type="button"
            data-testid="ribbon-save-project-btn"
            onClick={onSaveProject}
            disabled={!hasActiveDataset}
            className="ec-btn disabled:opacity-40"
            title={`${t("ribbon.saveProject")} (Ctrl/Cmd+S)`}
          >
            <Save size={14} />
            <span className="hidden xl:inline">{t("ribbon.saveProject")}</span>
          </button>
        )}
        <button type="button" onClick={onOpenWizard} className="ec-btn">
          <Sliders size={14} />
          <span className="hidden xl:inline">{t("ribbon.wizard")}</span>
        </button>
        <button type="button" onClick={onLoadDemo} className="ec-btn">
          <Sparkles size={14} />
          <span className="hidden lg:inline">{t("ribbon.demo")}</span>
        </button>
        {onOpenInstrument && !onChangeWorkspaceView && (
          <button
            type="button"
            data-testid="ribbon-instrument-btn"
            onClick={onOpenInstrument}
            className="ec-btn relative"
            title={t("inst.modalTitle")}
          >
            <Cpu size={14} />
            <span className="hidden lg:inline">{t("ribbon.instrument")}</span>
            {liveInstrumentActive && (
              <span className="inline-block w-2 h-2 rounded-full bg-emerald-400 animate-pulse" />
            )}
          </button>
        )}
        {showGlobalEstop && (
          <button
            type="button"
            data-testid="global-estop-btn"
            onClick={onTriggerEstop}
            className={`ec-btn font-bold shrink-0 !border-red-500 !bg-red-600 !text-white hover:!bg-red-700 ${
              halAnyRunning ? "animate-pulse" : ""
            }`}
            title={t("hub.estopTitle")}
          >
            <AlertOctagon size={14} />
            <span>{t("hub.estopBtn")}</span>
          </button>
        )}
        <button
          type="button"
          onClick={onOpenExport}
          disabled={!hasActiveDataset}
          className="ec-btn disabled:opacity-40"
          title={`${t("ribbon.export")} (Ctrl/Cmd+E)`}
        >
          <Download size={14} />
          <span className="hidden sm:inline">{t("ribbon.export")}</span>
        </button>
        {onToggleLogs && (
          <button
            type="button"
            data-testid="ribbon-logs-btn"
            onClick={onToggleLogs}
            aria-pressed={logsOpen}
            className={`ec-btn ${logsOpen ? "ec-btn-primary" : ""}`}
            title={t("logs.title")}
          >
            <ScrollText size={14} />
            <span className="hidden xl:inline">{t("ribbon.logs")}</span>
            {logErrorCount > 0 && (
              <span
                data-testid="ribbon-logs-error-badge"
                className="px-1 rounded-full text-[9px] font-bold bg-red-600 text-white"
              >
                {logErrorCount}
              </span>
            )}
          </button>
        )}
        {onOpenUpdater && (
          <button
            type="button"
            data-testid="ribbon-updater-btn"
            onClick={onOpenUpdater}
            className="ec-btn relative"
            style={
              updateAvailable
                ? { borderColor: "#10B981", color: "#10B981" }
                : undefined
            }
            title={
              updateAvailable && latestVersion
                ? t("updater.updateAvailable").replace("{version}", `v${latestVersion}`)
                : t("updater.title")
            }
          >
            <Sparkles size={13} />
            <span className="hidden xl:inline text-[11px]">
              {updateAvailable && latestVersion
                ? `v${latestVersion}`
                : t("updater.badgeShort")}
            </span>
            {updateAvailable && (
              <span
                data-testid="ribbon-updater-dot"
                className="inline-block w-2 h-2 rounded-full bg-emerald-500 animate-pulse"
              />
            )}
          </button>
        )}
      </div>

      {/* Right: Extensible Language Selector & 4-Mode Theme Controls */}
      <div className="flex items-center gap-1.5 shrink-0">
        <div className="flex items-center gap-1">
          <Globe size={13} style={{ color: "var(--ec-text-muted)" }} className="hidden sm:block" />
          <select
            aria-label={t("ribbon.language")}
            value={locale}
            onChange={(e) => setLocale(e.target.value as LocaleId)}
            className="ec-input !py-1 !text-xs"
          >
            {availableLocales.map((loc) => (
              <option key={loc} value={loc}>
                {LOCALES[loc]?.label ?? loc}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center gap-1">
          <Palette size={13} style={{ color: "var(--ec-text-muted)" }} className="hidden sm:block" />
          <select
            aria-label={t("ribbon.theme")}
            value={mode}
            onChange={(e) => {
              const next = e.target.value as ThemeMode;
              setMode(next);
              if (next === "custom") onOpenThemeStudio();
            }}
            className="ec-input !py-1 !text-xs max-w-[130px]"
          >
            <option value="pure-black">{t("theme.pureBlack")}</option>
            <option value="pure-white">{t("theme.pureWhite")}</option>
            <option value="hybrid">{t("theme.hybrid")}</option>
            <option value="custom">{t("theme.custom")}</option>
          </select>
        </div>

        {mode === "hybrid" && (
          <button
            type="button"
            onClick={toggleHybridCanvasInvert}
            className="ec-btn !p-1.5"
            title={t("ribbon.invertCanvas")}
          >
            <Contrast size={14} />
          </button>
        )}

        {mode === "custom" && (
          <button
            type="button"
            onClick={onOpenThemeStudio}
            className="ec-btn !p-1.5"
            title={t("theme.studioTitle")}
          >
            <Palette size={14} />
          </button>
        )}

        <button
          type="button"
          onClick={onToggleRight}
          className="ec-btn hidden md:inline-flex !p-1.5"
          title={t("inspector.title")}
          aria-pressed={rightOpen}
        >
          <PanelRight size={15} />
        </button>
      </div>
    </header>
  );
};
