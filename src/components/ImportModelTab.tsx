import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  Search,
  Trash2,
  XCircle,
} from "lucide-react";
import type {
  HfImportProgress,
  HfQuantEntry,
  HfRepoInspection,
  VramFit,
} from "../types";

interface ImportModelTabProps {
  importing: boolean;
  onError: (msg: string) => void;
}

const FIT_BADGE: Record<VramFit, string> = {
  comfortable: "bg-[#2ED573]/12 text-[#2ED573] border-[#2ED573]/40",
  tight: "bg-[#FFB020]/12 text-[#FFB020] border-[#FFB020]/40",
  needs_mmap: "bg-[#FF3B30]/12 text-[#FF6B63] border-[#FF3B30]/40",
};

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
}

function formatEta(secs: number | null): string {
  if (secs == null || secs <= 0) return "—";
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

export function ImportModelTab({ importing, onError }: ImportModelTabProps) {
  const [repoInput, setRepoInput] = useState("");
  const [inspecting, setInspecting] = useState(false);
  const [inspection, setInspection] = useState<HfRepoInspection | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [customSlug, setCustomSlug] = useState("");
  const [progress, setProgress] = useState<HfImportProgress | null>(null);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    listen<HfImportProgress>("hf-import-progress", (ev) => {
      if (active) setProgress(ev.payload);
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });
    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, []);

  const selectedQuant: HfQuantEntry | null =
    inspection?.quants.find((q) => q.id === selectedId) ?? null;

  const requiredBytes = selectedQuant
    ? Math.ceil(
        selectedQuant.total_bytes * (inspection?.required_multiplier ?? 1.2)
      )
    : 0;
  const lowDisk =
    inspection != null &&
    selectedQuant != null &&
    inspection.free_bytes > 0 &&
    inspection.free_bytes < requiredBytes;

  async function handleInspect() {
    if (!repoInput.trim()) return;
    setInspecting(true);
    try {
      const res = await invoke<HfRepoInspection>("inspect_hf_repo", {
        repoInput: repoInput.trim(),
      });
      setInspection(res);
      const first = res.quants[0] ?? null;
      setSelectedId(first?.id ?? null);
      setCustomSlug(first?.suggested_slug ?? "");
    } catch (err) {
      onError(String(err));
    } finally {
      setInspecting(false);
    }
  }

  async function handleStartImport() {
    if (!inspection || !selectedQuant) return;
    setProgress(null);
    try {
      await invoke("start_hf_import", {
        repoId: inspection.repo_id,
        quant: selectedQuant,
        customSlug: customSlug.trim() || null,
      });
    } catch (err) {
      onError(String(err));
    }
  }

  async function handleCancel(cleanupParts: boolean) {
    try {
      await invoke("cancel_hf_import", { cleanupParts });
    } catch (err) {
      onError(String(err));
    }
  }

  return (
    <div className="flex flex-col gap-5">
      {/* Repo Inspector Card */}
      <section className="bg-[#1A1C21] border border-[#262930] rounded-[3px] p-6">
        <div className="flex flex-wrap items-center justify-between gap-2 mb-3">
          <div>
            <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
              HUGGING FACE MODEL IMPORTER
            </h2>
            <p className="text-[14px] text-[#9AA1AE] mt-1">
              Paste a Hugging Face repo ID or URL to inspect quantized GGUF
              files, check VRAM fit, and download with automatic resume and
              SHA-256 verification.
            </p>
          </div>
          {inspection && (
            <span className="text-[13px] font-mono font-semibold text-[#F2F4F8] bg-[#0B0C0E] border border-[#262930] px-3 py-1.5 rounded-[3px] tabular-nums shrink-0">
              FREE: {formatGiB(inspection.free_bytes)}
            </span>
          )}
        </div>

        <div className="flex flex-wrap gap-3 mt-4">
          <input
            type="text"
            value={repoInput}
            onChange={(e) => setRepoInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !inspecting && !importing) {
                handleInspect();
              }
            }}
            placeholder="owner/repo or https://huggingface.co/owner/repo"
            disabled={importing}
            className="flex-1 min-w-[280px] h-[42px] rounded-[3px] bg-[#0B0C0E] border border-[#262930] px-4 text-[14px] font-mono text-[#F2F4F8] placeholder:text-[#5C6370] outline-none focus:border-[#FF4D1A]"
          />
          <button
            type="button"
            onClick={handleInspect}
            disabled={inspecting || importing || !repoInput.trim()}
            className="h-[42px] px-6 rounded-[3px] bg-[#FF4D1A] hover:bg-[#FF6033] text-[#0B0C0E] text-[14px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px] transition-colors"
          >
            <Search className="w-4 h-4" />
            {inspecting ? "Inspecting..." : "Inspect Repo"}
          </button>
        </div>
      </section>

      {/* Live Resumable Progress Well */}
      {(importing || progress) && progress && (
        <section className="bg-[#0B0C0E] border border-[#FF4D1A]/60 rounded-[3px] p-5">
          <div className="flex flex-wrap items-center justify-between gap-3 mb-3">
            <div className="flex items-center gap-2.5 text-[14px] font-medium text-[#F2F4F8] min-w-0">
              {progress.stage === "done" ? (
                <CheckCircle2 className="w-5 h-5 text-[#2ED573] shrink-0" />
              ) : (
                <Download className="w-5 h-5 text-[#FF4D1A] shrink-0" />
              )}
              <span className="truncate">{progress.message}</span>
            </div>
            <span className="text-[14px] font-mono font-semibold text-[#F2F4F8] tabular-nums shrink-0">
              {progress.percent}% ·{" "}
              {progress.speed_mbps > 0
                ? `${progress.speed_mbps.toFixed(1)} MB/s · `
                : ""}
              ETA {formatEta(progress.eta_secs)}
            </span>
          </div>

          <div className="h-3 rounded-[2px] bg-[#1A1C21] border border-[#262930] overflow-hidden">
            <div
              className={`h-full transition-all duration-300 ${
                progress.stage === "done" ? "bg-[#2ED573]" : "bg-[#FF4D1A]"
              }`}
              style={{ width: `${progress.percent}%` }}
            />
          </div>

          <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
            <span className="text-[13px] font-mono text-[#9AA1AE] tabular-nums">
              Shard {progress.shard_index}/{progress.shard_total} ·{" "}
              {formatGiB(progress.bytes_downloaded)} /{" "}
              {formatGiB(progress.total_bytes)}
            </span>

            {importing && (
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => handleCancel(false)}
                  className="h-[38px] px-4 rounded-[3px] bg-[#1A1C21] border border-[#343842] hover:border-[#5C6370] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
                >
                  <XCircle className="w-4 h-4 text-[#9AA1AE]" />
                  Cancel (Keep .part)
                </button>
                <button
                  type="button"
                  onClick={() => handleCancel(true)}
                  className="h-[38px] px-4 rounded-[3px] bg-[#FF3B30]/15 border border-[#FF3B30]/50 hover:bg-[#FF3B30]/25 text-[13px] font-medium text-[#FF6B63] inline-flex items-center gap-1.5 cursor-pointer"
                >
                  <Trash2 className="w-4 h-4" />
                  Cancel & Delete .part
                </button>
              </div>
            )}
          </div>
        </section>
      )}

      {/* Quant Selection Rack */}
      {inspection && (
        <section className="bg-[#1A1C21] border border-[#262930] rounded-[3px] p-6 flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
              AVAILABLE QUANTS — {inspection.repo_id}
            </h2>
            <span className="text-[13px] font-mono text-[#9AA1AE]">
              {inspection.quants.length} option
              {inspection.quants.length === 1 ? "" : "s"} (mmproj skipped)
            </span>
          </div>

          <div className="flex flex-col gap-2 max-h-[340px] overflow-y-auto pr-1">
            {inspection.quants.map((q) => {
              const selected = q.id === selectedId;
              return (
                <button
                  key={q.id}
                  type="button"
                  disabled={importing}
                  onClick={() => {
                    setSelectedId(q.id);
                    setCustomSlug(q.suggested_slug);
                  }}
                  className={`w-full text-left rounded-[3px] px-4 py-3.5 border transition-colors cursor-pointer ${
                    selected
                      ? "bg-[#0B0C0E] border-[#FF4D1A] text-[#F2F4F8]"
                      : "bg-[#121316] border-[#262930] hover:border-[#343842] text-[#F2F4F8]"
                  }`}
                >
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <div className="flex items-center gap-2.5 min-w-0">
                      <span
                        className={`w-2.5 h-2.5 rounded-full shrink-0 ${
                          selected ? "bg-[#FF4D1A]" : "bg-[#343842]"
                        }`}
                      />
                      <span className="text-[15px] font-semibold truncate">
                        {q.display_name}
                      </span>
                      <span className="px-2 py-0.5 rounded-[2px] text-[12px] font-mono font-semibold bg-[#1A1C21] border border-[#262930] text-[#F2F4F8] shrink-0">
                        {q.quant_label}
                      </span>
                    </div>
                    <span className="text-[15px] font-mono font-semibold text-[#F2F4F8] tabular-nums shrink-0">
                      {formatGiB(q.total_bytes)}
                    </span>
                  </div>

                  <div className="flex flex-wrap items-center justify-between gap-3 mt-2 pl-5">
                    <span className="text-[13px] font-mono text-[#9AA1AE]">
                      {q.expected_shards > 1
                        ? `${q.shard_count}/${q.expected_shards} shards`
                        : "Single GGUF"}
                    </span>
                    <span
                      className={`px-2.5 py-0.5 rounded-[2px] text-[12px] font-mono font-semibold border ${
                        FIT_BADGE[q.vram_fit]
                      }`}
                    >
                      {q.vram_fit_label}
                    </span>
                  </div>
                </button>
              );
            })}
          </div>

          {selectedQuant && (
            <div className="pt-4 border-t border-[#262930] flex flex-col gap-3">
              {lowDisk && (
                <div className="border-l-4 border-l-[#FFB020] bg-[#0B0C0E] border border-[#262930] rounded-[3px] px-4 py-3 text-[14px] text-[#F2F4F8] flex items-center gap-3">
                  <AlertTriangle className="w-5 h-5 text-[#FFB020] shrink-0" />
                  <span>
                    Low disk space: {formatGiB(inspection.free_bytes)} free,
                    fresh download recommends {formatGiB(requiredBytes)} (1.2×
                    quant size). Resuming partial downloads is still allowed if
                    remaining space fits.
                  </span>
                </div>
              )}

              <div className="flex flex-wrap items-center justify-between gap-4">
                <label className="flex items-center gap-3 text-[14px] text-[#9AA1AE] flex-1 min-w-[260px]">
                  <span className="shrink-0 font-medium">Folder Name:</span>
                  <input
                    type="text"
                    value={customSlug}
                    onChange={(e) => setCustomSlug(e.target.value)}
                    disabled={importing}
                    className="flex-1 h-[40px] rounded-[3px] bg-[#0B0C0E] border border-[#262930] px-3 text-[14px] font-mono text-[#F2F4F8] outline-none focus:border-[#FF4D1A]"
                  />
                </label>

                <button
                  type="button"
                  onClick={handleStartImport}
                  disabled={importing || !customSlug.trim()}
                  className="h-[42px] px-6 rounded-[3px] bg-[#FF4D1A] hover:bg-[#FF6033] text-[#0B0C0E] text-[14px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px] transition-colors"
                >
                  <Download className="w-4 h-4" />
                  {importing ? "Importing..." : "Download & Import"}
                </button>
              </div>
            </div>
          )}
        </section>
      )}
    </div>
  );
}
