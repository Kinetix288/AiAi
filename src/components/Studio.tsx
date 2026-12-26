import { useState,useRef,useEffect } from "react"
import { invoke } from "@tauri-apps/api/core"
import type { Option } from "../utils/launchOptions"
import { accelerate, importSampling,sampling,tune } from "../utils/tuning"
import type { Access, ModelProfileConfig as Profile, ServerSnapshot, VramEstimate, BenchmarkResult } from "../types"

type Plan={estimate:VramEstimate,host:number,ram:boolean}
type Result={gpu:string,architecture:string,layers:number,ceiling:number,free:number,speed?:Plan,long?:Plan}
import {Passage, type Source} from "./CitationCheck"
type Props={options:Option[],optionsError:string,p:Profile,id:string,name:string,change:(p:Profile)=>void,select:(s:string)=>void,tab:string}
const empty:Access={mode:"",url:"",tools:[],notes:false,workspace:false}
const modes:Record<string,string>={
  "":"Keep existing launch flags and automatic search integration. Raw shell permissions apply to the entire server session.",
  Chat:"Local chat without launcher tools.",
  Research:"Use the SearXNG server configured in Preferences and the article reader.",
  Coding:"Opt in to notebook search or one approved directory listing at a time.",
  Agent:"Choose trusted remote tools and optional local tools.",
  "Long context":"Local chat without tools. Apply the Long context plan under Optimize to change the window.",
  Private:"Localhost with --offline and no launcher tools. This does not block all network traffic."
}
const gib=(v:number)=>(v/1024).toFixed(1)+" GiB"
export function Studio({p,id,name,change,select,tab,options,optionsError}:Props){
  const [msg,message]=useState("")
  const [result,set]=useState<Result>()
  const [history,versions]=useState<[string,Profile][]>([])
  const [compare,rows]=useState<[string,VramEstimate][]>([])
  const [sample,update]=useState(()=>sampling(p.presets[name].args))
  const [tools,discovered]=useState<string[]>([])
  const [log,audit]=useState("")
  const [text,write]=useState("")
  const [ready,loaded]=useState(false)
  const [query,search]=useState("")
  const [hits,sources]=useState<Source[]>([])
  const [busy,working]=useState(false)
  const [undo,setUndo]=useState<{before:Profile,after:Profile}>()
  const supported=(flag:string)=>options.some(o=>o.names.includes(flag))
  const mtp=supported("--spec-draft-n-max")&&options.some(o=>o.flag==="--spec-type"&&o.choices.includes("draft-mtp"))
  const boost=(direct:boolean)=>run(async()=>{
    const after=accelerate(p,name,direct)
    setUndo({before:p,after})
    change(after)
    message("Draft updated. Check the command and memory estimate before saving.")
  })
  const current=p.presets[name]
  const access=current.access??empty
  const edit=(values:Partial<typeof current>)=>change({...p,presets:{...p.presets,[name]:{...current,...values}}})
  const allow=(values:Partial<Access>)=>edit({access:{...access,...values}})
  async function run(fn:()=>Promise<void>){
    message("");working(true)
    try{await fn()}catch(e){message(String(e))}finally{working(false)}
  }
  useEffect(()=>{
    let live=true
    if(tab==="Optimize"){
      set(undefined)
      invoke<Result>("optimize",{modelId:id,profile:p,preset:name}).then(v=>{if(live)set(v)}).catch(e=>{if(live)message(String(e))})
      invoke<[string,Profile][]>("profile_versions",{modelId:id}).then(v=>{if(live)versions(v??[])}).catch(e=>message(String(e)))
      rows([])
    }
    return ()=>{live=false}
  },[p,name,id,tab])
  useEffect(()=>{
    if(tab==="Notes")run(async()=>{write(await invoke<string>("notebook",{modelId:id})??"");loaded(true)})
  },[id,tab])
  const local=["Agent","Coding"].includes(access.mode)
  function url(value:string){discovered([]);allow({url:value,tools:[]})}
  return <div className="studio tools">
    {tab==="Optimize"?<>
      <h3>Fit this preset</h3>
      {result?<>
        <p>{result.gpu} · {gib(result.ceiling)} VRAM · {gib(result.free)} RAM available · {result.architecture} · {result.layers} layers</p>
        <div className="plan-grid">{([["Speed",result.speed],["Long context",result.long]] as const).map(([label,v])=>
          <section key={label}><strong>{label}</strong>
            {v?<><span>{v.estimate.context_size.toLocaleString()} tokens · {v.estimate.ngl} GPU layers</span>
            <span>{gib(v.estimate.total_mb)} VRAM · {gib(v.host)} RAM · KV in {v.ram?"RAM":"VRAM"}</span>
            <button onClick={()=>run(async()=>{change(tune(p,name,v.estimate.ngl,v.estimate.context_size,v.ram));message("Applied to draft. Review the command before saving.")})}>Apply to draft</button></>:<p>No fit with reserves. Try unloading first or use a smaller quant.</p>}
          </section>)}</div>
        <p>Estimates reserve 15% VRAM and 3 GiB RAM. Other GPU users and uneven layer sizes can affect fit. One slot, Flash Attention, Q8 K and F16 V. {p.memory?"Context and KV placement change for every preset with this shared memory plan.":"Prompt RAM cache set to zero."}</p>
      </>:!msg&&<p>Checking model and hardware…</p>}
      <details><summary>Qwen acceleration &amp; V cache</summary>
        <p>For models with multi-token prediction weights. Draft two tokens at a time and use F16 values, including when the driver disables Flash Attention. F16 can use more VRAM.</p>
        <p>Keep reasoning settings as they are or choose Direct to omit prior reasoning. Context length, offload, prompt caching and permissions stay in place.</p>
        {optionsError?<p role="alert">{optionsError}</p>:!options.length?<p>Reading runtime options…</p>:!mtp?<p>This runtime does not advertise draft MTP with a token limit.</p>:
          <div className="row">
            <button disabled={busy} onClick={()=>boost(false)}>Apply MTP</button>
            {supported("--no-reasoning-preserve")&&<button disabled={busy} onClick={()=>boost(true)}>Apply MTP + Direct</button>}
            {undo?.after===p&&<button onClick={()=>{change(undo.before);setUndo(undefined);message("Acceleration draft reverted.")}}>Undo</button>}
          </div>}
        <p>Only this preset changes. Save a duplicate first to compare speeds in Dashboard.</p>
      </details>
      <details><summary>Compare presets</summary>
        <button disabled={busy} onClick={()=>run(async()=>{
          const data:[string,VramEstimate][]=[]
          for(const preset of p.preset_order)data.push([preset,await invoke("estimate_vram_fit",{modelId:id,profile:p,preset})])
          rows(data)
        })}>Estimate all</button>
        {compare.map(([key,v])=><p key={key}>{key} · {v.context_size} tokens · {gib(v.total_mb)} VRAM · {v.status}</p>)}
      </details>
      <details><summary>Sampling JSON</summary><p>Copy or paste temperature, top-p, min-p, top-k and repeat penalty. Only explicit preset values transfer.</p>
        <textarea rows={5} value={sample} onChange={e=>update(e.target.value)}/>
        <button onClick={()=>run(async()=>{await navigator.clipboard.writeText(sample);message("Copied.")})}>Copy</button>
        <button onClick={()=>run(async()=>{edit({args:importSampling(current.args,sample)});message("Imported into draft.")})}>Apply JSON</button>
      </details>
      <details><summary>Previous profiles · {history.length}</summary><p>Last 12 saves across models this session. Restoring replaces this draft, including access settings. Review before saving.</p>
        {history.map(([date,old],i)=><button key={i} onClick={()=>{select(old.presets[name]?name:old.preset_order[0]);change(old);message("Previous profile in draft. Review Folders & shell before saving.")}}>{date} · {old.display_name}</button>)}
      </details>
    </>:tab==="Modes & MCP"?<>
      <h3>Operating mode</h3>
      <select disabled={busy} aria-label="Operating mode" value={access.mode} onChange={e=>{discovered([]);allow({...empty,mode:e.target.value,folders:access.folders})}}>
        {Object.keys(modes).map(k=><option disabled={!!access.folders?.length&&!["","Coding","Agent"].includes(k)} key={k} value={k}>{k||"Custom"}</option>)}
      </select>
      {!!access.folders?.length&&<p>Remove shared folders to unlock other modes.</p>}
      <p>{modes[access.mode]} {access.mode&&"Disable LAN, raw PC tools and custom MCP flags before launch."}</p>
      {local&&<>
        <label><input type="checkbox" checked={access.notes} onChange={e=>allow({notes:e.target.checked})}/> Allow this model to search saved notes</label>
        <label><input type="checkbox" checked={access.workspace} onChange={e=>allow({workspace:e.target.checked})}/> Ask for each workspace listing or Windows version command</label>
        <p>Local clients may call enabled tools. Listing reveals names only. For selected folders or unrestricted shell, open Folders &amp; shell.</p>
        <details><summary>Command decisions</summary><button onClick={()=>run(async()=>audit(await invoke("audit")))}>Refresh</button><pre>{log}</pre></details>
      </>}
      {access.mode==="Agent"&&<>
        <h3>HTTP MCP server</h3><p>One trusted private endpoint per preset. Enabled tools may send data or change remote files without another prompt. For plain SearXNG use Research.</p>
        <input disabled={busy} aria-label="MCP URL" placeholder="192.168.1.10:8000 or full /mcp URL" value={access.url} onChange={e=>url(e.target.value)}/>
        <input disabled={busy} type="file" accept=".json" onChange={e=>{const f=e.target.files?.[0];if(f)run(async()=>{
          if(f.size>16384)throw Error("JSON exceeds 16 KiB.")
          const list=Object.values(JSON.parse(await f.text()).mcpServers??{}) as Record<string,unknown>[]
          if(list.length!==1||typeof list[0].url!=="string"||Object.keys(list[0]).some(k=>!["type","url"].includes(k)))throw Error("Import a single mcpServers URL entry without credentials or commands.")
          url(list[0].url)
        })}}/>
        <button disabled={busy||!access.url} onClick={()=>run(async()=>{
          const value=access.url.trim()
          const target=/^[\d.]+:\d+$/.test(value)?"http://"+value+"/mcp":value
          const found=await invoke<string[]>("test_endpoint",{url:target})
          allow({url:target,tools:access.tools.filter(t=>found.includes(t))});discovered(found);message(found.length+" tools reported.")
        })}>Test and list tools</button>
        {Array.from(new Set([...tools,...access.tools])).map(t=><label key={t}><input type="checkbox" checked={access.tools.includes(t)} onChange={e=>allow({tools:e.target.checked?[...access.tools,t]:access.tools.filter(x=>x!==t)})}/> {t}</label>)}
      </>}
    </>:<>
      <h3>Model notebook</h3>
      <p>Paste a conversation summary or append plain text. Saved locally outside the profile. Enable retrieval in Modes & MCP under Coding or Agent. Save notes before switching tabs. Save a blank notebook to delete it.</p>
      <textarea rows={7} disabled={!ready||busy} value={text} onChange={e=>write(e.target.value)}/>
      <input type="file" disabled={!ready||busy} accept=".md,.txt" onChange={e=>{const f=e.target.files?.[0];if(f)run(async()=>{
        if(f.size>262144||!/\.(txt|md)$/i.test(f.name))throw Error("Choose a text file up to 256 KiB.")
        const data=await f.text();write(old=>old+"\n"+f.name+"\n"+data)
      })}}/>
      <button disabled={!ready||busy} onClick={()=>run(async()=>{await invoke("notebook",{modelId:id,text});message(text?"Saved notes.":"Removed notebook.")})}>Save notes separately</button>
      <h3>Search notes and saved evidence</h3>
      <input placeholder="Keywords or evidence ID" value={query} onChange={e=>{sources([]);search(e.target.value)}}/>
      {query.trim().length>=3&&text.split("\n").filter(l=>l.toLowerCase().includes(query.trim().toLowerCase())).slice(0,5).map((l,i)=><p key={i}>{l.slice(0,500)}</p>)}
      <button disabled={busy||query.trim().length<3} onClick={()=>run(async()=>{
        const data=JSON.parse(await invoke<string>("saved_evidence",{query}))
        sources(data.saved_sources);message(data.saved_sources.length+" saved quote matches. Recheck dates and claims before relying on them.")
      })}>Look up saved sources</button>
      {hits.map(v=><Passage key={v.evidence_id || v.url} source={v}/>)}
    </>}
    {msg&&<strong role="status">{msg}</strong>}
  </div>
}

