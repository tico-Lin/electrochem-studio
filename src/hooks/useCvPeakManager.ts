import { useCallback, useMemo, useRef, useState } from "react";
import { backend, isTauriRuntime } from "../api/bridge";
import type {
  AnalysisResultsBundle,
  CvKineticsParamsInput,
  CvPeakSearchInput,
} from "../components/AnalysisWorkbench";
import type { PeakGroupId } from "../components/ScientificChart";
import type { CvPeak, DatasetSummary } from "../types/electrochem";

function hasAnyGroupWithTwoPeaks(peaks: CvPeak[]): boolean {
  const counts = new Map<string, number>();
  for (const p of peaks) {
    counts.set(p.group, (counts.get(p.group) ?? 0) + 1);
  }
  for (const c of counts.values()) {
    if (c >= 2) return true;
  }
  return false;
}

export interface UseCvPeakManagerOptions {
  datasets?: DatasetSummary[];
  activeDataset: DatasetSummary | null;
  activeId: string | null;
  cvTargetIds: string[];
  cvCycleMap: Record<string, number>;
  activeCycleVal: number | "all";
  peaks: CvPeak[];
  runSafe: (fn: () => Promise<void>) => Promise<void>;
  updateResultsForIds: (
    ids: string[],
    updater: (prev: AnalysisResultsBundle) => AnalysisResultsBundle
  ) => void;
  setActiveSubTab: (subTab: string) => void;
  onBatchSetCycles?: (next: Record<string, number | "all">) => void;
}

