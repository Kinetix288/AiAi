import {FolderPlus,Terminal,FolderOpen,ShieldCheck} from "lucide-react"
import {invoke} from "@tauri-apps/api/core"
import {useMemo,useState} from "react"
import type {ModelProfileConfig} from "../types"
import {availableTools,current,defaultValue,restriction,selectedTools,updateOption,type Option} from "../utils/launchOptions"

const toolLabels:Record<string,string>={
  find_notes:"Search model notebook", list_shared_folder:"List shared folders",read_shared_text:"Read shared text files",
  list_workspace:"List workspace",workspace_tree:"List workspace directories",windows_version:"Check Windows version",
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

export function ToolPicker({profile,preset,options,lan,running,change,error}:Props & {error:string}) {
  const item=profile.presets[preset]
  const access=item.access??{mode:"",url:"",notes:false,workspace:false,tools:[],folders:[]}
  const folders=access.folders??[]
  const folderMode=["","Coding","Agent"].includes(access.mode)
  const [issue,report]=useState("")
  const [picking,setPicking]=useState(false)
  function share(paths:string[]){
    change({...profile,presets:{...profile.presets,[preset]:{...item,access:{...access,folders:paths}}}})
  }
  async function pick(){
    setPicking(true);report("")
    try{
      const path=await invoke<string|null>("pick_shared_folder")
      if(!path)return
      if(folders.some(f=>f.toLowerCase()===path.toLowerCase()))return report("Already shared.")
      share([...folders,path])
    }catch(e){report(String(e))}finally{setPicking(false)}
  }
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
  const toolFlag=tools??{flag:"--tools",names:["--tools"],value:"list",category:"",choices:[],description:""}
  const active=current(profile,preset,toolFlag)
  const chosen=selectedTools(active?.value??"",available)
  const shell="exec_shell_command"
  const shared=!!active&&active.layer!==1
  const blocked=lan||!!access.mode||folders.length>0||picking
  function toggle(tool:string,enabled:boolean){
    if (!tools) return
    const list=enabled?[...chosen,tool]:chosen.filter(t=>t!==tool)
    change(updateOption(profile,preset,tools,list.length?"--tools":null,list.join(",")))
  }
  function check(tool:string) {
    const checked=chosen.includes(tool)
    return <label key={tool} title={tool}>
      <input type="checkbox" checked={checked} disabled={picking||(blocked&&!checked)}
        onChange={event=>toggle(tool,event.target.checked)}/>
      <span>{tool===shell&&remote?"Run commands in configured tools runtime":toolLabels[tool]??tool}</span>
    </label>
  }
  return <div className="tools pc-access">
    <div className="access-intro"><div><h3>Folders &amp; shell</h3>
      <p>Choose what <strong>{preset}</strong> can use after launch.</p></div>
      <span>{access.mode||"Custom"} · {active?"PC tools":folders.length?folders.length+" shared":"No folders or shell"}</span>
    </div>
    {lan&&<p role="alert">Turn off LAN mode in Preferences to enable local access.</p>}
    {access.mode&&<div className="access-notice">
      <p>{access.mode} mode {folderMode?"allows shared folders only here":"disables these controls"}. Shell requires Custom. Switching clears this preset’s managed MCP and notebook selections in the draft.</p>
      <button disabled={picking} onClick={()=>change({...profile,presets:{...profile.presets,[preset]:{...item,access:{mode:"",notes:false,workspace:false,url:"",tools:[],folders}}}})}>Switch to Custom</button>
    </div>}
    <section className="access-card">
      <div className="access-title"><FolderOpen size={18}/><h3>Shared folders</h3><span>Read only</span></div>
      <p>Approve each listing or text read in Windows. Includes subfolders. UTF-8 files up to 32 KiB.</p>
      {folders.map((path,i)=><div className="access-path" key={path}><code>{path}</code><button disabled={picking} onClick={()=>share(folders.filter((_,n)=>n!==i))}>Remove</button></div>)}
      {active?<p className="option-hint">Turn off unrestricted tools below to limit access to selected folders.</p>:
      <button className="add-share" disabled={!folderMode||lan||picking||folders.length>=8} onClick={pick}><FolderPlus size={16}/>{picking?"Choosing…":"Add folder"}</button>}
      {issue&&<p role="alert">{issue}</p>}
    </section>
    <section className="access-card">
      <div className="access-title"><Terminal size={18}/><h3>Shell access</h3><span>Session-wide</span></div>
      {error?<p role="alert">{error}</p>:!options.length?<p>Checking installed tools…</p>:
        available.includes(shell)?<div className="shell-choice">{check(shell)}</div>:<p>This runtime does not advertise shell access.</p>}
      <p>Shell can read, change or delete files anywhere your Windows account can. Local clients can run commands after one approval at launch.</p>
      {folders.length>0&&<p className="option-hint">Remove shared folders first. Shell and unrestricted file tools bypass folder limits.</p>}
      {remote&&<p role="alert">A tools runtime is configured. Clear Tools runtime in Launch options for local execution.</p>}
      {shared&&<p role="alert">Your existing tool flag is shared. Changes here affect multiple presets.</p>}
      {available.length>1&&<details className="other-tools" open={chosen.some(t=>t!==shell)||undefined}>
        <summary>Unrestricted file and system tools</summary>
        <div>{available.filter(t=>t!==shell).map(check)}</div>
      </details>}
      {active&&<button disabled={picking} onClick={()=>change(updateOption(profile,preset,toolFlag,null))}>Remove PC tools including shared flags</button>}
    </section>
    <div className="access-guide"><ShieldCheck size={17}/><div>
      <strong>{running?"Apply & Restart to change the current session":"Save profile and launch the model"}</strong>
      <p>Approve Windows prompts, then enable Server Tools in Chat. Stop the server to revoke live access immediately.</p>
      {running&&!lan&&<button disabled={checking} onClick={checkServer}>{checking?"Checking…":"Check running tools"}</button>}
      {registered&&<p role="status">{registered}</p>}
    </div></div>
  </div>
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

export function LaunchOptions(props:Props & {openAccess:()=>void}) {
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
    <button className="open-access" onClick={props.openAccess}>Folders &amp; shell →</button>
    <div className="option-filter">
      <input aria-label="Search launch options" placeholder="Search settings or flags" value={query} onChange={e=>setQuery(e.target.value)}/>
      <select aria-label="Option category" value={group} onChange={e=>setGroup(e.target.value)}>
        {groups.map(name=><option key={name}>{name}</option>)}
      </select>
      <label><input type="checkbox" checked={only} onChange={e=>setOnly(e.target.checked)}/> Configured only</label>
    </div>
    <small>{shown.length} settings · Unchecked uses the runtime default or inherited value.</small>
    {groups.slice(1).map(category=>{
      const list=shown.filter(o=>o.category===category)
      if(!list.length)return null
      return <details className="catalog-group" key={category+filter+group+only} open={!!filter||group!=="All"||only||undefined}>
        <summary>{category} <small>{list.length} options</small></summary>
        {list.map(opt=><OptionRow {...props} opt={opt} key={opt.flag}/>)}
      </details>
    })}
    {!shown.length&&<p>No matching settings. Try another category or clear the search.</p>}
  </div>
}
