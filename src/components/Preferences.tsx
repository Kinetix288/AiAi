import {CitationCheck} from "./CitationCheck"
import {useState,useEffect} from "react"
import {invoke} from "@tauri-apps/api/core"
import {listen} from "@tauri-apps/api/event"
import {MemorySettings} from "./MemorySettings"
import {SearchSettings} from "./SearchSettings"
import type {DiscoveredModel,ServerSnapshot} from "../types"
import {VisualFlagEditor,Preview} from "./VisualFlagEditor"
type MigrationPreview={current_dir:string,current_free_bytes:number,target_dir:string,file_count:number,total_bytes:number,target_free_bytes:number,required_bytes:number,conflicts:string[],has_enough_space:boolean}
type MigrationProgress={stage:string,current_file:string,file_index:number,file_total:number,bytes_copied:number,total_bytes:number,percent:number}
const fmtGiB=(b:number)=>(b/1073741824).toFixed(1)+" GiB"
type Settings={ui:{accent:string,scale:number,notify_on_ready:boolean},downloads:{download_connections:number,download_bandwidth_mbps:number,hf_token:string},args:string[]}
function theme({accent,scale}:Settings["ui"]){
 if(!/^#[a-f0-9]{6}$/i.test(accent))return
 const style=document.documentElement.style
 style.setProperty("--chosen-accent",accent)
 // Match the displayed tint when choosing the foreground for action buttons.
 const [r,g,b]=[1,3,5].map((i,n)=>{
   const c=(parseInt(accent.slice(i,i+2),16)*.64+[216,220,228][n]*.36)/255
   return c<=.04045?c/12.92:((c+.055)/1.055)**2.4
 })
 style.setProperty("--accent-ink",r*.2126+g*.7152+b*.0722>.179?"#000":"#fff")
 style.setProperty("zoom",String(scale/100))
}
export function Preferences({visible,model,error,server}:{server:ServerSnapshot,visible:boolean,model?:DiscoveredModel,error:(s:string)=>void}){
 const [settings,set]=useState<Settings>(),[note,msg]=useState("")
 const [targetDir,setTargetDir]=useState(""),[migPreview,setMigPreview]=useState<MigrationPreview|null>(null)
 const [migProg,setMigProg]=useState<MigrationProgress|null>(null),[migBusy,setMigBusy]=useState(false),[copyModels,setCopyModels]=useState(true)
 useEffect(()=>{
  let active=true
  let unlisten:(()=>void)|undefined
  listen<MigrationProgress>("model-migration-progress",e=>{if(active)setMigProg(e.payload)}).then(fn=>{if(active)unlisten=fn;else fn()})
  return ()=>{active=false;unlisten?.()}
 },[])
 async function action(action:string){
 try{
 const prevScale=settings?.ui.scale
 const result=await invoke<Settings>("preferences",{action,...settings})
 if(action!=="snapshot"){
  set(result);theme(result.ui)
  if(action==="restore"&&prevScale!==undefined&&result.ui.scale!==prevScale){
   invoke("apply_window_scale",{scale:result.ui.scale}).catch(()=>{})
  }
 }
 msg(({save:"Settings saved",restore:"Snapshot restored",snapshot:"Saved current configuration to cache/config.backup.toml"} as Record<string,string>)[action]??"")
 }catch(e){error(String(e))}
 }
 useEffect(()=>{action("get")},[])
 if(!visible||!settings)return null
 const {ui,downloads,args}=settings
 function appearance(delta:Partial<Settings["ui"]>){
  const next={...ui,...delta}
  theme(next)
  set({...settings!,ui:next})
  if(delta.scale!==undefined&&delta.scale!==ui.scale){
   invoke("apply_window_scale",{scale:delta.scale}).catch(e=>error(String(e)))
  }
 }
 function download(delta:Partial<Settings["downloads"]>){set({...settings!,downloads:{...downloads,...delta}})}
 return <section className="tools bay appearance">
 <h2>Appearance</h2>
 <div className="setting-label">Accent color</div>
 <div className="row">{["#FF4D1A","#0A84FF","#30D158","#E03131","#FF9F0A","#D1D5DB"].map(accent=><button key={accent} title={accent} aria-label={accent} style={{background:accent,width:28,height:28,borderRadius:99,outline:ui.accent===accent?"2px solid white":""}} onClick={()=>appearance({accent})}/>)}
 <input type="color" aria-label="Custom accent" value={ui.accent} onChange={e=>appearance({accent:e.target.value})}/>
 <input aria-label="Hex color" size={8} maxLength={7} value={ui.accent} onChange={e=>appearance({accent:e.target.value})}/>
 </div><div className="row"><span className="setting-label">Window scale</span> {[100,110,125].map(scale=><button key={scale} aria-pressed={ui.scale===scale} onClick={()=>appearance({scale})}>{scale}%</button>)}</div>
 <h2>Downloads &amp; notifications</h2>
 <div className="download-settings"><label>Connections <input type="number" min={1} max={16} value={downloads.download_connections} onChange={e=>download({download_connections:+e.target.value})}/></label>
 <label>Bandwidth (Mbps, 0 unlimited) <input type="number" min={0} value={downloads.download_bandwidth_mbps} onChange={e=>download({download_bandwidth_mbps:+e.target.value})}/></label>
 <label>HF token <input type="password" autoComplete="off" placeholder="Optional · local TOML" value={downloads.hf_token} onChange={e=>download({hf_token:e.target.value})}/></label>
 <label><input type="checkbox" checked={ui.notify_on_ready} onChange={e=>appearance({notify_on_ready:e.target.checked})}/> Ready chime &amp; toast</label></div>
 <VisualFlagEditor model={model} label="OOM fallback" args={args} change={args=>set({...settings,args})}/>
 <details className="editor"><summary>Command preview</summary><Preview fallback={args}/></details>
 <div className="row"><button className="primary" onClick={()=>action("save")}>Save Settings</button><button onClick={()=>action("snapshot")}>Snapshot Saved Config</button><button onClick={()=>action("restore")}>Restore Snapshot</button>{note}</div>
 <MemorySettings key={server.active_model_id} server={server}/>
 <SearchSettings server={server}/>
 <CitationCheck/>
 <details className="editor">
  <summary>Model storage relocation</summary>
  <div className="row">
   <input className="flex-1 font-mono" placeholder="New absolute models directory (e.g. D:\AI-Models)" value={targetDir} onChange={e=>{setTargetDir(e.target.value);setMigPreview(null)}} disabled={migBusy}/>
   <button disabled={migBusy||!targetDir.trim()} onClick={async()=>{try{setMigPreview(await invoke<MigrationPreview>("preview_model_migration",{targetDir}))}catch(e){error(String(e))}}}>Preview</button>
  </div>
  {migPreview&&<div className="flex flex-col gap-1.5 text-xs text-[var(--secondary)]">
   <div className="font-mono">Current: {migPreview.current_dir} ({fmtGiB(migPreview.current_free_bytes)} free)</div>
   <div className="font-mono">Target: {migPreview.target_dir} ({fmtGiB(migPreview.target_free_bytes)} free · {migPreview.file_count} GGUFs · {fmtGiB(migPreview.total_bytes)})</div>
   {migPreview.conflicts.length>0&&<div className="text-[var(--warn)]">{migPreview.conflicts.length} existing file(s) in target will be overwritten after verification.</div>}
   {copyModels&&!migPreview.has_enough_space&&<div className="text-[var(--danger)]">Insufficient free disk space on target drive (need {fmtGiB(migPreview.required_bytes)}).</div>}
   <div className="row">
    <label><input type="checkbox" checked={copyModels} disabled={migBusy} onChange={e=>setCopyModels(e.target.checked)}/> Copy &amp; SHA-256 verify existing GGUFs (originals kept untouched)</label>
    <button disabled={migBusy||(copyModels&&!migPreview.has_enough_space)} onClick={async()=>{setMigBusy(true);setMigProg(null);try{const dest=await invoke<string>("start_model_migration",{targetDir:migPreview.target_dir,copyFiles:copyModels});msg(`Models directory updated to ${dest} (originals preserved)`);setMigPreview(null);setTargetDir("")}catch(e){error(String(e))}finally{setMigBusy(false)}}}>Relocate Models Directory</button>
    {migBusy&&<button onClick={()=>invoke("cancel_model_migration").catch(()=>{})}>Cancel</button>}
   </div>
  </div>}
  {migProg&&migBusy&&<div className="text-xs mt-1">{migProg.stage} {migProg.file_index}/{migProg.file_total} · {migProg.current_file} · {migProg.percent}%<progress className="w-full" max={100} value={migProg.percent}/></div>}
 </details>
 </section>
}
