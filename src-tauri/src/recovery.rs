//! Checkpoint only validated tuning values. Keep all other arguments in the live profile.
use crate::{
    config::{AppConfig, ModelConfig},
    memory::MemoryPlan,
    paths::PortablePaths,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const LIMIT: u64 = 64 * 1024;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    // None is a placeholder for an unchanged token, e.g. a tool or credential.
    layers: [Vec<Option<String>>; 3],
    memory: Option<MemoryPlan>,
    fixed: String,
}

fn digest(data: impl Serialize) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&data).expect("serializable tuning"))
    )
}

fn tuning_count(tokens: &[String]) -> usize {
    let (flag, inline) = tokens[0]
        .split_once('=')
        .map_or((tokens[0].as_str(), None), |(k, v)| (k, Some(v)));
    let value = inline
        .or_else(|| tokens.get(1).map(String::as_str))
        .unwrap_or("");
    let valid = match flag {
        "--jinja"
        | "--no-jinja"
        | "--metrics"
        | "--no-reasoning-preserve"
        | "--mlock"
        | "--no-mmap"
        | "--mmap"
        | "--kv-offload"
        | "--no-kv-offload"
        | "--cont-batching"
        | "--no-cont-batching" => return usize::from(inline.is_none()),
        "-c" | "--ctx-size" | "-ngl" | "--n-gpu-layers" | "--gpu-layers" | "-np" | "--parallel"
        | "-t" | "--threads" | "-b" | "--batch-size" | "-ub" | "--ubatch-size" | "--cache-ram"
        | "--spec-draft-n-max" | "--top-k" | "--seed" | "--n-predict" | "-n" => {
            value.len() <= 12 && (value.parse::<i32>().is_ok() || matches!(value, "auto" | "all"))
        }
        "--temp" | "--top-p" | "--min-p" | "--repeat-penalty" => {
            value.len() <= 16 && value.parse::<f32>().is_ok_and(f32::is_finite)
        }
        "-fa" | "--flash-attn" | "--lazy-mode" => matches!(value, "on" | "off" | "auto"),
        "--load-mode" => matches!(value, "mmap" | "read" | "auto" | "direct"),
        "--spec-type" => matches!(value, "draft-mtp" | "none" | "ngram-simple"),
        "-ctk" | "-ctv" | "--cache-type-k" | "--cache-type-v" => matches!(
            value,
            "f32" | "f16" | "bf16" | "q8_0" | "q4_0" | "q4_1" | "q5_0" | "q5_1" | "iq4_nl"
        ),
        _ => false,
    };
    if valid {
        if inline.is_some() {
            1
        } else {
            2
        }
    } else {
        0
    }
}

fn split(mut tokens: &[String]) -> (Vec<Option<String>>, Vec<String>) {
    let mut template = Vec::new();
    let mut fixed = Vec::new();
    while !tokens.is_empty() {
        let n = tuning_count(tokens);
        if n == 0 {
            template.push(None);
            fixed.push(tokens[0].clone());
        } else {
            template.extend(tokens[..n].iter().cloned().map(Some));
        }
        tokens = &tokens[n.max(1)..];
    }
    (template, fixed)
}

impl Settings {
    fn capture(profile: &ModelConfig, name: &str) -> Option<(Self, [Vec<String>; 3])> {
        let preset = profile.presets.get(name)?;
        let [(a, x), (b, y), (c, z)] =
            [&profile.base_args, &preset.args, &profile.extra_args].map(|v| split(v));
        let live = [x, y, z];
        let fixed = digest((
            &live,
            &profile.lora_path,
            &preset.lora_path,
            &profile.alias,
            profile.memory.as_ref().is_some_and(|m| m.remember_sources),
        ));
        Some((
            Self {
                layers: [a, b, c],
                memory: profile.memory.clone(),
                fixed,
            },
            live,
        ))
    }

    fn restore(&self, profile: &ModelConfig, name: &str) -> Option<ModelConfig> {
        let (current, live) = Self::capture(profile, name)?;
        if self.fixed != current.fixed || self == &current {
            return None;
        }
        // Never re-enable prompt storage that the user has since turned off.
        if self.memory.as_ref().is_some_and(|p| p.disk_gib > 0)
            && !profile.memory.as_ref().is_some_and(|p| p.disk_gib > 0)
        {
            return None;
        }
        if let Some(plan) = &self.memory {
            plan.validate().ok()?;
        }
        let mut candidate = profile.clone();
        let preset = candidate.presets.get_mut(name)?;
        for ((target, template), fixed) in [
            &mut candidate.base_args,
            &mut preset.args,
            &mut candidate.extra_args,
        ]
        .into_iter()
        .zip(&self.layers)
        .zip(live)
        {
            let mut values = fixed.into_iter();
            *target = template
                .iter()
                .map(|s| s.clone().or_else(|| values.next()))
                .collect::<Option<_>>()?;
            if values.next().is_some() {
                return None;
            }
        }
        candidate.memory = self.memory.clone();
        // Re-classify untrusted cache contents, including memory and retention choices.
        (Self::capture(&candidate, name)?.0 == *self).then_some(candidate)
    }
}

