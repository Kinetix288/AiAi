use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, ModelConfig, PresetConfig};
use crate::paths::PortablePaths;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiscoveredModel {
    pub external: bool,
    pub pinned: bool,
    pub note: String,
    pub mmproj: Option<String>,
    pub id: String,
    pub display_name: String,
    pub model_path: String,
    pub alias: String,
    pub hf_repo: String,
    pub total_bytes: u64,
    pub shard_count: u32,
    pub expected_shards: u32,
    pub shard_paths: Vec<String>,
    pub presets: Vec<String>,
    pub is_configured: bool,
}

#[derive(Debug)]
struct ShardGroup {
    parent_dir: PathBuf,
    stem_prefix: String,
    expected_shards: u32,
    shards: Vec<(u32, PathBuf, u64)>,
}

fn normalize_path_key(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = canonical.to_string_lossy().to_lowercase();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped.replace('/', "\\")
}

fn collect_gguf_files(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_gguf_files(&path, depth + 1, max_depth, out);
        } else if path.is_file() {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = name.to_lowercase();
            if lower.ends_with(".gguf") && !lower.starts_with("mmproj") {
                out.push(path);
            }
        }
    }
}

fn slugify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Recursively scan `models_dir` (depth <= 3) for `*.gguf` (skipping `mmproj*.gguf`),
/// group sharded files `*-00001-of-00002.gguf` into single logical entries,
/// and merge with `[models.<id>]` entries from `config.toml`.
pub fn scan_models(
    models_dir: &Path,
    cfg: &AppConfig,
    paths: &PortablePaths,
) -> Vec<DiscoveredModel> {
    let mut files = Vec::new();
    collect_gguf_files(models_dir, 0, 3, &mut files);
    for profile in cfg.models.values() {
        let path = paths.resolve_path(&profile.model_path);
        if path.is_file()
            && !files
                .iter()
                .any(|f| normalize_path_key(f) == normalize_path_key(&path))
        {
            files.extend(siblings(&path));
        }
    }
    files.sort();
    files.dedup();

    let shard_re = Regex::new(r"(?i)^(.+)-(\d{5})-of-(\d{5})\.gguf$").unwrap();
    let mut shard_groups: BTreeMap<(String, String), ShardGroup> = BTreeMap::new();
    let mut singles: Vec<(PathBuf, u64)> = Vec::new();

    for file in files {
        let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        let file_name = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();

        if let Some(caps) = shard_re.captures(file_name) {
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
            let idx: u32 = caps
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(1);
            let total: u32 = caps
                .get(3)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(1);
            let parent = file.parent().unwrap_or(models_dir).to_path_buf();
            let key = (normalize_path_key(&parent), prefix.to_lowercase());

            let group = shard_groups.entry(key).or_insert_with(|| ShardGroup {
                parent_dir: parent,
                stem_prefix: prefix.to_string(),
                expected_shards: total,
                shards: Vec::new(),
            });
            group.expected_shards = group.expected_shards.max(total);
            group.shards.push((idx, file, size));
        } else {
            singles.push((file, size));
        }
    }

    // Build lookup from normalized model_path -> configured model id
    let mut config_by_path: BTreeMap<String, (&String, &ModelConfig)> = BTreeMap::new();
    for (id, mc) in &cfg.models {
        let resolved = paths.resolve_path(&mc.model_path);
        config_by_path.insert(normalize_path_key(&resolved), (id, mc));
    }

    let mut matched_config_ids: HashSet<String> = HashSet::new();
    let mut used_ids: HashSet<String> = cfg.models.keys().cloned().collect();
    let mut results: Vec<DiscoveredModel> = Vec::new();

    // Process sharded groups
    for (_key, mut group) in shard_groups {
        group.shards.sort_by_key(|(idx, _, _)| *idx);
        let primary_path = group
            .shards
            .iter()
            .find(|(idx, _, _)| *idx == 1)
            .or_else(|| group.shards.first())
            .map(|(_, p, _)| p.clone())
            .unwrap();

        let total_bytes: u64 = group.shards.iter().map(|(_, _, sz)| *sz).sum();
        let shard_count = group.shards.len() as u32;
        let shard_paths: Vec<String> = group
            .shards
            .iter()
            .map(|(_, p, _)| p.to_string_lossy().into_owned())
            .collect();

        let norm = normalize_path_key(&primary_path);
        if let Some((cfg_id, mc)) = config_by_path.get(&norm) {
            matched_config_ids.insert((*cfg_id).clone());
            let mut presets: Vec<String> = mc.ordered_presets();
            if presets.is_empty() {
                presets.push("default".to_string());
            }
            results.push(DiscoveredModel {
                external: false,
                pinned: false,
                note: String::new(),
                mmproj: None,
                id: (*cfg_id).clone(),
                display_name: mc.display_name.clone(),
                model_path: primary_path.to_string_lossy().into_owned(),
                alias: mc.alias.clone(),
                hf_repo: mc.hf_repo.clone(),
                total_bytes,
                shard_count,
                expected_shards: group.expected_shards,
                shard_paths,
                presets,
                is_configured: true,
            });
        } else {
            let folder_hint = group
                .parent_dir
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|_| group.parent_dir != models_dir)
                .unwrap_or(&group.stem_prefix);
            let mut id = slugify(folder_hint);
            if id.is_empty() {
                id = slugify(&group.stem_prefix);
            }
            let base_id = id.clone();
            let mut suffix = 2u32;
            while used_ids.contains(&id) {
                id = format!("{}-{}", base_id, suffix);
                suffix += 1;
            }
            used_ids.insert(id.clone());

            results.push(DiscoveredModel {
                external: false,
                pinned: false,
                note: String::new(),
                mmproj: None,
                id: id.clone(),
                display_name: group.stem_prefix,
                model_path: primary_path.to_string_lossy().into_owned(),
                alias: id,
                hf_repo: String::new(),
                total_bytes,
                shard_count,
                expected_shards: group.expected_shards,
                shard_paths,
                presets: vec!["default".to_string()],
                is_configured: false,
            });
        }
    }

    // Process single GGUF files
    for (file, size) in singles {
        let norm = normalize_path_key(&file);
        if let Some((cfg_id, mc)) = config_by_path.get(&norm) {
            matched_config_ids.insert((*cfg_id).clone());
            let mut presets: Vec<String> = mc.ordered_presets();
            if presets.is_empty() {
                presets.push("default".to_string());
            }
            results.push(DiscoveredModel {
                external: false,
                pinned: false,
                note: String::new(),
                mmproj: None,
                id: (*cfg_id).clone(),
                display_name: mc.display_name.clone(),
                model_path: file.to_string_lossy().into_owned(),
                alias: mc.alias.clone(),
                hf_repo: mc.hf_repo.clone(),
                total_bytes: size,
                shard_count: 1,
                expected_shards: 1,
                shard_paths: vec![file.to_string_lossy().into_owned()],
                presets,
                is_configured: true,
            });
        } else {
            let stem = file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("model")
                .to_string();
            let mut id = slugify(&stem);
            if id.is_empty() {
                id = "model".to_string();
            }
            let base_id = id.clone();
            let mut suffix = 2u32;
            while used_ids.contains(&id) {
                id = format!("{}-{}", base_id, suffix);
                suffix += 1;
            }
            used_ids.insert(id.clone());

            results.push(DiscoveredModel {
                external: false,
                pinned: false,
                note: String::new(),
                mmproj: None,
                id: id.clone(),
                display_name: stem,
                model_path: file.to_string_lossy().into_owned(),
                alias: id,
                hf_repo: String::new(),
                total_bytes: size,
                shard_count: 1,
                expected_shards: 1,
                shard_paths: vec![file.to_string_lossy().into_owned()],
                presets: vec!["default".to_string()],
                is_configured: false,
            });
        }
    }

    // Include configured models that weren't discovered during the directory scan
    for (cfg_id, mc) in &cfg.models {
        if !matched_config_ids.contains(cfg_id) {
            let resolved = paths.resolve_path(&mc.model_path);
            let size = std::fs::metadata(&resolved).map(|m| m.len()).unwrap_or(0);
            let mut presets: Vec<String> = mc.ordered_presets();
            if presets.is_empty() {
                presets.push("default".to_string());
            }
            results.push(DiscoveredModel {
                external: false,
                pinned: false,
                note: String::new(),
                mmproj: None,
                id: cfg_id.clone(),
                display_name: mc.display_name.clone(),
                model_path: resolved.to_string_lossy().into_owned(),
                alias: mc.alias.clone(),
                hf_repo: mc.hf_repo.clone(),
                total_bytes: size,
                shard_count: if size > 0 { 1 } else { 0 },
                expected_shards: 1,
                shard_paths: if size > 0 {
                    vec![resolved.to_string_lossy().into_owned()]
                } else {
                    Vec::new()
                },
                presets,
                is_configured: true,
            });
        }
    }

    // Configured models first, then alphabetical by display_name
    for model in &mut results {
        let path = Path::new(&model.model_path);
        model.external = !crate::storage::is_strictly_inside_dir(models_dir, path);
        model.mmproj = projector(path);
        if let Some(profile) = cfg.models.get(&model.id) {
            model.pinned = profile.pinned;
            model.note = profile.note.clone();
        }
    }
    results.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then(b.is_configured.cmp(&a.is_configured))
            .then_with(|| {
                a.display_name
                    .to_lowercase()
                    .cmp(&b.display_name.to_lowercase())
            })
    });

    results
}

