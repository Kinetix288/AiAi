import {invoke} from "@tauri-apps/api/core"
import {useMemo,useState} from "react"
import type {ModelProfileConfig} from "../types"
import {availableTools,current,defaultValue,restriction,selectedTools,updateOption,type Option} from "../utils/launchOptions"

const toolLabels:Record<string,string>={
  exec_shell_command:"Run commands on this PC",read_file:"Read files",write_file:"Write files",
  edit_file:"Edit files",file_glob_search:"Find files by name",grep_search:"Search file contents",get_info:"Get system information"
}
const labels:Record<string,string>={
  "--ctx-size":"Context length", "--gpu-layers":"Layers on GPU", "--flash-attn":"Flash Attention",
  "--threads":"CPU threads", "--jinja":"Jinja chat templates", "--parallel":"Parallel slots",
  "--temp":"Temperature", "--n-predict":"Maximum output tokens","--predict":"Maximum output tokens",
  "--tools-runtime":"Tool execution environment", "--spec-type":"Speculative decoding",
  "--cache-type-k":"Key cache format","--cache-type-v":"Value cache format","--chat-template":"Chat template"
}
function label(flag:string) {
  return labels[flag] ?? flag.replace(/^--?/,"").replaceAll("-"," ").replace(/^./,s=>s.toUpperCase())
}

type Props={
  profile:ModelProfileConfig
  preset:string
  options:Option[]
  lan:boolean
  running:boolean
  change:(profile:ModelProfileConfig)=>void
}

function ToolPicker({profile,preset,options,lan,running,change}:Props) {
  const [registered,setRegistered]=useState("")
  const [checking,setChecking]=useState(false)
  async function checkServer() {
    setChecking(true)
    try {
      const names=await invoke<string[]>("registered_pc_tools")
      setRegistered(names.length ? "Running server: "+names.map(n=>toolLabels[n]??n).join(", ") : "No PC tools registered on the running server.")
    }catch{setRegistered("Could not read the running server’s tools. Wait until it is ready.")}
    finally{setChecking(false)}
  }
  const available=availableTools(options)
  const tools=options.find(o=>o.flag==="--tools")
  const runtime=options.find(o=>o.flag==="--tools-runtime")
  const remote=runtime && current(profile,preset,runtime)
  if(!tools || !available.length) return <p>Built-in tools are unavailable in this runtime.</p>
  const active=current(profile,preset,tools)
  const chosen=selectedTools(active?.value??"",available)
  const shell="exec_shell_command"
  function toggle(tool:string,enabled:boolean){
    if (!tools) return
    const list=enabled?[...chosen,tool]:chosen.filter(t=>t!==tool)
    change(updateOption(profile,preset,tools,list.length?"--tools":null,list.join(",")))
  }
  function check(tool:string) {
    const checked=chosen.includes(tool)
    return <label key={tool} title={tool}>
      <input type="checkbox" checked={checked} disabled={lan&&!checked}
        onChange={event=>toggle(tool,event.target.checked)}/>
      {tool===shell&&remote?"Run commands in configured tools runtime":toolLabels[tool]??tool}
    </label>
  }
  return <section className="pc-tools">
    <div className="flex items-center justify-between gap-2">
      <strong>PC tools <code>--tools</code></strong>
      <small>{active && active.layer!==1?"Shared across presets":preset} · {chosen.length} selected</small>
    </div>
    {available.includes(shell)&&<div className="shell-choice">{check(shell)}</div>}
    {lan && <p role="alert">Switch off LAN mode before enabling PC tools.</p>}
    {remote && <p>A separate tool runtime is set. Clear Tools runtime for local commands.</p>}
    <p>Shell access lets local clients run commands with your Windows permissions. This can change or delete files. Only enable it for trusted sessions.</p>
    {chosen.includes(shell)&&<p className="option-hint">The launch prompt grants access for the entire session. Avoid untrusted chats, websites and documents.</p>}
    <details className="other-tools">
      <summary>File and system tools</summary>
      <div>{available.filter(t=>t!==shell).map(check)}</div>
    </details>
    {running && !lan && <div className="row">
      <button disabled={checking} onClick={checkServer}>{checking?"Checking…":"Check running tools"}</button>
      {registered && <small role="status">{registered}</small>}
    </div>}
    {chosen.length>0&&<p role="status">Save and restart, then approve the Windows prompt. In Chat, enable Server Tools and review each tool call. Use a tool-capable model and template. Stop the server to revoke current access.</p>}
  </section>
}

