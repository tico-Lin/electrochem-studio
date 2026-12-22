import React from "react";
import { CheckSquare, FileSpreadsheet, Link2, Square, Trash2, UploadCloud } from "lucide-react";
import { useI18n } from "../i18n";
import type { DatasetSummary } from "../types/electrochem";

interface ProjectExplorerProps {
  datasets: DatasetSummary[];
  activeId: string | null;
  selectedIds: string[];
  selectedCycle: number | null;
  isDragging?: boolean;
  onSelectActive: (id: string) => void;
  onToggleMultiSelect: (id: string) => void;
  onRemoveDataset: (id: string) => void;
  onSelectCycle: (cycle: number | null) => void;
  onLoadLinkedFile: (path: string) => void;
  onImportClick: () => void;
}

export const ProjectExplorer: React.FC<ProjectExplorerProps> = ({
  datasets,
  activeId,
  selectedIds,
  selectedCycle,
  isDragging = false,
  onSelectActive,
  onToggleMultiSelect,
  onRemoveDataset,
  onSelectCycle,
  onLoadLinkedFile,
  onImportClick,
}) => {
  const { t } = useI18n();
  const activeDs = datasets.find((d) => d.id === activeId) ?? null;

  return (
    <aside className="ec-panel flex flex-col h-full border-r overflow-hidden">
      <div
        className="px-3 py-2 border-b flex items-center justify-between"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <span className="text-xs font-semibold uppercase tracking-wider">{t("explorer.title")}</span>
        <span className="text-[11px]" style={{ color: "var(--ec-text-muted)" }}>
          {datasets.length}
        </span>
      </div>

      {/* Interactive Dropzone / Quick Import CTA */}
      <button
        type="button"
        onClick={onImportClick}
        className="m-2 p-2.5 rounded-lg border-2 border-dashed text-left transition-all flex items-center gap-2 cursor-pointer"
        style={{
          borderColor: isDragging ? "var(--ec-accent)" : "var(--ec-border)",
          backgroundColor: isDragging ? "var(--ec-surface-elevated)" : "var(--ec-bg)",
          boxShadow: isDragging ? "0 0 0 2px var(--ec-accent)" : undefined,
        }}
      >
        <UploadCloud size={16} style={{ color: "var(--ec-accent)" }} className="shrink-0" />
        <span
          className="text-[11px] leading-snug"
          style={{ color: isDragging ? "var(--ec-text)" : "var(--ec-text-muted)" }}
        >
          {isDragging ? t("drop.overlayTitle") : t("explorer.dropHint")}
        </span>
      </button>

      {/* Dataset tree */}
      <div className="flex-1 overflow-y-auto px-2 pb-2 space-y-1">
        {datasets.length === 0 ? (
          <div className="text-xs text-center py-8" style={{ color: "var(--ec-text-muted)" }}>
            {t("explorer.empty")}
          </div>
        ) : (
          datasets.map((ds) => {
            const isActive = ds.id === activeId;
            const isChecked = selectedIds.includes(ds.id);
            return (
              <div
                key={ds.id}
                onClick={() => onSelectActive(ds.id)}
                className="rounded-md border px-2 py-1.5 cursor-pointer transition-colors"
                style={{
                  borderColor: isActive ? "var(--ec-accent)" : "var(--ec-border)",
                  backgroundColor: isActive ? "var(--ec-surface-elevated)" : "transparent",
                }}
              >
                <div className="flex items-center justify-between gap-1.5">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onToggleMultiSelect(ds.id);
                      }}
                      className="p-0.5 cursor-pointer"
                      style={{ color: isChecked ? "var(--ec-accent)" : "var(--ec-text-muted)" }}
                      title={t("cv.selectedCurves")}
                    >
                      {isChecked ? <CheckSquare size={14} /> : <Square size={14} />}
                    </button>
                    <FileSpreadsheet size={13} style={{ color: "var(--ec-accent)" }} className="shrink-0" />
                    <span className="text-xs font-medium truncate">{ds.name}</span>
                  </div>
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onRemoveDataset(ds.id);
                    }}
                    className="p-0.5 opacity-60 hover:opacity-100 cursor-pointer"
                    title={t("explorer.remove")}
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
                <div
                  className="mt-1 flex items-center justify-between text-[10px] pl-5"
                  style={{ color: "var(--ec-text-muted)" }}
                >
                  <span
                    className="px-1.5 py-0.5 rounded font-mono font-semibold"
                    style={{ backgroundColor: "var(--ec-bg)", color: "var(--ec-accent)" }}
                  >
                    {ds.metadata.technique}
                  </span>
                  <span>
                    {ds.row_count.toLocaleString()} {t("explorer.rows")}
                  </span>
                </div>
              </div>
            );
          })
        )}
      </div>

      {/* Cycle Selector & Linked .mps Files */}
      {activeDs && (
        <div
          className="border-t p-2.5 space-y-2.5 shrink-0"
          style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-surface-elevated)" }}
        >
          {activeDs.cycles.length > 1 && (
            <div>
              <label
                className="block text-[10px] font-semibold uppercase mb-1"
                style={{ color: "var(--ec-text-muted)" }}
              >
                {t("explorer.cycleSelector")}
              </label>
              <select
                className="ec-input w-full"
                value={selectedCycle ?? ""}
                onChange={(e) =>
                  onSelectCycle(e.target.value === "" ? null : Number(e.target.value))
                }
              >
                <option value="">{t("explorer.allCycles")}</option>
                {activeDs.cycles.map((c) => (
                  <option key={c} value={c}>
                    {t("axis.cycle")} #{c}
                  </option>
                ))}
              </select>
            </div>
          )}

          {activeDs.linked_files.length > 0 && (
            <div>
              <div
                className="flex items-center gap-1 text-[10px] font-semibold uppercase mb-1"
                style={{ color: "var(--ec-text-muted)" }}
              >
                <Link2 size={11} />
                {t("explorer.linkedFiles")}
              </div>
              <div className="max-h-24 overflow-y-auto space-y-1">
                {activeDs.linked_files.map((fp) => {
                  const base = fp.split(/[\\/]/).pop() ?? fp;
                  return (
                    <button
                      key={fp}
                      type="button"
                      onClick={() => onLoadLinkedFile(fp)}
                      className="block w-full text-left text-[11px] truncate px-1.5 py-0.5 rounded hover:underline cursor-pointer"
                      style={{ color: "var(--ec-accent)" }}
                    >
                      {base}
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}
    </aside>
  );
};
