//! Platform-neutral GPU telemetry trait, runtime capability / feature-detection
//! API, and multi-GPU domain model (obs-rust/obs-studio#6895, #6893, #6878).
//!
//! Zero host conditionals (`#[cfg]`) live here: OS backends live exclusively
//! under [`crate::platform`].

use std::time::{Duration, Instant};

use crate::usage::{Clock, DEMOTE_AFTER, SLOW_SAMPLE};
use crate::{GpuDevice, RenderAdapter, RenderHint, Utilization, Vendor};

/// Discrete GPU utilization threshold at or below which a non-active dGPU
/// triggers [`TelemetryFrame::idle_dgpu_advisory`] when OBS composites on an
/// integrated GPU.
pub const IDLE_DGPU_MAX_PERCENT: u8 = 15;

/// Hardware role of a detected GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuRole {
    Integrated,
    Discrete,
    #[default]
    Unknown,
}

impl GpuRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Integrated => "integrated",
            Self::Discrete => "discrete",
            Self::Unknown => "unknown",
        }
    }
}

/// Which OBS pipeline stages execute on a given GPU (coordinated with #6894
/// cross-GPU split pipelines).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GpuPipelineRoles {
    pub capture: bool,
    pub composite: bool,
    pub encode: bool,
}

impl GpuPipelineRoles {
    pub const fn all_on_one() -> Self {
        Self {
            capture: true,
            composite: true,
            encode: true,
        }
    }

    pub const fn is_obs_active(self) -> bool {
        self.capture || self.composite || self.encode
    }
}

/// Platform-neutral adapter identity carried in [`GpuSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterId {
    Pci(String),
    Luid(u64),
    RegistryId(u64),
    Index(usize),
}

impl AdapterId {
    pub fn matches_render_adapter(&self, adapter: &RenderAdapter) -> bool {
        match (self, adapter) {
            (Self::Pci(a), RenderAdapter::Pci(b)) => a.eq_ignore_ascii_case(b),
            (Self::Luid(a), RenderAdapter::Luid(b)) => a == b,
            (Self::RegistryId(a), RenderAdapter::RegistryId(b)) => a == b,
            _ => false,
        }
    }

    pub fn display_id(&self) -> String {
        match self {
            Self::Pci(pci) => pci.clone(),
            Self::Luid(id) | Self::RegistryId(id) => format!("{id:#x}"),
            Self::Index(idx) => format!("gpu{idx}"),
        }
    }
}

/// Which GPU hardware engine metrics the active backend can report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EngineCapabilities {
    pub render_3d: bool,
    pub compute: bool,
    pub video_encode: bool,
    pub video_decode: bool,
    pub video_unified: bool,
    pub copy: bool,
    pub tiler: bool,
}

impl EngineCapabilities {
    pub const fn any(self) -> bool {
        self.render_3d
            || self.compute
            || self.video_encode
            || self.video_decode
            || self.video_unified
            || self.copy
            || self.tiler
    }
}

/// Per-engine GPU utilization percentages (0..=100) for one GPU snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EngineUtilization {
    pub render_3d: Option<u8>,
    pub compute: Option<u8>,
    pub video_encode: Option<u8>,
    pub video_decode: Option<u8>,
    pub video_unified: Option<u8>,
    pub copy: Option<u8>,
    pub tiler: Option<u8>,
}

/// Scope / visibility caveat reported by the active platform backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TelemetryScope {
    FullSystem,
    SameUidOnly,
    ObsOnlySandboxed,
    ExcludesMediaEngine,
    #[default]
    Unavailable,
}

impl TelemetryScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FullSystem => "full_system",
            Self::SameUidOnly => "same_uid_only",
            Self::ObsOnlySandboxed => "obs_only_sandboxed",
            Self::ExcludesMediaEngine => "excludes_media_engine",
            Self::Unavailable => "unavailable",
        }
    }
}

/// Runtime feature-detection flags reported by [`GpuTelemetryBackend`].
/// Core logic and UI inspect these flags instead of host `#[cfg]` / `#ifdef`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GpuCapabilities {
    pub multi_gpu_enumeration: bool,
    pub whole_gpu_utilization: bool,
    pub per_process_utilization: bool,
    pub top_external_processes: bool,
    pub engine_breakdown: EngineCapabilities,
    pub vram_usage: bool,
    pub vram_budget: bool,
    pub idle_dgpu_detection: bool,
    pub gpu_pass_timers: bool,
    pub cross_adapter_transfer: bool,
    pub scope: TelemetryScope,
}

/// VRAM / unified GPU memory usage and optional OS budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VramMetrics {
    pub used_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub obs_used_bytes: Option<u64>,
    pub obs_budget_bytes: Option<u64>,
}

/// One process's GPU utilization / VRAM share on a GPU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessGpuUsage {
    pub pid: u32,
    pub name: String,
    pub percent: Option<u8>,
    pub vram_bytes: Option<u64>,
    pub is_self: bool,
}

/// Cross-GPU PCIe / DMA-BUF offload statistics (coordinated with #6894).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossAdapterTransferStats {
    pub source_adapter: AdapterId,
    pub dest_adapter: AdapterId,
    pub copy_latency_ns: u64,
    pub throughput_mb_s: u32,
    pub dropped_frames: u64,
    pub transport: String,
}

