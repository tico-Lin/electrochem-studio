import React, { useMemo, useState } from "react";
import {
  AlertCircle,
  ArrowRightLeft,
  CheckCircle2,
  Edit3,
  Layers,
  List,
  Plus,
  Trash2,
} from "lucide-react";
import { useI18n } from "../i18n";
import type {
  CvPeak,
  DatasetSummary,
  DisplayUnitPrefs,
  PhysicalMetadata,
} from "../types/electrochem";
import {
  DEFAULT_DISPLAY_UNITS,
  convertSiValueToDisplay,
  getColumnUnitSymbol,
} from "../utils/units";
import { HelpTooltip } from "./HelpTooltip";

const GROUP_PALETTE = [
  "#EF4444",
  "#2563EB",
  "#10B981",
  "#F59E0B",
  "#8B5CF6",
  "#EC4899",
  "#06B6D4",
];

export function getPeakGroupColor(group: string): string {
  if (group === "A") return "#EF4444";
  if (group === "B") return "#2563EB";
  if (group === "C") return "#10B981";
  let hash = 0;
  for (let i = 0; i < group.length; i++) {
    hash = (hash * 31 + group.charCodeAt(i)) >>> 0;
  }
  return GROUP_PALETTE[hash % GROUP_PALETTE.length];
}

interface MissingEntry {
  curveId: string;
  scanRateMvS: number;
  polarity: "Anodic" | "Cathodic";
}

interface GroupCompleteness {
  expectedCount: number;
  coveredCount: number;
  missing: MissingEntry[];
  dominantPolarity: "Anodic" | "Cathodic" | null;
}

function computeGroupCompleteness(
  groupPeaks: CvPeak[],
  cvDatasets: DatasetSummary[]
): GroupCompleteness {
  const uniqueIds = new Map<string, number>();
  for (const ds of cvDatasets) {
    if (ds.metadata.technique === "CV") {
      uniqueIds.set(ds.id, Math.round((ds.metadata.scan_rate_v_s ?? 0) * 1e3));
    }
  }
  if (uniqueIds.size === 0) {
    return { expectedCount: 0, coveredCount: 0, missing: [], dominantPolarity: null };
  }

  let anodic = 0;
  let cathodic = 0;
  for (const p of groupPeaks) {
    if (p.polarity === "Anodic") anodic++;
    else cathodic++;
  }
  const dominantPolarity: "Anodic" | "Cathodic" | null =
    anodic === 0 && cathodic === 0
      ? null
      : anodic >= cathodic
      ? "Anodic"
      : "Cathodic";

  const targetPolarity = dominantPolarity ?? "Anodic";
  const covered = new Set<string>();
  for (const p of groupPeaks) {
    if (dominantPolarity === null || p.polarity === dominantPolarity) {
      covered.add(p.curve_id);
    }
  }

  const missing: MissingEntry[] = [];
  for (const [curveId, srMv] of uniqueIds.entries()) {
    if (!covered.has(curveId)) {
      missing.push({ curveId, scanRateMvS: srMv, polarity: targetPolarity });
    }
  }
  missing.sort((a, b) => a.scanRateMvS - b.scanRateMvS);

  return {
    expectedCount: uniqueIds.size,
    coveredCount: uniqueIds.size - missing.length,
    missing,
    dominantPolarity,
  };
}

interface CvPeakManagerTableProps {
  peaks: CvPeak[];
  cvDatasets?: DatasetSummary[];
  datasetNamesById?: Record<string, string>;
  displayUnits?: DisplayUnitPrefs;
  metadata?: PhysicalMetadata | null;
  availableGroups: string[];
  hoveredPeakIdx: number | null;
  selectedPeakIdx: number | null;
  onHoverPeak: (idx: number | null) => void;
  onSelectPeak: (idx: number | null) => void;
  onHighlightCurve?: (curveId: string | null) => void;
  onChangePeakGroup: (idx: number, newGroup: string) => void;
  onCreateGroup: (newGroup: string, assignToIdx?: number) => void;
  onRenameGroup?: (oldName: string, newName: string) => void;
  onClearGroup?: (groupName: string) => void;
  onBatchMovePeaks?: (indices: number[], targetGroup: string) => void;
  onBatchDeletePeaks?: (indices: number[]) => void;
  onDeletePeak: (idx: number) => void;
  onClearPeaks: () => void;
}