/// Resolve a `ModelConfig` for any configured or auto-discovered model.
/// Auto-discovered models receive sensible default ROCm arguments.
pub fn resolve_model_config(
    cfg: &AppConfig,
    discovered: &[DiscoveredModel],
    model_id: &str,
) -> Option<ModelConfig> {
    if let Some(mc) = cfg.models.get(model_id) {
        return Some(mc.clone());
    }

    let dm = discovered.iter().find(|m| m.id == model_id)?;
    Some(local_profile(
        &dm.display_name,
        &dm.model_path,
        &dm.alias,
        &dm.hf_repo,
    ))
}

fn local_profile(name: &str, path: &str, alias: &str, repo: &str) -> ModelConfig {
    let mut presets = BTreeMap::new();
    presets.insert(
        "default".to_string(),
        PresetConfig {
            access: Default::default(),
            args: vec!["-c".into(), "16384".into()],
            lora_path: String::new(),
        },
    );

    ModelConfig {
        memory: None,
        preset_order: Vec::new(),
        pinned: false,
        note: String::new(),
        display_name: name.into(),
        model_path: path.into(),
        alias: alias.into(),
        hf_repo: repo.into(),
        base_args: vec![
            "--load-mode".into(),
            "mmap".into(),
            "-ngl".into(),
            "99".into(),
            "-fa".into(),
            "on".into(),
            "-np".into(),
            "1".into(),
            "--jinja".into(),
            "--metrics".into(),
        ],
        extra_args: Vec::new(),
        presets,
        lora_path: String::new(),
    }
}

