use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::dxgi::{self, DxgiVramInfo};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedMetrics {
    pub prompt_tps: Option<f64>,
    pub predicted_tps: Option<f64>,
    pub kv_cache_usage_ratio: Option<f64>,
    pub tokens_predicted_total: Option<u64>,
    pub n_tokens_max: Option<u64>,
    pub mtp_acceptance_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub vram: Option<DxgiVramInfo>,
    pub prompt_tps: Option<f64>,
    pub predicted_tps: Option<f64>,
    pub kv_cache_usage_ratio: Option<f64>,
    pub slots: Vec<Slot>,
    pub active_slots: usize,
    pub total_slots: usize,
    pub tokens_predicted_total: Option<u64>,
    pub mtp_acceptance_rate: Option<f64>,
}

/// Parse Prometheus text exposition from `llama-server --metrics`.
/// Supports both direct gauges (`llamacpp:predicted_tokens_seconds`) and cumulative counters
/// (`llamacpp:tokens_predicted_total / llamacpp:tokens_predicted_seconds_total`) emitted by
/// newer ROCm/HIP builds when idle gauges read 0.
pub fn parse_prometheus_metrics(text: &str) -> ParsedMetrics {
    let mut out = ParsedMetrics::default();

    let mut prompt_tokens_total: Option<f64> = None;
    let mut prompt_seconds_total: Option<f64> = None;
    let mut pred_tokens_total: Option<f64> = None;
    let mut pred_seconds_total: Option<f64> = None;
    let mut draft_tokens_total: Option<f64> = None;
    let mut accepted_tokens_total: Option<f64> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let mut parts = trimmed.split_whitespace();
        let Some(metric_with_labels) = parts.next() else {
            continue;
        };
        let Some(val_str) = parts.next() else {
            continue;
        };
        let Ok(val) = val_str.parse::<f64>() else {
            continue;
        };
        if !val.is_finite() {
            continue;
        }

        let metric = metric_with_labels
            .split('{')
            .next()
            .unwrap_or(metric_with_labels);

        match metric {
            "llamacpp:prompt_tokens_seconds" if val > 0.0 => out.prompt_tps = Some(val),
            "llamacpp:predicted_tokens_seconds" if val > 0.0 => out.predicted_tps = Some(val),
            "llamacpp:kv_cache_usage_ratio" => {
                out.kv_cache_usage_ratio = Some(val.clamp(0.0, 1.0))
            }
            "llamacpp:tokens_predicted_total" => {
                pred_tokens_total = Some(val);
                out.tokens_predicted_total = Some(val.max(0.0) as u64);
            }
            "llamacpp:tokens_predicted_seconds_total" => pred_seconds_total = Some(val),
            "llamacpp:prompt_tokens_total" => prompt_tokens_total = Some(val),
            "llamacpp:prompt_seconds_total" => prompt_seconds_total = Some(val),
            "llamacpp:n_tokens_max" => out.n_tokens_max = Some(val.max(0.0) as u64),
            "llamacpp:spec_decode_num_draft_tokens_total" => draft_tokens_total = Some(val),
            "llamacpp:spec_decode_num_accepted_tokens_total" => accepted_tokens_total = Some(val),
            _ => {}
        }
    }

    // Fallback to cumulative average tok/s when instant gauge is 0 or absent
    if out.predicted_tps.is_none() {
        if let (Some(toks), Some(secs)) = (pred_tokens_total, pred_seconds_total) {
            if toks > 0.0 && secs > 0.0 {
                out.predicted_tps = Some(toks / secs);
            }
        }
    }

    if out.prompt_tps.is_none() {
        if let (Some(toks), Some(secs)) = (prompt_tokens_total, prompt_seconds_total) {
            if toks > 0.0 && secs > 0.0 {
                out.prompt_tps = Some(toks / secs);
            }
        }
    }

    if let (Some(draft), Some(acc)) = (draft_tokens_total, accepted_tokens_total) {
        if draft > 0.0 {
            out.mtp_acceptance_rate = Some((acc / draft * 100.0).clamp(0.0, 100.0));
        }
    }

    out
}

