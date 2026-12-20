interface SparklineProps {
  samples: number[];
  active: boolean;
}

export function Sparkline({ samples, active }: SparklineProps) {
  const width = 360;
  const height = 76;
  const padTop = 8;
  const padBottom = 8;
  const innerH = height - padTop - padBottom;

  // Guard 3: filter finite non-negative numbers only; render flat baseline on < 2 or all-zero
  const clean = samples.filter((n) => Number.isFinite(n) && n >= 0);
  const maxVal = clean.length > 0 ? Math.max(...clean) : 0;
  const hasTrace = clean.length >= 2 && maxVal > 0;

  let points = "";
  let yMax = 0;
  let lastY = height - padBottom;
  let lastX = width;

  if (hasTrace) {
    yMax = Math.max(maxVal * 1.15, 10);
    const stepX = width / (clean.length - 1);
    points = clean
      .map((val, idx) => {
        const x = idx * stepX;
        const ratio = Math.min(1, Math.max(0, val / yMax));
        const y = padTop + (1 - ratio) * innerH;
        if (idx === clean.length - 1) {
          lastX = x;
          lastY = y;
        }
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");
  }

  return (
    <div className="mt-auto">
      <div className="flex items-center justify-between text-[12px] font-mono text-[#9AA1AE] mb-1.5 tabular-nums">
        <span className="uppercase tracking-[0.08em] font-semibold">
          TOK/S TRACE ({Math.min(clean.length, 30)}/30)
        </span>
        <span className="text-[#5C6370]">
          {hasTrace ? `PEAK ${maxVal.toFixed(1)}` : "FLATLINE"}
        </span>
      </div>

      <div className="relative bg-[#121316] border border-[#262930] rounded-lg overflow-hidden">
        <svg
          viewBox={`0 0 ${width} ${height}`}
          className="w-full h-[76px] block"
          preserveAspectRatio="none"
          aria-label="Live tokens per second sparkline"
        >
          {/* Subtle oscilloscope gridlines */}
          <line
            x1="0"
            y1={padTop}
            x2={width}
            y2={padTop}
            stroke="#262930"
            strokeWidth="1"
            strokeDasharray="3 4"
          />
          <line
            x1="0"
            y1={padTop + innerH / 2}
            x2={width}
            y2={padTop + innerH / 2}
            stroke="#262930"
            strokeWidth="1"
            strokeDasharray="3 4"
          />
          <line
            x1="0"
            y1={height - padBottom}
            x2={width}
            y2={height - padBottom}
            stroke="#262930"
            strokeWidth="1"
          />

          {hasTrace ? (
            <>
              <polyline
                fill="none"
                stroke="var(--accent)"
                strokeWidth="2"
                strokeLinejoin="miter"
                points={points}
              />
              <rect
                x={Math.max(0, lastX - 3)}
                y={Math.max(0, lastY - 3)}
                width="6"
                height="6"
                fill="var(--accent)"
              />
            </>
          ) : (
            <line
              x1="0"
              y1={height - padBottom}
              x2={width}
              y2={height - padBottom}
              stroke="#343842"
              strokeWidth="2"
            />
          )}
        </svg>

        {!hasTrace && (
          <div className="absolute inset-0 flex items-center justify-center pointer-events-none">
            <span className="text-[12px] font-mono uppercase tracking-[0.1em] text-[#5C6370]">
              {active ? "AWAITING LIVE SAMPLES" : "SERVER SLEEPING"}
            </span>
          </div>
        )}
      </div>
    </div>
  );
}
