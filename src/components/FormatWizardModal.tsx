import React, { useState } from "react";
import { X } from "lucide-react";
import { useI18n } from "../i18n";
import { backend, pickFilesNative } from "../api/bridge";
import type { CustomImportProfile, TextPreview } from "../types/electrochem";

interface FormatWizardModalProps {
  open: boolean;
  onClose: () => void;
  onImportWithProfile: (path: string, profile: CustomImportProfile) => Promise<void>;
}

export const FormatWizardModal: React.FC<FormatWizardModalProps> = ({
  open,
  onClose,
  onImportWithProfile,
}) => {
  const { t } = useI18n();
  const [filePath, setFilePath] = useState("");
  const [preview, setPreview] = useState<TextPreview | null>(null);
  const [delimiter, setDelimiter] = useState(",");
  const [decimal, setDecimal] = useState(".");
  const [encoding, setEncoding] = useState("utf-8");
  const [skipLines, setSkipLines] = useState(0);
  const [hdf5Path, setHdf5Path] = useState("");
  const [colMap, setColMap] = useState<Record<string, string>>({
    time_s: "0",
    e_we_v: "1",
    current_a: "2",
  });
  const [yamlOut, setYamlOut] = useState("");

  if (!open) return null;

  const pickFile = async () => {
    const files = await pickFilesNative();
    if (!files.length) return;
    const fp = files[0];
    setFilePath(fp);
    try {
      const pv = await backend.inspectTextPreview(fp);
      setPreview(pv);
      setDelimiter(pv.detected_delimiter);
      setDecimal(pv.detected_decimal);
      setEncoding(pv.detected_encoding);
      setSkipLines(pv.suggested_skip_lines);
    } catch {
      setPreview(null);
    }
  };

  const buildProfile = (): CustomImportProfile => ({
    profile_name: "Custom Profile",
    delimiter,
    decimal_separator: decimal,
    encoding,
    skip_lines: skipLines,
    has_header: true,
    hdf5_group_path: hdf5Path.trim() ? hdf5Path.trim() : null,
    column_mapping: colMap,
    unit_scales: {},
    technique_override: null,
    active_mass_g: null,
    electrode_area_cm2: null,
    scan_rate_v_s: null,
  });

  const exportProfileYaml = () => {
    const p = buildProfile();
    const lines = [
      `profile_name: "${p.profile_name}"`,
      `delimiter: "${p.delimiter ?? ","}"`,
      `decimal_separator: "${p.decimal_separator ?? "."}"`,
      `encoding: "${p.encoding ?? "utf-8"}"`,
      `skip_lines: ${p.skip_lines ?? 0}`,
      `has_header: true`,
      ...(p.hdf5_group_path ? [`hdf5_group_path: "${p.hdf5_group_path}"`] : []),
      "column_mapping:",
      ...Object.entries(p.column_mapping).map(([k, v]) => `  ${k}: "${v}"`),
    ];
    setYamlOut(lines.join("\n"));
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
      <div
        className="ec-panel w-full max-w-2xl rounded-xl border shadow-2xl overflow-hidden"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div
          className="flex items-center justify-between px-4 py-3 border-b"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <h2 className="text-sm font-bold">{t("wizard.title")}</h2>
          <button type="button" onClick={onClose} className="ec-btn !p-1">
            <X size={15} />
          </button>
        </div>

        <div className="p-4 space-y-3 text-xs max-h-[75vh] overflow-y-auto">
          <div className="flex gap-2">
            <input
              type="text"
              value={filePath}
              onChange={(e) => setFilePath(e.target.value)}
              placeholder="/path/to/custom_file.csv or .h5"
              className="ec-input flex-1 font-mono"
            />
            <button type="button" onClick={pickFile} className="ec-btn">
              {t("wizard.browse")}
            </button>
          </div>

          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
            <label>
              <span className="block text-[10px] mb-1" style={{ color: "var(--ec-text-muted)" }}>
                {t("wizard.delimiter")}
              </span>
              <select
                value={delimiter}
                onChange={(e) => setDelimiter(e.target.value)}
                className="ec-input w-full"
              >
                <option value=",">Comma (,)</option>
                <option value="\t">Tab (\t)</option>
                <option value=";">Semicolon (;)</option>
                <option value="whitespace">{t("wizard.delimWhitespace")}</option>
              </select>
            </label>
            <label>
              <span className="block text-[10px] mb-1" style={{ color: "var(--ec-text-muted)" }}>
                {t("wizard.decimal")}
              </span>
              <select
                value={decimal}
                onChange={(e) => setDecimal(e.target.value)}
                className="ec-input w-full"
              >
                <option value=".">Dot (.)</option>
                <option value=",">European Comma (,)</option>
              </select>
            </label>
            <label>
              <span className="block text-[10px] mb-1" style={{ color: "var(--ec-text-muted)" }}>
                {t("wizard.encoding")}
              </span>
              <select
                value={encoding}
                onChange={(e) => setEncoding(e.target.value)}
                className="ec-input w-full"
              >
                <option value="utf-8">UTF-8</option>
                <option value="windows-1252">Latin-1 / CP1252</option>
                <option value="shift-jis">Shift-JIS</option>
                <option value="gbk">GBK</option>
              </select>
            </label>
            <label>
              <span className="block text-[10px] mb-1" style={{ color: "var(--ec-text-muted)" }}>
                {t("wizard.skipLines")}
              </span>
              <input
                type="number"
                min={0}
                value={skipLines}
                onChange={(e) => setSkipLines(Number(e.target.value) || 0)}
                className="ec-input w-full"
              />
            </label>
          </div>

          <label className="block">
            <span className="block text-[10px] mb-1" style={{ color: "var(--ec-text-muted)" }}>
              {t("wizard.hdf5Path")}
            </span>
            <input
              type="text"
              value={hdf5Path}
              onChange={(e) => setHdf5Path(e.target.value)}
              placeholder="/raw or /Data or Raw_Data/Traces"
              className="ec-input w-full font-mono"
            />
          </label>

          <div className="grid grid-cols-3 gap-2">
            {(["time_s", "e_we_v", "current_a", "freq_hz", "z_re_ohm", "z_im_ohm"] as const).map(
              (canon) => (
                <label key={canon}>
                  <span className="block text-[10px] font-mono mb-0.5">{canon}</span>
                  <input
                    type="text"
                    value={colMap[canon] ?? ""}
                    onChange={(e) => {
                      const next = { ...colMap };
                      if (e.target.value.trim()) next[canon] = e.target.value;
                      else delete next[canon];
                      setColMap(next);
                    }}
                    placeholder="col name or idx"
                    className="ec-input w-full font-mono"
                  />
                </label>
              )
            )}
          </div>

          {preview && preview.headers.length > 0 && (
            <div className="ec-panel-elevated rounded border p-2 overflow-x-auto">
              <div className="text-[10px] mb-1" style={{ color: "var(--ec-text-muted)" }}>
                Detected Columns: {preview.headers.join(" | ")}
              </div>
            </div>
          )}

          {yamlOut && (
            <pre
              className="p-2 rounded border font-mono text-[11px] overflow-x-auto"
              style={{ backgroundColor: "var(--ec-bg)", borderColor: "var(--ec-border)" }}
            >
              {yamlOut}
            </pre>
          )}

          <div className="flex justify-end gap-2 pt-2">
            <button type="button" onClick={exportProfileYaml} className="ec-btn">
              {t("wizard.saveYaml")}
            </button>
            <button
              type="button"
              disabled={!filePath.trim()}
              onClick={async () => {
                await onImportWithProfile(filePath.trim(), buildProfile());
                onClose();
              }}
              className="ec-btn ec-btn-primary disabled:opacity-40"
            >
              {t("wizard.applyImport")}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