export function Race({snap}:{snap:ServerSnapshot}){
  const [status,show]=useState("")
  const [busy,set]=useState(false)
  const [ranking,rank]=useState<BenchmarkResult[]>([])
  const stop=useRef(false)
  useEffect(()=>()=>{stop.current=true},[])
  const names=snap.models.find(m=>m.id===snap.active_model_id)?.presets??[]
  async function start(){
    stop.current=false;set(true);rank([])
    const scores:BenchmarkResult[]=[]
    let previous=snap.active_preset
    function check(s:ServerSnapshot,key:string){
      if(stop.current||s.active_model_id!==snap.active_model_id||s.active_preset!==key||s.pending_settings||s.recovered||s.restart_queued||s.benchmark_running)throw Error("Stopped. Check the current preset.")
    }
    try{
      for(const preset of [...names.filter(n=>n!==snap.active_preset),snap.active_preset]){
        const before=await invoke<ServerSnapshot>("get_snapshot")
        check(before,previous)
        if(before.status!=="ready")throw Error("Server busy.")
        show("Preparing "+preset)
        await invoke("switch_preset",{presetName:preset})
        previous=preset
        const until=Date.now()+180000
        for(;;){
          const state=await invoke<ServerSnapshot>("get_snapshot")
          check(state,preset)
          if(state.status==="ready")break
          if(state.status!=="loading"||Date.now()>until)throw Error("Waiting stopped for "+preset)
          await new Promise(resolve=>setTimeout(resolve,900))
        }
        show("Testing "+preset)
        const result=await invoke<BenchmarkResult>("run_speed_test")
        if(result.model_id!==snap.active_model_id||result.preset!==preset||stop.current)throw Error("Comparison stopped.")
        scores.push(result)
        rank([...scores].sort((a,b)=>b.predicted_per_second-a.predicted_per_second))
      }
      const top=scores.sort((a,b)=>b.predicted_per_second-a.predicted_per_second)[0]
      show("Fastest generation · "+top.preset+" · "+top.predicted_per_second.toFixed(1)+" tok/s")
    }catch(e){show(String(e))}finally{set(false)}
  }
  return <details className="tools studio"><summary>Compare speeds</summary>
    <p>Restarts once per preset with confirmation, original last. Stopping leaves the current preset active.</p>
    {busy?<button onClick={()=>{stop.current=true;show("Stopping after the current operation")}}>Stop comparison</button>:
    <button disabled={snap.status!=="ready"||names.length<2||snap.benchmark_running||snap.pending_settings||snap.restart_queued} onClick={start}>Test all presets</button>}
    <p role="status">{status}</p>
    {ranking.length>0&&ranking[0].model_id===snap.active_model_id&&<ol className="speed-ranking">
      {ranking.map((r,i)=><li key={r.preset}>
        <strong>{i+1}. {r.preset}</strong>
        <span>{r.predicted_per_second.toFixed(1)} tok/s</span>
        <span>{r.draft_acceptance_rate==null?"":r.draft_acceptance_rate.toFixed(1)+"% MTP"}</span>
      </li>)}
    </ol>}
  </details>
}
