import React, { useEffect, useMemo, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  GitBranch,
  Lightbulb,
  Plus,
  Sparkles,
  Trash2,
  Undo2,
  Wand2,
} from "lucide-react";
import { useI18n } from "../i18n";
import type { TranslationKey } from "../i18n";
import type {
  EisCircuitRecommendation,
  EisInitialGuessResult,
} from "../types/electrochem";
import {
  addParallelElement,
  appendSeriesElement,
  deleteNodeAtPath,
  formatCircuitAst,
  getNodeAtPath,
  moveNodeInParent,
  parseCircuitAst,
  type CircuitNode,
  type ElementKind,
} from "../utils/circuitAst";
import { HelpTooltip } from "./HelpTooltip";

const PALETTE_KINDS: ElementKind[] = ["R", "C", "Q", "W", "L"];

const KIND_COLORS: Record<ElementKind, string> = {
  R: "#EF4444",
  C: "#3B82F6",
  Q: "#8B5CF6",
  W: "#10B981",
  L: "#F59E0B",
  Wo: "#14B8A6",
  Ws: "#06B6D4",
};

interface CircuitPuzzleBuilderProps {
  circuitExpr: string;
  onChangeCircuit: (nextExpr: string) => void;
  busy?: boolean;
  hasDataset?: boolean;
  undoTrigger?: number;
  recommendation?: EisCircuitRecommendation | null;
  initialGuess?: EisInitialGuessResult | null;
  onAutoRecommend?: () => void;
  onAutoGuess?: (expr: string) => void;
  onFitWithGuess?: (expr: string, values?: number[]) => void;
}

// =========================================================================
// Recursive SVG Schematic Layout Engine (IEEE / Electrochemistry Symbols)
// =========================================================================

interface LayoutBox {
  w: number;
  h: number;
  midY: number;
  node: CircuitNode;
  path: number[];
  children?: LayoutBox[];
}

const EL_W = 66;
const EL_H = 44;
const SERIES_GAP = 14;
const PARALLEL_PAD_X = 18;
const PARALLEL_GAP_Y = 12;

function measureLayout(node: CircuitNode, path: number[]): LayoutBox {
  if (node.type === "Element") {
    return { w: EL_W, h: EL_H, midY: EL_H / 2, node, path };
  }
  if (node.type === "Series") {
    const children = node.value.map((ch, i) => measureLayout(ch, [...path, i]));
    const w =
      children.reduce((acc, c) => acc + c.w, 0) +
      Math.max(0, children.length - 1) * SERIES_GAP;
    const maxAbove = Math.max(...children.map((c) => c.midY), EL_H / 2);
    const maxBelow = Math.max(...children.map((c) => c.h - c.midY), EL_H / 2);
    return { w, h: maxAbove + maxBelow, midY: maxAbove, node, path, children };
  }
  const children = node.value.map((ch, i) => measureLayout(ch, [...path, i]));
  const innerW = Math.max(...children.map((c) => c.w), EL_W);
  const w = innerW + PARALLEL_PAD_X * 2;
  const h =
    children.reduce((acc, c) => acc + c.h, 0) +
    Math.max(0, children.length - 1) * PARALLEL_GAP_Y;
  return { w, h, midY: h / 2, node, path, children };
}

function pathsEqual(a: number[], b: number[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i]);
}

