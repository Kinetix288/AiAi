import type {ModelProfileConfig} from "../types"
import {listen} from "@tauri-apps/api/event"
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Database, HardDrive, Pencil, RefreshCw, Trash2 } from "lucide-react";
import type {
  ClearCacheResult,
  DiscoveredModel,
  StorageOverview,
} from "../types";

interface StorageTabProps {
  models: DiscoveredModel[];
  activeModelId: string;
  busy: boolean;
  onOpenGguf?: (path?: string) => void;
  onSelectModel: (modelId: string) => void;
  onEditModel: (modelId: string, tab?: "Model"|"Preset") => void;
  onError: (msg: string) => void;
  refreshSignal: number;
}

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
}

function formatMiB(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

export function StorageTab({
  models,
  activeModelId,
  busy,
  onOpenGguf,
  onSelectModel,
  onEditModel,
  onError,
  refreshSignal,
}: StorageTabProps) {
  const [source,setSource]=useState(""),[message,setMessage]=useState("")
 const [results,setResults]=useState<Record<string,{count:number,bytes:number}>>({})
 const [pending,setPending]=useState(false)
 useEffect(()=>{const stop=listen<string>("model-transfer",e=>setMessage(e.payload));return ()=>{stop.then(f=>f())}},[])
 async function local(mode:string){
 setPending(true)
 try{
 const path=mode==="inspect"?await invoke<string|null>("pick_gguf_file"):source
 if(!path)return
 setMessage(await invoke<string>("local_model",{path,mode}))
 setSource(mode==="inspect"?path:"")
 if(mode!=="inspect")loadOverview()
 }catch(e){onError(String(e))}finally{setPending(false)}
 }
 async function check(list:DiscoveredModel[],apply=false){
 setPending(true)
 for(const m of list.filter(m=>m.hf_repo)){
 setMessage((apply?"Updating ":"Checking ")+m.display_name)
 try{
 const r=await invoke<{count:number,bytes:number}>("model_update",{modelId:m.id,apply})
 setResults(old=>({...old,[m.id]:r}))
 }catch(e){onError(m.display_name+" · "+String(e))}
 }
 setMessage("");setPending(false)
 }
 async function pin(m:DiscoveredModel){
 try{const profile=await invoke<ModelProfileConfig>("get_model_profile",{modelId:m.id})
 await invoke("save_model_profile",{modelId:m.id,profile:{...profile,pinned:!profile.pinned}})}catch(e){onError(String(e))}
 }
  const [overview, setOverview] = useState<StorageOverview | null>(null);
  const [loading, setLoading] = useState(false);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [cacheNote, setCacheNote] = useState<string | null>(null);

  useEffect(() => {
    const dismiss = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.querySelector('[role="dialog"]')) return;
      if (confirmDeleteId) setConfirmDeleteId(null);
      else if (source) { setSource(""); setMessage(""); }
    };
    window.addEventListener("keydown", dismiss);
    return () => window.removeEventListener("keydown", dismiss);
  }, [source, confirmDeleteId]);

  const loadOverview = useCallback(async () => {
    setLoading(true);
    try {
      const data = await invoke<StorageOverview>("get_storage_overview");
      setOverview(data);
    } catch (err) {
      onError(String(err));
    } finally {
      setLoading(false);
    }
  }, [onError]);

  useEffect(() => {
    loadOverview();
  }, [loadOverview, refreshSignal, models.length]);

  async function handleDeleteModel(modelId: string) {
    setBusyId(modelId);
    try {
      await invoke<number>("delete_model", { modelId });
      setConfirmDeleteId(null);
      await loadOverview();
    } catch (err) {
      onError(String(err));
    } finally {
      setBusyId(null);
    }
  }

  async function handleClearKvCache() {
    setBusyId("kv");
    setCacheNote(null);
    try {
      const res = await invoke<ClearCacheResult>("clear_kv_cache");
      const msg =
        res.skipped_locked > 0
          ? `Deleted ${res.deleted_files} file(s), freed ${formatMiB(
              res.freed_bytes
            )} (${res.skipped_locked} locked/in-use skipped).`
          : `Deleted ${res.deleted_files} file(s), freed ${formatMiB(
              res.freed_bytes
            )}.`;
      setCacheNote(msg);
      await loadOverview();
    } catch (err) {
      onError(String(err));
    } finally {
      setBusyId(null);
    }
  }

  const usedBytes = overview
    ? Math.max(0, overview.total_bytes - overview.free_bytes)
    : 0;
  const usedPct =
    overview && overview.total_bytes > 0
      ? Math.min(100, Math.max(0, (usedBytes / overview.total_bytes) * 100))
      : 0;

  return (
    <div className="library-view">
<section className="tools library-tools">
  <div className="row">
    <button className="primary" disabled={pending || !onOpenGguf} onClick={() => onOpenGguf?.()}>Open GGUF</button>
    <button disabled={pending || busy} onClick={()=>local("inspect")}>Import options</button><button disabled={pending||!!source} onClick={()=>check(models)}>Check All Updates</button>{message}</div>
  <p className="setting-label">Open a GGUF from any drive in place. Switching models restarts a running server.</p>
{source&&<div className="row"><span className="break-all">{source}</span><button disabled={pending || !onOpenGguf} onClick={() => onOpenGguf?.(source)}>Use in place</button>
  {["Copy","Move"].map(k=><button disabled={pending || busy} key={k} onClick={()=>local(k.toLowerCase())}>{k}</button>)}<button onClick={()=>{setSource("");setMessage("")}}>Cancel</button></div>}</section>

      <section className="bg-[var(--panel)] border border-[var(--line)] rounded-lg p-6">
        <div className="flex items-center justify-between gap-2 mb-4">
          <h2 className="text-[12px] font-bold text-[var(--secondary)]">
            Installed models ({models.length})
          </h2>
          <span className="text-[13px] text-[var(--secondary)]">
            Select a model to make it active
          </span>
        </div>

        <div className="flex flex-col gap-3">
          {models.length === 0 ? (
            <div className="bg-[var(--well)] border border-[var(--line)] rounded-lg p-6 text-[13px] text-[var(--muted)]">
              No models yet. Add a local GGUF or use Import to download one.
            </div>
          ) : (
            models.map((m) => {
              const isActive = m.id === activeModelId;
              const storageItem = overview?.models.find(
                (s) => s.model_id === m.id
              );
              const sizeBytes = storageItem?.size_bytes ?? m.total_bytes;

              return (
                <div
                  key={m.id}
                  className={`model-row rounded-lg border p-4 flex flex-wrap items-center justify-between gap-4 transition-colors ${
                    isActive
                      ? "bg-[var(--accent-soft)] border-[var(--accent)]/25"
                      : "bg-[var(--canvas)] border-[var(--line)] hover:border-[var(--edge)]"
                  }`}
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2.5">
                      <span
                        className={`w-2.5 h-2.5 rounded-full shrink-0 ${
                          isActive ? "bg-[var(--accent)]" : "bg-[var(--edge)]"
                        }`}
                      />
                      <span className="text-[15px] font-semibold text-[var(--ink)] truncate">
                        {m.display_name}
                      </span>
                      {m.external && <span className="setting-label" title={m.model_path}>External</span>}
                      {isActive && (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--accent)]/15 text-[var(--accent)] border border-[var(--accent)]/40">
                          ACTIVE
                        </span>
                      )}
                      <span className="text-[13px] font-semibold text-[var(--ink)] tabular-nums ml-auto">
                        {sizeBytes > 0 ? formatGiB(sizeBytes) : "Missing"}
                      </span>
                    </div>

<div className="tools row"><button aria-label="Pin model" aria-pressed={m.pinned} onClick={()=>pin(m)}>{m.pinned?"★":"☆"}</button>
{m.note&&<span>{m.note}</span>}
{!m.hf_repo?<>Local Only <button onClick={()=>onEditModel(m.id,"Model")}>Link HF Repo</button></>:<>
{results[m.id]&&(results[m.id].count?<><span>Update Available · {results[m.id].count} shards · {formatGiB(results[m.id].bytes)}</span><button disabled={pending} onClick={()=>check([m],true)}>Update Now</button></>:<span>Up to Date</span>)}<button disabled={pending} onClick={()=>check([m])}>Check</button></>}</div>
                    <div className="mt-1.5 pl-5 flex flex-wrap items-center gap-3 text-[13px] text-[var(--secondary)]">
                      <span>
                        {m.expected_shards > 1
                          ? `${m.shard_count}/${m.expected_shards} shards`
                          : "Single GGUF"}
                      </span>
                      <span className="text-[var(--muted)]">·</span>
                      <span>
                        Presets: {m.presets.join(", ")}
                      </span>
                    </div>

                    <div className="mt-1 pl-5 text-[12px] text-[var(--muted)] truncate">
                      {storageItem?.target_path || m.model_path}
                    </div>
                  </div>

                  {/* Row Actions */}
                  <div className="flex flex-wrap items-center gap-2 shrink-0">
                    {!isActive && (
                      <button
                        type="button"
                        onClick={() => onSelectModel(m.id)}
                        disabled={busy || busyId !== null}
                        className="h-[38px] px-4 rounded-lg bg-[var(--panel)] border border-[var(--edge)] hover:border-[var(--accent)] text-[13px] font-semibold text-[var(--ink)] cursor-pointer disabled:opacity-50"
                      >
                        Select
                      </button>
                    )}

                    <button
                      type="button"
                      onClick={() => onEditModel(m.id)}
                      disabled={busy || busyId !== null}
                      className="h-[38px] px-4 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                    >
                      <Pencil className="w-3.5 h-3.5 text-[var(--secondary)]" />
                      Edit Profile
                    </button>

                    {confirmDeleteId === m.id ? (
                      <div className="flex items-center gap-1.5 pl-1">
                        <span className="text-[13px] text-[var(--danger)] font-medium">
                          {m.external ? (isActive ? "Stop & unlink?" : "Unlink?") : (isActive ? "Stop & delete?" : "Delete?")}
                        </span>
                        <button
                          type="button"
                          onClick={() => handleDeleteModel(m.id)}
                          disabled={busyId !== null}
                          className="h-[38px] px-3.5 rounded-lg bg-[var(--danger)] hover:bg-[var(--danger)] text-white text-[13px] font-semibold cursor-pointer disabled:opacity-50"
                        >
                          {busyId === m.id ? "Working..." : "Confirm"}
                        </button>
                        <button
                          type="button"
                          onClick={() => setConfirmDeleteId(null)}
                          className="h-[38px] px-3 rounded-lg bg-[var(--panel)] border border-[var(--line)] text-[13px] text-[var(--secondary)] hover:text-[var(--ink)] cursor-pointer"
                        >
                          Cancel
                        </button>
                      </div>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setConfirmDeleteId(m.id)}
                        disabled={busy || busyId !== null}
                        className="h-[38px] px-3.5 rounded-lg bg-[var(--danger)]/12 border border-[var(--danger)]/40 hover:bg-[var(--danger)]/22 text-[13px] font-medium text-[var(--danger)] inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                        {m.external ? "Unlink" : "Delete"}
                      </button>
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>
      </section>
      <details className="disclosure"><summary>Storage &amp; cache</summary>
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
        <section className="lg:col-span-7 bg-[var(--well)] border border-[var(--line)] rounded-lg p-5">
          <div className="flex items-center justify-between gap-2 mb-3">
            <h2 className="text-[12px] font-bold text-[var(--secondary)] flex items-center gap-2">
              <HardDrive className="w-4 h-4 text-[var(--secondary)]" />
              Storage {overview?.drive_label}
            </h2>
            <button
              type="button"
              onClick={loadOverview}
              disabled={loading}
              className="h-[34px] px-3 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`}
              />
              Refresh
            </button>
          </div>

          {overview ? (
            <>
              <div className="flex flex-wrap items-baseline justify-between gap-2 mb-2.5 font-mono tabular-nums">
                <span className="text-[22px] font-bold text-[var(--ink)]">
                  {formatGiB(overview.free_bytes)}
                  <span className="text-[13px] font-normal text-[var(--secondary)] ml-2">
                    free
                  </span>
                </span>
                <span className="text-[13px] text-[var(--secondary)]">
                  {formatGiB(usedBytes)} / {formatGiB(overview.total_bytes)} used
                </span>
              </div>
              <div className="h-2.5 rounded-lg bg-[var(--panel)] border border-[var(--line)] overflow-hidden">
                <div
                  className={`h-full transition-all duration-300 ${
                    usedPct > 90
                      ? "bg-[var(--danger)]"
                      : usedPct > 75
                      ? "bg-[var(--warn)]"
                      : "bg-[var(--good)]"
                  }`}
                  style={{ width: `${usedPct}%` }}
                />
              </div>
            </>
          ) : (
            <div className="text-[13px] text-[var(--muted)]">
              {loading ? "Scanning disk usage…" : "Storage information unavailable"}
            </div>
          )}
        </section>

        <section className="lg:col-span-5 bg-[var(--well)] border border-[var(--line)] rounded-lg p-5 flex flex-col justify-between gap-3">
          <div>
            <h2 className="text-[12px] font-bold text-[var(--secondary)] flex items-center gap-2">
              <Database className="w-4 h-4 text-[var(--secondary)]" />
              Prompt cache
            </h2>
            <div className="mt-2 flex flex-wrap items-baseline justify-between gap-2 font-mono tabular-nums">
              <span className="text-[22px] font-bold text-[var(--ink)]">
                {overview ? formatMiB(overview.kv_cache_bytes) : "—"}
              </span>
              <span className="text-[13px] text-[var(--secondary)]">
                {overview
                  ? `${overview.kv_cache_files} file${
                      overview.kv_cache_files === 1 ? "" : "s"
                    }`
                  : "—"}
              </span>
            </div>
            {overview && overview.updates_cache_bytes > 0 && (
              <div className="text-[12px] text-[var(--muted)] mt-1">
                Update archive cache: {formatMiB(overview.updates_cache_bytes)}
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2">
            <button
              type="button"
              onClick={handleClearKvCache}
              disabled={busyId !== null || !overview}
              className="h-[38px] px-4 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-2 cursor-pointer disabled:opacity-50"
            >
              <Trash2 className="w-3.5 h-3.5 text-[var(--secondary)]" />
              {busyId === "kv" ? "Clearing..." : "Clear KV Cache"}
            </button>
            {cacheNote && (
              <span className="text-[12px] text-[var(--good)]">
                {cacheNote}
              </span>
            )}
          </div>
        </section>
      </div>
      </details>
    </div>
  );
}
