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
pub fn is_valid_cstatus(_c_status: u32) -> bool {
    false
}

/// Filter raw `(instance_name, value, c_status)` counter items to only valid samples.
pub fn filter_valid_samples(_raw: &[(String, f64, u32)]) -> Vec<(String, f64)> {
    Vec::new()
}

/// Parses `\GPU Adapter Memory(*)\Dedicated Usage` instance names:
/// `luid_0x<high>_0x<low>_phys_<n>` -> `(luid, phys)`.
pub fn parse_pdh_adapter_memory_instance(_name: &str) -> Option<(u64, u32)> {
    None
}

/// Parses `\GPU Process Memory(*)\Dedicated Usage` instance names:
/// `pid_<pid>_luid_0x<high>_0x<low>_phys_<n>` -> `(pid, luid, phys)`.
pub fn parse_pdh_process_memory_instance(_name: &str) -> Option<(u32, u64, u32)> {
    None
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

/// Aggregate a single PDH sample across all LUIDs using Task Manager's SUM/MAX
/// formula: per physical `(luid, phys, eng)` summed over PIDs (clamped to 100%),
/// with headline whole-GPU % = MAX across physical engines.
pub fn aggregate_pdh_samples(
    _engine_samples: &[(String, f64)],
    _adapter_memory_samples: &[(String, f64)],
    _process_memory_samples: &[(String, f64)],
    _self_pid: u32,
    _max_top_processes: usize,
    _resolve_name: impl FnMut(u32) -> Option<String>,
) -> BTreeMap<u64, PdhAdapterSummary> {
    BTreeMap::new()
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
    _before: &[D3dkmtNodeSample],
    _after: &[D3dkmtNodeSample],
    _elapsed_100ns: u64,
) -> (Utilization, Option<u8>, EngineUtilization) {
    (Utilization::Unavailable, None, EngineUtilization::default())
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

/// Platform-neutral Windows telemetry backend implementing [`GpuTelemetryBackend`]
/// with automatic PDH -> D3DKMT fallback (#6896).
pub struct WindowsTelemetryBackend<P> {
    _probe: P,
}

impl<P: WindowsPlatformProbe> WindowsTelemetryBackend<P> {
    pub fn new(probe: P) -> Self {
        Self { _probe: probe }
    }
}

impl<P: WindowsPlatformProbe> GpuTelemetryBackend for WindowsTelemetryBackend<P> {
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

/// Parses an instance name; `None` when it does not have the expected shape.
pub fn parse_pdh_instance(name: &str) -> Option<PdhInstance> {
    fn dec(s: &str) -> Option<u32> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    }
    fn hex(s: &str) -> Option<u32> {
        let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(s, 16).ok()
    }
    let rest = name.strip_prefix("pid_")?;
    let (pid, rest) = rest.split_once("_luid_")?;
    let (high, rest) = rest.split_once('_')?;
    let (low, rest) = rest.split_once("_phys_")?;
    let (phys, rest) = rest.split_once("_eng_")?;
    let (eng, engtype) = rest.split_once("_engtype_")?;
    if engtype.is_empty() {
        return None;
    }
    Some(PdhInstance {
        pid: dec(pid)?,
        luid: (u64::from(hex(high)?) << 32) | u64::from(hex(low)?),
        phys: dec(phys)?,
        eng: dec(eng)?,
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
        let Some(inst) = parse_pdh_instance(name) else {
            continue;
        };
        if inst.luid != luid || pid.is_some_and(|p| p != inst.pid) {
            continue;
        }
        let v = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        *engines.entry((inst.phys, inst.eng)).or_insert(0.0) += v;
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
