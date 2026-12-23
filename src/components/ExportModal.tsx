import React, { useState } from "react";
import { Camera, Download, FolderOpen, Layers, X } from "lucide-react";
import { useI18n } from "../i18n";
import { pickFolderNative, pickSavePathNative } from "../api/bridge";
import type {
  BatchExportReport,
  ExportFormat,
  PublicationPreset,
  WysiwygFormat,
} from "../types/electrochem";

export type ExportModalMode = "single" | "batch" | "wysiwyg";

interface ExportModalProps {
  open: boolean;
  datasetName: string;
  selectedDatasetIds?: string[];
  initialMode?: ExportModalMode;
  onClose: () => void;
  onExport: (format: ExportFormat, targetPath: string, preset: PublicationPreset) => Promise<void>;
  onBatchExport?: (
    datasetIds: string[],
    format: ExportFormat,
    outputDir: string,
    preset: PublicationPreset
  ) => Promise<BatchExportReport>;
  onWysiwygExport?: (format: WysiwygFormat) => Promise<string | null>;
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
  selectedDatasetIds = [],
  initialMode = "single",
  onClose,
  onExport,
  onBatchExport,
  onWysiwygExport,
}) => {
  const { t } = useI18n();
  const [mode, setMode] = useState<ExportModalMode>(initialMode);
  const [selectedFormat, setSelectedFormat] = useState<ExportFormat>("Hdf5Fair");
  const [selectedExt, setSelectedExt] = useState("h5");
  const [preset, setPreset] = useState<PublicationPreset>("OriginClassic");
  const [batchDir, setBatchDir] = useState<string>("");
  const [batchReport, setBatchReport] = useState<BatchExportReport | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  if (!open) return null;

  const handleRunSingle = async () => {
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

  const handlePickBatchFolder = async () => {
    const dir = await pickFolderNative();
    if (dir) setBatchDir(dir);
  };

  const handleRunBatch = async () => {
    if (!onBatchExport) return;
    if (selectedDatasetIds.length === 0) {
      setStatus(t("export.batchNoSelection"));
      return;
    }
    let outDir = batchDir.trim();
    if (!outDir) {
      const picked = await pickFolderNative();
      if (!picked) return;
      outDir = picked;
      setBatchDir(picked);
    }
    setBusy(true);
    setStatus(null);
    setBatchReport(null);
    try {
      const report = await onBatchExport(selectedDatasetIds, selectedFormat, outDir, preset);
      setBatchReport(report);
      setStatus(
        `${t("export.batchSummary")}: ${t("export.batchSucceeded")} ${report.succeeded}/${report.total}` +
          (report.failed > 0 ? ` · ${t("export.batchFailed")} ${report.failed}` : "")
      );
    } catch (err) {
      setStatus(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleRunWysiwyg = async (fmt: WysiwygFormat) => {
    if (!onWysiwygExport) return;
    setBusy(true);
    setStatus(null);
    try {
      const outPath = await onWysiwygExport(fmt);
      if (outPath) {
        setStatus(`${t("export.success")}: ${outPath}`);
      }
    } catch (err) {
      const msg = String(err);
      setStatus(msg.includes("NO_ACTIVE_CHART") ? t("export.wysiwygNoChart") : msg);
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

        {/* 3-Mode Switcher: Single File | Parallel Batch | WYSIWYG Active View */}
        <div
          role="tablist"
          className="grid grid-cols-3 gap-1 p-2 border-b text-xs"
          style={{
            borderColor: "var(--ec-border)",
            backgroundColor: "var(--ec-surface-elevated)",
          }}
        >
          <button
            type="button"
            role="tab"
            data-testid="export-tab-single"
            aria-selected={mode === "single"}
            onClick={() => {
              setMode("single");
              setStatus(null);
            }}
            className={`ec-btn justify-center !py-1.5 ${mode === "single" ? "ec-btn-primary" : ""}`}
          >
            <Download size={13} />
            <span>{t("export.modeSingle")}</span>
          </button>
          <button
            type="button"
            role="tab"
            data-testid="export-tab-batch"
            aria-selected={mode === "batch"}
            onClick={() => {
              setMode("batch");
              setStatus(null);
            }}
            className={`ec-btn justify-center !py-1.5 ${mode === "batch" ? "ec-btn-primary" : ""}`}
          >
            <Layers size={13} />
            <span>
              {t("export.modeBatch")} ({selectedDatasetIds.length})
            </span>
          </button>
          <button
            type="button"
            role="tab"
            data-testid="export-tab-wysiwyg"
            aria-selected={mode === "wysiwyg"}
            onClick={() => {
              setMode("wysiwyg");
              setStatus(null);
            }}
            className={`ec-btn justify-center !py-1.5 ${mode === "wysiwyg" ? "ec-btn-primary" : ""}`}
          >
            <Camera size={13} />
            <span>{t("export.modeWysiwyg")}</span>
          </button>
        </div>

        <div className="p-4 space-y-4 text-xs max-h-[72vh] overflow-y-auto">
          {mode === "wysiwyg" ? (
            <div className="space-y-3" data-testid="export-wysiwyg-panel">
              <div className="font-semibold text-sm">{t("export.wysiwygTitle")}</div>
              <p className="text-[11px] leading-relaxed" style={{ color: "var(--ec-text-muted)" }}>
                {t("export.wysiwygDesc")}
              </p>
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 pt-1">
                <button
                  type="button"
                  data-testid="wysiwyg-export-svg"
                  disabled={busy}
                  onClick={() => void handleRunWysiwyg("svg")}
                  className="ec-btn ec-btn-primary justify-center !py-2.5"
                >
                  <Camera size={14} />
                  {t("export.wysiwygSvg")}
                </button>
                <button
                  type="button"
                  data-testid="wysiwyg-export-png600"
                  disabled={busy}
                  onClick={() => void handleRunWysiwyg("png600")}
                  className="ec-btn ec-btn-primary justify-center !py-2.5"
                >
                  <Camera size={14} />
                  {t("export.wysiwygPng600")}
                </button>
                <button
                  type="button"
                  data-testid="wysiwyg-export-pdf"
                  disabled={busy}
                  onClick={() => void handleRunWysiwyg("pdf")}
                  className="ec-btn ec-btn-primary justify-center !py-2.5"
                >
                  <Camera size={14} />
                  {t("export.wysiwygPdf")}
                </button>
              </div>
            </div>
          ) : (
            <>
              {mode === "batch" && (
                <div
                  data-testid="export-batch-panel"
                  className="ec-panel-elevated rounded-lg border p-3 space-y-2"
                  style={{ borderColor: "var(--ec-border)" }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-semibold">
                      {t("export.batchSelectedCount")}: {selectedDatasetIds.length}
                    </span>
                    <button
                      type="button"
                      onClick={() => void handlePickBatchFolder()}
                      className="ec-btn !py-1 !text-[11px]"
                    >
                      <FolderOpen size={13} />
                      {t("export.batchPickFolder")}
                    </button>
                  </div>
                  <input
                    type="text"
                    value={batchDir}
                    onChange={(e) => setBatchDir(e.target.value)}
                    placeholder={t("export.batchPickFolder")}
                    className="ec-input w-full !text-[11px] font-mono"
                  />
                </div>
              )}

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

              <div
                className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t"
                style={{ borderColor: "var(--ec-border)" }}
              >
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
                  data-testid={mode === "batch" ? "export-run-batch-btn" : "export-run-single-btn"}
                  disabled={busy || (mode === "batch" && selectedDatasetIds.length === 0)}
                  onClick={() =>
                    void (mode === "batch" ? handleRunBatch() : handleRunSingle())
                  }
                  className="ec-btn ec-btn-primary disabled:opacity-40"
                >
                  <Download size={14} />
                  {busy
                    ? t("common.loading")
                    : mode === "batch"
                    ? t("export.batchRun")
                    : t("export.run")}
                </button>
              </div>
            </>
          )}

          {status && (
            <div
              data-testid="export-status-message"
              className="text-[11px] font-mono break-all"
              style={{ color: "var(--ec-accent)" }}
            >
              {status}
            </div>
          )}

          {batchReport && batchReport.failures.length > 0 && (
            <div
              data-testid="batch-export-failures"
              className="rounded border p-2 space-y-1 text-[11px]"
              style={{ borderColor: "#EF4444", backgroundColor: "rgba(239, 68, 68, 0.08)" }}
            >
              <div className="font-semibold text-red-400">
                {t("export.batchFailures")} ({batchReport.failures.length})
              </div>
              {batchReport.failures.map((f) => (
                <div key={f.dataset_id} className="font-mono text-[10px]">
                  {f.dataset_name}: {f.error}
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
