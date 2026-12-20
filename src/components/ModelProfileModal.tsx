import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FolderSearch, Plus, Save, Trash2, X } from "lucide-react";
import type { ModelProfileConfig } from "../types";

interface ModelProfileModalProps {
  modelId: string;model?:DiscoveredModel;running:boolean;initialPreset:string;
  onClose: () => void;
  onError: (msg: string) => void;
}

import { VisualFlagEditor, Preview } from "./VisualFlagEditor";
import { VramFitBar } from "./VramFitBar";
import type { DiscoveredModel, VramEstimate } from "../types";
export function ModelProfileModal({
  modelId,model,running,initialPreset,
  onClose,
  onError,
}: ModelProfileModalProps) {
  const [profile, setProfile] = useState<ModelProfileConfig | null>(null);
  const [preview,setPreview]=useState(initialPreset)
  const [newPresetName, setNewPresetName] = useState("");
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

  async function handleSave(restart=false) {
    if (!profile) return;
    setSaving(true);
    try {
      await invoke("save_model_profile",{modelId,profile})
      if(restart)await invoke("restart_server")
      onClose();
    } catch (err) {
      onError(String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div role="dialog" aria-modal="true" aria-label="Model profile" className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-6">
      <div className="w-full max-w-4xl max-h-full flex flex-col rounded-2xl bg-[#121316] border border-[#343842] shadow-2xl overflow-hidden">
        {/* Modal Header */}
        <div className="flex items-center justify-between px-6 py-4 bg-[#0B0C0E] border-b border-[#262930]">
          <div>
            <h2 className="text-[16px] font-semibold text-[#F2F4F8]">
              Edit Model Profile
            </h2>
            <p className="text-[13px] font-mono text-[#9AA1AE] mt-0.5">
              {modelId}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close modal"
            className="w-9 h-9 rounded-lg hover:bg-[#1A1C21] text-[#9AA1AE] hover:text-[#F2F4F8] inline-flex items-center justify-center cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {!profile ? (
          <div className="p-6 text-[14px] text-[#9AA1AE]">
            Loading model profile...
          </div>
        ) : (
          <div className="p-6 flex flex-col gap-4 overflow-y-auto text-[14px]">
            <label className="flex flex-col gap-1.5">
              <span className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                Display Name
              </span>
              <input
                type="text"
                value={profile.display_name}
                onChange={(e) =>
                  setProfile({ ...profile, display_name: e.target.value })
                }
                className="h-[40px] rounded-lg bg-[#0B0C0E] border border-[#262930] px-3.5 text-[#F2F4F8] outline-none focus:border-[var(--accent)]"
              />
            </label>

<div className="tools row"><label>Note <input value={profile.note} maxLength={120} onChange={e=>setProfile({...profile,note:e.target.value})}/></label>
<label>HF repo <input placeholder="owner/repo" value={profile.hf_repo} onChange={e=>setProfile({...profile,hf_repo:e.target.value})}/></label></div>
<VisualFlagEditor label="Base arguments" model={model} args={profile.base_args} change={base_args=>setProfile({...profile,base_args})}/>
<VisualFlagEditor label="Extra arguments" model={model} args={profile.extra_args} change={extra_args=>setProfile({...profile,extra_args})}/>


            <div className="flex flex-col gap-1.5">
              <span className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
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
                  className="flex-1 h-[40px] rounded-lg bg-[#0B0C0E] border border-[#262930] px-3.5 font-mono text-[13px] text-[#F2F4F8] placeholder:text-[#5C6370] outline-none focus:border-[var(--accent)]"
                />
                <button
                  type="button"
                  onClick={() => handleBrowseLora()}
                  className="h-[40px] px-4 rounded-lg bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-2 cursor-pointer shrink-0"
                >
                  <FolderSearch className="w-4 h-4 text-[#9AA1AE]" />
                  Browse
                </button>
              </div>
            </div>

            <div className="pt-4 border-t border-[#262930] flex flex-col gap-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                  Presets ({Object.keys(profile.presets).length})
                </span>
                <div className="flex items-center gap-2">
                  <input
                    type="text"
                    value={newPresetName}
                    onChange={(e) => setNewPresetName(e.target.value)}
                    placeholder="New preset name"
                    className="w-44 h-[36px] rounded-lg bg-[#0B0C0E] border border-[#262930] px-3 text-[13px] text-[#F2F4F8] placeholder:text-[#5C6370] outline-none focus:border-[var(--accent)]"
                  />
                  <button
                    type="button"
                    onClick={handleAddPreset}
                    className="h-[36px] px-3.5 rounded-lg bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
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
                  className="rounded-lg bg-[#0B0C0E] border border-[#262930] p-3.5 flex flex-col gap-2.5"
                >
                  <div className="flex flex-wrap items-center justify-between">
                    <span className="font-mono text-[13px] font-semibold uppercase tracking-[0.06em] text-[var(--accent)]">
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
                        className="w-8 h-8 rounded-lg hover:bg-[#FF3B30]/20 text-[#9AA1AE] hover:text-[#FF6B63] inline-flex items-center justify-center cursor-pointer"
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
                      className="flex-1 h-[38px] rounded-lg bg-[#121316] border border-[#262930] px-3 font-mono text-[13px] text-[#9AA1AE] placeholder:text-[#5C6370] outline-none focus:border-[var(--accent)]"
                    />
                    <button
                      type="button"
                      onClick={() => handleBrowseLora(key)}
                      className="h-[38px] px-3.5 rounded-lg bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[13px] text-[#F2F4F8] cursor-pointer shrink-0"
                    >
                      Browse
                    </button>
                  </div>
                </div>
              ); })}
            </div>
          </div>
        )}

{profile&&<div className="px-5 pt-2"><VramFitBar compact estimate={vramEst} onFitContext={handleFitContext}/></div>}
{profile&&<div className="tools px-5"><select aria-label="Preview preset" value={preview} onChange={e=>setPreview(e.target.value)}>{profile.preset_order.map(k=><option key={k}>{k}</option>)}</select>
<Preview profile={profile} preset={preview}/>
{running&&<button disabled={saving} onClick={()=>handleSave(true)}>Apply &amp; Restart</button>}</div>}
        {/* Modal Footer */}
        <div className="px-6 py-4 bg-[#0B0C0E] border-t border-[#262930] flex items-center justify-end gap-3">
          <button
            type="button"
            onClick={onClose}
            className="h-[40px] px-4 rounded-lg bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[14px] font-medium text-[#F2F4F8] cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={()=>handleSave()}
            disabled={saving || !profile}
            className="h-[40px] px-5 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[14px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
          >
            <Save className="w-4 h-4" />
            {saving ? "Saving..." : "Save to config.toml"}
          </button>
        </div>
      </div>
    </div>
  );
}
