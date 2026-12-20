use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use regex::Regex;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::config::{ModelConfig, PresetConfig};
use crate::updates::{self, CachedFileHash, FileHashCache, HfTreeEntry};
use crate::win32_process;

const GIB: u64 = 1024 * 1024 * 1024;
const REQUIRED_SPACE_MULTIPLIER: f64 = 1.2;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VramFit {
    Comfortable,
    Tight,
    NeedsMmap,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HfShardFile {
    pub path: String,
    pub filename: String,
    pub size: u64,
    pub sha256_oid: Option<String>,
    pub download_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HfQuantEntry {
    pub id: String,
    pub display_name: String,
    pub quant_label: String,
    pub total_bytes: u64,
    pub shard_count: u32,
    pub expected_shards: u32,
    pub vram_fit: VramFit,
    pub vram_fit_label: String,
    pub shards: Vec<HfShardFile>,
    pub suggested_slug: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HfRepoInspection {
    pub repo_id: String,
    pub quants: Vec<HfQuantEntry>,
    pub free_bytes: u64,
    pub required_multiplier: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HfImportProgress {
    pub repo_id: String,
    pub slug: String,
    pub stage: String,
    pub shard_index: usize,
    pub shard_total: usize,
    pub shard_filename: String,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub speed_mbps: f64,
    pub percent: u8,
    pub eta_secs: Option<u64>,
    pub message: String,
}

/// Parses `owner/repo` or full `https://huggingface.co/owner/repo[/tree/main...]` (also `hf.co/`).
pub fn parse_hf_repo_input(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a Hugging Face repo ID (e.g. owner/repo) or URL".to_string());
    }

    // Strip query string and fragment
    let no_query = trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches('/');

    let path_part = if let Some(rest) = no_query
        .strip_prefix("https://huggingface.co/")
        .or_else(|| no_query.strip_prefix("http://huggingface.co/"))
        .or_else(|| no_query.strip_prefix("https://www.huggingface.co/"))
        .or_else(|| no_query.strip_prefix("http://www.huggingface.co/"))
        .or_else(|| no_query.strip_prefix("https://hf.co/"))
        .or_else(|| no_query.strip_prefix("http://hf.co/"))
        .or_else(|| no_query.strip_prefix("huggingface.co/"))
        .or_else(|| no_query.strip_prefix("hf.co/"))
    {
        rest
    } else if no_query.contains("://") {
        return Err("URL must point to huggingface.co".to_string());
    } else {
        no_query
    };

    let segments: Vec<&str> = path_part
        .split('/')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();

    if segments.len() < 2 {
        return Err("Expected format `owner/repo` or a Hugging Face repo URL".to_string());
    }

    let owner = segments[0];
    let repo = segments[1];

    let is_safe = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };

    if !is_safe(owner) || !is_safe(repo) {
        return Err(format!("Invalid Hugging Face repo identifier: {}/{}", owner, repo));
    }

    Ok(format!("{}/{}", owner, repo))
}

/// Classify quant total size relative to the RX 7900 XT 20 GB VRAM budget.
pub fn classify_vram_fit(total_bytes: u64) -> (VramFit, &'static str) {
    if total_bytes < 16 * GIB {
        (VramFit::Comfortable, "Fits Comfortably (<16 GiB)")
    } else if total_bytes <= 20 * GIB {
        (VramFit::Tight, "Tight / Use Q8 KV (16–20 GiB)")
    } else {
        (
            VramFit::NeedsMmap,
            "Needs mmap / Partial Offload (>20 GiB)",
        )
    }
}

/// Extracts and validates only the final file basename component from an HF repo path.
pub fn sanitize_basename(entry_path: &str) -> Result<String, String> {
    let normalized = entry_path.replace('\\', "/");
    let base = normalized
        .rsplit('/')
        .next()
        .unwrap_or(&normalized)
        .trim();

    if base.is_empty() || base == "." || base == ".." {
        return Err(format!("Unsafe filename in Hugging Face entry: {}", entry_path));
    }
    if base.contains('/') || base.contains('\\') || base.contains('\0') {
        return Err(format!("Invalid filename characters in: {}", entry_path));
    }
    // Strip Windows-forbidden filename characters if ever present
    let cleaned: String = base
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return Err(format!("Sanitized filename is empty for: {}", entry_path));
    }
    Ok(cleaned)
}

fn encode_url_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

/// Builds a Hugging Face direct download URL preserving nested repo subdirectories:
/// `https://huggingface.co/{repo_id}/resolve/main/{full_entry_path}`
pub fn build_hf_download_url(repo_id: &str, full_entry_path: &str) -> String {
    let encoded_path = full_entry_path
        .replace('\\', "/")
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .map(encode_url_segment)
        .collect::<Vec<_>>()
        .join("/");

    format!(
        "https://huggingface.co/{}/resolve/main/{}",
        repo_id, encoded_path
    )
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

fn extract_quant_label(stem: &str) -> String {
    let quant_re =
        Regex::new(r"(?i)((?:UD-)?(?:IQ\d_[A-Z0-9_]+|Q\d_[A-Z0-9_]+|Q\d_K|BF16|F16|F32|MXFP4|NVFP4))")
            .unwrap();
    if let Some(m) = quant_re.find(stem) {
        m.as_str().to_uppercase()
    } else {
        "GGUF".to_string()
    }
}

struct QuantGroupBuilder {
    stem_prefix: String,
    expected_shards: u32,
    shards: Vec<(u32, HfShardFile)>,
}

/// Filters recursive Hugging Face tree entries for `.gguf` files (skipping `mmproj*.gguf`),
/// groups multi-shard files `*-00001-of-0000N.gguf` into single selectable quant entries,
/// preserves full nested entry paths in `download_url`, and stores sanitized basenames.
pub fn group_hf_tree_entries(repo_id: &str, entries: &[HfTreeEntry]) -> Vec<HfQuantEntry> {
    let shard_re = Regex::new(r"(?i)^(.+)-(\d{5})-of-(\d{5})\.gguf$").unwrap();
    let mut groups: BTreeMap<(String, String), QuantGroupBuilder> = BTreeMap::new();
    let mut singles: Vec<(String, HfShardFile)> = Vec::new();

    for entry in entries {
        let Ok(filename) = sanitize_basename(&entry.path) else {
            continue;
        };
        let lower_name = filename.to_lowercase();
        if !lower_name.ends_with(".gguf") || lower_name.starts_with("mmproj") {
            continue;
        }

        let size = entry
            .lfs
            .as_ref()
            .map(|l| l.size)
            .or(entry.size)
            .unwrap_or(0);
        let sha256_oid = entry.lfs.as_ref().map(|l| l.oid.clone());
        let download_url = build_hf_download_url(repo_id, &entry.path);

        let shard_file = HfShardFile {
            path: entry.path.clone(),
            filename: filename.clone(),
            size,
            sha256_oid,
            download_url,
        };

        let normalized_path = entry.path.replace('\\', "/");
        let parent_dir = match normalized_path.rsplit_once('/') {
            Some((dir, _)) => dir.to_lowercase(),
            None => String::new(),
        };

        if let Some(caps) = shard_re.captures(&filename) {
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
            let idx: u32 = caps
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(1);
            let total: u32 = caps
                .get(3)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(1);

            let key = (parent_dir, prefix.to_lowercase());
            let builder = groups.entry(key).or_insert_with(|| QuantGroupBuilder {
                stem_prefix: prefix.to_string(),
                expected_shards: total,
                shards: Vec::new(),
            });
            builder.expected_shards = builder.expected_shards.max(total);
            builder.shards.push((idx, shard_file));
        } else {
            let stem = filename
                .strip_suffix(".gguf")
                .or_else(|| filename.strip_suffix(".GGUF"))
                .unwrap_or(&filename)
                .to_string();
            singles.push((stem, shard_file));
        }
    }

    let mut quants = Vec::new();
    let repo_short = repo_id.split('/').nth(1).unwrap_or(repo_id);

    for ((parent, _), mut g) in groups {
        g.shards.sort_by_key(|(idx, _)| *idx);
        let total_bytes: u64 = g.shards.iter().map(|(_, s)| s.size).sum();
        let shard_count = g.shards.len() as u32;
        let shards: Vec<HfShardFile> = g.shards.into_iter().map(|(_, s)| s).collect();
        let (vram_fit, vram_fit_label) = classify_vram_fit(total_bytes);
        let quant_label = extract_quant_label(&g.stem_prefix);
        let id = slugify(&if parent.is_empty() {
            g.stem_prefix.clone()
        } else {
            format!("{}-{}", parent, g.stem_prefix)
        });
        let suggested_slug = slugify(&format!("{}-{}", repo_short, quant_label));

        quants.push(HfQuantEntry {
            id,
            display_name: g.stem_prefix,
            quant_label,
            total_bytes,
            shard_count,
            expected_shards: g.expected_shards,
            vram_fit,
            vram_fit_label: vram_fit_label.to_string(),
            shards,
            suggested_slug,
        });
    }

    for (stem, shard) in singles {
        let total_bytes = shard.size;
        let (vram_fit, vram_fit_label) = classify_vram_fit(total_bytes);
        let quant_label = extract_quant_label(&stem);
        let id = slugify(&shard.path);
        let suggested_slug = slugify(&format!("{}-{}", repo_short, quant_label));

        quants.push(HfQuantEntry {
            id,
            display_name: stem,
            quant_label,
            total_bytes,
            shard_count: 1,
            expected_shards: 1,
            vram_fit,
            vram_fit_label: vram_fit_label.to_string(),
            shards: vec![shard],
            suggested_slug,
        });
    }

    quants.sort_by(|a, b| a.total_bytes.cmp(&b.total_bytes).then_with(|| a.display_name.cmp(&b.display_name)));
    quants
}

/// Checks whether `free_bytes >= 1.2 * remaining_bytes_to_download`.
pub fn check_disk_space_requirement(
    free_bytes: u64,
    total_quant_bytes: u64,
    already_on_disk_bytes: u64,
) -> Result<(), String> {
    let remaining = total_quant_bytes.saturating_sub(already_on_disk_bytes);
    let required = ((remaining as f64) * REQUIRED_SPACE_MULTIPLIER).ceil() as u64;
    if free_bytes < required {
        return Err(format!(
            "Insufficient disk space: {:.2} GiB free, need at least {:.2} GiB (1.2× remaining {:.2} GiB)",
            free_bytes as f64 / GIB as f64,
            required as f64 / GIB as f64,
            remaining as f64 / GIB as f64
        ));
    }
    Ok(())
}

/// Queries Hugging Face `/api/models/{repo}/tree/main?recursive=true` and attaches `E:\` free disk space.
pub async fn inspect_hf_repo(raw_input: &str, models_dir: &Path) -> Result<HfRepoInspection, String> {
    let repo_id = parse_hf_repo_input(raw_input)?;
    let url = format!(
        "https://huggingface.co/api/models/{}/tree/main?recursive=true",
        repo_id
    );

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("AIAI-Launcher/0.1.0")
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Hugging Face request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Hugging Face API returned HTTP {} for {}",
            resp.status(),
            repo_id
        ));
    }

    let entries: Vec<HfTreeEntry> = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse Hugging Face repo tree: {}", e))?;

    let quants = group_hf_tree_entries(&repo_id, &entries);
    if quants.is_empty() {
        return Err(format!("No downloadable .gguf files found in {}", repo_id));
    }

    let free_bytes = win32_process::get_disk_space(models_dir)
        .map(|d| d.free_bytes)
        .unwrap_or(0);

    Ok(HfRepoInspection {
        repo_id,
        quants,
        free_bytes,
        required_multiplier: REQUIRED_SPACE_MULTIPLIER,
    })
}

