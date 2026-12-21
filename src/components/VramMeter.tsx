import type { DxgiVramInfo } from "../types";

interface VramMeterProps {
  vram: DxgiVramInfo | null | undefined;
  isActive: boolean;
}

const GIB = 1024 * 1024 * 1024;

export function VramMeter({ vram, isActive }: VramMeterProps) {
  const capacity = vram?.dedicated_bytes || vram?.budget_bytes;
  const used = isActive && vram ? Math.max(0, vram.used_bytes) : null;
  return (
    <section className="gpu">
      <div>
        <h2>GPU memory</h2>
        <span>{vram?.adapter_name || (isActive ? "Waiting for GPU data" : "Server inactive")}</span>
      </div>
      {used !== null && capacity ? (
        <div className="gpu-usage">
          <span className="metric">{(used / GIB).toFixed(1)} / {(capacity / GIB).toFixed(1)} GiB</span>
          <progress aria-label="GPU memory in use" value={used} max={capacity} />
        </div>
      ) : <span>{isActive ? "Unavailable" : "Usage shown after launch"}</span>}
    </section>
  );
}
