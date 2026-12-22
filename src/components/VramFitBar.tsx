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
    badge: "bg-[var(--good)]/15 text-[var(--good)] border-[var(--good)]/40",
    border: "border-[var(--line)]",
  },
  tight: {
    label: "TIGHT",
    badge: "bg-[var(--warn)]/15 text-[var(--warn)] border-[var(--warn)]/40",
    border: "border-[var(--warn)]/35",
  },
  overflow: {
    label: "OVERFLOW",
    badge: "bg-[var(--danger)]/15 text-[var(--danger)] border-[var(--danger)]/45",
    border: "border-[var(--danger)]/45",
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
      className={`fit-panel rounded-lg bg-[var(--well)] border ${meta.border} ${
        compact ? "px-3.5 py-2.5" : "px-4 py-3"
      } flex flex-col gap-2`}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center flex-wrap gap-2 min-w-0"><h2>Estimated VRAM</h2>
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
            className="px-1.5 py-0.5 rounded text-[10px] bg-[var(--track)] border border-[var(--line)] text-[var(--secondary)]"
            title={
              estimate.source === "gguf_exact"
                ? "Exact per-layer KV math from GGUF metadata header"
                : "Heuristic VRAM estimate (GGUF header unavailable)"
            }
          >
            {estimate.source === "gguf_exact" ? "GGUF" : "EST"}
          </span>
          <span className="text-[12px] text-[var(--body)] tabular-nums">
            {fmtGb(estimate.total_mb)} / {fmtGb(ceiling)} GB ·{" "}
            <span
              className={
                estimate.headroom_mb < 0
                  ? "text-[var(--danger)]"
                  : estimate.status === "tight"
                  ? "text-[var(--warn)]"
                  : "text-[var(--secondary)]"
              }
            >
              {headroomText}
            </span>
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <span className="metric text-[12px] text-[var(--secondary)]">
            Weights {fmtGb(estimate.weights_mb)}
            {estimate.mmproj_mb > 0 && " · Vision " + fmtGb(estimate.mmproj_mb)}
            {" · KV "}{estimate.ram_kv_mb ? fmtGb(estimate.ram_kv_mb)+" GB in RAM" : fmtGb(estimate.kv_cache_mb)} · Runtime {fmtGb(estimate.overhead_mb)} GB
          </span>
          {showFitButton && (
            <button
              type="button"
              onClick={() => onFitContext!(estimate.recommended_context!)}
              className="h-[28px] px-2.5 rounded-md bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer shrink-0 active:translate-y-[1px]"
              title={`Snap -c to ${estimate.recommended_context}`}
            >
              <Sparkles className="w-3 h-3" />
              {fitLabel}
            </button>
          )}
        </div>
      </div>

      {/* Segmented horizontal bar */}
      <div className="relative h-1.5 w-full rounded-full bg-[var(--track)] overflow-hidden flex">
        {weightsPct > 0 && (
          <div
            className="h-full bg-[var(--accent)] transition-all duration-200"
            style={{ width: `${weightsPct}%` }}
            title={`Weights: ${fmtGb(estimate.weights_mb)} GB (-ngl ${estimate.ngl})`}
          />
        )}
        {mmprojPct > 0 && (
          <div
            className="h-full bg-[var(--vision)] transition-all duration-200"
            style={{ width: `${mmprojPct}%` }}
            title={`Vision projector: ${fmtGb(estimate.mmproj_mb)} GB`}
          />
        )}
        {kvPct > 0 && (
          <div
            className="h-full bg-[var(--kv)] transition-all duration-200"
            style={{ width: `${kvPct}%` }}
            title={`KV Cache (${estimate.context_size} ctx, ${estimate.ctk}/${estimate.ctv}): ${fmtGb(estimate.kv_cache_mb)} GB`}
          />
        )}
        {overheadPct > 0 && (
          <div
            className="h-full bg-[var(--overhead)] transition-all duration-200"
            style={{ width: `${overheadPct}%` }}
            title={`ROCm overhead: ${fmtGb(estimate.overhead_mb)} GB`}
          />
        )}
        {/* 85% fit threshold tick */}
        <div
          className="absolute top-0 bottom-0 w-px bg-[var(--ink)]/70 pointer-events-none"
          style={{ left: `${fitThresholdPct}%` }}
          title={`Fit threshold (85%): ${fmtGb(ceiling * 0.85)} GB`}
        />
        {/* 100% ceiling tick if overflowing */}
        {estimate.status === "overflow" && (
          <div
            className="absolute top-0 bottom-0 w-0.5 bg-[var(--danger)] pointer-events-none"
            style={{ left: `${ceilingMarkerPct}%` }}
            title={`GPU Ceiling: ${fmtGb(ceiling)} GB`}
          />
        )}
      </div>

      {estimate.context_warning && (
        <div className="text-[11.5px] text-[var(--warn)] leading-snug flex items-center gap-1.5">
          <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
          <span>{estimate.context_warning}</span>
        </div>
      )}
      {estimate.advice && (
        <div className="text-[11.5px] text-[var(--secondary)] leading-snug">
          {estimate.advice}
        </div>
      )}
    </div>
  );
}
