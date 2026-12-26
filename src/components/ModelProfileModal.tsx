import { Studio } from "./Studio"
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FolderSearch, Plus, Save, Trash2, X } from "lucide-react";
import type { ModelProfileConfig } from "../types";

import { LaunchOptions, ToolPicker } from "./LaunchOptions"
import { parseHelp, current, restriction, type Option } from "../utils/launchOptions"

interface ModelProfileModalProps {
  initialTab:"Preset"|"Model"|"Launch options"|"Optimize"|"Folders & shell"|"Recovery"
  lan:boolean
  modelId: string;model?:DiscoveredModel;running:boolean;initialPreset:string;
  onClose: () => void;
  onError: (msg: string) => void;
}

import { editCommand, formatCommand, verifyCommand, type CommandDraft } from "../utils/commandEditor"
import { VisualFlagEditor } from "./VisualFlagEditor";
import { VramFitBar } from "./VramFitBar";
import type { DiscoveredModel, VramEstimate } from "../types";
export function ModelProfileModal({
  modelId,model,running,initialPreset,initialTab,lan,
  onClose,
  onError,
}: ModelProfileModalProps) {
  const reviewing=initialTab==="Recovery"
  const [tab,setTab]=useState<string>(reviewing?"Preset":initialTab)
  const pc=tab==="Folders & shell"
  const optionsOpen=tab==="Launch options"||pc||tab==="Optimize"
  const showCommand=["Preset","Model","Launch options","Optimize"].includes(tab)
  const original=useRef("")
  const confirm=useRef<HTMLDialogElement>(null)
  const [decision,ask]=useState<"discard"|"restart"|"remove"|null>(null)
  useEffect(()=>{ if(decision) confirm.current?.showModal() },[decision])
  const [options,setOptions]=useState<Option[]>([])
  const [optionsError,setOptionsError]=useState("")
  const [formError,setFormError]=useState("")
  useEffect(()=>{
    if (!optionsOpen || options.length) return
    let active=true
    setOptionsError("")
    invoke<string>("launch_help").then(text=>{
      if(!active)return
      const entries=parseHelp(text)
      if(!entries.length)throw Error("No recognized options in llama-server help.")
      setOptions(entries)
    }).catch(e=>{if(active)setOptionsError(String(e))})
    return ()=>{active=false}
  },[optionsOpen,options.length])
  const [profile, setProfile] = useState<ModelProfileConfig | null>(null);
  const [preview,setPreview]=useState(initialPreset)
  const [newPresetName, setNewPresetName] = useState("");
  const commandPanel = useRef<HTMLDetailsElement>(null)
  const [command,setCommand] = useState<string[]>([])
  const [draft,setDraft] = useState<CommandDraft|null>(null)
  const [commandError,setCommandError] = useState("")
  useEffect(()=>{
    let active = true
    setCommand([])
    setCommandError("")
    if (!profile) return
    const timer = setTimeout(()=>{
      invoke<string[]>("preview_command",{profile,preset:preview})
        .then(args=>{if(active)setCommand(args)})
        .catch(()=>{if(active)setCommandError("Could not generate command preview.")})
    },100)
    return ()=>{active=false; clearTimeout(timer)}
  },[profile,preview])
  const [saving, setSaving] = useState(false);
  const [vramEst, setVramEst] = useState<VramEstimate | null>(null);

  useEffect(() => {
    if (!profile) return;
    let active = true;
    const t = window.setTimeout(() => {
      invoke<VramEstimate>("estimate_vram_fit", {
        modelId,
        profile,
        preset: preview,
      })
        .then((res) => {
          if (active) setVramEst(res);
        })
        .catch(() => {
          if (active) setVramEst(null);
        });
    }, 100);
    return () => {
      active = false;
      window.clearTimeout(t);
    };
  }, [modelId, profile, preview]);

  function handleFitContext(recommendedCtx: number) {
    if (!profile) return;
    if (profile.memory) {
      setProfile({...profile,memory:{...profile.memory,context:recommendedCtx}})
      return
    }
    const targetPreset = profile.presets[preview];
    if (!targetPreset) return;
    const cleaned: string[] = [];
    for (let i = 0; i < targetPreset.args.length; i++) {
      const tok = targetPreset.args[i];
      const name = tok.includes("=") ? tok.slice(0, tok.indexOf("=")) : tok;
      if (name === "-c" || name === "--ctx-size") {
        if (!tok.includes("=") && i + 1 < targetPreset.args.length) i++;
        continue;
      }
      cleaned.push(tok);
    }
    cleaned.push("-c", String(recommendedCtx));
    setProfile({
      ...profile,
      presets: {
        ...profile.presets,
        [preview]: { ...targetPreset, args: cleaned },
      },
    });
  }

  useEffect(() => {
    invoke<ModelProfileConfig>("get_model_profile", { modelId })
      .then(async (saved) => {
        const p=reviewing ? await invoke<ModelProfileConfig>("recovered_profile",{modelId}) : saved
        original.current=JSON.stringify(saved)
        setProfile(p);
        if(!p.presets[initialPreset])setPreview(p.preset_order[0]);
      })
      .catch((err) => {
        onError(String(err));
        onClose();
      });
  }, [modelId]);

  async function handleBrowseLora(presetKey?: string) {
    try {
      const selected = await invoke<string | null>("pick_gguf_file");
      if (!selected || !profile) return;
      if (presetKey) {
        setProfile({
          ...profile,
          presets: {
            ...profile.presets,
            [presetKey]: {
              ...profile.presets[presetKey],
              lora_path: selected,
            },
          },
        });
      } else {
        setProfile({ ...profile, lora_path: selected });
      }
    } catch (err) {
      onError(String(err));
    }
  }

  function handleAddPreset() {
    if (!profile) return;
    const key = newPresetName
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9_-]+/g, "_");
    if (!key || profile.presets[key]) {
      setFormError("Enter a unique preset name.")
      return
    }
    setFormError("")
    setPreview(key)
    setProfile({
      ...profile,
      preset_order: [...profile.preset_order, key],
      presets: {
        ...profile.presets,
        [key]: { args: ["-c", "32768"], lora_path: "" },
      },
    });

    setNewPresetName("");
  }

  function duplicate(key: string) {
    if (!profile) return;
    let copy = key + "_copy";
    for (let n = 2; Object.hasOwn(profile.presets, copy); n++) copy = key + "_copy_" + n;
    const preset_order = [...profile.preset_order];
    preset_order.splice(preset_order.indexOf(key) + 1, 0, copy);
    setProfile({...profile, preset_order, presets: {
      ...profile.presets, [copy]: structuredClone(profile.presets[key])
    }});
    setPreview(copy);
  }

  function move(index: number, direction: -1 | 1) {
    if (!profile) return;
    const preset_order = [...profile.preset_order];
    const target = index + direction;
    if (target < 0 || target >= preset_order.length) return;
    [preset_order[index], preset_order[target]] = [preset_order[target], preset_order[index]];
    setProfile({...profile, preset_order});
  }

  function handleRemovePreset(key: string) {
    if (!profile || Object.keys(profile.presets).length <= 1) return;
    const nextPresets = { ...profile.presets };
    delete nextPresets[key];
    const preset_order = profile.preset_order.filter(k => k !== key);
    if (preview === key) setPreview(preset_order[0]);
    setProfile({ ...profile, preset_order, presets: nextPresets });

  }

  async function handleSave(restart=false, applyOnly=false) {
    if (!profile) return;
    setFormError("")
    setSaving(true);
    try {
      let updated = profile
      if (draft) {
        try {
          updated = editCommand(profile,preview,draft)
          const actual = await invoke<string[]>("preview_command",{profile:updated,preset:preview})
          verifyCommand(draft.text, actual)
        } catch (error) {
          if (commandPanel.current) {
            commandPanel.current.open = true
            commandPanel.current.scrollIntoView({block:"nearest"})
          }
          setCommandError(error instanceof Error ? error.message : String(error))
          return
        }
        setProfile(updated)
        setDraft(null)
      }
      if (applyOnly) return
      for(const key of Object.keys(updated.presets)) for(const opt of options){
        if(!opt.value || restriction(opt,updated))continue
        const hit=current(updated,key,opt)
        if(hit && (!hit.value.trim() || opt.value==="START END" && !/^\d+\s+\d+$/.test(hit.value))) {
          setPreview(key)
          setTab("Launch options")
          setFormError("In "+key+", supply "+opt.value+" for "+opt.flag+" or uncheck it.")
          return
        }
      }
      if(updated.memory && (!Number.isInteger(updated.memory.context)||updated.memory.context<4096||updated.memory.context>131072)){
        setFormError("Choose a context length from 4096 to 131072 tokens.")
        return
      }
      await invoke("save_model_profile",{modelId,profile:updated})
      original.current=JSON.stringify(updated)
      if(restart)await invoke("restart_server")
      onClose();
    } catch (err) {
      setFormError(String(err));
    } finally {
      setSaving(false);
    }
  }

  const dirty=!!draft || (!!profile && JSON.stringify(profile)!==original.current)
  const locked=!!draft || saving
  function requestClose(){
    if(!saving) dirty ? ask("discard") : onClose()
  }

  return (
    <div role="dialog" aria-modal="true" aria-label="Model profile" className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-6">
      <div className="profile-dialog rounded-2xl bg-[var(--canvas)] border border-[var(--edge)] shadow-2xl overflow-hidden">
        <div className="profile-head">
          <div className="flex items-center gap-3">
            <h2 className="font-semibold shrink-0">Model profile</h2>
            <span className="truncate text-[var(--secondary)]" title={modelId}>{model?.display_name || modelId}</span>
            {profile && <label className="tools preset-select">Preset
              <select disabled={locked} aria-label="Preview preset" value={preview}
                onChange={e=>{setPreview(e.target.value);setFormError("")}}>
                {profile.preset_order.map(k=><option key={k} value={k}>{k}</option>)}
              </select>
            </label>}
            <button disabled={saving} onClick={requestClose} aria-label="Close modal" className="shrink-0 p-2"><X size={16}/></button>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="segments profile-nav">
              {["Preset","Folders & shell","Optimize","Modes & MCP","Notes","Model","Launch options"].map(t=>
                <button key={t} disabled={locked} aria-pressed={tab===t} onClick={()=>setTab(t)}>{t}</button>)}
            </div>

          </div>
        </div>

        <div className="profile-scroll" key={tab}>
          {reviewing && <p className="profile-tip mb-3">Recovered settings · Save profile to keep these settings for future launches. Shared arguments and memory changes affect every preset. Cancel leaves your saved profile unchanged.</p>}
          {profile&&showCommand&&<VramFitBar compact estimate={vramEst} onFitContext={locked ? undefined : handleFitContext}/>}
          {profile&&showCommand&&<div className="tools">
          <details ref={commandPanel} className="editor command-editor">
            <summary>Command preview · Edit startup command{draft ? " · Unsaved edits" : ""}</summary>
            <textarea aria-label="Command Preview" className="w-full font-mono text-xs mt-2" rows={4} spellCheck={false}
              disabled={saving || !command.length}
              value={draft?.text ?? formatCommand(command)}
              onChange={e=>{
                const text=e.currentTarget.value
                setCommandError("")
                setDraft(text===formatCommand(command) ? null : {original:command,text})
              }}/>
            <small>Edit flags here and save the profile. New flags go to {preview}. Base, extra and memory settings affect all presets. Keep the executable, model, network and credentials unchanged.</small>
            {commandError && <p role="alert" className="text-[var(--danger)]">{commandError}</p>}
            <div className="row">
              {draft && <>
                <button disabled={saving} onClick={()=>handleSave(false,true)}>Apply to profile</button>
                <button disabled={saving} onClick={()=>{setDraft(null);setCommandError("")}}>Discard edits</button>
              </>}
              <button disabled={!command.length || !!draft} onClick={()=>navigator.clipboard.writeText(formatCommand(command))}>Copy Command</button>
            </div>
          </details>
          </div>}
        {!profile ? (
          <div className="p-6 text-[13px] text-[var(--secondary)]">
            Loading model profile...
          </div>
        ) : (
          <fieldset disabled={!!draft || saving} className="profile-fields">
            {showCommand&&profile.memory && <p className="profile-tip">Preferences → Memory &amp; context overrides context, KV type, placement, parallel slots and prompt cache for all presets.</p>}
            {pc?<ToolPicker key={preview} profile={profile} preset={preview} options={options} error={optionsError} lan={lan} running={running&&preview===initialPreset} change={p=>{setProfile(p);setFormError("")}}/>:
              ["Optimize","Modes & MCP","Notes"].includes(tab)?<Studio options={options} optionsError={optionsError} key={tab+preview} tab={tab} id={modelId} p={profile} name={preview} change={p=>{setProfile(p);setFormError("")}} select={setPreview}/> : optionsOpen ? optionsError ? <p role="alert">{optionsError}</p> :
              !options.length ? <p role="status">Reading options from your llama-server…</p> :
              <LaunchOptions openAccess={()=>setTab("Folders & shell")} key={preview} profile={profile} preset={preview} options={options} lan={lan} running={running}
                change={p=>{setFormError("");setProfile(p)}}/> : tab==="Model" ? <>
            <label className="flex flex-col gap-1.5">
              <span className="text-[12px] font-bold text-[var(--secondary)]">
                Display name · shared across all presets
              </span>
              <input
                type="text"
                value={profile.display_name}
                onChange={(e) =>
                  setProfile({ ...profile, display_name: e.target.value })
                }
                className="h-[40px] rounded-lg bg-[var(--well)] border border-[var(--line)] px-3.5 text-[var(--ink)] outline-none focus:border-[var(--accent)]"
              />
            </label>

<div className="tools row"><label>Note <input value={profile.note} maxLength={120} onChange={e=>setProfile({...profile,note:e.target.value})}/></label>
<label>HF repo <input placeholder="owner/repo" value={profile.hf_repo} onChange={e=>setProfile({...profile,hf_repo:e.target.value})}/></label></div>
<VisualFlagEditor label="Base arguments" model={model} managed={!!profile.memory} args={profile.base_args} change={base_args=>setProfile({...profile,base_args})}/>
<VisualFlagEditor label="Extra arguments" model={model} managed={!!profile.memory} args={profile.extra_args} change={extra_args=>setProfile({...profile,extra_args})}/>


            <div className="flex flex-col gap-1.5">
              <span className="text-[12px] font-bold text-[var(--secondary)]">
                Default LoRA Path (.gguf)
              </span>
              <div className="flex gap-2">
                <input
                  type="text"
                  value={profile.lora_path}
                  onChange={(e) =>
                    setProfile({ ...profile, lora_path: e.target.value })
                  }
                  placeholder="Optional companion style LoRA"
                  className="min-w-0 flex-1 h-[40px] rounded-lg bg-[var(--well)] border border-[var(--line)] px-3.5 text-[13px] text-[var(--ink)] placeholder:text-[var(--muted)] outline-none focus:border-[var(--accent)]"
                />
                <button
                  type="button"
                  onClick={() => handleBrowseLora()}
                  className="h-[40px] px-4 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-2 cursor-pointer shrink-0"
                >
                  <FolderSearch className="w-4 h-4 text-[var(--secondary)]" />
                  Browse
                </button>
              </div>
            </div>

            </> : profile.preset_order.map((key,index)=>{
              if(key!==preview)return null
              const preset=profile.presets[key]
              return <div key={key} className="preset-pane">
                <div className="tools flex flex-wrap gap-2 justify-between items-center">
                  <h3>{key} <small> · {index+1} of {profile.preset_order.length}</small></h3>
                  <button onClick={()=>duplicate(key)}>Duplicate Preset</button>
                </div>
                <VisualFlagEditor model={model} label="Response settings" expanded managed={!!profile.memory}
                  args={preset.args} change={args=>setProfile({...profile,presets:{...profile.presets,[key]:{...preset,args}}})}/>
                <details className="editor">
                  <summary>Manage presets &amp; LoRA</summary>
                  <div className="flex flex-wrap gap-2 items-center">
                  <div className="flex items-center gap-2">
                  <input
                    type="text"
                    value={newPresetName}
                    onChange={(e) => setNewPresetName(e.target.value)}
                    placeholder="New preset name"
                    className="w-44 h-[36px] rounded-lg bg-[var(--well)] border border-[var(--line)] px-3 text-[13px] text-[var(--ink)] placeholder:text-[var(--muted)] outline-none focus:border-[var(--accent)]"
                  />
                  <button
                    type="button"
                    onClick={handleAddPreset}
                    className="h-[36px] px-3.5 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    Add
                  </button>
                </div>
                    <div className="tools row ml-auto">
                      <button disabled={index === 0} onClick={() => move(index, -1)}>Move Up</button>
                      <button disabled={index === profile.preset_order.length - 1} onClick={() => move(index, 1)}>Move Down</button>
                    </div>
                    {Object.keys(profile.presets).length > 1 && (
                      <button
                        type="button"
                        disabled={running && key===initialPreset} onClick={() => ask("remove")}
                        className="w-8 h-8 rounded-lg hover:bg-[var(--danger)]/20 text-[var(--secondary)] hover:text-[var(--danger)] inline-flex items-center justify-center cursor-pointer"
                        aria-label="Remove preset" title={running && key===initialPreset ? "Switch away before removing a running preset" : "Remove preset"}
                      >
                        <Trash2 className="w-4 h-4" />
                      </button>
                    )}
                  </div>
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={preset.lora_path}
                      onChange={(e) =>
                        setProfile({
                          ...profile,
                          presets: {
                            ...profile.presets,
                            [key]: { ...preset, lora_path: e.target.value },
                          },
                        })
                      }
                      placeholder="Preset LoRA override (.gguf)"
                      className="min-w-0 flex-1 h-[38px] rounded-lg bg-[var(--canvas)] border border-[var(--line)] px-3 text-[13px] text-[var(--secondary)] placeholder:text-[var(--muted)] outline-none focus:border-[var(--accent)]"
                    />
                    <button
                      type="button"
                      onClick={() => handleBrowseLora(key)}
                      className="h-[38px] px-3.5 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] text-[var(--ink)] cursor-pointer shrink-0"
                    >
                      Browse
                    </button>
                  </div>

                </details>
              </div>
            })}
          </fieldset>
        )}

        </div>
        <div className="tools profile-footer">
          {formError ? <p role="alert" className="option-hint">{formError}</p> :
            <span>{dirty ? "Unsaved changes" : "Editing only"} · Save keeps the current session</span>}
          <button disabled={saving} onClick={requestClose}>Cancel</button>
          {running && !reviewing && preview===initialPreset && <button disabled={saving} onClick={()=>ask("restart")}>Apply &amp; Restart</button>}
          <button className="primary inline-flex items-center gap-2" disabled={saving||!profile} onClick={()=>handleSave()}>
            <Save size={15}/>{saving?"Saving…":"Save profile"}
          </button>
        </div>
      </div>
      {decision && <dialog ref={confirm} aria-labelledby="profile-question" className="tools profile-confirm" onCancel={()=>ask(null)}>
        <h3 id="profile-question">{decision==="discard"?"Discard unsaved changes?":decision==="remove"?"Remove "+preview+"?":"Save and restart llama-server?"}</h3>
        <p>{decision==="restart"?"Restarting interrupts any response in progress and reloads the model.":
          decision==="remove"?"This preset will be deleted when you save the profile.":"Your edits to this profile will be lost."}</p>
        <div className="row justify-end">
          <button onClick={()=>ask(null)}>Keep editing</button>
          <button className="primary" onClick={()=>{
            ask(null)
            if(decision==="discard")onClose()
            else if(decision==="remove")handleRemovePreset(preview)
            else void handleSave(true)
          }}>{decision==="restart"?"Save and restart":decision==="remove"?"Remove":"Discard changes"}</button>
        </div>
      </dialog>}
    </div>
  )
}
