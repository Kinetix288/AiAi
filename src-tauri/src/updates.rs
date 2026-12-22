use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

use chrono::Local;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HASH_BUFFER_SIZE: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeUpdateInfo {
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    #[serde(default)]
    pub asset_sha256: Option<String>,
    pub release_url: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelUpdateInfo {
    pub hf_repo: String,
    pub update_available: bool,
    pub reason: String,
    pub checked_files: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherUpdateInfo {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    pub asset_sha256: Option<String>,
    pub release_url: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub checked_at: String,
    pub runtime: RuntimeUpdateInfo,
    pub model: Option<ModelUpdateInfo>,
    #[serde(default)]
    pub launcher: Option<LauncherUpdateInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CachedFileHash {
    pub size: u64,
    pub mtime_secs: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileHashCache {
    pub entries: BTreeMap<String, CachedFileHash>,
}

impl FileHashCache {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<FileHashCache>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct GhRelease {
    pub tag_name: String,
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub digest: Option<String>,
}

/// Parses a strict `MAJOR.MINOR.PATCH` semver tag (with optional leading `v` and `-prerelease`).
/// Returns `(major, minor, patch, is_prerelease)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, bool)> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let without_build = stripped.split('+').next()?;
    let (core, is_pre) = match without_build.split_once('-') {
        Some((c, pre)) if !pre.is_empty() => (c, true),
        Some(_) => return None,
        None => (without_build, false),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, is_pre))
}

/// Returns `true` strictly when `latest` is a newer semver than `current`.
/// Stable releases are newer than prereleases of the same version; prereleases
/// never trigger an update over an equal or newer stable version.
pub fn is_newer_semver(current: &str, latest: &str) -> bool {
    let (Some((cmaj, cmin, cpat, cpre)), Some((lmaj, lmin, lpat, lpre))) =
        (parse_semver(current), parse_semver(latest))
    else {
        return false;
    };
    if (lmaj, lmin, lpat) != (cmaj, cmin, cpat) {
        return (lmaj, lmin, lpat) > (cmaj, cmin, cpat) && !lpre;
    }
    cpre && !lpre
}

/// Matches the Windows x64 NSIS setup `.exe` asset in an `AiAi` launcher release.
pub fn match_launcher_installer_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with(".exe") && lower.contains("setup") && lower.contains("x64")
    })
}

/// Parses a trusted SHA-256 digest string (e.g. `"sha256:<64 hex>"` or bare `<64 hex>`).
pub fn parse_sha256_digest(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex_part = if let Some(rest) = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
    {
        rest.trim()
    } else {
        trimmed
    };
    if hex_part.len() == 64 && hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex_part.to_ascii_lowercase())
    } else {
        None
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct HfTreeEntry {
    pub path: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub lfs: Option<HfLfsInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HfLfsInfo {
    pub oid: String,
    pub size: u64,
}

/// Parses `llama-server.exe --version` output into a normalized build tag like `b1412`.
pub fn parse_llama_version(output: &str) -> Option<String> {
    let b_re = Regex::new(r"(?i)\b(b\d{3,6})\b").unwrap();
    if let Some(caps) = b_re.captures(output) {
        return Some(caps[1].to_lowercase());
    }

    let ver_re = Regex::new(r"(?i)version:\s*(\d{3,6})\b").unwrap();
    if let Some(caps) = ver_re.captures(output) {
        return Some(format!("b{}", &caps[1]));
    }

    None
}

/// Matches the Windows `gfx110X` `.zip` asset in a `lemonade-sdk/llamacpp-rocm` release.
pub fn match_rocm_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    assets.iter().find(|a| {
        let lower = a.name.to_lowercase();
        lower.ends_with(".zip")
            && lower.contains("gfx110x")
            && (lower.contains("win") || lower.contains("windows"))
    })
}

/// Streaming 4 MiB buffered SHA-256 computation (safe to run inside `spawn_blocking`).
pub fn compute_sha256_streaming(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUFFER_SIZE];

    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }

    Ok(hex::encode(hasher.finalize()))
}

