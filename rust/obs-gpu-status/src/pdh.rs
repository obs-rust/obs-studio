//! Windows GPU utilization from the PDH `GPU Engine` counter set
//! (obs-rust/obs-studio#1022). Platform-neutral parsing and aggregation; the
//! sampler that reads the counters lives in `platform/windows.rs`.
//!
//! Each instance of `\GPU Engine(*)\Utilization Percentage` is named
//! `pid_<pid>_luid_0x<high>_0x<low>_phys_<n>_eng_<n>_engtype_<type>` and holds
//! one process's share of one engine. Task Manager's whole-adapter value is
//! the busiest engine, with each engine summed over processes.

use std::collections::BTreeMap;

use crate::backend::{
    EngineUtilization, GpuCapabilities, GpuTelemetryBackend, ProcessGpuUsage, TelemetryFrame,
};
use crate::dxgi::{AdapterDesc, DxgiVideoMemoryInfo};
use crate::{GpuDevice, RenderAdapter, RenderHint, Utilization};

/// PDH status codes indicating a valid counter reading.
pub const PDH_CSTATUS_VALID_DATA: u32 = 0;
pub const PDH_CSTATUS_NEW_DATA: u32 = 1;

/// Returns true iff `c_status` marks a usable PDH counter sample.
pub fn is_valid_cstatus(c_status: u32) -> bool {
    c_status == PDH_CSTATUS_VALID_DATA || c_status == PDH_CSTATUS_NEW_DATA
}

/// Filter raw `(instance_name, value, c_status)` counter items to only valid samples.
pub fn filter_valid_samples(raw: &[(String, f64, u32)]) -> Vec<(String, f64)> {
    raw.iter()
        .filter(|(_, _, status)| is_valid_cstatus(*status))
        .map(|(name, value, _)| (name.clone(), *value))
        .collect()
}

