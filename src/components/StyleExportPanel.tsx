import React from "react";
import { Camera, Contrast, Download, Palette, Sliders } from "lucide-react";
import { useI18n } from "../i18n";
import { useTheme, type ThemeMode } from "../theme";
import type { DisplayUnitPrefs, WysiwygFormat } from "../types/electrochem";

export interface StyleExportPanelProps {
  displayUnits: DisplayUnitPrefs;
  onChangeDisplayUnits: (u: DisplayUnitPrefs) => void;
  hasActiveDataset: boolean;
  selectedCount: number;
  onOpenThemeStudio: () => void;
  onOpenExport: () => void;
  onOpenWizard: () => void;
  onExportWysiwyg?: (fmt: WysiwygFormat) => Promise<string | null>;
}

/**
 * Quiet Workstation v1.9.0 `Style & Export` right-panel tab.
 * Groups display units, appearance/canvas settings, and quick publication exports in one calm surface.
 */
export const StyleExportPanel: React.FC<StyleExportPanelProps> = React.memo(({
  displayUnits,
  onChangeDisplayUnits,
  hasActiveDataset,
  selectedCount,
  onOpenThemeStudio,
  onOpenExport,
  onOpenWizard,
  onExportWysiwyg,
}) => {
  const { t } = useI18n();
  const { mode, setMode, toggleHybridCanvasInvert } = useTheme();

  return (
    <div data-testid="style-export-panel" className="p-3 space-y-5 text-xs">
      {/* 1. Display Units */}
      <section className="space-y-2">
        <div
          className="text-[10px] font-semibold uppercase tracking-wider"
          style={{ color: "var(--ec-text-muted)" }}
        >
          {t("panel.displayUnits")}
        </div>
        <div className="ec-surface-soft p-3 space-y-2.5">
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("axis.potential")}</span>
            <select
              value={displayUnits.potential_unit}
              onChange={(e) =>
                onChangeDisplayUnits({
                  ...displayUnits,
                  potential_unit: e.target.value as DisplayUnitPrefs["potential_unit"],
                })
              }
              className="ec-input !py-1 !text-[11px] w-28"
            >
              <option value="V">V</option>
              <option value="mV">mV</option>
            </select>
          </label>
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("axis.current")}</span>
            <select
              value={displayUnits.current_unit}
              onChange={(e) =>
                onChangeDisplayUnits({
                  ...displayUnits,
                  current_unit: e.target.value as DisplayUnitPrefs["current_unit"],
                })
              }
              className="ec-input !py-1 !text-[11px] w-28"
            >
              <option value="A">A</option>
              <option value="mA">mA</option>
              <option value="uA">µA</option>
              <option value="nA">nA</option>
              <option value="mA/cm2">mA cm⁻²</option>
              <option value="A/g">A g⁻¹</option>
            </select>
          </label>
          <label className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--ec-text-muted)" }}>{t("axis.time")}</span>
            <select
              value={displayUnits.time_unit}
              onChange={(e) =>
                onChangeDisplayUnits({
                  ...displayUnits,
                  time_unit: e.target.value as DisplayUnitPrefs["time_unit"],
                })
              }
              className="ec-input !py-1 !text-[11px] w-28"
            >
              <option value="s">s</option>
              <option value="min">min</option>
              <option value="h">h</option>
            </select>
          </label>
        </div>
      </section>

      {/* 2. Appearance & Canvas */}
      <section className="space-y-2">
        <div
          className="text-[10px] font-semibold uppercase tracking-wider"
          style={{ color: "var(--ec-text-muted)" }}
        >
          {t("panel.appearance")}
        </div>
        <div className="ec-surface-soft p-3 space-y-2">
          <div className="grid grid-cols-2 gap-1.5">
            {(
              [
                ["pure-black", t("theme.pureBlack")],
                ["pure-white", t("theme.pureWhite")],
                ["hybrid", t("theme.hybrid")],
                ["custom", t("theme.custom")],
              ] as [ThemeMode, string][]
            ).map(([tm, label]) => (
              <button
                key={tm}
                type="button"
                onClick={() => setMode(tm)}
                className={`ec-btn !py-1.5 !text-[11px] justify-center ${
                  mode === tm ? "ec-btn-primary" : ""
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {mode === "hybrid" && (
            <button
              type="button"
              onClick={toggleHybridCanvasInvert}
              className="ec-btn w-full !py-1.5 !text-[11px] justify-center"
            >
              <Contrast size={13} />
              <span>{t("ribbon.invertCanvas")}</span>
            </button>
          )}

          <button
            type="button"
            onClick={onOpenThemeStudio}
            className="ec-btn w-full !py-1.5 !text-[11px] justify-center"
          >
            <Palette size={13} />
            <span>{t("panel.openThemeStudio")}</span>
          </button>
        </div>
      </section>

      {/* 3. Quick Publication & Data Export */}
      <section className="space-y-2">
        <div
          className="text-[10px] font-semibold uppercase tracking-wider"
          style={{ color: "var(--ec-text-muted)" }}
        >
          {t("panel.quickExport")}
        </div>
        <div className="ec-surface-soft p-3 space-y-2.5">
          {onExportWysiwyg && (
            <div className="space-y-1.5">
              <div className="text-[11px] leading-snug" style={{ color: "var(--ec-text-muted)" }}>
                {t("panel.exportWysiwygHint")}
              </div>
              <div className="grid grid-cols-3 gap-1.5">
                <button
                  type="button"
                  disabled={!hasActiveDataset}
                  onClick={() => void onExportWysiwyg("svg")}
                  className="ec-btn !py-1.5 !text-[11px] justify-center"
                >
                  <Camera size={12} />
                  SVG
                </button>
                <button
                  type="button"
                  disabled={!hasActiveDataset}
                  onClick={() => void onExportWysiwyg("png600")}
                  className="ec-btn !py-1.5 !text-[11px] justify-center"
                >
                  PNG
                </button>
                <button
                  type="button"
                  disabled={!hasActiveDataset}
                  onClick={() => void onExportWysiwyg("pdf")}
                  className="ec-btn !py-1.5 !text-[11px] justify-center"
                >
                  PDF
                </button>
              </div>
            </div>
          )}

          <button
            type="button"
            disabled={!hasActiveDataset}
            onClick={onOpenExport}
            className="ec-btn ec-btn-primary w-full !py-1.5 !text-[11px] justify-center"
          >
            <Download size={13} />
            <span>
              {t("ribbon.export")}
              {selectedCount > 1 ? ` (${selectedCount})` : ""}
            </span>
          </button>

          <button
            type="button"
            onClick={onOpenWizard}
            className="ec-btn ec-btn-ghost w-full !py-1.5 !text-[11px] justify-center"
          >
            <Sliders size={13} />
            <span>{t("ribbon.wizard")}</span>
          </button>
        </div>
      </section>
    </div>
  );
});
