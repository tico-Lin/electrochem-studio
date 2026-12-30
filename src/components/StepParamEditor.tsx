import React, { useState } from "react";
import { ChevronDown, ChevronRight, FileCode2, Plus, Trash2 } from "lucide-react";
import { useI18n } from "../i18n";
import type { ExperimentStep, ModuloBatSegment, StepAdvancedConfig } from "../types/electrochem";
import { BANDWIDTH_OPTIONS, I_RANGE_OPTIONS } from "./instrumentRecipes";

interface StepParamEditorProps {
  step: ExperimentStep;
  compact: boolean;
  onChange: (next: ExperimentStep) => void;
  onPickCustomMps?: () => void;
}

export const StepParamEditor: React.FC<StepParamEditorProps> = ({
  step,
  compact,
  onChange,
  onPickCustomMps,
}) => {
  const { t } = useI18n();
  const [advOpen, setAdvOpen] = useState(false);

  const numInput = (
    label: string,
    value: number,
    stepAmt: number,
    onVal: (val: number) => void
  ) => (
    <label className="flex flex-col gap-0.5 text-[10px]">
      <span style={{ color: "var(--ec-text-muted)" }}>{label}</span>
      <input
        type="number"
        step={stepAmt}
        value={Number.isFinite(value) ? value : 0}
        onChange={(e) => {
          const parsed = Number(e.target.value);
          if (Number.isFinite(parsed)) onVal(parsed);
        }}
        className={`ec-input !py-1 !text-[11px] font-mono ${compact ? "w-full" : ""}`}
      />
    </label>
  );

  const optNumInput = (
    label: string,
    value: number | null | undefined,
    stepAmt: number,
    onVal: (val: number | null) => void
  ) => (
    <label className="flex flex-col gap-0.5 text-[10px]">
      <span style={{ color: "var(--ec-text-muted)" }}>{label}</span>
      <input
        type="number"
        step={stepAmt}
        value={value != null && Number.isFinite(value) ? value : ""}
        placeholder="—"
        onChange={(e) => {
          const raw = e.target.value.trim();
          if (!raw) {
            onVal(null);
            return;
          }
          const parsed = Number(raw);
          if (Number.isFinite(parsed)) onVal(parsed);
        }}
        className="ec-input !py-1 !text-[11px] font-mono w-full"
      />
    </label>
  );

  const updateAdvanced = (patch: Partial<StepAdvancedConfig>) => {
    onChange({
      ...step,
      advanced: {
        ...(step.advanced ?? {}),
        ...patch,
      },
    } as ExperimentStep);
  };

  const renderBody = () => {
    switch (step.technique) {
      case "OCV":
      case "WAIT":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(t("workbench.stepDuration"), step.duration_s, 1, (v) =>
              onChange({ ...step, duration_s: Math.max(0.5, v) })
            )}
            {step.technique === "OCV" &&
              numInput(t("workbench.stepInterval"), step.sample_interval_s, 0.1, (v) =>
                onChange({ ...step, sample_interval_s: Math.max(0.05, v) })
              )}
          </div>
        );

      case "CV":
        return (
          <div className="space-y-1.5">
            <div className="grid grid-cols-2 gap-1.5">
              {numInput(t("workbench.stepEStart"), step.e_start_v, 0.05, (v) =>
                onChange({ ...step, e_start_v: v })
              )}
              {numInput(t("workbench.stepEVertex1"), step.e_vertex1_v, 0.05, (v) =>
                onChange({ ...step, e_vertex1_v: v })
              )}
              {numInput(t("workbench.stepEVertex2"), step.e_vertex2_v, 0.05, (v) =>
                onChange({ ...step, e_vertex2_v: v })
              )}
              {numInput(t("workbench.stepEEnd"), step.e_end_v, 0.05, (v) =>
                onChange({ ...step, e_end_v: v })
              )}
              {numInput(
                t("workbench.stepScanRate"),
                Number((step.scan_rate_v_s * 1000).toFixed(3)),
                5,
                (v) => onChange({ ...step, scan_rate_v_s: Math.max(0.0001, v / 1000) })
              )}
              {numInput(t("workbench.stepCycles"), step.cycles, 1, (v) =>
                onChange({ ...step, cycles: Math.max(1, Math.round(v)) })
              )}
            </div>
            <div className="flex flex-wrap gap-3 text-[10px]">
              <label className="inline-flex items-center gap-1 cursor-pointer">
                <input
                  type="checkbox"
                  checked={Boolean(step.vs_eoc)}
                  onChange={(e) => onChange({ ...step, vs_eoc: e.target.checked })}
                />
                <span>{t("workbench.advVsEoc")}</span>
              </label>
              <label className="inline-flex items-center gap-1 cursor-pointer">
                <input
                  type="checkbox"
                  checked={Boolean(step.reverse_scan)}
                  onChange={(e) => onChange({ ...step, reverse_scan: e.target.checked })}
                />
                <span>{t("workbench.cvReverseScan")}</span>
              </label>
            </div>
          </div>
        );

      case "LSV":
        return (
          <div className="space-y-1.5">
            <div className="grid grid-cols-3 gap-1.5">
              {numInput(t("workbench.stepEStart"), step.e_start_v, 0.05, (v) =>
                onChange({ ...step, e_start_v: v })
              )}
              {numInput(t("workbench.stepEEnd"), step.e_end_v, 0.05, (v) =>
                onChange({ ...step, e_end_v: v })
              )}
              {numInput(
                t("workbench.stepScanRate"),
                Number((step.scan_rate_v_s * 1000).toFixed(3)),
                5,
                (v) => onChange({ ...step, scan_rate_v_s: Math.max(0.0001, v / 1000) })
              )}
            </div>
            <label className="inline-flex items-center gap-1 text-[10px] cursor-pointer">
              <input
                type="checkbox"
                checked={Boolean(step.vs_eoc)}
                onChange={(e) => onChange({ ...step, vs_eoc: e.target.checked })}
              />
              <span>{t("workbench.advVsEoc")}</span>
            </label>
          </div>
        );

      case "GCD":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(
              t("workbench.stepCurrent"),
              Number((step.current_a * 1000).toFixed(3)),
              0.5,
              (v) => onChange({ ...step, current_a: v / 1000 })
            )}
            {numInput(t("workbench.stepCycles"), step.cycles, 1, (v) =>
              onChange({ ...step, cycles: Math.max(1, Math.round(v)) })
            )}
            {numInput(t("workbench.stepEMin"), step.e_min_v, 0.05, (v) =>
              onChange({ ...step, e_min_v: v })
            )}
            {numInput(t("workbench.stepEMax"), step.e_max_v, 0.05, (v) =>
              onChange({ ...step, e_max_v: v })
            )}
            {numInput(t("workbench.stepRest"), step.rest_s, 1, (v) =>
              onChange({ ...step, rest_s: Math.max(0, v) })
            )}
          </div>
        );

      case "PEIS":
        return (
          <div className="space-y-1.5">
            <div className="grid grid-cols-2 gap-1.5">
              {numInput(t("workbench.stepDcPotential"), step.dc_potential_v, 0.05, (v) =>
                onChange({ ...step, dc_potential_v: v })
              )}
              {numInput(t("workbench.stepAmpMv"), step.amplitude_mv, 1, (v) =>
                onChange({ ...step, amplitude_mv: Math.max(0.5, v) })
              )}
              {numInput(t("workbench.stepFStart"), step.f_start_hz, 100, (v) =>
                onChange({ ...step, f_start_hz: Math.max(0.001, v) })
              )}
              {numInput(t("workbench.stepFEnd"), step.f_end_hz, 0.1, (v) =>
                onChange({ ...step, f_end_hz: Math.max(0.0001, v) })
              )}
              {numInput(t("workbench.stepPtsDec"), step.points_per_decade, 1, (v) =>
                onChange({ ...step, points_per_decade: Math.max(1, Math.round(v)) })
              )}
            </div>
            <label className="inline-flex items-center gap-1 text-[10px] cursor-pointer">
              <input
                type="checkbox"
                checked={Boolean(step.vs_eoc)}
                onChange={(e) => onChange({ ...step, vs_eoc: e.target.checked })}
              />
              <span>{t("workbench.advVsEoc")}</span>
            </label>
          </div>
        );

      case "GEIS":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(
              t("workbench.stepDcCurrent"),
              Number((step.dc_current_a * 1000).toFixed(3)),
              0.5,
              (v) => onChange({ ...step, dc_current_a: v / 1000 })
            )}
            {numInput(
              t("workbench.stepAmpMa"),
              Number((step.amplitude_a * 1000).toFixed(3)),
              0.5,
              (v) => onChange({ ...step, amplitude_a: Math.max(0.0001, v / 1000) })
            )}
            {numInput(t("workbench.stepFStart"), step.f_start_hz, 100, (v) =>
              onChange({ ...step, f_start_hz: Math.max(0.001, v) })
            )}
            {numInput(t("workbench.stepFEnd"), step.f_end_hz, 0.1, (v) =>
              onChange({ ...step, f_end_hz: Math.max(0.0001, v) })
            )}
            {numInput(t("workbench.stepPtsDec"), step.points_per_decade, 1, (v) =>
              onChange({ ...step, points_per_decade: Math.max(1, Math.round(v)) })
            )}
          </div>
        );

      case "CA":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(t("workbench.stepEStep1"), step.e_step_v, 0.05, (v) =>
              onChange({ ...step, e_step_v: v })
            )}
            {numInput(t("workbench.stepDuration"), step.duration_s, 1, (v) =>
              onChange({ ...step, duration_s: Math.max(0.1, v) })
            )}
            {optNumInput(t("workbench.stepEStep2"), step.e_step2_v, 0.05, (v) =>
              onChange({ ...step, e_step2_v: v })
            )}
            {optNumInput(t("workbench.stepDuration2"), step.duration2_s, 1, (v) =>
              onChange({ ...step, duration2_s: v != null ? Math.max(0.1, v) : null })
            )}
            {numInput(t("workbench.stepInterval"), step.sample_interval_s, 0.1, (v) =>
              onChange({ ...step, sample_interval_s: Math.max(0.01, v) })
            )}
          </div>
        );

      case "CP":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(
              t("workbench.stepCurrent"),
              Number((step.current_a * 1000).toFixed(3)),
              0.5,
              (v) => onChange({ ...step, current_a: v / 1000 })
            )}
            {numInput(t("workbench.stepDuration"), step.duration_s, 1, (v) =>
              onChange({ ...step, duration_s: Math.max(0.1, v) })
            )}
            {optNumInput(t("workbench.stepEMin"), step.e_min_v, 0.05, (v) =>
              onChange({ ...step, e_min_v: v })
            )}
            {optNumInput(t("workbench.stepEMax"), step.e_max_v, 0.05, (v) =>
              onChange({ ...step, e_max_v: v })
            )}
            {numInput(t("workbench.stepInterval"), step.sample_interval_s, 0.1, (v) =>
              onChange({ ...step, sample_interval_s: Math.max(0.01, v) })
            )}
          </div>
        );

      case "MODULO_BAT": {
        const updateSeg = (sIdx: number, patch: Partial<ModuloBatSegment>) => {
          onChange({
            ...step,
            segments: step.segments.map((sg, i) => (i === sIdx ? { ...sg, ...patch } : sg)),
          });
        };
        return (
          <div className="space-y-1.5">
            {numInput(t("workbench.stepCycles"), step.cycles, 1, (v) =>
              onChange({ ...step, cycles: Math.max(1, Math.round(v)) })
            )}
            <div className="space-y-1">
              {step.segments.map((seg, sIdx) => (
                <div
                  key={sIdx}
                  className="grid grid-cols-[62px_1fr_1fr_1fr_20px] gap-1 items-center text-[10px]"
                >
                  <select
                    value={seg.mode}
                    onChange={(e) => updateSeg(sIdx, { mode: e.target.value })}
                    className="ec-input !py-0.5 !px-1 !text-[10px]"
                  >
                    <option value="CC">CC</option>
                    <option value="CV">CV</option>
                    <option value="REST">REST</option>
                  </select>
                  <input
                    type="number"
                    step={seg.mode === "CC" ? 0.5 : 0.05}
                    value={seg.mode === "CC" ? Number((seg.value * 1000).toFixed(3)) : seg.value}
                    onChange={(e) => {
                      const val = Number(e.target.value);
                      if (Number.isFinite(val)) {
                        updateSeg(sIdx, { value: seg.mode === "CC" ? val / 1000 : val });
                      }
                    }}
                    title={seg.mode === "CC" ? "mA" : "V"}
                    className="ec-input !py-0.5 !px-1 !text-[10px] font-mono"
                  />
                  <input
                    type="number"
                    step={0.05}
                    value={seg.cutoff_v ?? ""}
                    placeholder="E_cut"
                    onChange={(e) => {
                      const raw = e.target.value.trim();
                      updateSeg(sIdx, { cutoff_v: raw ? Number(raw) : null });
                    }}
                    className="ec-input !py-0.5 !px-1 !text-[10px] font-mono"
                  />
                  <input
                    type="number"
                    step={1}
                    value={seg.duration_s}
                    onChange={(e) => {
                      const val = Number(e.target.value);
                      if (Number.isFinite(val)) updateSeg(sIdx, { duration_s: Math.max(0.5, val) });
                    }}
                    title="s"
                    className="ec-input !py-0.5 !px-1 !text-[10px] font-mono"
                  />
                  <button
                    type="button"
                    disabled={step.segments.length <= 1}
                    onClick={() =>
                      onChange({
                        ...step,
                        segments: step.segments.filter((_, i) => i !== sIdx),
                      })
                    }
                    className="ec-btn !p-0.5 disabled:opacity-30"
                  >
                    <Trash2 size={10} />
                  </button>
                </div>
              ))}
              <button
                type="button"
                onClick={() =>
                  onChange({
                    ...step,
                    segments: [
                      ...step.segments,
                      { mode: "REST", value: 0, cutoff_v: null, duration_s: 5 },
                    ],
                  })
                }
                className="ec-btn !py-0.5 !px-2 !text-[10px]"
              >
                <Plus size={10} />
                <span>{t("workbench.addSegment")}</span>
              </button>
            </div>
          </div>
        );
      }

      case "GITT":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(
              t("workbench.stepCurrent"),
              Number((step.current_a * 1000).toFixed(3)),
              0.5,
              (v) => onChange({ ...step, current_a: v / 1000 })
            )}
            {numInput(t("workbench.stepCycles"), step.cycles, 1, (v) =>
              onChange({ ...step, cycles: Math.max(1, Math.round(v)) })
            )}
            {numInput(t("workbench.stepPulseSec"), step.pulse_duration_s, 5, (v) =>
              onChange({ ...step, pulse_duration_s: Math.max(1, v) })
            )}
            {numInput(t("workbench.stepRelaxSec"), step.relax_duration_s, 10, (v) =>
              onChange({ ...step, relax_duration_s: Math.max(0, v) })
            )}
            {numInput(t("workbench.stepEMin"), step.e_min_v, 0.05, (v) =>
              onChange({ ...step, e_min_v: v })
            )}
            {numInput(t("workbench.stepEMax"), step.e_max_v, 0.05, (v) =>
              onChange({ ...step, e_max_v: v })
            )}
          </div>
        );

      case "PITT":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(t("workbench.stepEStart"), step.e_start_v, 0.05, (v) =>
              onChange({ ...step, e_start_v: v })
            )}
            {numInput(t("workbench.stepEEnd"), step.e_end_v, 0.05, (v) =>
              onChange({ ...step, e_end_v: v })
            )}
            {numInput(t("workbench.stepStepV"), step.step_v, 0.02, (v) =>
              onChange({ ...step, step_v: Math.max(0.005, v) })
            )}
            {numInput(t("workbench.stepPulseSec"), step.step_duration_s, 5, (v) =>
              onChange({ ...step, step_duration_s: Math.max(1, v) })
            )}
            {numInput(
              t("workbench.stepICutoffMa"),
              Number((step.i_cutoff_a * 1000).toFixed(4)),
              0.05,
              (v) => onChange({ ...step, i_cutoff_a: Math.max(1e-7, v / 1000) })
            )}
            {numInput(t("workbench.stepRelaxSec"), step.relax_duration_s, 5, (v) =>
              onChange({ ...step, relax_duration_s: Math.max(0, v) })
            )}
          </div>
        );

      case "ZIR":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(t("workbench.stepDcPotential"), step.dc_potential_v, 0.05, (v) =>
              onChange({ ...step, dc_potential_v: v })
            )}
            {numInput(t("workbench.stepAmpMv"), step.amplitude_mv, 1, (v) =>
              onChange({ ...step, amplitude_mv: Math.max(0.5, v) })
            )}
            {numInput(t("workbench.stepFreqHz"), step.freq_hz, 1000, (v) =>
              onChange({ ...step, freq_hz: Math.max(10, v) })
            )}
            {numInput(t("workbench.stepCompPct"), step.comp_level_pct ?? 85, 5, (v) =>
              onChange({ ...step, comp_level_pct: Math.max(0, Math.min(100, v)) })
            )}
            {numInput(t("workbench.stepAvgN"), step.average_n ?? 5, 1, (v) =>
              onChange({ ...step, average_n: Math.max(1, Math.round(v)) })
            )}
          </div>
        );

      case "MOTT_SCHOTTKY":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(t("workbench.stepEStart"), step.e_start_v, 0.05, (v) =>
              onChange({ ...step, e_start_v: v })
            )}
            {numInput(t("workbench.stepEEnd"), step.e_end_v, 0.05, (v) =>
              onChange({ ...step, e_end_v: v })
            )}
            {numInput(t("workbench.stepCount"), step.step_count, 1, (v) =>
              onChange({ ...step, step_count: Math.max(2, Math.round(v)) })
            )}
            {numInput(t("workbench.stepAmpMv"), step.amplitude_mv, 1, (v) =>
              onChange({ ...step, amplitude_mv: Math.max(0.5, v) })
            )}
            {numInput(t("workbench.stepFStart"), step.f_start_hz, 100, (v) =>
              onChange({ ...step, f_start_hz: Math.max(0.1, v) })
            )}
            {numInput(t("workbench.stepFEnd"), step.f_end_hz, 10, (v) =>
              onChange({ ...step, f_end_hz: Math.max(0.1, v) })
            )}
          </div>
        );

      case "DPV":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(t("workbench.stepEStart"), step.e_start_v, 0.05, (v) =>
              onChange({ ...step, e_start_v: v })
            )}
            {numInput(t("workbench.stepEEnd"), step.e_end_v, 0.05, (v) =>
              onChange({ ...step, e_end_v: v })
            )}
            {numInput(t("workbench.stepPulseHeightMv"), step.pulse_height_mv, 5, (v) =>
              onChange({ ...step, pulse_height_mv: Math.max(1, v) })
            )}
            {numInput(t("workbench.stepPulseWidthMs"), step.pulse_width_ms, 5, (v) =>
              onChange({ ...step, pulse_width_ms: Math.max(1, v) })
            )}
            {numInput(t("workbench.stepHeightMv"), step.step_height_mv, 1, (v) =>
              onChange({ ...step, step_height_mv: Math.max(0.5, v) })
            )}
            {numInput(t("workbench.stepTimeMs"), step.step_time_ms, 10, (v) =>
              onChange({ ...step, step_time_ms: Math.max(10, v) })
            )}
          </div>
        );

      case "SWV":
        return (
          <div className="grid grid-cols-2 gap-1.5">
            {numInput(t("workbench.stepEStart"), step.e_start_v, 0.05, (v) =>
              onChange({ ...step, e_start_v: v })
            )}
            {numInput(t("workbench.stepEEnd"), step.e_end_v, 0.05, (v) =>
              onChange({ ...step, e_end_v: v })
            )}
            {numInput(t("workbench.stepPulseHeightMv"), step.pulse_height_mv, 5, (v) =>
              onChange({ ...step, pulse_height_mv: Math.max(1, v) })
            )}
            {numInput(t("workbench.stepPulseWidthMs"), step.pulse_width_ms, 5, (v) =>
              onChange({ ...step, pulse_width_ms: Math.max(1, v) })
            )}
            {numInput(t("workbench.stepHeightMv"), step.step_height_mv, 1, (v) =>
              onChange({ ...step, step_height_mv: Math.max(0.5, v) })
            )}
          </div>
        );

      case "TAFEL":
        return (
          <div className="grid grid-cols-3 gap-1.5">
            {numInput(t("workbench.stepEStart"), step.e_start_vs_ocv_v, 0.05, (v) =>
              onChange({ ...step, e_start_vs_ocv_v: v })
            )}
            {numInput(t("workbench.stepEEnd"), step.e_end_vs_ocv_v, 0.05, (v) =>
              onChange({ ...step, e_end_vs_ocv_v: v })
            )}
            {numInput(
              t("workbench.stepScanRate"),
              Number((step.scan_rate_v_s * 1000).toFixed(3)),
              0.5,
              (v) => onChange({ ...step, scan_rate_v_s: Math.max(0.0001, v / 1000) })
            )}
          </div>
        );

      case "CUSTOM_MPS":
        return (
          <div className="space-y-1.5">
            <div className="flex items-center gap-1.5">
              <input
                type="text"
                value={step.template_path}
                onChange={(e) => onChange({ ...step, template_path: e.target.value })}
                placeholder="C:\\path\\to\\template.mps"
                className="ec-input flex-1 !py-1 !text-[10px] font-mono min-w-0"
              />
              {onPickCustomMps && (
                <button
                  type="button"
                  onClick={onPickCustomMps}
                  className="ec-btn !py-1 !px-2 !text-[10px] shrink-0"
                >
                  <FileCode2 size={11} />
                </button>
              )}
            </div>
            {step.summary_techniques && step.summary_techniques.length > 0 && (
              <div className="flex flex-wrap gap-1">
                {step.summary_techniques.map((techName, i) => (
                  <span
                    key={`${techName}-${i}`}
                    className="px-1.5 py-0.5 rounded text-[9px] font-mono border"
                    style={{ borderColor: "var(--ec-border)", color: "var(--ec-accent)" }}
                  >
                    {i + 1}. {techName}
                  </span>
                ))}
              </div>
            )}
          </div>
        );
    }
  };

  return (
    <div className="space-y-1.5">
      {renderBody()}

      {/* Collapsible Advanced Hardware Parameters (collapsed by default) */}
      {step.technique !== "CUSTOM_MPS" && (
        <div className="pt-1 border-t" style={{ borderColor: "var(--ec-border)" }}>
          <button
            type="button"
            data-testid="step-advanced-toggle"
            onClick={() => setAdvOpen((v) => !v)}
            className="flex items-center gap-1 text-[10px] font-medium cursor-pointer"
            style={{ color: "var(--ec-text-muted)" }}
          >
            {advOpen ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
            <span>{t("workbench.advancedHardwareParams")}</span>
          </button>

          {advOpen && (
            <div className="mt-1.5 grid grid-cols-2 gap-1.5">
              <label className="flex flex-col gap-0.5 text-[10px]">
                <span style={{ color: "var(--ec-text-muted)" }}>{t("workbench.advIRange")}</span>
                <select
                  value={step.advanced?.i_range ?? "Auto"}
                  onChange={(e) => updateAdvanced({ i_range: e.target.value })}
                  className="ec-input !py-1 !text-[10px]"
                >
                  {I_RANGE_OPTIONS.map((opt) => (
                    <option key={opt} value={opt}>
                      {opt}
                    </option>
                  ))}
                </select>
              </label>
              <label className="flex flex-col gap-0.5 text-[10px]">
                <span style={{ color: "var(--ec-text-muted)" }}>{t("workbench.advBandwidth")}</span>
                <select
                  value={step.advanced?.bandwidth ?? 5}
                  onChange={(e) => updateAdvanced({ bandwidth: Number(e.target.value) })}
                  className="ec-input !py-1 !text-[10px]"
                >
                  {BANDWIDTH_OPTIONS.map((bw) => (
                    <option key={bw} value={bw}>
                      BW {bw}
                    </option>
                  ))}
                </select>
              </label>
              {optNumInput(t("workbench.advSafetyEMin"), step.advanced?.e_safety_min_v, 0.1, (v) =>
                updateAdvanced({ e_safety_min_v: v })
              )}
              {optNumInput(t("workbench.advSafetyEMax"), step.advanced?.e_safety_max_v, 0.1, (v) =>
                updateAdvanced({ e_safety_max_v: v })
              )}
              {optNumInput(
                t("workbench.advSafetyIMaxMa"),
                step.advanced?.i_safety_max_a != null
                  ? Number((step.advanced.i_safety_max_a * 1000).toFixed(3))
                  : null,
                1,
                (v) => updateAdvanced({ i_safety_max_a: v != null ? Math.abs(v) / 1000 : null })
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