fn parse_dec_u32(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse_hex_u32(s: &str) -> Option<u32> {
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

/// Parses `\GPU Adapter Memory(*)\Dedicated Usage` instance names:
/// `luid_0x<high>_0x<low>_phys_<n>` -> `(luid, phys)`.
pub fn parse_pdh_adapter_memory_instance(name: &str) -> Option<(u64, u32)> {
    let rest = name.strip_prefix("luid_")?;
    let (high, rest) = rest.split_once('_')?;
    let (low, phys) = rest.split_once("_phys_")?;
    let luid = (u64::from(parse_hex_u32(high)?) << 32) | u64::from(parse_hex_u32(low)?);
    Some((luid, parse_dec_u32(phys)?))
}

/// Parses `\GPU Process Memory(*)\Dedicated Usage` instance names:
/// `pid_<pid>_luid_0x<high>_0x<low>_phys_<n>` -> `(pid, luid, phys)`.
pub fn parse_pdh_process_memory_instance(name: &str) -> Option<(u32, u64, u32)> {
    let rest = name.strip_prefix("pid_")?;
    let (pid, rest) = rest.split_once("_luid_")?;
    let (high, rest) = rest.split_once('_')?;
    let (low, phys) = rest.split_once("_phys_")?;
    let luid = (u64::from(parse_hex_u32(high)?) << 32) | u64::from(parse_hex_u32(low)?);
    Some((parse_dec_u32(pid)?, luid, parse_dec_u32(phys)?))
}

/// Per-adapter multi-engine, OBS-share, and top-process summary aggregated from
/// a single PDH query collection (#6896).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdhAdapterSummary {
    pub whole: Utilization,
    pub obs_percent: Option<u8>,
    pub engines: EngineUtilization,
    pub top_processes: Vec<ProcessGpuUsage>,
    pub adapter_dedicated_used_bytes: Option<u64>,
}

impl Default for PdhAdapterSummary {
    fn default() -> Self {
        Self {
            whole: Utilization::Unavailable,
            obs_percent: None,
            engines: EngineUtilization::default(),
            top_processes: Vec::new(),
            adapter_dedicated_used_bytes: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EngineCategory {
    Render3d,
    Compute,
    VideoEncode,
    VideoDecode,
    VideoUnified,
    Copy,
    Other,
}

fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn classify_pdh_engtype(engtype: &str) -> EngineCategory {
    if engtype.eq_ignore_ascii_case("3d") {
        EngineCategory::Render3d
    } else if starts_with_ignore_ascii_case(engtype, "videoencode")
        || starts_with_ignore_ascii_case(engtype, "video_encode")
    {
        EngineCategory::VideoEncode
    } else if starts_with_ignore_ascii_case(engtype, "videodecode")
        || starts_with_ignore_ascii_case(engtype, "video_decode")
    {
        EngineCategory::VideoDecode
    } else if starts_with_ignore_ascii_case(engtype, "videoprocessing")
        || starts_with_ignore_ascii_case(engtype, "videocodec")
    {
        EngineCategory::VideoUnified
    } else if starts_with_ignore_ascii_case(engtype, "copy") {
        EngineCategory::Copy
    } else if starts_with_ignore_ascii_case(engtype, "compute")
        || starts_with_ignore_ascii_case(engtype, "cuda")
    {
        EngineCategory::Compute
    } else {
        EngineCategory::Other
    }
}

fn classify_d3dkmt_engine(engine_type: D3dkmtEngineType) -> EngineCategory {
    match engine_type {
        D3dkmtEngineType::ThreeD => EngineCategory::Render3d,
        D3dkmtEngineType::VideoEncode => EngineCategory::VideoEncode,
        D3dkmtEngineType::VideoDecode => EngineCategory::VideoDecode,
        D3dkmtEngineType::VideoProcessing => EngineCategory::VideoUnified,
        D3dkmtEngineType::Copy => EngineCategory::Copy,
        D3dkmtEngineType::Compute => EngineCategory::Compute,
        D3dkmtEngineType::Other => EngineCategory::Other,
    }
}

fn update_engine_max(engines: &mut EngineUtilization, cat: EngineCategory, pct: u8) {
    let slot = match cat {
        EngineCategory::Render3d => &mut engines.render_3d,
        EngineCategory::Compute => &mut engines.compute,
        EngineCategory::VideoEncode => &mut engines.video_encode,
        EngineCategory::VideoDecode => &mut engines.video_decode,
        EngineCategory::VideoUnified => &mut engines.video_unified,
        EngineCategory::Copy => &mut engines.copy,
        EngineCategory::Other => return,
    };
    *slot = Some(slot.map_or(pct, |cur| cur.max(pct)));
}

fn clamp_percent(value: f64) -> u8 {
    value.clamp(0.0, 100.0).round() as u8
}

type PhysEngineMap = BTreeMap<u64, BTreeMap<(u32, u32), (f64, EngineCategory)>>;
type PidEngineMap = BTreeMap<u64, BTreeMap<u32, BTreeMap<(u32, u32), f64>>>;
type D3dkmtSummaryMap = BTreeMap<u64, (Utilization, Option<u8>, EngineUtilization)>;

fn collect_adapter_memory(samples: &[(String, f64)]) -> BTreeMap<u64, u64> {
    let mut adapter_mem: BTreeMap<u64, u64> = BTreeMap::new();
    for (name, value) in samples {
        let Some((luid, _phys)) = parse_pdh_adapter_memory_instance(name) else {
            continue;
        };
        if value.is_finite() && *value >= 0.0 {
            let bytes = value.round() as u64;
            let slot = adapter_mem.entry(luid).or_insert(0);
            *slot = slot.saturating_add(bytes);
        }
    }
    adapter_mem
}

fn collect_process_memory(samples: &[(String, f64)]) -> BTreeMap<(u64, u32), u64> {
    let mut proc_mem: BTreeMap<(u64, u32), u64> = BTreeMap::new();
    for (name, value) in samples {
        let Some((pid, luid, _phys)) = parse_pdh_process_memory_instance(name) else {
            continue;
        };
        if value.is_finite() && *value >= 0.0 {
            let bytes = value.round() as u64;
            let slot = proc_mem.entry((luid, pid)).or_insert(0);
            *slot = slot.saturating_add(bytes);
        }
    }
    proc_mem
}

/// Aggregate a single PDH sample across all LUIDs using Task Manager's SUM/MAX
/// formula: per physical `(luid, phys, eng)` summed over PIDs (clamped to 100%),
/// with headline whole-GPU % = MAX across physical engines.
pub fn aggregate_pdh_samples(
    engine_samples: &[(String, f64)],
    adapter_memory_samples: &[(String, f64)],
    process_memory_samples: &[(String, f64)],
    self_pid: u32,
    max_top_processes: usize,
    mut resolve_name: impl FnMut(u32) -> Option<String>,
) -> BTreeMap<u64, PdhAdapterSummary> {
    let mut phys_engines: PhysEngineMap = BTreeMap::new();
    let mut pid_engines: PidEngineMap = BTreeMap::new();

    for (name, value) in engine_samples {
        let Some((pid, luid, phys, eng, engtype)) = parse_pdh_instance_ref(name) else {
            continue;
        };
        let v = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        let cat = classify_pdh_engtype(engtype);
        let entry = phys_engines
            .entry(luid)
            .or_default()
            .entry((phys, eng))
            .or_insert((0.0, cat));
        entry.0 += v;
        if entry.1 == EngineCategory::Other && cat != EngineCategory::Other {
            entry.1 = cat;
        }
        *pid_engines
            .entry(luid)
            .or_default()
            .entry(pid)
            .or_default()
            .entry((phys, eng))
            .or_insert(0.0) += v;
    }

    let adapter_mem = collect_adapter_memory(adapter_memory_samples);
    let proc_mem = collect_process_memory(process_memory_samples);

    let mut all_luids: std::collections::BTreeSet<u64> = phys_engines.keys().copied().collect();
    all_luids.extend(adapter_mem.keys().copied());

    let mut out = BTreeMap::new();
    for luid in all_luids {
        let mut summary = PdhAdapterSummary {
            adapter_dedicated_used_bytes: adapter_mem.get(&luid).copied(),
            ..Default::default()
        };

        if let Some(engines_map) = phys_engines.get(&luid) {
            let mut max_whole: Option<u8> = None;
            for &(sum, cat) in engines_map.values() {
                let pct = clamp_percent(sum);
                max_whole = Some(max_whole.map_or(pct, |cur| cur.max(pct)));
                update_engine_max(&mut summary.engines, cat, pct);
            }
            if let Some(whole) = max_whole {
                summary.whole = Utilization::Percent(whole);
            }
        }

        if let Some(pids_map) = pid_engines.get(&luid) {
            let mut candidates: Vec<(u32, Option<u8>, Option<u64>, bool)> =
                Vec::with_capacity(pids_map.len());
            for (&pid, per_eng) in pids_map {
                let pct = per_eng
                    .values()
                    .copied()
                    .reduce(f64::max)
                    .map(clamp_percent);
                let is_self = pid == self_pid;
                if is_self {
                    summary.obs_percent = pct;
                }
                candidates.push((pid, pct, proc_mem.get(&(luid, pid)).copied(), is_self));
            }
            candidates.sort_by(|a, b| {
                b.1.unwrap_or(0)
                    .cmp(&a.1.unwrap_or(0))
                    .then_with(|| b.2.unwrap_or(0).cmp(&a.2.unwrap_or(0)))
                    .then_with(|| b.3.cmp(&a.3))
                    .then_with(|| a.0.cmp(&b.0))
            });
            candidates.truncate(max_top_processes);
            let mut procs = Vec::with_capacity(candidates.len());
            for (pid, percent, vram_bytes, is_self) in candidates {
                let name = resolve_name(pid).unwrap_or_else(|| format!("PID {pid}"));
                procs.push(ProcessGpuUsage {
                    pid,
                    name,
                    percent,
                    vram_bytes,
                    is_self,
                });
            }
            summary.top_processes = procs;
        }

        out.insert(luid, summary);
    }
    out
}

/// WDDM engine class reported by `KMTQAITYPE_NODEMETADATA` (`DXGK_ENGINE_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum D3dkmtEngineType {
    ThreeD,
    VideoDecode,
    VideoEncode,
    VideoProcessing,
    Copy,
    Compute,
    Other,
}

/// One WDDM engine node's cumulative running time (100 ns ticks) from
/// `D3DKMTQueryStatistics` (`_NODE` and `_PROCESS_NODE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D3dkmtNodeSample {
    pub node_ordinal: u32,
    pub engine_type: D3dkmtEngineType,
    pub global_running_time_100ns: u64,
    pub self_running_time_100ns: u64,
}

/// All WDDM engine node samples for one adapter LUID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct D3dkmtAdapterSample {
    pub luid: u64,
    pub nodes: Vec<D3dkmtNodeSample>,
}

/// Compute `(whole, obs_self_percent, engines)` from two `D3DKMTQueryStatistics`
/// node snapshots taken `elapsed_100ns` apart.
pub fn aggregate_d3dkmt_delta(
    before: &[D3dkmtNodeSample],
    after: &[D3dkmtNodeSample],
    elapsed_100ns: u64,
) -> (Utilization, Option<u8>, EngineUtilization) {
    if elapsed_100ns == 0 {
        return (Utilization::Unavailable, None, EngineUtilization::default());
    }
    let prev: BTreeMap<u32, &D3dkmtNodeSample> =
        before.iter().map(|n| (n.node_ordinal, n)).collect();
    let mut whole_max: Option<u8> = None;
    let mut self_max: Option<u8> = None;
    let mut engines = EngineUtilization::default();

    for now in after {
        let Some(old) = prev.get(&now.node_ordinal) else {
            continue;
        };
        let global_delta = now
            .global_running_time_100ns
            .saturating_sub(old.global_running_time_100ns);
        let global_pct = ((u128::from(global_delta) * 100 + u128::from(elapsed_100ns) / 2)
            / u128::from(elapsed_100ns))
        .min(100) as u8;
        whole_max = Some(whole_max.map_or(global_pct, |cur| cur.max(global_pct)));
        update_engine_max(
            &mut engines,
            classify_d3dkmt_engine(now.engine_type),
            global_pct,
        );

        let self_delta = now
            .self_running_time_100ns
            .saturating_sub(old.self_running_time_100ns);
        let self_pct = ((u128::from(self_delta) * 100 + u128::from(elapsed_100ns) / 2)
            / u128::from(elapsed_100ns))
        .min(100) as u8;
        self_max = Some(self_max.map_or(self_pct, |cur| cur.max(self_pct)));
    }

    (
        whole_max.map_or(Utilization::Unavailable, Utilization::Percent),
        self_max,
        engines,
    )
}

/// Raw counter arrays from one single-query PDH collection.
#[derive(Debug, Clone, Default)]
pub struct PdhMultiSample {
    pub engine_samples: Vec<(String, f64)>,
    pub adapter_memory_samples: Vec<(String, f64)>,
    pub process_memory_samples: Vec<(String, f64)>,
}

/// Host abstraction used by [`WindowsTelemetryBackend`] so the Windows
/// multi-GPU + PDH -> D3DKMT fallback state machine is tested on every OS.
pub trait WindowsPlatformProbe: Send {
    fn enumerate_dxgi(&mut self) -> Vec<AdapterDesc>;
    fn query_video_memory_info(&mut self, luid: u64) -> Option<DxgiVideoMemoryInfo>;
    fn collect_pdh(&mut self) -> Option<PdhMultiSample>;
    fn collect_d3dkmt(&mut self, luids: &[u64]) -> Option<(u64, Vec<D3dkmtAdapterSample>)>;
    fn self_pid(&self) -> u32;
    fn process_name(&mut self, pid: u32) -> Option<String>;
}

const DEFAULT_MAX_TOP_PROCESSES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowsUtilMode {
    Pdh,
    D3dkmt,
    Unavailable,
}

/// Platform-neutral Windows telemetry backend implementing [`GpuTelemetryBackend`]
/// with automatic PDH -> D3DKMT fallback (#6896).
pub struct WindowsTelemetryBackend<P> {
    probe: P,
    cached_adapters: Vec<AdapterDesc>,
    mode: WindowsUtilMode,
    has_vram_usage: bool,
    has_vram_budget: bool,
    prev_d3dkmt: Option<(u64, BTreeMap<u64, Vec<D3dkmtNodeSample>>)>,
}

impl<P: WindowsPlatformProbe> WindowsTelemetryBackend<P> {
    pub fn new(mut probe: P) -> Self {
        // The usage thread resolves the render adapter before its first
        // sample: with an empty list, two GPUs left no adapter active and
        // the status bar said "GPU: n/a".
        let cached_adapters = probe.enumerate_dxgi();
        Self {
            probe,
            cached_adapters,
            mode: WindowsUtilMode::Pdh,
            has_vram_usage: false,
            has_vram_budget: false,
            prev_d3dkmt: None,
        }
    }

    fn collect_utilization(
        &mut self,
        luids: &[u64],
    ) -> (BTreeMap<u64, PdhAdapterSummary>, D3dkmtSummaryMap) {
        let self_pid = self.probe.self_pid();
        if let Some(sample) = self.probe.collect_pdh() {
            self.mode = WindowsUtilMode::Pdh;
            self.prev_d3dkmt = None;
            let pdh_map = aggregate_pdh_samples(
                &sample.engine_samples,
                &sample.adapter_memory_samples,
                &sample.process_memory_samples,
                self_pid,
                DEFAULT_MAX_TOP_PROCESSES,
                |pid| self.probe.process_name(pid),
            );
            return (pdh_map, BTreeMap::new());
        }
        let mut d3dkmt_map = BTreeMap::new();
        if let Some((ts_100ns, samples)) = self.probe.collect_d3dkmt(luids) {
            self.mode = WindowsUtilMode::D3dkmt;
            let now_by_luid: BTreeMap<u64, Vec<D3dkmtNodeSample>> =
                samples.into_iter().map(|s| (s.luid, s.nodes)).collect();
            if let Some((prev_ts, prev_by_luid)) = &self.prev_d3dkmt {
                let elapsed = ts_100ns.saturating_sub(*prev_ts);
                if elapsed > 0 {
                    for (&luid, after_nodes) in &now_by_luid {
                        if let Some(before_nodes) = prev_by_luid.get(&luid) {
                            d3dkmt_map.insert(
                                luid,
                                aggregate_d3dkmt_delta(before_nodes, after_nodes, elapsed),
                            );
                        }
                    }
                }
            }
            self.prev_d3dkmt = Some((ts_100ns, now_by_luid));
        } else {
            self.mode = WindowsUtilMode::Unavailable;
            self.prev_d3dkmt = None;
        }
        (BTreeMap::new(), d3dkmt_map)
    }

    fn current_capabilities(&self, adapter_count: usize) -> GpuCapabilities {
        let engine_breakdown = match self.mode {
            WindowsUtilMode::Pdh | WindowsUtilMode::D3dkmt => crate::backend::EngineCapabilities {
                render_3d: true,
                compute: true,
                video_encode: true,
                video_decode: true,
                video_unified: true,
                copy: true,
                tiler: false,
            },
            WindowsUtilMode::Unavailable => crate::backend::EngineCapabilities::default(),
        };
        GpuCapabilities {
            multi_gpu_enumeration: adapter_count > 0,
            whole_gpu_utilization: self.mode != WindowsUtilMode::Unavailable,
            per_process_utilization: self.mode != WindowsUtilMode::Unavailable,
            top_external_processes: self.mode == WindowsUtilMode::Pdh,
            engine_breakdown,
            vram_usage: self.has_vram_usage,
            vram_budget: self.has_vram_budget,
            idle_dgpu_detection: adapter_count > 1,
            gpu_pass_timers: true,
            cross_adapter_transfer: false,
            scope: match self.mode {
                WindowsUtilMode::Pdh | WindowsUtilMode::D3dkmt => {
                    crate::backend::TelemetryScope::FullSystem
                }
                WindowsUtilMode::Unavailable => crate::backend::TelemetryScope::Unavailable,
            },
        }
    }
}

impl<P: WindowsPlatformProbe> GpuTelemetryBackend for WindowsTelemetryBackend<P> {
    fn capabilities(&self) -> GpuCapabilities {
        let hw_count = crate::dxgi::hardware_adapters_from_dxgi(&self.cached_adapters).len();
        self.current_capabilities(hw_count)
    }

    fn enumerate_gpus(&mut self) -> Vec<GpuDevice> {
        self.cached_adapters = self.probe.enumerate_dxgi();
        crate::dxgi::devices_from_dxgi(&self.cached_adapters)
    }

    fn resolve_active_adapter(&self, hint: RenderHint<'_>) -> RenderAdapter {
        crate::dxgi::render_adapter_from_dxgi(hint.adapter_index, &self.cached_adapters)
    }

    fn sample(&mut self, active: &RenderAdapter) -> TelemetryFrame {
        self.cached_adapters = self.probe.enumerate_dxgi();
        let hw_adapters: Vec<AdapterDesc> =
            crate::dxgi::hardware_adapters_from_dxgi(&self.cached_adapters)
                .into_iter()
                .cloned()
                .collect();
        let luids: Vec<u64> = hw_adapters.iter().map(|a| a.luid).collect();
        let (mut pdh_map, mut d3dkmt_map) = self.collect_utilization(&luids);

        let mut any_vram_usage = false;
        let mut any_vram_budget = false;
        let mut gpus = Vec::with_capacity(hw_adapters.len());

        for (index, desc) in hw_adapters.iter().enumerate() {
            let Some(vendor) = crate::Vendor::from_pci_id(&format!("{:04x}", desc.vendor_id))
            else {
                continue;
            };
            let id = crate::backend::AdapterId::Luid(desc.luid);
            let is_active = id.matches_render_adapter(active)
                || (hw_adapters.len() == 1 && matches!(active, RenderAdapter::Unknown));
            let roles = if is_active {
                crate::backend::GpuPipelineRoles::all_on_one()
            } else {
                crate::backend::GpuPipelineRoles::default()
            };
            let mem_info = self.probe.query_video_memory_info(desc.luid);
            let (utilization, obs_utilization, engines, top_processes, adapter_used, backend_tag) =
                match self.mode {
                    WindowsUtilMode::Pdh => pdh_map.remove(&desc.luid).map_or_else(
                        || {
                            (
                                Utilization::Unavailable,
                                None,
                                EngineUtilization::default(),
                                Vec::new(),
                                None,
                                "pdh".to_owned(),
                            )
                        },
                        |s| {
                            (
                                s.whole,
                                s.obs_percent,
                                s.engines,
                                s.top_processes,
                                s.adapter_dedicated_used_bytes,
                                "pdh".to_owned(),
                            )
                        },
                    ),
                    WindowsUtilMode::D3dkmt => {
                        let (whole, obs, eng) = d3dkmt_map.remove(&desc.luid).unwrap_or((
                            Utilization::Unavailable,
                            None,
                            EngineUtilization::default(),
                        ));
                        (whole, obs, eng, Vec::new(), None, "d3dkmt".to_owned())
                    }
                    WindowsUtilMode::Unavailable => (
                        Utilization::Unavailable,
                        None,
                        EngineUtilization::default(),
                        Vec::new(),
                        None,
                        String::new(),
                    ),
                };

            let vram = crate::dxgi::vram_metrics_from_dxgi(desc, mem_info.as_ref(), adapter_used);
            if let Some(v) = vram {
                any_vram_usage |= v.used_bytes.is_some() || v.total_bytes.is_some();
                any_vram_budget |= v.obs_budget_bytes.is_some();
            }

            gpus.push(crate::backend::GpuSnapshot {
                index,
                id,
                name: desc.description.trim_end_matches(['\0', ' ']).to_owned(),
                vendor,
                role: crate::dxgi::classify_adapter_role(desc),
                roles,
                utilization,
                obs_utilization,
                engines,
                vram,
                top_processes,
                backend_tag,
            });
        }

        self.has_vram_usage = any_vram_usage;
        self.has_vram_budget = any_vram_budget;

        TelemetryFrame {
            capabilities: self.current_capabilities(gpus.len()),
            gpus,
            cross_adapter_transfer: None,
        }
    }
}

/// One parsed `GPU Engine` counter instance name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdhInstance {
    pub pid: u32,
    /// The adapter LUID, `(high << 32) | low`, as DXGI reports it.
    pub luid: u64,
    pub phys: u32,
    pub eng: u32,
    pub engtype: String,
}