/// Register a reference only. Reopening the same file preserves user presets and metadata.
pub fn link_local(
    cfg: &mut AppConfig,
    discovered: &[DiscoveredModel],
    paths: &PortablePaths,
    primary: &Path,
) -> Result<String, String> {
    use std::io::Read;
    if !primary.is_absolute() {
        return Err("Choose an absolute GGUF file path.".into());
    }
    let mut magic = [0; 4];
    std::fs::File::open(primary)
        .and_then(|mut file| file.read_exact(&mut magic))
        .map_err(|e| format!("Cannot read selected GGUF: {e}"))?;
    if &magic != b"GGUF" {
        return Err("The selected file has no GGUF header.".into());
    }
    let key = normalize_path_key(primary);
    if let Some((id, _)) = cfg
        .models
        .iter()
        .find(|(_, model)| normalize_path_key(&paths.resolve_path(&model.model_path)) == key)
    {
        return Ok(id.clone());
    }
    let stem = primary
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Invalid model name")?;
    let name = Regex::new(r"(?i)-00001-of-\d{5}$")
        .unwrap()
        .replace(stem, "");
    let mut base = slugify(&name);
    if base.is_empty() {
        base = "model".into();
    }
    let mut id = base.clone();
    let mut suffix = 2;
    while cfg.models.contains_key(&id)
        || discovered
            .iter()
            .any(|m| m.id == id && normalize_path_key(Path::new(&m.model_path)) != key)
    {
        id = format!("{base}-{suffix}");
        suffix += 1;
    }
    let profile = local_profile(
        &name,
        primary.to_str().ok_or("Invalid model path")?,
        &id,
        "",
    );
    cfg.models.insert(id.clone(), profile);
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aiai_models_{}_{}", name, nanos));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn external_selection_survives_reload_and_uses_original_path() {
        let root = temp_dir("external");
        let paths = PortablePaths::from_root(root.join("preview"));
        let mut cfg = AppConfig::default_for_root(&paths.root);
        let dir = paths.root.join("models");
        let source = root.join("Other drive").join("Local Q4.gguf");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"GGUFfixture").unwrap();
        let id = link_local(&mut cfg, &[], &paths, &source).unwrap();
        cfg.active.model = id.clone();
        cfg.active.preset = "default".into();
        cfg.models.get_mut(&id).unwrap().note = "keep".into();
        cfg.save_atomic(&paths.config_path).unwrap();

        let mut cfg = AppConfig::load_or_create(&paths).unwrap();
        let scanned = scan_models(&dir, &cfg, &paths);
        let model = scanned.iter().find(|m| m.id == id).unwrap();
        assert!(model.external);
        assert_eq!(model.note, "keep");
        assert_eq!(link_local(&mut cfg, &scanned, &paths, &source).unwrap(), id);
        let profile = resolve_model_config(&cfg, &scanned, &id).unwrap();
        assert_eq!(profile.note, "keep");
        let args = crate::server::assemble_server_args(&cfg, &profile, "default", false, &paths);
        assert!(args
            .windows(2)
            .any(|p| p[0] == "-m" && p[1] == source.as_os_str()));
        assert!(!dir.exists());
        assert_eq!(std::fs::read(&source).unwrap(), b"GGUFfixture");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn external_shards_and_same_named_files_keep_distinct_profiles() {
        let root = temp_dir("split");
        let paths = PortablePaths::from_root(root.join("preview"));
        let mut cfg = AppConfig::default_for_root(&paths.root);
        let dir = paths.root.join("models");
        for folder in ["one", "two"] {
            let parent = root.join(folder);
            std::fs::create_dir_all(&parent).unwrap();
            let first = parent.join("Qwen-00001-of-00002.gguf");
            let second = parent.join("Qwen-00002-of-00002.gguf");
            std::fs::write(&first, b"GGUF1").unwrap();
            std::fs::write(&second, b"GGUF2").unwrap();
            let shards = siblings(&second);
            let id = link_local(&mut cfg, &[], &paths, &shards[0]).unwrap();
            assert_eq!(id, if folder == "one" { "qwen" } else { "qwen-2" });
            assert_eq!(Path::new(&cfg.models[&id].model_path), first);
        }
        let scanned = scan_models(&dir, &cfg, &paths);
        assert_eq!(
            scanned
                .iter()
                .filter(|m| m.external && m.shard_count == 2)
                .count(),
            2
        );
        let invalid = root.join("invalid.gguf");
        std::fs::write(&invalid, b"html").unwrap();
        assert!(link_local(&mut cfg, &scanned, &paths, &invalid).is_err());
        assert!(!cfg.models.contains_key("invalid"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn groups_sharded_ggufs_skips_mmproj_and_merges_config() {
        let root = temp_dir("scan");
        let models_dir = root.join("models");
        let qwen_dir = models_dir.join("qwen4-heretic-v3");
        let extra_dir = models_dir.join("my-extra");
        std::fs::create_dir_all(&qwen_dir).unwrap();
        std::fs::create_dir_all(&extra_dir).unwrap();

        let shard1 = qwen_dir
            .join("Qwen4-35B-A3B-Uncensored-Heretic-v3-GSQ-RCO-IQ3_XXS-00001-of-00002.gguf");
        let shard2 = qwen_dir
            .join("Qwen4-35B-A3B-Uncensored-Heretic-v3-GSQ-RCO-IQ3_XXS-00002-of-00002.gguf");
        let mmproj = qwen_dir.join("mmproj-model-f16.gguf");
        let single = extra_dir.join("Llama-3-8B-Q4_K_M.gguf");

        std::fs::write(&shard1, vec![0u8; 1024]).unwrap();
        std::fs::write(&shard2, vec![0u8; 2048]).unwrap();
        std::fs::write(&mmproj, vec![0u8; 512]).unwrap();
        std::fs::write(&single, vec![0u8; 4096]).unwrap();

        let paths = PortablePaths::from_root(root.clone());
        let cfg = AppConfig::default_for_root(&root);
        let discovered = scan_models(&models_dir, &cfg, &paths);

        assert_eq!(
            discovered.len(),
            2,
            "mmproj must be skipped and shards grouped"
        );

        let qwen = discovered
            .iter()
            .find(|m| m.id == "qwen4-heretic-v3")
            .expect("configured model must merge by path");
        assert!(qwen.is_configured);
        assert_eq!(qwen.mmproj.as_deref(), mmproj.to_str());
        assert_eq!(qwen.shard_count, 2);
        assert_eq!(qwen.expected_shards, 2);
        assert_eq!(qwen.total_bytes, 3072);
        assert!(qwen.model_path.ends_with("00001-of-00002.gguf"));

        let extra = discovered
            .iter()
            .find(|m| !m.is_configured)
            .expect("unconfigured model must be discovered");
        assert_eq!(extra.total_bytes, 4096);
        assert_eq!(extra.shard_count, 1);
        let mut profile = resolve_model_config(&cfg, &discovered, &extra.id).unwrap();
        profile.pinned = true;
        let mut cfg = cfg;
        cfg.models.insert(extra.id.clone(), profile);
        assert_eq!(scan_models(&models_dir, &cfg, &paths)[0].id, extra.id);

        let resolved = resolve_model_config(&cfg, &discovered, &extra.id)
            .expect("unconfigured model should get default ROCm args");
        assert!(resolved.base_args.contains(&"-ngl".to_string()));
        assert!(resolved.presets.contains_key("default"));

        let _ = std::fs::remove_dir_all(&root);
    }
}

pub fn projector(path: &Path) -> Option<String> {
    let mut files = std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            name.starts_with("mmproj") && name.ends_with(".gguf") && e.path().is_file()
        })
        .map(|e| e.path().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    files.sort();
    files.into_iter().next()
}
pub fn siblings(path: &Path) -> Vec<PathBuf> {
    let re = Regex::new(r"(?i)^(.+)-\d{5}-of-(\d{5})(\.gguf)$").unwrap();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if let Some(c) = re.captures(&name) {
        let n = c[2].parse::<usize>().unwrap_or_default();
        return (1..=n)
            .map(|i| path.with_file_name(format!("{}-{i:05}-of-{n:05}{}", &c[1], &c[3])))
            .filter(|p| p.is_file())
            .collect();
    }
    vec![path.to_owned()]
}
