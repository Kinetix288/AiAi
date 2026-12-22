use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;
use crate::models::DiscoveredModel;
use crate::paths::PortablePaths;
use crate::updates;
use crate::win32_process;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelStorageItem {
    pub model_id: String,
    pub display_name: String,
    pub target_path: String,
    pub size_bytes: u64,
    pub is_active: bool,
    pub is_configured: bool,
    pub is_folder: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageOverview {
    pub drive_label: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub models: Vec<ModelStorageItem>,
    pub kv_cache_dir: String,
    pub kv_cache_bytes: u64,
    pub kv_cache_files: usize,
    pub updates_cache_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClearCacheResult {
    pub freed_bytes: u64,
    pub deleted_files: usize,
    pub skipped_locked: usize,
}

/// Recursively sums file sizes and counts files under `path`.
pub fn compute_dir_size(path: &Path) -> (u64, usize) {
    if !path.exists() {
        return (0, 0);
    }
    let mut bytes = 0u64;
    let mut files = 0usize;
    let Ok(entries) = fs::read_dir(path) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let (b, f) = compute_dir_size(&p);
            bytes = bytes.saturating_add(b);
            files += f;
        } else if let Ok(meta) = entry.metadata() {
            bytes = bytes.saturating_add(meta.len());
            files += 1;
        }
    }
    (bytes, files)
}

fn drive_label_for(path: &Path) -> String {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        format!("{}:\\", (bytes[0] as char).to_ascii_uppercase())
    } else {
        s.into_owned()
    }
}

pub(crate) fn is_strictly_inside_dir(root: &Path, candidate: &Path) -> bool {
    let r = updates::canonical_key(root);
    let c = updates::canonical_key(candidate);
    let r_trimmed = r.trim_end_matches('\\');
    let c_trimmed = c.trim_end_matches('\\');
    c_trimmed != r_trimmed && c_trimmed.starts_with(&format!("{}\\", r_trimmed))
}

fn owns_dedicated_folder(models_dir: &Path, shard_paths: &[PathBuf]) -> Option<PathBuf> {
    if shard_paths.is_empty() {
        return None;
    }

    let first_parent = shard_paths[0].parent()?.to_path_buf();
    if !is_strictly_inside_dir(models_dir, &first_parent) {
        return None;
    }

    let first_parent_key = updates::canonical_key(&first_parent);
    if !shard_paths.iter().all(|p| {
        p.parent()
            .map(|par| updates::canonical_key(par) == first_parent_key)
            .unwrap_or(false)
    }) {
        return None;
    }

    let own_keys: HashSet<String> = shard_paths
        .iter()
        .map(|p| updates::canonical_key(p))
        .collect();

    // Refuse folder deletion if unrelated .gguf files live in the same folder
    if let Ok(entries) = fs::read_dir(&first_parent) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                let lower = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_lowercase();
                if lower.ends_with(".gguf")
                    && !lower.starts_with("mmproj")
                    && !own_keys.contains(&updates::canonical_key(&p))
                {
                    return None;
                }
            }
        }
    }

    Some(first_parent)
}

pub fn build_storage_overview(
    paths: &PortablePaths,
    cfg: &AppConfig,
    discovered: &[DiscoveredModel],
) -> StorageOverview {
    let models_dir = paths.resolve_path(&cfg.general.models_dir);
    let cache_dir = paths.resolve_path(&cfg.general.cache_dir);
    let kv_dir = cache_dir.join("slots");
    let updates_dir = cache_dir.join("updates");

    let disk = win32_process::get_disk_space(&models_dir).ok();
    let free_bytes = disk.map(|d| d.free_bytes).unwrap_or(0);
    let total_bytes = disk.map(|d| d.total_bytes).unwrap_or(0);

    let mut models: Vec<ModelStorageItem> = discovered
        .iter()
        .map(|m| {
            let shard_paths: Vec<PathBuf> = m.shard_paths.iter().map(PathBuf::from).collect();
            let (target_path, size_bytes, is_folder) =
                if let Some(folder) = owns_dedicated_folder(&models_dir, &shard_paths) {
                    let (sz, _) = compute_dir_size(&folder);
                    (folder.to_string_lossy().into_owned(), sz, true)
                } else {
                    (m.model_path.clone(), m.total_bytes, false)
                };

            ModelStorageItem {
                model_id: m.id.clone(),
                display_name: m.display_name.clone(),
                target_path,
                size_bytes,
                is_active: m.id == cfg.active.model,
                is_configured: m.is_configured,
                is_folder,
            }
        })
        .collect();

    models.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));

    let (kv_cache_bytes, kv_cache_files) = compute_dir_size(&kv_dir);
    let (updates_cache_bytes, _) = compute_dir_size(&updates_dir);

    StorageOverview {
        drive_label: drive_label_for(&models_dir),
        free_bytes,
        total_bytes,
        models,
        kv_cache_dir: kv_dir.to_string_lossy().into_owned(),
        kv_cache_bytes,
        kv_cache_files,
        updates_cache_bytes,
    }
}

