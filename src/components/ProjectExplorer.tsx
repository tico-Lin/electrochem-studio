import React, { useState } from "react";
import {
  CheckSquare,
  ChevronDown,
  ChevronRight,
  FileSpreadsheet,
  GitBranch,
  Link2,
  Square,
  Trash2,
  UploadCloud,
} from "lucide-react";
import { useI18n } from "../i18n";
import type { DatasetSummary, ExperimentChain } from "../types/electrochem";

interface ProjectExplorerProps {
  datasets: DatasetSummary[];
  chains?: ExperimentChain[];
  activeChainId?: string | null;
  activeId: string | null;
  selectedIds: string[];
  activeCycleByDataset: Record<string, number | "all">;
  isDragging?: boolean;
  onSelectActive: (id: string) => void;
  onSelectChain?: (chainId: string) => void;
  onToggleMultiSelect: (id: string) => void;
  onRemoveDataset: (id: string) => void;
  onSelectDatasetCycle: (datasetId: string, cycle: number | "all") => void;
  onLoadLinkedFile: (path: string) => void;
  onImportClick: () => void;
}

export const ProjectExplorer: React.FC<ProjectExplorerProps> = React.memo(({
  datasets,
  chains = [],
  activeChainId = null,
  activeId,
  selectedIds,
  activeCycleByDataset,
  isDragging = false,
  onSelectActive,
  onSelectChain,
  onToggleMultiSelect,
  onRemoveDataset,
  onSelectDatasetCycle,
  onLoadLinkedFile,
  onImportClick,
}) => {
  const { t } = useI18n();
  const [expandedChains, setExpandedChains] = useState<Record<string, boolean>>({});
  const activeDs = datasets.find((d) => d.id === activeId) ?? null;

  const chainedDatasetIds = new Set<string>();
  for (const ch of chains) {
    for (const n of ch.nodes) {
      if (n.dataset_id) chainedDatasetIds.add(n.dataset_id);
    }
  }
  const standaloneDatasets = datasets.filter((d) => !chainedDatasetIds.has(d.id));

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

      {/* Dataset tree with collapsible .mps Experiment Chains & independent per-dataset cycle selectors */}
      <div className="flex-1 overflow-y-auto px-2 pb-2 space-y-1.5">
        {chains.map((chain) => {
          const isOpen = expandedChains[chain.id] !== false;
          const isChainActive = activeChainId === chain.id;
          return (
            <div
              key={chain.id}
              data-testid={`chain-tree-${chain.id}`}
              className="rounded-md border overflow-hidden"
              style={{
                borderColor: isChainActive ? "var(--ec-accent)" : "var(--ec-border)",
                backgroundColor: isChainActive ? "var(--ec-surface-elevated)" : "transparent",
              }}
            >
              <div
                onClick={() => onSelectChain?.(chain.id)}
                className="px-2 py-1.5 flex items-center gap-1.5 cursor-pointer"
              >
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    setExpandedChains((prev) => ({ ...prev, [chain.id]: !isOpen }));
                  }}
                  className="p-0.5 cursor-pointer shrink-0"
                >
                  {isOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                </button>
                <GitBranch size={13} style={{ color: "var(--ec-accent)" }} className="shrink-0" />
                <span className="text-xs font-semibold truncate flex-1">{chain.name}</span>
                <span
                  className="text-[9px] font-mono px-1 rounded"
                  style={{ backgroundColor: "var(--ec-bg)", color: "var(--ec-accent)" }}
                >
                  {chain.nodes.length}
                </span>
              </div>
              {isOpen && (
                <div className="pl-5 pr-1.5 pb-1.5 space-y-1">
                  {chain.nodes.map((node) => {
                    const ds = node.dataset_id
                      ? datasets.find((d) => d.id === node.dataset_id)
                      : null;
                    const isNodeActive = Boolean(ds && ds.id === activeId && !activeChainId);
                    return (
                      <div
                        key={`${chain.id}-${node.technique_index}`}
                        onClick={() => {
                          if (ds) onSelectActive(ds.id);
                        }}
                        className="rounded border px-2 py-1 text-[11px] flex items-center justify-between gap-1 cursor-pointer"
                        style={{
                          borderColor: isNodeActive ? "var(--ec-accent)" : "var(--ec-border)",
                          backgroundColor: isNodeActive ? "var(--ec-surface-elevated)" : "var(--ec-bg)",
                          opacity: ds ? 1 : 0.6,
                        }}
                      >
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span
                            className="font-mono text-[9px] font-bold"
                            style={{ color: "var(--ec-accent)" }}
                          >
                            {node.technique_index}
                          </span>
                          <span className="truncate font-medium">
                            {ds?.name ?? node.file_name ?? node.raw_name}
                          </span>
                        </div>
                        <span className="text-[9px] font-mono shrink-0" style={{ color: "var(--ec-text-muted)" }}>
                          {node.technique}
                        </span>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })}

        {datasets.length === 0 && chains.length === 0 ? (
          <div className="text-xs text-center py-8" style={{ color: "var(--ec-text-muted)" }}>
            {t("explorer.empty")}
          </div>
        ) : (
          standaloneDatasets.map((ds) => {
            const isActive = ds.id === activeId && !activeChainId;
            const isChecked = selectedIds.includes(ds.id);
            const dsCycle = activeCycleByDataset[ds.id] ?? "all";
            const lastCycle = ds.cycles.length > 0 ? ds.cycles[ds.cycles.length - 1] : null;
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
                  className="mt-1 flex items-center justify-between text-[10px] pl-5 gap-1"
                  style={{ color: "var(--ec-text-muted)" }}
                >
                  <span
                    className="px-1.5 py-0.5 rounded font-mono font-semibold shrink-0"
                    style={{ backgroundColor: "var(--ec-bg)", color: "var(--ec-accent)" }}
                  >
                    {ds.metadata.technique}
                  </span>
                  <span className="truncate">
                    {ds.row_count.toLocaleString()} {t("explorer.rows")}
                  </span>
                </div>

                {/* Per-dataset independent cycle picker (defaults to last/stable cycle for CV!) */}
                {ds.cycles.length > 1 && (
                  <div
                    className="mt-1.5 pl-5 flex items-center justify-between gap-1.5"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <span className="text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
                      {t("axis.cycle")}:
                    </span>
                    <select
                      aria-label={`${ds.name} ${t("explorer.cycleSelector")}`}
                      data-testid={`dataset-cycle-select-${ds.id}`}
                      value={dsCycle === "all" ? "all" : String(dsCycle)}
                      onChange={(e) =>
                        onSelectDatasetCycle(
                          ds.id,
                          e.target.value === "all" ? "all" : Number(e.target.value)
                        )
                      }
                      className="ec-input !py-0.5 !px-1.5 !text-[10px] max-w-[130px]"
                    >
                      <option value="all">{t("explorer.allCycles")}</option>
                      {ds.cycles.map((c) => (
                        <option key={c} value={String(c)}>
                          #{c}
                          {c === lastCycle ? ` (${t("cv.cycleAutoStable")})` : ""}
                        </option>
                      ))}
                    </select>
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      {/* Linked .mps Files for Active Dataset */}
      {activeDs && activeDs.linked_files.length > 0 && (
        <div
          className="border-t p-2.5 space-y-1.5 shrink-0"
          style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-surface-elevated)" }}
        >
          <div
            className="flex items-center gap-1 text-[10px] font-semibold uppercase"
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
    </aside>
  );
});