pub fn canonical_key(path: &Path) -> String {
    let p = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    p.to_string_lossy()
        .strip_prefix(r"\\?\")
        .unwrap_or(&p.to_string_lossy())
        .to_lowercase()
}

pub fn file_size_and_mtime(path: &Path) -> io::Result<(u64, u64)> {
    let meta = std::fs::metadata(path)?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok((size, mtime))
}

/// Fast-path comparison of local shard files against remote Hugging Face LFS metadata:
/// 1. Instant size check against `lfs.size`.
/// 2. Instant persistent hash cache lookup (`file_hashes.json`).
/// 3. Streaming 4 MiB SHA-256 inside `spawn_blocking` only on cache miss.
pub async fn verify_local_files_against_hf(
    local_paths: &[PathBuf],
    remote_entries: &[HfTreeEntry],
    hash_cache_path: &Path,
    hf_repo: &str,
) -> ModelUpdateInfo {
    let mut cache = FileHashCache::load(hash_cache_path);
    let mut cache_dirty = false;
    let mut checked_files = 0usize;

    for local in local_paths {
        let Some(file_name) = local.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        let Some(remote) = remote_entries.iter().find(|entry| {
            Path::new(&entry.path)
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(file_name))
                .unwrap_or(false)
        }) else {
            continue;
        };

        let Some(lfs) = &remote.lfs else {
            continue;
        };

        checked_files += 1;

        let (local_size, mtime_secs) = match file_size_and_mtime(local) {
            Ok(v) => v,
            Err(e) => {
                return ModelUpdateInfo {
                    hf_repo: hf_repo.to_string(),
                    update_available: false,
                    reason: format!("Could not stat {}: {}", file_name, e),
                    checked_files,
                    error: Some(e.to_string()),
                };
            }
        };

        // Step 1: Instant size check
        if local_size != lfs.size {
            return ModelUpdateInfo {
                hf_repo: hf_repo.to_string(),
                update_available: true,
                reason: format!(
                    "{} size changed (local {} B vs remote {} B)",
                    file_name, local_size, lfs.size
                ),
                checked_files,
                error: None,
            };
        }

        // Step 2: Persistent hash cache lookup
        let key = canonical_key(local);
        let local_sha = if let Some(cached) = cache.entries.get(&key) {
            if cached.size == local_size && cached.mtime_secs == mtime_secs {
                cached.sha256.clone()
            } else {
                match compute_hash_blocking(local.clone()).await {
                    Ok(h) => {
                        cache.entries.insert(
                            key,
                            CachedFileHash {
                                size: local_size,
                                mtime_secs,
                                sha256: h.clone(),
                            },
                        );
                        cache_dirty = true;
                        h
                    }
                    Err(e) => {
                        return ModelUpdateInfo {
                            hf_repo: hf_repo.to_string(),
                            update_available: false,
                            reason: format!("SHA-256 read failed for {}", file_name),
                            checked_files,
                            error: Some(e),
                        };
                    }
                }
            }
        } else {
            // Step 3: Streaming SHA-256 in spawn_blocking
            match compute_hash_blocking(local.clone()).await {
                Ok(h) => {
                    cache.entries.insert(
                        key,
                        CachedFileHash {
                            size: local_size,
                            mtime_secs,
                            sha256: h.clone(),
                        },
                    );
                    cache_dirty = true;
                    h
                }
                Err(e) => {
                    return ModelUpdateInfo {
                        hf_repo: hf_repo.to_string(),
                        update_available: false,
                        reason: format!("SHA-256 read failed for {}", file_name),
                        checked_files,
                        error: Some(e),
                    };
                }
            }
        };

        if !local_sha.eq_ignore_ascii_case(&lfs.oid) {
            if cache_dirty {
                let _ = cache.save(hash_cache_path);
            }
            return ModelUpdateInfo {
                hf_repo: hf_repo.to_string(),
                update_available: true,
                reason: format!("{} SHA-256 differs from Hugging Face LFS", file_name),
                checked_files,
                error: None,
            };
        }
    }

    if cache_dirty {
        let _ = cache.save(hash_cache_path);
    }

    if checked_files == 0 {
        ModelUpdateInfo {
            hf_repo: hf_repo.to_string(),
            update_available: false,
            reason: "No matching GGUF files found in HF repo tree".to_string(),
            checked_files: 0,
            error: None,
        }
    } else {
        ModelUpdateInfo {
            hf_repo: hf_repo.to_string(),
            update_available: false,
            reason: format!(
                "Up to date ({} shard{} verified via SHA-256)",
                checked_files,
                if checked_files == 1 { "" } else { "s" }
            ),
            checked_files,
            error: None,
        }
    }
}