function renderElementGlyph(
  kind: ElementKind,
  x: number,
  midY: number,
  stroke: string
): React.ReactNode {
  const cx = x + EL_W / 2;
  switch (kind) {
    case "R": {
      // Zigzag resistor
      const x0 = x + 10;
      const pts = [
        `${x},${midY}`,
        `${x0},${midY}`,
        `${x0 + 5},${midY - 8}`,
        `${x0 + 13},${midY + 8}`,
        `${x0 + 21},${midY - 8}`,
        `${x0 + 29},${midY + 8}`,
        `${x0 + 37},${midY - 8}`,
        `${x0 + 42},${midY}`,
        `${x + EL_W},${midY}`,
      ].join(" ");
      return <polyline points={pts} fill="none" stroke={stroke} strokeWidth={2} strokeLinejoin="round" />;
    }
    case "C":
      return (
        <g stroke={stroke} strokeWidth={2}>
          <line x1={x} y1={midY} x2={cx - 5} y2={midY} />
          <line x1={cx - 5} y1={midY - 11} x2={cx - 5} y2={midY + 11} />
          <line x1={cx + 5} y1={midY - 11} x2={cx + 5} y2={midY + 11} />
          <line x1={cx + 5} y1={midY} x2={x + EL_W} y2={midY} />
        </g>
      );
    case "Q":
      // Standard electrochemistry CPE chevron symbol
      return (
        <g stroke={stroke} strokeWidth={2} fill="none" strokeLinejoin="round">
          <line x1={x} y1={midY} x2={cx - 6} y2={midY} />
          <polyline points={`${cx - 10},${midY - 11} ${cx - 2},${midY} ${cx - 10},${midY + 11}`} />
          <polyline points={`${cx + 2},${midY - 11} ${cx + 10},${midY} ${cx + 2},${midY + 11}`} />
          <line x1={cx + 10} y1={midY} x2={x + EL_W} y2={midY} />
        </g>
      );
    case "W":
    case "Wo":
    case "Ws":
      // Warburg 45-degree diagonal symbol
      return (
        <g stroke={stroke} strokeWidth={2} fill="none" strokeLinejoin="round">
          <line x1={x} y1={midY} x2={cx - 14} y2={midY} />
          <polyline
            points={`${cx - 14},${midY + 4} ${cx - 8},${midY - 7} ${cx - 2},${midY + 7} ${cx + 4},${midY - 7} ${cx + 10},${midY + 7} ${cx + 15},${midY - 4}`}
          />
          <line x1={cx + 15} y1={midY} x2={x + EL_W} y2={midY} />
        </g>
      );
    case "L":
      // 3-coil inductor
      return (
        <g stroke={stroke} strokeWidth={2} fill="none">
          <line x1={x} y1={midY} x2={cx - 18} y2={midY} />
          <path
            d={`M ${cx - 18} ${midY} A 6 7 0 0 1 ${cx - 6} ${midY} A 6 7 0 0 1 ${cx + 6} ${midY} A 6 7 0 0 1 ${cx + 18} ${midY}`}
          />
          <line x1={cx + 18} y1={midY} x2={x + EL_W} y2={midY} />
        </g>
      );
  }
}

