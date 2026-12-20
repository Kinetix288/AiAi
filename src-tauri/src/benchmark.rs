use std::path::Path;
use std::time::Duration;

use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const BASELINE_GENERATION_TPS: f64 = 117.0;
const MAX_HISTORY_ENTRIES: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkResult {
    pub timestamp: String,
    pub model_id: String,
    pub model_name: String,
    pub preset: String,
    pub prompt_tokens: u64,
    pub predicted_tokens: u64,
    pub prompt_per_second: f64,
    pub predicted_per_second: f64,
    pub draft_n: Option<u64>,
    pub draft_n_accepted: Option<u64>,
    pub draft_acceptance_rate: Option<f64>,
    pub baseline_tps: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BenchmarkHistoryEntry {
    pub timestamp: String,
    pub llama_build: String,
    pub model_id: String,
    pub model_name: String,
    pub preset: String,
    pub prefill_tps: f64,
    pub gen_tps: f64,
    pub mtp_acceptance_pct: Option<f64>,
    pub delta_gen_tps: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BenchmarkHistory {
    pub entries: Vec<BenchmarkHistoryEntry>,
}

impl BenchmarkHistory {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<BenchmarkHistory>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create benchmark cache dir: {}", e))?;
        }
        let tmp = path.with_extension("json.tmp");
        let serialized = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize benchmarks.json: {}", e))?;
        std::fs::write(&tmp, serialized)
            .map_err(|e| format!("Failed writing {}: {}", tmp.display(), e))?;
        std::fs::rename(&tmp, path)
            .map_err(|e| format!("Failed replacing {}: {}", path.display(), e))?;
        Ok(())
    }

    /// Appends a run and automatically computes `delta_gen_tps` against the most recent
    /// prior run for the same `(model_id, preset)`.
    pub fn append_with_delta(&mut self, mut entry: BenchmarkHistoryEntry) -> BenchmarkHistoryEntry {
        let prev_tps = self
            .entries
            .iter()
            .rev()
            .find(|e| e.model_id == entry.model_id && e.preset == entry.preset)
            .map(|e| e.gen_tps);

        entry.delta_gen_tps = prev_tps.map(|prev| entry.gen_tps - prev);
        self.entries.push(entry.clone());

        // Preserve the best result per pair even after it ages out of the recent window.
        if self.entries.len() > MAX_HISTORY_ENTRIES {
            let winners = self.best_indices();
            let cutoff = self.entries.len() - MAX_HISTORY_ENTRIES;
            let mut index = 0;
            self.entries.retain(|_| {
                let keep = index >= cutoff || winners.contains(&index);
                index += 1;
                keep
            });
        }

        entry
    }

    pub fn best_indices(&self) -> std::collections::HashSet<usize> {
        let mut best = std::collections::HashMap::<(&str, &str), usize>::new();
        for (i, row) in self.entries.iter().enumerate() {
            let old = best.entry((&row.model_id, &row.preset)).or_insert(i);
            if row.gen_tps >= self.entries[*old].gen_tps { *old = i; }
        }
        best.into_values().collect()
    }

    /// Returns up to `limit` most recent entries, newest first.
    pub fn recent(&self, limit: usize) -> Vec<BenchmarkHistoryEntry> {
        self.entries.iter().rev().take(limit).cloned().collect()
    }
}

/// Converts a live `BenchmarkResult` into a persistable `BenchmarkHistoryEntry`.
pub fn to_history_entry(res: &BenchmarkResult, llama_build: &str) -> BenchmarkHistoryEntry {
    BenchmarkHistoryEntry {
        timestamp: res.timestamp.clone(),
        llama_build: llama_build.to_string(),
        model_id: res.model_id.clone(),
        model_name: res.model_name.clone(),
        preset: res.preset.clone(),
        prefill_tps: res.prompt_per_second,
        gen_tps: res.predicted_per_second,
        mtp_acceptance_pct: res.draft_acceptance_rate,
        delta_gen_tps: None,
    }
}

