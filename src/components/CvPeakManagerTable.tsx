import React, { useMemo, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { useI18n } from "../i18n";
import type { CvPeak, DisplayUnitPrefs, PhysicalMetadata } from "../types/electrochem";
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

interface CvPeakManagerTableProps {
  peaks: CvPeak[];
  datasetNamesById?: Record<string, string>;
  displayUnits?: DisplayUnitPrefs;
  metadata?: PhysicalMetadata | null;
  availableGroups: string[];
  hoveredPeakIdx: number | null;
  selectedPeakIdx: number | null;
  onHoverPeak: (idx: number | null) => void;
  onSelectPeak: (idx: number | null) => void;
  onChangePeakGroup: (idx: number, newGroup: string) => void;
  onCreateGroup: (newGroup: string, assignToIdx?: number) => void;
  onDeletePeak: (idx: number) => void;
  onClearPeaks: () => void;
}

export const CvPeakManagerTable: React.FC<CvPeakManagerTableProps> = ({
  peaks,
  datasetNamesById = {},
  displayUnits = DEFAULT_DISPLAY_UNITS,
  metadata = null,
  availableGroups,
  hoveredPeakIdx,
  selectedPeakIdx,
  onHoverPeak,
  onSelectPeak,
  onChangePeakGroup,
  onCreateGroup,
  onDeletePeak,
  onClearPeaks,
}) => {
  const { t } = useI18n();
  const [creatingForIdx, setCreatingForIdx] = useState<number | null>(null);
  const [newGroupDraft, setNewGroupDraft] = useState("");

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

  const commitNewGroup = (idx: number) => {
    const cleaned = newGroupDraft.trim().toUpperCase().slice(0, 12);
    if (cleaned) {
      onCreateGroup(cleaned, idx);
    }
    setCreatingForIdx(null);
    setNewGroupDraft("");
  };

  return (
    <div
      data-testid="cv-peak-manager-table"
      className="ec-panel-elevated border-t flex flex-col shrink-0"
      style={{ borderColor: "var(--ec-border)", maxHeight: 196 }}
    >
      {/* Header Strip */}
      <div
        className="px-3 py-1.5 border-b flex items-center justify-between gap-2 text-[11px] shrink-0"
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
        {peaks.length > 0 && (
          <button
            type="button"
            onClick={onClearPeaks}
            className="ec-btn !px-2 !py-0.5 !text-[10px] shrink-0"
          >
            <Trash2 size={11} />
            {t("cv.clearPeaks")}
          </button>
        )}
      </div>

      {/* Table Body */}
      {peaks.length === 0 ? (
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
                <th className="text-left px-2.5 py-1 font-sans font-semibold">
                  {t("cv.colDataset")}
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
              {peaks.map((p, idx) => {
                const isHovered = hoveredPeakIdx === idx;
                const isSelected = selectedPeakIdx === idx;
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
                    <td className="px-2.5 py-1 max-w-[160px] truncate font-sans" title={dsLabel}>
                      <span>{dsLabel}</span>
                      <span
                        className="ml-1 text-[10px] font-mono"
                        style={{ color: "var(--ec-text-muted)" }}
                      >
                        ({(p.scan_rate_v_s * 1e3).toFixed(0)} mV/s)
                      </span>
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
