use std::fs::{self, File};
use std::io;
#[cfg(test)]
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RocmUpdateProgress {
    pub stage: String,
    pub percent: Option<u8>,
    pub message: String,
}

/// Download a release `.zip` to `dest_path`, verify its trusted SHA-256 before
/// finalizing, and invalidate bad staging files on mismatch.
pub async fn download_zip_with_progress<F>(
    url: &str,
    dest_path: &Path,
    expected_sha256: &str,
    opts: &crate::config::Downloads,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(Option<u8>, u64, Option<u64>, f64, usize),
{
    let expected = crate::updates::parse_sha256_digest(expected_sha256)
        .ok_or_else(|| "Missing or invalid trusted release SHA-256 digest".to_string())?;

    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create updates cache dir: {}", e))?;
    }

    let tmp_path = dest_path.with_extension("zip.part");
    let (_keep, rx) = tokio::sync::watch::channel(false);
    crate::fast_download::fetch(url, &tmp_path, &expected, opts, rx, |done, total, speed, n| {
        on_progress(
            Some((done.saturating_mul(100) / total) as u8),
            done,
            Some(total),
            speed,
            n,
        )
    })
    .await?;

    let verify_path = tmp_path.clone();
    let expected_clone = expected.clone();
    let verify_res = tokio::task::spawn_blocking(move || verify_zip_sha256(&verify_path, &expected_clone))
        .await
        .map_err(|e| format!("SHA-256 verification task panicked: {}", e))?;
    if let Err(err) = verify_res {
        let cleanup_errs = crate::fast_download::remove_staging_files(&tmp_path);
        if cleanup_errs.is_empty() {
            return Err(err);
        }
        return Err(format!("{err} (cleanup failed: {})", cleanup_errs.join("; ")));
    }

    fs::rename(&tmp_path, dest_path)
        .map_err(|e| format!("Failed finalizing zip {}: {}", dest_path.display(), e))?;

    Ok(())
}

/// Verifies a downloaded archive against a trusted 64-hex SHA-256 digest.
pub fn verify_zip_sha256(zip_path: &Path, expected_sha256: &str) -> Result<(), String> {
    let expected = crate::updates::parse_sha256_digest(expected_sha256)
        .ok_or_else(|| "Missing or invalid trusted release SHA-256 digest".to_string())?;
    let actual = crate::updates::compute_sha256_streaming(zip_path)
        .map_err(|e| format!("Failed hashing {}: {}", zip_path.display(), e))?;
    if actual.eq_ignore_ascii_case(&expected) {
        Ok(())
    } else {
        Err(format!(
            "SHA-256 mismatch for {}: expected {}, got {}",
            zip_path.display(),
            expected,
            actual
        ))
    }
}

/// Expand Windows short names even when the protected directory is not created yet.
/// Resolve the nearest existing ancestor, then append only missing path components.
fn resolve_protected_dir(path: &Path) -> io::Result<PathBuf> {
    let mut ancestor = path;
    let mut missing = Vec::new();
    loop {
        match ancestor.canonicalize() {
            Ok(mut resolved) => {
                for name in missing.into_iter().rev() {
                    resolved.push(name);
                }
                return Ok(resolved);
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let (Some(parent), Some(name)) = (ancestor.parent(), ancestor.file_name()) else {
                    return Err(err);
                };
                missing.push(name);
                ancestor = parent;
            }
            Err(err) => return Err(err),
        }
    }
}

