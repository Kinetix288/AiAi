import spark from "../../src-tauri/icons/32x32.png"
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

const states = {
  sleeping: "Sleeping", loading: "Loading", ready: "Ready",
  generating: "Generating", error: "Error",
} as const;

export function TitleBar({
  status,
  host,
  port,
  loadingElapsedSec,
  busy,
  onOpenWebUi,
}: TitleBarProps) {
  const appWindow = getCurrentWindow();
  return (
    <header className="titlebar" data-tauri-drag-region>
      <div className="brand" data-tauri-drag-region onDoubleClick={() => appWindow.toggleMaximize()}>
        <img src={spark} alt="" width={26} height={26} className="pointer-events-none"/>
        AiAi
      </div>
      <div className="drag-space" data-tauri-drag-region onDoubleClick={() => appWindow.toggleMaximize()}/>
      <div className="status" role="status" data-state={status} title={host + ":" + port}>
        <i/>{states[status]}{status === "loading" && " · " + loadingElapsedSec.toFixed(1) + "s"}
      </div>
      <div className="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          onClick={onOpenWebUi}
          disabled={busy}
          className="chat-action"
        >
          <ExternalLink className="w-3.5 h-3.5 text-[var(--secondary)]" />
          Open Chat
        </button>

        <button
          type="button"
          onClick={() => appWindow.minimize()}
          title="Minimize"
          aria-label="Minimize window"
          className="w-9 h-[30px] rounded-lg hover:bg-[var(--panel)] text-[var(--secondary)] hover:text-[var(--ink)] inline-flex items-center justify-center cursor-pointer transition-colors"
        >
          <Minus className="w-4 h-4" />
        </button>

        <button
          type="button"
          onClick={() => appWindow.close()}
          title="Close to tray"
          aria-label="Close to tray"
          className="w-9 h-[30px] rounded-lg hover:bg-[var(--danger)] text-[var(--secondary)] hover:text-white inline-flex items-center justify-center cursor-pointer transition-colors"
        >
          <X className="w-4 h-4" />
        </button>
      </div>
    </header>
  );
}
