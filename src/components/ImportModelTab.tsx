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
  queue: import("../types").ServerSnapshot["downloads"];
  onError: (msg: string) => void;
}

const FIT_BADGE: Record<VramFit, string> = {
  comfortable: "bg-[var(--good)]/12 text-[var(--good)] border-[var(--good)]/40",
  tight: "bg-[var(--warn)]/12 text-[var(--warn)] border-[var(--warn)]/40",
  needs_mmap: "bg-[var(--danger)]/12 text-[var(--danger)] border-[var(--danger)]/40",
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

export function ImportModelTab({ importing, onError, queue }: ImportModelTabProps) {
  const [query,Q]=useState(""),[sort,S]=useState("downloads"),[author,A]=useState("")
 const [hits,H]=useState<{id:string,downloads:number,likes:number,lastModified?:string,tags:string[]}[]>([])
 const [vision,V]=useState(-1), [searching,busy]=useState(false)
 async function search(){
 busy(true)
 try{H(await invoke("search_hf",{query,sort,author}))}catch(e){onError(String(e))}finally{busy(false)}
 }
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

  const companion=inspection?.mmproj_files[vision]
  const requiredBytes = selectedQuant
    ? Math.ceil(
        (selectedQuant.total_bytes+(companion?.size??0)) * (inspection?.required_multiplier ?? 1.2)
      )
    : 0;
  const lowDisk =
    inspection != null &&
    selectedQuant != null &&
    inspection.free_bytes > 0 &&
    inspection.free_bytes < requiredBytes;

  async function handleInspect(input=repoInput) {
    if (!input.trim()) return;
    setRepoInput(input);V(-1);
    setInspecting(true);
    try {
      const res = await invoke<HfRepoInspection>("inspect_hf_repo", {
        repoInput: input.trim(),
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
    if (!importing) setProgress(null);
    try {
      await invoke("start_hf_import", {
        repoId: inspection.repo_id,
        quant: companion?{...selectedQuant,shards:[...selectedQuant.shards,companion],total_bytes:selectedQuant.total_bytes+companion.size}:selectedQuant,
        customSlug: customSlug.trim() || null,
      });
    } catch (err) {
      onError(String(err));
    }
  }

  const edit = (action: string, id = 0) => invoke("edit_queue", {action, id}).catch(e => onError(String(e)));
  const firstPending = queue.find(r => r.status === "pending")?.id;
  const active = queue.find(r => r.status === "active");

  async function handleCancel(cleanupParts: boolean) {
    try {
      await invoke("cancel_hf_import", { cleanupParts });
    } catch (err) {
      onError(String(err));
    }
  }

  return (
    <div className="import-view">
      {!!queue.length && <section className="tools bay">
        <div className="row">
          <h2 className="mr-auto">Download queue · {queue.filter(r => r.status === "pending").length} pending</h2>
          <button onClick={() => edit("clear")}>Clear Completed</button>
        </div>
        <div className="max-h-56 overflow-auto">
          {queue.map(row => <div key={row.id} className="row border-t border-[var(--edge)]">
            <div className="flex-1 min-w-0 break-all"><strong>{row.slug}</strong> · {row.status}
              <br/><small>{row.repo} {row.error}</small>
            </div>
            {row.status === "pending" && <button disabled={row.id === firstPending} onClick={() => edit("up", row.id)}>Move Up</button>}
            {row.status !== "active" && <button onClick={() => edit("remove", row.id)}>Remove</button>}
            {row.status === "active" && importing && progress?.slug !== row.slug &&
              <button onClick={() => handleCancel(false)}>Cancel · Keep Partial</button>}
          </div>)}
        </div>
      </section>}
<section className="tools bay">
<h2>Search Hugging Face</h2>
<div className="row search-fields"><input className="flex-1" aria-label="Search models" placeholder="Search models" value={query} onChange={e=>Q(e.target.value)} onKeyDown={e=>{if(e.key==="Enter")search()}}/>
<input aria-label="Author" placeholder="Author (optional)" value={author} onChange={e=>A(e.target.value)}/>
</div><div className="row"><span>Sort by</span>{["Downloads","Trending","Recent","Likes"].map(v=><button key={v} aria-pressed={sort===v.toLowerCase()} onClick={()=>S(v.toLowerCase())}>{v}</button>)}<button className="primary" disabled={searching} onClick={search}>{searching?"Searching…":"Search"}</button></div>
<div className="max-h-60 overflow-auto">{hits.map(hit=><div className="row" key={hit.id}><div className="flex-1"><strong>{hit.id}</strong><br/><small>{hit.downloads.toLocaleString()} downloads · {hit.likes} likes · {hit.lastModified?.slice(0,10)} · {hit.tags.slice(0,4).join(" / ")}</small></div><button disabled={inspecting} onClick={()=>handleInspect(hit.id)}>Inspect Quants</button></div>)}</div></section>
      <section className="bg-[var(--panel)] border border-[var(--line)] rounded-lg p-6">
        <div className="flex flex-wrap items-center justify-between gap-2 mb-3">
          <div>
            <h2 className="text-[12px] font-bold text-[var(--secondary)]">
              Import by repository
            </h2>
            <p className="text-[13px] text-[var(--secondary)] mt-1">
              Paste a Hugging Face ID or URL to inspect GGUF files and check memory fit.
            </p>
          </div>
          {inspection && (
            <span className="text-[13px] font-semibold text-[var(--ink)] bg-[var(--well)] border border-[var(--line)] px-3 py-1.5 rounded-lg tabular-nums shrink-0">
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
              if (e.key === "Enter" && !inspecting) {
                handleInspect();
              }
            }}
            placeholder="owner/repo or https://huggingface.co/owner/repo"
            
            className="flex-1 min-w-[280px] h-[42px] rounded-lg bg-[var(--well)] border border-[var(--line)] px-4 text-[13px] text-[var(--ink)] placeholder:text-[var(--muted)] outline-none focus:border-[var(--accent)]"
          />
          <button
            type="button"
            onClick={()=>handleInspect()}
            disabled={inspecting || !repoInput.trim()}
            className="h-[42px] px-6 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[13px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px] transition-colors"
          >
            <Search className="w-4 h-4" />
            {inspecting ? "Inspecting..." : "Inspect Repo"}
          </button>
        </div>
      </section>

      {/* Live Resumable Progress Well */}
      {progress && active?.slug === progress.slug && (
        <section className="bg-[var(--well)] border border-[var(--accent)]/60 rounded-lg p-5">
          <div className="flex flex-wrap items-center justify-between gap-3 mb-3">
            <div className="flex items-center gap-2.5 text-[13px] font-medium text-[var(--ink)] min-w-0">
              {progress.stage === "done" ? (
                <CheckCircle2 className="w-5 h-5 text-[var(--good)] shrink-0" />
              ) : (
                <Download className="w-5 h-5 text-[var(--accent)] shrink-0" />
              )}
              <span className="truncate">{progress.message}</span>
            </div>
            <span className="text-[13px] font-semibold text-[var(--ink)] tabular-nums shrink-0">
              {progress.percent}% ·{" "}
              {progress.speed_mbps > 0
                ? `${progress.speed_mbps.toFixed(1)} MB/s · `
                : ""}
              ETA {formatEta(progress.eta_secs)}
            </span>
          </div>

          <div className="h-3 rounded-lg bg-[var(--panel)] border border-[var(--line)] overflow-hidden">
            <div
              className={`h-full transition-all duration-300 ${
                progress.stage === "done" ? "bg-[var(--good)]" : "bg-[var(--accent)]"
              }`}
              style={{ width: `${progress.percent}%` }}
            />
          </div>

          <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
            <span className="text-[13px] text-[var(--secondary)] tabular-nums">
              Shard {progress.shard_index}/{progress.shard_total} ·{" "}
              {formatGiB(progress.bytes_downloaded)} /{" "}
              {formatGiB(progress.total_bytes)}
            </span>

            {importing && (
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => handleCancel(false)}
                  className="h-[38px] px-4 rounded-lg bg-[var(--panel)] border border-[var(--edge)] hover:border-[var(--muted)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer"
                >
                  <XCircle className="w-4 h-4 text-[var(--secondary)]" />
                  Cancel (Keep .part)
                </button>
                <button
                  type="button"
                  onClick={() => handleCancel(true)}
                  className="h-[38px] px-4 rounded-lg bg-[var(--danger)]/15 border border-[var(--danger)]/50 hover:bg-[var(--danger)]/25 text-[13px] font-medium text-[var(--danger)] inline-flex items-center gap-1.5 cursor-pointer"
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
        <section className="bg-[var(--panel)] border border-[var(--line)] rounded-lg p-6 flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-[12px] font-bold text-[var(--secondary)]">
              AVAILABLE QUANTS — {inspection.repo_id}
            </h2>
            <span className="text-[13px] text-[var(--secondary)]">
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
                  
                  onClick={() => {
                    setSelectedId(q.id);
                    setCustomSlug(q.suggested_slug);
                  }}
                  className={`w-full text-left rounded-lg px-4 py-3.5 border transition-colors cursor-pointer ${
                    selected
                      ? "bg-[var(--well)] border-[var(--accent)] text-[var(--ink)]"
                      : "bg-[var(--canvas)] border-[var(--line)] hover:border-[var(--edge)] text-[var(--ink)]"
                  }`}
                >
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <div className="flex items-center gap-2.5 min-w-0">
                      <span
                        className={`w-2.5 h-2.5 rounded-full shrink-0 ${
                          selected ? "bg-[var(--accent)]" : "bg-[var(--edge)]"
                        }`}
                      />
                      <span className="text-[15px] font-semibold truncate">
                        {q.display_name}
                      </span>
                      <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--panel)] border border-[var(--line)] text-[var(--ink)] shrink-0">
                        {q.quant_label}
                      </span>
                    </div>
                    <span className="text-[15px] font-semibold text-[var(--ink)] tabular-nums shrink-0">
                      {formatGiB(q.total_bytes)}
                    </span>
                  </div>

                  <div className="flex flex-wrap items-center justify-between gap-3 mt-2 pl-5">
                    <span className="text-[13px] text-[var(--secondary)]">
                      {q.expected_shards > 1
                        ? `${q.shard_count}/${q.expected_shards} shards`
                        : "Single GGUF"}
                    </span>
                    <span
                      className={`px-2.5 py-0.5 rounded-lg text-[12px] font-semibold border ${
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
            <div className="pt-4 border-t border-[var(--line)] flex flex-col gap-3">
{inspection.mmproj_files.length>0&&<div className="tools row"><label><input type="checkbox" checked={vision>=0} onChange={e=>V(e.target.checked?0:-1)}/> Include Vision Projector (mmproj)</label>{vision>=0&&<select value={vision} onChange={e=>V(+e.target.value)}>{inspection.mmproj_files.map((v,n)=><option value={n} key={v.path}>{v.path} · {formatGiB(v.size)}</option>)}</select>}</div>}
              {lowDisk && (
                <div className="border-l-4 border-l-[var(--warn)] bg-[var(--well)] border border-[var(--line)] rounded-lg px-4 py-3 text-[13px] text-[var(--ink)] flex items-center gap-3">
                  <AlertTriangle className="w-5 h-5 text-[var(--warn)] shrink-0" />
                  <span>
                    Low disk space: {formatGiB(inspection.free_bytes)} free,
                    fresh download recommends {formatGiB(requiredBytes)} (1.2×
                    quant size). Resuming partial downloads is still allowed if
                    remaining space fits.
                  </span>
                </div>
              )}

              <div className="flex flex-wrap items-center justify-between gap-4">
                <label className="flex items-center gap-3 text-[13px] text-[var(--secondary)] flex-1 min-w-[260px]">
                  <span className="shrink-0 font-medium">Folder Name:</span>
                  <input
                    type="text"
                    value={customSlug}
                    onChange={(e) => setCustomSlug(e.target.value)}
                    
                    className="flex-1 h-[40px] rounded-lg bg-[var(--well)] border border-[var(--line)] px-3 text-[13px] text-[var(--ink)] outline-none focus:border-[var(--accent)]"
                  />
                </label>

                <button
                  type="button"
                  onClick={handleStartImport}
                  disabled={!customSlug.trim() || selectedQuant.shard_count !== selectedQuant.expected_shards}
                  className="h-[42px] px-6 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[13px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px] transition-colors"
                >
                  <Download className="w-4 h-4" />
                  {queue.some(r => r.status === "active" || r.status === "pending") ? "Add to Queue" : "Download & Import"}
                </button>
              </div>
            </div>
          )}
        </section>
      )}
    </div>
  );
}
