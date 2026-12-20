import { getCurrentWindow } from "@tauri-apps/api/window";
import { ExternalLink, Minus, X } from "lucide-react";
import type { ServerStateKind } from "../types";

interface TitleBarProps {
  status: ServerStateKind;
  host: string;
  port: number;
  loadingElapsedSec: number;
  busy: boolean;
  onOpenWebUi: () => void;
}

const LED_META: Record<ServerStateKind, { color: string; label: string }> = {
  sleeping: { color: "#646B7A", label: "SLEEPING" },
  loading: { color: "#FFB020", label: "LOADING" },
  ready: { color: "#2ED573", label: "READY" },
  generating: { color: "#38BDF8", label: "GENERATING" },
  error: { color: "#FF3B30", label: "FAULT" },
};

export function TitleBar({
  status,
  host,
  port,
  loadingElapsedSec,
  busy,
  onOpenWebUi,
}: TitleBarProps) {
  const led = LED_META[status];
  const appWindow = getCurrentWindow();

  let statusReadout = `${led.label} · ${host}:${port}`;
  if (status === "sleeping") {
    statusReadout = "SLEEPING · 0.0 GiB";
  } else if (status === "loading") {
    statusReadout = `LOADING · ${loadingElapsedSec.toFixed(1)}s`;
  } else if (status === "error") {
    statusReadout = "FAULT · CHECK BANNER";
  }

  return (
    <header className="h-[42px] bg-[#0B0C0E] border-b border-[#262930] px-4 flex items-center gap-3 shrink-0 select-none">
      {/* Left Brand Strip — draggable */}
      <div
        data-tauri-drag-region
        onDoubleClick={() => appWindow.toggleMaximize()}
        className="flex items-center gap-3 shrink-0 h-full cursor-default"
      >
        <span
          data-tauri-drag-region
          className="text-[15px] font-bold tracking-[0.16em] text-[#F2F4F8]"
        >
          AIAI
        </span>
        <span className="h-4 w-px bg-[#262930]" />
        <span
          data-tauri-drag-region
          className="text-[12px] font-mono font-semibold uppercase tracking-[0.08em] text-[#9AA1AE]"
        >
          RX 7900 XT // ROCM0
        </span>
      </div>

      {/* Left Spacer — draggable */}
      <div
        data-tauri-drag-region
        onDoubleClick={() => appWindow.toggleMaximize()}
        className="flex-1 h-full"
      />

      {/* Center Status Strip — draggable */}
      <div
        data-tauri-drag-region
        onDoubleClick={() => appWindow.toggleMaximize()}
        className="flex items-center gap-2.5 h-full px-3 shrink-0"
      >
        <span
          data-tauri-drag-region
          className={`w-2.5 h-2.5 rounded-full shrink-0 ${
            status === "loading" || status === "generating"
              ? "animate-pulse"
              : ""
          }`}
          style={{ backgroundColor: led.color }}
        />
        <span
          data-tauri-drag-region
          className="text-[13px] font-mono font-semibold tracking-[0.06em] tabular-nums text-[#F2F4F8]"
        >
          {statusReadout}
        </span>
      </div>

      {/* Right Spacer — draggable */}
      <div
        data-tauri-drag-region
        onDoubleClick={() => appWindow.toggleMaximize()}
        className="flex-1 h-full"
      />

      {/* Right Interactive Controls — NEVER wrapped in data-tauri-drag-region */}
      <div className="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          onClick={onOpenWebUi}
          disabled={busy}
          className="h-[30px] px-3 rounded-[3px] bg-[#1A1C21] border border-[#262930] hover:border-[#343842] hover:bg-[#22252C] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50 active:translate-y-[1px] transition-colors"
        >
          <ExternalLink className="w-3.5 h-3.5 text-[#9AA1AE]" />
          Open Chat
        </button>

        <button
          type="button"
          onClick={() => appWindow.minimize()}
          title="Minimize"
          aria-label="Minimize window"
          className="w-9 h-[30px] rounded-[3px] hover:bg-[#1A1C21] text-[#9AA1AE] hover:text-[#F2F4F8] inline-flex items-center justify-center cursor-pointer transition-colors"
        >
          <Minus className="w-4 h-4" />
        </button>

        <button
          type="button"
          onClick={() => appWindow.close()}
          title="Close to Tray (0 MB WebView2 RAM)"
          aria-label="Close to tray"
          className="w-9 h-[30px] rounded-[3px] hover:bg-[#FF3B30] text-[#9AA1AE] hover:text-white inline-flex items-center justify-center cursor-pointer transition-colors"
        >
          <X className="w-4 h-4" />
        </button>
      </div>
    </header>
  );
}
