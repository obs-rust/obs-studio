//! Platform-neutral Linux multi-GPU telemetry backend (#6897).
//!
//! Zero `#[cfg]` host conditionals live here; OS/procfs/ioctl probing lives
//! strictly behind [`LinuxPlatformProbe`] in `src/platform/linux.rs`.

use crate::backend::{
    AdapterId, EngineCapabilities, EngineUtilization, GpuCapabilities, GpuPipelineRoles,
    GpuSnapshot, GpuTelemetryBackend, ProcessGpuUsage, TelemetryFrame, TelemetryScope, VramMetrics,
};
use crate::fdinfo::{FdinfoProcessSnapshot, aggregate_fdinfo_processes};
use crate::nvml::{NvmlMemoryInfo, NvmlRunningProcess};
use crate::{
    AmdGpuMetrics, DrmCardInfo, GpuDevice, RenderAdapter, RenderHint, Utilization, Vendor,
};

const MAX_TOP_PROCESSES: usize = 8;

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
    fn nvml_sample(
        &mut self,
        pci: &str,
        self_pid: u32,
        skip_host_pids: bool,
    ) -> Option<LinuxNvmlSample>;
    fn intel_pmu_utilization(&mut self, pci: &str) -> Option<Utilization>;
    /// Returns `(timestamp_ns, snapshots, scanned_same_uid_external_procs)`.
    fn read_fdinfo_processes(&mut self) -> (u64, Vec<FdinfoProcessSnapshot>, bool);
    fn is_pid_namespaced(&self) -> bool;
    fn self_pid(&self) -> u32;
    fn process_name(&mut self, pid: u32) -> Option<String>;
}

/// Platform-neutral Linux [`GpuTelemetryBackend`] (#6897).
pub struct LinuxTelemetryBackend<P> {
    probe: P,
    last_caps: GpuCapabilities,
    prev_fdinfo: Option<(u64, Vec<FdinfoProcessSnapshot>)>,
}

impl<P: LinuxPlatformProbe> LinuxTelemetryBackend<P> {
    pub fn new(probe: P) -> Self {
        Self {
            probe,
            last_caps: GpuCapabilities {
                gpu_pass_timers: true,
                ..Default::default()
            },
            prev_fdinfo: None,
        }
    }

    fn sample_nvidia_card(
        &mut self,
        pci: &str,
        self_pid: u32,
        sandboxed: bool,
        caps: &mut GpuCapabilities,
    ) -> (
        Utilization,
        Option<u8>,
        EngineUtilization,
        Option<VramMetrics>,
        Vec<ProcessGpuUsage>,
        String,
    ) {
        let Some(nv) = self.probe.nvml_sample(pci, self_pid, sandboxed) else {
            return (
                Utilization::Unavailable,
                None,
                EngineUtilization::default(),
                None,
                Vec::new(),
                String::new(),
            );
        };
        let whole = nv
            .whole
            .map_or(Utilization::Unavailable, Utilization::Percent);
        if nv.whole.is_some() {
            caps.whole_gpu_utilization = true;
        }
        let mut engines = EngineUtilization {
            render_3d: nv.whole,
            video_encode: nv.encoder,
            video_decode: nv.decoder,
            ..Default::default()
        };
        if nv.whole.is_some() {
            caps.engine_breakdown.render_3d = true;
        }
        if nv.encoder.is_some() {
            caps.engine_breakdown.video_encode = true;
        }
        if nv.decoder.is_some() {
            caps.engine_breakdown.video_decode = true;
        }
        let obs_pct = if sandboxed { None } else { nv.obs_percent };
        if obs_pct.is_some() {
            caps.per_process_utilization = true;
        }
        let mut obs_vram = None;
        let mut top_procs = Vec::new();
        if !sandboxed && !nv.running_processes.is_empty() {
            caps.top_external_processes = true;
            let mut candidates: Vec<(u32, Option<u8>, Option<u64>, bool)> =
                Vec::with_capacity(nv.running_processes.len());
            for rp in &nv.running_processes {
                let is_self = rp.pid == self_pid;
                if is_self {
                    obs_vram = rp.used_gpu_memory;
                }
                candidates.push((
                    rp.pid,
                    if is_self { obs_pct } else { None },
                    rp.used_gpu_memory,
                    is_self,
                ));
            }
            candidates.sort_by(|a, b| {
                b.1.unwrap_or(0)
                    .cmp(&a.1.unwrap_or(0))
                    .then_with(|| b.2.unwrap_or(0).cmp(&a.2.unwrap_or(0)))
                    .then_with(|| a.0.cmp(&b.0))
            });
            candidates.truncate(MAX_TOP_PROCESSES);
            top_procs.reserve(candidates.len());
            for (pid, percent, vram_bytes, is_self) in candidates {
                let name = self
                    .probe
                    .process_name(pid)
                    .unwrap_or_else(|| format!("PID {pid}"));
                top_procs.push(ProcessGpuUsage {
                    pid,
                    name,
                    percent,
                    vram_bytes,
                    is_self,
                });
            }
        }
        let vram = nv.memory.map(|m| {
            caps.vram_usage = true;
            VramMetrics {
                used_bytes: Some(m.used_bytes),
                total_bytes: Some(m.total_bytes),
                obs_used_bytes: obs_vram,
                obs_budget_bytes: None,
            }
        });
        let _ = &mut engines;
        (whole, obs_pct, engines, vram, top_procs, "nvml".to_owned())
    }

