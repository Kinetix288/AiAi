import {useEffect,useState} from "react"
import {invoke} from "@tauri-apps/api/core"
import type {ServerSnapshot} from "../types"

export const copyApi=(port:number)=>navigator.clipboard.writeText("http://127.0.0.1:"+port+"/v1")
export function CommandPalette({snap,tabs,jump,error}:{snap:ServerSnapshot,tabs:string[],jump:(id:string)=>void,error:(msg:string)=>void}){
 const [open,show]=useState(false),[query,set]=useState(""),[index,select]=useState(0)
 useEffect(()=>{
 const key = (e: KeyboardEvent) => {
   if (e.key === "Escape" && open) {
     e.preventDefault();
     show(false);
     return;
   }
   if (e.repeat || e.isComposing || !e.ctrlKey || e.key.toLowerCase() !== "k") return;
   if (!open && e.target instanceof HTMLElement &&
       (e.target.isContentEditable || e.target.closest("input,textarea,select"))) return;
   e.preventDefault();
   show(o => !o);
   set("");
   select(0);
 }
 window.addEventListener("keydown",key);return ()=>window.removeEventListener("keydown",key)
 },[open])
 if(!open)return null
 const actions:Record<string,()=>unknown>={
 "Copy Local API URL":()=>copyApi(snap.port),
 }
 Object.entries({"Start server":"wake_or_load","Sleep server":"unload_server","Restart server":"restart_server","Open chat":"open_web_ui","Run speed test":"run_speed_test","Toggle LAN":"toggle_lan_mode","Check updates":"check_updates_now"}).forEach(([k,v])=>actions[k]=()=>invoke(v))
 for(const m of snap.models)actions["Model · "+m.display_name+" / "+m.id]=()=>invoke("switch_model",{modelId:m.id})
 for(const presetName of snap.models.find(m=>m.id===snap.active_model_id)?.presets??[]) actions["Preset · "+presetName]=()=>invoke("switch_preset",{presetName})
 for(const id of tabs){
   const title=id==="console"?"Dashboard":id==="config"?"Preferences":id[0].toUpperCase()+id.slice(1)
   actions["Go to "+title]=()=>jump(id)
 }
 const items=Object.keys(actions).filter(k=>k.toLowerCase().includes(query.toLowerCase()))
 async function run(k:string){if(!k)return;show(false);try{await actions[k]()}catch(e){error(String(e))}}
 return <div className="fixed inset-0 z-[100] bg-black/70 grid place-items-center" onMouseDown={()=>show(false)}>
 <div className="tools bay w-[540px] flex flex-col gap-1" role="dialog" aria-label="Commands" onMouseDown={e=>e.stopPropagation()}>
 <input autoFocus placeholder="Search commands, models and presets" value={query} onChange={e=>{set(e.target.value);select(0)}} onKeyDown={e=>{
 if(e.key==="Escape"){e.preventDefault();e.stopPropagation();show(false)}
 if(e.key==="Enter")run(items[index])
 if(e.key==="ArrowDown"||e.key==="ArrowUp"){e.preventDefault();select((index+(e.key==="ArrowDown"?1:-1)+items.length)%(items.length||1))}
 }}/>
 <div className="max-h-[50vh] overflow-auto flex flex-col gap-1">
 {items.map((k,i)=><button key={k} className="text-left" aria-pressed={i===index} ref={el=>{if(i===index)el?.scrollIntoView({block:"nearest"})}} onClick={()=>run(k)}>{k}</button>)}
 {!items.length&&"No matching commands"}</div></div></div>
}