export const CvPeakManagerTable: React.FC<CvPeakManagerTableProps> = ({
  peaks,
  cvDatasets = [],
  datasetNamesById = {},
  displayUnits = DEFAULT_DISPLAY_UNITS,
  metadata = null,
  availableGroups,
  hoveredPeakIdx,
  selectedPeakIdx,
  onHoverPeak,
  onSelectPeak,
  onHighlightCurve,
  onChangePeakGroup,
  onCreateGroup,
  onRenameGroup,
  onClearGroup,
  onBatchMovePeaks,
  onBatchDeletePeaks,
  onDeletePeak,
  onClearPeaks,
}) => {
  const { t } = useI18n();
  const [viewMode, setViewMode] = useState<"grouped" | "flat">("grouped");
  const [activeGroupTab, setActiveGroupTab] = useState<string>("A");
  const [creatingForIdx, setCreatingForIdx] = useState<number | null>(null);
  const [creatingTabGroup, setCreatingTabGroup] = useState(false);
  const [newGroupDraft, setNewGroupDraft] = useState("");
  const [renamingGroup, setRenamingGroup] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [checkedIndices, setCheckedIndices] = useState<number[]>([]);
  const [batchTargetGroup, setBatchTargetGroup] = useState<string>("A");

  const currentUnitSym = getColumnUnitSymbol("current_a", displayUnits);
  const potentialUnitSym = getColumnUnitSymbol("e_we_v", displayUnits);
  const currentDecimals = displayUnits.current_unit === "A" ? 5 : 3;
  const potentialDecimals = displayUnits.potential_unit === "mV" ? 1 : 4;

  const allGroups = useMemo(() => {
    const s = new Set<string>(["A", "B", "C", ...availableGroups]);
    for (const p of peaks) {
      if (p.group) s.add(p.group);
    }
    return Array.from(s);
  }, [availableGroups, peaks]);

  const resolvedGroupTab = allGroups.includes(activeGroupTab)
    ? activeGroupTab
    : allGroups[0] ?? "A";

  const indexedPeaks = useMemo(
    () => peaks.map((p, idx) => ({ p, idx })),
    [peaks]
  );

  const visibleRows = useMemo(
    () =>
      viewMode === "grouped"
        ? indexedPeaks.filter(({ p }) => p.group === resolvedGroupTab)
        : indexedPeaks,
    [viewMode, indexedPeaks, resolvedGroupTab]
  );

  const validChecked = useMemo(
    () => checkedIndices.filter((i) => i >= 0 && i < peaks.length),
    [checkedIndices, peaks.length]
  );

  const toggleCheck = (idx: number) => {
    setCheckedIndices((prev) =>
      prev.includes(idx) ? prev.filter((x) => x !== idx) : [...prev, idx]
    );
  };

  const toggleCheckAllVisible = () => {
    const vis = visibleRows.map((r) => r.idx);
    const allSelected = vis.length > 0 && vis.every((i) => validChecked.includes(i));
    if (allSelected) {
      setCheckedIndices((prev) => prev.filter((i) => !vis.includes(i)));
    } else {
      setCheckedIndices((prev) => Array.from(new Set([...prev, ...vis])));
    }
  };

  const commitNewGroup = (idx?: number) => {
    const cleaned = newGroupDraft.trim().toUpperCase().slice(0, 12);
    if (cleaned) {
      onCreateGroup(cleaned, idx);
      setActiveGroupTab(cleaned);
    }
    setCreatingForIdx(null);
    setCreatingTabGroup(false);
    setNewGroupDraft("");
  };

  const commitRenameGroup = () => {
    if (renamingGroup) {
      const cleaned = renameDraft.trim().toUpperCase().slice(0, 12);
      if (cleaned && cleaned !== renamingGroup) {
        onRenameGroup?.(renamingGroup, cleaned);
        setActiveGroupTab(cleaned);
      }
    }
    setRenamingGroup(null);
    setRenameDraft("");
  };

  const activeGroupPeaks = useMemo(
    () => peaks.filter((p) => p.group === resolvedGroupTab),
    [peaks, resolvedGroupTab]
  );

  const completeness = useMemo(
    () => computeGroupCompleteness(activeGroupPeaks, cvDatasets),
    [activeGroupPeaks, cvDatasets]
  );

  const groupColor = getPeakGroupColor(resolvedGroupTab);

  return (
    <div
      data-testid="cv-peak-manager-table"
      className="ec-panel-elevated border-t flex flex-col shrink-0"
      style={{ borderColor: "var(--ec-border)", maxHeight: 248 }}
    >
      {/* Header Strip */}
      <div
        className="px-3 py-1.5 border-b flex flex-wrap items-center justify-between gap-2 text-[11px] shrink-0"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <div className="flex items-center gap-1.5 min-w-0">
          <span className="font-semibold truncate">
            {t("cv.peakTableTitle")} ({peaks.length})
          </span>
          <HelpTooltip
            title={t("help.cv.peaks.title")}
            definition={t("help.cv.peaks.def")}
            physics={t("help.cv.peaks.phys")}
            interpret={t("help.cv.peaks.interp")}
          />
          <span
            className="hidden xl:inline text-[10px] truncate"
            style={{ color: "var(--ec-text-muted)" }}
          >
            · {t("cv.groupChangeAutoRecompute")}
          </span>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {/* Grouped Cards vs Flat Table View Toggle */}
          <div className="flex items-center rounded border overflow-hidden" style={{ borderColor: "var(--ec-border)" }}>
            <button
              type="button"
              data-testid="cv-peak-view-toggle"
              onClick={() => setViewMode(viewMode === "grouped" ? "flat" : "grouped")}
              className="ec-btn !border-0 !rounded-none !px-2 !py-0.5 !text-[10px]"
              title={viewMode === "grouped" ? t("cv.flatView") : t("cv.groupedView")}
            >
              {viewMode === "grouped" ? <Layers size={11} /> : <List size={11} />}
              <span>{viewMode === "grouped" ? t("cv.groupedView") : t("cv.flatView")}</span>
            </button>
          </div>

          {peaks.length > 0 && (
            <button
              type="button"
              onClick={() => {
                setCheckedIndices([]);
                onClearPeaks();
              }}
              className="ec-btn !px-2 !py-0.5 !text-[10px] shrink-0"
            >
              <Trash2 size={11} />
              {t("cv.clearPeaks")}
            </button>
          )}
        </div>
      </div>

      {/* Grouped Cards Tabs + Completeness Badge */}
      {viewMode === "grouped" && (
        <div
          data-testid="cv-peak-grouped-view"
          className="px-2.5 py-1.5 border-b space-y-1.5 shrink-0"
          style={{ borderColor: "var(--ec-border)" }}
        >
          <div className="flex flex-wrap items-center gap-1">
            {allGroups.map((g) => {
              const cnt = peaks.filter((p) => p.group === g).length;
              const c = getPeakGroupColor(g);
              const isActive = g === resolvedGroupTab;
              return (
                <button
                  key={g}
                  type="button"
                  data-testid={`cv-group-tab-${g}`}
                  onClick={() => {
                    setActiveGroupTab(g);
                    setBatchTargetGroup(g);
                  }}
                  className="ec-btn !px-2 !py-0.5 !text-[10px] font-bold"
                  style={{
                    borderColor: isActive ? c : "var(--ec-border)",
                    color: isActive ? c : "var(--ec-text-muted)",
                    backgroundColor: isActive ? `${c}1A` : undefined,
                  }}
                >
                  <span>
                    {t("cv.peakGroup")} {g}
                  </span>
                  <span className="font-mono opacity-80">({cnt})</span>
                </button>
              );
            })}

            {creatingTabGroup ? (
              <div className="flex items-center gap-1">
                <input
                  type="text"
                  autoFocus
                  value={newGroupDraft}
                  onChange={(e) => setNewGroupDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") commitNewGroup();
                    if (e.key === "Escape") {
                      setCreatingTabGroup(false);
                      setNewGroupDraft("");
                    }
                  }}
                  placeholder={t("cv.newGroupPlaceholder")}
                  className="ec-input !py-0.5 !px-1.5 !text-[10px] w-20"
                />
                <button
                  type="button"
                  onClick={() => commitNewGroup()}
                  className="ec-btn ec-btn-primary !px-1.5 !py-0.5 !text-[10px]"
                >
                  <Plus size={10} />
                </button>
              </div>
            ) : (
              <button
                type="button"
                data-testid="cv-add-group-btn"
                onClick={() => setCreatingTabGroup(true)}
                className="ec-btn !px-1.5 !py-0.5 !text-[10px]"
              >
                <Plus size={10} />
                {t("cv.newGroup")}
              </button>
            )}

            <div className="ml-auto flex items-center gap-1">
              {renamingGroup === resolvedGroupTab ? (
                <div className="flex items-center gap-1">
                  <input
                    type="text"
                    autoFocus
                    data-testid="cv-rename-group-input"
                    value={renameDraft}
                    onChange={(e) => setRenameDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") commitRenameGroup();
                      if (e.key === "Escape") {
                        setRenamingGroup(null);
                        setRenameDraft("");
                      }
                    }}
                    className="ec-input !py-0.5 !px-1.5 !text-[10px] w-20"
                  />
                  <button
                    type="button"
                    data-testid="cv-rename-group-confirm"
                    onClick={commitRenameGroup}
                    className="ec-btn ec-btn-primary !px-1.5 !py-0.5 !text-[10px]"
                  >
                    OK
                  </button>
                </div>
              ) : (
                onRenameGroup && (
                  <button
                    type="button"
                    data-testid="cv-rename-group-btn"
                    onClick={() => {
                      setRenamingGroup(resolvedGroupTab);
                      setRenameDraft(resolvedGroupTab);
                    }}
                    className="ec-btn !px-1.5 !py-0.5 !text-[10px]"
                    title={t("cv.renameGroup")}
                  >
                    <Edit3 size={10} />
                    <span>{t("cv.renameGroup")}</span>
                  </button>
                )
              )}

              {onClearGroup && activeGroupPeaks.length > 0 && (
                <button
                  type="button"
                  data-testid="cv-clear-group-btn"
                  onClick={() => {
                    setCheckedIndices([]);
                    onClearGroup(resolvedGroupTab);
                  }}
                  className="ec-btn !px-1.5 !py-0.5 !text-[10px]"
                  title={t("cv.clearGroup")}
                >
                  <Trash2 size={10} />
                  <span>{t("cv.clearGroup")}</span>
                </button>
              )}
            </div>
          </div>

          {/* Group Completeness Badge + Clickable Missing Scan-Rate Chips */}
          {completeness.expectedCount > 0 && (
            <div
              data-testid={`cv-group-completeness-${resolvedGroupTab}`}
              className="flex flex-wrap items-center gap-1.5 text-[10px]"
            >
              <span
                className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded font-semibold"
                style={{
                  backgroundColor:
                    completeness.missing.length === 0
                      ? "rgba(16, 185, 129, 0.14)"
                      : "rgba(245, 158, 11, 0.14)",
                  color: completeness.missing.length === 0 ? "#10B981" : "#F59E0B",
                }}
              >
                {completeness.missing.length === 0 ? (
                  <CheckCircle2 size={10} />
                ) : (
                  <AlertCircle size={10} />
                )}
                <span>
                  {t("cv.completenessBadge")}: {completeness.coveredCount}/{completeness.expectedCount}
                </span>
              </span>

              {completeness.missing.map((m) => (
                <button
                  key={`${m.curveId}-${m.polarity}`}
                  type="button"
                  data-testid={`cv-missing-chip-${m.curveId}`}
                  onMouseEnter={() => onHighlightCurve?.(m.curveId)}
                  onMouseLeave={() => onHighlightCurve?.(null)}
                  onClick={() => onHighlightCurve?.(m.curveId)}
                  className="px-1.5 py-0.5 rounded border text-[10px] font-mono cursor-pointer hover:opacity-90"
                  style={{
                    borderColor: groupColor,
                    color: groupColor,
                  }}
                >
                  {t("cv.missingPeak")}: {m.scanRateMvS} mV/s{" "}
                  {m.polarity === "Anodic" ? t("cv.anodic") : t("cv.cathodic")}
                </button>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Batch Action Bar (appears when 1+ rows are checked) */}
      {validChecked.length > 0 && (onBatchMovePeaks || onBatchDeletePeaks) && (
        <div
          data-testid="cv-batch-action-bar"
          className="px-3 py-1 border-b flex flex-wrap items-center gap-2 text-[10px] shrink-0"
          style={{
            borderColor: "var(--ec-border)",
            backgroundColor: "rgba(59, 130, 246, 0.12)",
          }}
        >
          <span className="font-semibold">
            {validChecked.length} {t("cv.selectedCount")}
          </span>
          {onBatchMovePeaks && (
            <div className="flex items-center gap-1">
              <select
                aria-label={t("cv.batchMove")}
                value={batchTargetGroup}
                onChange={(e) => setBatchTargetGroup(e.target.value)}
                className="ec-input !py-0.5 !px-1.5 !text-[10px]"
              >
                {allGroups.map((g) => (
                  <option key={g} value={g}>
                    {t("cv.peakGroup")} {g}
                  </option>
                ))}
              </select>
              <button
                type="button"
                data-testid="cv-batch-move-btn"
                onClick={() => {
                  onBatchMovePeaks(validChecked, batchTargetGroup);
                  setCheckedIndices([]);
                }}
                className="ec-btn ec-btn-primary !py-0.5 !px-2 !text-[10px]"
              >
                <ArrowRightLeft size={10} />
                {t("cv.batchMove")}
              </button>
            </div>
          )}
          {onBatchDeletePeaks && (
            <button
              type="button"
              data-testid="cv-batch-delete-btn"
              onClick={() => {
                onBatchDeletePeaks(validChecked);
                setCheckedIndices([]);
              }}
              className="ec-btn !py-0.5 !px-2 !text-[10px] text-red-400"
            >
              <Trash2 size={10} />
              {t("cv.batchDelete")}
            </button>
          )}
        </div>
      )}

      {/* Table Body */}
      {visibleRows.length === 0 ? (
        <div
          className="px-3 py-3 text-[11px] text-center"
          style={{ color: "var(--ec-text-muted)" }}
        >
          {t("cv.noPeaksHint")}
        </div>
      ) : (
        <div className="overflow-auto flex-1">
          <table className="w-full text-[11px] font-mono border-collapse">
            <thead
              className="sticky top-0 z-10"
              style={{
                backgroundColor: "var(--ec-surface-elevated)",
                color: "var(--ec-text-muted)",
              }}
            >
              <tr className="border-b" style={{ borderColor: "var(--ec-border)" }}>
                <th className="w-7 px-2 py-1 text-center">
                  <input
                    type="checkbox"
                    aria-label={t("cv.selectAll")}
                    checked={
                      visibleRows.length > 0 &&
                      visibleRows.every((r) => validChecked.includes(r.idx))
                    }
                    onChange={toggleCheckAllVisible}
                  />
                </th>
                <th className="text-left px-2 py-1 font-sans font-semibold">
                  {t("cv.colDataset")}
                </th>
                <th className="text-center px-1.5 py-1 font-sans font-semibold">
                  {t("cv.colCycle")}
                </th>
                <th className="text-left px-2 py-1 font-sans font-semibold">
                  {t("cv.colPolarity")}
                </th>
                <th className="text-right px-2 py-1 font-sans font-semibold">
                  Ep ({potentialUnitSym})
                </th>
                <th className="text-right px-2 py-1 font-sans font-semibold">
                  {t("cv.colIpRaw")} ({currentUnitSym})
                </th>
                <th className="text-right px-2 py-1 font-sans font-semibold">
                  {t("cv.colIpNet")} ({currentUnitSym})
                </th>
                <th className="text-left px-2 py-1 font-sans font-semibold">
                  {t("cv.colGroup")}
                </th>
                <th className="text-center px-2 py-1 font-sans font-semibold">
                  {t("cv.colActions")}
                </th>
              </tr>
            </thead>
            <tbody>
              {visibleRows.map(({ p, idx }) => {
                const isHovered = hoveredPeakIdx === idx;
                const isSelected = selectedPeakIdx === idx;
                const isChecked = validChecked.includes(idx);
                const grpColor = getPeakGroupColor(p.group);
                const dsLabel = datasetNamesById[p.curve_id] ?? p.curve_id;
                const epDisp = convertSiValueToDisplay("e_we_v", p.potential_v, displayUnits, metadata);
                const ipRawDisp = convertSiValueToDisplay(
                  "current_a",
                  p.raw_current_a,
                  displayUnits,
                  metadata
                );
                const ipNetDisp = convertSiValueToDisplay(
                  "current_a",
                  p.corrected_current_a,
                  displayUnits,
                  metadata
                );

                return (
                  <tr
                    key={`${p.curve_id}-${p.polarity}-${p.potential_v.toFixed(4)}-${idx}`}
                    data-testid={`cv-peak-row-${idx}`}
                    onMouseEnter={() => onHoverPeak(idx)}
                    onMouseLeave={() => onHoverPeak(null)}
                    onClick={() => onSelectPeak(isSelected ? null : idx)}
                    className="border-b cursor-pointer transition-colors"
                    style={{
                      borderColor: "var(--ec-border)",
                      backgroundColor: isSelected
                        ? "rgba(59, 130, 246, 0.16)"
                        : isHovered
                        ? "rgba(59, 130, 246, 0.08)"
                        : "transparent",
                    }}
                  >
                    <td
                      className="px-2 py-1 text-center"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <input
                        type="checkbox"
                        data-testid={`cv-peak-check-${idx}`}
                        checked={isChecked}
                        onChange={() => toggleCheck(idx)}
                        aria-label={`Select peak #${idx + 1}`}
                      />
                    </td>
                    <td className="px-2 py-1 max-w-[150px] truncate font-sans" title={dsLabel}>
                      <span>{dsLabel}</span>
                      <span
                        className="ml-1 text-[10px] font-mono"
                        style={{ color: "var(--ec-text-muted)" }}
                      >
                        ({(p.scan_rate_v_s * 1e3).toFixed(0)} mV/s)
                      </span>
                    </td>
                    <td
                      className="px-1.5 py-1 text-center text-[10px]"
                      data-testid={`cv-peak-cycle-${idx}`}
                      style={{ color: "var(--ec-text-muted)" }}
                    >
                      {p.cycle_number != null ? `C${p.cycle_number}` : "—"}
                    </td>
                    <td className="px-2 py-1">
                      <span
                        className="inline-block px-1.5 py-0.5 rounded text-[10px] font-sans font-semibold"
                        style={{
                          backgroundColor:
                            p.polarity === "Anodic"
                              ? "rgba(239, 68, 68, 0.14)"
                              : "rgba(37, 99, 235, 0.14)",
                          color: p.polarity === "Anodic" ? "#EF4444" : "#3B82F6",
                        }}
                      >
                        {p.polarity === "Anodic" ? t("cv.anodic") : t("cv.cathodic")}
                      </span>
                    </td>
                    <td className="px-2 py-1 text-right">{epDisp.toFixed(potentialDecimals)}</td>
                    <td className="px-2 py-1 text-right" data-testid={`cv-peak-raw-${idx}`}>
                      {ipRawDisp.toFixed(currentDecimals)}
                    </td>
                    <td
                      className="px-2 py-1 text-right font-semibold"
                      data-testid={`cv-peak-net-${idx}`}
                      style={{ color: "var(--ec-accent)" }}
                    >
                      {ipNetDisp.toFixed(currentDecimals)}
                    </td>
                    <td
                      className="px-2 py-1"
                      onClick={(e) => e.stopPropagation()}
                    >
                      {creatingForIdx === idx ? (
                        <div className="flex items-center gap-1">
                          <input
                            type="text"
                            autoFocus
                            value={newGroupDraft}
                            onChange={(e) => setNewGroupDraft(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === "Enter") commitNewGroup(idx);
                              if (e.key === "Escape") {
                                setCreatingForIdx(null);
                                setNewGroupDraft("");
                              }
                            }}
                            placeholder={t("cv.newGroupPlaceholder")}
                            className="ec-input !py-0.5 !px-1.5 !text-[10px] w-20"
                          />
                          <button
                            type="button"
                            onClick={() => commitNewGroup(idx)}
                            className="ec-btn ec-btn-primary !px-1.5 !py-0.5 !text-[10px]"
                            aria-label={t("cv.newGroup")}
                          >
                            <Plus size={10} />
                          </button>
                        </div>
                      ) : (
                        <select
                          aria-label={`${t("cv.colGroup")} #${idx + 1}`}
                          value={p.group}
                          onChange={(e) => {
                            if (e.target.value === "__NEW__") {
                              setCreatingForIdx(idx);
                              setNewGroupDraft("");
                            } else {
                              onChangePeakGroup(idx, e.target.value);
                            }
                          }}
                          className="ec-input !py-0.5 !px-1.5 !text-[10px] font-bold"
                          style={{ borderColor: grpColor, color: grpColor }}
                        >
                          {allGroups.map((g) => (
                            <option key={g} value={g}>
                              {t("cv.peakGroup")} {g}
                            </option>
                          ))}
                          <option value="__NEW__">{t("cv.newGroup")}</option>
                        </select>
                      )}
                    </td>
                    <td
                      className="px-2 py-1 text-center"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <button
                        type="button"
                        aria-label={`${t("cv.deletePeak")} #${idx + 1}`}
                        onClick={() => onDeletePeak(idx)}
                        className="p-1 opacity-70 hover:opacity-100 hover:text-red-500 cursor-pointer"
                        title={t("cv.deletePeak")}
                      >
                        <Trash2 size={12} />
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
};
