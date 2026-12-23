//! Linux host [`LinuxPlatformProbe`] implementation (#6897):
//! - Cached DRM card topology with direct dynamic sysfs reads (#7445)
//! - Fast-path DRM fdinfo scanning filtered by `/dev/dri/` symlink prefix +
//!   char device major `226`, with per-PID fd caching across 1 Hz ticks (#7445)
//! - AMD sysfs `gpu_metrics` / `gpu_busy_percent` (with D3cold `runtime_status` guard)
//! - NVIDIA `dlopen("libnvidia-ml.so.1")` NVENC/NVDEC/VRAM/RunningProcesses
//! - Intel PMU availability probe with silent fallback to `fdinfo`.

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Instant;

use crate::backend::GpuTelemetryBackend;
use crate::fdinfo::{FdinfoProcessSnapshot, ProcFdinfoScanner};
use crate::linux_model::{LinuxNvmlSample, LinuxPlatformProbe, LinuxTelemetryBackend};
use crate::{
    AmdGpuMetrics, CachedDrmCard, DrmCardInfo, GpuDevice, RenderAdapter, RenderHint, Utilization,
};

const S_IFMT: u32 = 0o170_000;
const S_IFCHR: u32 = 0o020_000;
const DRM_CHAR_MAJOR: u64 = 226;
/// Re-scan `/sys/class/drm` every 30 ticks to detect GPU hotplug while keeping
/// steady-state 1 Hz ticks to direct sysfs reads.
const DRM_TOPOLOGY_RESCAN_TICKS: u64 = 30;

fn linux_major(rdev: u64) -> u64 {
    ((rdev >> 8) & 0xfff) | ((rdev >> 32) & !0xfff)
}

fn is_drm_char_fd(fd_path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(fd_path) else {
        return false;
    };
    (meta.mode() & S_IFMT) == S_IFCHR && linux_major(meta.rdev()) == DRM_CHAR_MAJOR
}

