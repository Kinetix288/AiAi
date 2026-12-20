import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FolderSearch, Plus, Save, Trash2, X } from "lucide-react";
import type { ModelProfileConfig } from "../types";

interface ModelProfileModalProps {
  modelId: string;
  onClose: () => void;
  onError: (msg: string) => void;
}

function splitTokens(raw: string): string[] {
  return raw
    .split(/\s+/)
    .map((s) => s.trim())
    .filter(Boolean);
}

export function ModelProfileModal({
  modelId,
  onClose,
  onError,
}: ModelProfileModalProps) {
  const [profile, setProfile] = useState<ModelProfileConfig | null>(null);
  const [extraArgsText, setExtraArgsText] = useState("");
  const [presetTexts, setPresetTexts] = useState<Record<string, string>>({});
  const [newPresetName, setNewPresetName] = useState("");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    invoke<ModelProfileConfig>("get_model_profile", { modelId })
      .then((p) => {
        setProfile(p);
        setExtraArgsText(p.extra_args.join(" "));
        const texts: Record<string, string> = {};
        for (const [k, v] of Object.entries(p.presets)) {
          texts[k] = v.args.join(" ");
        }
        setPresetTexts(texts);
      })
      .catch((err) => {
        onError(String(err));
        onClose();
      });
  }, [modelId, onClose, onError]);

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
      presets: {
        ...profile.presets,
        [key]: { args: ["-c", "32768"], lora_path: "" },
      },
    });
    setPresetTexts({ ...presetTexts, [key]: "-c 32768" });
    setNewPresetName("");
  }

  function handleRemovePreset(key: string) {
    if (!profile || Object.keys(profile.presets).length <= 1) return;
    const nextPresets = { ...profile.presets };
    delete nextPresets[key];
    const nextTexts = { ...presetTexts };
    delete nextTexts[key];
    setProfile({ ...profile, presets: nextPresets });
    setPresetTexts(nextTexts);
  }

  async function handleSave() {
    if (!profile) return;
    setSaving(true);
    try {
      const updatedPresets: ModelProfileConfig["presets"] = {};
      for (const [k, v] of Object.entries(profile.presets)) {
        updatedPresets[k] = {
          args: splitTokens(presetTexts[k] ?? ""),
          lora_path: v.lora_path.trim(),
        };
      }
      await invoke("save_model_profile", {
        modelId,
        profile: {
          ...profile,
          extra_args: splitTokens(extraArgsText),
          presets: updatedPresets,
        },
      });
      onClose();
    } catch (err) {
      onError(String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-6">
      <div className="w-full max-w-2xl max-h-[88vh] flex flex-col rounded-[4px] bg-[#121316] border border-[#343842] shadow-2xl overflow-hidden">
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
            className="w-9 h-9 rounded-[3px] hover:bg-[#1A1C21] text-[#9AA1AE] hover:text-[#F2F4F8] inline-flex items-center justify-center cursor-pointer"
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
                className="h-[40px] rounded-[3px] bg-[#0B0C0E] border border-[#262930] px-3.5 text-[#F2F4F8] outline-none focus:border-[#FF4D1A]"
              />
            </label>

            <label className="flex flex-col gap-1.5">
              <span className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                Extra CLI Arguments (Space-Separated)
              </span>
              <input
                type="text"
                value={extraArgsText}
                onChange={(e) => setExtraArgsText(e.target.value)}
                placeholder="e.g. --temp 0.7 --repeat-penalty 1.05"
                className="h-[40px] rounded-[3px] bg-[#0B0C0E] border border-[#262930] px-3.5 font-mono text-[13px] text-[#F2F4F8] placeholder:text-[#5C6370] outline-none focus:border-[#FF4D1A]"
              />
            </label>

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
                  className="flex-1 h-[40px] rounded-[3px] bg-[#0B0C0E] border border-[#262930] px-3.5 font-mono text-[13px] text-[#F2F4F8] placeholder:text-[#5C6370] outline-none focus:border-[#FF4D1A]"
                />
                <button
                  type="button"
                  onClick={() => handleBrowseLora()}
                  className="h-[40px] px-4 rounded-[3px] bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-2 cursor-pointer shrink-0"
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
                    className="w-44 h-[36px] rounded-[3px] bg-[#0B0C0E] border border-[#262930] px-3 text-[13px] text-[#F2F4F8] placeholder:text-[#5C6370] outline-none focus:border-[#FF4D1A]"
                  />
                  <button
                    type="button"
                    onClick={handleAddPreset}
                    className="h-[36px] px-3.5 rounded-[3px] bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    Add
                  </button>
                </div>
              </div>

              {Object.entries(profile.presets).map(([key, preset]) => (
                <div
                  key={key}
                  className="rounded-[3px] bg-[#0B0C0E] border border-[#262930] p-3.5 flex flex-col gap-2.5"
                >
                  <div className="flex items-center justify-between">
                    <span className="font-mono text-[13px] font-semibold uppercase tracking-[0.06em] text-[#FF4D1A]">
                      {key}
                    </span>
                    {Object.keys(profile.presets).length > 1 && (
                      <button
                        type="button"
                        onClick={() => handleRemovePreset(key)}
                        className="w-8 h-8 rounded-[3px] hover:bg-[#FF3B30]/20 text-[#9AA1AE] hover:text-[#FF6B63] inline-flex items-center justify-center cursor-pointer"
                        title="Remove preset"
                      >
                        <Trash2 className="w-4 h-4" />
                      </button>
                    )}
                  </div>
                  <input
                    type="text"
                    value={presetTexts[key] ?? ""}
                    onChange={(e) =>
                      setPresetTexts({ ...presetTexts, [key]: e.target.value })
                    }
                    className="h-[38px] rounded-[3px] bg-[#121316] border border-[#262930] px-3 font-mono text-[13px] text-[#F2F4F8] outline-none focus:border-[#FF4D1A]"
                  />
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
                      className="flex-1 h-[38px] rounded-[3px] bg-[#121316] border border-[#262930] px-3 font-mono text-[13px] text-[#9AA1AE] placeholder:text-[#5C6370] outline-none focus:border-[#FF4D1A]"
                    />
                    <button
                      type="button"
                      onClick={() => handleBrowseLora(key)}
                      className="h-[38px] px-3.5 rounded-[3px] bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[13px] text-[#F2F4F8] cursor-pointer shrink-0"
                    >
                      Browse
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Modal Footer */}
        <div className="px-6 py-4 bg-[#0B0C0E] border-t border-[#262930] flex items-center justify-end gap-3">
          <button
            type="button"
            onClick={onClose}
            className="h-[40px] px-4 rounded-[3px] bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[14px] font-medium text-[#F2F4F8] cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={handleSave}
            disabled={saving || !profile}
            className="h-[40px] px-5 rounded-[3px] bg-[#FF4D1A] hover:bg-[#FF6033] text-[#0B0C0E] text-[14px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
          >
            <Save className="w-4 h-4" />
            {saving ? "Saving..." : "Save to config.toml"}
          </button>
        </div>
      </div>
    </div>
  );
}
