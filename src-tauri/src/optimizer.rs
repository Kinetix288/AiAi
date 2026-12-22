use crate::{config::ModelConfig, gguf::GgufMetadata, server::ServerManager, vram_fit::*};
use serde::Serialize;
use std::sync::Arc;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

pub fn available() -> Option<u64> {
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.ullAvailPhys >> 20)
}

#[derive(Serialize)]
pub struct Options {
    gpu: String,
    architecture: Option<String>,
    layers: u32,
    free: u64,
    ceiling: f64,
    speed: Option<Plan>,
    long: Option<Plan>,
}
#[derive(Serialize, Clone)]
struct Plan {
    estimate: VramEstimate,
    host: f64,
    ram: bool,
}

fn choose(
    meta: &GgufMetadata,
    bytes: u64,
    projector: u64,
    ceiling: f64,
    free: u64,
    cache: u32,
) -> Result<Options, String> {
    let layers = meta
        .block_count
        .filter(|v| *v > 0)
        .ok_or("GGUF layer count unavailable. Set layers manually.")?;
    let mut plans = vec![];
    for &ctx in STANDARD_CONTEXT_TIERS {
        if ctx > meta.context_length.filter(|n| *n > 0).unwrap_or(32768) {
            continue;
        }
        for ram in [false, true] {
            for n in (0..=layers.min(99)).rev() {
                let mut estimate = estimate_vram_with_gguf(
                    bytes,
                    projector,
                    ctx,
                    n,
                    "q8_0",
                    "f16",
                    ceiling,
                    Some(meta),
                );
                if ram {
                    estimate.place_kv_in_ram()
                }
                if estimate.total_mb > ceiling * FIT_THRESHOLD_RATIO {
                    continue;
                }
                let host = (bytes as f64 / 1048576. - estimate.weights_mb).max(0.)
                    + estimate.ram_kv_mb
                    + cache as f64;
                if host + 3072. <= free as f64 {
                    plans.push(Plan {
                        estimate,
                        host,
                        ram,
                    });
                }
                break;
            }
        }
    }
    let speed = plans
        .iter()
        .filter(|p| p.estimate.context_size <= 32768)
        .max_by_key(|p| (!p.ram, p.estimate.ngl, p.estimate.context_size))
        .cloned();
    let long = plans
        .into_iter()
        .max_by_key(|p| (p.estimate.context_size, p.estimate.ngl, !p.ram));
    Ok(Options {
        gpu: String::new(),
        architecture: meta.architecture.clone(),
        layers,
        free,
        ceiling,
        speed,
        long,
    })
}

#[tauri::command]
pub fn optimize(
    app: tauri::AppHandle,
    mgr: tauri::State<'_, Arc<ServerManager>>,
    model_id: String,
    profile: ModelConfig,
    preset: String,
) -> Result<Options, String> {
    let m = mgr
        .snapshot(&app)
        .models
        .into_iter()
        .find(|m| m.id == model_id)
        .ok_or("Refresh your model library.")?;
    if m.total_bytes == 0 || m.shard_count < m.expected_shards {
        return Err("Missing model or incomplete GGUF shards.".into());
    }
    let meta = crate::gguf::parse_gguf_file(&mgr.paths.resolve_path(&profile.model_path))
        .map_err(|_| "Cannot read GGUF metadata.")?;
    let args: Vec<_> = crate::server::assemble_server_args(
        &mgr.config_clone(),
        &profile,
        &preset,
        false,
        &mgr.paths,
    )
    .into_iter()
    .map(|s| s.to_string_lossy().into_owned())
    .collect();
    let proj = parse_args_for_estimate(&args).4;
    let v = crate::dxgi::query_amd_vram().ok_or("Cannot measure AMD VRAM.")?;
    let cap = v.dedicated_bytes.max(1);
    let mut result = choose(
        &meta,
        m.total_bytes,
        mmproj_file_bytes(proj.as_deref()),
        cap as f64 / 1048576.,
        available().ok_or("RAM measurement unavailable.")?,
        profile.memory.map_or(0, |p| p.ram_mib),
    )?;
    result.gpu = v.adapter_name;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_weights() {
        let meta = GgufMetadata {
            block_count: Some(40),
            context_length: Some(16384),
            ..Default::default()
        };
        let result = choose(&meta, 25 << 30, 0, 20480., 32768, 0).unwrap();
        let p = result.speed.unwrap();
        assert!(p.estimate.ngl > 0 && p.estimate.ngl < 40 && p.estimate.total_mb <= 17408.);
        assert_eq!(result.long.unwrap().estimate.context_size, 16384);
        assert!(choose(&meta, 25 << 30, 0, 20480., 4096, 0)
            .unwrap()
            .long
            .is_none());
    }
}
