import type { DxgiVramInfo } from "../types";

interface VramMeterProps {
  vram: DxgiVramInfo | null | undefined;
  isActive: boolean;
}

const GIB = 1024 * 1024 * 1024;
const SEGMENTS = 20;

export function VramMeter({ vram, isActive }: VramMeterProps) {
  const totalBytes = vram ? vram.dedicated_bytes || vram.budget_bytes : 20 * GIB;
  const totalGiB = totalBytes > 0 ? totalBytes / GIB : 20;
  const usedGiB = isActive && vram ? Math.max(0, vram.used_bytes / GIB) : 0;

  const litCount =
    isActive && vram && totalGiB > 0
      ? Math.min(SEGMENTS, Math.max(0, Math.round((usedGiB / totalGiB) * SEGMENTS)))
      : 0;

  const adapterLabel = (vram?.adapter_name || "AMD Radeon RX 7900 XT").toUpperCase();

  return (
    <section className="bg-[#0B0C0E] border border-[#262930] rounded-lg p-5">
      <div className="flex flex-wrap items-baseline justify-between gap-3">
        <div className="flex items-center gap-3 min-w-0">
          <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE] truncate">
            VRAM POOL — {adapterLabel}
          </h2>
        </div>

        <div className="font-mono tabular-nums leading-none shrink-0">
          {!isActive ? (
            <>
              <span className="text-[26px] font-bold text-[#646B7A]">0.0</span>
              <span className="text-[15px] text-[#5C6370] ml-1.5">
                / 20.0 GiB (SLEEPING)
              </span>
            </>
          ) : vram ? (
            <>
              <span className="text-[28px] font-bold text-[#F2F4F8]">
                {usedGiB.toFixed(1)}
              </span>
              <span className="text-[15px] text-[#9AA1AE] ml-1.5">
                / {totalGiB.toFixed(1)} GiB
              </span>
            </>
          ) : (
            <span className="text-[15px] font-semibold text-[#9AA1AE]">
              DXGI VRAM UNAVAILABLE
            </span>
          )}
        </div>
      </div>

      {/* 20 Discrete 1 GiB LED Blocks */}
      <div
        className="grid gap-1.5 mt-4"
        style={{ gridTemplateColumns: `repeat(${SEGMENTS}, minmax(0, 1fr))` }}
      >
        {Array.from({ length: SEGMENTS }, (_, idx) => {
          const seg = idx + 1;
          const isLit = seg <= litCount;
          let colorClass = "bg-[#16181D] border-[#262930]";
          if (isLit) {
            if (seg <= 15) {
              colorClass = "bg-[#2ED573] border-[#2ED573]";
            } else if (seg <= 18) {
              colorClass = "bg-[#FFB020] border-[#FFB020]";
            } else {
              colorClass = "bg-[var(--accent)] border-[var(--accent)]";
            }
          }
          return (
            <div
              key={seg}
              title={`Segment ${seg} (${((seg / SEGMENTS) * totalGiB).toFixed(1)} GiB)`}
              className={`h-7 rounded-lg border transition-colors duration-300 ${colorClass}`}
            />
          );
        })}
      </div>

      {/* Ruler Scale */}
      <div className="mt-2.5 flex items-center justify-between text-[12px] font-mono text-[#5C6370] tabular-nums">
        <span>0 GiB</span>
        <span>5 GiB</span>
        <span>10 GiB</span>
        <span>15 GiB</span>
        <span className="text-[#9AA1AE]">
          {totalGiB.toFixed(0)} GiB
        </span>
      </div>
    </section>
  );
}