fn parse_pdh_instance_ref(name: &str) -> Option<(u32, u64, u32, u32, &str)> {
    let rest = name.strip_prefix("pid_")?;
    let (pid, rest) = rest.split_once("_luid_")?;
    let (high, rest) = rest.split_once('_')?;
    let (low, rest) = rest.split_once("_phys_")?;
    let (phys, rest) = rest.split_once("_eng_")?;
    let (eng, engtype) = rest.split_once("_engtype_")?;
    if engtype.is_empty() {
        return None;
    }
    let luid = (u64::from(parse_hex_u32(high)?) << 32) | u64::from(parse_hex_u32(low)?);
    Some((
        parse_dec_u32(pid)?,
        luid,
        parse_dec_u32(phys)?,
        parse_dec_u32(eng)?,
        engtype,
    ))
}

/// Parses an instance name; `None` when it does not have the expected shape.
pub fn parse_pdh_instance(name: &str) -> Option<PdhInstance> {
    let (pid, luid, phys, eng, engtype) = parse_pdh_instance_ref(name)?;
    Some(PdhInstance {
        pid,
        luid,
        phys,
        eng,
        engtype: engtype.to_owned(),
    })
}

/// Utilization of adapter `luid` (only process `pid`'s share when `Some`)
/// from `(instance name, percent)` samples: each engine `(phys, eng)` summed
/// over processes, the busiest engine, clamped to 0..=100 and rounded.
/// `Unavailable` when no sample matches.
pub fn pdh_utilization(samples: &[(String, f64)], luid: u64, pid: Option<u32>) -> Utilization {
    let mut engines: std::collections::BTreeMap<(u32, u32), f64> = Default::default();
    for (name, value) in samples {
        let Some((inst_pid, inst_luid, phys, eng, _)) = parse_pdh_instance_ref(name) else {
            continue;
        };
        if inst_luid != luid || pid.is_some_and(|p| p != inst_pid) {
            continue;
        }
        let v = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        *engines.entry((phys, eng)).or_insert(0.0) += v;
    }
    match engines.values().copied().reduce(f64::max) {
        // Clamped to 0..=100 first, so the cast cannot truncate.
        Some(max) => Utilization::Percent(max.clamp(0.0, 100.0).round() as u8),
        None => Utilization::Unavailable,
    }
}