async fn compute_hash_blocking(path: PathBuf) -> Result<String, String> {
    tokio::task::spawn_blocking(move || compute_sha256_streaming(&path))
        .await
        .map_err(|e| format!("Hash task panicked: {}", e))?
        .map_err(|e| format!("I/O error hashing file: {}", e))
}

pub async fn detect_local_rocm_version(server_exe: PathBuf) -> Option<String> {
    tokio::task::spawn_blocking(move || {
        let output = Command::new(&server_exe)
            .arg("--version")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        parse_llama_version(&combined)
    })
    .await
    .ok()
    .flatten()
}

/// Runs non-blocking checks for both `llamacpp-rocm` (GitHub releases)
/// and the active model's Hugging Face GGUF LFS metadata.
pub async fn run_update_checks(
    server_exe: PathBuf,
    hf_repo: Option<String>,
    local_shards: Vec<PathBuf>,
    token: String,
    hash_cache_path: PathBuf,
) -> UpdateCheckResult {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("AIAI-Launcher/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default();

    let runtime = check_rocm_runtime(&client, server_exe).await;
    let launcher = check_launcher_update(&client).await;

    let model = match hf_repo {
        Some(repo) if !repo.trim().is_empty() && !local_shards.is_empty() => Some(
            check_hf_model(
                &client,
                &token,
                repo.trim(),
                &local_shards,
                &hash_cache_path,
            )
            .await,
        ),
        _ => None,
    };

    UpdateCheckResult {
        checked_at: Local::now().format("%H:%M:%S").to_string(),
        runtime,
        model,
        launcher: Some(launcher),
    }
}

pub fn parse_launcher_release_response(
    current_version: &str,
    status_code: u16,
    body: &str,
) -> LauncherUpdateInfo {
    let make_err = |msg: String| LauncherUpdateInfo {
        current_version: current_version.to_string(),
        latest_version: None,
        update_available: false,
        asset_name: None,
        asset_url: None,
        asset_size: None,
        asset_sha256: None,
        release_url: None,
        error: Some(msg),
    };

    if status_code == 403 || status_code == 429 {
        return make_err(format!("GitHub API rate-limited (HTTP {})", status_code));
    }
    if !(200..300).contains(&status_code) {
        return make_err(format!("GitHub API returned HTTP {}", status_code));
    }

    let release: GhRelease = match serde_json::from_str(body) {
        Ok(r) => r,
        Err(_) => return make_err("Failed to parse launcher release metadata".into()),
    };

    let latest_clean = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let update_available = is_newer_semver(current_version, &release.tag_name);
    let asset = match_launcher_installer_asset(&release.assets);
    let asset_sha256 = asset
        .and_then(|a| a.digest.as_deref())
        .and_then(parse_sha256_digest);
    let safe_release_url = release
        .html_url
        .starts_with("https://github.com/Kinetix288/AiAi/")
        .then_some(release.html_url);

    LauncherUpdateInfo {
        current_version: current_version.to_string(),
        latest_version: Some(latest_clean),
        update_available,
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.and_then(|a| a.size),
        asset_sha256,
        release_url: safe_release_url,
        error: None,
    }
}

async fn check_launcher_update(client: &reqwest::Client) -> LauncherUpdateInfo {
    let current_version = env!("CARGO_PKG_VERSION");
    let url = "https://api.github.com/repos/Kinetix288/AiAi/releases/latest";
    let resp = match client.get(url).send().await {
        Ok(r) => r,
        Err(_) => {
            return LauncherUpdateInfo {
                current_version: current_version.to_string(),
                latest_version: None,
                update_available: false,
                asset_name: None,
                asset_url: None,
                asset_size: None,
                asset_sha256: None,
                release_url: None,
                error: Some("Offline or GitHub unreachable".into()),
            };
        }
    };

    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    parse_launcher_release_response(current_version, status, &body)
}

async fn check_rocm_runtime(client: &reqwest::Client, server_exe: PathBuf) -> RuntimeUpdateInfo {
    let current_version = detect_local_rocm_version(server_exe).await;

    let url = "https://api.github.com/repos/lemonade-sdk/llamacpp-rocm/releases/latest";
    let resp = match client.get(url).send().await {
        Ok(r) => r,
        Err(e) => {
            return RuntimeUpdateInfo {
                current_version,
                latest_version: None,
                update_available: false,
                asset_name: None,
                asset_url: None,
                asset_sha256: None,
                release_url: None,
                error: Some(format!("GitHub request failed: {}", e)),
            };
        }
    };

    if !resp.status().is_success() {
        return RuntimeUpdateInfo {
            current_version,
            latest_version: None,
            update_available: false,
            asset_name: None,
            asset_url: None,
            asset_sha256: None,
            release_url: None,
            error: Some(format!("GitHub API returned HTTP {}", resp.status())),
        };
    }

    let release: GhRelease = match resp.json().await {
        Ok(r) => r,
        Err(e) => {
            return RuntimeUpdateInfo {
                current_version,
                latest_version: None,
                update_available: false,
                asset_name: None,
                asset_url: None,
                asset_sha256: None,
                release_url: None,
                error: Some(format!("Failed to parse GitHub release: {}", e)),
            };
        }
    };

    let latest_version =
        parse_llama_version(&release.tag_name).or_else(|| Some(release.tag_name.clone()));
    let asset = match_rocm_asset(&release.assets);

    let update_available = match (&current_version, &latest_version) {
        (Some(cur), Some(lat)) => !cur.eq_ignore_ascii_case(lat),
        (None, Some(_)) => true,
        _ => false,
    };

    let asset_sha256 = asset
        .and_then(|a| a.digest.as_deref())
        .and_then(parse_sha256_digest);

    RuntimeUpdateInfo {
        current_version,
        latest_version,
        update_available,
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        asset_sha256,
        release_url: Some(release.html_url),
        error: None,
    }
}

async fn check_hf_model(
    client: &reqwest::Client,
    token: &str,
    hf_repo: &str,
    local_shards: &[PathBuf],
    hash_cache_path: &Path,
) -> ModelUpdateInfo {
    let url = format!(
        "https://huggingface.co/api/models/{}/tree/main?recursive=true",
        hf_repo
    );
    let resp = match crate::hf_importer::authenticated(client, &url, token)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return ModelUpdateInfo {
                hf_repo: hf_repo.to_string(),
                update_available: false,
                reason: "Hugging Face request failed".to_string(),
                checked_files: 0,
                error: Some(e.to_string()),
            };
        }
    };

    if !resp.status().is_success() {
        return ModelUpdateInfo {
            hf_repo: hf_repo.to_string(),
            update_available: false,
            reason: format!("Hugging Face returned HTTP {}", resp.status()),
            checked_files: 0,
            error: Some(format!("HTTP {}", resp.status())),
        };
    }

    let entries: Vec<HfTreeEntry> = match resp.json().await {
        Ok(e) => e,
        Err(e) => {
            return ModelUpdateInfo {
                hf_repo: hf_repo.to_string(),
                update_available: false,
                reason: "Failed to parse Hugging Face tree".to_string(),
                checked_files: 0,
                error: Some(e.to_string()),
            };
        }
    };

    verify_local_files_against_hf(local_shards, &entries, hash_cache_path, hf_repo).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aiai_updates_{}_{}", name, nanos));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_llama_versions_and_matches_gfx110x_asset() {
        assert_eq!(
            parse_llama_version("version: 1412 (abcdef0)"),
            Some("b1412".to_string())
        );
        assert_eq!(
            parse_llama_version("llama-server b1420-rocm"),
            Some("b1420".to_string())
        );
        assert_eq!(parse_llama_version("no version here"), None);

        let assets = vec![
            GhAsset {
                name: "llama-b1420-bin-linux-rocm-gfx110X.tar.gz".into(),
                browser_download_url: "https://example.com/linux.tar.gz".into(),
                size: None,
                digest: None,
            },
            GhAsset {
                name: "llama-b1420-bin-win-hip-radeon-gfx110X.zip".into(),
                browser_download_url: "https://example.com/win.zip".into(),
                size: Some(1234),
                digest: Some(
                    "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                        .into(),
                ),
            },
        ];
        let matched = match_rocm_asset(&assets).expect("should match Windows gfx110X zip");
        assert_eq!(matched.name, "llama-b1420-bin-win-hip-radeon-gfx110X.zip");
        assert_eq!(
            parse_sha256_digest(matched.digest.as_deref().unwrap()),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into())
        );
        assert_eq!(parse_sha256_digest("sha256:short"), None);
        assert_eq!(parse_sha256_digest(""), None);
    }

    #[tokio::test]
    async fn fast_path_size_mismatch_and_cached_sha256_work() {
        let dir = temp_dir("hf_check");
        let shard = dir.join("model-00001-of-00001.gguf");
        let cache_path = dir.join("file_hashes.json");
        std::fs::write(&shard, b"hello gguf world").unwrap();

        let expected_sha = compute_sha256_streaming(&shard).unwrap();
        let exact_size = std::fs::metadata(&shard).unwrap().len();

        // 1. Size mismatch triggers instant update_available without matching SHA
        let mismatch_entries = vec![HfTreeEntry {
            path: "model-00001-of-00001.gguf".into(),
            size: None,
            lfs: Some(HfLfsInfo {
                oid: expected_sha.clone(),
                size: exact_size + 100,
            }),
        }];
        let res1 = verify_local_files_against_hf(
            &[shard.clone()],
            &mismatch_entries,
            &cache_path,
            "org/repo",
        )
        .await;
        assert!(res1.update_available);
        assert!(res1.reason.contains("size changed"));
        assert!(!cache_path.exists(), "size fast-path should not hash file");

        // 2. Matching size & SHA populates cache and reports up to date
        let ok_entries = vec![HfTreeEntry {
            path: "model-00001-of-00001.gguf".into(),
            size: None,
            lfs: Some(HfLfsInfo {
                oid: expected_sha.clone(),
                size: exact_size,
            }),
        }];
        let res2 =
            verify_local_files_against_hf(&[shard.clone()], &ok_entries, &cache_path, "org/repo")
                .await;
        assert!(!res2.update_available);
        assert!(cache_path.exists(), "cache should be persisted");

        // 3. Second check hits cache and still matches
        let res3 =
            verify_local_files_against_hf(&[shard.clone()], &ok_entries, &cache_path, "org/repo")
                .await;
        assert!(!res3.update_available);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn semver_comparison_handles_newer_equal_older_prerelease_and_malformed() {
        assert!(is_newer_semver("0.1.0", "v0.2.0"));
        assert!(is_newer_semver("0.1.0", "0.1.1"));
        assert!(is_newer_semver("0.1.0-rc.1", "v0.1.0"));
        assert!(!is_newer_semver("0.1.0", "v0.1.0"));
        assert!(!is_newer_semver("0.2.0", "v0.1.9"));
        assert!(!is_newer_semver("0.1.0", "v0.2.0-beta.1"));
        assert!(!is_newer_semver("0.1.0", "not-a-semver"));
        assert!(!is_newer_semver("0.1.0", "v1.2"));

        // Verify current package version (0.3.0) comparisons
        let pkg = env!("CARGO_PKG_VERSION");
        assert_eq!(pkg, "0.3.0");
        assert!(!is_newer_semver(pkg, "0.3.0"));
        assert!(!is_newer_semver(pkg, "v0.3.0"));
        assert!(!is_newer_semver(pkg, "0.1.9"));
        assert!(is_newer_semver(pkg, "0.3.1"));
        assert!(is_newer_semver(pkg, "v0.4.0"));
        assert!(!is_newer_semver(pkg, "0.3.1-beta.1"));
    }

    #[test]
    fn matches_launcher_nsis_installer_asset_and_handles_missing_digest() {
        let assets = vec![
            GhAsset {
                name: "SHA256.txt".into(),
                browser_download_url: "https://example.com/SHA256.txt".into(),
                size: Some(128),
                digest: None,
            },
            GhAsset {
                name: "AIAI.Launcher_0.2.0_x64-setup.exe".into(),
                browser_download_url: "https://example.com/setup.exe".into(),
                size: Some(2_850_000),
                digest: None,
            },
        ];
        let matched = match_launcher_installer_asset(&assets).expect("should match x64 NSIS setup");
        assert_eq!(matched.name, "AIAI.Launcher_0.2.0_x64-setup.exe");
        assert_eq!(matched.size, Some(2_850_000));
        assert_eq!(matched.digest.as_deref().and_then(parse_sha256_digest), None);
    }

    #[test]
    fn launcher_update_response_handles_rate_limit_malformed_json_and_build_meta() {
        let rl = parse_launcher_release_response("0.2.0", 403, "{}");
        assert!(!rl.update_available);
        assert!(rl.error.unwrap().contains("rate-limited"));

        let bad_json = parse_launcher_release_response("0.2.0", 200, "{not valid json");
        assert!(!bad_json.update_available);
        assert!(bad_json.error.is_some());

        let with_meta = r#"{
            "tag_name": "v0.2.1+build.42",
            "html_url": "https://github.com/Kinetix288/AiAi/releases/tag/v0.2.1",
            "assets": [{
                "name": "AIAI.Launcher_0.2.1_x64-setup.exe",
                "browser_download_url": "https://github.com/Kinetix288/AiAi/releases/download/v0.2.1/setup.exe",
                "size": 2900000,
                "digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            }]
        }"#;
        let ok = parse_launcher_release_response("0.2.0", 200, with_meta);
        assert!(ok.update_available);
        assert_eq!(
            ok.release_url.as_deref(),
            Some("https://github.com/Kinetix288/AiAi/releases/tag/v0.2.1")
        );
        assert!(ok.asset_sha256.is_some());

        // Untrusted release_url host is stripped
        let evil = r#"{"tag_name":"v0.3.0","html_url":"https://evil.example/phish","assets":[]}"#;
        let stripped = parse_launcher_release_response("0.2.0", 200, evil);
        assert!(stripped.update_available);
        assert_eq!(stripped.release_url, None);
    }
}


/// Select a specific older build exclusively from official, published release metadata.
pub async fn older_runtime(request:&str,current:&str)->Result<RuntimeUpdateInfo,String>{
    validate_older(request,current)?;
    let client=reqwest::Client::builder().user_agent(concat!("AiAi/",env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20)).build().map_err(|e|e.to_string())?;
    let releases:Vec<serde_json::Value>=client.get("https://api.github.com/repos/lemonade-sdk/llamacpp-rocm/releases?per_page=50")
        .send().await.and_then(|r|r.error_for_status()).map_err(|e|e.to_string())?
        .json().await.map_err(|e|e.to_string())?;
    for value in releases {
        if value["draft"]!=false||value["prerelease"]!=false{continue}
        let Ok(release)=serde_json::from_value::<GhRelease>(value) else{continue};
        if parse_llama_version(&release.tag_name).as_deref()!=Some(request){continue}
        let Some(asset)=match_rocm_asset(&release.assets) else{continue};
        let Some(hash)=asset.digest.as_deref().and_then(parse_sha256_digest) else{continue};
        return Ok(RuntimeUpdateInfo{current_version:Some(current.into()),latest_version:Some(request.into()),
            update_available:true,asset_name:Some(asset.name.clone()),asset_url:Some(asset.browser_download_url.clone()),
            asset_sha256:Some(hash),release_url:Some(release.html_url),error:None})
    }
    Err("No matching stable gfx110X archive with a digest in the last 50 releases.".into())
}
fn validate_older(request:&str,current:&str)->Result<(),String>{
    let number=|tag:&str|parse_llama_version(tag).filter(|x|x==tag).and_then(|x|x[1..].parse::<u32>().ok());
    if !matches!((number(request),number(current)),(Some(a),Some(b)) if a<b){
        return Err("Enter a lower build number, for example b1420. Run Check Now first.".into())
    }
    Ok(())
}
#[test]
fn older_builds_only(){
    assert!(validate_older("b1234","b1300").is_ok());
    for name in ["b1300","b1500","../b1234","https://example.com/b1234"]{
        assert!(validate_older(name,"b1300").is_err())
    }
}
