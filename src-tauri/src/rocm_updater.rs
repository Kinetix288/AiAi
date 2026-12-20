use std::fs::{self, File};
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RocmUpdateProgress {
    pub stage: String,
    pub percent: Option<u8>,
    pub message: String,
}

/// Download a release `.zip` to `dest_path` with streaming progress callbacks.
pub async fn download_zip_with_progress<F>(
    url: &str,
    dest_path: &Path,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(Option<u8>, u64, Option<u64>),
{
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create updates cache dir: {}", e))?;
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .user_agent("AIAI-Launcher/0.1.0")
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Download request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total = resp.content_length();
    let tmp_path = dest_path.with_extension("zip.part");
    let mut file = File::create(&tmp_path)
        .map_err(|e| format!("Failed to create {}: {}", tmp_path.display(), e))?;

    let mut downloaded: u64 = 0;
    let mut last_reported_pct: Option<u8> = None;
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("Download stream error: {}", e))?;
        file.write_all(&chunk)
            .map_err(|e| format!("Failed writing download chunk: {}", e))?;
        downloaded += chunk.len() as u64;

        let pct = total.map(|t| {
            if t == 0 {
                100
            } else {
                ((downloaded.saturating_mul(100)) / t).min(100) as u8
            }
        });

        if pct != last_reported_pct {
            last_reported_pct = pct;
            on_progress(pct, downloaded, total);
        }
    }

    file.flush()
        .map_err(|e| format!("Failed flushing downloaded file: {}", e))?;
    drop(file);

    fs::rename(&tmp_path, dest_path)
        .map_err(|e| format!("Failed finalizing zip {}: {}", dest_path.display(), e))?;

    Ok(())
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
/// 1. Cleans any stale `.bak`
/// 2. Renames `install_dir` -> `install_dir.bak`
/// 3. Extracts `zip_path` into `install_dir`
/// 4. Calls `verifier(install_dir)` (e.g. `verify_rocm0_device`)
/// 5. Deletes `.bak` ONLY on success; restores `.bak` -> `install_dir` on any error.
pub fn apply_update_with_verifier<F>(
    install_dir: &Path,
    zip_path: &Path,
    verifier: F,
) -> Result<(), String>
where
    F: FnOnce(&Path) -> Result<(), String>,
{
    let bak_dir = backup_dir_for(install_dir);

    // Clean any stale .bak first
    if bak_dir.exists() {
        fs::remove_dir_all(&bak_dir)
            .map_err(|e| format!("Failed to remove stale backup {}: {}", bak_dir.display(), e))?;
    }

    let had_existing = install_dir.exists();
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
            if install_dir.exists() {
                let _ = fs::remove_dir_all(install_dir);
            }
            if had_existing && bak_dir.exists() {
                if let Err(restore_err) = fs::rename(&bak_dir, install_dir) {
                    return Err(format!(
                        "{} (AND rollback failed: {})",
                        err, restore_err
                    ));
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
}
