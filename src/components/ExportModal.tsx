import React, { useState } from "react";
import { Download, X } from "lucide-react";
import { useI18n } from "../i18n";
import { pickSavePathNative } from "../api/bridge";
import type { ExportFormat, PublicationPreset } from "../types/electrochem";

interface ExportModalProps {
  open: boolean;
  datasetName: string;
  onClose: () => void;
  onExport: (format: ExportFormat, targetPath: string, preset: PublicationPreset) => Promise<void>;
}

const FORMAT_GROUPS: {
  groupKey: "export.groupTabular" | "export.groupScientific" | "export.groupPublication";
  items: { format: ExportFormat; label: string; ext: string }[];
}[] = [
  {
    groupKey: "export.groupTabular",
    items: [
      { format: "Csv", label: "CSV (.csv)", ext: "csv" },
      { format: "Tsv", label: "TSV (.tsv)", ext: "tsv" },
      { format: "Txt", label: "Tabular TXT (.txt)", ext: "txt" },
      { format: "OriginTsv", label: "OriginPro 3-Row (.tsv)", ext: "tsv" },
      { format: "OriginXlsx", label: "OriginPro 3-Row (.xlsx)", ext: "xlsx" },
      { format: "OriginOpjuScript", label: "OriginPro .opju Script (.py)", ext: "py" },
      { format: "BioLogicMpt", label: "BioLogic EC-Lab (.mpt)", ext: "mpt" },
      { format: "ZViewZ", label: "ZView / ZSimpWin (.z)", ext: "z" },
      { format: "ExcelXlsx", label: "Excel Multi-Sheet (.xlsx)", ext: "xlsx" },
    ],
  },
  {
    groupKey: "export.groupScientific",
    items: [
      { format: "Hdf5Fair", label: "FAIR Flat HDF5 (.h5)", ext: "h5" },
      { format: "Parquet", label: "Apache Parquet (.parquet)", ext: "parquet" },
      { format: "NetCdf4", label: "NetCDF4 (.nc)", ext: "nc" },
      { format: "MatlabV5", label: "MATLAB v5 (.mat)", ext: "mat" },
      { format: "MatlabV73", label: "MATLAB v7.3 HDF5 (.mat)", ext: "mat" },
    ],
  },
  {
    groupKey: "export.groupPublication",
    items: [
      { format: "Svg", label: "Vector SVG (.svg)", ext: "svg" },
      { format: "Pdf", label: "Vector PDF (.pdf)", ext: "pdf" },
      { format: "Eps", label: "Vector EPS (.eps)", ext: "eps" },
      { format: "Png600", label: "600 DPI PNG (.png)", ext: "png" },
      { format: "Tiff600", label: "600 DPI TIFF (.tiff)", ext: "tiff" },
      { format: "HtmlReport", label: "Interactive HTML Report (.html)", ext: "html" },
      { format: "FairJson", label: "FAIR Manifest (.json)", ext: "json" },
      { format: "FairYaml", label: "FAIR Manifest (.yaml)", ext: "yaml" },
    ],
  },
];

export const ExportModal: React.FC<ExportModalProps> = ({
  open,
  datasetName,
  onClose,
  onExport,
}) => {
  const { t } = useI18n();
  const [selectedFormat, setSelectedFormat] = useState<ExportFormat>("Hdf5Fair");
  const [selectedExt, setSelectedExt] = useState("h5");
  const [preset, setPreset] = useState<PublicationPreset>("OriginClassic");
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  if (!open) return null;

  const handleRun = async () => {
    const stem = datasetName.replace(/\.[^.]+$/, "");
    const targetPath = await pickSavePathNative(`${stem}.${selectedExt}`, selectedExt);
    if (!targetPath) return;
    setBusy(true);
    setStatus(null);
    try {
      await onExport(selectedFormat, targetPath, preset);
      setStatus(`${t("export.success")}: ${targetPath}`);
    } catch (err) {
      setStatus(String(err));
    } finally {
      setBusy(false);
    }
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
          <h2 className="text-sm font-bold">{t("export.title")}</h2>
          <button type="button" onClick={onClose} className="ec-btn !p-1">
            <X size={15} />
          </button>
        </div>

        <div className="p-4 space-y-4 text-xs max-h-[75vh] overflow-y-auto">
          {FORMAT_GROUPS.map((grp) => (
            <div key={grp.groupKey} className="space-y-1.5">
              <div
                className="text-[10px] font-semibold uppercase tracking-wider"
                style={{ color: "var(--ec-text-muted)" }}
              >
                {t(grp.groupKey)}
              </div>
              <div className="grid grid-cols-2 sm:grid-cols-3 gap-1.5">
                {grp.items.map((it) => (
                  <button
                    key={it.format}
                    type="button"
                    onClick={() => {
                      setSelectedFormat(it.format);
                      setSelectedExt(it.ext);
                    }}
                    className={`ec-btn justify-start !py-1.5 ${
                      selectedFormat === it.format ? "ec-btn-primary" : ""
                    }`}
                  >
                    {it.label}
                  </button>
                ))}
              </div>
            </div>
          ))}

          <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t" style={{ borderColor: "var(--ec-border)" }}>
            <label className="flex items-center gap-2">
              <span style={{ color: "var(--ec-text-muted)" }}>{t("export.preset")}:</span>
              <select
                value={preset}
                onChange={(e) => setPreset(e.target.value as PublicationPreset)}
                className="ec-input"
              >
                <option value="OriginClassic">{t("export.presetOrigin")}</option>
                <option value="NatureScience">{t("export.presetNature")}</option>
                <option value="Acs">{t("export.presetAcs")}</option>
              </select>
            </label>

            <button
              type="button"
              disabled={busy}
              onClick={handleRun}
              className="ec-btn ec-btn-primary"
            >
              <Download size={14} />
              {busy ? t("common.loading") : t("export.run")}
            </button>
          </div>

          {status && (
            <div className="text-[11px] font-mono" style={{ color: "var(--ec-accent)" }}>
              {status}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
