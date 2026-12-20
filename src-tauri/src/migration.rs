use crate::config::AppConfig;
use crate::paths::PortablePaths;
use crate::updates::compute_sha256_streaming;
use crate::win32_process;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Safety headroom margin required on target drive when copying models (512 MiB).
pub const MIGRATION_SPACE_MARGIN_BYTES: u64 = 512 * 1024 * 1024;
const COPY_BUF_SIZE: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationPreview {
    pub current_dir: String,
    pub current_free_bytes: u64,
    pub target_dir: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub target_free_bytes: u64,
    pub required_bytes: u64,
    pub conflicts: Vec<String>,
    pub has_enough_space: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationProgress {
    pub stage: String,
    pub current_file: String,
    pub file_index: usize,
    pub file_total: usize,
    pub bytes_copied: u64,
    pub total_bytes: u64,
    pub percent: u8,
}

fn free_space_for_path(path: &Path) -> u64 {
    for anc in path.ancestors() {
        if anc.exists() {
            if let Ok(info) = win32_process::get_disk_space(anc) {
                return info.free_bytes;
            }
        }
    }
    0
}

/// Recursively collects relative paths and byte sizes of `*.gguf` files under `root`,
/// skipping symbolic links and reparse points.
pub fn collect_gguf_files(root: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    fn walk(base: &Path, cur: &Path, out: &mut Vec<(PathBuf, u64)>) {
        let Ok(entries) = fs::read_dir(cur) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if PortablePaths::is_link_or_reparse(&path) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                walk(base, &path, out);
            } else if meta.is_file() {
                let is_gguf = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("gguf"));
                if is_gguf {
                    if let Ok(rel) = path.strip_prefix(base) {
                        out.push((rel.to_path_buf(), meta.len()));
                    }
                }
            }
        }
    }
    if root.is_dir() {
        walk(root, root, &mut out);
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Strips redundant trailing path separators while preserving drive roots (e.g. `E:\`).
pub fn normalize_target_dir(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.len() <= 3 {
        return PathBuf::from(trimmed);
    }
    let cleaned = trimmed.trim_end_matches(['\\', '/']);
    if cleaned.len() == 2 && cleaned.ends_with(':') {
        PathBuf::from(format!("{cleaned}\\"))
    } else {
        PathBuf::from(cleaned)
    }
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    let na = normalize_target_dir(a);
    let nb = normalize_target_dir(b);
    let ka = PortablePaths::normalized_key(&na);
    let kb = PortablePaths::normalized_key(&nb);
    ka == kb
        || ka.starts_with(&format!("{kb}\\"))
        || kb.starts_with(&format!("{ka}\\"))
        || ka.starts_with(&format!("{kb}/"))
        || kb.starts_with(&format!("{ka}/"))
}

/// Validates target directory, calculates total GGUF bytes, detects conflicts, and checks free space.
pub fn preview_migration_with_free_space(
    paths: &PortablePaths,
    cfg: &AppConfig,
    target_dir: &Path,
    target_free_bytes: u64,
) -> Result<MigrationPreview, String> {
    let target_dir = normalize_target_dir(target_dir);
    paths.check_models_dir(&target_dir, cfg)?;
    let current_dir = normalize_target_dir(&paths.resolve_path(&cfg.general.models_dir));
    if paths_overlap(&current_dir, &target_dir) {
        return Err("Target directory must not equal or overlap the current models directory".into());
    }

    let files = collect_gguf_files(&current_dir);
    let total_bytes: u64 = files.iter().map(|(_, sz)| *sz).sum();
    let required_bytes = if files.is_empty() {
        0
    } else {
        total_bytes.saturating_add(MIGRATION_SPACE_MARGIN_BYTES)
    };
    let mut conflicts = Vec::new();
    for (rel, _) in &files {
        if target_dir.join(rel).exists() {
            conflicts.push(rel.to_string_lossy().into_owned());
        }
    }

    Ok(MigrationPreview {
        current_dir: current_dir.to_string_lossy().into_owned(),
        current_free_bytes: free_space_for_path(&current_dir),
        target_dir: target_dir.to_string_lossy().into_owned(),
        file_count: files.len(),
        total_bytes,
        target_free_bytes,
        required_bytes,
        conflicts,
        has_enough_space: target_free_bytes >= required_bytes,
    })
}

pub fn preview_migration(
    paths: &PortablePaths,
    cfg: &AppConfig,
    target_dir: &Path,
) -> Result<MigrationPreview, String> {
    let free = free_space_for_path(target_dir);
    preview_migration_with_free_space(paths, cfg, target_dir, free)
}

/// Streams `src` into `<dst>.migrate.part`, verifies SHA-256 against the source stream,
/// cleans up `.migrate.part` on cancel or mismatch, and renames atomically on success.
pub fn copy_and_verify_file(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    mut on_chunk: impl FnMut(u64),
) -> Result<(), String> {
    if cancel.load(Relaxed) {
        return Err("Cancelled".into());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating {}: {}", parent.display(), e))?;
    }
    let part = dst.with_file_name(format!(
        "{}.migrate.part",
        dst.file_name().unwrap_or_default().to_string_lossy()
    ));
    // Remove any stale .migrate.part left behind by a prior interrupted copy
    if part.exists() {
        let _ = fs::remove_file(&part);
    }
    // Fail early if an existing destination file is read-only rather than doing a full copy first
    if let Ok(meta) = fs::metadata(dst) {
        if meta.permissions().readonly() {
            return Err(format!(
                "Destination file is read-only and cannot be overwritten: {}",
                dst.display()
            ));
        }
    }
    let mut reader =
        File::open(src).map_err(|e| format!("Failed opening {}: {}", src.display(), e))?;
    let mut writer =
        File::create(&part).map_err(|e| format!("Failed creating {}: {}", part.display(), e))?;

    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; COPY_BUF_SIZE];
    loop {
        if cancel.load(Relaxed) {
            drop(writer);
            let _ = fs::remove_file(&part);
            return Err("Cancelled".into());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Read error on {}: {}", src.display(), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        if let Err(e) = writer.write_all(&buf[..n]) {
            drop(writer);
            let _ = fs::remove_file(&part);
            return Err(format!("Write error on {}: {}", part.display(), e));
        }
        on_chunk(n as u64);
    }

    if let Err(e) = writer.sync_all() {
        drop(writer);
        let _ = fs::remove_file(&part);
        return Err(format!("Sync error on {}: {}", part.display(), e));
    }
    drop(writer);

    let src_sha = hex::encode(hasher.finalize());
    let dst_sha = match compute_sha256_streaming(&part) {
        Ok(h) => h,
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(format!("Failed verifying {}: {}", part.display(), e));
        }
    };
    if !dst_sha.eq_ignore_ascii_case(&src_sha) {
        let _ = fs::remove_file(&part);
        return Err(format!(
            "SHA-256 verification mismatch while copying {}",
            src.display()
        ));
    }
    if cancel.load(Relaxed) {
        let _ = fs::remove_file(&part);
        return Err("Cancelled".into());
    }

    fs::rename(&part, dst).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("Failed finalizing {}: {}", dst.display(), e)
    })?;
    Ok(())
}

/// Executes non-destructive model directory migration and returns the updated `AppConfig`
/// ONLY after every copied file passes SHA-256 verification. Source files are never deleted.
pub fn execute_migration(
    paths: &PortablePaths,
    cfg: &AppConfig,
    target_dir: &Path,
    copy_files: bool,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(MigrationProgress),
) -> Result<AppConfig, String> {
    let preview = preview_migration(paths, cfg, target_dir)?;
    let target_dir = normalize_target_dir(target_dir);
    if copy_files && !preview.has_enough_space {
        return Err("Insufficient free disk space on target drive for model migration".into());
    }
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed creating target directory {}: {}", target_dir.display(), e))?;

    let current_dir = normalize_target_dir(&paths.resolve_path(&cfg.general.models_dir));
    let files = if copy_files {
        collect_gguf_files(&current_dir)
    } else {
        Vec::new()
    };
    let total_bytes: u64 = files.iter().map(|(_, sz)| *sz).sum();
    let total_files = files.len();
    let mut copied_total: u64 = 0;

    for (idx, (rel, _sz)) in files.iter().enumerate() {
        let src = current_dir.join(rel);
        let dst = target_dir.join(rel);
        let rel_str = rel.to_string_lossy().into_owned();
        on_progress(MigrationProgress {
            stage: "copying".into(),
            current_file: rel_str.clone(),
            file_index: idx + 1,
            file_total: total_files,
            bytes_copied: copied_total,
            total_bytes,
            percent: if total_bytes > 0 {
                (copied_total.saturating_mul(100) / total_bytes).min(100) as u8
            } else {
                100
            },
        });
        copy_and_verify_file(&src, &dst, cancel, |chunk| {
            copied_total = copied_total.saturating_add(chunk);
            let pct = if total_bytes > 0 {
                (copied_total.saturating_mul(100) / total_bytes).min(100) as u8
            } else {
                100
            };
            on_progress(MigrationProgress {
                stage: "copying".into(),
                current_file: rel_str.clone(),
                file_index: idx + 1,
                file_total: total_files,
                bytes_copied: copied_total,
                total_bytes,
                percent: pct,
            });
        })?;
    }

    // Rewrite config.toml models_dir and any model_path anchored under old models_dir
    let mut next_cfg = cfg.clone();
    next_cfg.general.models_dir = target_dir.to_string_lossy().into_owned();
    let old_key = PortablePaths::normalized_key(&current_dir);
    for model in next_cfg.models.values_mut() {
        let resolved = paths.resolve_path(&model.model_path);
        let key = PortablePaths::normalized_key(&resolved);
        if key.starts_with(&format!("{old_key}\\")) || key.starts_with(&format!("{old_key}/")) {
            if let Ok(rel) = resolved.strip_prefix(&current_dir) {
                model.model_path = target_dir.join(rel).to_string_lossy().into_owned();
            }
        }
    }

    on_progress(MigrationProgress {
        stage: "done".into(),
        current_file: String::new(),
        file_index: total_files,
        file_total: total_files,
        bytes_copied: total_bytes,
        total_bytes,
        percent: 100,
    });
    Ok(next_cfg)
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
        let dir = PathBuf::from(r"E:\Temp\aiai-loop-test").join(format!("mig_{}_{}", name, nanos));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_overlapping_and_insufficient_space_targets() {
        let base = temp_dir("rules");
        let root = base.join("app");
        let models = root.join("models");
        let target = base.join("target_models");
        fs::create_dir_all(&models).unwrap();
        fs::write(models.join("demo.gguf"), b"gguf-bytes").unwrap();

        let paths = PortablePaths::from_root(root.clone());
        let cfg = AppConfig::default_for_root(&root);

        // Reject overlap with current models_dir, cache, and runtime
        assert!(preview_migration_with_free_space(&paths, &cfg, &models, u64::MAX).is_err());
        assert!(preview_migration_with_free_space(&paths, &cfg, &root.join("cache"), u64::MAX).is_err());
        assert!(preview_migration_with_free_space(&paths, &cfg, &root.join("llama-cpp-rocm"), u64::MAX).is_err());

        // Insufficient space check
        let low = preview_migration_with_free_space(&paths, &cfg, &target, 1024).unwrap();
        assert!(!low.has_enough_space);
        assert_eq!(low.file_count, 1);

        let ok = preview_migration_with_free_space(&paths, &cfg, &target, MIGRATION_SPACE_MARGIN_BYTES + 1024).unwrap();
        assert!(ok.has_enough_space);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn cleans_up_part_file_on_cancel_and_leaves_config_unchanged() {
        let base = temp_dir("cancel");
        let root = base.join("app");
        let models = root.join("models");
        let target = base.join("new_models");
        fs::create_dir_all(&models).unwrap();
        fs::write(models.join("a.gguf"), b"payload-data").unwrap();

        let paths = PortablePaths::from_root(root.clone());
        let cfg = AppConfig::default_for_root(&root);
        let cancel = AtomicBool::new(true);

        let res = execute_migration(&paths, &cfg, &target, true, &cancel, |_| {});
        assert_eq!(res.unwrap_err(), "Cancelled");
        assert!(!target.join("a.gguf").exists());
        assert!(!target.join("a.gguf.migrate.part").exists());
        assert!(models.join("a.gguf").exists(), "original must remain intact");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn copies_verifies_updates_config_and_keeps_originals() {
        let base = temp_dir("ok");
        let root = base.join("app");
        let models = root.join("models");
        let sub = models.join("qwen");
        let target = base.join("drive_d_models");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("qwen.gguf"), b"verified-model-payload").unwrap();

        let paths = PortablePaths::from_root(root.clone());
        let mut cfg = AppConfig::default_for_root(&root);
        cfg.models.values_mut().next().unwrap().model_path =
            sub.join("qwen.gguf").to_string_lossy().into_owned();

        let cancel = AtomicBool::new(false);
        let updated = execute_migration(&paths, &cfg, &target, true, &cancel, |_| {}).unwrap();

        assert_eq!(updated.general.models_dir, target.to_string_lossy());
        assert_eq!(
            fs::read(target.join("qwen").join("qwen.gguf")).unwrap(),
            b"verified-model-payload"
        );
        assert!(sub.join("qwen.gguf").exists(), "source files must never be auto-deleted");
        assert!(updated
            .models
            .values()
            .next()
            .unwrap()
            .model_path
            .starts_with(&target.to_string_lossy().into_owned()));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn handles_spaces_unicode_trailing_slash_stale_part_and_readonly_dst() {
        let base = temp_dir("edge");
        let root = base.join("app");
        let models = root.join("models");
        let target_raw = base.join("Môdels Folder (日本語)\\");
        let target_clean = normalize_target_dir(&target_raw);
        fs::create_dir_all(&models).unwrap();
        fs::create_dir_all(&target_clean).unwrap();

        fs::write(models.join("demo.gguf"), b"fresh-verified-bytes").unwrap();
        // Stale partial file from prior interrupted run
        fs::write(target_clean.join("demo.gguf.migrate.part"), b"stale-junk").unwrap();

        let paths = PortablePaths::from_root(root.clone());
        let cfg = AppConfig::default_for_root(&root);
        let cancel = AtomicBool::new(false);

        let updated = execute_migration(&paths, &cfg, &target_raw, true, &cancel, |_| {}).unwrap();
        assert_eq!(updated.general.models_dir, target_clean.to_string_lossy());
        assert_eq!(
            fs::read(target_clean.join("demo.gguf")).unwrap(),
            b"fresh-verified-bytes"
        );
        assert!(!target_clean.join("demo.gguf.migrate.part").exists());

        // Read-only destination file fails safely without losing source or leaving .migrate.part
        let ro_target = base.join("ro_target");
        fs::create_dir_all(&ro_target).unwrap();
        let ro_file = ro_target.join("demo.gguf");
        fs::write(&ro_file, b"existing-ro").unwrap();
        let mut perms = fs::metadata(&ro_file).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&ro_file, perms).unwrap();

        let err = execute_migration(&paths, &cfg, &ro_target, true, &cancel, |_| {}).unwrap_err();
        assert!(err.contains("read-only"), "unexpected err: {err}");
        assert!(models.join("demo.gguf").exists());
        assert!(!ro_target.join("demo.gguf.migrate.part").exists());

        // Clear readonly before cleanup
        let mut rw = fs::metadata(&ro_file).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        rw.set_readonly(false);
        let _ = fs::set_permissions(&ro_file, rw);
        let _ = fs::remove_dir_all(&base);
    }
}