/// Verifies that `install_dir` is the dedicated canonical `<portable_root>\llama-cpp-rocm`
/// directory, is not a symlink/reparse point, and does not overlap any protected root.
pub fn validate_install_dir(
    portable_root: &Path,
    install_dir: &Path,
    protected_dirs: &[&Path],
) -> Result<PathBuf, String> {
    use crate::paths::PortablePaths;

    if install_dir
        .components()
        .any(|c| c == Component::ParentDir)
    {
        return Err("Runtime install directory must not contain '..'".into());
    }

    let Some(name) = install_dir.file_name().and_then(|n| n.to_str()) else {
        return Err("Runtime install directory has an invalid name".into());
    };
    if !name.eq_ignore_ascii_case(PortablePaths::RUNTIME_DIR_NAME) {
        return Err(format!(
            "Refusing to replace non-dedicated runtime folder '{}' (expected '{}')",
            install_dir.display(),
            PortablePaths::RUNTIME_DIR_NAME
        ));
    }

    let root_canon = portable_root
        .canonicalize()
        .map_err(|e| format!("Failed to canonicalize portable root: {}", e))?;
    let expected_install = root_canon.join(PortablePaths::RUNTIME_DIR_NAME);

    let root_key = PortablePaths::normalized_key(&root_canon);
    let expected_key = PortablePaths::normalized_key(&expected_install);

    let install_parent = install_dir
        .parent()
        .ok_or_else(|| "Runtime install directory must live inside portable root".to_string())?;
    let parent_canon = install_parent
        .canonicalize()
        .map_err(|e| format!("Failed to resolve runtime parent directory: {}", e))?;
    if PortablePaths::normalized_key(&parent_canon) != root_key {
        return Err("Runtime install directory must be a direct child of the portable root".into());
    }

    if let Ok(meta) = fs::symlink_metadata(install_dir) {
        if PortablePaths::is_link_or_reparse(install_dir) {
            return Err("Runtime install directory must not be a symlink or junction".into());
        }
        if !meta.is_dir() {
            return Err("Runtime install path exists and is not a directory".into());
        }
        let canon = install_dir
            .canonicalize()
            .map_err(|e| format!("Failed to canonicalize runtime directory: {}", e))?;
        if PortablePaths::normalized_key(&canon) != expected_key {
            return Err("Runtime install directory resolves outside dedicated runtime path".into());
        }
    }

    let bak_dir = backup_dir_for(&expected_install);
    if PortablePaths::is_link_or_reparse(&bak_dir) {
        return Err("Runtime backup path must not be a symlink or junction".into());
    }

    for &protected in protected_dirs {
        let resolved = resolve_protected_dir(protected)
            .map_err(|e| format!("Failed to resolve protected folder '{}': {e}", protected.display()))?;
        let prot_key = PortablePaths::normalized_key(&resolved);
        let overlaps = expected_key == prot_key
            || expected_key.starts_with(&format!("{prot_key}\\"))
            || prot_key.starts_with(&format!("{expected_key}\\"))
            || expected_key.starts_with(&format!("{prot_key}/"))
            || prot_key.starts_with(&format!("{expected_key}/"));
        if overlaps {
            return Err(format!(
                "Runtime install directory overlaps protected folder '{}'",
                protected.display()
            ));
        }
    }

    Ok(expected_install)
}

/// Extract a `.zip` archive into `dest_dir`, auto-flattening if all entries share
/// a single top-level directory. Guards against zip-slip path traversal.
pub fn extract_zip_flattened(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = File::open(zip_path)
        .map_err(|e| format!("Failed to open archive {}: {}", zip_path.display(), e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Invalid zip archive {}: {}", zip_path.display(), e))?;

    // Determine if all entries share a single top-level directory
    let mut top_dirs: Option<String> = None;
    let mut can_flatten = archive.len() > 0;

    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry {}: {}", i, e))?;
        let Some(rel) = entry.enclosed_name() else {
            return Err("Zip archive contains unsafe path".to_string());
        };

        let mut comps = rel.components();
        let Some(Component::Normal(first)) = comps.next() else {
            can_flatten = false;
            break;
        };
        let first_str = first.to_string_lossy().to_string();

        // If a top-level file exists at root, we cannot flatten
        if comps.next().is_none() && !entry.is_dir() {
            can_flatten = false;
            break;
        }

        match &top_dirs {
            None => top_dirs = Some(first_str),
            Some(existing) if existing != &first_str => {
                can_flatten = false;
                break;
            }
            _ => {}
        }
    }

    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create {}: {}", dest_dir.display(), e))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry {}: {}", i, e))?;
        let Some(rel) = entry.enclosed_name() else {
            return Err("Zip archive contains unsafe path".to_string());
        };

        let target_rel: PathBuf = if can_flatten {
            let mut comps = rel.components();
            let _ = comps.next();
            comps.as_path().to_path_buf()
        } else {
            rel.to_path_buf()
        };

        if target_rel.as_os_str().is_empty() {
            continue;
        }

        let out_path = dest_dir.join(&target_rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed creating dir {}: {}", out_path.display(), e))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating parent {}: {}", parent.display(), e))?;
            }
            let mut out_file = File::create(&out_path)
                .map_err(|e| format!("Failed creating file {}: {}", out_path.display(), e))?;
            io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Failed extracting {}: {}", out_path.display(), e))?;
        }
    }

    Ok(())
}

/// Verify that `llama-server.exe --list-devices` reports `ROCm0`.
pub fn verify_rocm0_device(install_dir: &Path) -> Result<(), String> {
    let exe = install_dir.join("llama-server.exe");
    if !exe.is_file() {
        return Err(format!(
            "Extracted build missing llama-server.exe at {}",
            exe.display()
        ));
    }

    let output = Command::new(&exe)
        .arg("--list-devices")
        .current_dir(install_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run llama-server.exe --list-devices: {}", e))?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    if output.status.success() && combined.to_lowercase().contains("rocm0") {
        Ok(())
    } else {
        Err(format!(
            "ROCm0 verification failed (exit {:?}): {}",
            output.status.code(),
            combined.trim()
        ))
    }
}

