import {useEffect,useState} from "react"
import {decode,encode,quote,parse,toggles,sampling} from "../utils/flagCodec"
import type {DiscoveredModel} from "../types"

export function VisualFlagEditor({label,args,change,model}:{label:string,args:string[],change:(a:string[])=>void,model?:DiscoveredModel}){
 const {flags,custom}=decode(args)
 const [text,setText]=useState(quote(args))
 useEffect(()=>{if(quote(parse(text))!==quote(args))setText(quote(args))},[args,text])
 function patch(delta:Record<string,string|undefined>){
 const next={...flags}
 for(const [k,v] of Object.entries(delta)) if(v===undefined)delete next[k];else next[k]=v
 change(encode(next,custom))
 }
 const ctx=Number(flags["-c"]||32768)
 const estimate=(model?.total_bytes??0)/2**30+1.25+ctx/16384*({"q4_0":.3,"q8_0":.55}[flags["-ctk"]]??1)
 const choices={...toggles}
 if(model?.mmproj)choices["--mmproj"]=[model.mmproj,"Enable Vision","Load this model's vision projector."]
 return <details className="tools editor" open={label==="Base arguments"}>
 <summary>{label} · {args.length} tokens</summary>
 <div className="row">{Object.entries(choices).map(([k,[v,title,hint]])=>{
 const checked=flags[k]===(v??"")
 return <label key={k} title={hint}><input type="checkbox" checked={checked} onChange={()=>patch({[k]:checked?undefined:v??"",...(k==="--spec-type"?{"--spec-draft-n-max":checked?undefined:"2"}:{})})}/> {title}</label>
 })}</div>
 <div className="row" title="Smaller KV cache formats conserve VRAM.">KV cache {["f16","q8_0","q4_0"].map(v=><button key={v} aria-pressed={flags["-ctk"]===v} onClick={()=>patch({"-ctk":v,"-ctv":v})}>{v.toUpperCase()}</button>)}</div>
 <div className="row" title="Maximum context length in tokens.">Context {[16,32,64,128].map(v=><button key={v} aria-pressed={ctx===v*1024&&!!flags["-c"]} onClick={()=>patch({"-c":String(v*1024)})}>{v}K</button>)}
 <input aria-label="Custom context" type="number" min="1" value={flags["-c"]??""} onChange={e=>patch({"-c":e.target.value||undefined})}/></div>
 <div className="row">{Object.entries({Deterministic:[0,1,1,0,1],Balanced:[.7,.95,40,.05,1.05],Creative:[1.1,.98,80,.02,1.1]}).map(([k,vals])=><button key={k} onClick={()=>patch(Object.fromEntries(sampling.map((s,i)=>[s,String(vals[i])])))}>{k}</button>)}</div>
 {sampling.map((k,i)=><label className="slider" key={k}>{k}<input type="range" min="0" max={[2,1,200,1,2][i]} step={i===2?1:.01} value={flags[k]??[.7,.95,40,.05,1][i]} onChange={e=>patch({[k]:e.target.value})}/>{flags[k]??"inherit"}</label>)}
 {model&&<div title="Approximation assuming full offload, 1.25 GiB overhead and 1 GiB per 16K F16 context. Actual use varies by architecture.">Estimated VRAM · {estimate.toFixed(1)} / 20 GiB · {estimate>20?"Likely OOM":estimate>17?"Tight · Enable Q8 KV":"Safe"}<progress className="w-full" max="20" value={estimate}/></div>}
 <label>Custom Arguments<input className="w-full font-mono" value={text} onChange={e=>{setText(e.target.value);change(parse(e.target.value))}}/></label>
 <div className="row"><button onClick={()=>change(["-fa","on","--load-mode","mmap","--lazy-mode","on","-ngl","99","-ctk","q8_0","-ctv","q8_0","-c","16384",...custom])}>Reset to Safe ROCm Defaults</button></div>
 </details>
}

import {invoke} from "@tauri-apps/api/core"
import type {ModelProfileConfig} from "../types"
export function Preview(props:{profile?:ModelProfileConfig,preset?:string,fallback?:string[]}){
 const [cmd,set]=useState("")
 useEffect(()=>{let active=true
 const t=setTimeout(()=>invoke<string[]>("preview_command",{...props}).then(v=>{if(active)set(v.map(arg=>/\s/.test(arg)?'"'+arg+'"':arg).join(" "))}).catch(()=>set("")),100)
 return ()=>{active=false;clearTimeout(t)}
 },[props.profile,props.preset,props.fallback])
 return <div className="tools row"><textarea aria-label="Command Preview" className="font-mono flex-1 text-xs" readOnly value={cmd}/><button disabled={!cmd} onClick={()=>navigator.clipboard.writeText(cmd)}>Copy Command</button></div>
}
