import { useCallback, useMemo, useRef, useState } from "react";
import { backend, isTauriRuntime } from "../api/bridge";
import type {
  AnalysisResultsBundle,
  CvKineticsParamsInput,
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
}

export function useCvPeakManager({
  activeDataset,
  activeId,
  cvTargetIds,
  cvCycleMap,
  activeCycleVal,
  peaks,
  runSafe,
  updateResultsForIds,
  setActiveSubTab,
}: UseCvPeakManagerOptions) {
  const [peakGroup, setPeakGroup] = useState<PeakGroupId>("A");
  const [customPeakGroups, setCustomPeakGroups] = useState<string[]>(["A", "B", "C"]);

  const lastCvKineticsParamsRef = useRef<CvKineticsParamsInput>({
    n_electrons: 1,
    temperature_k: 298.15,
    electrode_area_cm2: 1.0,
    concentration_mol_cm3: 1e-6,
    use_baseline_corrected: true,
  });

  const activeCycleParam = typeof activeCycleVal === "number" ? activeCycleVal : null;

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
        const ps = await backend.cvPickLine(cvTargetIds, x1, y1, x2, y2, grp, cvCycleMap);
        const nextPeaks = [...peaks, ...ps];
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: nextPeaks }));
        syncKineticsAfterPeakEdit(nextPeaks, cvTargetIds);
      });
    },
    [cvTargetIds, cvCycleMap, peaks, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handlePickBox = useCallback(
    (xmin: number, xmax: number, ymin: number, ymax: number, grp: PeakGroupId) => {
      if (cvTargetIds.length === 0) return;
      void runSafe(async () => {
        const ps = await backend.cvPickBox(cvTargetIds, xmin, xmax, ymin, ymax, grp, cvCycleMap);
        const nextPeaks = [...peaks, ...ps];
        updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: nextPeaks }));
        syncKineticsAfterPeakEdit(nextPeaks, cvTargetIds);
      });
    },
    [cvTargetIds, cvCycleMap, peaks, runSafe, updateResultsForIds, syncKineticsAfterPeakEdit]
  );

  const handleCvAutoPeaks = useCallback(() => {
    void runSafe(async () => {
      const auto = await backend.cvAutoPeaks(cvTargetIds, null, 0.08, cvCycleMap);
      updateResultsForIds(cvTargetIds, (r) => ({ ...r, peaks: auto }));
      setActiveSubTab("raw");
      syncKineticsAfterPeakEdit(auto, cvTargetIds);
    });
  }, [cvTargetIds, cvCycleMap, runSafe, updateResultsForIds, setActiveSubTab, syncKineticsAfterPeakEdit]);

  return {
    peakGroup,
    setPeakGroup,
    customPeakGroups,
    setCustomPeakGroups,
    availablePeakGroups,
    lastCvKineticsParamsRef,
    handleChangePeakRowGroup,
    handleCreatePeakGroup,
    handleDeletePeak,
    handleClearPeaks,
    handlePickPoint,
    handlePickLine,
    handlePickBox,
    handleCvAutoPeaks,
  };
}