    #[allow(clippy::too_many_arguments)]
    fn sample_amd_or_intel_card(
        &mut self,
        card: &DrmCardInfo,
        pci: &str,
        before_fd: &[FdinfoProcessSnapshot],
        after_fd: &[FdinfoProcessSnapshot],
        elapsed_ns: u64,
        self_pid: u32,
        scanned_external: bool,
        caps: &mut GpuCapabilities,
    ) -> (
        Utilization,
        Option<u8>,
        EngineUtilization,
        Option<VramMetrics>,
        Vec<ProcessGpuUsage>,
        String,
    ) {
        if card.is_runtime_suspended {
            caps.whole_gpu_utilization = true;
            return (
                Utilization::Percent(0),
                Some(0),
                EngineUtilization::default(),
                None,
                Vec::new(),
                "amdgpu-suspended".to_owned(),
            );
        }

        let fd = aggregate_fdinfo_processes(
            before_fd,
            after_fd,
            pci,
            elapsed_ns,
            self_pid,
            MAX_TOP_PROCESSES,
        );
        if fd.obs_percent.is_some() {
            caps.per_process_utilization = true;
        }
        if scanned_external && !fd.top_processes.is_empty() {
            caps.top_external_processes = true;
        }
        merge_engine_caps(&mut caps.engine_breakdown, fd.engines);

        let mut engines = fd.engines;
        let (whole, backend_tag) = match card.vendor {
            Vendor::Amd => {
                if let Some(m) = self.probe.amdgpu_metrics(pci) {
                    if let Some(g) = m.gfx_activity {
                        engines.render_3d = Some(g);
                        caps.engine_breakdown.render_3d = true;
                    }
                    if let Some(mm) = m.mm_activity {
                        engines.video_unified = Some(mm);
                        caps.engine_breakdown.video_unified = true;
                    }
                    let peak = m.gfx_activity.into_iter().chain(m.mm_activity).max();
                    if let Some(p) = peak {
                        caps.whole_gpu_utilization = true;
                        (Utilization::Percent(p), "amdgpu-metrics".to_owned())
                    } else {
                        let busy = self.probe.amdgpu_busy(pci);
                        if matches!(busy, Utilization::Percent(_)) {
                            caps.whole_gpu_utilization = true;
                        }
                        (busy, "amdgpu".to_owned())
                    }
                } else {
                    let busy = self.probe.amdgpu_busy(pci);
                    if matches!(busy, Utilization::Percent(_)) {
                        caps.whole_gpu_utilization = true;
                        (busy, "amdgpu".to_owned())
                    } else if matches!(fd.total, Utilization::Percent(_)) {
                        caps.whole_gpu_utilization = true;
                        (fd.total, "fdinfo".to_owned())
                    } else {
                        (Utilization::Unavailable, String::new())
                    }
                }
            }
            Vendor::Intel => {
                if let Some(pmu) = self.probe.intel_pmu_utilization(pci) {
                    if matches!(pmu, Utilization::Percent(_)) {
                        caps.whole_gpu_utilization = true;
                    }
                    (pmu, "intel-pmu".to_owned())
                } else if matches!(fd.total, Utilization::Percent(_)) {
                    caps.whole_gpu_utilization = true;
                    (fd.total, "fdinfo".to_owned())
                } else {
                    (Utilization::Unavailable, String::new())
                }
            }
            Vendor::Nvidia | Vendor::Apple => (Utilization::Unavailable, String::new()),
        };

        let vram = if card.vram_used_bytes.is_some()
            || card.vram_total_bytes.is_some()
            || fd.obs_vram_bytes.is_some()
        {
            caps.vram_usage = true;
            Some(VramMetrics {
                used_bytes: card.vram_used_bytes.or(fd.obs_vram_bytes),
                total_bytes: card.vram_total_bytes,
                obs_used_bytes: fd.obs_vram_bytes,
                obs_budget_bytes: None,
            })
        } else {
            None
        };

        (
            whole,
            fd.obs_percent,
            engines,
            vram,
            fd.top_processes,
            backend_tag,
        )
    }

    fn read_fdinfo_if_needed(
        &mut self,
        cards: &[DrmCardInfo],
    ) -> (
        bool,
        u64,
        Vec<FdinfoProcessSnapshot>,
        Vec<FdinfoProcessSnapshot>,
        u64,
        bool,
    ) {
        let needs_fdinfo = cards.iter().any(|c| {
            !c.is_runtime_suspended
                && c.pci.is_some()
                && matches!(c.vendor, Vendor::Amd | Vendor::Intel)
        });
        if !needs_fdinfo {
            self.prev_fdinfo = None;
            return (false, 0, Vec::new(), Vec::new(), 0, false);
        }
        let (now_ns, after_fd, scanned_external) = self.probe.read_fdinfo_processes();
        let (before_fd, elapsed_ns) = match self.prev_fdinfo.take() {
            Some((prev_ns, prev)) => (prev, now_ns.saturating_sub(prev_ns)),
            None => (Vec::new(), 0),
        };
        (
            true,
            now_ns,
            before_fd,
            after_fd,
            elapsed_ns,
            scanned_external,
        )
    }
}