/// Parse `timings` from a `POST /v1/chat/completions` llama-server response.
pub fn parse_benchmark_response(
    json: &serde_json::Value,
    model_id: &str,
    model_name: &str,
    preset: &str,
) -> Result<BenchmarkResult, String> {
    let timings = json
        .get("timings")
        .ok_or_else(|| "Response did not include `timings` object".to_string())?;

    let prompt_per_second = timings
        .get("prompt_per_second")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let predicted_per_second = timings
        .get("predicted_per_second")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let prompt_tokens = timings
        .get("prompt_n")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let predicted_tokens = timings
        .get("predicted_n")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let draft_n = timings.get("draft_n").and_then(|v| v.as_u64());
    let draft_n_accepted = timings.get("draft_n_accepted").and_then(|v| v.as_u64());
    let draft_acceptance_rate = match (draft_n, draft_n_accepted) {
        (Some(n), Some(acc)) if n > 0 => Some((acc as f64 / n as f64) * 100.0),
        _ => None,
    };

    Ok(BenchmarkResult {
        timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        model_id: model_id.to_string(),
        model_name: model_name.to_string(),
        preset: preset.to_string(),
        prompt_tokens,
        predicted_tokens,
        prompt_per_second,
        predicted_per_second,
        draft_n,
        draft_n_accepted,
        draft_acceptance_rate,
        baseline_tps: BASELINE_GENERATION_TPS,
    })
}

/// Runs a standardized uncached regression speed test against `http://127.0.0.1:<port>/v1/chat/completions`.
pub async fn run_speed_test(
    port: u16,
    api_key: Option<&str>,
    model_id: &str,
    model_name: &str,
    preset: &str,
) -> Result<BenchmarkResult, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

    let url = format!("http://127.0.0.1:{}/v1/chat/completions", port);
    let payload = json!({
        "model": model_id,
        "stream": false,
        "cache_prompt": false,
        "temperature": 0.0,
        "max_tokens": 256,
        "messages": [
            {
                "role": "system",
                "content": "You are a concise technical assistant. Answer directly without preamble."
            },
            {
                "role": "user",
                "content": "Explain how GPU memory bandwidth, KV cache quantization, and speculative decoding (MTP draft tokens) interact during autoregressive transformer inference. Provide 6 concise numbered points."
            }
        ]
    });

    let mut req = client.post(&url).json(&payload);
    if let Some(k) = api_key {
        if !k.is_empty() {
            req = req.bearer_auth(k);
        }
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Speed test request failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Server returned HTTP {}: {}", status, body));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse speed test JSON: {}", e))?;

    parse_benchmark_response(&body, model_id, model_name, preset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aiai_bench_{}_{}", name, nanos));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_benchmark_timings_and_mtp_acceptance_rate() {
        let payload = json!({
            "choices": [{ "message": { "content": "ok" } }],
            "timings": {
                "prompt_n": 128,
                "predicted_n": 256,
                "prompt_per_second": 1540.25,
                "predicted_per_second": 119.8,
                "draft_n": 100,
                "draft_n_accepted": 74
            }
        });

        let res = parse_benchmark_response(&payload, "qwen4-heretic-v3", "Qwen4 Heretic", "balanced")
            .expect("should parse timings");

        assert_eq!(res.prompt_tokens, 128);
        assert_eq!(res.predicted_tokens, 256);
        assert!((res.prompt_per_second - 1540.25).abs() < 1e-6);
        assert!((res.predicted_per_second - 119.8).abs() < 1e-6);
        assert_eq!(res.draft_n, Some(100));
        assert_eq!(res.draft_n_accepted, Some(74));
        assert!((res.draft_acceptance_rate.unwrap() - 74.0).abs() < 1e-6);
    }

    #[test]
    fn persists_history_and_computes_regression_deltas_per_model_and_preset() {
        let dir = temp_dir("history");
        let path = dir.join("benchmarks.json");
        let mut history = BenchmarkHistory::default();

        let e1 = history.append_with_delta(BenchmarkHistoryEntry {
            timestamp: "2026-12-20 00:01:00".into(),
            llama_build: "b1412".into(),
            model_id: "qwen4".into(),
            model_name: "Qwen4".into(),
            preset: "balanced".into(),
            prefill_tps: 1400.0,
            gen_tps: 115.0,
            mtp_acceptance_pct: Some(60.0),
            delta_gen_tps: None,
        });
        assert_eq!(e1.delta_gen_tps, None);

        // Different preset should NOT diff against balanced
        let e2 = history.append_with_delta(BenchmarkHistoryEntry {
            timestamp: "2026-12-20 00:02:00".into(),
            llama_build: "b1412".into(),
            model_id: "qwen4".into(),
            model_name: "Qwen4".into(),
            preset: "long_context".into(),
            prefill_tps: 1300.0,
            gen_tps: 98.0,
            mtp_acceptance_pct: None,
            delta_gen_tps: None,
        });
        assert_eq!(e2.delta_gen_tps, None);

        // Same model + preset diffs against e1 (117.5 - 115.0 = +2.5)
        let e3 = history.append_with_delta(BenchmarkHistoryEntry {
            timestamp: "2026-12-20 00:03:00".into(),
            llama_build: "b1420".into(),
            model_id: "qwen4".into(),
            model_name: "Qwen4".into(),
            preset: "balanced".into(),
            prefill_tps: 1450.0,
            gen_tps: 117.5,
            mtp_acceptance_pct: Some(63.0),
            delta_gen_tps: None,
        });
        assert!((e3.delta_gen_tps.unwrap() - 2.5).abs() < 1e-6);

        assert_eq!(history.best_indices(), std::collections::HashSet::from([1, 2]));
        let mut aged = history.clone();
        for _ in 0..110 { aged.append_with_delta(e1.clone()); }
        assert!(aged.entries.contains(&e3));
        assert!(aged.entries.contains(&e2));
        history.save_atomic(&path).unwrap();
        let reloaded = BenchmarkHistory::load(&path);
        assert_eq!(reloaded.entries.len(), 3);
        let recent = reloaded.recent(2);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].llama_build, "b1420");
        assert!((recent[0].delta_gen_tps.unwrap() - 2.5).abs() < 1e-6);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn csv_cell(value: &str) -> String {
    // Prevent spreadsheet formula evaluation for user-supplied names.
    let prefix = if value.trim_start().starts_with(['=', '+', '-', '@']) { "'" } else { "" };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}