/// Atomic swap + extract + verify + automatic rollback on any failure.
/// 1. Validates `install_dir` is the dedicated `llama-cpp-rocm` folder and not a link/junction
/// 2. Stops for manual recovery if a `.bak` already exists (never deletes sole rollback copy)
/// 3. Renames `install_dir` -> `install_dir.bak`
/// 4. Extracts `zip_path` into `install_dir`
/// 5. Calls `verifier(install_dir)` (e.g. `verify_rocm0_device`)
/// 6. Deletes `.bak` ONLY on verified success; restores `.bak` -> `install_dir` on any error.
pub fn apply_update_with_verifier<F>(
    install_dir: &Path,
    zip_path: &Path,
    verifier: F,
) -> Result<(), String>
where
    F: FnOnce(&Path) -> Result<(), String>,
{
    use crate::paths::PortablePaths;

    if install_dir
        .components()
        .any(|c| c == Component::ParentDir)
    {
        return Err("Refusing to update runtime path containing '..'".into());
    }
    let Some(dir_name) = install_dir.file_name().and_then(|n| n.to_str()) else {
        return Err("Refusing to update runtime path without a valid directory name".into());
    };
    if !dir_name.eq_ignore_ascii_case(PortablePaths::RUNTIME_DIR_NAME) {
        return Err(format!(
            "Refusing to replace non-dedicated runtime folder '{}' (expected '{}')",
            install_dir.display(),
            PortablePaths::RUNTIME_DIR_NAME
        ));
    }

    let bak_dir = backup_dir_for(install_dir);

    // Never delete a pre-existing backup: it may be the sole good rollback copy
    // left behind by an interrupted update.
    if fs::symlink_metadata(&bak_dir).is_ok() {
        return Err(format!(
            "Existing backup detected at {}. Recover or inspect it before retrying the update.",
            bak_dir.display()
        ));
    }

    let had_existing = match fs::symlink_metadata(install_dir) {
        Ok(meta) => {
            if PortablePaths::is_link_or_reparse(install_dir) {
                return Err("Refusing to replace symlink or junction runtime directory".into());
            }
            if !meta.is_dir() {
                return Err("Runtime install path exists and is not a directory".into());
            }
            true
        }
        Err(_) => false,
    };

    if had_existing {
        fs::rename(install_dir, &bak_dir).map_err(|e| {
            format!(
                "Failed to back up {} to {}: {}",
                install_dir.display(),
                bak_dir.display(),
                e
            )
        })?;
    }

    let result = (|| -> Result<(), String> {
        extract_zip_flattened(zip_path, install_dir)?;
        verifier(install_dir)?;
        Ok(())
    })();

    match result {
        Ok(()) => {
            if had_existing && bak_dir.exists() {
                let _ = fs::remove_dir_all(&bak_dir);
            }
            Ok(())
        }
        Err(err) => {
            // Automatic rollback
            if install_dir.exists() && !PortablePaths::is_link_or_reparse(install_dir) {
                let _ = fs::remove_dir_all(install_dir);
            }
            if had_existing && bak_dir.exists() {
                if let Err(restore_err) = fs::rename(&bak_dir, install_dir) {
                    return Err(format!("{} (AND rollback failed: {})", err, restore_err));
                }
            }
            Err(format!("Update failed and rolled back cleanly: {}", err))
        }
    }
}

