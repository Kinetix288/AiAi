use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::Local;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct LogPair {
    pub out_path: PathBuf,
    pub err_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogTailChunk {
    pub path: String,
    pub next_offset: u64,
    pub content: String,
    pub reset: bool,
}

fn sanitize_segment(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "model".to_string()
    } else {
        cleaned
    }
}

/// Create `<sanitized_model_id>_YYYY-MM-DD_HH-MM-SS_out.log` and `_err.log`,
/// and prune older runs so at most `max_logs` runs remain.
pub fn prepare_run_logs(
    logs_dir: &Path,
    model_id: &str,
    max_logs: usize,
) -> Result<LogPair, String> {
    std::fs::create_dir_all(logs_dir)
        .map_err(|e| format!("Failed to create logs dir {}: {}", logs_dir.display(), e))?;

    let sanitized = sanitize_segment(model_id);
    let ts = Local::now().format("%Y-%m-%d_%H-%M-%S");
    let out_path = logs_dir.join(format!("{}_{}_out.log", sanitized, ts));
    let err_path = logs_dir.join(format!("{}_{}_err.log", sanitized, ts));

    // Touch files before pruning so this run is counted among the newest runs.
    std::fs::File::create(&out_path)
        .map_err(|e| format!("Failed to create {}: {}", out_path.display(), e))?;
    std::fs::File::create(&err_path)
        .map_err(|e| format!("Failed to create {}: {}", err_path.display(), e))?;

    prune_old_logs(logs_dir, max_logs.max(1));

    Ok(LogPair { out_path, err_path })
}

/// Group `*_out.log` and `*_err.log` by run prefix and delete the oldest runs
/// beyond `max_logs`.
pub fn prune_old_logs(logs_dir: &Path, max_logs: usize) {
    let Ok(entries) = std::fs::read_dir(logs_dir) else {
        return;
    };

    let mut runs: BTreeMap<String, (SystemTime, Vec<PathBuf>)> = BTreeMap::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        let run_key = if let Some(prefix) = name.strip_suffix("_out.log") {
            prefix.to_string()
        } else if let Some(prefix) = name.strip_suffix("_err.log") {
            prefix.to_string()
        } else {
            continue;
        };

        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);

        let slot = runs.entry(run_key).or_insert_with(|| (mtime, Vec::new()));
        if mtime > slot.0 {
            slot.0 = mtime;
        }
        slot.1.push(path);
    }

    let mut sorted: Vec<(String, SystemTime, Vec<PathBuf>)> = runs
        .into_iter()
        .map(|(k, (t, files))| (k, t, files))
        .collect();

    // Newest first (mtime desc, then run key desc as tie-breaker)
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));

    for (_, _, files) in sorted.into_iter().skip(max_logs) {
        for f in files {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// Read the last `count` lines of a log file as UTF-8 lossy.
pub fn read_last_lines(path: &Path, count: usize) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    if lines.len() <= count {
        lines
    } else {
        lines[lines.len() - count..].to_vec()
    }
}

/// Incrementally read a log file from `offset` (up to 64 KiB per chunk).
/// If the file shrank or was rotated (size < offset), resets to offset 0 and sets `reset = true`.
pub fn read_log_chunk(path: &Path, offset: u64) -> LogTailChunk {
    const MAX_CHUNK: usize = 64 * 1024;
    let path_str = path.to_string_lossy().into_owned();

    let Ok(mut file) = std::fs::File::open(path) else {
        return LogTailChunk {
            path: path_str,
            next_offset: 0,
            content: String::new(),
            reset: offset > 0,
        };
    };

    let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let (start_offset, reset) = if offset > file_len {
        (0, true)
    } else if offset == 0 && file_len > MAX_CHUNK as u64 {
        // Initial open on a large log: jump to the last 64 KiB
        (file_len - MAX_CHUNK as u64, true)
    } else {
        (offset, false)
    };

    if file.seek(SeekFrom::Start(start_offset)).is_err() {
        return LogTailChunk {
            path: path_str,
            next_offset: start_offset,
            content: String::new(),
            reset,
        };
    }

    let mut buf = vec![0u8; MAX_CHUNK];
    let n = file.read(&mut buf).unwrap_or(0);
    buf.truncate(n);

    LogTailChunk {
        path: path_str,
        next_offset: start_offset + n as u64,
        content: String::from_utf8_lossy(&buf).into_owned(),
        reset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aiai_logs_{}_{}", name, nanos));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn prunes_oldest_runs_to_max_logs_and_reads_last_15_lines() {
        let dir = temp_dir("rotation");

        for i in 1..=7 {
            let out = dir.join(format!("qwen4_2026-01-0{}_12-00-00_out.log", i));
            let err = dir.join(format!("qwen4_2026-01-0{}_12-00-00_err.log", i));
            std::fs::write(&out, format!("out {}", i)).unwrap();
            std::fs::write(&err, format!("err {}", i)).unwrap();
        }

        prune_old_logs(&dir, 5);

        let remaining: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(remaining.len(), 10, "5 runs * 2 files = 10 files");
        assert!(!remaining.iter().any(|n| n.contains("2026-01-01")));
        assert!(!remaining.iter().any(|n| n.contains("2026-01-02")));
        assert!(remaining.iter().any(|n| n.contains("2026-01-07_12-00-00_err.log")));

        let err_file = dir.join("tail_test_err.log");
        let content: String = (1..=30).map(|n| format!("line {}\n", n)).collect();
        std::fs::write(&err_file, content).unwrap();

        let last15 = read_last_lines(&err_file, 15);
        assert_eq!(last15.len(), 15);
        assert_eq!(last15.first().unwrap(), "line 16");
        assert_eq!(last15.last().unwrap(), "line 30");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