/// Poll `/metrics`, `/slots`, and best-effort AMD DXGI + PDH VRAM.
/// Called on-demand ONLY while the Dashboard window is open and the server is active.
/// Re-checks `still_active()` before issuing `/slots` and `/metrics` so a stale poll
/// cannot outlive server sleep, restart, or window close.
pub async fn poll_live_telemetry(
    port: u16,
    api_key: Option<&str>,
    still_active: impl Fn() -> bool,
) -> Option<TelemetrySnapshot> {
    let vram = tokio::task::spawn_blocking(dxgi::query_amd_vram)
        .await
        .ok()
        .flatten();

    if !still_active() {
        return None;
    }

    let client = reqwest::Client::builder()
        .no_proxy().redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(1500))
        .build()
        .unwrap_or_default();

    // Request slots immediately while the dashboard is active.
    let slots_url = format!("http://127.0.0.1:{}/slots", port);
    let mut s_req = client.get(&slots_url);
    if let Some(k) = api_key {
        if !k.is_empty() {
            s_req = s_req.bearer_auth(k);
        }
    }

    let mut slots = Vec::new();
    let mut active_slots = 0usize;
    let mut total_slots = 0usize;
    let mut slot_kv_ratio: Option<f64> = None;
    let mut first_slot_n_ctx: Option<f64> = None;

    if let Ok(resp) = s_req.send().await {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<serde_json::Value>().await {
                if let Some(arr) = val.as_array() {
                    total_slots = arr.len();
                    for slot in arr {
                        let processing = slot
                            .get("is_processing")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false)
                            || slot
                                .get("state")
                                .and_then(|v| v.as_i64())
                                .map(|s| s != 0)
                                .unwrap_or(false);
                        if processing {
                            slots.push(slot_details(slot, slots.len()));
                            active_slots += 1;
                        }

                        if let Some(ctx) = slot.get("n_ctx").and_then(|v| v.as_f64()) {
                            if first_slot_n_ctx.is_none() && ctx > 0.0 {
                                first_slot_n_ctx = Some(ctx);
                            }
                            if slot_kv_ratio.is_none() && ctx > 0.0 {
                                let n_decoded = slot
                                    .get("next_token")
                                    .and_then(|v| v.as_array())
                                    .and_then(|a| a.first())
                                    .and_then(|t| t.get("n_decoded"))
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(0.0);

                                let used_tokens = slot
                                    .get("n_past")
                                    .and_then(|v| v.as_f64())
                                    .or_else(|| {
                                        let proc_toks = slot
                                            .get("n_prompt_tokens_processed")
                                            .and_then(|v| v.as_f64())
                                            .unwrap_or(0.0);
                                        let prompt_toks = slot
                                            .get("n_prompt_tokens")
                                            .and_then(|v| v.as_f64())
                                            .unwrap_or(0.0);
                                        let base = proc_toks.max(prompt_toks);
                                        let total = base + n_decoded;
                                        if total > 0.0 {
                                            Some(total)
                                        } else {
                                            None
                                        }
                                    });

                                if let Some(used) = used_tokens {
                                    slot_kv_ratio = Some((used / ctx).clamp(0.0, 1.0));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !still_active() {
        return None;
    }

    // 1. /metrics
    let metrics_url = format!("http://127.0.0.1:{}/metrics", port);
    let mut m_req = client.get(&metrics_url);
    if let Some(k) = api_key {
        if !k.is_empty() {
            m_req = m_req.bearer_auth(k);
        }
    }
    let parsed = match m_req.send().await {
        Ok(resp) if resp.status().is_success() => resp
            .text()
            .await
            .map(|t| parse_prometheus_metrics(&t))
            .unwrap_or_default(),
        _ => ParsedMetrics::default(),
    };

    // Fallback KV ratio using n_tokens_max / n_ctx when slot tokens weren't populated
    let fallback_kv = match (parsed.n_tokens_max, first_slot_n_ctx) {
        (Some(max_toks), Some(ctx)) if ctx > 0.0 => Some((max_toks as f64 / ctx).clamp(0.0, 1.0)),
        _ => None,
    };

    Some(TelemetrySnapshot {
        vram,
        prompt_tps: parsed.prompt_tps,
        predicted_tps: parsed.predicted_tps,
        kv_cache_usage_ratio: parsed
            .kv_cache_usage_ratio
            .or(slot_kv_ratio)
            .or(fallback_kv),
        slots,
        active_slots,
        total_slots,
        tokens_predicted_total: parsed.tokens_predicted_total,
        mtp_acceptance_rate: parsed.mtp_acceptance_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_llamacpp_prometheus_metrics() {
        let sample = r#"
# HELP llamacpp:prompt_tokens_seconds Average prompt throughput in tokens/s.
# TYPE llamacpp:prompt_tokens_seconds gauge
llamacpp:prompt_tokens_seconds 1420.5
llamacpp:predicted_tokens_seconds 117.42
llamacpp:kv_cache_usage_ratio 0.315
llamacpp:tokens_predicted_total 8192
"#;
        let parsed = parse_prometheus_metrics(sample);
        assert_eq!(parsed.prompt_tps, Some(1420.5));
        assert_eq!(parsed.predicted_tps, Some(117.42));
        assert_eq!(parsed.kv_cache_usage_ratio, Some(0.315));
        assert_eq!(parsed.tokens_predicted_total, Some(8192));
    }

    #[test]
    fn computes_throughput_and_mtp_from_counters_when_gauges_are_zero() {
        let sample = r#"
llamacpp:prompt_tokens_total 175
llamacpp:prompt_seconds_total 2.0
llamacpp:tokens_predicted_total 2000
llamacpp:tokens_predicted_seconds_total 20.0
llamacpp:prompt_tokens_seconds 0
llamacpp:predicted_tokens_seconds 0
llamacpp:n_tokens_max 1534
llamacpp:spec_decode_num_draft_tokens_total 1000
llamacpp:spec_decode_num_accepted_tokens_total 620
"#;
        let parsed = parse_prometheus_metrics(sample);
        assert!((parsed.prompt_tps.unwrap() - 87.5).abs() < 1e-6);
        assert!((parsed.predicted_tps.unwrap() - 100.0).abs() < 1e-6);
        assert_eq!(parsed.n_tokens_max, Some(1534));
        assert!((parsed.mtp_acceptance_rate.unwrap() - 62.0).abs() < 1e-6);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Slot {
    id: u64,
    state: String,
    processed: Option<u64>,
    generated: Option<u64>,
    reuse: Option<f64>,
}

fn slot_details(slot: &serde_json::Value, index: usize) -> Slot {
    let count = |key: &str| slot.get(key).and_then(|v| v.as_u64());
    let processed = count("n_prompt_tokens_processed")
        .or_else(|| slot.pointer("/timings/prompt_n")?.as_u64());
    let generated = count("n_decoded")
        .or_else(|| slot.pointer("/next_token/n_decoded")?.as_u64())
        .or_else(|| slot.pointer("/next_token/0/n_decoded")?.as_u64())
        .or_else(|| slot.pointer("/timings/predicted_n")?.as_u64());
    let cached = count("n_prompt_tokens_cache").or_else(|| count("n_cache_tokens"))
        .or_else(|| slot.pointer("/timings/cache_n")?.as_u64());
    let total = count("n_prompt_tokens").or_else(|| cached?.checked_add(processed?));
    let reuse = cached.zip(total).filter(|(c, t)| *t > 0 && c <= t)
        .map(|(c, t)| c as f64 / t as f64);
    let state = match generated {
        Some(0) => "Prompt",
        Some(_) => "Generating",
        None => "Active",
    };
    Slot { id: count("id").unwrap_or(index as u64), state: state.into(), processed, generated, reuse }
}

#[test]
fn slot_reports_real_counts_only() {
    let row = slot_details(&serde_json::json!({"n_prompt_tokens":100, "n_prompt_tokens_cache":75,
        "n_prompt_tokens_processed":25, "next_token":{"n_decoded":5}}), 0);
    assert_eq!((row.processed,row.generated,row.reuse), (Some(25),Some(5),Some(0.75)));
    assert_eq!(slot_details(&serde_json::json!({"n_past":100}),0).reuse,None);
}
