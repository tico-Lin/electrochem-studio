import React, { useState } from "react";
import { X } from "lucide-react";
import { useI18n } from "../i18n";
import { useTheme, type ThemeTokens } from "../theme";

interface ThemeStudioModalProps {
  open: boolean;
  onClose: () => void;
}

export const ThemeStudioModal: React.FC<ThemeStudioModalProps> = ({ open, onClose }) => {
  const { t } = useI18n();
  const { customTokens, setCustomTokens, setMode, exportCustomPresetJson, importCustomPresetJson } =
    useTheme();
  const [jsonText, setJsonText] = useState("");
  const [status, setStatus] = useState<string | null>(null);

  if (!open) return null;

  const updateColor = (key: keyof Omit<ThemeTokens, "palette">, val: string) => {
    setMode("custom");
    setCustomTokens({ ...customTokens, [key]: val });
  };

  const updatePaletteColor = (idx: number, val: string) => {
    const next = [...customTokens.palette];
    next[idx] = val;
    setMode("custom");
    setCustomTokens({ ...customTokens, palette: next });
  };

  const fields: { key: keyof Omit<ThemeTokens, "palette">; label: string }[] = [
    { key: "bg", label: t("theme.bg") },
    { key: "surface", label: t("theme.surface") },
    { key: "accent", label: t("theme.accent") },
    { key: "text", label: t("theme.text") },
    { key: "plotBg", label: t("theme.plotBg") },
    { key: "plotGrid", label: t("theme.grid") },
  ];

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
      <div
        className="ec-panel w-full max-w-lg rounded-xl border shadow-2xl overflow-hidden"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div
          className="flex items-center justify-between px-4 py-3 border-b"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <h2 className="text-sm font-bold">{t("theme.studioTitle")}</h2>
          <button type="button" onClick={onClose} className="ec-btn !p-1">
            <X size={15} />
          </button>
        </div>

        <div className="p-4 space-y-4 text-xs max-h-[75vh] overflow-y-auto">
          <div className="grid grid-cols-2 gap-3">
            {fields.map(({ key, label }) => (
              <label key={key} className="flex items-center justify-between gap-2">
                <span>{label}</span>
                <input
                  type="color"
                  value={customTokens[key]}
                  onChange={(e) => updateColor(key, e.target.value)}
                  className="h-7 w-12 rounded cursor-pointer border-0 bg-transparent"
                />
              </label>
            ))}
          </div>

          <div>
            <div className="text-[11px] font-semibold mb-1.5" style={{ color: "var(--ec-text-muted)" }}>
              {t("theme.curvePalette")}
            </div>
            <div className="flex items-center gap-2">
              {customTokens.palette.map((hex, idx) => (
                <input
                  key={idx}
                  type="color"
                  value={hex}
                  onChange={(e) => updatePaletteColor(idx, e.target.value)}
                  className="h-8 w-10 rounded cursor-pointer border-0 bg-transparent"
                />
              ))}
            </div>
          </div>

          <div className="space-y-2 pt-2 border-t" style={{ borderColor: "var(--ec-border)" }}>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => {
                  setJsonText(exportCustomPresetJson());
                  setStatus("JSON preset generated below.");
                }}
                className="ec-btn"
              >
                {t("theme.savePreset")}
              </button>
              <button
                type="button"
                onClick={() => {
                  const ok = importCustomPresetJson(jsonText);
                  setStatus(ok ? "Custom preset applied!" : "Invalid preset JSON.");
                }}
                className="ec-btn ec-btn-primary"
              >
                {t("theme.loadPreset")}
              </button>
            </div>
            <textarea
              rows={5}
              value={jsonText}
              onChange={(e) => setJsonText(e.target.value)}
              placeholder='{"mode":"custom","tokens":{...}}'
              className="ec-input w-full font-mono text-[11px]"
            />
            {status && (
              <div className="text-[11px]" style={{ color: "var(--ec-accent)" }}>
                {status}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