export function useCvPeakManager({
  datasets = [],
  activeDataset,
  activeId,
  cvTargetIds,
  cvCycleMap,
  activeCycleVal,
  peaks,
  runSafe,
  updateResultsForIds,
  setActiveSubTab,
  onBatchSetCycles,
}: UseCvPeakManagerOptions) {
  const [peakGroup, setPeakGroup] = useState<PeakGroupId>("A");
  const [customPeakGroups, setCustomPeakGroups] = useState<string[]>(["A", "B", "C"]);
  const [highlightedCurveId, setHighlightedCurveId] = useState<string | null>(null);

  const lastCvKineticsParamsRef = useRef<CvKineticsParamsInput>({
    n_electrons: 1,
    temperature_k: 298.15,
    electrode_area_cm2: 1.0,
    concentration_mol_cm3: 1e-6,
    use_baseline_corrected: true,
  });

  // Always force a single target cycle (defaulting to the last/most stable cycle) for all peak operations
  const lockedCvCycleMap = useMemo(() => {
    const map: Record<string, number> = { ...cvCycleMap };
    for (const id of cvTargetIds) {
      if (typeof map[id] === "number") continue;
      const ds = datasets.find((d) => d.id === id);
      if (ds && ds.cycles.length > 0) {
        map[id] = ds.cycles[ds.cycles.length - 1];
      }
    }
    return map;
  }, [cvCycleMap, cvTargetIds, datasets]);

  const activeCycleParam = useMemo(() => {
    if (typeof activeCycleVal === "number") return activeCycleVal;
    if (activeDataset && activeDataset.cycles.length > 0) {
      return activeDataset.cycles[activeDataset.cycles.length - 1];
    }
    return null;
  }, [activeCycleVal, activeDataset]);

  const availablePeakGroups = useMemo(() => {
    const set = new Set<string>(customPeakGroups);
    for (const p of peaks) {
      if (p.group) set.add(p.group);
    }
    return Array.from(set);
  }, [customPeakGroups, peaks]);

  const syncKineticsAfterPeakEdit = useCallback(
    (nextPeaks: CvPeak[], ids: string[]) => {
      if (!isTauriRuntime()) return;
      if (!hasAnyGroupWithTwoPeaks(nextPeaks)) {
        updateResultsForIds(ids, (r) => ({ ...r, kinetics: null }));
        return;
      }
      const p = lastCvKineticsParamsRef.current;
      backend
        .cvRunKinetics(nextPeaks, {
          n_electrons: p.n_electrons,
          temperature_k: activeDataset?.metadata.temperature_k ?? p.temperature_k,
          electrode_area_cm2: activeDataset?.metadata.electrode_area_cm2 ?? p.electrode_area_cm2,
          concentration_mol_cm3: p.concentration_mol_cm3,
          diffusion_coeff_cm2_s: null,
          use_baseline_corrected: p.use_baseline_corrected,
        })
        .then((kinetics) => updateResultsForIds(ids, (r) => ({ ...r, kinetics })))
        .catch(() => {});
    },
    [activeDataset, updateResultsForIds]
  );

  const handleChangePeakRowGroup = useCallback(
    (idx: number, newGroup: string) => {
      const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
      const nextPeaks = peaks.map((p, i) => (i === idx ? { ...p, group: newGroup } : p));
      updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
      syncKineticsAfterPeakEdit(nextPeaks, ids);
    },
    [cvTargetIds, activeId, peaks, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleCreatePeakGroup = useCallback(
    (newGroup: string, assignToIdx?: number) => {
      const trimmed = newGroup.trim();
      if (!trimmed) return;
      setCustomPeakGroups((prev) => (prev.includes(trimmed) ? prev : [...prev, trimmed]));
      setPeakGroup(trimmed);
      if (assignToIdx !== undefined) handleChangePeakRowGroup(assignToIdx, trimmed);
    },
    [handleChangePeakRowGroup]
  );

  const handleRenamePeakGroup = useCallback(
    (oldName: string, newName: string) => {
      const trimmed = newName.trim().toUpperCase().slice(0, 12);
      if (!trimmed || trimmed === oldName) return;
      const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
      setCustomPeakGroups((prev) => {
        const replaced = prev.map((g) => (g === oldName ? trimmed : g));
        return Array.from(new Set(replaced.includes(trimmed) ? replaced : [...replaced, trimmed]));
      });
      if (peakGroup === oldName) setPeakGroup(trimmed);
      const nextPeaks = peaks.map((p) => (p.group === oldName ? { ...p, group: trimmed } : p));
      updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
      syncKineticsAfterPeakEdit(nextPeaks, ids);
    },
    [cvTargetIds, activeId, peakGroup, peaks, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleClearPeakGroup = useCallback(
    (groupName: string) => {
      const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
      const nextPeaks = peaks.filter((p) => p.group !== groupName);
      updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
      syncKineticsAfterPeakEdit(nextPeaks, ids);
    },
    [cvTargetIds, activeId, peaks, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleBatchMovePeaks = useCallback(
    (indices: number[], targetGroup: string) => {
      const trimmed = targetGroup.trim();
      if (!trimmed || indices.length === 0) return;
      const idxSet = new Set(indices);
      const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
      setCustomPeakGroups((prev) => (prev.includes(trimmed) ? prev : [...prev, trimmed]));
      const nextPeaks = peaks.map((p, i) => (idxSet.has(i) ? { ...p, group: trimmed } : p));
      updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
      syncKineticsAfterPeakEdit(nextPeaks, ids);
    },
    [cvTargetIds, activeId, peaks, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleBatchDeletePeaks = useCallback(
    (indices: number[]) => {
      if (indices.length === 0) return;
      const idxSet = new Set(indices);
      const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
      const nextPeaks = peaks.filter((_, i) => !idxSet.has(i));
      updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
      syncKineticsAfterPeakEdit(nextPeaks, ids);
    },
    [cvTargetIds, activeId, peaks, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleDeletePeak = useCallback(
    (idx: number) => {
      const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
      const nextPeaks = peaks.filter((_, i) => i !== idx);
      updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
      syncKineticsAfterPeakEdit(nextPeaks, ids);
    },
    [cvTargetIds, activeId, peaks, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleClearPeaks = useCallback(() => {
    const ids = cvTargetIds.length ? cvTargetIds : activeId ? [activeId] : [];
    updateResultsForIds(ids, (r) => ({ ...r, peaks: [], kinetics: null }));
  }, [cvTargetIds, activeId, updateResultsForIds]);

  const handleLockAllCvCycle = useCallback(
    (mode: "last" | number) => {
      if (!onBatchSetCycles) return;
      const updates: Record<string, number | "all"> = {};
      const targets = cvTargetIds.length
        ? cvTargetIds
        : datasets.filter((d) => d.metadata.technique === "CV").map((d) => d.id);
      for (const id of targets) {
        const ds = datasets.find((d) => d.id === id);
        if (!ds || ds.cycles.length === 0) continue;
        if (mode === "last") {
          updates[id] = ds.cycles[ds.cycles.length - 1];
        } else {
          // Clamp requested cycle to closest available valid cycle
          if (ds.cycles.includes(mode)) {
            updates[id] = mode;
          } else {
            const clamped = ds.cycles.reduce((best, c) =>
              Math.abs(c - mode) < Math.abs(best - mode) ? c : best
            );
            updates[id] = clamped;
          }
        }
      }
      if (Object.keys(updates).length > 0) {
        onBatchSetCycles(updates);
      }
    },
    [cvTargetIds, datasets, onBatchSetCycles]
  );

  const handlePickPoint = useCallback(
    (xv: number, yv: number, grp: PeakGroupId) => {
      if (!activeDataset) return;
      const ids = cvTargetIds.length ? cvTargetIds : [activeDataset.id];
      void runSafe(async () => {
        const p = await backend.cvPickPoint(activeDataset.id, xv, yv, grp, activeCycleParam);
        if (p) {
          const nextPeaks = [...peaks, p];
          updateResultsForIds(ids, (r) => ({ ...r, peaks: nextPeaks }));
          syncKineticsAfterPeakEdit(nextPeaks, ids);
        }
      });
    },
    [activeDataset, cvTargetIds, activeCycleParam, peaks, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handlePickLine = useCallback(
    (x1: number, y1: number, x2: number, y2: number, grp: PeakGroupId) => {
      if (cvTargetIds.length === 0) return;
      void runSafe(async () => {
        const ps = await backend.cvPickLine(cvTargetIds, x1, y1, x2, y2, grp, lockedCvCycleMap);
        const nextPeaks = [...peaks, ...ps];
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: nextPeaks }));
        syncKineticsAfterPeakEdit(nextPeaks, cvTargetIds);
      });
    },
    [cvTargetIds, lockedCvCycleMap, peaks, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handlePickBox = useCallback(
    (xmin: number, xmax: number, ymin: number, ymax: number, grp: PeakGroupId) => {
      if (cvTargetIds.length === 0) return;
      void runSafe(async () => {
        const ps = await backend.cvPickBox(cvTargetIds, xmin, xmax, ymin, ymax, grp, lockedCvCycleMap);
        const nextPeaks = [...peaks, ...ps];
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: nextPeaks }));
        syncKineticsAfterPeakEdit(nextPeaks, cvTargetIds);
      });
    },
    [cvTargetIds, lockedCvCycleMap, peaks, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleCvAutoPeaks = useCallback(
    (searchOpts?: CvPeakSearchInput) => {
      void runSafe(async () => {
        const auto = await backend.cvAutoPeaks(
          cvTargetIds,
          null,
          0.08,
          lockedCvCycleMap,
          searchOpts
            ? {
                e_min_v: searchOpts.eMinV,
                e_max_v: searchOpts.eMaxV,
                min_peak_distance_mv: searchOpts.minPeakDistanceMv,
              }
            : undefined
        );
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: auto }));
        setActiveSubTab("raw");
        syncKineticsAfterPeakEdit(auto, cvTargetIds);
      });
    },
    [cvTargetIds, lockedCvCycleMap, runSafe, updateResultsForIds, setActiveSubTab, syncKineticsAfterPeakEdit]
  );

  return {
    peakGroup,
    setPeakGroup,
    customPeakGroups,
    setCustomPeakGroups,
    availablePeakGroups,
    highlightedCurveId,
    setHighlightedCurveId,
    lastCvKineticsParamsRef,
    handleChangePeakRowGroup,
    handleCreatePeakGroup,
    handleRenamePeakGroup,
    handleClearPeakGroup,
    handleBatchMovePeaks,
    handleBatchDeletePeaks,
    handleDeletePeak,
    handleClearPeaks,
    handleLockAllCvCycle,
    handlePickPoint,
    handlePickLine,
    handlePickBox,
    handleCvAutoPeaks,
  };
}
