//! Per-model launch overrides. A missing plan leaves the existing preset unchanged.
use crate::{paths::PortablePaths, server::ServerManager};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, sync::Arc};
use tauri::State;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MemoryPlan {
    pub context: u32,
    pub ram_kv: bool,
    pub ram_mib: u32,
    pub disk_gib: u32,
    #[serde(default)]
    pub remember_sources: bool,
}

impl MemoryPlan {
    pub fn validate(&self) -> Result<(), String> {
        if !(4096..=131072).contains(&self.context)
            || self.ram_mib > 8192
            || self.disk_gib > 64
            || (self.disk_gib > 0 && self.ram_mib == 0)
        {
            return Err("Choose 4K–128K context, 0–8192 MiB RAM and 0–64 GiB SSD. SSD caching requires a RAM prompt cache.".into());
        }
        Ok(())
    }

    pub fn apply(&self, paths: &PortablePaths, pairs: &mut Vec<(String, Option<String>)>) {
        for key in [
            "-c",
            "-ctk",
            "-ctv",
            "-np",
            "-kvo",
            "--kv-offload",
            "-nkvo",
            "--no-kv-offload",
            "--cache-ram",
            "-cram",
            "--cache-disk",
            "-cdisk",
            "--cache-disk-max-size",
            "--kv-unified-per-slot",
        ] {
            crate::flag_codec::remove_flag(pairs, key);
        }
        for (flag, value) in [
            ("-c", self.context.to_string()),
            ("-np", "1".into()),
            ("-ctk", "q8_0".into()),
            ("-ctv", "f16".into()),
            ("--cache-ram", self.ram_mib.to_string()),
        ] {
            pairs.push((flag.into(), Some(value)));
        }
        pairs.push((
            if self.ram_kv {
                "--no-kv-offload"
            } else {
                "--kv-offload"
            }
            .into(),
            None,
        ));
        if self.disk_gib > 0 {
            pairs.push((
                "--cache-disk".into(),
                Some(prompt_dir(paths).to_string_lossy().to_string()),
            ));
            pairs.push((
                "--cache-disk-max-size".into(),
                Some(self.disk_gib.saturating_mul(1024).to_string()),
            ));
        }
    }

    pub fn prepare(&self, paths: &PortablePaths) -> Result<(), String> {
        self.validate()?;
        if self.disk_gib > 0 {
            let dir = prompt_dir(paths);
            paths.check_write(&dir)?;
            fs::create_dir_all(&dir).map_err(|e| format!("Cannot create prompt cache: {e}"))?;
            paths.check_write(&dir)?;
            for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
                paths.check_write(&entry.map_err(|e| e.to_string())?.path())?;
            }
        }
        Ok(())
    }
}

pub fn prompt_dir(paths: &PortablePaths) -> PathBuf {
    paths.root.join("cache/prompts")
}

#[tauri::command]
pub fn save_memory_plan(
    app: tauri::AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    model_id: String,
    plan: Option<MemoryPlan>,
) -> Result<(), String> {
    let mut profile = mgr.get_model_profile(&model_id)?;
    if let Some(p) = &plan {
        p.validate()?;
        if let Ok(meta) = crate::gguf::parse_gguf_file(&mgr.paths.resolve_path(&profile.model_path))
        {
            if let Some(limit) = meta.context_length.filter(|n| *n > 0 && p.context > *n) {
                return Err(format!(
                    "This model declares a maximum of {limit} tokens. Choose a smaller window."
                ));
            }
        }
    }
    profile.memory = plan;
    mgr.save_model_profile(&app, model_id, profile)
}

#[tauri::command]
pub async fn prompt_cache(mgr: State<'_, Arc<ServerManager>>, clear: bool) -> Result<u64, String> {
    mgr.prompt_storage(clear).await
}

pub fn storage(paths: &PortablePaths, clear: bool) -> Result<u64, String> {
    let mut size = 0;
    for (dir, prompts) in [
        (prompt_dir(paths), true),
        (paths.root.join("cache/evidence"), false),
    ] {
        paths.check_write(&dir)?;
        if !dir.exists() {
            continue;
        }
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            paths.check_write(&path)?;
            if !entry.file_type().map_err(|e| e.to_string())?.is_file()
                || !entry.file_name().to_str().is_some_and(|name| {
                    let hex =
                        |s: &str, len| s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit());
                    if prompts {
                        name.strip_suffix(".cache")
                            .and_then(|s| s.split_once('-'))
                            .is_some_and(|(a, b)| hex(a, 16) && hex(b, 32))
                    } else {
                        name.strip_suffix(".json").is_some_and(|s| hex(s, 32))
                    }
                })
            {
                continue;
            }
            let bytes = entry.metadata().map_err(|e| e.to_string())?.len();
            if clear {
                fs::remove_file(&path).map_err(|e| e.to_string())?;
            }
            size += bytes;
        }
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan() -> MemoryPlan {
        MemoryPlan {
            context: 32768,
            ram_kv: false,
            ram_mib: 2048,
            disk_gib: 32,
            remember_sources: false,
        }
    }

    #[test]
    fn memory_flags_are_bounded_and_do_not_mix_with_model_flags() {
        let mut p = plan();
        let paths = PortablePaths::from_root(std::env::temp_dir());
        let mut pairs = Vec::new();
        crate::flag_codec::append_dedup_layer(
            &mut pairs,
            &[
                "--ctx-size=512".into(),
                "-ctv".into(),
                "q4_0".into(),
                "-nkvo".into(),
                "-cdisk=bad".into(),
            ],
        );
        p.apply(&paths, &mut pairs);
        assert!(pairs.contains(&("--cache-disk-max-size".into(), Some("32768".into()))));
        assert!(pairs.contains(&("-ctv".into(), Some("f16".into()))));
        assert!(!pairs.iter().any(|(s, _)| s.contains('=') || s == "-nkvo"));
        p.ram_mib = 0;
        assert!(p.validate().is_err());
        p.disk_gib = 0;
        p.ram_kv = true;
        p.apply(&paths, &mut pairs);
        assert!(pairs.contains(&("--no-kv-offload".into(), None)));
        assert!(!pairs
            .iter()
            .any(|(s, _)| s == "--cache-disk" || s == "--kv-offload"));
        p.context = 200000;
        assert!(p.validate().is_err());
    }
    #[test]
    fn prompt_cleanup_preserves_other_caches() {
        let root = std::env::temp_dir().join(format!("memory-{}", rand::random::<u64>()));
        fs::create_dir(&root).unwrap();
        let paths = PortablePaths::from_root(root.clone());
        plan().prepare(&paths).unwrap();
        fs::write(prompt_dir(&paths).join("test.bin"), b"user").unwrap();
        fs::write(
            prompt_dir(&paths).join("9a7e9df2970bc42b-6070d0f5722099eaaaf39af1b0854008.cache"),
            b"data",
        )
        .unwrap();
        fs::write(root.join("cache/config.backup.toml"), b"user").unwrap();
        assert_eq!(storage(&paths, false).unwrap(), 4);
        assert_eq!(storage(&paths, true).unwrap(), 4);
        assert_eq!(storage(&paths, false).unwrap(), 0);
        assert!(prompt_dir(&paths).join("test.bin").is_file());
        assert!(root.join("cache/config.backup.toml").is_file());
        fs::remove_dir_all(root).unwrap();
    }
}
