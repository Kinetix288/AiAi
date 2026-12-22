import type { ModelProfileConfig } from "../types"
const fitKeys=["-ngl","--gpu-layers","--n-gpu-layers","-fa","--flash-attn","-c","--ctx-size","-np","--parallel","-ctk","--cache-type-k","-ctv","--cache-type-v","--cache-ram","-cram"]
const toggles=["--kv-offload","--no-kv-offload","-nkvo","-kvo"]
const key=(s:string)=>s.split("=")[0].replaceAll("_","-")
function strip(args:string[],names:string[],bools:string[]=[]){
  return args.filter((arg,i)=>!names.includes(key(arg))&&!bools.includes(key(arg))&&
    !(i>0&&names.includes(key(args[i-1]))&&!args[i-1].includes("=")&&(!arg.startsWith("-")||/^-\d/.test(arg))))
}
export function tune(profile:ModelProfileConfig,preset:string,layers:number,ctx:number,ram:boolean){
  if(profile.extra_args.some(a=>[...fitKeys,...toggles].includes(key(a)))||profile.base_args.some(a=>toggles.includes(key(a)))&&!profile.memory)
    throw Error("Remove shared placement or extra memory flags under Model before applying this plan.")
  const p=structuredClone(profile)
  const args=strip(p.presets[preset].args,fitKeys,toggles)
  args.push("-ngl",String(layers),"-fa","on")
  if(p.memory) Object.assign(p.memory,{context:ctx,ram_kv:ram})
  else args.push("-c",String(ctx),"-ctk","q8_0","-ctv","f16","-np","1",ram?"--no-kv-offload":"--kv-offload","--cache-ram","0")
  p.presets[preset].args=args
  return p
}
const range:Record<string,number>={"--temp":5,"--top-p":1,"--min-p":1,"--top-k":10000,"--repeat-penalty":10}
export function sampling(args:string[]){
  const values:Record<string,number>={}
  args.forEach((s,i)=>{
    const k=key(s)
    if(Object.hasOwn(range,k))values[k]=Number(s.split("=")[1]??args[i+1])
  })
  return JSON.stringify(values,null,2)
}
export function importSampling(args:string[],text:string){
  const values=JSON.parse(text)
  if(!values||Array.isArray(values)||!Object.keys(values).length)throw Error("Paste numeric sampling settings first.")
  const result=strip(args,Object.keys(values))
  for(const [k,v] of Object.entries(values)){
    if(!Object.hasOwn(range,k)||typeof v!=="number"||!Number.isFinite(v)||v<0||v>range[k]||(k==="--top-k"&&!Number.isInteger(v)))throw Error("Unsupported sampling setting or value for "+k)
    result.push(k,String(v))
  }
  return result
}
export function diagnose(log:string){
  if(/quantized V cache requires|flash_attn.*required/i.test(log))return "Enable Flash Attention or switch V cache to F16. Optimize applies both."
  if(/out of memory|failed to allocate|hipErrorOutOfMemory|unable to allocate/i.test(log))return "Memory allocation failed. Try fewer GPU layers, a shorter context or RAM-backed KV."
  if(/address already in use|failed to bind|port conflict/i.test(log))return "Another process may be listening on this port. Choose a free port."
  if(/unknown model architecture|unsupported model|unknown tensor type/i.test(log))return "This runtime may lack support for the GGUF architecture or quantization. Check runtime compatibility."
  if(/unknown argument|invalid argument|unrecognized option/i.test(log))return "Check the reported flag against Launch options for this runtime."
  if(/failed to open|no such file|missing shard/i.test(log))return "Check the model path, all split files and read permissions."
  return ""
}
