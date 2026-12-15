//! macOS GPU utilization from IOKit (obs-rust/obs-studio#1026).
//! Platform-neutral parsing; the reader that copies the dictionary lives in
//! `platform/macos.rs`.
//!
//! Each `IOAccelerator` service (one per GPU) has a `PerformanceStatistics`
//! dictionary. Its `Device Utilization %` is the whole GPU; `Renderer
//! Utilization %` and `Tiler Utilization %` are parts of it. The keys are
//! not documented. They exist on Apple Silicon (M1 Max, macOS 26.7.1,
//! `AGXAcceleratorG13X`).

use crate::backend::{
    EngineUtilization, GpuCapabilities, GpuRole, GpuTelemetryBackend, ProcessGpuUsage,
    TelemetryFrame, VramMetrics,
};
use crate::{GpuDevice, RenderAdapter, RenderHint, Utilization};

/// The `PerformanceStatistics` key for the whole GPU.
pub const DEVICE_UTILIZATION: &str = "Device Utilization %";
pub const RENDERER_UTILIZATION: &str = "Renderer Utilization %";
pub const TILER_UTILIZATION: &str = "Tiler Utilization %";

/// The whole-GPU utilization in `stats`, the dictionary's number entries as
/// `(key, value)`. `Unavailable` when the key is missing or its value is
/// not 0 to 100.
pub fn device_utilization(stats: &[(String, i64)]) -> Utilization {
    stats
        .iter()
        .find(|(key, _)| key == DEVICE_UTILIZATION)
        .and_then(|&(_, value)| u8::try_from(value).ok())
        .filter(|&p| p <= 100)
        .map_or(Utilization::Unavailable, Utilization::Percent)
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

pub fn parse_performance_statistics(_stats: &[(String, i64)]) -> IokitPerfStats {
    IokitPerfStats {
        whole: Utilization::Unavailable,
        engines: EngineUtilization::default(),
        uma_in_use_bytes: None,
        uma_alloc_bytes: None,
        vram_used_bytes: None,
        vram_free_bytes: None,
    }
}

pub fn parse_user_client_creator(_creator: &str) -> Option<(u32, String)> {
    None
}

pub fn aggregate_app_usage_delta(
    _before: &[IokitAppUsageEntry],
    _after: &[IokitAppUsageEntry],
    _elapsed_ns: u64,
    _self_pid: u32,
    _max_top_processes: usize,
) -> (Option<u8>, Vec<ProcessGpuUsage>) {
    (None, Vec::new())
}

pub fn classify_macos_gpu_role(_info: &IokitAcceleratorInfo) -> GpuRole {
    GpuRole::Unknown
}

pub fn vram_metrics_from_iokit(_info: &IokitAcceleratorInfo, _perf: &IokitPerfStats) -> Option<VramMetrics> {
    None
}

pub fn devices_from_iokit(_accelerators: &[IokitAcceleratorInfo]) -> Vec<GpuDevice> {
    Vec::new()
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
    _probe: P,
}

impl<P: MacosPlatformProbe> MacosTelemetryBackend<P> {
    pub fn new(probe: P) -> Self {
        Self { _probe: probe }
    }
}

impl<P: MacosPlatformProbe> GpuTelemetryBackend for MacosTelemetryBackend<P> {
    fn capabilities(&self) -> GpuCapabilities {
        GpuCapabilities::default()
    }

    fn enumerate_gpus(&mut self) -> Vec<GpuDevice> {
        Vec::new()
    }

    fn resolve_active_adapter(&self, _hint: RenderHint<'_>) -> RenderAdapter {
        RenderAdapter::Unknown
    }

    fn sample(&mut self, _active: &RenderAdapter) -> TelemetryFrame {
        TelemetryFrame::default()
    }
}