export const CircuitPuzzleBuilder: React.FC<CircuitPuzzleBuilderProps> = ({
  circuitExpr,
  onChangeCircuit,
  busy = false,
  hasDataset = false,
  undoTrigger = 0,
  recommendation = null,
  initialGuess = null,
  onAutoRecommend,
  onAutoGuess,
}) => {
  const { t, dict } = useI18n();
  const [formulaText, setFormulaText] = useState(circuitExpr);
  const [parseError, setParseError] = useState<string | null>(null);
  const [selectedPath, setSelectedPath] = useState<number[]>([]);
  const [inspectedKind, setInspectedKind] = useState<ElementKind>("Q");
  const [history, setHistory] = useState<string[]>([]);
  const [ast, setAst] = useState<CircuitNode>(() => {
    try {
      return parseCircuitAst(circuitExpr);
    } catch {
      return parseCircuitAst("R0-p(Q1,R1-W1)");
    }
  });

  // Sync external formula changes (e.g. Auto-Recommend or dataset switch) into AST & text box
  useEffect(() => {
    setFormulaText(circuitExpr);
    try {
      const parsed = parseCircuitAst(circuitExpr);
      setAst(parsed);
      setParseError(null);
      setSelectedPath((prev) => (getNodeAtPath(parsed, prev) ? prev : []));
    } catch (err) {
      setParseError(String(err));
    }
  }, [circuitExpr]);

  const pushHistory = (prevExpr: string) => {
    setHistory((h) => {
      if (h[h.length - 1] === prevExpr) return h;
      const next = [...h, prevExpr];
      return next.length > 30 ? next.slice(next.length - 30) : next;
    });
  };

  const applyAst = (nextAst: CircuitNode, nextSelection?: number[]) => {
    const expr = formatCircuitAst(nextAst);
    if (expr !== formulaText) {
      pushHistory(formulaText);
    }
    setAst(nextAst);
    setParseError(null);
    setFormulaText(expr);
    onChangeCircuit(expr);
    if (nextSelection) {
      setSelectedPath(getNodeAtPath(nextAst, nextSelection) ? nextSelection : []);
    } else if (!getNodeAtPath(nextAst, selectedPath)) {
      setSelectedPath([]);
    }
  };

  const applyTemplate = (templateExpr: string) => {
    if (templateExpr !== formulaText) {
      pushHistory(formulaText);
    }
    try {
      const parsed = parseCircuitAst(templateExpr);
      setAst(parsed);
      setParseError(null);
      setFormulaText(templateExpr);
      setSelectedPath([]);
      onChangeCircuit(templateExpr);
    } catch (err) {
      setParseError(String(err));
    }
  };

  const handleUndo = () => {
    setHistory((prev) => {
      if (prev.length === 0) return prev;
      const target = prev[prev.length - 1];
      try {
        const parsed = parseCircuitAst(target);
        setAst(parsed);
        setParseError(null);
        setFormulaText(target);
        setSelectedPath([]);
        onChangeCircuit(target);
      } catch {
        // ignore invalid snapshot
      }
      return prev.slice(0, -1);
    });
  };

  // Trigger Undo from global Ctrl/Cmd+Z shortcut when EIS tab is active
  useEffect(() => {
    if (undoTrigger > 0) {
      handleUndo();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [undoTrigger]);

  const handleFormulaInput = (val: string) => {
    setFormulaText(val);
    try {
      const parsed = parseCircuitAst(val);
      if (val !== circuitExpr) {
        pushHistory(circuitExpr);
      }
      setAst(parsed);
      setParseError(null);
      onChangeCircuit(val);
    } catch (err) {
      setParseError(String(err));
    }
  };

  const layout = useMemo(() => measureLayout(ast, []), [ast]);
  const svgW = Math.max(240, layout.w + 40);
  const svgH = Math.max(82, layout.h + 26);

  const selectedNode = getNodeAtPath(ast, selectedPath) ?? ast;
  const canMove = selectedPath.length > 0;

  const renderBox = (box: LayoutBox, x: number, y: number): React.ReactNode => {
    const isSel = pathsEqual(box.path, selectedPath);
    const key = `n-${box.path.join("-") || "root"}`;

    if (box.node.type === "Element") {
      const { label, kind } = box.node.value;
      const color = KIND_COLORS[kind] ?? "#3B82F6";
      const midY = y + box.midY;
      return (
        <g
          key={key}
          data-testid={`circuit-el-${label}`}
          className="cursor-pointer"
          onClick={(e) => {
            e.stopPropagation();
            setSelectedPath(box.path);
            setInspectedKind(kind === "Wo" || kind === "Ws" ? "W" : kind);
          }}
          onMouseEnter={() =>
            setInspectedKind(kind === "Wo" || kind === "Ws" ? "W" : kind)
          }
        >
          <rect
            x={x + 2}
            y={y + 2}
            width={box.w - 4}
            height={box.h - 4}
            rx={6}
            fill={isSel ? `${color}22` : "transparent"}
            stroke={isSel ? color : "transparent"}
            strokeWidth={isSel ? 1.8 : 1}
            strokeDasharray={isSel ? "4 2" : undefined}
          />
          {renderElementGlyph(kind, x, midY, color)}
          <text
            x={x + box.w / 2}
            y={y + box.h - 2}
            textAnchor="middle"
            fontSize={10}
            fontWeight={700}
            fill={color}
          >
            {label}
          </text>
        </g>
      );
    }

    if (box.node.type === "Series" && box.children) {
      let curX = x;
      const pieces: React.ReactNode[] = [];
      box.children.forEach((ch, idx) => {
        const cy = y + box.midY - ch.midY;
        pieces.push(renderBox(ch, curX, cy));
        if (idx < box.children!.length - 1) {
          pieces.push(
            <line
              key={`${key}-wire-${idx}`}
              x1={curX + ch.w}
              y1={y + box.midY}
              x2={curX + ch.w + SERIES_GAP}
              y2={y + box.midY}
              stroke="var(--ec-text-muted)"
              strokeWidth={1.6}
            />
          );
        }
        curX += ch.w + SERIES_GAP;
      });
      return <g key={key}>{pieces}</g>;
    }

    if (box.node.type === "Parallel" && box.children) {
      const leftX = x + 6;
      const rightX = x + box.w - 6;
      const midY = y + box.midY;
      let curY = y;
      const branchYs: number[] = [];
      const pieces: React.ReactNode[] = [];

      box.children.forEach((ch, idx) => {
        const chMidY = curY + ch.midY;
        branchYs.push(chMidY);
        const innerX = x + PARALLEL_PAD_X + (box.w - 2 * PARALLEL_PAD_X - ch.w) / 2;
        pieces.push(
          <line
            key={`${key}-bl-${idx}`}
            x1={leftX}
            y1={chMidY}
            x2={innerX}
            y2={chMidY}
            stroke="var(--ec-text-muted)"
            strokeWidth={1.5}
          />
        );
        pieces.push(
          <line
            key={`${key}-br-${idx}`}
            x1={innerX + ch.w}
            y1={chMidY}
            x2={rightX}
            y2={chMidY}
            stroke="var(--ec-text-muted)"
            strokeWidth={1.5}
          />
        );
        pieces.push(renderBox(ch, innerX, curY));
        curY += ch.h + PARALLEL_GAP_Y;
      });

      const topY = branchYs[0] ?? midY;
      const botY = branchYs[branchYs.length - 1] ?? midY;

      return (
        <g
          key={key}
          onClick={(e) => {
            e.stopPropagation();
            setSelectedPath(box.path);
          }}
        >
          {/* Parallel block selectable container outline */}
          <rect
            x={leftX - 3}
            y={y - 2}
            width={rightX - leftX + 6}
            height={box.h + 4}
            rx={8}
            fill={isSel ? "rgba(59,130,246,0.08)" : "transparent"}
            stroke={isSel ? "var(--ec-accent)" : "var(--ec-border)"}
            strokeWidth={isSel ? 1.6 : 1}
            strokeDasharray="4 3"
          />
          {/* Entry & exit leads + vertical busbars */}
          <line x1={x} y1={midY} x2={leftX} y2={midY} stroke="var(--ec-text-muted)" strokeWidth={1.6} />
          <line x1={rightX} y1={midY} x2={x + box.w} y2={midY} stroke="var(--ec-text-muted)" strokeWidth={1.6} />
          <line x1={leftX} y1={topY} x2={leftX} y2={botY} stroke="var(--ec-text-muted)" strokeWidth={1.8} />
          <line x1={rightX} y1={topY} x2={rightX} y2={botY} stroke="var(--ec-text-muted)" strokeWidth={1.8} />
          <circle cx={leftX} cy={midY} r={2.8} fill="var(--ec-accent)" />
          <circle cx={rightX} cy={midY} r={2.8} fill="var(--ec-accent)" />
          {pieces}
        </g>
      );
    }
    return null;
  };

  const inspectedBase: "R" | "C" | "Q" | "W" | "L" =
    inspectedKind === "Wo" || inspectedKind === "Ws" ? "W" : inspectedKind;

  return (
    <div
      data-testid="circuit-puzzle-builder"
      className="ec-panel-elevated rounded-lg border p-2 space-y-2 text-[11px]"
      style={{ borderColor: "var(--ec-border)" }}
    >
      {/* Header + Undo Button */}
      <div className="flex items-center justify-between gap-1">
        <div className="flex items-center gap-1 font-semibold">
          <span>{t("eisPuzzle.title")}</span>
          <HelpTooltip
            title={t("help.eis.elements.title")}
            definition={t("help.eis.elements.def")}
            physics={t("help.eis.elements.phys")}
            interpret={t("help.eis.elements.interp")}
          />
        </div>
        <button
          type="button"
          data-testid="puzzle-undo-btn"
          disabled={history.length === 0}
          onClick={handleUndo}
          className="ec-btn !px-2 !py-0.5 !text-[10px] disabled:opacity-40"
          title={t("eisPuzzle.undo")}
        >
          <Undo2 size={11} />
          <span>{t("eisPuzzle.undo")}</span>
        </button>
      </div>

      {/* 3 One-Click Common Equivalent Circuit Templates */}
      <div className="space-y-1">
        <div className="text-[10px]" style={{ color: "var(--ec-text-muted)" }}>
          {t("eisPuzzle.templates")}
        </div>
        <div className="grid grid-cols-3 gap-1">
          {[
            { id: "randles", label: t("eisPuzzle.tplRandles"), expr: "R0-p(Q1,R1-W1)" },
            { id: "seict", label: t("eisPuzzle.tplSeiCt"), expr: "R0-p(Q1,R1)-p(Q2,R2-W1)" },
            { id: "blocking", label: t("eisPuzzle.tplBlocking"), expr: "R0-Q1" },
          ].map((tpl) => {
            const active = formulaText === tpl.expr;
            return (
              <button
                key={tpl.id}
                type="button"
                data-testid={`puzzle-template-${tpl.id}`}
                onClick={() => applyTemplate(tpl.expr)}
                className={`ec-btn !px-1.5 !py-1 !text-[10px] justify-center truncate ${
                  active ? "ec-btn-primary" : ""
                }`}
                title={tpl.expr}
              >
                <span className="truncate">{tpl.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* Beginner One-Click Assistant Buttons */}
      <div className="grid grid-cols-2 gap-1">
        <button
          type="button"
          disabled={busy || !hasDataset || !onAutoRecommend}
          onClick={() => onAutoRecommend?.()}
          className="ec-btn !px-2 !py-1 !text-[10px] justify-center"
        >
          <Sparkles size={12} style={{ color: "var(--ec-accent)" }} />
          <span className="truncate">{t("eisPuzzle.autoRecommend")}</span>
        </button>
        <button
          type="button"
          disabled={busy || !hasDataset || !onAutoGuess || Boolean(parseError)}
          onClick={() => onAutoGuess?.(formulaText)}
          className="ec-btn !px-2 !py-1 !text-[10px] justify-center"
        >
          <Wand2 size={12} style={{ color: "var(--ec-accent)" }} />
          <span className="truncate">{t("eisPuzzle.autoGuess")}</span>
        </button>
      </div>

      {/* Recommendation Rationale Banner */}
      {recommendation && (
        <div
          data-testid="eis-recommendation-banner"
          className="rounded border px-2 py-1.5 text-[10px] leading-snug"
          style={{
            borderColor: "var(--ec-accent)",
            backgroundColor: "rgba(59, 130, 246, 0.08)",
          }}
        >
          {(() => {
            const key = `eisPuzzle.rec.${recommendation.reason_code}` as TranslationKey;
            return key in dict ? t(key) : t("eisPuzzle.rec.randles_cpe");
          })()}
        </div>
      )}

      {/* Element Building-Block Palette */}
      <div>
        <div className="text-[10px] mb-1" style={{ color: "var(--ec-text-muted)" }}>
          {t("eisPuzzle.palette")}
        </div>
        <div className="grid grid-cols-5 gap-1">
          {PALETTE_KINDS.map((kind) => {
            const color = KIND_COLORS[kind];
            return (
              <div key={kind} className="flex flex-col gap-0.5">
                <button
                  type="button"
                  data-testid={`puzzle-add-series-${kind}`}
                  onMouseEnter={() => setInspectedKind(kind)}
                  onFocus={() => setInspectedKind(kind)}
                  onClick={() => {
                    setInspectedKind(kind);
                    applyAst(appendSeriesElement(ast, kind, selectedPath));
                  }}
                  className="ec-btn !px-1 !py-1 !text-[11px] font-bold justify-center"
                  style={{ borderColor: color, color }}
                  title={`${t("eisPuzzle.addSeries")} ${kind}`}
                >
                  <Plus size={10} />
                  {kind}
                </button>
                <button
                  type="button"
                  data-testid={`puzzle-add-parallel-${kind}`}
                  onMouseEnter={() => setInspectedKind(kind)}
                  onClick={() => {
                    setInspectedKind(kind);
                    applyAst(addParallelElement(ast, kind, selectedPath));
                  }}
                  className="ec-btn !px-1 !py-0.5 !text-[9px] justify-center opacity-85 hover:opacity-100"
                  title={`${t("eisPuzzle.wrapParallel")} (${kind})`}
                >
                  <GitBranch size={9} />
                  ∥{kind}
                </button>
              </div>
            );
          })}
        </div>
      </div>

      {/* Live Interactive SVG Circuit Schematic */}
      <div
        className="rounded border overflow-x-auto p-1"
        style={{
          borderColor: "var(--ec-border)",
          backgroundColor: "var(--ec-bg)",
        }}
        onClick={() => setSelectedPath([])}
      >
        <svg
          data-testid="circuit-schematic-svg"
          width={svgW}
          height={svgH}
          viewBox={`0 0 ${svgW} ${svgH}`}
          className="mx-auto block"
        >
          {/* Left & Right cell terminals */}
          <circle cx={10} cy={12 + layout.midY} r={3.5} fill="none" stroke="var(--ec-accent)" strokeWidth={1.8} />
          <line
            x1={13.5}
            y1={12 + layout.midY}
            x2={20}
            y2={12 + layout.midY}
            stroke="var(--ec-text-muted)"
            strokeWidth={1.8}
          />
          {renderBox(layout, 20, 12)}
          <line
            x1={20 + layout.w}
            y1={12 + layout.midY}
            x2={20 + layout.w + 6.5}
            y2={12 + layout.midY}
            stroke="var(--ec-text-muted)"
            strokeWidth={1.8}
          />
          <circle
            cx={20 + layout.w + 10}
            cy={12 + layout.midY}
            r={3.5}
            fill="none"
            stroke="var(--ec-accent)"
            strokeWidth={1.8}
          />
        </svg>
      </div>

      {/* Selected Node Controls (Reorder / Delete) */}
      <div className="flex items-center justify-between gap-1 text-[10px]">
        <span className="truncate font-mono" style={{ color: "var(--ec-text-muted)" }}>
          {selectedNode.type === "Element"
            ? selectedNode.value.label
            : selectedNode.type === "Parallel"
            ? t("eisPuzzle.parallelBlock")
            : t("eisPuzzle.seriesBlock")}
        </span>
        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            disabled={!canMove}
            onClick={() => applyAst(moveNodeInParent(ast, selectedPath, -1))}
            className="ec-btn !p-1 disabled:opacity-40"
            title={t("eisPuzzle.moveLeft")}
          >
            <ArrowLeft size={11} />
          </button>
          <button
            type="button"
            disabled={!canMove}
            onClick={() => applyAst(moveNodeInParent(ast, selectedPath, 1))}
            className="ec-btn !p-1 disabled:opacity-40"
            title={t("eisPuzzle.moveRight")}
          >
            <ArrowRight size={11} />
          </button>
          <button
            type="button"
            disabled={!canMove}
            onClick={() => applyAst(deleteNodeAtPath(ast, selectedPath), [])}
            className="ec-btn !p-1 disabled:opacity-40 hover:text-red-500"
            title={t("eisPuzzle.deleteNode")}
          >
            <Trash2 size={11} />
          </button>
        </div>
      </div>

      {/* Element Physics Intuition Card */}
      <div
        data-testid="eis-element-intuition-card"
        className="rounded border p-2 space-y-1 text-[10px] leading-snug"
        style={{
          borderColor: KIND_COLORS[inspectedBase],
          backgroundColor: "var(--ec-bg)",
        }}
      >
        <div className="flex items-center gap-1 font-bold" style={{ color: KIND_COLORS[inspectedBase] }}>
          <Lightbulb size={11} />
          <span>{t(`eisPuzzle.el.${inspectedBase}.name` as TranslationKey)}</span>
        </div>
        <div>
          <strong style={{ color: "var(--ec-text-muted)" }}>{t("eisPuzzle.intuitionWhat")}: </strong>
          {t(`eisPuzzle.el.${inspectedBase}.what` as TranslationKey)}
        </div>
        <div>
          <strong style={{ color: "var(--ec-text-muted)" }}>{t("eisPuzzle.intuitionNyquist")}: </strong>
          {t(`eisPuzzle.el.${inspectedBase}.nyquist` as TranslationKey)}
        </div>
      </div>

      {/* Bi-directional Expert Formula Input */}
      <label className="block space-y-1">
        <span className="text-[10px] block" style={{ color: "var(--ec-text-muted)" }}>
          {t("eisPuzzle.formulaLabel")}
        </span>
        <input
          type="text"
          data-testid="circuit-formula-input"
          value={formulaText}
          onChange={(e) => handleFormulaInput(e.target.value)}
          className="ec-input w-full font-mono text-[11px]"
          style={{ borderColor: parseError ? "#EF4444" : undefined }}
          placeholder="R0-p(Q1,R1-W1)"
        />
        {parseError && (
          <div className="text-[10px] text-red-500">{t("eisPuzzle.formulaInvalid")}</div>
        )}
      </label>

      {/* Geometric Initial Guess Preview & One-Click Fit */}
      {initialGuess && initialGuess.parameters.length > 0 && (
        <div
          data-testid="eis-initial-guess-card"
          className="rounded border p-2 space-y-1 text-[10px] font-mono"
          style={{ borderColor: "var(--ec-border)", backgroundColor: "var(--ec-bg)" }}
        >
          <div className="font-sans font-semibold flex items-center justify-between">
            <span>{t("eisPuzzle.guessPreview")}</span>
            <span className="font-mono" style={{ color: "var(--ec-text-muted)" }}>
              Rs≈{initialGuess.rs_est_ohm.toFixed(1)}Ω · Rct≈{initialGuess.rct_est_ohm.toFixed(1)}Ω
            </span>
          </div>
          <div className="grid grid-cols-2 gap-x-2 gap-y-0.5">
            {initialGuess.parameters.map((p) => (
              <div key={p.name} className="flex justify-between gap-1">
                <span style={{ color: "var(--ec-text-muted)" }}>{p.name}:</span>
                <span>
                  {p.value < 1e-2 ? p.value.toExponential(2) : p.value.toPrecision(3)} {p.unit}
                </span>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
