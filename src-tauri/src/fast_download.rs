use crate::config::Downloads;
use reqwest::{header::*, Client, Url};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::windows::fs::FileExt,
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;

#[derive(Serialize, Deserialize, PartialEq, Debug)]
struct Progress {
    source: String,
    total: u64,
    offsets: Vec<u64>,
}
fn ranges(size: u64, n: usize, enabled: bool) -> Vec<(u64, u64)> {
    let count = if enabled && size >= 4 * 1024 * 1024 {
        n.clamp(1, 16)
    } else {
        1
    } as u64;
    let at = |i: u64| size / count * i + (size % count).min(i);
    (0..count).map(|i| (at(i), at(i + 1))).collect()
}
fn err(e: impl ToString) -> String {
    strip_urls(&e.to_string())
}

fn safe_http_err(e: reqwest::Error) -> String {
    if let Some(status) = e.status() {
        return format!("HTTP {}", status.as_u16());
    }
    if e.is_timeout() {
        return "Network timeout".into();
    }
    if e.is_connect() {
        return "Connection failed".into();
    }
    if e.is_redirect() {
        return "Redirect failed".into();
    }
    if e.is_body() || e.is_decode() {
        return "Download stream interrupted".into();
    }
    "HTTP request failed".into()
}

fn strip_urls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("http://").or_else(|| rest.find("https://")) {
        out.push_str(&rest[..pos]);
        out.push_str("<url>");
        let after = &rest[pos..];
        let end = after
            .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '"' | '\'' | ',' | ';'))
            .unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}
fn request(client: &Client, url: Url, token: &str) -> reqwest::RequestBuilder {
    let auth = matches!(url.host_str(), Some("huggingface.co" | "hf.co"));
    let r = client.get(url).header(ACCEPT_ENCODING, "identity");
    if auth && !token.trim().is_empty() {
        r.bearer_auth(token.trim())
    } else {
        r
    }
}
fn save(path: &Path, state: &Progress) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec(state).map_err(err)?).map_err(err)?;
    fs::rename(tmp, path).map_err(err)
}
pub(crate) fn meta_path_for(part: &Path) -> std::path::PathBuf {
    part.with_file_name(format!(
        "{}.meta.json",
        part.file_name().unwrap_or_default().to_string_lossy()
    ))
}

pub(crate) fn remove_staging_files(part: &Path) -> Vec<String> {
    let meta = meta_path_for(part);
    let mut errors = Vec::new();
    for p in [part, meta.as_path(), meta.with_extension("json.tmp").as_path()] {
        if let Err(e) = fs::remove_file(p) {
            if e.kind() != std::io::ErrorKind::NotFound {
                errors.push(format!("{}: {}", p.display(), e));
            }
        }
    }
    errors
}

fn can_resume(segmented: bool, identity: &str, etag: &str) -> bool {
    segmented && (!identity.trim().is_empty() || !etag.trim().is_empty())
}

fn load(path: &Path, source: &str, total: u64, n: usize) -> Option<Progress> {
    let p: Progress = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (p.source == source && p.total == total && p.offsets.len() == n).then_some(p)
}

#[derive(Debug, PartialEq)]
enum FetchError {
    RetryFull,
    Fatal(String),
}

impl From<String> for FetchError {
    fn from(s: String) -> Self {
        Self::Fatal(s)
    }
}

fn is_valid_range_response(status: u16, content_range: Option<&str>, pos: u64, end: u64, size: u64) -> bool {
    let expected = format!("bytes {pos}-{}/{size}", end - 1);
    status == 206 && content_range == Some(expected.as_str())
}

fn is_range_fallback_needed(status: u16, content_range: Option<&str>, pos: u64, end: u64, size: u64) -> bool {
    // Only trigger full fallback on ignored/malformed range responses (e.g. 200 or bad 206).
    // Never fall back on auth errors (401/403) or other HTTP errors.
    if status == 200 || status == 206 {
        !is_valid_range_response(status, content_range, pos, end, size)
    } else {
        false
    }
}