function OptionRow({profile,preset,opt,change}:Props & {opt:Option}) {
  const hit=current(profile,preset,opt)
  const reason=restriction(opt,profile)
  const locked=!!reason
  const name=hit?.name??opt.flag
  const value=hit?.value??""
  const negative=opt.names.find(n=>n.startsWith("--no-") && n!==opt.flag)
  const title=label(opt.flag)
  const managedContext=hit?.layer===3
  const set=(flag:string|null,v="")=>change(updateOption(profile,preset,opt,flag,v))
  return <div className="option-row">
    <div className="option-line">
      <label>
        <input type="checkbox" disabled={locked||managedContext} checked={!!hit}
          onChange={e=>set(e.target.checked?opt.flag:null,defaultValue(opt))}/>
        {title}
      </label>
      <code>{opt.flag}</code>
      {hit&&!locked && negative && <select aria-label={title+" state"} value={name.startsWith("--no-")||name.startsWith("-no")||name==="-nkvo"?"off":"on"}
          onChange={e=>set(e.target.value==="on"?opt.flag:negative)}>
          <option value="on">On</option><option value="off">Off</option>
      </select>}
      {hit&&!locked&&opt.value && (opt.choices.length ?
        <select aria-label={title+" value"} value={value} onChange={e=>set(name,e.target.value)}>
          {!opt.choices.includes(value)&&<option value={value}>{value||"Choose a value"}</option>}
          {opt.choices.map(choice=><option key={choice}>{choice}</option>)}
        </select> :
        <input aria-label={title+" value"} type="text" placeholder={opt.value} value={value}
          onChange={e=>set(name,e.target.value)} />)}
    </div>
    {reason && <div className="option-hint">{reason}</div>}
    {!locked&&hit&&hit.layer!==1&&<div className="option-hint">{managedContext?"Memory & context":"Shared argument"} · affects all presets</div>}
    <small>{opt.description}</small>
  </div>
}

export function LaunchOptions(props:Props) {
  const [query,setQuery]=useState("")
  const [group,setGroup]=useState("All")
  const [only,setOnly]=useState(false)
  const {options,profile,preset}=props
  const groups=useMemo(()=>["All",...new Set(options.map(o=>o.category))],[options])
  const filter=query.trim().toLowerCase()
  const shown=options.filter(opt=>opt.flag!=="--tools"&&(group==="All"||opt.category===group)&&
    (!only||current(profile,preset,opt)) &&
    [label(opt.flag),...opt.names,opt.description].join(" ").toLowerCase().includes(filter))
  return <div className="tools launch-options">
    <ToolPicker {...props}/>
    <div className="option-filter">
      <input aria-label="Search launch options" placeholder="Search settings or flags" value={query} onChange={e=>setQuery(e.target.value)}/>
      <select aria-label="Option category" value={group} onChange={e=>setGroup(e.target.value)}>
        {groups.map(name=><option key={name}>{name}</option>)}
      </select>
      <label><input type="checkbox" checked={only} onChange={e=>setOnly(e.target.checked)}/> Configured only</label>
    </div>
    <small>{shown.length} settings · Unchecked uses the runtime default or inherited value.</small>
    {shown.map(opt=><OptionRow {...props} opt={opt} key={opt.flag}/>)}
    {!shown.length&&<p>No matching settings. Try another category or clear the search.</p>}
  </div>
}
