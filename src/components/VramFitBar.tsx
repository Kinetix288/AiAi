import { AlertTriangle, CheckCircle2, Sparkles } from "lucide-react";
import type { VramEstimate } from "../types";

interface VramFitBarProps {
  estimate: VramEstimate | null;
  onFitContext?: (recommendedCtx: number) => void;
  fitLabel?: string;
  compact?: boolean;
}

const STATUS_META = {
  fit: {
    label: "FIT",
    badge: "bg-[#2ED573]/15 text-[#2ED573] border-[#2ED573]/40",
    border: "border-[#262930]",
  },
  tight: {
    label: "TIGHT",
    badge: "bg-[#FFB020]/15 text-[#FFB020] border-[#FFB020]/40",
    border: "border-[#FFB020]/35",
  },
  overflow: {
    label: "OVERFLOW",
    badge: "bg-[#FF3B30]/15 text-[#FF6B63] border-[#FF3B30]/45",
    border: "border-[#FF3B30]/45",
  },
} as const;

function fmtGb(mb: number): string {
  return (mb / 1024).toFixed(1);
}

export function VramFitBar({
  estimate,
  onFitContext,
  fitLabel = "Fit Context to VRAM",
  compact = false,
}: VramFitBarProps) {
  if (!estimate) return null;

  const meta = STATUS_META[estimate.status];
  const ceiling = Math.max(estimate.ceiling_mb, 1);
  const scaleMax = Math.max(ceiling, estimate.total_mb);

  const weightsPct = (estimate.weights_mb / scaleMax) * 100;
  const mmprojPct = (estimate.mmproj_mb / scaleMax) * 100;
  const kvPct = (estimate.kv_cache_mb / scaleMax) * 100;
  const overheadPct = (estimate.overhead_mb / scaleMax) * 100;
  const ceilingMarkerPct = (ceiling / scaleMax) * 100;
  const fitThresholdPct = ((ceiling * 0.85) / scaleMax) * 100;

  const headroomGb = fmtGb(Math.abs(estimate.headroom_mb));
  const headroomText =
    estimate.headroom_mb >= 0
      ? `${headroomGb} GB headroom`
      : `${headroomGb} GB over ceiling`;

  const showFitButton =
    (estimate.status === "tight" || estimate.status === "overflow") &&
    estimate.recommended_context !== null &&
    onFitContext !== undefined;

  return (
    <div
      className={`rounded-lg bg-[#0B0C0E] border ${meta.border} ${
        compact ? "px-3.5 py-2.5" : "px-4 py-3"
      } flex flex-col gap-2`}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <span
            className={`inline-flex items-center gap-1 px-2 py-0.5 rounded text-[11px] font-bold tracking-[0.06em] border ${meta.badge}`}
          >
            {estimate.status === "fit" ? (
              <CheckCircle2 className="w-3 h-3" />
            ) : (
              <AlertTriangle className="w-3 h-3" />
            )}
            {meta.label}
          </span>
          <span
            className="px-1.5 py-0.5 rounded text-[10px] font-mono uppercase tracking-[0.04em] bg-[#16181D] border border-[#262930] text-[#9AA1AE]"
            title={
              estimate.source === "gguf_exact"
                ? "Exact per-layer KV math from GGUF metadata header"
                : "Heuristic VRAM estimate (GGUF header unavailable)"
            }
          >
            {estimate.source === "gguf_exact" ? "GGUF" : "EST"}
          </span>
          <span className="text-[12px] font-mono text-[#D1D5DB] tabular-nums">
            {fmtGb(estimate.total_mb)} / {fmtGb(ceiling)} GB ·{" "}
            <span
              className={
                estimate.headroom_mb < 0
                  ? "text-[#FF6B63]"
                  : estimate.status === "tight"
                  ? "text-[#FFB020]"
                  : "text-[#9AA1AE]"
              }
            >
              {headroomText}
            </span>
          </span>
        </div>

        <div className="flex items-center gap-2">
          <span className="text-[11px] font-mono text-[#646B7A] tabular-nums">
            W {fmtGb(estimate.weights_mb)}
            {estimate.mmproj_mb > 0 ? ` + V ${fmtGb(estimate.mmproj_mb)}` : ""} + KV{" "}
            {fmtGb(estimate.kv_cache_mb)} + OH {fmtGb(estimate.overhead_mb)} GB
          </span>
          {showFitButton && (
            <button
              type="button"
              onClick={() => onFitContext!(estimate.recommended_context!)}
              className="h-[28px] px-2.5 rounded-md bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer shrink-0 active:translate-y-[1px]"
              title={`Snap -c to ${estimate.recommended_context}`}
            >
              <Sparkles className="w-3 h-3" />
              {fitLabel}
            </button>
          )}
        </div>
      </div>

      {/* Segmented horizontal bar */}
      <div className="relative h-2.5 w-full rounded-full bg-[#16181D] overflow-hidden flex">
        {weightsPct > 0 && (
          <div
            className="h-full bg-[#0A84FF] transition-all duration-200"
            style={{ width: `${weightsPct}%` }}
            title={`Weights: ${fmtGb(estimate.weights_mb)} GB (-ngl ${estimate.ngl})`}
          />
        )}
        {mmprojPct > 0 && (
          <div
            className="h-full bg-[#BF5AF2] transition-all duration-200"
            style={{ width: `${mmprojPct}%` }}
            title={`Vision projector: ${fmtGb(estimate.mmproj_mb)} GB`}
          />
        )}
        {kvPct > 0 && (
          <div
            className="h-full bg-[#FFB020] transition-all duration-200"
            style={{ width: `${kvPct}%` }}
            title={`KV Cache (${estimate.context_size} ctx, ${estimate.ctk}/${estimate.ctv}): ${fmtGb(estimate.kv_cache_mb)} GB`}
          />
        )}
        {overheadPct > 0 && (
          <div
            className="h-full bg-[#4B5563] transition-all duration-200"
            style={{ width: `${overheadPct}%` }}
            title={`ROCm overhead: ${fmtGb(estimate.overhead_mb)} GB`}
          />
        )}
        {/* 85% fit threshold tick */}
        <div
          className="absolute top-0 bottom-0 w-px bg-[#2ED573]/70 pointer-events-none"
          style={{ left: `${fitThresholdPct}%` }}
          title={`Fit threshold (85%): ${fmtGb(ceiling * 0.85)} GB`}
        />
        {/* 100% ceiling tick if overflowing */}
        {estimate.status === "overflow" && (
          <div
            className="absolute top-0 bottom-0 w-0.5 bg-[#FF3B30] pointer-events-none"
            style={{ left: `${ceilingMarkerPct}%` }}
            title={`GPU Ceiling: ${fmtGb(ceiling)} GB`}
          />
        )}
      </div>

      {estimate.context_warning && (
        <div className="text-[11.5px] text-[#FFB020] leading-snug flex items-center gap-1.5">
          <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
          <span>{estimate.context_warning}</span>
        </div>
      )}
      {estimate.advice && (
        <div className="text-[11.5px] text-[#9AA1AE] leading-snug">
          {estimate.advice}
        </div>
      )}
    </div>
  );
}