/// An open `GPU Engine` query that collects once per call (#1022). The real
/// one is in `platform/windows.rs`; tests give fakes.
pub trait EngineCounters: Send {
    /// The counter values since the previous call. `Some` with no values on
    /// the first call, which only sets the baseline; `None` when the query
    /// failed and has to be opened again.
    fn collect(&mut self) -> Option<Vec<(String, f64)>>;
}

/// Opens a query; `None` when PDH cannot (no GPU, counters disabled).
pub type OpenCounters = Box<dyn FnMut() -> Option<Box<dyn EngineCounters>> + Send>;

/// Keeps one query open between the label's ticks (#1022), so a tick costs
/// one collection and no wait: the previous tick is the baseline.
pub struct PdhTicker {
    open: OpenCounters,
    query: Option<Box<dyn EngineCounters>>,
}

impl PdhTicker {
    pub fn new(open: OpenCounters) -> Self {
        Self { open, query: None }
    }

    /// Utilization of adapter `luid` since the previous call. `Unavailable`
    /// on the first call after the query opens, and when PDH fails; a failed
    /// query is opened again on the next call.
    pub fn utilization(&mut self, luid: u64) -> Utilization {
        if self.query.is_none() {
            self.query = (self.open)();
        }
        let Some(query) = self.query.as_mut() else {
            return Utilization::Unavailable;
        };
        match query.collect() {
            Some(samples) => pdh_utilization(&samples, luid, None),
            None => {
                self.query = None;
                Utilization::Unavailable
            }
        }
    }
}
