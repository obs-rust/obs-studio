//! Platform-neutral Linux multi-GPU telemetry backend (#6897).
//!
//! Zero `#[cfg]` host conditionals live here; OS/procfs/ioctl probing lives
//! strictly behind [`LinuxPlatformProbe`] in `src/platform/linux.rs`.

use crate::backend::{GpuCapabilities, GpuTelemetryBackend, TelemetryFrame};
use crate::fdinfo::FdinfoProcessSnapshot;
use crate::nvml::{NvmlMemoryInfo, NvmlRunningProcess};
use crate::{AmdGpuMetrics, DrmCardInfo, GpuDevice, RenderAdapter, RenderHint, Utilization};

/// NVML readings for one NVIDIA PCI adapter.
#[derive(Debug, Clone, Default)]
pub struct LinuxNvmlSample {
    pub whole: Option<u8>,
    pub encoder: Option<u8>,
    pub decoder: Option<u8>,
    pub memory: Option<NvmlMemoryInfo>,
    pub obs_percent: Option<u8>,
    pub running_processes: Vec<NvmlRunningProcess>,
}

/// Host abstraction used by [`LinuxTelemetryBackend`] so Linux multi-GPU,
/// AMD runtime-PM, fdinfo, NVML Flatpak, and Intel PMU-fallback logic are
/// unit-tested on every OS.
pub trait LinuxPlatformProbe: Send {
    fn detect_drm_cards(&mut self) -> Vec<DrmCardInfo>;
    fn extra_nvidia_devices(&mut self) -> Vec<GpuDevice>;
    fn resolve_adapter(&self, hint: RenderHint<'_>) -> RenderAdapter;
    fn amdgpu_metrics(&mut self, pci: &str) -> Option<AmdGpuMetrics>;
    fn amdgpu_busy(&mut self, pci: &str) -> Utilization;
    fn nvml_sample(&mut self, pci: &str, self_pid: u32, skip_host_pids: bool)
        -> Option<LinuxNvmlSample>;
    fn intel_pmu_utilization(&mut self, pci: &str) -> Option<Utilization>;
    fn read_fdinfo_processes(&mut self) -> (u64, Vec<FdinfoProcessSnapshot>, bool);
    fn is_pid_namespaced(&self) -> bool;
    fn self_pid(&self) -> u32;
    fn process_name(&mut self, pid: u32) -> Option<String>;
}

/// Platform-neutral Linux [`GpuTelemetryBackend`] (#6897).
pub struct LinuxTelemetryBackend<P> {
    _probe: P,
}

impl<P: LinuxPlatformProbe> LinuxTelemetryBackend<P> {
    pub fn new(probe: P) -> Self {
        Self { _probe: probe }
    }
}

impl<P: LinuxPlatformProbe> GpuTelemetryBackend for LinuxTelemetryBackend<P> {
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
