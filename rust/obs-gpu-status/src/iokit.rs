//! macOS GPU utilization from IOKit (obs-rust/obs-studio#1026).
//! Platform-neutral parsing; the reader that copies the dictionary lives in
//! `platform/macos.rs`.
//!
//! Each `IOAccelerator` service (one per GPU) has a `PerformanceStatistics`
//! dictionary. Its `Device Utilization %` is the whole GPU; `Renderer
//! Utilization %` and `Tiler Utilization %` are parts of it. The keys are
//! not documented. They exist on Apple Silicon (M1 Max, macOS 26.7.1,
//! `AGXAcceleratorG13X`).

use std::collections::BTreeMap;

use crate::backend::{
    AdapterId, EngineCapabilities, EngineUtilization, GpuCapabilities, GpuPipelineRoles, GpuRole,
    GpuSnapshot, GpuTelemetryBackend, ProcessGpuUsage, TelemetryFrame, TelemetryScope, VramMetrics,
};
use crate::{GpuDevice, RenderAdapter, RenderHint, Utilization, Vendor};

const MAX_TOP_PROCESSES: usize = 8;

/// The `PerformanceStatistics` key for the whole GPU.
pub const DEVICE_UTILIZATION: &str = "Device Utilization %";
pub const RENDERER_UTILIZATION: &str = "Renderer Utilization %";
pub const TILER_UTILIZATION: &str = "Tiler Utilization %";

fn stat_percent(stats: &[(String, i64)], key: &str) -> Option<u8> {
    stats
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|&(_, value)| u8::try_from(value).ok())
        .filter(|&p| p <= 100)
}

fn stat_u64(stats: &[(String, i64)], key: &str) -> Option<u64> {
    stats
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|&(_, value)| u64::try_from(value).ok())
}

/// The whole-GPU utilization in `stats`, the dictionary's number entries as
/// `(key, value)`. `Unavailable` when the key is missing or its value is
/// not 0 to 100.
pub fn device_utilization(stats: &[(String, i64)]) -> Utilization {
    stat_percent(stats, DEVICE_UTILIZATION).map_or(Utilization::Unavailable, Utilization::Percent)
}

/// Parsed fields from an `IOAccelerator`'s `PerformanceStatistics` dictionary (#6899).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IokitPerfStats {
    pub whole: Utilization,
    pub engines: EngineUtilization,
    pub uma_in_use_bytes: Option<u64>,
    pub uma_alloc_bytes: Option<u64>,
    pub vram_used_bytes: Option<u64>,
    pub vram_free_bytes: Option<u64>,
}

/// Metadata + statistics for one macOS `IOAccelerator` service (#6899).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IokitAcceleratorInfo {
    pub registry_id: u64,
    pub name: String,
    pub io_class: String,
    pub vendor_id: Option<u32>,
    pub has_unified_memory: bool,
    pub is_low_power: bool,
    pub stats: Vec<(String, i64)>,
    pub metal_current_allocated_bytes: Option<u64>,
    pub metal_recommended_max_working_set_bytes: Option<u64>,
}

/// One child `IOUserClient` entry under an `IOAccelerator` (#6899).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IokitAppUsageEntry {
    pub entry_id: u64,
    pub creator: String,
    pub accumulated_gpu_time_ns: u64,
}

pub fn parse_performance_statistics(stats: &[(String, i64)]) -> IokitPerfStats {
    let whole = device_utilization(stats);
    let engines = EngineUtilization {
        render_3d: stat_percent(stats, RENDERER_UTILIZATION),
        tiler: stat_percent(stats, TILER_UTILIZATION),
        ..Default::default()
    };
    IokitPerfStats {
        whole,
        engines,
        uma_in_use_bytes: stat_u64(stats, "In use system memory"),
        uma_alloc_bytes: stat_u64(stats, "Alloc system memory"),
        vram_used_bytes: stat_u64(stats, "vramUsedBytes"),
        vram_free_bytes: stat_u64(stats, "vramFreeBytes"),
    }
}

/// Parse `IOUserClientCreator` (`"pid <PID>, <ProcessName>"`) into `(pid, name)`.
pub fn parse_user_client_creator(creator: &str) -> Option<(u32, String)> {
    let rest = creator.trim().strip_prefix("pid ")?;
    let (pid_str, name) = rest.split_once(',')?;
    let pid = pid_str.trim().parse::<u32>().ok()?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some((pid, name.to_owned()))
}