fn stamp(file: &Path) -> Option<(String, u64, u128)> {
    let meta = fs::metadata(file).ok()?;
    Some((
        file.canonicalize().ok()?.to_str()?.to_owned(),
        meta.len(),
        meta.modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos(),
    ))
}

pub struct Checkpoint {
    files: [PathBuf; 2],
    settings: Settings,
}

impl Checkpoint {
    pub fn new(paths: &PortablePaths, cfg: &AppConfig, profile: &ModelConfig) -> Option<Self> {
        let model = stamp(&paths.resolve_path(&profile.model_path))?;
        let exe = stamp(&paths.resolve_path(&cfg.general.server_exe))?;
        let identity = digest((
            &cfg.active.model,
            model,
            exe,
            &cfg.general.hip_visible_devices,
        ));
        let dir = paths.root.join("cache").join("launch-recovery");
        let files = [
            dir.join(format!("{}.json", digest((&identity, &cfg.active.preset)))),
            dir.join(format!("{identity}.json")),
        ];
        Some(Self {
            files,
            settings: Settings::capture(profile, &cfg.active.preset)?.0,
        })
    }

    pub fn save(&self, paths: &PortablePaths) -> Option<()> {
        let data = serde_json::to_vec(&self.settings).ok()?;
        if data.len() as u64 > LIMIT {
            return None;
        }
        for file in &self.files {
            paths.check_write(file).ok()?;
            fs::create_dir_all(file.parent()?).ok()?;
            let tmp = file.with_extension(format!("{}.tmp", rand::random::<u64>()));
            paths.check_write(&tmp).ok()?;
            let mut output = fs::File::create_new(&tmp).ok()?;
            let result = output.write_all(&data).and_then(|_| output.sync_all());
            drop(output);
            if result.is_err() || fs::rename(&tmp, file).is_err() {
                let _ = fs::remove_file(tmp);
                return None;
            }
        }
        Some(())
    }