/// Unified per-GPU telemetry snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuSnapshot {
    pub index: usize,
    pub id: AdapterId,
    pub name: String,
    pub vendor: Vendor,
    pub role: GpuRole,
    pub roles: GpuPipelineRoles,
    pub utilization: Utilization,
    pub obs_utilization: Option<u8>,
    pub engines: EngineUtilization,
    pub vram: Option<VramMetrics>,
    pub top_processes: Vec<ProcessGpuUsage>,
    pub backend_tag: String,
}

/// Adaptive status-bar qualifier chosen by Strategy D (#6878, #6895).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelQualifier {
    Default,
    Integrated,
    Discrete,
    Indexed(usize),
}

/// One complete telemetry tick from [`GpuTelemetryBackend::sample`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TelemetryFrame {
    pub capabilities: GpuCapabilities,
    pub gpus: Vec<GpuSnapshot>,
    pub cross_adapter_transfer: Option<CrossAdapterTransferStats>,
}

impl TelemetryFrame {
    /// The primary GPU OBS composites on (or first active OBS GPU).
    pub fn active_gpu(&self) -> Option<&GpuSnapshot> {
        self.gpus
            .iter()
            .find(|g| g.roles.composite)
            .or_else(|| self.gpus.iter().find(|g| g.roles.is_obs_active()))
    }

    /// Whole-adapter utilization percent of [`Self::active_gpu`], if available.
    pub fn active_percent(&self) -> Option<u8> {
        match self.active_gpu()?.utilization {
            Utilization::Percent(p) => Some(p),
            Utilization::Unavailable => None,
        }
    }

    /// Strategy D adaptive compact status-bar qualifier (#6878, #6895):
    /// - Single GPU or unresolved active GPU -> `Default` (`GPU: %1%`).
    /// - Multi-GPU with unique active role -> `Integrated` (`iGPU: %1%`) or
    ///   `Discrete` (`dGPU: %1%`).
    /// - Multi-GPU with tied or unknown role -> `Indexed(index)` (`GPU%1: %2%`).
    pub fn active_qualifier(&self) -> LabelQualifier {
        if self.gpus.len() <= 1 {
            return LabelQualifier::Default;
        }
        let Some(active) = self.active_gpu() else {
            return LabelQualifier::Default;
        };
        let same_role = self.gpus.iter().filter(|g| g.role == active.role).count();
        match (active.role, same_role) {
            (GpuRole::Integrated, 1) => LabelQualifier::Integrated,
            (GpuRole::Discrete, 1) => LabelQualifier::Discrete,
            _ => LabelQualifier::Indexed(active.index),
        }
    }

    /// True when OBS composites on an integrated GPU while another discrete GPU
    /// is not used by OBS and sits idle (`<= IDLE_DGPU_MAX_PERCENT` or
    /// `Unavailable`).
    pub fn idle_dgpu_advisory(&self) -> bool {
        let Some(active) = self.active_gpu() else {
            return false;
        };
        if active.role != GpuRole::Integrated {
            return false;
        }
        self.gpus.iter().any(|g| {
            g.index != active.index
                && g.role == GpuRole::Discrete
                && !g.roles.is_obs_active()
                && match g.utilization {
                    Utilization::Percent(p) => p <= IDLE_DGPU_MAX_PERCENT,
                    Utilization::Unavailable => true,
                }
        })
    }
}

/// Single unifying trait implemented once per host OS in `src/platform/`.
pub trait GpuTelemetryBackend: Send {
    fn capabilities(&self) -> GpuCapabilities;
    fn enumerate_gpus(&mut self) -> Vec<GpuDevice>;
    fn resolve_active_adapter(&self, hint: RenderHint<'_>) -> RenderAdapter;
    fn sample(&mut self, active: &RenderAdapter) -> TelemetryFrame;
}

/// Wraps a [`GpuTelemetryBackend`] with slow-sample demotion tracking so
/// demoting an unresponsive backend updates [`GpuCapabilities`] cleanly.
pub struct TelemetryRunner {
    backend: Box<dyn GpuTelemetryBackend>,
    clock: Clock,
    slow: Vec<Duration>,
    demoted: bool,
}

impl TelemetryRunner {
    pub fn new(backend: Box<dyn GpuTelemetryBackend>) -> Self {
        Self::with_clock(backend, Box::new(Instant::now))
    }

    pub fn with_clock(backend: Box<dyn GpuTelemetryBackend>, clock: Clock) -> Self {
        Self {
            backend,
            clock,
            slow: Vec::new(),
            demoted: false,
        }
    }

    pub fn is_demoted(&self) -> bool {
        self.demoted
    }

    pub fn capabilities(&self) -> GpuCapabilities {
        if self.demoted {
            return GpuCapabilities::default();
        }
        self.backend.capabilities()
    }

    pub fn sample(&mut self, active: &RenderAdapter) -> TelemetryFrame {
        if self.demoted {
            return TelemetryFrame::default();
        }
        let start = (self.clock)();
        let frame = self.backend.sample(active);
        let took = (self.clock)().saturating_duration_since(start);
        if took > SLOW_SAMPLE {
            self.slow.push(took);
            if self.slow.len() >= DEMOTE_AFTER as usize {
                self.demoted = true;
            }
        } else {
            self.slow.clear();
        }
        frame
    }
}