fn read_proc_comm(proc_pid_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(proc_pid_dir.join("comm")).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn self_uid() -> Option<u32> {
    std::fs::metadata("/proc/self").ok().map(|m| m.uid())
}

/// Probe once on startup whether unprivileged Intel PMU (`i915` / `xe`) could
/// be opened (`perf_event_paranoid < 2` and PMU sysfs device exists).
fn probe_intel_pmu_available() -> bool {
    let paranoid = std::fs::read_to_string("/proc/sys/kernel/perf_event_paranoid")
        .ok()
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(2);
    if paranoid >= 2 {
        return false;
    }
    Path::new("/sys/bus/event_source/devices/i915/type").exists()
}

struct RealLinuxProbe {
    started_at: Instant,
    sandboxed: bool,
    uid: Option<u32>,
    _intel_pmu_ok: bool,
    pid_names: BTreeMap<u32, Option<String>>,
    drm_cards: Vec<CachedDrmCard>,
    drm_ticks: u64,
    fdinfo_scanner: ProcFdinfoScanner,
}

impl RealLinuxProbe {
    fn new() -> Self {
        let root = Path::new("/");
        Self {
            started_at: Instant::now(),
            sandboxed: crate::nvml::is_pid_namespaced(root),
            uid: self_uid(),
            _intel_pmu_ok: probe_intel_pmu_available(),
            pid_names: BTreeMap::new(),
            drm_cards: Vec::new(),
            drm_ticks: 0,
            fdinfo_scanner: ProcFdinfoScanner::default(),
        }
    }
}

impl LinuxPlatformProbe for RealLinuxProbe {
    fn detect_drm_cards(&mut self) -> Vec<DrmCardInfo> {
        let root = Path::new("/");
        let rescan =
            self.drm_cards.is_empty() || self.drm_ticks.is_multiple_of(DRM_TOPOLOGY_RESCAN_TICKS);
        self.drm_ticks = self.drm_ticks.wrapping_add(1);
        if rescan {
            self.drm_cards = crate::detect_drm_cards_cached(root);
        }
        let mut refreshed = Vec::with_capacity(self.drm_cards.len());
        let mut any_missing = false;
        for card in &mut self.drm_cards {
            if let Some(info) = card.refresh() {
                refreshed.push(info);
            } else {
                any_missing = true;
            }
        }
        if any_missing {
            self.drm_cards = crate::detect_drm_cards_cached(root);
            refreshed = self
                .drm_cards
                .iter_mut()
                .filter_map(CachedDrmCard::refresh)
                .collect();
        }
        refreshed
    }

    fn extra_nvidia_devices(&mut self) -> Vec<GpuDevice> {
        crate::nvidia_smi_devices()
    }

    fn resolve_adapter(&self, hint: RenderHint<'_>) -> RenderAdapter {
        crate::render_adapter_with_renderer(Path::new("/"), hint.render_node, hint.renderer_name)
    }

    fn amdgpu_metrics(&mut self, pci: &str) -> Option<AmdGpuMetrics> {
        crate::read_amdgpu_metrics(Path::new("/"), pci)
    }

    fn amdgpu_busy(&mut self, pci: &str) -> Utilization {
        crate::amdgpu_busy_percent(Path::new("/"), pci)
    }

    fn nvml_sample(
        &mut self,
        pci: &str,
        self_pid: u32,
        skip_host_pids: bool,
    ) -> Option<LinuxNvmlSample> {
        let nvml = super::nvml()?;
        let adapter = RenderAdapter::Pci(pci.to_owned());
        let whole = match nvml.utilization(&adapter) {
            Utilization::Percent(p) => Some(p),
            Utilization::Unavailable => None,
        };
        let encoder = nvml.encoder_utilization(&adapter);
        let decoder = nvml.decoder_utilization(&adapter);
        let memory = nvml.memory_info(&adapter);
        if whole.is_none() && encoder.is_none() && decoder.is_none() && memory.is_none() {
            return None;
        }
        let (obs_percent, running_processes) = if skip_host_pids {
            (None, Vec::new())
        } else {
            let obs = nvml
                .process_utilization(&adapter, self_pid)
                .and_then(|v| u8::try_from(v).ok());
            let procs = nvml.running_processes(&adapter).unwrap_or_default();
            (obs, procs)
        };
        Some(LinuxNvmlSample {
            whole,
            encoder,
            decoder,
            memory,
            obs_percent,
            running_processes,
        })
    }

    fn intel_pmu_utilization(&mut self, _pci: &str) -> Option<Utilization> {
        // Default kernels ship with `perf_event_paranoid >= 2`; fall back
        // silently to same-UID / self DRM fdinfo without requiring CAP_PERFMON.
        None
    }

    fn read_fdinfo_processes(&mut self) -> (u64, Vec<FdinfoProcessSnapshot>, bool) {
        let ts_ns = self.started_at.elapsed().as_nanos() as u64;
        let self_pid = std::process::id();
        let scan_external = !self.sandboxed && self.uid.is_some();
        let my_uid = self.uid;
        let (out, scanned_external) = self.fdinfo_scanner.scan(
            Path::new("/proc"),
            self_pid,
            scan_external,
            |proc_dir| {
                my_uid.is_some_and(|u| std::fs::metadata(proc_dir).map(|m| m.uid()).ok() == Some(u))
            },
            is_drm_char_fd,
        );
        (ts_ns, out, scanned_external)
    }

    fn is_pid_namespaced(&self) -> bool {
        self.sandboxed
    }

    fn self_pid(&self) -> u32 {
        std::process::id()
    }

    fn process_name(&mut self, pid: u32) -> Option<String> {
        if self.pid_names.len() > 256 {
            self.pid_names.clear();
        }
        self.pid_names
            .entry(pid)
            .or_insert_with(|| read_proc_comm(&Path::new("/proc").join(pid.to_string())))
            .clone()
    }
}

/// Host Linux [`GpuTelemetryBackend`] (#6897).
pub(super) fn telemetry_backend() -> Box<dyn GpuTelemetryBackend> {
    Box::new(LinuxTelemetryBackend::new(RealLinuxProbe::new()))
}
