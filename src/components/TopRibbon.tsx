import React, { useEffect, useRef, useState } from "react";
import {
  AlertOctagon,
  BarChart3,
  Contrast,
  Download,
  FilePlus2,
  FlaskConical,
  FolderOpen,
  Globe,
  Info,
  Palette,
  PanelLeft,
  PanelRight,
  Save,
  Settings,
  Sliders,
  Sparkles,
  Zap,
} from "lucide-react";
import { LOCALES, useI18n, type LocaleId } from "../i18n";
import { useTheme, type ThemeMode } from "../theme";
import type { WorkspaceViewMode } from "../types/electrochem";

export interface TopRibbonProps {
  workspaceView?: WorkspaceViewMode;
  onChangeWorkspaceView?: (mode: WorkspaceViewMode) => void;
  liveCompletedBadge?: boolean;
  activeContextLabel?: string | null;
  connectedModelLabel?: string | null;
  onImport: () => void;
  onOpenProject?: () => void;
  onSaveProject?: () => void;
  onOpenWizard: () => void;
  onLoadDemo: () => void;
  onOpenExport: () => void;
  onOpenBatchExport?: () => void;
  onOpenThemeStudio: () => void;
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
  currentVersion?: string;
  onOpenUpdater?: () => void;
  leftOpen: boolean;
  rightOpen: boolean;
  onToggleLeft: () => void;
  onToggleRight: () => void;
  hasActiveDataset: boolean;
  initialSystemMenuOpen?: boolean;
}

/**
 * Quiet Workstation v1.9.0 Top Bar (single 46px row, 3 serene zones):
 *  - Left: Brand mark + Primary mode pill (`Analysis` | `Live`)
 *  - Center: Active file / experiment context summary (empty when idle)
 *  - Right: Contextual actions (`+ Import` & `Export` in analysis, Status pill & `E-STOP` in live)
 *           + single `⚙` System Menu popover (projects, batch export, wizard, demo, language, theme, updater).
 */
