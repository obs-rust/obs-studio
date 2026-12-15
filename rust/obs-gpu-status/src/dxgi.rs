//! Windows GPU detection from DXGI adapter descriptions
//! (obs-rust/obs-studio#942). The mapping is pure so it is tested on every
//! host; `platform::windows` fills [`AdapterDesc`] from `EnumAdapters1`.

use crate::backend::{GpuRole, VramMetrics};
use crate::{GpuDevice, RenderAdapter, Vendor};

/// `DXGI_ADAPTER_FLAG_SOFTWARE`: WARP and other software adapters.
pub const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;

/// PCI vendor ID Microsoft uses for its software and virtual adapters
/// (Microsoft Basic Render Driver, Hyper-V video).
pub const MICROSOFT_VENDOR_ID: u32 = 0x1414;

/// The fields of `DXGI_ADAPTER_DESC1` the light needs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AdapterDesc {
    pub description: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub flags: u32,
    /// `AdapterLuid` as one number: `HighPart` in the upper 32 bits.
    pub luid: u64,
    /// `DedicatedVideoMemory` from `DXGI_ADAPTER_DESC1` in bytes (0 when unknown).
    pub dedicated_video_memory: u64,
    /// `SharedSystemMemory` from `DXGI_ADAPTER_DESC1` in bytes (0 when unknown).
    pub shared_system_memory: u64,
}

/// Process-scoped video memory usage and OS budget from
/// `IDXGIAdapter3::QueryVideoMemoryInfo` (`LOCAL` and `NON_LOCAL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DxgiVideoMemoryInfo {
    pub local_usage: u64,
    pub local_budget: u64,
    pub non_local_usage: u64,
    pub non_local_budget: u64,
}

/// Classify a DXGI hardware adapter as integrated vs. discrete from its
/// dedicated/shared memory split and description (#6896).
pub fn classify_adapter_role(desc: &AdapterDesc) -> GpuRole {
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;
    if desc.dedicated_video_memory == 0 && desc.shared_system_memory == 0 {
        return GpuRole::Unknown;
    }
    // Small dedicated carve-out with larger shared system memory is the
    // classic WDDM iGPU signature (e.g. Intel UHD 128 MiB / AMD APU 512 MiB).
    if desc.dedicated_video_memory <= 512 * MIB
        && desc.shared_system_memory > desc.dedicated_video_memory
    {
        return GpuRole::Integrated;
    }
    // AMD Ryzen APUs often carve out up to 2 GiB of UMA VRAM (e.g. Vega 8).
    let lower = desc.description.to_ascii_lowercase();
    let looks_integrated = lower.contains("uhd graphics")
        || lower.contains("hd graphics")
        || lower.contains("iris")
        || lower.contains("vega 3")
        || lower.contains("vega 6")
        || lower.contains("vega 8")
        || lower.contains("vega 11")
        || lower.contains("680m")
        || lower.contains("780m")
        || lower.contains("890m")
        || lower.contains("radeon(tm) graphics");
    if looks_integrated
        && desc.dedicated_video_memory <= 2 * GIB
        && desc.shared_system_memory >= desc.dedicated_video_memory
    {
        return GpuRole::Integrated;
    }
    if desc.dedicated_video_memory > 512 * MIB {
        GpuRole::Discrete
    } else {
        GpuRole::Unknown
    }
}