pub async fn fetch(
    url: &str,
    part: &Path,
    identity: &str,
    opts: &Downloads,
    mut cancel: watch::Receiver<bool>,
    mut report: impl FnMut(u64, u64, f64, usize),
) -> Result<(), String> {
    if *cancel.borrow() {
        return Err("Cancelled".into());
    }
    let client = Client::builder()
        .https_only(true)
        .http1_only()
        .tcp_nodelay(true)
        .pool_max_idle_per_host(16)
        .user_agent("AIAI-Launcher")
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(90))
        .build()
        .map_err(err)?;
    let probe_fut = request(&client, Url::parse(url).map_err(err)?, &opts.hf_token)
        .header(RANGE, "bytes=0-0")
        .send();
    let probe = tokio::select! {
        r = probe_fut => r.map_err(safe_http_err)?.error_for_status().map_err(safe_http_err)?,
        _ = cancel.changed() => return Err("Cancelled".into()),
    };
    let edge = probe.url().clone();
    let partial = probe.status().as_u16() == 206;
    let size = if partial {
        probe
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok()?.strip_prefix("bytes 0-0/")?.parse().ok())
    } else {
        probe.content_length()
    }
    .filter(|v| *v > 0)
    .ok_or("Missing file length")?;
    let spans = ranges(
        size,
        opts.download_connections,
        partial
            && probe
                .headers()
                .get(ACCEPT_RANGES)
                .is_some_and(|v| v == "bytes"),
    );
    let etag = probe
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let source = format!("{url}|{}|{etag}", identity.trim());
    drop(probe);
    let meta = meta_path_for(part);
    for p in [part, &meta, &meta.with_extension("json.tmp")] {
        if fs::symlink_metadata(p).is_ok_and(|m| !m.is_file()) {
            return Err("Unexpected download destination".into());
        }
    }
    let mut use_spans = spans;
    let mut retried_full = false;
    loop {
        let segmented = use_spans.len() > 1;
        let has_validator = can_resume(segmented, identity, &etag);
        let old = load(&meta, &source, size, use_spans.len()).filter(|p| {
            has_validator
                && fs::metadata(part).is_ok_and(|m| m.len() == size)
                && p.offsets
                    .iter()
                    .zip(&use_spans)
                    .all(|(o, (a, b))| o >= a && o <= b)
        });
        if old.is_none() {
            let _ = fs::remove_file(&meta);
            let _ = fs::remove_file(meta.with_extension("json.tmp"));
        }
        let offsets: Vec<_> = use_spans
            .iter()
            .enumerate()
            .map(|(i, (a, _))| AtomicU64::new(old.as_ref().map_or(*a, |p| p.offsets[i])))
            .collect();
        let file = Arc::new(
            fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(old.is_none())
                .open(part)
                .map_err(err)?,
        );
        file.set_len(size).map_err(err)?;
        let start = Instant::now();
        let received = AtomicU64::new(0);
        let workers = use_spans.iter().zip(&offsets).map(|(&(_, end), offset)| {
            let mut req = request(&client, edge.clone(), &opts.hf_token);
            let mut pos = offset.load(Relaxed);
            let file = file.clone();
            let received = &received;
            let mut stop = cancel.clone();
            async move {
                if pos == end {
                    return Ok::<(), FetchError>(());
                }
                if segmented {
                    req = req.header(RANGE, format!("bytes={pos}-{}", end - 1));
                }
                let mut response = tokio::select! {
                    r = req.send() => r.map_err(safe_http_err)?.error_for_status().map_err(safe_http_err)?,
                    _ = stop.changed() => return Err(FetchError::Fatal("Cancelled".into())),
                };
                if segmented {
                    let status = response.status().as_u16();
                    let cr = response.headers().get(CONTENT_RANGE).and_then(|h| h.to_str().ok());
                    if is_range_fallback_needed(status, cr, pos, end, size) {
                        return Err(FetchError::RetryFull);
                    }
                    if !is_valid_range_response(status, cr, pos, end, size) {
                        return Err(FetchError::Fatal("Invalid CDN byte range".into()));
                    }
                }
                let mut block = Vec::with_capacity(524288);
                loop {
                    if *stop.borrow() {
                        return Err(FetchError::Fatal("Cancelled".into()));
                    }
                    let chunk = tokio::select! {
                        r = response.chunk() => r.map_err(safe_http_err)?,
                        _ = stop.changed() => return Err(FetchError::Fatal("Cancelled".into())),
                    };
                    if let Some(ref data) = chunk {
                        let bytes = received.fetch_add(data.len() as u64, Relaxed) + data.len() as u64;
                        if opts.download_bandwidth_mbps > 0 {
                            let wait = Duration::from_secs_f64(
                                bytes as f64 / (125000. * opts.download_bandwidth_mbps as f64),
                            )
                            .saturating_sub(start.elapsed());
                            if !wait.is_zero() {
                                tokio::select! {
                                    _ = tokio::time::sleep(wait) => {},
                                    _ = stop.changed() => return Err(FetchError::Fatal("Cancelled".into())),
                                }
                            }
                        }
                        block.extend_from_slice(data);
                        if block.len() < 524288 {
                            continue;
                        }
                    }
                    let len = block.len() as u64;
                    if len > end - pos {
                        return Err(FetchError::Fatal("Oversized response".into()));
                    }
                    let f = file.clone();
                    block = tokio::task::spawn_blocking(move || {
                        let mut n = 0;
                        while n < block.len() {
                            let written = f.seek_write(&block[n..], pos + n as u64).map_err(err)?;
                            if written == 0 {
                                return Err("Short write".to_string());
                            }
                            n += written;
                        }
                        block.clear();
                        Ok(block)
                    })
                    .await
                    .map_err(err)??;
                    pos += len;
                    offset.store(pos, Relaxed);
                    if chunk.is_none() {
                        break;
                    }
                }
                if pos != end {
                    return Err(FetchError::Fatal("Incomplete response".into()));
                }
                Ok(())
            }
        });
        let all = futures_util::future::join_all(workers);
        tokio::pin!(all);
        let mut tick = tokio::time::interval(Duration::from_millis(200));
        let mut last = (Instant::now(), 0);
        let mut count = 0;
        let retry_full = loop {
            let result = tokio::select! {r=&mut all=>Some(r),_=tick.tick()=>None};
            let state = Progress {
                source: source.clone(),
                total: size,
                offsets: offsets.iter().map(|v| v.load(Relaxed)).collect(),
            };
            let done = state
                .offsets
                .iter()
                .zip(&use_spans)
                .map(|(o, (a, _))| o - a)
                .sum();
            let active = state
                .offsets
                .iter()
                .zip(&use_spans)
                .filter(|(o, (_, b))| *o < b)
                .count();
            let bytes = received.load(Relaxed);
            report(
                done,
                size,
                (bytes - last.1) as f64 / 1048576. / last.0.elapsed().as_secs_f64().max(0.001),
                active,
            );
            last = (Instant::now(), bytes);
            if count % 5 == 0 || result.is_some() {
                let f_sync = file.clone();
                tokio::task::spawn_blocking(move || f_sync.sync_data())
                    .await
                    .map_err(err)?
                    .map_err(err)?;
                save(&meta, &state)?
            }
            count += 1;
            if let Some(results) = result {
                let mut need_fallback = false;
                let mut first_fatal: Option<String> = None;
                for r in results {
                    match r {
                        Ok(()) => {}
                        Err(FetchError::RetryFull) => need_fallback = true,
                        Err(FetchError::Fatal(msg)) => {
                            if first_fatal.is_none() {
                                first_fatal = Some(msg);
                            }
                        }
                    }
                }
                if let Some(msg) = first_fatal {
                    if msg == "Cancelled" {
                        return Err(msg);
                    }
                    if !need_fallback {
                        return Err(msg);
                    }
                }
                if need_fallback {
                    break true;
                }
                if *cancel.borrow_and_update() {
                    return Err("Cancelled".into());
                }
                file.sync_all().map_err(err)?;
                fs::remove_file(&meta).map_err(err)?;
                return Ok(());
            }
        };
        drop(file);
        if retry_full && !retried_full {
            if *cancel.borrow() {
                return Err("Cancelled".into());
            }
            remove_staging_files(part);
            use_spans = vec![(0, size)];
            retried_full = true;
            continue;
        }
        return Err("Invalid CDN byte range".into());
    }
}
#[test]
fn balanced_ranges_and_fallback() {
    let n = 4194307;
    let r = ranges(n, 8, true);
    assert_eq!(r.len(), 8);
    assert_eq!(r.last().unwrap().1, n);
    assert!(r.windows(2).all(|p| p[0].1 == p[1].0));
    assert_eq!(ranges(n, 8, false), vec![(0, n)]);
    assert_eq!(ranges(100, 8, true).len(), 1);
}
#[test]
fn resume_metadata() {
    let file = std::env::temp_dir().join(format!("{}.part.meta.json", rand::random::<u64>()));
    let state = Progress {
        source: "a".into(),
        total: 10,
        offsets: vec![3, 8],
    };
    save(&file, &state).unwrap();
    assert_eq!(load(&file, "b", 10, 2), None);
    assert_eq!(load(&file, "a", 10, 2), Some(state));
    fs::remove_file(file).unwrap();
}

