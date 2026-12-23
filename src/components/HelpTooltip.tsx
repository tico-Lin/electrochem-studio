import React, { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { HelpCircle, X } from "lucide-react";
import { useI18n } from "../i18n";

export interface HelpTooltipProps {
  title: string;
  definition: string;
  physics: string;
  interpret: string;
  size?: number;
  className?: string;
}

/**
 * Lightweight scientific `?` tooltip:
 * - Desktop: hover / keyboard focus reveals concise 3-part card (Definition + Physics + Interpretation)
 * - iOS / Touch: tap toggles popover, tap outside or Escape dismisses
 * - Rendered via ReactDOM.createPortal(..., document.body) with viewport clamping so it is NEVER
 *   clipped inside `overflow-y-auto` scroll containers on Windows WebView2 or iOS WKWebView.
 */
export const HelpTooltip: React.FC<HelpTooltipProps> = ({
  title,
  definition,
  physics,
  interpret,
  size = 13,
  className = "",
}) => {
  const { t } = useI18n();
  const tooltipId = useId();
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const [open, setOpen] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [coords, setCoords] = useState<{ top: number; left: number }>({ top: 0, left: 0 });

  const computePosition = () => {
    const btn = triggerRef.current;
    if (!btn || typeof window === "undefined") return;
    const rect = btn.getBoundingClientRect();
    const popWidth = 288;
    const popHeight = popoverRef.current?.offsetHeight || 190;
    const margin = 10;

    let left = rect.left + rect.width / 2 - popWidth / 2;
    left = Math.max(margin, Math.min(left, window.innerWidth - popWidth - margin));

    let top = rect.bottom + 8;
    if (top + popHeight > window.innerHeight - margin) {
      top = Math.max(margin, rect.top - popHeight - 8);
    }
    setCoords({ top, left });
  };

  useEffect(() => {
    if (!open) return;
    computePosition();
    const onResize = () => computePosition();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        setPinned(false);
      }
    };
    const onOutside = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (
        target &&
        !triggerRef.current?.contains(target) &&
        !popoverRef.current?.contains(target)
      ) {
        setOpen(false);
        setPinned(false);
      }
    };
    window.addEventListener("resize", onResize);
    window.addEventListener("scroll", onResize, true);
    window.addEventListener("keydown", onKey);
    document.addEventListener("pointerdown", onOutside);
    return () => {
      window.removeEventListener("resize", onResize);
      window.removeEventListener("scroll", onResize, true);
      window.removeEventListener("keydown", onKey);
      document.removeEventListener("pointerdown", onOutside);
    };
  }, [open]);

  const popoverNode = open ? (
    <div
      ref={popoverRef}
      id={tooltipId}
      role="tooltip"
      data-testid="help-tooltip-popover"
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => {
        if (!pinned) setOpen(false);
      }}
      className="ec-panel fixed z-[9999] w-72 max-w-[90vw] rounded-lg border p-3 shadow-2xl text-[11px] leading-relaxed text-left"
      style={{
        top: coords.top,
        left: coords.left,
        borderColor: "var(--ec-accent)",
        backgroundColor: "var(--ec-surface-elevated)",
        color: "var(--ec-text)",
      }}
    >
      <div
        className="flex items-center justify-between gap-2 pb-1.5 mb-1.5 border-b"
        style={{ borderColor: "var(--ec-border)" }}
      >
        <span className="font-bold text-xs">{title}</span>
        {pinned && (
          <button
            type="button"
            aria-label={t("common.close")}
            onClick={(e) => {
              e.stopPropagation();
              setPinned(false);
              setOpen(false);
            }}
            className="opacity-70 hover:opacity-100 cursor-pointer"
          >
            <X size={12} />
          </button>
        )}
      </div>
      <div className="space-y-1.5">
        <div>
          <span className="font-semibold" style={{ color: "var(--ec-accent)" }}>
            {t("help.definition")}:{" "}
          </span>
          <span>{definition}</span>
        </div>
        <div>
          <span className="font-semibold" style={{ color: "var(--ec-accent)" }}>
            {t("help.physics")}:{" "}
          </span>
          <span>{physics}</span>
        </div>
        <div>
          <span className="font-semibold" style={{ color: "var(--ec-accent)" }}>
            {t("help.interpret")}:{" "}
          </span>
          <span>{interpret}</span>
        </div>
      </div>
    </div>
  ) : null;

  return (
    <span className={`inline-flex items-center align-middle ${className}`}>
      <button
        ref={triggerRef}
        type="button"
        aria-label={`${t("help.label")}: ${title}`}
        aria-describedby={open ? tooltipId : undefined}
        aria-expanded={open}
        onMouseEnter={() => {
          computePosition();
          setOpen(true);
        }}
        onMouseLeave={() => {
          if (!pinned) setOpen(false);
        }}
        onFocus={() => {
          computePosition();
          setOpen(true);
        }}
        onBlur={() => {
          if (!pinned) setOpen(false);
        }}
        onClick={(e) => {
          e.stopPropagation();
          e.preventDefault();
          const next = !pinned;
          setPinned(next);
          setOpen(next);
          if (next) computePosition();
        }}
        className="inline-flex items-center justify-center rounded-full opacity-70 hover:opacity-100 focus:opacity-100 cursor-pointer transition-opacity p-0.5"
        style={{ color: "var(--ec-accent)" }}
      >
        <HelpCircle size={size} />
      </button>

      {popoverNode &&
        (typeof document !== "undefined" && document.body
          ? createPortal(popoverNode, document.body)
          : popoverNode)}
    </span>
  );
};
