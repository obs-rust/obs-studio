//! Linux host [`LinuxPlatformProbe`] implementation (#6897):
//! - Fast-path DRM fdinfo scanning filtered by char device major `226`
//!   (`/proc/self/fd` always, plus same-UID `/proc/<pid>/fd` outside PID sandboxes)
//! - AMD sysfs `gpu_metrics` / `gpu_busy_percent` (with D3cold `runtime_status` guard)
//! - NVIDIA `dlopen("libnvidia-ml.so.1")` NVENC/NVDEC/VRAM/RunningProcesses
//! - Intel PMU availability probe with silent fallback to `fdinfo`.

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Instant;

use crate::backend::GpuTelemetryBackend;
use crate::fdinfo::{FdinfoClient, FdinfoProcessSnapshot, parse_fdinfo};
use crate::linux_model::{LinuxNvmlSample, LinuxPlatformProbe, LinuxTelemetryBackend};
use crate::{AmdGpuMetrics, DrmCardInfo, GpuDevice, RenderAdapter, RenderHint, Utilization};

const S_IFMT: u32 = 0o170_000;
const S_IFCHR: u32 = 0o020_000;
const DRM_CHAR_MAJOR: u64 = 226;

fn linux_major(rdev: u64) -> u64 {
    ((rdev >> 8) & 0xfff) | ((rdev >> 32) & !0xfff)
}

fn is_drm_char_fd(fd_path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(fd_path) else {
        return false;
    };
    (meta.mode() & S_IFMT) == S_IFCHR && linux_major(meta.rdev()) == DRM_CHAR_MAJOR
}

/// Fast-path scan of `/proc/<pid>/fd` -> `/proc/<pid>/fdinfo/<fd>`, opening
/// fdinfo files ONLY for file descriptors whose target is char major 226 (DRM).
fn read_pid_drm_fdinfo(proc_pid_dir: &Path) -> Vec<FdinfoClient> {
    let fd_dir = proc_pid_dir.join("fd");
    let fdinfo_dir = proc_pid_dir.join("fdinfo");
    let Ok(entries) = std::fs::read_dir(&fd_dir) else {
        return Vec::new();
    };
    let mut clients = Vec::new();
    for entry in entries.flatten() {
        let fd_path = entry.path();
        if !is_drm_char_fd(&fd_path) {
            continue;
        }
        let fd_name = entry.file_name();
        if let Ok(text) = std::fs::read_to_string(fdinfo_dir.join(fd_name))
            && let Some(client) = parse_fdinfo(&text)
        {
            clients.push(client);
        }
    }
    clients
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
    nvidia_devices: Option<Vec<GpuDevice>>,
    pid_names: BTreeMap<u32, Option<String>>,
}

impl RealLinuxProbe {
    fn new() -> Self {
        let root = Path::new("/");
        Self {
            started_at: Instant::now(),
            sandboxed: crate::nvml::is_pid_namespaced(root),
            uid: self_uid(),
            _intel_pmu_ok: probe_intel_pmu_available(),
            nvidia_devices: None,
            pid_names: BTreeMap::new(),
        }
    }
}

impl LinuxPlatformProbe for RealLinuxProbe {
    fn detect_drm_cards(&mut self) -> Vec<DrmCardInfo> {
        crate::detect_drm_cards(Path::new("/"))
    }

    fn extra_nvidia_devices(&mut self) -> Vec<GpuDevice> {
        self.nvidia_devices
            .get_or_insert_with(crate::query_nvidia_smi)
            .clone()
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
        let mut out = Vec::new();

        // Always scan `/proc/self/fd` first (works inside strict Flatpak/Snap).
        let self_dir = Path::new("/proc/self");
        let self_clients = read_pid_drm_fdinfo(self_dir);
        if !self_clients.is_empty() {
            out.push(FdinfoProcessSnapshot {
                pid: self_pid,
                name: read_proc_comm(self_dir).unwrap_or_else(|| "obs".to_owned()),
                clients: self_clients,
            });
        }

        // Outside PID sandboxes, scan same-UID `/proc/<pid>/fd` for top consumers.
        let mut scanned_external = false;
        if !self.sandboxed
            && let Some(my_uid) = self.uid
            && let Ok(entries) = std::fs::read_dir("/proc")
        {
            scanned_external = true;
            for entry in entries.flatten() {
                let name_os = entry.file_name();
                let Some(name_str) = name_os.to_str() else {
                    continue;
                };
                let Ok(pid) = name_str.parse::<u32>() else {
                    continue;
                };
                if pid == self_pid {
                    continue;
                }
                let proc_dir = entry.path();
                if std::fs::metadata(&proc_dir).map(|m| m.uid()).ok() != Some(my_uid) {
                    continue;
                }
                let clients = read_pid_drm_fdinfo(&proc_dir);
                if !clients.is_empty() {
                    let proc_name =
                        read_proc_comm(&proc_dir).unwrap_or_else(|| format!("PID {pid}"));
                    out.push(FdinfoProcessSnapshot {
                        pid,
                        name: proc_name,
                        clients,
                    });
                }
            }
        }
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