export const TopRibbon: React.FC<TopRibbonProps> = ({
  workspaceView = "analysis",
  onChangeWorkspaceView,
  liveCompletedBadge = false,
  activeContextLabel = null,
  connectedModelLabel = null,
  onImport,
  onOpenProject,
  onSaveProject,
  onOpenWizard,
  onLoadDemo,
  onOpenExport,
  onOpenBatchExport,
  onOpenThemeStudio,
  liveInstrumentActive = false,
  halConnected = false,
  halAnyRunning = false,
  estopLatched = false,
  onTriggerEstop,
  updateAvailable = false,
  latestVersion = null,
  currentVersion = "1.9.1",
  onOpenUpdater,
  leftOpen,
  rightOpen,
  onToggleLeft,
  onToggleRight,
  hasActiveDataset,
  initialSystemMenuOpen = false,
}) => {
  const { locale, availableLocales, setLocale, t } = useI18n();
  const { mode, setMode, toggleHybridCanvasInvert } = useTheme();
  const [menuOpen, setMenuOpen] = useState(initialSystemMenuOpen);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const onDocClick = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuOpen(false);
    };
    document.addEventListener("mousedown", onDocClick);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDocClick);
      document.removeEventListener("keydown", onKey);
    };
  }, [menuOpen]);

  const isLiveMode = workspaceView === "live";
  // LiveWorkbench renders its own single E-STOP button inside the Live toolbar.
  // TopRibbon only surfaces the global E-STOP while browsing the Analysis tab with active hardware.
  const showGlobalEstop = Boolean(
    !isLiveMode && onTriggerEstop && (halConnected || halAnyRunning || estopLatched)
  );
  const showLeftToggle = isLiveMode || hasActiveDataset;

  return (
    <header
      data-testid="quiet-top-ribbon"
      className="ec-panel grid grid-cols-[auto_1fr_auto] items-center gap-3 border-b px-3 select-none shrink-0"
      style={{ height: 46, borderColor: "var(--ec-border-subtle)" }}
    >
      {/* Left: Sidebar toggle (per-tab independent) + Brand mark + Primary segmented pill */}
      <div className="flex items-center gap-2 min-w-0">
        {showLeftToggle && (
          <button
            type="button"
            data-testid="ribbon-toggle-left-btn"
            onClick={onToggleLeft}
            className="ec-btn ec-btn-ghost hidden md:inline-flex !p-1.5"
            style={{ color: leftOpen ? "var(--ec-text)" : "var(--ec-text-muted)" }}
            title={
              isLiveMode
                ? leftOpen
                  ? t("workbench.focusModeEnter")
                  : t("workbench.focusModeExit")
                : t("explorer.title")
            }
            aria-pressed={leftOpen}
          >
            <PanelLeft size={15} />
          </button>
        )}

        <div className="flex items-center gap-2 min-w-0">
          <div
            className="flex items-center justify-center rounded-md shrink-0"
            style={{
              width: 24,
              height: 24,
              backgroundColor: "var(--ec-accent)",
              color: "var(--ec-accent-fg)",
            }}
          >
            <FlaskConical size={14} />
          </div>
          <span className="text-xs font-semibold tracking-tight hidden sm:inline truncate">
            {t("app.title")}
          </span>
        </div>

        {onChangeWorkspaceView && (
          <div
            role="tablist"
            data-testid="workspace-mode-switcher"
            className="ec-segmented ml-1 shrink-0"
          >
            <button
              type="button"
              role="tab"
              data-testid="workspace-tab-analysis"
              aria-selected={!isLiveMode}
              onClick={() => onChangeWorkspaceView("analysis")}
              className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors ${
                !isLiveMode ? "font-semibold" : ""
              }`}
              style={
                !isLiveMode
                  ? {
                      backgroundColor: "var(--ec-surface-elevated)",
                      color: "var(--ec-text)",
                    }
                  : { color: "var(--ec-text-muted)" }
              }
            >
              <BarChart3 size={12} />
              <span>{t("ribbon.modeAnalysisShort")}</span>
            </button>
            <button
              type="button"
              role="tab"
              data-testid="workspace-tab-live"
              aria-selected={isLiveMode}
              onClick={() => onChangeWorkspaceView("live")}
              className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors relative ${
                isLiveMode ? "font-semibold" : ""
              }`}
              style={
                isLiveMode
                  ? {
                      backgroundColor: "var(--ec-surface-elevated)",
                      color: "var(--ec-text)",
                    }
                  : { color: "var(--ec-text-muted)" }
              }
            >
              <Zap size={12} />
              <span>{t("ribbon.modeLiveShort")}</span>
              {liveInstrumentActive && (
                <span
                  data-testid="workspace-live-dot"
                  className="inline-block w-1.5 h-1.5 rounded-full animate-pulse"
                  style={{ backgroundColor: "var(--ec-running)" }}
                />
              )}
              {!liveInstrumentActive && liveCompletedBadge && (
                <span
                  data-testid="workspace-completed-dot"
                  className="inline-block w-1.5 h-1.5 rounded-full"
                  style={{ backgroundColor: "var(--ec-completed)" }}
                />
              )}
            </button>
          </div>
        )}
      </div>

      {/* Center: Quiet Active Context Summary (blank when no file loaded) */}
      <div className="min-w-0 flex items-center justify-center">
        {activeContextLabel && (
          <span
            data-testid="ribbon-context-label"
            className="text-[11px] font-mono truncate max-w-[36vw]"
            style={{ color: "var(--ec-text-muted)" }}
            title={activeContextLabel}
          >
            {activeContextLabel}
          </span>
        )}
      </div>

      {/* Right: Contextual Primary Actions + Single System Menu Gear */}
      <div className="flex items-center gap-1.5 shrink-0">
        {!isLiveMode ? (
          <>
            <button
              type="button"
              data-testid="ribbon-import-btn"
              onClick={onImport}
              className="ec-btn ec-btn-primary !py-1 !px-2.5 !text-[11px]"
              title={`${t("ribbon.import")} (Ctrl/Cmd+O)`}
            >
              <FilePlus2 size={13} />
              <span className="hidden sm:inline">{t("ribbon.import")}</span>
            </button>
            {hasActiveDataset && (
              <button
                type="button"
                data-testid="ribbon-export-btn"
                onClick={onOpenExport}
                className="ec-btn !py-1 !px-2.5 !text-[11px]"
                title={`${t("ribbon.export")} (Ctrl/Cmd+E)`}
              >
                <Download size={13} />
                <span className="hidden sm:inline">{t("ribbon.export")}</span>
              </button>
            )}
          </>
        ) : (
          <>
            {halConnected && (
              <span
                data-testid="ribbon-connection-pill"
                className="hidden sm:inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[11px] font-mono"
                style={{
                  backgroundColor: "color-mix(in srgb, var(--ec-running) 14%, transparent)",
                  color: "var(--ec-running)",
                }}
              >
                <span
                  className="inline-block w-1.5 h-1.5 rounded-full"
                  style={{ backgroundColor: "var(--ec-running)" }}
                />
                <span className="truncate max-w-[140px]">
                  {connectedModelLabel ?? t("hub.stateIdle")}
                </span>
              </span>
            )}
          </>
        )}

        {showGlobalEstop && (
          <button
            type="button"
            data-testid="global-estop-btn"
            onClick={onTriggerEstop}
            className={`ec-btn font-bold shrink-0 !py-1 !px-2.5 !text-[11px] !border-red-500 !bg-red-600 !text-white hover:!bg-red-700 ${
              halAnyRunning ? "animate-pulse" : ""
            }`}
            title={t("hub.estopTitle")}
          >
            <AlertOctagon size={13} />
            <span>{t("hub.estopBtn")}</span>
          </button>
        )}

        {/* Single Quiet System Menu Popover */}
        <div className="relative" ref={menuRef}>
          <button
            type="button"
            data-testid="ribbon-system-menu-btn"
            onClick={() => setMenuOpen((v) => !v)}
            aria-expanded={menuOpen}
            aria-label={t("ribbon.systemMenu")}
            title={t("ribbon.systemMenu")}
            className="ec-btn ec-btn-ghost !p-1.5 relative"
          >
            <Settings size={15} />
            {updateAvailable && (
              <span
                data-testid="ribbon-system-update-dot"
                className="absolute top-1 right-1 inline-block w-2 h-2 rounded-full"
                style={{ backgroundColor: "var(--ec-completed)" }}
              />
            )}
          </button>

          {menuOpen && (
            <div
              data-testid="ribbon-system-menu"
              className="ec-panel rounded-xl border shadow-2xl absolute right-0 mt-1.5 w-64 p-2 z-50 space-y-1.5 text-xs"
              style={{ borderColor: "var(--ec-border)" }}
            >
              {/* Projects & Data Utilities */}
              <div className="space-y-0.5">
                {onOpenProject && (
                  <button
                    type="button"
                    data-testid="ribbon-open-project-btn"
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenProject();
                    }}
                    className="ec-btn ec-btn-ghost w-full justify-start !py-1.5 !px-2.5 !text-[11px]"
                  >
                    <FolderOpen size={13} />
                    <span>{t("ribbon.openProject")}</span>
                  </button>
                )}
                {onSaveProject && (
                  <button
                    type="button"
                    data-testid="ribbon-save-project-btn"
                    disabled={!hasActiveDataset}
                    onClick={() => {
                      setMenuOpen(false);
                      onSaveProject();
                    }}
                    className="ec-btn ec-btn-ghost w-full justify-start !py-1.5 !px-2.5 !text-[11px] disabled:opacity-40"
                  >
                    <Save size={13} />
                    <span>{t("ribbon.saveProject")}</span>
                  </button>
                )}
                {onOpenBatchExport && (
                  <button
                    type="button"
                    data-testid="ribbon-batch-export-btn"
                    disabled={!hasActiveDataset}
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenBatchExport();
                    }}
                    className="ec-btn ec-btn-ghost w-full justify-start !py-1.5 !px-2.5 !text-[11px] disabled:opacity-40"
                  >
                    <Download size={13} />
                    <span>{t("ribbon.batchExport")}</span>
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    onOpenWizard();
                  }}
                  className="ec-btn ec-btn-ghost w-full justify-start !py-1.5 !px-2.5 !text-[11px]"
                >
                  <Sliders size={13} />
                  <span>{t("ribbon.wizard")}</span>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    onLoadDemo();
                  }}
                  className="ec-btn ec-btn-ghost w-full justify-start !py-1.5 !px-2.5 !text-[11px]"
                >
                  <Sparkles size={13} />
                  <span>{t("ribbon.demo")}</span>
                </button>
              </div>

              <div className="border-t pt-1.5 space-y-1.5" style={{ borderColor: "var(--ec-border-subtle)" }}>
                {/* Language */}
                <label className="flex items-center justify-between gap-2 px-2 text-[11px]">
                  <span className="inline-flex items-center gap-1.5" style={{ color: "var(--ec-text-muted)" }}>
                    <Globe size={12} />
                    {t("ribbon.language")}
                  </span>
                  <select
                    aria-label={t("ribbon.language")}
                    value={locale}
                    onChange={(e) => setLocale(e.target.value as LocaleId)}
                    className="ec-input !py-0.5 !text-[11px] max-w-[125px]"
                  >
                    {availableLocales.map((loc) => (
                      <option key={loc} value={loc}>
                        {LOCALES[loc]?.label ?? loc}
                      </option>
                    ))}
                  </select>
                </label>

                {/* Theme */}
                <label className="flex items-center justify-between gap-2 px-2 text-[11px]">
                  <span className="inline-flex items-center gap-1.5" style={{ color: "var(--ec-text-muted)" }}>
                    <Palette size={12} />
                    {t("ribbon.theme")}
                  </span>
                  <select
                    aria-label={t("ribbon.theme")}
                    value={mode}
                    onChange={(e) => {
                      const next = e.target.value as ThemeMode;
                      setMode(next);
                      if (next === "custom") {
                        setMenuOpen(false);
                        onOpenThemeStudio();
                      }
                    }}
                    className="ec-input !py-0.5 !text-[11px] max-w-[125px]"
                  >
                    <option value="pure-black">{t("theme.pureBlack")}</option>
                    <option value="pure-white">{t("theme.pureWhite")}</option>
                    <option value="hybrid">{t("theme.hybrid")}</option>
                    <option value="custom">{t("theme.custom")}</option>
                  </select>
                </label>

                {mode === "hybrid" && (
                  <button
                    type="button"
                    onClick={toggleHybridCanvasInvert}
                    className="ec-btn ec-btn-ghost w-full justify-start !py-1 !px-2.5 !text-[11px]"
                  >
                    <Contrast size={12} />
                    <span>{t("ribbon.invertCanvas")}</span>
                  </button>
                )}
                {mode === "custom" && (
                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenThemeStudio();
                    }}
                    className="ec-btn ec-btn-ghost w-full justify-start !py-1 !px-2.5 !text-[11px]"
                  >
                    <Palette size={12} />
                    <span>{t("theme.studioTitle")}</span>
                  </button>
                )}
              </div>

              {/* Updates & Version */}
              <div className="border-t pt-1.5 space-y-0.5" style={{ borderColor: "var(--ec-border-subtle)" }}>
                {onOpenUpdater && (
                  <button
                    type="button"
                    data-testid="ribbon-updater-btn"
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenUpdater();
                    }}
                    className="ec-btn ec-btn-ghost w-full justify-between !py-1.5 !px-2.5 !text-[11px]"
                  >
                    <span className="inline-flex items-center gap-1.5">
                      <Sparkles size={13} style={updateAvailable ? { color: "var(--ec-completed)" } : undefined} />
                      <span>{t("updater.title")}</span>
                    </span>
                    {updateAvailable && latestVersion && (
                      <span
                        data-testid="ribbon-updater-dot"
                        className="text-[10px] font-mono font-semibold"
                        style={{ color: "var(--ec-completed)" }}
                      >
                        v{latestVersion}
                      </span>
                    )}
                  </button>
                )}
                <div
                  className="px-2.5 py-1 flex items-center justify-between text-[10px] font-mono"
                  style={{ color: "var(--ec-text-muted)" }}
                >
                  <span className="inline-flex items-center gap-1">
                    <Info size={10} />
                    {t("ribbon.versionInfo")}
                  </span>
                  <span>v{currentVersion}</span>
                </div>
              </div>
            </div>
          )}
        </div>

        {!isLiveMode && hasActiveDataset && (
          <button
            type="button"
            data-testid="ribbon-toggle-right-btn"
            onClick={onToggleRight}
            className="ec-btn ec-btn-ghost hidden md:inline-flex !p-1.5"
            style={{ color: rightOpen ? "var(--ec-text)" : "var(--ec-text-muted)" }}
            title={t("panel.collapseRight")}
            aria-pressed={rightOpen}
          >
            <PanelRight size={15} />
          </button>
        )}
      </div>
    </header>
  );
};
