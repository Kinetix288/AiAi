import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import type { MemoryPlan, ModelProfileConfig, ServerSnapshot } from "../types"

const profiles = [
  ["Performance", 16384],
  ["Balanced", 32768],
  ["Long context", 65536],
] as const
const initial: MemoryPlan = { context: 32768, ram_kv: false, ram_mib: 2048, disk_gib: 0, remember_sources: false }

export function MemorySettings({server}:{server:ServerSnapshot}) {
  const [plan, setPlan] = useState(initial)
  const [saved, setSaved] = useState<MemoryPlan | null>(null)
  const [size, setSize] = useState<number>()
  const [pending, setPending] = useState(true)
  const [note, setNote] = useState("")
  const [error, setError] = useState("")
  const [confirm, setConfirm] = useState(false)
  const modelId = server.active_model_id
  const stopped = server.status === "sleeping" || server.status === "error"

  useEffect(() => {
    let active = true
    invoke<ModelProfileConfig>("get_model_profile", {modelId}).then(profile => {
      if (!active) return
      setPlan(profile?.memory ?? initial)
      setSaved(profile?.memory ?? null)
    }).catch(e => { if (active) setError(String(e)) })
      .finally(() => { if (active) setPending(false) })
    invoke<number>("prompt_cache",{clear:false}).then(bytes => {
      if (active && typeof bytes === "number") setSize(bytes)
    }).catch(e => { if (active) setError(String(e)) })
    return () => {active = false}
  }, [modelId])

  function patch(changes:Partial<MemoryPlan>) {
    setPlan(p => ({...p,...changes}))
    setNote("")
    setError("")
  }

  async function save(next:MemoryPlan | null) {
    setPending(true)
    setError("")
    try {
      await invoke("save_memory_plan", {modelId, plan:next})
      setSaved(next)
      setPlan(next ?? initial)
      setNote(stopped ? "Saved for the next launch." : "Saved. Restart the server to apply.")
    } catch (e) {setError(String(e))}
    finally {setPending(false)}
  }

  async function clear() {
    setPending(true)
    setError("")
    try {
      await invoke("prompt_cache", {clear:true})
      setSize(await invoke<number>("prompt_cache",{clear:false}))
      setNote("Cleared saved prompts and sources.")
    } catch (e) {setError(String(e))}
    finally {setPending(false); setConfirm(false)}
  }

  return <details className="editor memory-settings">
    <summary>Memory &amp; context {saved ? " · " + saved.context.toLocaleString() + " tokens" : " · Model defaults"}</summary>
    <p>Applies to all presets for <strong>{server.active_model_name}</strong>. Each profile uses one slot, Q8 keys and F16 values. Restore model defaults to use the original flags.</p>
    <fieldset disabled={pending}>
      <div className="row">{profiles.map(([label, context]) =>
        <button key={label} aria-pressed={plan.context === context && !plan.ram_kv && plan.ram_mib === 2048}
          onClick={() => patch({context, ram_kv:false, ram_mib:2048})}>{label} · {context / 1024}K</button>)}</div>
      <div className="memory-grid">
        <label>Context window<select value={plan.context} onChange={e => patch({context:+e.target.value})}>
          {Array.from(new Set([4096,8192,16384,32768,65536,131072,plan.context])).sort((a,b)=>a-b).map(n =>
            <option key={n} value={n}>{n.toLocaleString()} tokens</option>)}
        </select></label>
        <label>Active KV cache<select value={plan.ram_kv?"ram":"gpu"} onChange={e=>patch({ram_kv:e.target.value==="ram"})}>
          <option value="gpu">GPU offload (recommended)</option><option value="ram">System RAM (slower)</option>
        </select></label>
        <label>RAM prompt cache<select value={plan.ram_mib} onChange={e=>patch({ram_mib:+e.target.value,disk_gib:+e.target.value ? plan.disk_gib : 0})}>
          {[0,512,1024,2048,4096,8192].map(n=><option key={n} value={n}>{n ? n+" MiB" : "Off"}</option>)}
        </select></label>
        <label>SSD prompt cache<select disabled={!plan.ram_mib} value={plan.disk_gib} onChange={e=>patch({disk_gib:+e.target.value})}>
          {[0,4,8,16,32,64].map(n=><option key={n} value={n}>{n ? n+" GiB limit" : "Off"}</option>)}
        </select></label>
      </div>
      <p>Prompt caches speed up repeated text. Only the context window sets the token limit. SSD caching requires RAM caching and evicts old entries automatically.</p>
      <label className="row"><input type="checkbox" checked={plan.remember_sources} onChange={e=>patch({remember_sources:e.target.checked})}/> Remember up to 100 verified passages for later chats</label>
      <p>Disk caches can contain sensitive text. Saved passages, dates and URLs are readable by other chats with recall enabled on this PC. Disabling storage leaves existing files intact.</p>
      <div className="row">
        <button className="primary" onClick={()=>save(plan)}>Save memory settings</button>
        {saved && <button onClick={()=>save(null)}>Restore model defaults</button>}
      </div>
      <div className="row">
        <span>Saved prompts and sources · {size == null ? "Unavailable" : (size/1048576).toFixed(1)+" MiB"}</span>
        {confirm ? <><button disabled={!stopped} onClick={clear}>Confirm clear for all models</button><button onClick={()=>setConfirm(false)}>Cancel</button></> :
          <button disabled={!stopped || !size} onClick={()=>setConfirm(true)}>Clear saved data</button>}
      </div>
      {!stopped && <p>Stop the server to clear saved data.</p>}
    </fieldset>
    {error && <p role="alert">{error}</p>}
    <p role="status">{note}</p>
  </details>
}
