import type { ModelProfileConfig } from "../types"

export interface Option {
  flag:string
  names:string[]
  value:string
  description:string
  category:string
  choices:string[]
}

export function parseHelp(text:string) {
  const options:Option[]=[]
  let section = "General"
  for (const raw of text.split(/\r?\n/)) {
    if (raw.startsWith("-----")) {
      section = raw.includes("sampling") ? "Sampling" : raw.includes("speculative") ? "Speculation" :
        raw.includes("example-specific") ? "Server" : "General"
      continue
    }
    const last=options.at(-1)
    if (!raw.startsWith("-")) {
      if (last && raw.trim() && !raw.trim().startsWith("(env:")) last.description+=" "+raw.trim()
      continue
    }
    // llama.cpp wraps long flag signatures and indents descriptions at column 40.
    const wrapped = raw.length<=40 || raw[39]!==" "
    const signature=(wrapped?raw:raw.slice(0,40)).trim()
    const match=signature.match(/^(-[\w.-]+(?:,\s*-[\w.-]+)*)(?:\s+(.+))?$/)
    if (!match) continue
    const names=match[1].split(/,\s*/)
    const flag=names.find(n=>n.startsWith("--"))??names[0]
    const value=match[2]??""
    let category=section
    if (/^--(tools|agent|ui-agent|allow-unauthenticated-tools|mcp-|ui-mcp-)/.test(flag)) category="Tools"
    else if (/^--(chat|reasoning|jinja|ui|webui)/.test(flag)) category="Chat"
    else if (/^--(ctx-|kv-|cache-|parallel|flash-attn|gpu-|load-mode|lazy-mode|threads|batch-size|ubatch-size|context-shift|fit)/.test(flag)) category="Performance"
    else if (/^--(mmproj|image-|video-|mtmd-)/.test(flag)) category="Vision"
    options.push({flag,names,value,category,description:wrapped?"":raw.slice(40).trim(),choices:[]})
  }
  for(const opt of options) {
    const {value,description,flag}=opt
    opt.description=description.trim()
    if (/^\{[^}]+\}$/.test(value)) opt.choices=value.slice(1,-1).split(",")
    else if (/^[\[<][\w|-]+\|[\w|-]+[\]>]$/.test(value)) opt.choices=value.slice(1,-1).split("|")
    else if (flag==="--spec-type") opt.choices=value.split(",")
    else if (["--lazy-mode","--load-mode","--reasoning-format"].includes(flag))
      opt.choices=Array.from(description.matchAll(/- ([\w+-]+):/g),m=>m[1])
    else if (flag==="--reasoning-effort") opt.choices=["default","minimal","low","medium","high","xhigh","max"]
    else if (/^--(cache-type-[kv]|spec-draft-type-[kv])$/.test(flag)) {
      const values=description.match(/allowed values:\s*([\w, ]+)/i)?.[1]
      if(values) opt.choices=values.split(",").map(s=>s.trim()).filter(Boolean)
    }
  }
  return options
}

export function availableTools(options:Option[]) {
  const help=options.find(o=>o.flag==="--tools")?.description??""
  return help.match(/available tools:\s*(\w+(?:,\s*\w+)*)/i)?.[1].split(/,\s*/)??[]
}

export function restriction(opt:Option, profile:ModelProfileConfig) {
  if (/removed|deprecated and ignored/i.test(opt.description)) return "Unavailable in this runtime"
  if (["--help","--version","--cache-list","--completion-bash","--list-devices"].includes(opt.flag)) return "This action exits the server"
  if (["--model","--alias","--lora","--slot-save-path"].includes(opt.flag)) return "Managed by Models or Preferences"
  if (["--host","--port","--api-key","--api-key-file","--hf-token","--allow-unauthenticated-tools"].includes(opt.flag)) return "Managed by network and credential settings"
  if (opt.flag==="--agent") return "Use the individual tool switches instead"
  if (["--mcp-servers-config","--mcp-servers-json"].includes(opt.flag)) return "Use Web search or custom arguments for trusted MCP servers"
  if (profile.memory && ["--cache-type-k","--cache-type-v","--parallel","--cache-ram","--cache-disk",
    "--cache-disk-max-size","--kv-offload","--kv-unified-per-slot"].includes(opt.flag)) return "Managed by Memory & context"
  return ""
}

function locations(tokens:string[], opt:Option) {
  const found:{start:number,count:number,name:string,value:string}[]=[]
  for(let i=0;i<tokens.length;i++){
    const token=tokens[i], eq=token.indexOf("=")
    const name=eq<0?token:token.slice(0,eq)
    if(!opt.names.includes(name)) continue
    const values:string[]=eq<0?[]:[token.slice(eq+1)]
    let count=1
    const arity=opt.value==="START END"?2:opt.value?1:0
    while(values.length<arity && i+count<tokens.length && !/^--?[a-z]/i.test(tokens[i+count])) {
      values.push(tokens[i+count++])
    }
    found.push({start:i,count,name,value:values.join(" ")})
  }
  return found
}

function layers(p:ModelProfileConfig, preset:string) {
  return [p.base_args,p.presets[preset]?.args??[],p.extra_args]
}

export function current(p:ModelProfileConfig, preset:string, opt:Option) {
  if(opt.flag==="--ctx-size" && p.memory) return {name:"-c",value:String(p.memory.context),layer:3}
  const all=layers(p,preset)
  for(const layer of [2,1,0]){
    const hit=locations(all[layer],opt).at(-1)
    if(hit) return {...hit,layer}
  }
}

export function updateOption(p:ModelProfileConfig,preset:string,opt:Option,name:string|null,value="") {
  const next=structuredClone(p)
  if (opt.flag==="--ctx-size" && next.memory) {
    next.memory.context=Number(value)
    return next
  }
  if(opt.flag==="--tools" && name===null) {
    // Removing the final tool must not reveal a hidden inherited shell grant.
    for(const args of layers(next,preset)) {
      for(const match of locations(args,opt).reverse()) args.splice(match.start,match.count)
    }
    return next
  }
  const layer=current(p,preset,opt)?.layer??1
  const tokens=layers(next,preset)[layer]
  const found=locations(tokens,opt)
  const hit=found.at(-1)
  const replacement=name ? [name,...(opt.value ? opt.value==="START END" ? value.split(/\s+/,2) : [value] : [])] : []
  if(hit) tokens.splice(hit.start,hit.count,...replacement)
  else tokens.push(...replacement)
  return next
}

export function selectedTools(value:string, available:string[]) {
  return value==="all" ? [...available] : value.split(",").map(x=>x.trim()).filter(Boolean)
}

export function defaultValue(opt:Option) {
  const value=opt.description.match(/\(default:\s*([^)]*)\)/i)?.[1]?.trim()
  if(opt.choices.length) return value && opt.choices.includes(value)?value:opt.choices[0]
  return value && /^-?\d+(\.\d+)?$/.test(value)?value:""
}