/// Computes streaming SHA-256 of `part_path`, checks against `expected_sha256` (removing corrupt
/// `.part` on mismatch), atomically renames `.part` -> `.gguf`, and records the hash in
/// `E:\AIAI\cache\file_hashes.json`.
pub fn finalize_and_verify_part(
    part_path: &Path,
    final_path: &Path,
    expected_sha256: Option<&str>,
    hash_cache_path: &Path,
) -> Result<String, String> {
    let computed = updates::compute_sha256_streaming(part_path)
        .map_err(|e| format!("SHA-256 read failed for {}: {}", part_path.display(), e))?;

    if let Some(expected) = expected_sha256 {
        let exp = expected.trim();
        if !exp.is_empty() && !computed.eq_ignore_ascii_case(exp) {
            let _ = fs::remove_file(part_path);
            return Err(format!(
                "SHA-256 mismatch for {} (expected {}, got {}). Corrupt .part file removed.",
                final_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("shard"),
                exp,
                computed
            ));
        }
    }

    if final_path.exists() {
        let _ = fs::remove_file(final_path);
    }
    fs::rename(part_path, final_path).map_err(|e| {
        format!(
            "Failed to rename {} to {}: {}",
            part_path.display(),
            final_path.display(),
            e
        )
    })?;

    if let Ok((size, mtime_secs)) = updates::file_size_and_mtime(final_path) {
        let mut cache = FileHashCache::load(hash_cache_path);
        cache.entries.insert(
            updates::canonical_key(final_path),
            CachedFileHash {
                size,
                mtime_secs,
                sha256: computed.clone(),
            },
        );
        let _ = cache.save(hash_cache_path);
    }

    Ok(computed)
}

