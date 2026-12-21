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
    <details open className="disclosure logs-view"><summary>Server output</summary>
      {/* Control Strip */}
      <div className="bg-[var(--panel)] border border-[var(--line)] rounded-lg px-4 py-3 flex flex-wrap items-center justify-between gap-3 shrink-0">
        <div className="flex flex-wrap items-center gap-4 min-w-0">
          {/* Segmented Rocker Switch */}
          <div className="inline-flex bg-[var(--well)] p-1 border border-[var(--line)] rounded-lg">
            <button
              type="button"
              onClick={() => onChangeStream("err")}
              className={`h-[34px] px-4 rounded-lg text-[13px] font-semibold cursor-pointer transition-colors ${
                logStream === "err"
                  ? "bg-[var(--accent)] text-[var(--well)]"
                  : "text-[var(--secondary)] hover:text-[var(--ink)]"
              }`}
            >
              STDERR
            </button>
            <button
              type="button"
              onClick={() => onChangeStream("out")}
              className={`h-[34px] px-4 rounded-lg text-[13px] font-semibold cursor-pointer transition-colors ${
                logStream === "out"
                  ? "bg-[var(--accent)] text-[var(--well)]"
                  : "text-[var(--secondary)] hover:text-[var(--ink)]"
              }`}
            >
              STDOUT
            </button>
          </div>

          <span className="text-[13px] text-[var(--secondary)] truncate max-w-[420px]">
            {logPath || "No active run log"}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={() => setAutoScroll((v) => !v)}
            className={`h-[38px] px-3.5 rounded-lg border text-[13px] font-medium cursor-pointer transition-colors ${
              autoScroll
                ? "bg-[var(--accent)]/15 border-[var(--accent)]/50 text-[var(--accent)]"
                : "bg-[var(--canvas)] border-[var(--line)] text-[var(--secondary)] hover:border-[var(--edge)] hover:text-[var(--ink)]"
            }`}
          >
            Auto-scroll {autoScroll ? "on" : "off"}
          </button>

          <button
            type="button"
            onClick={onClearView}
            className="h-[38px] px-3.5 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer"
          >
            <Trash2 className="w-3.5 h-3.5 text-[var(--secondary)]" />
            Clear View
          </button>

          <button
            type="button"
            onClick={onOpenLogsFolder}
            className="h-[38px] px-3.5 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer"
          >
            <FolderOpen className="w-3.5 h-3.5 text-[var(--secondary)]" />
            Open Folder
          </button>

          <button
            type="button"
            onClick={onCopyDebugSummary}
            className="h-[38px] px-3.5 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer"
          >
            {copiedDebug ? (
              <>
                <Check className="w-3.5 h-3.5 text-[var(--accent)]" />
                Copied Summary
              </>
            ) : (
              <>
                <Bug className="w-3.5 h-3.5 text-[var(--secondary)]" />
                Copy Debug Summary
              </>
            )}
          </button>
        </div>
      </div>

      {/* Recessed Terminal Well */}
      <div className="flex-1 min-h-0 bg-[var(--well)] border border-[var(--line)] rounded-lg overflow-y-auto p-4 text-[13px] leading-[1.6] select-text">
        {lines.length === 0 ? (
          <div className="text-[var(--muted)] py-6">
            {logPath
              ? "Waiting for log output from llama-server.exe..."
              : "Launch a model from Dashboard to stream live logs here."}
          </div>
        ) : (
          <div className="flex flex-col">
            {lines.map((line, i) => {
              let lineClass = "text-[var(--body)]";
              if (ERR_RE.test(line)) {
                lineClass = "text-[var(--danger)]";
              } else if (WARN_RE.test(line)) {
                lineClass = "text-[var(--warn)]";
              }
              return (
                <div
                  key={i}
                  className="flex items-start hover:bg-[var(--track)] px-1 -mx-1"
                >
                  <span className="w-11 text-right pr-3.5 text-[var(--muted)] select-none shrink-0 tabular-nums">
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
    </details>
  );
}