    pub fn previous(
        &self,
        paths: &PortablePaths,
        cfg: &AppConfig,
        profile: &ModelConfig,
    ) -> Option<ModelConfig> {
        if self.files != Self::new(paths, cfg, profile)?.files {
            return None;
        }
        let preset = &cfg.active.preset;
        for file in &self.files {
            paths.check_write(file).ok()?;
            if !file.exists() {
                continue;
            }
            let meta = fs::metadata(file).ok()?;
            if !meta.is_file() || meta.len() > LIMIT {
                return None;
            }
            let saved: Settings = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
            return saved.restore(profile, preset);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::assemble_server_args;

    struct Fixture(PortablePaths);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0.root);
        }
    }

    fn fixture() -> (Fixture, AppConfig, ModelConfig) {
        let root = std::env::temp_dir().join(format!("aiai-recovery-{}", rand::random::<u64>()));
        fs::create_dir(&root).unwrap();
        let cfg = AppConfig::default_for_root(&root);
        let profile = cfg.models[&cfg.active.model].clone();
        for path in [&cfg.general.server_exe, &profile.model_path] {
            fs::create_dir_all(Path::new(path).parent().unwrap()).unwrap();
            fs::write(path, b"test").unwrap();
        }
        (Fixture(PortablePaths::from_root(root)), cfg, profile)
    }

    #[test]
    fn restores_launch_settings_across_sessions_without_overwriting_edits() {
        let (f, cfg, mut model) = fixture();
        let paths = &f.0;
        model.memory = Some(MemoryPlan {
            context: 16384,
            ram_kv: true,
            ram_mib: 256,
            disk_gib: 0,
            remember_sources: false,
        });
        let args = |m: &ModelConfig| assemble_server_args(&cfg, m, "balanced", false, paths);
        let working = args(&model);
        let good = Checkpoint::new(paths, &cfg, &model).unwrap();
        assert!(good.previous(paths, &cfg, &model).is_none());
        good.save(paths).unwrap();
        assert!(good.previous(paths, &cfg, &model).is_none());
        model.memory.as_mut().unwrap().context = 131072;
        model.base_args.push("--mlock".into());
        model.extra_args = vec!["--gpu-layers=40".into()];
        model.note = "keep".into();
        model.presets.get_mut("direct").unwrap().args.clear();
        let failed = Checkpoint::new(paths, &cfg, &model).unwrap();
        let revived = failed.previous(paths, &cfg, &model).unwrap();
        assert_eq!(args(&revived), working);
        assert_ne!(args(&model), working);
        assert_eq!(revived.note, "keep");
        assert!(revived.presets["direct"].args.is_empty());
        assert!(!paths.config_path.exists());
    }

    #[test]
    fn prioritizes_same_preset_and_refuses_a_replaced_binary_or_model() {
        let (f, mut cfg, mut model) = fixture();
        let paths = &f.0;
        let balanced = Checkpoint::new(paths, &cfg, &model).unwrap();
        balanced.save(paths).unwrap();
        cfg.active.preset = "long_context".into();
        let other = Checkpoint::new(paths, &cfg, &model).unwrap();
        let copy = other.previous(paths, &cfg, &model).unwrap();
        assert_eq!(
            copy.presets["long_context"].args,
            model.presets["balanced"].args
        );
        other.save(paths).unwrap();
        cfg.active.preset = "balanced".into();
        model.presets.get_mut("balanced").unwrap().args.clear();
        assert_eq!(
            balanced.previous(paths, &cfg, &model).unwrap().presets["balanced"].args[1],
            "32768"
        );
        fs::write(&cfg.general.server_exe, b"updated").unwrap();
        assert!(balanced.previous(paths, &cfg, &model).is_none());
        let next = Checkpoint::new(paths, &cfg, &model).unwrap();
        next.save(paths).unwrap();
        fs::write(&model.model_path, b"replaced model").unwrap();
        assert!(next.previous(paths, &cfg, &model).is_none());
    }

    #[test]
    fn does_not_cache_secrets_or_revive_permissions() {
        let (f, cfg, mut model) = fixture();
        model.extra_args = [
            "--tools",
            "exec_shell_command",
            "--api-key",
            "never-store-this",
            "--temp",
            "0.2",
        ]
        .map(String::from)
        .to_vec();
        let cp = Checkpoint::new(&f.0, &cfg, &model).unwrap();
        cp.save(&f.0).unwrap();
        for file in &cp.files {
            let raw = fs::read_to_string(file).unwrap();
            assert!(!raw.contains("never-store-this") && !raw.contains("exec_shell_command"));
        }
        model.extra_args[5] = "0.4".into();
        let restored = cp.previous(&f.0, &cfg, &model).unwrap();
        assert_eq!(restored.extra_args[5], "0.2");
        assert_eq!(restored.extra_args[3], "never-store-this");
        model.extra_args.drain(0..2);
        assert!(cp.previous(&f.0, &cfg, &model).is_none());
    }

    #[test]
    fn disabled_disk_cache_stays_off() {
        let (f, cfg, mut model) = fixture();
        model.memory = Some(MemoryPlan {
            context: 16384,
            ram_kv: false,
            ram_mib: 256,
            disk_gib: 1,
            remember_sources: false,
        });
        let cp = Checkpoint::new(&f.0, &cfg, &model).unwrap();
        cp.save(&f.0).unwrap();
        model.memory = None;
        assert!(cp.previous(&f.0, &cfg, &model).is_none());
    }

    #[test]
    fn rejects_corruption_injected_flags_and_changed_source_retention() {
        let (f, cfg, mut model) = fixture();
        let cp = Checkpoint::new(&f.0, &cfg, &model).unwrap();
        cp.save(&f.0).unwrap();
        model.base_args.push("--mlock".into());
        let file = &cp.files[0];
        let mut poisoned = cp.settings.clone();
        poisoned.layers[0].push(Some("--tools=exec_shell_command".into()));
        fs::write(file, serde_json::to_vec(&poisoned).unwrap()).unwrap();
        assert!(cp.previous(&f.0, &cfg, &model).is_none());
        fs::write(file, b"{").unwrap();
        assert!(cp.previous(&f.0, &cfg, &model).is_none());
        cp.save(&f.0).unwrap();
        model.memory = Some(MemoryPlan {
            context: 32768,
            ram_kv: false,
            ram_mib: 0,
            disk_gib: 0,
            remember_sources: true,
        });
        assert!(cp.previous(&f.0, &cfg, &model).is_none());
    }
}