/// Computes bytes already present on disk for a quant's shards (complete `.gguf` or valid `.part`).
pub fn bytes_already_on_disk(dest_dir: &Path, shards: &[HfShardFile]) -> u64 {
    let mut sum = 0u64;
    for s in shards {
        let final_p = dest_dir.join(&s.filename);
        if final_p.is_file() {
            if let Ok(m) = fs::metadata(&final_p) {
                sum = sum.saturating_add(m.len().min(s.size.max(m.len())));
                continue;
            }
        }
        let part_p = dest_dir.join(format!("{}.part", s.filename));
        if part_p.is_file() {
            if let Ok(m) = fs::metadata(&part_p) {
                let len = m.len();
                if s.size == 0 || len <= s.size {
                    sum = sum.saturating_add(len);
                }
            }
        }
    }
    sum
}

/// Downloads a single shard to `<dest_dir>/<basename>.part` with HTTP `Range` resume,
/// immediate cancellation, throttled progress callbacks, and SHA-256 verification.
#[allow(clippy::too_many_arguments)]
pub async fn download_shard_resumable<F>(
    client: &reqwest::Client,
    dest_dir: &Path,
    shard: &HfShardFile,
    hash_cache_path: &Path,
    cancel_rx: &mut watch::Receiver<bool>,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(u64, f64, &str),
{
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create {}: {}", dest_dir.display(), e))?;

    let safe_name = sanitize_basename(&shard.filename)?;
    let final_path = dest_dir.join(&safe_name);
    let part_path = dest_dir.join(format!("{}.part", safe_name));

    // If final .gguf already exists with expected size, verify hash cache / SHA-256 and skip
    if final_path.is_file() {
        let meta_size = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);
        if shard.size == 0 || meta_size == shard.size {
            if let Some(ref exp) = shard.sha256_oid {
                let fp_clone = final_path.clone();
                let exp_clone = exp.clone();
                let cache_clone = hash_cache_path.to_path_buf();
                let already_ok = tokio::task::spawn_blocking(move || {
                    if let Ok((sz, mtime)) = updates::file_size_and_mtime(&fp_clone) {
                        let cache = FileHashCache::load(&cache_clone);
                        let key = updates::canonical_key(&fp_clone);
                        if let Some(entry) = cache.entries.get(&key) {
                            if entry.size == sz
                                && entry.mtime_secs == mtime
                                && entry.sha256.eq_ignore_ascii_case(&exp_clone)
                            {
                                return true;
                            }
                        }
                    }
                    updates::compute_sha256_streaming(&fp_clone)
                        .map(|h| h.eq_ignore_ascii_case(&exp_clone))
                        .unwrap_or(false)
                })
                .await
                .unwrap_or(false);

                if already_ok {
                    on_progress(meta_size, 0.0, "already_verified");
                    return Ok(());
                }
                let _ = fs::remove_file(&final_path);
            } else {
                on_progress(meta_size, 0.0, "already_present");
                return Ok(());
            }
        }
    }

    let mut part_len: u64 = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);

    // Edge-case guard 1a: if .part already matches expected size, skip straight to SHA-256 check
    if shard.size > 0 && part_len == shard.size {
        on_progress(part_len, 0.0, "verifying");
        let p_clone = part_path.clone();
        let f_clone = final_path.clone();
        let exp = shard.sha256_oid.clone();
        let hc = hash_cache_path.to_path_buf();
        tokio::task::spawn_blocking(move || {
            finalize_and_verify_part(&p_clone, &f_clone, exp.as_deref(), &hc)
        })
        .await
        .map_err(|e| format!("Verification task panicked: {}", e))??;
        return Ok(());
    }

    // Edge-case guard 1b: oversized .part cannot be resumed safely — truncate to 0
    if shard.size > 0 && part_len > shard.size {
        let _ = File::create(&part_path);
        part_len = 0;
    }

    let mut resp = {
        let mut req = client.get(&shard.download_url);
        if part_len > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={}-", part_len));
        }
        req.send()
            .await
            .map_err(|e| format!("Download request failed for {}: {}", safe_name, e))?
    };

    // Edge-case guard 1c/1d: handle 200 OK (server ignored Range) and 416 (Range Not Satisfiable)
    let mut append = false;
    if part_len > 0 {
        match resp.status() {
            StatusCode::PARTIAL_CONTENT => {
                append = true;
            }
            StatusCode::OK => {
                // Server ignored Range header — truncate .part and restart from byte 0
                part_len = 0;
                append = false;
            }
            StatusCode::RANGE_NOT_SATISFIABLE => {
                // Truncate .part and re-issue fresh GET from byte 0 without Range header
                let _ = File::create(&part_path);
                part_len = 0;
                append = false;
                resp = client
                    .get(&shard.download_url)
                    .send()
                    .await
                    .map_err(|e| format!("Restart download failed for {}: {}", safe_name, e))?;
            }
            other => {
                return Err(format!("Download failed for {} (HTTP {})", safe_name, other));
            }
        }
    }

    if !resp.status().is_success() {
        return Err(format!(
            "Download failed for {} (HTTP {})",
            safe_name,
            resp.status()
        ));
    }

    let mut file = if append {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&part_path)
            .map_err(|e| format!("Failed opening {} for resume: {}", part_path.display(), e))?
    } else {
        File::create(&part_path)
            .map_err(|e| format!("Failed creating {}: {}", part_path.display(), e))?
    };

    let mut downloaded = part_len;
    let started_bytes = part_len;
    let started_at = Instant::now();
    let mut last_emit = Instant::now();
    let mut stream = resp.bytes_stream();

    on_progress(downloaded, 0.0, "downloading");

    loop {
        if *cancel_rx.borrow() {
            let _ = file.flush();
            return Err("Import cancelled".to_string());
        }

        let next_chunk = tokio::select! {
            chunk = stream.next() => chunk,
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    let _ = file.flush();
                    return Err("Import cancelled".to_string());
                }
                continue;
            }
        };

        let Some(chunk_res) = next_chunk else {
            break;
        };

        let chunk = chunk_res.map_err(|e| format!("Download stream error: {}", e))?;
        file.write_all(&chunk)
            .map_err(|e| format!("Failed writing chunk to {}: {}", part_path.display(), e))?;
        downloaded += chunk.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(250) {
            let elapsed_secs = started_at.elapsed().as_secs_f64().max(0.05);
            let speed_mbps =
                ((downloaded.saturating_sub(started_bytes)) as f64 / (1024.0 * 1024.0))
                    / elapsed_secs;
            on_progress(downloaded, speed_mbps, "downloading");
            last_emit = Instant::now();
        }
    }

    file.flush()
        .map_err(|e| format!("Failed flushing {}: {}", part_path.display(), e))?;
    drop(file);

    on_progress(downloaded, 0.0, "verifying");

    let p_clone = part_path.clone();
    let f_clone = final_path.clone();
    let exp = shard.sha256_oid.clone();
    let hc = hash_cache_path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        finalize_and_verify_part(&p_clone, &f_clone, exp.as_deref(), &hc)
    })
    .await
    .map_err(|e| format!("SHA-256 verification task panicked: {}", e))??;

    Ok(())
}