/// Compute `(obs_percent, top_processes)` from two `IOUserClient` `AppUsage`
/// snapshots taken `elapsed_ns` apart, tracked per `IORegistryEntryID` so
/// closed clients and counter resets never underflow.
pub fn aggregate_app_usage_delta(
    before: &[IokitAppUsageEntry],
    after: &[IokitAppUsageEntry],
    elapsed_ns: u64,
    self_pid: u32,
    max_top_processes: usize,
) -> (Option<u8>, Vec<ProcessGpuUsage>) {
    if elapsed_ns == 0 {
        return (None, Vec::new());
    }
    let prev_by_entry: BTreeMap<u64, u64> = before
        .iter()
        .map(|e| (e.entry_id, e.accumulated_gpu_time_ns))
        .collect();

    let mut per_pid: BTreeMap<u32, (String, u64)> = BTreeMap::new();
    for entry in after {
        let Some(&prev_ns) = prev_by_entry.get(&entry.entry_id) else {
            continue;
        };
        let Some((pid, name)) = parse_user_client_creator(&entry.creator) else {
            continue;
        };
        let delta = entry.accumulated_gpu_time_ns.saturating_sub(prev_ns);
        per_pid
            .entry(pid)
            .and_modify(|(_, sum)| *sum = sum.saturating_add(delta))
            .or_insert((name, delta));
    }

    let mut obs_percent = None;
    let mut top: Vec<ProcessGpuUsage> = per_pid
        .into_iter()
        .map(|(pid, (name, delta_ns))| {
            let pct = ((u128::from(delta_ns) * 100 + u128::from(elapsed_ns) / 2)
                / u128::from(elapsed_ns))
            .min(100) as u8;
            let is_self = pid == self_pid;
            if is_self {
                obs_percent = Some(pct);
            }
            ProcessGpuUsage {
                pid,
                name,
                percent: Some(pct),
                vram_bytes: None,
                is_self,
            }
        })
        .collect();

    top.sort_by(|a, b| {
        b.percent
            .unwrap_or(0)
            .cmp(&a.percent.unwrap_or(0))
            .then_with(|| b.is_self.cmp(&a.is_self))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    top.truncate(max_top_processes);
    (obs_percent, top)
}

fn infer_macos_vendor(info: &IokitAcceleratorInfo) -> Vendor {
    if let Some(vid) = info.vendor_id
        && let Some(v) = Vendor::from_pci_id(&format!("{vid:04x}"))
    {
        return v;
    }
    let lower = format!("{} {}", info.name, info.io_class).to_ascii_lowercase();
    if lower.contains("apple") || lower.contains("agx") {
        Vendor::Apple
    } else if lower.contains("amd") || lower.contains("radeon") {
        Vendor::Amd
    } else if lower.contains("intel") {
        Vendor::Intel
    } else if lower.contains("nvidia") {
        Vendor::Nvidia
    } else {
        Vendor::Apple
    }
}

pub fn classify_macos_gpu_role(info: &IokitAcceleratorInfo) -> GpuRole {
    if info.has_unified_memory
        || info.is_low_power
        || info.io_class.starts_with("AGXAccelerator")
        || infer_macos_vendor(info) == Vendor::Apple
    {
        GpuRole::Integrated
    } else {
        GpuRole::Discrete
    }
}

pub fn vram_metrics_from_iokit(
    info: &IokitAcceleratorInfo,
    perf: &IokitPerfStats,
) -> Option<VramMetrics> {
    let (used_bytes, total_bytes) = if let Some(used) = perf.vram_used_bytes {
        let total = perf.vram_free_bytes.map(|free| used.saturating_add(free));
        (Some(used), total)
    } else {
        (
            perf.uma_in_use_bytes,
            perf.uma_alloc_bytes
                .or(info.metal_recommended_max_working_set_bytes),
        )
    };
    let obs_used_bytes = info.metal_current_allocated_bytes;
    let obs_budget_bytes = info.metal_recommended_max_working_set_bytes;
    if used_bytes.is_none()
        && total_bytes.is_none()
        && obs_used_bytes.is_none()
        && obs_budget_bytes.is_none()
    {
        return None;
    }
    Some(VramMetrics {
        used_bytes: used_bytes.or(obs_used_bytes),
        total_bytes,
        obs_used_bytes,
        obs_budget_bytes,
    })
}

pub fn devices_from_iokit(accelerators: &[IokitAcceleratorInfo]) -> Vec<GpuDevice> {
    accelerators
        .iter()
        .map(|a| GpuDevice {
            vendor: infer_macos_vendor(a),
            device_id: None,
            name: (!a.name.is_empty()).then(|| a.name.clone()),
            render_node: true,
        })
        .collect()
}

/// Host abstraction used by [`MacosTelemetryBackend`] so macOS multi-GPU,
/// `IOAccelerator`, `AppUsage`, and `ExcludesMediaEngine` logic are tested on every OS.
pub trait MacosPlatformProbe: Send {
    fn enumerate_accelerators(&mut self) -> Vec<IokitAcceleratorInfo>;
    fn default_metal_registry_id(&self) -> Option<u64>;
    /// Returns `Some((timestamp_ns, per_registry_entries))`, or `None` when
    /// `IOUserClient` child enumeration is restricted (e.g. App Sandbox).
    fn read_app_usage(&mut self, registry_id: u64) -> Option<(u64, Vec<IokitAppUsageEntry>)>;
    fn self_pid(&self) -> u32;
}

/// Platform-neutral macOS [`GpuTelemetryBackend`] (#6899).
pub struct MacosTelemetryBackend<P> {
    probe: P,
    last_caps: GpuCapabilities,
    prev_app_usage: BTreeMap<u64, (u64, Vec<IokitAppUsageEntry>)>,
    last_registry_ids: Vec<u64>,
}

impl<P: MacosPlatformProbe> MacosTelemetryBackend<P> {
    pub fn new(probe: P) -> Self {
        Self {
            probe,
            last_caps: GpuCapabilities {
                gpu_pass_timers: true,
                ..Default::default()
            },
            prev_app_usage: BTreeMap::new(),
            last_registry_ids: Vec::new(),
        }
    }
}

impl<P: MacosPlatformProbe> GpuTelemetryBackend for MacosTelemetryBackend<P> {
    fn capabilities(&self) -> GpuCapabilities {
        self.last_caps
    }

    fn enumerate_gpus(&mut self) -> Vec<GpuDevice> {
        let accels = self.probe.enumerate_accelerators();
        self.last_registry_ids = accels.iter().map(|a| a.registry_id).collect();
        devices_from_iokit(&accels)
    }

    fn resolve_active_adapter(&self, _hint: RenderHint<'_>) -> RenderAdapter {
        crate::render_adapter_from_registry(
            self.probe.default_metal_registry_id(),
            &self.last_registry_ids,
        )
    }

    fn sample(&mut self, active: &RenderAdapter) -> TelemetryFrame {
        let accels = self.probe.enumerate_accelerators();
        self.last_registry_ids = accels.iter().map(|a| a.registry_id).collect();
        let self_pid = self.probe.self_pid();

        let mut caps = GpuCapabilities {
            multi_gpu_enumeration: !accels.is_empty(),
            idle_dgpu_detection: accels.len() > 1,
            gpu_pass_timers: true,
            ..Default::default()
        };
        let mut is_apple_silicon = false;
        let mut gpus = Vec::with_capacity(accels.len());

        for (index, info) in accels.iter().enumerate() {
            let vendor = infer_macos_vendor(info);
            if vendor == Vendor::Apple || info.io_class.starts_with("AGXAccelerator") {
                is_apple_silicon = true;
            }
            let id = AdapterId::RegistryId(info.registry_id);
            let is_active = id.matches_render_adapter(active)
                || (accels.len() == 1 && matches!(active, RenderAdapter::Unknown));
            let roles = if is_active {
                GpuPipelineRoles::all_on_one()
            } else {
                GpuPipelineRoles::default()
            };

            let perf = parse_performance_statistics(&info.stats);
            if matches!(perf.whole, Utilization::Percent(_)) {
                caps.whole_gpu_utilization = true;
            }
            caps.engine_breakdown.render_3d |= perf.engines.render_3d.is_some();
            caps.engine_breakdown.tiler |= perf.engines.tiler.is_some();

            let (obs_utilization, top_processes) =
                if let Some((now_ns, entries)) = self.probe.read_app_usage(info.registry_id) {
                    caps.per_process_utilization = true;
                    caps.top_external_processes = true;
                    let result = if let Some((prev_ns, prev_entries)) =
                        self.prev_app_usage.get(&info.registry_id)
                    {
                        let elapsed = now_ns.saturating_sub(*prev_ns);
                        aggregate_app_usage_delta(
                            prev_entries,
                            &entries,
                            elapsed,
                            self_pid,
                            MAX_TOP_PROCESSES,
                        )
                    } else {
                        (None, Vec::new())
                    };
                    self.prev_app_usage
                        .insert(info.registry_id, (now_ns, entries));
                    result
                } else {
                    (None, Vec::new())
                };

            let vram = vram_metrics_from_iokit(info, &perf);
            if let Some(v) = vram {
                caps.vram_usage |= v.used_bytes.is_some() || v.total_bytes.is_some();
                caps.vram_budget |= v.obs_budget_bytes.is_some();
            }

            gpus.push(GpuSnapshot {
                index,
                id,
                name: if info.name.is_empty() {
                    info.io_class.clone()
                } else {
                    info.name.clone()
                },
                vendor,
                role: classify_macos_gpu_role(info),
                roles,
                utilization: perf.whole,
                obs_utilization,
                engines: perf.engines,
                vram,
                top_processes,
                backend_tag: "iokit".to_owned(),
            });
        }

        caps.scope = if is_apple_silicon {
            TelemetryScope::ExcludesMediaEngine
        } else if caps.whole_gpu_utilization {
            TelemetryScope::FullSystem
        } else {
            TelemetryScope::Unavailable
        };
        if !caps.engine_breakdown.any() && !caps.whole_gpu_utilization {
            caps.engine_breakdown = EngineCapabilities::default();
        }
        self.last_caps = caps;
        TelemetryFrame {
            capabilities: caps,
            gpus,
            cross_adapter_transfer: None,
        }
    }
}
