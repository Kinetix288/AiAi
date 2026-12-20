use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use serde::{Deserialize, Serialize};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIAdapter3, IDXGIFactory4,
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE, PDH_FMT_LARGE,
};

const AMD_VENDOR_ID: u32 = 0x1002;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxgiVramInfo {
    pub adapter_name: String,
    pub used_bytes: u64,
    pub budget_bytes: u64,
    pub dedicated_bytes: u64,
}

/// Query system-wide Dedicated GPU Memory usage for a specific adapter LUID via Win32 PDH
/// (`\GPU Adapter Memory(luid_0x{high:08x}_0x{low:08x}_phys_0)\Dedicated Usage`).
/// Matches the exact Dedicated GPU Memory figure shown in Windows Task Manager.
fn query_pdh_dedicated_vram(luid_high: i32, luid_low: u32) -> Option<u64> {
    let counter_path = format!(
        "\\GPU Adapter Memory(luid_0x{:08x}_0x{:08x}_phys_0)\\Dedicated Usage",
        luid_high as u32, luid_low
    );
    let wide: Vec<u16> = OsStr::new(&counter_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut query = 0isize;
        if PdhOpenQueryW(None, 0, &mut query) != 0 {
            return None;
        }

        let mut counter = 0isize;
        let add_status = PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &mut counter);
        if add_status != 0 {
            let _ = PdhCloseQuery(query);
            return None;
        }

        if PdhCollectQueryData(query) != 0 {
            let _ = PdhCloseQuery(query);
            return None;
        }

        let mut value = PDH_FMT_COUNTERVALUE::default();
        let fmt_status =
            PdhGetFormattedCounterValue(counter, PDH_FMT_LARGE, None, &mut value);
        let _ = PdhCloseQuery(query);

        if fmt_status != 0 {
            return None;
        }

        let raw = value.Anonymous.largeValue;
        if raw >= 0 {
            Some(raw as u64)
        } else {
            None
        }
    }
}

/// Best-effort AMD DXGI + PDH VRAM query.
/// Uses DXGI to identify the AMD (`VendorId == 0x1002`) adapter preferring `RX 7900 XT` / `7900`
/// (or largest `DedicatedVideoMemory`, ignoring iGPUs), then reads system-wide Dedicated GPU Memory
/// for that adapter's LUID via PDH (falling back to `IDXGIAdapter3::QueryVideoMemoryInfo`).
pub fn query_amd_vram() -> Option<DxgiVramInfo> {
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().ok()?;

        let mut best: Option<(IDXGIAdapter1, String, u64, i32, u32, bool)> = None;
        let mut index = 0u32;

        loop {
            let adapter = match factory.EnumAdapters1(index) {
                Ok(a) => a,
                Err(_) => break,
            };
            index += 1;

            let desc = match adapter.GetDesc1() {
                Ok(d) => d,
                Err(_) => continue,
            };

            if desc.VendorId != AMD_VENDOR_ID {
                continue;
            }

            let len = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..len]);
            let dedicated = desc.DedicatedVideoMemory as u64;
            let lower = name.to_lowercase();
            let is_preferred = lower.contains("rx 7900 xt") || lower.contains("7900");

            let replace = match &best {
                None => true,
                Some((_, _, best_vram, _, _, best_pref)) => {
                    (is_preferred && !*best_pref)
                        || (is_preferred == *best_pref && dedicated > *best_vram)
                }
            };

            if replace {
                best = Some((
                    adapter,
                    name,
                    dedicated,
                    desc.AdapterLuid.HighPart,
                    desc.AdapterLuid.LowPart,
                    is_preferred,
                ));
            }
        }

        let (adapter1, adapter_name, dedicated_bytes, luid_high, luid_low, _) = best?;

        let mut budget_bytes = dedicated_bytes;
        let mut fallback_usage = 0u64;
        if let Ok(adapter3) = adapter1.cast::<IDXGIAdapter3>() {
            let mut mem_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            if adapter3
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut mem_info)
                .is_ok()
            {
                if mem_info.Budget > 0 {
                    budget_bytes = mem_info.Budget;
                }
                fallback_usage = mem_info.CurrentUsage;
            }
        }

        // System-wide adapter VRAM (includes llama-server.exe ROCm allocation)
        let used_bytes = query_pdh_dedicated_vram(luid_high, luid_low).unwrap_or(fallback_usage);

        Some(DxgiVramInfo {
            adapter_name,
            used_bytes,
            budget_bytes,
            dedicated_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_amd_vram_is_safe_and_reports_adapter() {
        if let Some(info) = query_amd_vram() {
            println!(
                "DXGI+PDH Live VRAM: {} | used={:.2} GB | dedicated={:.2} GB",
                info.adapter_name,
                info.used_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                info.dedicated_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            );
            assert!(info.dedicated_bytes > 0);
        }
    }
}
