import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FolderSearch, Plus, Save, Trash2, X } from "lucide-react";
import type { ModelProfileConfig } from "../types";

import { LaunchOptions } from "./LaunchOptions"
import { parseHelp, current, restriction, type Option } from "../utils/launchOptions"

interface ModelProfileModalProps {
  startWithOptions:boolean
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
  modelId,model,running,initialPreset,startWithOptions,lan,
  onClose,
  onError,
}: ModelProfileModalProps) {
  const [optionsOpen,setOptionsOpen]=useState(startWithOptions)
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
      .then((p) => {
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
    if (!key || profile.presets[key]) return;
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
          setOptionsOpen(true)
          setFormError("In "+key+", supply "+opt.value+" for "+opt.flag+" or uncheck it.")
          return
        }
      }
      if(updated.memory && (!Number.isInteger(updated.memory.context)||updated.memory.context<4096||updated.memory.context>131072)){
        setFormError("Choose a context length from 4096 to 131072 tokens.")
        return
      }
      await invoke("save_model_profile",{modelId,profile:updated})
      if(restart)await invoke("restart_server")
      onClose();
    } catch (err) {
      setFormError(String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div role="dialog" aria-modal="true" aria-label="Model profile" className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-6">
      <div className="profile-dialog rounded-2xl bg-[var(--canvas)] border border-[var(--edge)] shadow-2xl overflow-hidden">
        {/* Modal Header */}
        <div className="flex items-center justify-between gap-3 px-6 py-4 bg-[var(--well)] border-b border-[var(--line)]">
          <div>
            <h2 className="text-[16px] font-semibold text-[var(--ink)]">
              Model profile
            </h2>
            <p className="text-[13px] text-[var(--secondary)] mt-0.5 break-all">
              {modelId}
            </p>
          </div>
          <div className="segments shrink-0">
            <button disabled={!!draft||saving} aria-pressed={!optionsOpen} onClick={()=>setOptionsOpen(false)}>Profile</button>
            <button disabled={!!draft||saving} aria-pressed={optionsOpen} onClick={()=>setOptionsOpen(true)}>Launch options</button>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close modal"
            className="w-9 h-9 rounded-lg hover:bg-[var(--panel)] text-[var(--secondary)] hover:text-[var(--ink)] inline-flex items-center justify-center cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="profile-scroll" key={String(optionsOpen)}>
          {profile&&<div><VramFitBar compact estimate={vramEst} onFitContext={draft || saving ? undefined : handleFitContext}/></div>}
          {profile&&<div className="tools">Preset <select disabled={!!draft || saving} aria-label="Preview preset" value={preview} onChange={e=>setPreview(e.target.value)}>{profile.preset_order.map(k=><option key={k}>{k}</option>)}</select>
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
          {running&&preview===initialPreset&&<button disabled={saving} onClick={()=>handleSave(true)}>Apply &amp; Restart</button>}
          {running&&preview!==initialPreset&&<small>Save, then select {preview} on the dashboard to run this preset.</small>}</div>}
        {!profile ? (
          <div className="p-6 text-[13px] text-[var(--secondary)]">
            Loading model profile...
          </div>
        ) : (
          <fieldset disabled={!!draft || saving} className="min-w-0 flex flex-col gap-4 profile-fields text-[13px]">
            {optionsOpen ? optionsError ? <p role="alert">{optionsError}</p> :
              !options.length ? <p role="status">Reading options from your llama-server…</p> :
              <LaunchOptions profile={profile} preset={preview} options={options} lan={lan} running={running}
                change={p=>{setFormError("");setProfile(p)}}/> : <>
            <label className="flex flex-col gap-1.5">
              <span className="text-[12px] font-bold text-[var(--secondary)]">
                Display Name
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
{profile.memory && <p className="setting-label">Preferences → Memory &amp; context overrides context, KV type, placement, parallel slots and prompt cache for all presets.</p>}
<VisualFlagEditor label="Base arguments" model={model} args={profile.base_args} change={base_args=>setProfile({...profile,base_args})}/>
<VisualFlagEditor label="Extra arguments" model={model} args={profile.extra_args} change={extra_args=>setProfile({...profile,extra_args})}/>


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

            <div className="pt-4 border-t border-[var(--line)] flex flex-col gap-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-[12px] font-bold text-[var(--secondary)]">
                  Presets ({Object.keys(profile.presets).length})
                </span>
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
              </div>

              {profile.preset_order.map((key, index) => {
                const preset = profile.presets[key];
                return (
                <div
                  key={key}
                  className="rounded-lg bg-[var(--well)] border border-[var(--line)] p-3.5 flex flex-col gap-2.5"
                >
                  <div className="flex flex-wrap items-center justify-between">
                    <span className="text-[13px] font-semibold text-[var(--accent)]">
                      {key}
                    </span>
                    <div className="tools row ml-auto">
                      <button onClick={() => duplicate(key)}>Duplicate Preset</button>
                      <button disabled={index === 0} onClick={() => move(index, -1)}>Move Up</button>
                      <button disabled={index === profile.preset_order.length - 1} onClick={() => move(index, 1)}>Move Down</button>
                    </div>
                    {Object.keys(profile.presets).length > 1 && (
                      <button
                        type="button"
                        onClick={() => handleRemovePreset(key)}
                        className="w-8 h-8 rounded-lg hover:bg-[var(--danger)]/20 text-[var(--secondary)] hover:text-[var(--danger)] inline-flex items-center justify-center cursor-pointer"
                        title="Remove preset"
                      >
                        <Trash2 className="w-4 h-4" />
                      </button>
                    )}
                  </div>
<VisualFlagEditor model={model} label={key+" arguments"} args={preset.args} change={args=>{setPreview(key);setProfile({...profile,presets:{...profile.presets,[key]:{...preset,args}}})}}/>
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
                </div>
              ); })}
            </div>
            </>}
          </fieldset>
        )}

        </div>
        {/* Modal Footer */}
        <div className="px-6 py-4 bg-[var(--well)] border-t border-[var(--line)] flex items-center justify-end gap-3">
          {formError && <p role="alert" className="option-hint mr-auto min-w-0 max-h-16 overflow-auto">{formError}</p>}
          <button
            type="button"
            onClick={onClose}
            className="h-[40px] px-4 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={()=>handleSave()}
            disabled={saving || !profile}
            className="h-[40px] px-5 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[13px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
          >
            <Save className="w-4 h-4" />
            {saving ? "Saving..." : "Save profile"}
          </button>
        </div>
      </div>
    </div>
  );
}