/// Generates a sensible default ROCm `[models.<slug>]` profile for a newly imported HF model.
pub fn build_imported_model_config(
    repo_id: &str,
    quant: &HfQuantEntry,
    slug: &str,
    primary_gguf_path: &Path,
) -> ModelConfig {
    let mut balanced_args = vec!["-c".to_string(), "32768".to_string()];
    if quant.vram_fit != VramFit::Comfortable {
        balanced_args.extend([
            "-ctk".to_string(),
            "q8_0".to_string(),
            "-ctv".to_string(),
            "q8_0".to_string(),
        ]);
    }

    let mut presets = BTreeMap::new();
    presets.insert(
        "balanced".to_string(),
        PresetConfig {
            args: balanced_args,
            lora_path: String::new(),
        },
    );
    presets.insert(
        "long_context".to_string(),
        PresetConfig {
            args: vec![
                "-c".to_string(),
                "65536".to_string(),
                "-ctk".to_string(),
                "q8_0".to_string(),
                "-ctv".to_string(),
                "q8_0".to_string(),
            ],
            lora_path: String::new(),
        },
    );

    ModelConfig {
        display_name: quant.display_name.clone(),
        model_path: primary_gguf_path.to_string_lossy().into_owned(),
        alias: slug.to_string(),
        hf_repo: repo_id.to_string(),
        base_args: vec![
            "--load-mode".to_string(),
            "mmap".to_string(),
            "--lazy-mode".to_string(),
            "on".to_string(),
            "-ngl".to_string(),
            "99".to_string(),
            "-fa".to_string(),
            "on".to_string(),
            "-np".to_string(),
            "1".to_string(),
            "--jinja".to_string(),
            "--metrics".to_string(),
        ],
        extra_args: Vec::new(),
        presets,
        lora_path: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::HfLfsInfo;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aiai_hf_{}_{}", name, nanos));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_hf_repo_ids_and_urls() {
        assert_eq!(
            parse_hf_repo_input("OS-Software/Qwen4-35B-A3B-Uncensored-Heretic-v3-GGUF").unwrap(),
            "OS-Software/Qwen4-35B-A3B-Uncensored-Heretic-v3-GGUF"
        );
        assert_eq!(
            parse_hf_repo_input("https://huggingface.co/Qwen/Qwen2.5-7B-Instruct-GGUF/tree/main")
                .unwrap(),
            "Qwen/Qwen2.5-7B-Instruct-GGUF"
        );
        assert_eq!(
            parse_hf_repo_input("https://hf.co/bartowski/Model-GGUF?show_file_info=1").unwrap(),
            "bartowski/Model-GGUF"
        );
        assert!(parse_hf_repo_input("invalid").is_err());
        assert!(parse_hf_repo_input("https://example.com/a/b").is_err());
    }

    #[test]
    fn classifies_vram_fit_thresholds() {
        assert_eq!(classify_vram_fit(12 * GIB).0, VramFit::Comfortable);
        assert_eq!(classify_vram_fit(16 * GIB).0, VramFit::Tight);
        assert_eq!(classify_vram_fit(20 * GIB).0, VramFit::Tight);
        assert_eq!(classify_vram_fit(25 * GIB).0, VramFit::NeedsMmap);
    }

    #[test]
    fn groups_nested_shards_skips_mmproj_and_preserves_full_download_url() {
        let entries = vec![
            HfTreeEntry {
                path: "IQ3_XXS/Model-IQ3_XXS-00001-of-00002.gguf".into(),
                size: None,
                lfs: Some(HfLfsInfo {
                    oid: "aaa".into(),
                    size: 12 * GIB,
                }),
            },
            HfTreeEntry {
                path: "IQ3_XXS/Model-IQ3_XXS-00002-of-00002.gguf".into(),
                size: None,
                lfs: Some(HfLfsInfo {
                    oid: "bbb".into(),
                    size: 10 * GIB,
                }),
            },
            HfTreeEntry {
                path: "mmproj-model-f16.gguf".into(),
                size: None,
                lfs: Some(HfLfsInfo {
                    oid: "ccc".into(),
                    size: 1 * GIB,
                }),
            },
            HfTreeEntry {
                path: "Q4_K_M/Small Model Q4_K_M.gguf".into(),
                size: None,
                lfs: Some(HfLfsInfo {
                    oid: "ddd".into(),
                    size: 5 * GIB,
                }),
            },
        ];

        let quants = group_hf_tree_entries("org/repo", &entries);
        assert_eq!(quants.len(), 2, "mmproj skipped and shards grouped");

        let small = &quants[0];
        assert_eq!(small.vram_fit, VramFit::Comfortable);
        assert_eq!(small.shard_count, 1);
        assert_eq!(small.shards[0].filename, "Small Model Q4_K_M.gguf");
        assert_eq!(
            small.shards[0].download_url,
            "https://huggingface.co/org/repo/resolve/main/Q4_K_M/Small%20Model%20Q4_K_M.gguf"
        );

        let sharded = &quants[1];
        assert_eq!(sharded.vram_fit, VramFit::NeedsMmap);
        assert_eq!(sharded.shard_count, 2);
        assert_eq!(sharded.expected_shards, 2);
        assert_eq!(sharded.total_bytes, 22 * GIB);
        assert_eq!(sharded.shards[0].filename, "Model-IQ3_XXS-00001-of-00002.gguf");
        assert_eq!(
            sharded.shards[0].download_url,
            "https://huggingface.co/org/repo/resolve/main/IQ3_XXS/Model-IQ3_XXS-00001-of-00002.gguf"
        );
    }

    #[test]
    fn checks_disk_space_with_resumed_headroom() {
        // Fresh 10 GiB needs 12 GiB free
        assert!(check_disk_space_requirement(11 * GIB, 10 * GIB, 0).is_err());
        assert!(check_disk_space_requirement(12 * GIB, 10 * GIB, 0).is_ok());

        // Resuming with 8 GiB already on disk leaves 2 GiB (needs 2.4 GiB)
        assert!(check_disk_space_requirement(3 * GIB, 10 * GIB, 8 * GIB).is_ok());
        assert!(check_disk_space_requirement(2 * GIB, 10 * GIB, 8 * GIB).is_err());
    }

    #[test]
    fn finalize_and_verify_part_renames_caches_and_rejects_corrupt_hash() {
        let root = temp_dir("verify");
        let hash_cache = root.join("file_hashes.json");

        // 1. Valid SHA-256 -> renames to .gguf and persists cache entry
        let part_ok = root.join("good.gguf.part");
        let final_ok = root.join("good.gguf");
        fs::write(&part_ok, b"valid model bytes").unwrap();
        let expected_sha = updates::compute_sha256_streaming(&part_ok).unwrap();

        let verified = finalize_and_verify_part(
            &part_ok,
            &final_ok,
            Some(&expected_sha),
            &hash_cache,
        )
        .expect("matching sha256 should succeed");
        assert_eq!(verified, expected_sha);
        assert!(!part_ok.exists());
        assert!(final_ok.is_file());
        let cache = FileHashCache::load(&hash_cache);
        assert!(cache.entries.contains_key(&updates::canonical_key(&final_ok)));

        // 2. Mismatched SHA-256 -> deletes corrupt .part and returns error
        let part_bad = root.join("bad.gguf.part");
        let final_bad = root.join("bad.gguf");
        fs::write(&part_bad, b"corrupted bytes").unwrap();
        let res = finalize_and_verify_part(
            &part_bad,
            &final_bad,
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
            &hash_cache,
        );
        assert!(res.is_err());
        assert!(!part_bad.exists(), "corrupt .part must be removed");
        assert!(!final_bad.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