/// Map DXGI adapter memory sizes, optional `IDXGIAdapter3::QueryVideoMemoryInfo`
/// budgets, and optional PDH adapter-wide dedicated usage into [`VramMetrics`].
pub fn vram_metrics_from_dxgi(
    desc: &AdapterDesc,
    info: Option<&DxgiVideoMemoryInfo>,
    adapter_dedicated_used: Option<u64>,
) -> Option<VramMetrics> {
    let role = classify_adapter_role(desc);
    let (obs_used_bytes, obs_budget_bytes, used_non_local) = match info {
        Some(m) if m.local_budget > 0 => (Some(m.local_usage), Some(m.local_budget), false),
        Some(m) if m.non_local_budget > 0 => {
            (Some(m.non_local_usage), Some(m.non_local_budget), true)
        }
        Some(m) if m.local_usage > 0 => (Some(m.local_usage), None, false),
        Some(m) if m.non_local_usage > 0 => (Some(m.non_local_usage), None, true),
        _ => (None, None, false),
    };
    let total_bytes = if used_non_local && role == GpuRole::Integrated {
        (desc.shared_system_memory > 0).then_some(desc.shared_system_memory)
    } else if desc.dedicated_video_memory > 0 {
        Some(desc.dedicated_video_memory)
    } else if desc.shared_system_memory > 0 {
        Some(desc.shared_system_memory)
    } else {
        None
    };
    let used_bytes = adapter_dedicated_used.or(obs_used_bytes);
    if used_bytes.is_none()
        && total_bytes.is_none()
        && obs_used_bytes.is_none()
        && obs_budget_bytes.is_none()
    {
        return None;
    }
    Some(VramMetrics {
        used_bytes,
        total_bytes,
        obs_used_bytes,
        obs_budget_bytes,
    })
}

/// Hardware adapters among `adapters` in deterministic DXGI enumeration order.
pub fn hardware_adapters_from_dxgi(adapters: &[AdapterDesc]) -> Vec<&AdapterDesc> {
    adapters.iter().filter(|a| is_hardware(a)).collect()
}

/// The adapter libobs-d3d11 renders on: `EnumAdapters1(index)`, where
/// `index` is `obs_video_info.adapter` (obs-rust/obs-studio#1020).
///
/// An index on a software or Microsoft adapter (WARP, a VM's basic display)
/// or past the list is [`RenderAdapter::Unknown`]. Without an index, one
/// hardware adapter is the answer and two or more are
/// [`RenderAdapter::Ambiguous`].
pub fn render_adapter_from_dxgi(index: Option<u32>, adapters: &[AdapterDesc]) -> RenderAdapter {
    if let Some(index) = index {
        return match adapters.get(index as usize) {
            Some(a) if is_hardware(a) => RenderAdapter::Luid(a.luid),
            _ => RenderAdapter::Unknown,
        };
    }
    let mut luids: Vec<u64> = adapters
        .iter()
        .filter(|a| is_hardware(a))
        .map(|a| a.luid)
        .collect();
    luids.sort_unstable();
    luids.dedup();
    match luids.as_slice() {
        [] => RenderAdapter::Unknown,
        [luid] => RenderAdapter::Luid(*luid),
        _ => RenderAdapter::Ambiguous,
    }
}

/// A GPU, as [`devices_from_dxgi`] counts them: not a software adapter,
/// not one of Microsoft's own, and from a known GPU vendor.
fn is_hardware(a: &AdapterDesc) -> bool {
    a.flags & DXGI_ADAPTER_FLAG_SOFTWARE == 0
        && a.vendor_id != MICROSOFT_VENDOR_ID
        && vendor(a).is_some()
}

fn vendor(a: &AdapterDesc) -> Option<Vendor> {
    Vendor::from_pci_id(&format!("{:04x}", a.vendor_id))
}

/// Hardware GPUs among `adapters`: software adapters and Microsoft's own
/// are dropped, unknown vendors too.
pub fn devices_from_dxgi(adapters: &[AdapterDesc]) -> Vec<GpuDevice> {
    adapters
        .iter()
        .filter(|a| is_hardware(a))
        .filter_map(|a| {
            Some(GpuDevice {
                vendor: vendor(a)?,
                device_id: Some(format!("{:04x}", a.device_id)),
                name: Some(a.description.trim_end_matches(['\0', ' ']).to_owned()),
                // DXGI only lists adapters Windows can render on.
                render_node: true,
            })
        })
        .collect()
}
