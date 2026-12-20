import {useState,useEffect} from "react"
import {invoke} from "@tauri-apps/api/core"
import type {DiscoveredModel} from "../types"
import {VisualFlagEditor,Preview} from "./VisualFlagEditor"
type Settings={ui:{accent:string,scale:number,notify_on_ready:boolean},downloads:{download_connections:number,download_bandwidth_mbps:number,hf_token:string},args:string[]}
function theme({accent,scale}:Settings["ui"]){
 if(!/^#[a-f0-9]{6}$/i.test(accent))return
 const style=document.documentElement.style
 style.setProperty("--accent",accent)
 const [r,g,b]=[1,3,5].map(i=>{const c=parseInt(accent.slice(i,i+2),16)/255;return c<=.04045?c/12.92:((c+.055)/1.055)**2.4})
 style.setProperty("--accent-ink",r*.2126+g*.7152+b*.0722>.179?"#000":"#fff")
 style.setProperty("zoom",String(scale/100))
}
export function Preferences({visible,model,error}:{visible:boolean,model?:DiscoveredModel,error:(s:string)=>void}){
 const [settings,set]=useState<Settings>(),[note,msg]=useState("")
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
 return <section className="tools bay flex flex-col gap-3">
 <h2>Appearance &amp; downloads</h2>
 <div className="row">{["#FF4D1A","#0A84FF","#30D158","#E03131","#FF9F0A","#D1D5DB"].map(accent=><button key={accent} title={accent} aria-label={accent} style={{background:accent,width:28,height:28,borderRadius:99,outline:ui.accent===accent?"2px solid white":""}} onClick={()=>appearance({accent})}/>)}
 <input type="color" aria-label="Custom accent" value={ui.accent} onChange={e=>appearance({accent:e.target.value})}/>
 <input aria-label="Hex color" size={8} maxLength={7} value={ui.accent} onChange={e=>appearance({accent:e.target.value})}/>
 {[100,110,125].map(scale=><button key={scale} aria-pressed={ui.scale===scale} onClick={()=>appearance({scale})}>{scale}%</button>)}</div>
 <div className="row"><label>Connections <input type="number" min={1} max={16} value={downloads.download_connections} onChange={e=>download({download_connections:+e.target.value})}/></label>
 <label>Mbps · 0 unlimited <input type="number" min={0} value={downloads.download_bandwidth_mbps} onChange={e=>download({download_bandwidth_mbps:+e.target.value})}/></label>
 <label>HF token <input type="password" autoComplete="off" placeholder="Optional · local TOML" value={downloads.hf_token} onChange={e=>download({hf_token:e.target.value})}/></label>
 <label><input type="checkbox" checked={ui.notify_on_ready} onChange={e=>appearance({notify_on_ready:e.target.checked})}/> Ready chime &amp; toast</label></div>
 <VisualFlagEditor model={model} label="OOM fallback" args={args} change={args=>set({...settings,args})}/>
 <Preview fallback={args}/>
 <div className="row"><button onClick={()=>action("save")}>Save Settings</button><button onClick={()=>action("snapshot")}>Snapshot Saved Config</button><button onClick={()=>action("restore")}>Restore Snapshot</button>{note}</div>
 </section>
}
