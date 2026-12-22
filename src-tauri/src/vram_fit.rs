use crate::gguf::GgufMetadata;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Default VRAM ceiling for AMD Radeon RX 7900 XT (20 GiB in MiB).
pub const DEFAULT_VRAM_CEILING_MB: f64 = 20480.0;

/// Conservative ROCm/HIP compute buffer & runtime overhead margin (1.25 GiB in MiB).
pub const ROCM_OVERHEAD_MB: f64 = 1280.0;

/// Fraction of VRAM ceiling considered comfortable `fit` (85% => 15% headroom).
pub const FIT_THRESHOLD_RATIO: f64 = 0.85;

/// Standard context-size tiers used by "Fit Context to VRAM".
pub const STANDARD_CONTEXT_TIERS: &[u32] = &[
    4096, 8192, 16384, 24576, 32768, 49152, 65536, 98304, 131072,
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VramFitStatus {
    Fit,
    Tight,
    Overflow,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VramEstimate {
    pub weights_mb: f64,
    pub mmproj_mb: f64,
    pub kv_cache_mb: f64,
    pub ram_kv_mb: f64,
    pub overhead_mb: f64,
    pub total_mb: f64,
    pub ceiling_mb: f64,
    pub headroom_mb: f64,
    pub status: VramFitStatus,
    pub context_size: u32,
    pub ngl: u32,
    pub ctk: String,
    pub ctv: String,
    pub recommended_context: Option<u32>,
    pub advice: Option<String>,
    pub source: String,
    pub native_context_length: Option<u32>,
    pub context_warning: Option<String>,
}

impl VramEstimate {
    pub fn place_kv_in_ram(&mut self) {
        self.ram_kv_mb = self.kv_cache_mb;
        self.total_mb -= self.kv_cache_mb;
        self.kv_cache_mb = 0.0;
        self.headroom_mb = self.ceiling_mb - self.total_mb;
        self.status = classify_status(self.total_mb, self.ceiling_mb);
        self.recommended_context = None;
        self.advice = Some("KV uses system RAM. Leave room for Windows, model mapping and prompt caching.".into());
    }
}

/// Conservative multiplier relative to f16 KV cache per tensor (K or V).
pub fn kv_type_factor(quant: &str) -> f64 {
    match quant.trim().to_ascii_lowercase().as_str() {
        "f32" => 2.0,
        "f16" | "fp16" | "bf16" => 1.0,
        "q8_0" => 0.55,
        "q5_0" | "q5_1" => 0.375,
        "q4_0" | "q4_1" => 0.3125,
        _ => 1.0,
    }
}

/// Estimate KV cache memory in MiB for the given context size and K/V quant types.
/// Uses exact per-layer GGUF metadata when available, otherwise falls back to the
/// conservative heuristic (1024 MiB per 16,384 tokens at f16 K + f16 V).
pub fn estimate_kv_cache_mb_with_gguf(
    context_size: u32,
    ctk: &str,
    ctv: &str,
    gguf: Option<&GgufMetadata>,
) -> (f64, bool) {
    if let Some((layers, kv_heads, k_dim, v_dim)) = gguf.and_then(|m| m.kv_head_dims()) {
        let k_bytes = (k_dim as f64) * 2.0 * kv_type_factor(ctk);
        let v_bytes = (v_dim as f64) * 2.0 * kv_type_factor(ctv);
        let total_bytes =
            (context_size as f64) * (layers as f64) * (kv_heads as f64) * (k_bytes + v_bytes);
        return (total_bytes / (1024.0 * 1024.0), true);
    }
    let avg_factor = (kv_type_factor(ctk) + kv_type_factor(ctv)) / 2.0;
    ((context_size as f64 / 16384.0) * 1024.0 * avg_factor, false)
}

pub fn estimate_kv_cache_mb(context_size: u32, ctk: &str, ctv: &str) -> f64 {
    estimate_kv_cache_mb_with_gguf(context_size, ctk, ctv, None).0
}

/// Approximate GPU weight offload fraction from `-ngl` (uses exact GGUF layer count when known).
fn offload_ratio(ngl: u32, block_count: Option<u32>) -> f64 {
    if ngl == 0 {
        return 0.0;
    }
    let total_layers = block_count.filter(|&v| v > 0).unwrap_or(64);
    if ngl >= 99 || ngl >= total_layers {
        1.0
    } else {
        (ngl as f64 / total_layers as f64).clamp(0.0, 1.0)
    }
}

/// Classify total estimated VRAM against the GPU ceiling.
pub fn classify_status(total_mb: f64, ceiling_mb: f64) -> VramFitStatus {
    let safe_ceiling = ceiling_mb.max(1.0);
    if total_mb > safe_ceiling {
        VramFitStatus::Overflow
    } else if total_mb > safe_ceiling * FIT_THRESHOLD_RATIO {
        VramFitStatus::Tight
    } else {
        VramFitStatus::Fit
    }
}

/// Compute the highest standard context tier that achieves `Fit` status.
/// Returns `None` if even the minimum tier (`4096`) cannot fit comfortably.
pub fn fit_context_to_vram_with_gguf(
    model_bytes: u64,
    mmproj_bytes: u64,
    ngl: u32,
    ctk: &str,
    ctv: &str,
    ceiling_mb: f64,
    gguf: Option<&GgufMetadata>,
) -> Option<u32> {
    let safe_ceiling = ceiling_mb.max(1.0);
    let weights_mb =
        (model_bytes as f64 / (1024.0 * 1024.0)) * offload_ratio(ngl, gguf.and_then(|m| m.block_count));
    let mmproj_mb = mmproj_bytes as f64 / (1024.0 * 1024.0);
    let base_mb = weights_mb + mmproj_mb + ROCM_OVERHEAD_MB;
    let native_cap = gguf.and_then(|m| m.context_length).filter(|&c| c >= 4096);

    for &tier in STANDARD_CONTEXT_TIERS.iter().rev() {
        if let Some(cap) = native_cap {
            if tier > cap {
                continue;
            }
        }
        let (kv_mb, _) = estimate_kv_cache_mb_with_gguf(tier, ctk, ctv, gguf);
        let total = base_mb + kv_mb;
        if classify_status(total, safe_ceiling) == VramFitStatus::Fit {
            return Some(tier);
        }
    }
    None
}

pub fn fit_context_to_vram(
    model_bytes: u64,
    mmproj_bytes: u64,
    ngl: u32,
    ctk: &str,
    ctv: &str,
    ceiling_mb: f64,
) -> Option<u32> {
    fit_context_to_vram_with_gguf(model_bytes, mmproj_bytes, ngl, ctk, ctv, ceiling_mb, None)
}

/// Unified VRAM estimate calculation (exact GGUF metadata when provided, heuristic fallback otherwise).
pub fn estimate_vram_with_gguf(
    model_bytes: u64,
    mmproj_bytes: u64,
    context_size: u32,
    ngl: u32,
    ctk: &str,
    ctv: &str,
    ceiling_mb: f64,
    gguf: Option<&GgufMetadata>,
) -> VramEstimate {
    let safe_ceiling = if ceiling_mb.is_finite() && ceiling_mb > 0.0 {
        ceiling_mb
    } else {
        DEFAULT_VRAM_CEILING_MB
    };
    let weights_mb =
        (model_bytes as f64 / (1024.0 * 1024.0)) * offload_ratio(ngl, gguf.and_then(|m| m.block_count));
    let mmproj_mb = mmproj_bytes as f64 / (1024.0 * 1024.0);
    let (kv_cache_mb, is_exact) = estimate_kv_cache_mb_with_gguf(context_size, ctk, ctv, gguf);
    let overhead_mb = ROCM_OVERHEAD_MB;
    let total_mb = weights_mb + mmproj_mb + kv_cache_mb + overhead_mb;
    let headroom_mb = safe_ceiling - total_mb;
    let status = classify_status(total_mb, safe_ceiling);

    let recommended_context = match status {
        VramFitStatus::Fit => None,
        VramFitStatus::Tight | VramFitStatus::Overflow => fit_context_to_vram_with_gguf(
            model_bytes,
            mmproj_bytes,
            ngl,
            ctk,
            ctv,
            safe_ceiling,
            gguf,
        )
        .filter(|&rec| rec < context_size),
    };

    let native_context_length = gguf.and_then(|m| m.context_length).filter(|&c| c > 0);
    let context_warning = native_context_length.and_then(|native| {
        if context_size > native {
            Some(format!(
                "Configured context ({context_size}) exceeds model native context ({native})."
            ))
        } else {
            None
        }
    });

    let advice = match (status, recommended_context) {
        (VramFitStatus::Fit, _) => None,
        (VramFitStatus::Tight, Some(rec)) => {
            Some(format!("Near VRAM ceiling. Reduce context to {} for comfortable headroom.", rec))
        }
        (VramFitStatus::Tight, None) => {
            Some("Near VRAM ceiling. Consider q8_0/q4_0 KV cache or slightly lower -ngl.".into())
        }
        (VramFitStatus::Overflow, Some(rec)) => {
            Some(format!("Likely to OOM. Click Fit Context to snap -c to {}.", rec))
        }
        (VramFitStatus::Overflow, None) => Some(
            "Context reduction alone isn't enough at this offload level. Try reducing -ngl, switching KV cache to q8_0/q4_0, or using a smaller quant."
                .into(),
        ),
    };

    VramEstimate {
        ram_kv_mb: 0.0,
        weights_mb,
        mmproj_mb,
        kv_cache_mb,
        overhead_mb,
        total_mb,
        ceiling_mb: safe_ceiling,
        headroom_mb,
        status,
        context_size,
        ngl,
        ctk: ctk.to_ascii_lowercase(),
        ctv: ctv.to_ascii_lowercase(),
        recommended_context,
        advice,
        source: if is_exact {
            "gguf_exact".into()
        } else {
            "heuristic_fallback".into()
        },
        native_context_length,
        context_warning,
    }
}

pub fn estimate_vram(
    model_bytes: u64,
    mmproj_bytes: u64,
    context_size: u32,
    ngl: u32,
    ctk: &str,
    ctv: &str,
    ceiling_mb: f64,
) -> VramEstimate {
    estimate_vram_with_gguf(
        model_bytes,
        mmproj_bytes,
        context_size,
        ngl,
        ctk,
        ctv,
        ceiling_mb,
        None,
    )
}

/// Extract `-c`, `-ngl`, `-ctk`, `-ctv`, and optional `--mmproj` path from merged CLI args.
pub fn parse_args_for_estimate(args: &[String]) -> (u32, u32, String, String, Option<String>) {
    let mut ctx: u32 = 32768;
    let mut ngl: u32 = 99;
    let mut ctk = "f16".to_string();
    let mut ctv = "f16".to_string();
    let mut mmproj: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let tok = &args[i];
        let (flag, inline_val) = match tok.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (tok.as_str(), None),
        };
        let next_val = || -> Option<&str> {
            if let Some(v) = inline_val {
                Some(v)
            } else {
                args.get(i + 1).map(|s| s.as_str())
            }
        };

        let consumed_next = inline_val.is_none() && i + 1 < args.len();
        match flag {
            "-c" | "--ctx-size" => {
                if let Some(v) = next_val().and_then(|s| s.parse::<u32>().ok()) {
                    ctx = v.max(1);
                    if consumed_next {
                        i += 1;
                    }
                }
            }
            "-ngl" | "--gpu-layers" | "--n-gpu-layers" => {
                if let Some(v) = next_val().and_then(|s| s.parse::<u32>().ok()) {
                    ngl = v;
                    if consumed_next {
                        i += 1;
                    }
                }
            }
            "-ctk" | "--cache-type-k" => {
                if let Some(v) = next_val() {
                    ctk = v.to_ascii_lowercase();
                    if consumed_next {
                        i += 1;
                    }
                }
            }
            "-ctv" | "--cache-type-v" => {
                if let Some(v) = next_val() {
                    ctv = v.to_ascii_lowercase();
                    if consumed_next {
                        i += 1;
                    }
                }
            }
            "--mmproj" => {
                if let Some(v) = next_val() {
                    if !v.trim().is_empty() {
                        mmproj = Some(v.to_string());
                    }
                    if consumed_next {
                        i += 1;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }

    (ctx, ngl, ctk, ctv, mmproj)
}

/// Read mmproj file size safely (0 if missing or unreadable).
pub fn mmproj_file_bytes(path: Option<&str>) -> u64 {
    path.and_then(|p| std::fs::metadata(Path::new(p)).ok())
        .map(|m| m.len())
        .unwrap_or(0)
}

/// Set or replace `-c <value>` in an argument vector (stripping any existing `-c`/`--ctx-size`).
pub fn set_context_arg(args: &mut Vec<String>, new_ctx: u32) {
    let mut cleaned = Vec::with_capacity(args.len() + 2);
    let mut i = 0;
    while i < args.len() {
        let tok = &args[i];
        let name = tok.split_once('=').map(|(k, _)| k).unwrap_or(tok.as_str());
        if name == "-c" || name == "--ctx-size" {
            if !tok.contains('=') && i + 1 < args.len() {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        cleaned.push(tok.clone());
        i += 1;
    }
    cleaned.push("-c".to_string());
    cleaned.push(new_ctx.to_string());
    *args = cleaned;
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn kv_cache_scales_across_f16_q8_q4() {
        let f16 = estimate_kv_cache_mb(32768, "f16", "f16");
        let q8 = estimate_kv_cache_mb(32768, "q8_0", "q8_0");
        let q4 = estimate_kv_cache_mb(32768, "q4_0", "q4_0");
        let mixed = estimate_kv_cache_mb(32768, "f16", "q8_0");

        assert!((f16 - 2048.0).abs() < 0.01);
        assert!(q8 < f16 && q4 < q8);
        assert!(mixed < f16 && mixed > q8);
    }

    #[test]
    fn classifies_fit_tight_and_overflow_thresholds() {
        let ceiling = DEFAULT_VRAM_CEILING_MB; // 20480 MiB
        assert_eq!(classify_status(15000.0, ceiling), VramFitStatus::Fit);
        assert_eq!(classify_status(17408.0, ceiling), VramFitStatus::Fit); // exact 85%
        assert_eq!(classify_status(18500.0, ceiling), VramFitStatus::Tight);
        assert_eq!(classify_status(20480.0, ceiling), VramFitStatus::Tight);
        assert_eq!(classify_status(20481.0, ceiling), VramFitStatus::Overflow);
    }

    #[test]
    fn fit_context_snaps_to_highest_safe_tier_and_reports_unsolvable_overflow() {
        // 14 GiB model + 1.25 GiB overhead = 15.25 GiB; 85% of 20 GiB = 17.0 GiB => 1.75 GiB for KV
        // At f16 (1 GiB / 16K), 24576 (1.5 GiB) fits, 32768 (2.0 GiB) does not.
        let rec_f16 = fit_context_to_vram(14 * GIB, 0, 99, "f16", "f16", DEFAULT_VRAM_CEILING_MB);
        assert_eq!(rec_f16, Some(24576));

        // Same model with q8_0 KV fits a larger context tier
        let rec_q8 = fit_context_to_vram(14 * GIB, 0, 99, "q8_0", "q8_0", DEFAULT_VRAM_CEILING_MB);
        assert!(rec_q8.unwrap() > rec_f16.unwrap());

        // 22 GiB model overflows even at minimum 4096 context with -ngl 99
        let est = estimate_vram(22 * GIB, 0, 32768, 99, "f16", "f16", DEFAULT_VRAM_CEILING_MB);
        assert_eq!(est.status, VramFitStatus::Overflow);
        assert_eq!(est.recommended_context, None);
        assert!(est.advice.unwrap().contains("-ngl"));
    }

    #[test]
    fn parses_and_updates_context_args_including_equals_form() {
        let mut args: Vec<String> = vec![
            "--ctx-size=65536".into(),
            "-ngl".into(),
            "99".into(),
            "-ctk".into(),
            "q8_0".into(),
            "-ctv=q4_0".into(),
            "--mmproj".into(),
            "E:\\AIAI\\models\\mmproj.gguf".into(),
        ];
        let (ctx, ngl, ctk, ctv, mmproj) = parse_args_for_estimate(&args);
        assert_eq!(ctx, 65536);
        assert_eq!(ngl, 99);
        assert_eq!(ctk, "q8_0");
        assert_eq!(ctv, "q4_0");
        assert_eq!(mmproj.as_deref(), Some("E:\\AIAI\\models\\mmproj.gguf"));

        set_context_arg(&mut args, 16384);
        let (new_ctx, _, _, _, _) = parse_args_for_estimate(&args);
        assert_eq!(new_ctx, 16384);
    }

    #[test]
    fn mmproj_increases_vision_and_partial_ngl_scales_weights() {
        let base = estimate_vram(16 * GIB, 0, 16384, 99, "q8_0", "q8_0", DEFAULT_VRAM_CEILING_MB);
        let with_mmproj = estimate_vram(16 * GIB, GIB, 16384, 99, "q8_0", "q8_0", DEFAULT_VRAM_CEILING_MB);
        assert_eq!(base.mmproj_mb, 0.0);
        assert!((with_mmproj.mmproj_mb - 1024.0).abs() < 0.01);
        assert!((with_mmproj.total_mb - (base.total_mb + 1024.0)).abs() < 0.01);

        let half_offload = estimate_vram(16 * GIB, 0, 16384, 32, "q8_0", "q8_0", DEFAULT_VRAM_CEILING_MB);
        assert!(half_offload.weights_mb < base.weights_mb);
        assert!((half_offload.weights_mb - base.weights_mb * 0.5).abs() < 0.01);
        let cpu_only = estimate_vram(16 * GIB, 0, 16384, 0, "q8_0", "q8_0", DEFAULT_VRAM_CEILING_MB);
        assert_eq!(cpu_only.weights_mb, 0.0);
    }

    #[test]
    fn gguf_exact_kv_math_and_native_context_warning() {
        let llama_gqa = GgufMetadata {
            architecture: Some("llama".into()),
            block_count: Some(32),
            head_count: Some(32),
            head_count_kv: Some(8),
            embedding_length: Some(4096),
            context_length: Some(32768),
            key_length: None,
            value_length: None,
        };
        // Exact f16 KV for 32 layers * 8 kv_heads * 128 dim * 2 tensors * 2 bytes = 131072 B/tok = 128 KiB/tok
        // At 16384 ctx => 2048 MiB
        let est_f16 = estimate_vram_with_gguf(
            8 * GIB,
            0,
            16384,
            99,
            "f16",
            "f16",
            DEFAULT_VRAM_CEILING_MB,
            Some(&llama_gqa),
        );
        assert_eq!(est_f16.source, "gguf_exact");
        assert!((est_f16.kv_cache_mb - 2048.0).abs() < 0.01);
        assert!(est_f16.context_warning.is_none());

        // Quantized q8_0 and q4_0 scale down strictly
        let est_q8 = estimate_vram_with_gguf(
            8 * GIB,
            0,
            16384,
            99,
            "q8_0",
            "q8_0",
            DEFAULT_VRAM_CEILING_MB,
            Some(&llama_gqa),
        );
        let est_q4 = estimate_vram_with_gguf(
            8 * GIB,
            0,
            16384,
            99,
            "q4_0",
            "q4_0",
            DEFAULT_VRAM_CEILING_MB,
            Some(&llama_gqa),
        );
        assert!(est_q8.kv_cache_mb < est_f16.kv_cache_mb);
        assert!(est_q4.kv_cache_mb < est_q8.kv_cache_mb);

        // Exceeding native context_length triggers context_warning
        let over_ctx = estimate_vram_with_gguf(
            8 * GIB,
            0,
            65536,
            99,
            "q8_0",
            "q8_0",
            DEFAULT_VRAM_CEILING_MB,
            Some(&llama_gqa),
        );
        assert_eq!(over_ctx.native_context_length, Some(32768));
        assert!(over_ctx.context_warning.unwrap().contains("32768"));

        // Missing keys fall back cleanly to heuristic_fallback
        let empty = GgufMetadata::default();
        let fallback = estimate_vram_with_gguf(
            8 * GIB,
            0,
            16384,
            99,
            "f16",
            "f16",
            DEFAULT_VRAM_CEILING_MB,
            Some(&empty),
        );
        assert_eq!(fallback.source, "heuristic_fallback");
    }

    #[test]
    fn non_standard_arch_and_large_64k_128k_contexts_are_finite_and_safe() {
        // Non-standard architecture (e.g. mamba without attention heads) -> graceful heuristic fallback, no NaN
        let mamba = GgufMetadata {
            architecture: Some("mamba".into()),
            block_count: Some(48),
            head_count: None,
            head_count_kv: None,
            embedding_length: Some(2560),
            context_length: Some(65536),
            key_length: None,
            value_length: None,
        };
        let est_mamba = estimate_vram_with_gguf(
            4 * GIB,
            0,
            65536,
            99,
            "q8_0",
            "q8_0",
            DEFAULT_VRAM_CEILING_MB,
            Some(&mamba),
        );
        assert_eq!(est_mamba.source, "heuristic_fallback");
        assert!(est_mamba.total_mb.is_finite() && est_mamba.kv_cache_mb.is_finite());

        // Large 64k and 128k contexts scale linearly and stay finite
        let llama = GgufMetadata {
            architecture: Some("llama".into()),
            block_count: Some(32),
            head_count: Some(32),
            head_count_kv: Some(8),
            embedding_length: Some(4096),
            context_length: Some(131072),
            key_length: None,
            value_length: None,
        };
        let est_64k = estimate_vram_with_gguf(
            8 * GIB,
            0,
            65536,
            99,
            "q8_0",
            "q8_0",
            DEFAULT_VRAM_CEILING_MB,
            Some(&llama),
        );
        let est_128k = estimate_vram_with_gguf(
            8 * GIB,
            0,
            131072,
            99,
            "q8_0",
            "q8_0",
            DEFAULT_VRAM_CEILING_MB,
            Some(&llama),
        );
        assert!(est_64k.total_mb.is_finite() && est_128k.total_mb.is_finite());
        assert!((est_128k.kv_cache_mb - est_64k.kv_cache_mb * 2.0).abs() < 0.01);
    }
}