#[test]
fn remove_staging_files_cleans_and_reports_failures() {
    let dir = std::env::temp_dir().join(format!("aiai_stage_{}", rand::random::<u64>()));
    fs::create_dir_all(&dir).unwrap();
    let part = dir.join("model.gguf.part");
    let meta = meta_path_for(&part);
    let tmp = meta.with_extension("json.tmp");
    fs::write(&part, b"bad").unwrap();
    fs::write(&meta, b"{}").unwrap();
    fs::write(&tmp, b"{}").unwrap();
    assert!(remove_staging_files(&part).is_empty());
    assert!(!part.exists() && !meta.exists() && !tmp.exists());

    // Simulate unremovable staging target (directory where file expected)
    fs::create_dir(&part).unwrap();
    let errs = remove_staging_files(&part);
    assert!(!errs.is_empty(), "expected cleanup failure to be reported");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mid_download_range_fallback_rules() {
    assert!(!is_range_fallback_needed(206, Some("bytes 0-99/200"), 0, 100, 200));
    assert!(is_range_fallback_needed(200, None, 0, 100, 200));
    assert!(is_range_fallback_needed(206, Some("bytes 0-50/200"), 0, 100, 200));
    assert!(is_range_fallback_needed(206, None, 0, 100, 200));
    assert!(!is_range_fallback_needed(401, None, 0, 100, 200));
    assert!(!is_range_fallback_needed(403, None, 0, 100, 200));
}

#[test]
fn strips_signed_cdn_urls_from_errors() {
    let msg = strip_urls("error sending request for url (https://cdn.example.com/file?X-Amz-Signature=dummy123&token=abc)");
    assert!(!msg.contains("dummy123"));
    assert!(!msg.contains("token=abc"));
    assert!(msg.contains("<url>"));
}

#[test]
fn resume_requires_validator() {
    assert!(!can_resume(true, "", ""));
    assert!(!can_resume(true, "   ", "  "));
    assert!(can_resume(true, "abcdef", ""));
    assert!(can_resume(true, "", "\"etag-v1\""));
    assert!(!can_resume(false, "abcdef", "\"etag-v1\""));
}

#[test]
fn scoped_token() {
    let client = Client::new();
    for (host, expected) in [
        ("huggingface.co", true),
        ("hf.co", true),
        ("github.com", false),
        ("cdn.huggingface.co", false),
        ("huggingface.co.invalid", false),
    ] {
        let r = request(
            &client,
            Url::parse(&format!("https://{host}/a")).unwrap(),
            "test",
        )
        .build()
        .unwrap();
        assert_eq!(r.headers().contains_key(AUTHORIZATION), expected);
    }
}