fn merge_engine_caps(dst: &mut EngineCapabilities, e: EngineUtilization) {
    dst.render_3d |= e.render_3d.is_some();
    dst.compute |= e.compute.is_some();
    dst.video_encode |= e.video_encode.is_some();
    dst.video_decode |= e.video_decode.is_some();
    dst.video_unified |= e.video_unified.is_some();
    dst.copy |= e.copy.is_some();
    dst.tiler |= e.tiler.is_some();
}

impl<P: LinuxPlatformProbe> GpuTelemetryBackend for LinuxTelemetryBackend<P> {
    fn capabilities(&self) -> GpuCapabilities {
        self.last_caps
    }

    fn enumerate_gpus(&mut self) -> Vec<GpuDevice> {
        let mut devices: Vec<GpuDevice> = self
            .probe
            .detect_drm_cards()
            .into_iter()
            .map(|c| GpuDevice {
                vendor: c.vendor,
                device_id: c.device_id,
                name: None,
                render_node: c.render_node,
            })
            .collect();
        crate::merge_devices(&mut devices, self.probe.extra_nvidia_devices());
        devices
    }

    fn resolve_active_adapter(&self, hint: RenderHint<'_>) -> RenderAdapter {
        self.probe.resolve_adapter(hint)
    }

    fn sample(&mut self, active: &RenderAdapter) -> TelemetryFrame {
        let cards = self.probe.detect_drm_cards();
        let extra_names = self.probe.extra_nvidia_devices();
        let sandboxed = self.probe.is_pid_namespaced();
        let self_pid = self.probe.self_pid();

        let (needs_fdinfo, now_ns, before_fd, after_fd, elapsed_ns, scanned_external) =
            self.read_fdinfo_if_needed(&cards);

        let mut caps = GpuCapabilities {
            multi_gpu_enumeration: !cards.is_empty(),
            idle_dgpu_detection: cards.len() > 1,
            gpu_pass_timers: true,
            ..Default::default()
        };

        let mut gpus = Vec::with_capacity(cards.len());
        let mut used_intel_fdinfo_only = false;

        for (index, card) in cards.iter().enumerate() {
            let id = match &card.pci {
                Some(pci) => AdapterId::Pci(pci.clone()),
                None => AdapterId::Index(card.card_index),
            };
            let is_active = id.matches_render_adapter(active)
                || (cards.len() == 1 && matches!(active, RenderAdapter::Unknown));
            let roles = if is_active {
                GpuPipelineRoles::all_on_one()
            } else {
                GpuPipelineRoles::default()
            };
            let name = extra_names
                .iter()
                .find(|d| d.vendor == card.vendor && d.device_id == card.device_id)
                .and_then(|d| d.name.clone())
                .unwrap_or_else(|| format!("{} GPU{}", card.vendor.display(), card.card_index));

            let (utilization, obs_utilization, engines, vram, top_processes, backend_tag) =
                match (&card.pci, card.vendor) {
                    (Some(pci), Vendor::Nvidia) => {
                        self.sample_nvidia_card(pci, self_pid, sandboxed, &mut caps)
                    }
                    (Some(pci), Vendor::Amd | Vendor::Intel) => {
                        let res = self.sample_amd_or_intel_card(
                            card,
                            pci,
                            &before_fd,
                            &after_fd,
                            elapsed_ns,
                            self_pid,
                            scanned_external,
                            &mut caps,
                        );
                        if card.vendor == Vendor::Intel && res.5 == "fdinfo" {
                            used_intel_fdinfo_only = true;
                        }
                        res
                    }
                    (None, _) | (Some(_), Vendor::Apple) => (
                        Utilization::Unavailable,
                        None,
                        EngineUtilization::default(),
                        None,
                        Vec::new(),
                        String::new(),
                    ),
                };

            gpus.push(GpuSnapshot {
                index,
                id,
                name,
                vendor: card.vendor,
                role: card.role,
                roles,
                utilization,
                obs_utilization,
                engines,
                vram,
                top_processes,
                backend_tag,
            });
        }

        if needs_fdinfo {
            self.prev_fdinfo = Some((now_ns, after_fd));
        }

        caps.scope = if sandboxed {
            TelemetryScope::ObsOnlySandboxed
        } else if used_intel_fdinfo_only || (scanned_external && !caps.whole_gpu_utilization) {
            TelemetryScope::SameUidOnly
        } else if caps.whole_gpu_utilization {
            TelemetryScope::FullSystem
        } else {
            TelemetryScope::Unavailable
        };

        self.last_caps = caps;
        TelemetryFrame {
            capabilities: caps,
            gpus,
            cross_adapter_transfer: None,
        }
    }
}
