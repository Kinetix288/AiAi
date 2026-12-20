import { useEffect, useMemo, useRef, useState } from "react";
import { Bug, Check, FolderOpen, Trash2 } from "lucide-react";

interface LogsTabProps {
  logStream: "err" | "out";
  onChangeStream: (stream: "err" | "out") => void;
  logPath: string;
  logContent: string;
  onClearView: () => void;
  onOpenLogsFolder: () => void;
  onCopyDebugSummary: () => void;
  copiedDebug: boolean;
}

const ERR_RE = /\b(error|err|fatal|fail|failed|oom|panic|exception|cuda_error|hip_error)\b/i;
const WARN_RE = /\b(warn|warning|deprecated)\b/i;

export function LogsTab({
  logStream,
  onChangeStream,
  logPath,
  logContent,
  onClearView,
  onOpenLogsFolder,
  onCopyDebugSummary,
  copiedDebug,
}: LogsTabProps) {
  const [autoScroll, setAutoScroll] = useState(true);
  const endRef = useRef<HTMLDivElement | null>(null);

  const lines = useMemo(() => {
    if (!logContent) return [];
    const split = logContent.split(/\r?\n/);
    if (split.length > 0 && split[split.length - 1] === "") {
      split.pop();
    }
    return split;
  }, [logContent]);

  useEffect(() => {
    if (autoScroll && endRef.current) {
      endRef.current.scrollIntoView({ behavior: "auto" });
    }
  }, [lines.length, autoScroll]);

  return (
    <div className="h-full flex flex-col gap-4">
      {/* Control Strip */}
      <div className="bg-[#1A1C21] border border-[#262930] rounded-[3px] px-4 py-3 flex flex-wrap items-center justify-between gap-3 shrink-0">
        <div className="flex flex-wrap items-center gap-4 min-w-0">
          {/* Segmented Rocker Switch */}
          <div className="inline-flex bg-[#0B0C0E] p-1 border border-[#262930] rounded-[3px]">
            <button
              type="button"
              onClick={() => onChangeStream("err")}
              className={`h-[34px] px-4 rounded-[2px] text-[13px] font-mono font-semibold uppercase tracking-[0.06em] cursor-pointer transition-colors ${
                logStream === "err"
                  ? "bg-[#FF4D1A] text-[#0B0C0E]"
                  : "text-[#9AA1AE] hover:text-[#F2F4F8]"
              }`}
            >
              STDERR
            </button>
            <button
              type="button"
              onClick={() => onChangeStream("out")}
              className={`h-[34px] px-4 rounded-[2px] text-[13px] font-mono font-semibold uppercase tracking-[0.06em] cursor-pointer transition-colors ${
                logStream === "out"
                  ? "bg-[#FF4D1A] text-[#0B0C0E]"
                  : "text-[#9AA1AE] hover:text-[#F2F4F8]"
              }`}
            >
              STDOUT
            </button>
          </div>

          <span className="text-[13px] font-mono text-[#9AA1AE] truncate max-w-[420px]">
            {logPath || "No active run log"}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={() => setAutoScroll((v) => !v)}
            className={`h-[38px] px-3.5 rounded-[3px] border text-[13px] font-medium cursor-pointer transition-colors ${
              autoScroll
                ? "bg-[#2ED573]/15 border-[#2ED573]/50 text-[#2ED573]"
                : "bg-[#121316] border-[#262930] text-[#9AA1AE] hover:border-[#343842] hover:text-[#F2F4F8]"
            }`}
          >
            Auto-Scroll: {autoScroll ? "ON" : "OFF"}
          </button>

          <button
            type="button"
            onClick={onClearView}
            className="h-[38px] px-3.5 rounded-[3px] bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
          >
            <Trash2 className="w-3.5 h-3.5 text-[#9AA1AE]" />
            Clear View
          </button>

          <button
            type="button"
            onClick={onOpenLogsFolder}
            className="h-[38px] px-3.5 rounded-[3px] bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
          >
            <FolderOpen className="w-3.5 h-3.5 text-[#9AA1AE]" />
            Open Folder
          </button>

          <button
            type="button"
            onClick={onCopyDebugSummary}
            className="h-[38px] px-3.5 rounded-[3px] bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
          >
            {copiedDebug ? (
              <>
                <Check className="w-3.5 h-3.5 text-[#2ED573]" />
                Copied Summary
              </>
            ) : (
              <>
                <Bug className="w-3.5 h-3.5 text-[#9AA1AE]" />
                Copy Debug Summary
              </>
            )}
          </button>
        </div>
      </div>

      {/* Recessed Terminal Well */}
      <div className="flex-1 min-h-0 bg-[#0B0C0E] border border-[#262930] rounded-[3px] overflow-y-auto p-4 font-mono text-[13px] leading-[1.6] select-text">
        {lines.length === 0 ? (
          <div className="text-[#5C6370] py-6">
            {logPath
              ? "Waiting for log output from llama-server.exe..."
              : "Start the server from Console to stream live logs here."}
          </div>
        ) : (
          <div className="flex flex-col">
            {lines.map((line, i) => {
              let lineClass = "text-[#D8DCE3]";
              if (ERR_RE.test(line)) {
                lineClass = "text-[#FF6B63]";
              } else if (WARN_RE.test(line)) {
                lineClass = "text-[#FFB020]";
              }
              return (
                <div
                  key={i}
                  className="flex items-start hover:bg-[#16181D] px-1 -mx-1"
                >
                  <span className="w-11 text-right pr-3.5 text-[#5C6370] select-none shrink-0 tabular-nums">
                    {i + 1}
                  </span>
                  <span className={`whitespace-pre-wrap break-words flex-1 ${lineClass}`}>
                    {line}
                  </span>
                </div>
              );
            })}
            <div ref={endRef} />
          </div>
        )}
      </div>
    </div>
  );
}