/// Safely deletes a model's dedicated subfolder (only if strictly inside `models_dir` and
/// containing no unrelated `.gguf` files) or otherwise deletes only the model's own shard files.
/// Never deletes `models_dir` itself.
pub fn delete_model_files(models_dir: &Path, shard_paths: &[PathBuf]) -> Result<u64, String> {
    if shard_paths.is_empty() {
        return Ok(0);
    }

    if let Some(folder) = owns_dedicated_folder(models_dir, shard_paths) {
        let (size, _) = compute_dir_size(&folder);
        fs::remove_dir_all(&folder)
            .map_err(|e| format!("Failed to delete folder {}: {}", folder.display(), e))?;
        return Ok(size);
    }

    let mut freed = 0u64;
    for shard in shard_paths {
        if shard.is_file() {
            let sz = fs::metadata(shard).map(|m| m.len()).unwrap_or(0);
            fs::remove_file(shard)
                .map_err(|e| format!("Failed to delete {}: {}", shard.display(), e))?;
            freed = freed.saturating_add(sz);
        }
    }

    Ok(freed)
}

/// Clears files/subdirectories inside `dir` without removing `dir` itself.
/// Gracefully skips locked files (e.g. while `llama-server.exe` is active) and reports counts.
pub fn clear_directory_contents(dir: &Path) -> ClearCacheResult {
    let mut freed_bytes = 0u64;
    let mut deleted_files = 0usize;
    let mut skipped_locked = 0usize;

    let Ok(entries) = fs::read_dir(dir) else {
        return ClearCacheResult {
            freed_bytes: 0,
            deleted_files: 0,
            skipped_locked: 0,
        };
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let (sz, count) = compute_dir_size(&path);
            if fs::remove_dir_all(&path).is_ok() {
                freed_bytes = freed_bytes.saturating_add(sz);
                deleted_files += count;
            } else {
                skipped_locked += count.max(1);
            }
        } else {
            let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if fs::remove_file(&path).is_ok() {
                freed_bytes = freed_bytes.saturating_add(sz);
                deleted_files += 1;
            } else {
                skipped_locked += 1;
            }
        }
    }

    ClearCacheResult {
        freed_bytes,
        deleted_files,
        skipped_locked,
    }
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
        let dir = std::env::temp_dir().join(format!("aiai_storage_{}_{}", name, nanos));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn deletes_dedicated_model_folder_safely_and_protects_shared_folders() {
        let root = temp_dir("delete");
        let models_dir = root.join("models");
        let dedicated = models_dir.join("model-a");
        fs::create_dir_all(&dedicated).unwrap();
        let a1 = dedicated.join("a-00001-of-00002.gguf");
        let a2 = dedicated.join("a-00002-of-00002.gguf");
        fs::write(&a1, vec![0u8; 1024]).unwrap();
        fs::write(&a2, vec![0u8; 2048]).unwrap();

        let freed = delete_model_files(&models_dir, &[a1, a2]).unwrap();
        assert_eq!(freed, 3072);
        assert!(!dedicated.exists(), "dedicated subfolder should be removed");
        assert!(models_dir.exists(), "models_dir must never be removed");

        // Loose file directly inside models_dir must NOT remove models_dir
        let loose = models_dir.join("loose.gguf");
        let keep = models_dir.join("keep.gguf");
        fs::write(&loose, vec![0u8; 512]).unwrap();
        fs::write(&keep, vec![0u8; 256]).unwrap();

        let freed_loose = delete_model_files(&models_dir, &[loose.clone()]).unwrap();
        assert_eq!(freed_loose, 512);
        assert!(!loose.exists());
        assert!(keep.exists());
        assert!(models_dir.exists());

        // Shared subfolder with two distinct models must only delete target shards
        let shared = models_dir.join("shared");
        fs::create_dir_all(&shared).unwrap();
        let s1 = shared.join("first.gguf");
        let s2 = shared.join("second.gguf");
        fs::write(&s1, vec![0u8; 400]).unwrap();
        fs::write(&s2, vec![0u8; 600]).unwrap();

        let freed_shared = delete_model_files(&models_dir, &[s1.clone()]).unwrap();
        assert_eq!(freed_shared, 400);
        assert!(!s1.exists());
        assert!(s2.exists(), "unrelated model in shared folder must remain");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn clears_directory_contents_and_preserves_directory() {
        let dir = temp_dir("clear_kv");
        fs::write(dir.join("slot0.bin"), vec![0u8; 1000]).unwrap();
        let nested = dir.join("sub");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("slot1.bin"), vec![0u8; 500]).unwrap();

        let res = clear_directory_contents(&dir);
        assert_eq!(res.freed_bytes, 1500);
        assert_eq!(res.deleted_files, 2);
        assert_eq!(res.skipped_locked, 0);
        assert!(dir.exists(), "cache directory itself must stay intact");

        let _ = fs::remove_dir_all(&dir);
    }
}