pub fn backup_dir_for(install_dir: &Path) -> PathBuf {
    let name = install_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("llama-cpp-rocm");
    install_dir.with_file_name(format!("{}.bak", name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use zip::write::SimpleFileOptions;

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aiai_rocm_{}_{}", name, nanos));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_test_zip(zip_path: &Path, wrapped_folder: Option<&str>, content: &str) {
        let f = File::create(zip_path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default();

        let entry_name = match wrapped_folder {
            Some(folder) => format!("{}/llama-server.exe", folder),
            None => "llama-server.exe".to_string(),
        };
        zw.start_file(entry_name, opts).unwrap();
        zw.write_all(content.as_bytes()).unwrap();
        zw.finish().unwrap();
    }

    #[test]
    fn extracts_flattened_zip_and_removes_backup_on_success() {
        let root = temp_dir("success");
        let install_dir = root.join("llama-cpp-rocm");
        fs::create_dir_all(&install_dir).unwrap();
        fs::write(install_dir.join("llama-server.exe"), b"old-build").unwrap();

        let zip_path = root.join("update.zip");
        make_test_zip(&zip_path, Some("llama-b1500-win-gfx110X"), "new-build");

        let res = apply_update_with_verifier(&install_dir, &zip_path, |dir| {
            let exe = dir.join("llama-server.exe");
            assert!(exe.is_file());
            Ok(())
        });

        assert!(res.is_ok());
        assert_eq!(
            fs::read_to_string(install_dir.join("llama-server.exe")).unwrap(),
            "new-build"
        );
        assert!(
            !backup_dir_for(&install_dir).exists(),
            ".bak must be deleted after verified success"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn automatically_rolls_back_on_verification_failure() {
        let root = temp_dir("rollback");
        let install_dir = root.join("llama-cpp-rocm");
        fs::create_dir_all(&install_dir).unwrap();
        fs::write(install_dir.join("llama-server.exe"), b"known-good-b1412").unwrap();

        let zip_path = root.join("bad_update.zip");
        make_test_zip(&zip_path, Some("broken-release"), "broken-binary");

        let res = apply_update_with_verifier(&install_dir, &zip_path, |_dir| {
            Err("ROCm0 not found in --list-devices".to_string())
        });

        assert!(res.is_err());
        assert!(res.unwrap_err().contains("rolled back"));
        assert_eq!(
            fs::read_to_string(install_dir.join("llama-server.exe")).unwrap(),
            "known-good-b1412",
            "original build must be restored intact"
        );
        assert!(!backup_dir_for(&install_dir).exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_to_overwrite_existing_backup_after_interruption() {
        let root = temp_dir("existing_bak");
        let install_dir = root.join("llama-cpp-rocm");
        let bak_dir = backup_dir_for(&install_dir);
        fs::create_dir_all(&bak_dir).unwrap();
        fs::write(bak_dir.join("llama-server.exe"), b"sole-good-copy").unwrap();

        let zip_path = root.join("update.zip");
        make_test_zip(&zip_path, None, "new-build");

        let res = apply_update_with_verifier(&install_dir, &zip_path, |_| Ok(()));
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("Existing backup detected"));
        assert_eq!(
            fs::read_to_string(bak_dir.join("llama-server.exe")).unwrap(),
            "sole-good-copy",
            "existing backup must never be deleted on retry"
        );
        assert!(!install_dir.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolves_existing_parent_of_missing_protected_paths() {
        let root = temp_dir("missing_protected");
        let runtime = root.join("llama-cpp-rocm");
        // Like an 8.3 alias on Windows CI, this spelling differs from the canonical root.
        let alternate = root.join(".");
        let nested = alternate.join("llama-cpp-rocm").join("data").join("models");
        let sibling = alternate.join("llama-cpp-rocm-extra").join("models");
        for installed in [false, true] {
            if installed {
                fs::create_dir_all(&runtime).unwrap();
            }
            assert!(validate_install_dir(&root, &runtime, &[&nested]).is_err());
            assert!(validate_install_dir(&root, &runtime, &[&sibling]).is_ok());
            assert!(!nested.exists() && !sibling.exists());
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_shared_or_non_dedicated_runtime_dir() {
        let root = temp_dir("shared_root");
        let models_dir = root.join("models");
        let sentinel = models_dir.join("keep-me.gguf");
        fs::create_dir_all(&models_dir).unwrap();
        fs::write(&sentinel, b"important-model-data").unwrap();

        let zip_path = root.join("update.zip");
        make_test_zip(&zip_path, None, "new-build");

        let res = apply_update_with_verifier(&models_dir, &zip_path, |_| Ok(()));
        assert!(res.is_err());
        assert_eq!(fs::read_to_string(&sentinel).unwrap(), "important-model-data");

        let val_res = validate_install_dir(&root, &models_dir, &[models_dir.as_path()]);
        assert!(val_res.is_err());

        let dedicated = root.join("llama-cpp-rocm");
        fs::create_dir_all(&dedicated).unwrap();
        let nested_models = dedicated.join("models");
        assert!(validate_install_dir(&root, &dedicated, &[nested_models.as_path()]).is_err());
        assert!(validate_install_dir(&root, &dedicated, &[models_dir.as_path()]).is_ok());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn verify_zip_sha256_fails_closed_on_mismatch() {
        let root = temp_dir("sha256");
        let zip_path = root.join("release.zip");
        make_test_zip(&zip_path, None, "payload");

        let good_sha = crate::updates::compute_sha256_streaming(&zip_path).unwrap();
        assert!(verify_zip_sha256(&zip_path, &good_sha).is_ok());

        let wrong_sha = "0".repeat(64);
        assert!(verify_zip_sha256(&zip_path, &wrong_sha).is_err());
        assert!(verify_zip_sha256(&zip_path, "").is_err());
        assert!(verify_zip_sha256(&zip_path, "not-a-hash").is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