pub fn csv(rows: &[BenchmarkHistoryEntry]) -> String {
    let mut out = String::from("Date,Build,Model ID,Model,Preset,Gen tok/s,Prefill tok/s,MTP %,Delta tok/s\r\n");
    for r in rows {
        let mut fields = [&r.timestamp, &r.llama_build, &r.model_id, &r.model_name, &r.preset]
            .map(|s| csv_cell(s)).to_vec();
        fields.extend([r.gen_tps.to_string(), r.prefill_tps.to_string(),
            r.mtp_acceptance_pct.map(|v| v.to_string()).unwrap_or_default(),
            r.delta_gen_tps.map(|v| v.to_string()).unwrap_or_default()]);
        out.push_str(&fields.join(","));
        out.push_str("\r\n");
    }
    out
}

#[test]
fn escapes_csv() {
    assert_eq!(csv_cell("a,\"b\"\nc"), "\"a,\"\"b\"\"\nc\"");
    assert_eq!(csv_cell("=1+1"), "\"'=1+1\"");
}

#[test]
fn fastest_run_is_scoped_to_model_and_preset() {
    let mut history = BenchmarkHistory::default();
    for (model, preset, speed) in [("a","x",9.), ("a","x",11.), ("b","x",8.), ("a","y",6.), ("a","x",11.)] {
        history.append_with_delta(BenchmarkHistoryEntry {
            timestamp: "2026-12-20".into(), llama_build: "b1".into(),
            model_id: model.into(), model_name: "Example".into(), preset: preset.into(),
            prefill_tps: 100., gen_tps: speed, mtp_acceptance_pct: None, delta_gen_tps: None,
        });
    }
    assert_eq!(history.best_indices(), std::collections::HashSet::from([2,3,4]));
}
