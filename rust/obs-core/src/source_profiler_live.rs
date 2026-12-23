//! Live hierarchical GPU pass tree, pooled 4-frame timer ring, filter-chain
//! normalization, 60-frame EMA smoothing, and #6894 cross-GPU lane schema
//! for `SourceProfiler` (#6900 / #6893).
//!
//! This module is intentionally decoupled from the legacy 2-frame C-oracle
//! batch path so existing Tier 3 differential parity tests and batch runs
//! remain 100% untouched while a live flame-graph consumer is active or idle.
//!
//! Zero platform-specific code lives here: GPU timestamp readiness and adapter
//! identity flow strictly through [`crate::source_profiler::Host`].

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Deref;
use std::sync::Arc;

use crate::source_profiler::{EncoderSample, Handle, Host, ticks_to_ns};

/// Depth of the pooled live GPU timer ring: 4 frame slots give the GPU 3 full
/// frames of pipelined latency before non-blocking readback.
pub const LIVE_FRAME_BUFFER_SIZE: usize = 4;

/// Smoothing window (in frames) for exponential moving averages on live pass
/// timings so flame-graph bars remain readable while updating live.
pub const LIVE_EMA_WINDOW: u64 = 60;

/// Kind of a pass in the live GPU flame graph (#6900).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassKind {
    /// Synthetic pipeline stage wrapping `render_main_texture`.
    CanvasComposite,
    /// Synthetic pipeline stage wrapping `render_output_texture`.
    OutputScale,
    /// Synthetic pipeline stage wrapping `render_convert_texture`.
    ColorConvert,
    /// Synthetic pipeline stage wrapping `stage_output_texture`.
    StageReadback,
    /// Synthetic pipeline stage wrapping `output_gpu_encoders`.
    GpuEncodeCopy,
    /// Synthetic pipeline stage wrapping `render_displays` (preview/projector).
    DisplayRender,
    /// An OBS scene source (`OBS_SOURCE_TYPE_SCENE`).
    Scene,
    /// An OBS transition source (`OBS_SOURCE_TYPE_TRANSITION`).
    Transition,
    /// An OBS input source (`OBS_SOURCE_TYPE_INPUT`).
    Source,
    /// An OBS filter source (`OBS_SOURCE_TYPE_FILTER`).
    Filter,
}

impl PassKind {
    /// Maps a C `enum source_profiler_stage` discriminant (0..=5) to a
    /// synthetic pipeline stage kind.
    pub const fn from_stage_id(stage: i32) -> Option<Self> {
        match stage {
            0 => Some(Self::CanvasComposite),
            1 => Some(Self::OutputScale),
            2 => Some(Self::ColorConvert),
            3 => Some(Self::StageReadback),
            4 => Some(Self::GpuEncodeCopy),
            5 => Some(Self::DisplayRender),
            _ => None,
        }
    }

    /// Maps an OBS source kind to its [`PassKind`].
    pub const fn from_source_kind(kind: LiveSourceKind) -> Self {
        match kind {
            LiveSourceKind::Input => Self::Source,
            LiveSourceKind::Filter => Self::Filter,
            LiveSourceKind::Transition => Self::Transition,
            LiveSourceKind::Scene => Self::Scene,
        }
    }

    /// Stable machine-readable tag serialized into JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CanvasComposite => "canvas_composite",
            Self::OutputScale => "output_scale",
            Self::ColorConvert => "color_convert",
            Self::StageReadback => "stage_readback",
            Self::GpuEncodeCopy => "gpu_encode_copy",
            Self::DisplayRender => "display_render",
            Self::Scene => "scene",
            Self::Transition => "transition",
            Self::Source => "source",
            Self::Filter => "filter",
        }
    }

    /// Default human-readable name for synthetic pipeline stages.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::CanvasComposite => "Canvas Composite",
            Self::OutputScale => "Output Scale",
            Self::ColorConvert => "Color Convert",
            Self::StageReadback => "Stage Readback",
            Self::GpuEncodeCopy => "GPU Encode Copy",
            Self::DisplayRender => "Display Render",
            Self::Scene => "Scene",
            Self::Transition => "Transition",
            Self::Source => "Source",
            Self::Filter => "Filter",
        }
    }
}

/// Source classification queried from libobs (`enum obs_source_type`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LiveSourceKind {
    #[default]
    Input,
    Filter,
    Transition,
    Scene,
}

impl LiveSourceKind {
    /// Maps `enum obs_source_type` (`0..=3`) to [`LiveSourceKind`].
    pub const fn from_obs_type(ty: i32) -> Self {
        match ty {
            1 => Self::Filter,
            2 => Self::Transition,
            3 => Self::Scene,
            _ => Self::Input,
        }
    }
}

/// Flame-graph lane classification (coordinated with #6894).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LaneKind {
    /// Primary 3D/compositor rendering lane.
    #[default]
    GraphicsRender,
    /// Parallel hardware/video encode lane (#6046).
    HardwareEncode,
    /// Cross-adapter PCIe/DMA-BUF frame offload lane (#6894).
    CrossAdapterTransfer,
}

impl LaneKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GraphicsRender => "graphics_render",
            Self::HardwareEncode => "hardware_encode",
            Self::CrossAdapterTransfer => "cross_adapter_transfer",
        }
    }
}

/// Cross-adapter offload telemetry carried on [`LiveGpuTreeSnapshot`] so
/// #6894's Async Cross-Adapter Frame Ring plugs straight into the live flame
/// graph with zero schema rewrite.
#[derive(Debug, Clone, PartialEq)]
pub struct CrossAdapterTransferStats {
    pub source_adapter_id: String,
    pub dest_adapter_id: String,
    pub copy_latency_ns: u64,
    pub throughput_mb_s: f64,
    pub dropped_offloads: u64,
    /// Transport backend tag, e.g. `"d3d12_copy"`, `"d3d11_staging"`,
    /// or `"dmabuf_prime"`.
    pub transport: String,
}

/// A pass's name or plugin. A clone copies no text: the same source is in
/// every frame, and the passes run between the GPU timers (#7446).
#[derive(Debug, Clone)]
pub enum LiveText {
    Static(&'static str),
    Shared(Arc<str>),
}

impl LiveText {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Static(text) => text,
            Self::Shared(text) => text,
        }
    }
}

impl Deref for LiveText {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for LiveText {
    fn from(text: &str) -> Self {
        Self::Shared(text.into())
    }
}

impl PartialEq for LiveText {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for LiveText {}

impl PartialEq<&str> for LiveText {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

/// The plugin of libobs's own passes, and of a source without a module.
const CORE: LiveText = LiveText::Static("core");

/// One node in the normalized hierarchical live GPU pass tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveGpuPassNode {
    /// Source handle (0 for synthetic pipeline stages); used internally to
    /// join live GPU memory counters (#6087) before publishing.
    pub source: Handle,
    pub name: LiveText,
    pub plugin: LiveText,
    pub kind: PassKind,
    pub lane: LaneKind,
    pub adapter_id: Option<String>,
    pub total_ns: u64,
    pub self_ns: u64,
    pub ema_total_ns: u64,
    pub ema_self_ns: u64,
    pub gpu_memory_bytes: u64,
    pub gpu_resources: u64,
    pub children: Vec<LiveGpuPassNode>,
}

/// One active video encoder on the parallel `HardwareEncode` lane (#6046).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveEncodeSpan {
    pub name: String,
    pub plugin: String,
    pub adapter_id: Option<String>,
    pub lane: LaneKind,
    pub frame_ns: u64,
    pub ema_ns: u64,
    pub max_ns: u64,
    pub calls: u64,
}

/// Point-in-time live GPU flame-graph snapshot returned by
/// `SourceProfiler::live_gpu_tree()` and `source_profiler_live_gpu_tree`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LiveGpuTreeSnapshot {
    pub active: bool,
    pub consumers: usize,
    pub frame_index: u64,
    pub skipped_frames: u64,
    pub frame_budget_ns: u64,
    pub total_gpu_ns: u64,
    pub ema_total_gpu_ns: u64,
    pub adapter_id: Option<String>,
    pub passes: Vec<LiveGpuPassNode>,
    pub encode_lane: Vec<LiveEncodeSpan>,
    pub cross_adapter_transfer: Option<CrossAdapterTransferStats>,
}

/// One recorded raw pass inside a ring slot before readback.
#[derive(Debug, Clone)]
struct RawLivePass {
    parent: Option<usize>,
    kind: PassKind,
    source: Handle,
    name: LiveText,
    plugin: LiveText,
    adapter_id: Option<String>,
    timer: Handle,
    ended: bool,
}

/// One frame slot in the 4-frame pooled live GPU timer ring.
#[derive(Debug, Default)]
struct LiveFrameSlot {
    range: Handle,
    has_range_recording: bool,
    timer_pool: Vec<Handle>,
    used_timers: usize,
    passes: Vec<RawLivePass>,
    recorded: bool,
    adapter_id: Option<String>,
}

impl LiveFrameSlot {
    const fn new() -> Self {
        Self {
            range: 0,
            has_range_recording: false,
            timer_pool: Vec::new(),
            used_timers: 0,
            passes: Vec::new(),
            recorded: false,
            adapter_id: None,
        }
    }

    fn begin_frame(&mut self) {
        self.passes.clear();
        self.used_timers = 0;
        self.recorded = false;
        self.has_range_recording = false;
        self.adapter_id = None;
    }

    /// Borrows a pooled GPU timer for this frame slot, creating a new one
    /// only when the slot needs more concurrent passes than before.
    fn acquire_timer<H: Host>(&mut self, host: &H) -> Handle {
        if let Some(&timer) = self.timer_pool.get(self.used_timers) {
            self.used_timers = self.used_timers.saturating_add(1);
            return timer;
        }
        let timer = host.timer_create();
        if timer != 0 {
            self.timer_pool.push(timer);
            self.used_timers = self.used_timers.saturating_add(1);
        }
        timer
    }

    fn drain_handles(&mut self, timers: &mut Vec<Handle>, ranges: &mut Vec<Handle>) {
        timers.append(&mut self.timer_pool);
        if self.range != 0 {
            ranges.push(self.range);
            self.range = 0;
        }
        self.used_timers = 0;
        self.passes.clear();
        self.recorded = false;
        self.has_range_recording = false;
        self.adapter_id = None;
    }
}

#[derive(Debug, Clone, Copy)]
struct EmaEntry {
    total_ns: u64,
    self_ns: u64,
    last_frame: u64,
}

/// The label of a source, shared by its passes.
#[derive(Debug)]
struct LiveLabel {
    name: LiveText,
    plugin: LiveText,
    /// In [`LiveGpuProfiler::begun_frames`], not in published frames.
    last_frame: u64,
}

#[derive(Debug, Clone)]
struct LiveEncodeState {
    name: String,
    plugin: String,
    last_ns: u32,
    last_calls: u32,
    ema_ns: Option<u64>,
    last_seen: u64,
}

/// Stateful 4-frame live GPU pass tree profiler kept inside `SourceProfiler`.
#[derive(Debug)]
pub(crate) struct LiveGpuProfiler {
    write_idx: usize,
    slots: [LiveFrameSlot; LIVE_FRAME_BUFFER_SIZE],
    /// Stack of open pass indices inside `slots[write_idx].passes`.
    stack: Vec<usize>,
    /// Monotonic count of published live frames.
    frame_index: u64,
    /// Frames skipped because GPU timers were disjoint or not ready yet.
    skipped_frames: u64,
    /// 60-frame EMA per normalized pass path key.
    ema: BTreeMap<String, EmaEntry>,
    /// The path key being built, kept for its memory.
    ema_path: String,
    ema_frame_total: Option<u64>,
    /// The label of each source with a recent pass. Every pass compares it
    /// with the source's own, so a rename or a reused handle replaces it.
    labels: BTreeMap<Handle, LiveLabel>,
    /// Every frame begun, also the skipped ones that `frame_index` leaves
    /// out: the age of a label.
    begun_frames: u64,
    /// Independent per-encoder deltas for the parallel `HardwareEncode` lane.
    encoders: BTreeMap<u64, LiveEncodeState>,
    /// Optional #6894 cross-adapter transfer stats fed by the pipeline.
    cross_adapter_transfer: Option<CrossAdapterTransferStats>,
    /// Latest resolved snapshot served to UI consumers.
    snapshot: LiveGpuTreeSnapshot,
}

impl LiveGpuProfiler {
    pub(crate) const fn new() -> Self {
        Self {
            write_idx: 0,
            slots: [
                LiveFrameSlot::new(),
                LiveFrameSlot::new(),
                LiveFrameSlot::new(),
                LiveFrameSlot::new(),
            ],
            stack: Vec::new(),
            frame_index: 0,
            skipped_frames: 0,
            ema: BTreeMap::new(),
            ema_path: String::new(),
            ema_frame_total: None,
            labels: BTreeMap::new(),
            begun_frames: 0,
            encoders: BTreeMap::new(),
            cross_adapter_transfer: None,
            snapshot: LiveGpuTreeSnapshot {
                active: false,
                consumers: 0,
                frame_index: 0,
                skipped_frames: 0,
                frame_budget_ns: 0,
                total_gpu_ns: 0,
                ema_total_gpu_ns: 0,
                adapter_id: None,
                passes: Vec::new(),
                encode_lane: Vec::new(),
                cross_adapter_transfer: None,
            },
        }
    }

    pub(crate) fn begin_frame(&mut self) {
        self.stack.clear();
        self.write_idx = self.write_idx.wrapping_add(1) % LIVE_FRAME_BUFFER_SIZE;
        if let Some(slot) = self.slots.get_mut(self.write_idx) {
            slot.begin_frame();
        }
        // Here and not after a readback: the GPU timers can have no values for
        // long, while sources come and go.
        self.begun_frames = self.begun_frames.saturating_add(1);
        let cutoff = self
            .begun_frames
            .saturating_sub(LIVE_EMA_WINDOW.saturating_mul(2));
        self.labels.retain(|_, label| label.last_frame >= cutoff);
    }

    pub(crate) fn render_begin<H: Host>(&mut self, host: &H) -> Handle {
        let Some(slot) = self.slots.get_mut(self.write_idx) else {
            return 0;
        };
        if slot.range == 0 {
            slot.range = host.range_create();
        }
        slot.has_range_recording = slot.range != 0;
        slot.recorded = true;
        slot.adapter_id = host.active_adapter_id();
        slot.range
    }

    pub(crate) fn render_end(&self) -> Handle {
        self.slots
            .get(self.write_idx)
            .filter(|s| s.has_range_recording)
            .map_or(0, |s| s.range)
    }

    pub(crate) fn begin_stage<H: Host>(&mut self, kind: PassKind, host: &H) -> Handle {
        let parent = self.stack.last().copied();
        let adapter_id = host.active_adapter_id();
        let Some(slot) = self.slots.get_mut(self.write_idx) else {
            return 0;
        };
        let timer = slot.acquire_timer(host);
        if timer == 0 {
            return 0;
        }
        slot.recorded = true;
        if slot.adapter_id.is_none() {
            slot.adapter_id = adapter_id.clone();
        }
        let idx = slot.passes.len();
        slot.passes.push(RawLivePass {
            parent,
            kind,
            source: 0,
            name: LiveText::Static(kind.display_name()),
            plugin: CORE,
            adapter_id,
            timer,
            ended: false,
        });
        self.stack.push(idx);
        timer
    }

    pub(crate) fn end_stage(&mut self) -> Handle {
        let Some(idx) = self.stack.pop() else {
            return 0;
        };
        let Some(pass) = self
            .slots
            .get_mut(self.write_idx)
            .and_then(|s| s.passes.get_mut(idx))
        else {
            return 0;
        };
        pass.ended = true;
        pass.timer
    }

    pub(crate) fn begin_source<H: Host>(&mut self, host: &H) -> Handle {
        let parent = self.stack.last().copied();
        let adapter_id = host.active_adapter_id();
        let Some(slot) = self.slots.get_mut(self.write_idx) else {
            return 0;
        };
        let timer = slot.acquire_timer(host);
        if timer == 0 {
            return 0;
        }
        slot.recorded = true;
        if slot.adapter_id.is_none() {
            slot.adapter_id = adapter_id.clone();
        }
        let idx = slot.passes.len();
        slot.passes.push(RawLivePass {
            parent,
            kind: PassKind::Source,
            source: 0,
            name: LiveText::Static(""),
            plugin: CORE,
            adapter_id,
            timer,
            ended: false,
        });
        self.stack.push(idx);
        timer
    }

    pub(crate) fn label_count(&self) -> usize {
        self.labels.len()
    }

    /// The label of `source`, which is alive: the last one while it is
    /// still right.
    fn label<H: Host>(&mut self, source: Handle, host: &H) -> (LiveText, LiveText) {
        let frame = self.begun_frames;
        let label = self.labels.entry(source).or_insert(LiveLabel {
            name: LiveText::Static(""),
            plugin: CORE,
            last_frame: frame,
        });
        label.last_frame = frame;
        host.with_source_label(source, &mut |name, plugin| {
            if label.name != name {
                label.name = name.into();
            }
            let plugin = plugin.unwrap_or("core");
            if label.plugin != plugin {
                label.plugin = plugin.into();
            }
        });
        (label.name.clone(), label.plugin.clone())
    }

    pub(crate) fn end_source<H: Host>(&mut self, source: Handle, host: &H) -> Handle {
        let Some(idx) = self.stack.pop() else {
            return 0;
        };
        let (name, plugin) = self.label(source, host);
        let Some(pass) = self
            .slots
            .get_mut(self.write_idx)
            .and_then(|s| s.passes.get_mut(idx))
        else {
            return 0;
        };
        pass.source = source;
        pass.kind = PassKind::from_source_kind(host.source_kind(source));
        pass.name = name;
        pass.plugin = plugin;
        pass.ended = true;
        pass.timer
    }

    /// Reads the oldest frame slot (`(write_idx + 1) % 4`) non-blockingly and
    /// builds the normalized hierarchical pass tree if all queries are ready.
    ///
    /// Returns `Some(passes_snapshot)` when a fresh frame was published (so
    /// the caller can attach live `GpuMemory` outside the `live` lock if
    /// needed, or pass a lookup closure). Here we accept `memory_lookup` so
    /// callers stay deadlock-free.
    pub(crate) fn collect_frame<H: Host>(
        &mut self,
        host: &H,
        frame_budget_ns: u64,
        consumers: usize,
        encoders: &[EncoderSample],
    ) -> Option<Vec<Handle>> {
        let collect_idx = self.write_idx.wrapping_add(1) % LIVE_FRAME_BUFFER_SIZE;
        let slot = self.slots.get_mut(collect_idx)?;
        if !slot.recorded {
            self.snapshot.active = consumers > 0;
            self.snapshot.consumers = consumers;
            self.snapshot.frame_budget_ns = frame_budget_ns;
            self.snapshot.cross_adapter_transfer = self.cross_adapter_transfer.clone();
            return None;
        }

        // Determine timestamp frequency without blocking.
        let frequency = if slot.has_range_recording && slot.range != 0 {
            match host.range_try_get_data(slot.range) {
                Some(data) if !data.disjoint && data.frequency != 0 => data.frequency,
                _ => {
                    slot.passes.clear();
                    slot.recorded = false;
                    slot.has_range_recording = false;
                    self.skipped_frames = self.skipped_frames.saturating_add(1);
                    self.snapshot.active = consumers > 0;
                    self.snapshot.consumers = consumers;
                    self.snapshot.skipped_frames = self.skipped_frames;
                    self.snapshot.frame_budget_ns = frame_budget_ns;
                    return None;
                }
            }
        } else {
            // Range-less backends (e.g., OpenGL without timer ranges) report
            // nanoseconds directly.
            1_000_000_000
        };

        // Read every ended pass timer non-blockingly. If any timer reports
        // `None` (not ready), skip the entire frame cleanly without blocking.
        let mut raw_ns: Vec<Option<u64>> = Vec::with_capacity(slot.passes.len());
        let mut any_not_ready = false;
        for pass in &slot.passes {
            if !pass.ended || pass.timer == 0 {
                raw_ns.push(None);
                continue;
            }
            match host.timer_get_data(pass.timer) {
                Some(ticks) => raw_ns.push(Some(ticks_to_ns(ticks, frequency))),
                None => {
                    any_not_ready = true;
                    break;
                }
            }
        }

        let slot_adapter = slot.adapter_id.clone();
        slot.recorded = false;
        slot.has_range_recording = false;

        if any_not_ready {
            slot.passes.clear();
            self.skipped_frames = self.skipped_frames.saturating_add(1);
            self.snapshot.active = consumers > 0;
            self.snapshot.consumers = consumers;
            self.snapshot.skipped_frames = self.skipped_frames;
            self.snapshot.frame_budget_ns = frame_budget_ns;
            return None;
        }

        let built = build_pass_tree(&slot.passes, &raw_ns);
        // Cleared, not taken: the next frame in this slot reuses its memory.
        slot.passes.clear();
        let mut normalized = normalize_filter_chains(built);

        self.frame_index = self.frame_index.saturating_add(1);
        let frame_index = self.frame_index;
        self.ema_path.clear();
        apply_ema_tree(
            &mut normalized,
            &mut self.ema,
            frame_index,
            &mut self.ema_path,
        );
        // Prune stale EMA keys not seen recently so removed sources never leak.
        let cutoff = frame_index.saturating_sub(LIVE_EMA_WINDOW.saturating_mul(2));
        self.ema.retain(|_, entry| entry.last_frame >= cutoff);

        let total_gpu_ns = normalized
            .iter()
            .fold(0u64, |acc, n| acc.saturating_add(n.total_ns));
        let ema_total_gpu_ns = match self.ema_frame_total {
            Some(prev) => ema_step(prev, total_gpu_ns),
            None => total_gpu_ns,
        };
        self.ema_frame_total = Some(ema_total_gpu_ns);

        let live_transfer = self.effective_cross_adapter_transfer();
        let encode_adapter = live_transfer
            .as_ref()
            .filter(|x| !x.dest_adapter_id.is_empty())
            .map(|x| x.dest_adapter_id.clone())
            .or_else(|| slot_adapter.clone());
        let encode_lane = self.collect_encode_lane(encoders, &encode_adapter, frame_index);

        let mut source_handles = Vec::new();
        collect_source_handles(&normalized, &mut source_handles);

        self.snapshot = LiveGpuTreeSnapshot {
            active: consumers > 0,
            consumers,
            frame_index,
            skipped_frames: self.skipped_frames,
            frame_budget_ns,
            total_gpu_ns,
            ema_total_gpu_ns,
            adapter_id: slot_adapter,
            passes: normalized,
            encode_lane,
            cross_adapter_transfer: live_transfer,
        };

        Some(source_handles)
    }

    /// Populates `gpu_memory_bytes` and `gpu_resources` on every source node
    /// in the latest snapshot using pre-fetched `(bytes, resources)` entries.
    pub(crate) fn apply_gpu_memory(&mut self, memory: &BTreeMap<Handle, (u64, u64)>) {
        if memory.is_empty() {
            return;
        }
        apply_memory_nodes(&mut self.snapshot.passes, memory);
    }

    fn collect_encode_lane(
        &mut self,
        encoders: &[EncoderSample],
        adapter_id: &Option<String>,
        frame_index: u64,
    ) -> Vec<LiveEncodeSpan> {
        let mut lane = Vec::new();
        for e in encoders.iter().filter(|e| e.video) {
            let state = self
                .encoders
                .entry(e.serial)
                .or_insert_with(|| LiveEncodeState {
                    name: e.name.clone(),
                    plugin: e.plugin.as_deref().unwrap_or("core").to_owned(),
                    last_ns: e.ns,
                    last_calls: e.calls,
                    ema_ns: None,
                    last_seen: frame_index,
                });
            let delta_ns = u64::from(e.ns.wrapping_sub(state.last_ns));
            let delta_calls = u64::from(e.calls.wrapping_sub(state.last_calls));
            state.last_ns = e.ns;
            state.last_calls = e.calls;
            state.last_seen = frame_index;
            let ema_ns = match state.ema_ns {
                Some(prev) => ema_step(prev, delta_ns),
                None => delta_ns,
            };
            state.ema_ns = Some(ema_ns);
            lane.push(LiveEncodeSpan {
                name: state.name.clone(),
                plugin: state.plugin.clone(),
                adapter_id: adapter_id.clone(),
                lane: LaneKind::HardwareEncode,
                frame_ns: delta_ns,
                ema_ns,
                max_ns: u64::from(e.max_ns),
                calls: delta_calls,
            });
        }
        self.encoders.retain(|_, st| st.last_seen == frame_index);
        lane
    }

    fn effective_cross_adapter_transfer(&self) -> Option<CrossAdapterTransferStats> {
        if let Some(manual) = &self.cross_adapter_transfer {
            return Some(manual.clone());
        }
        if !obs_gpu_offload::is_offload_active() {
            return None;
        }
        let snap = obs_gpu_offload::snapshot_active()?;
        if !snap.active {
            return None;
        }
        Some(CrossAdapterTransferStats {
            source_adapter_id: snap.source_adapter_id,
            dest_adapter_id: snap.dest_adapter_id,
            copy_latency_ns: snap.copy_latency_ns,
            throughput_mb_s: snap.throughput_mb_s,
            dropped_offloads: snap.dropped_offloads,
            transport: snap.transport,
        })
    }

    pub(crate) fn set_cross_adapter_transfer(&mut self, stats: Option<CrossAdapterTransferStats>) {
        self.cross_adapter_transfer = stats.clone();
        self.snapshot.cross_adapter_transfer = stats;
    }

    pub(crate) fn snapshot(&self, consumers: usize, frame_budget_ns: u64) -> LiveGpuTreeSnapshot {
        let mut snap = self.snapshot.clone();
        snap.active = consumers > 0;
        snap.consumers = consumers;
        if snap.frame_budget_ns == 0 {
            snap.frame_budget_ns = frame_budget_ns;
        }
        if snap.cross_adapter_transfer.is_none() {
            snap.cross_adapter_transfer = self.effective_cross_adapter_transfer();
        }
        snap
    }

    /// Drains all pooled GPU timer and range handles so the caller can destroy
    /// them inside a single graphics context, and resets transient live state.
    pub(crate) fn drain_resources(&mut self) -> (Vec<Handle>, Vec<Handle>) {
        let mut timers = Vec::new();
        let mut ranges = Vec::new();
        for slot in &mut self.slots {
            slot.drain_handles(&mut timers, &mut ranges);
        }
        self.stack.clear();
        self.ema.clear();
        self.ema_frame_total = None;
        self.labels.clear();
        self.encoders.clear();
        self.snapshot.active = false;
        self.snapshot.consumers = 0;
        self.snapshot.passes.clear();
        self.snapshot.encode_lane.clear();
        self.snapshot.total_gpu_ns = 0;
        self.snapshot.ema_total_gpu_ns = 0;
        (timers, ranges)
    }
}

/// Computes one integer EMA step over [`LIVE_EMA_WINDOW`] frames without
/// overflow.
pub fn ema_step(prev: u64, sample: u64) -> u64 {
    let w = u128::from(LIVE_EMA_WINDOW);
    let blended = (u128::from(prev)
        .saturating_mul(w.saturating_sub(1))
        .saturating_add(u128::from(sample)))
        / w;
    u64::try_from(blended).unwrap_or(u64::MAX)
}

/// Builds a hierarchical tree of [`LiveGpuPassNode`] from flat raw passes and
/// their resolved nanosecond timings, computing each node's `self_ns` as
/// `total_ns - sum(direct_children.total_ns)` clamped at 0.
fn build_pass_tree(raw: &[RawLivePass], ns: &[Option<u64>]) -> Vec<LiveGpuPassNode> {
    let mut children_of: Vec<Vec<usize>> = vec![Vec::new(); raw.len()];
    let mut roots: Vec<usize> = Vec::new();

    for (idx, pass) in raw.iter().enumerate() {
        if !pass.ended || ns.get(idx).copied().flatten().is_none() {
            continue;
        }
        // Walk up to the nearest ended parent (handles any orphaned intermediate).
        let mut parent = pass.parent;
        while let Some(p) = parent {
            if raw
                .get(p)
                .is_some_and(|rp| rp.ended && ns.get(p).copied().flatten().is_some())
            {
                break;
            }
            parent = raw.get(p).and_then(|rp| rp.parent);
        }
        match parent {
            Some(p) => {
                if let Some(list) = children_of.get_mut(p) {
                    list.push(idx);
                }
            }
            None => roots.push(idx),
        }
    }

    fn build_node(
        idx: usize,
        raw: &[RawLivePass],
        ns: &[Option<u64>],
        children_of: &[Vec<usize>],
    ) -> Option<LiveGpuPassNode> {
        let pass = raw.get(idx)?;
        let total_ns = ns.get(idx).copied().flatten()?;
        let children: Vec<LiveGpuPassNode> = children_of
            .get(idx)
            .map(|ids| {
                ids.iter()
                    .filter_map(|&c| build_node(c, raw, ns, children_of))
                    .collect()
            })
            .unwrap_or_default();
        let child_sum = children
            .iter()
            .fold(0u64, |acc, c| acc.saturating_add(c.total_ns));
        let self_ns = total_ns.saturating_sub(child_sum);
        Some(LiveGpuPassNode {
            source: pass.source,
            name: pass.name.clone(),
            plugin: pass.plugin.clone(),
            kind: pass.kind,
            lane: LaneKind::GraphicsRender,
            adapter_id: pass.adapter_id.clone(),
            total_ns,
            self_ns,
            ema_total_ns: total_ns,
            ema_self_ns: self_ns,
            gpu_memory_bytes: 0,
            gpu_resources: 0,
            children,
        })
    }

    roots
        .into_iter()
        .filter_map(|r| build_node(r, raw, ns, &children_of))
        .collect()
}

/// Normalizes OBS's inverted filter-chain stack (`Filter Outer -> Filter Inner
/// -> Source`) into an intuitive UI hierarchy (`Source -> [Filter Inner,
/// Filter Outer]`) while preserving exact total/self GPU durations and any
/// non-chain children of the target or filters.
pub fn normalize_filter_chains(nodes: Vec<LiveGpuPassNode>) -> Vec<LiveGpuPassNode> {
    nodes.into_iter().map(normalize_node).collect()
}

fn normalize_node(mut node: LiveGpuPassNode) -> LiveGpuPassNode {
    // First normalize any filter chains deeper inside children.
    node.children = normalize_filter_chains(node.children);

    if node.kind != PassKind::Filter {
        return node;
    }

    // Peel a chain of filters wrapping a non-filter target source (Source,
    // Scene, or Transition).
    match filter_chain(&node) {
        Some(chain) => invert_filter_chain(node, &chain),
        None => node,
    }
}

fn is_filter_target(kind: PassKind) -> bool {
    matches!(
        kind,
        PassKind::Source | PassKind::Scene | PassKind::Transition
    )
}

/// The way from a filter down to the target of its chain: the position of the
/// next pass among the children, at each level. `None` without a target.
fn filter_chain(outer: &LiveGpuPassNode) -> Option<Vec<usize>> {
    let mut chain = Vec::new();
    let mut current = outer;
    loop {
        // Prefer a direct non-filter target, or the next filter in the chain.
        let children = &current.children;
        if let Some(target) = children.iter().position(|c| is_filter_target(c.kind)) {
            chain.push(target);
            return Some(chain);
        }
        let next = children.iter().position(|c| c.kind == PassKind::Filter)?;
        chain.push(next);
        current = children.get(next)?;
    }
}

/// Walks down a nested filter chain (`Filter_outer -> ... -> Filter_inner ->
/// Target`) and inverts it so `Target` sits at the root with the chain's
/// combined `total_ns`, and each filter sits beneath `Target` in execution
/// order (`Filter_inner`, ..., `Filter_outer`) with its own self time (plus
/// any non-chain side-children).
fn invert_filter_chain(outer: LiveGpuPassNode, chain: &[usize]) -> LiveGpuPassNode {
    let outer_total_ns = outer.total_ns;
    let mut filters_outer_to_inner: Vec<LiveGpuPassNode> = Vec::with_capacity(chain.len());
    let mut current = outer;

    for &next_pos in chain {
        let next = current.children.remove(next_pos);
        // Remaining children on this filter are side-children (if any).
        let side_sum = current
            .children
            .iter()
            .fold(0u64, |acc, c| acc.saturating_add(c.total_ns));
        current.total_ns = current.self_ns.saturating_add(side_sum);
        filters_outer_to_inner.push(current);
        current = next;
    }

    let mut target = current;
    target.total_ns = outer_total_ns;
    // Attach filters in execution order: innermost (runs first on target) to
    // outermost (runs last).
    target
        .children
        .extend(filters_outer_to_inner.into_iter().rev());
    target
}

/// `path` is the key of the parent, empty at the root. It is the same again on
/// return.
fn apply_ema_tree(
    nodes: &mut [LiveGpuPassNode],
    ema: &mut BTreeMap<String, EmaEntry>,
    frame_index: u64,
    path: &mut String,
) {
    let parent_len = path.len();
    let mut seen_siblings: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for node in nodes.iter_mut() {
        let occ = {
            let key = (node.kind.as_str(), node.name.as_str());
            let count = seen_siblings.entry(key).or_insert(0);
            let idx = *count;
            *count = count.saturating_add(1);
            idx
        };
        if parent_len != 0 {
            path.push('/');
        }
        let _ = write!(path, "{}:{}#{occ}", node.kind.as_str(), node.name.as_str());
        let mut next = EmaEntry {
            total_ns: node.total_ns,
            self_ns: node.self_ns,
            last_frame: frame_index,
        };
        if let Some(entry) = ema.get_mut(path.as_str()) {
            next.total_ns = ema_step(entry.total_ns, node.total_ns);
            next.self_ns = ema_step(entry.self_ns, node.self_ns);
            *entry = next;
        } else {
            ema.insert(path.clone(), next);
        }
        node.ema_total_ns = next.total_ns;
        node.ema_self_ns = next.self_ns;
        apply_ema_tree(&mut node.children, ema, frame_index, path);
        path.truncate(parent_len);
    }
}

fn collect_source_handles(nodes: &[LiveGpuPassNode], out: &mut Vec<Handle>) {
    for node in nodes {
        if node.source != 0 {
            out.push(node.source);
        }
        collect_source_handles(&node.children, out);
    }
}

fn apply_memory_nodes(nodes: &mut [LiveGpuPassNode], memory: &BTreeMap<Handle, (u64, u64)>) {
    for node in nodes.iter_mut() {
        if node.source != 0
            && let Some(&(bytes, resources)) = memory.get(&node.source)
        {
            node.gpu_memory_bytes = bytes;
            node.gpu_resources = resources;
        }
        apply_memory_nodes(&mut node.children, memory);
    }
}

fn push_json_str(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_opt_str(out: &mut String, val: Option<&str>) {
    match val {
        Some(s) => push_json_str(out, s),
        None => out.push_str("null"),
    }
}

fn push_pass_node_json(out: &mut String, node: &LiveGpuPassNode) {
    out.push_str("{\"name\":");
    push_json_str(out, &node.name);
    out.push_str(",\"plugin\":");
    push_json_str(out, &node.plugin);
    out.push_str(",\"kind\":");
    push_json_str(out, node.kind.as_str());
    out.push_str(",\"lane\":");
    push_json_str(out, node.lane.as_str());
    out.push_str(",\"adapter_id\":");
    push_opt_str(out, node.adapter_id.as_deref());
    let _ = write!(
        out,
        ",\"total_ns\":{},\"self_ns\":{},\"ema_total_ns\":{},\"ema_self_ns\":{},\"gpu_memory_bytes\":{},\"gpu_resources\":{},\"children\":[",
        node.total_ns,
        node.self_ns,
        node.ema_total_ns,
        node.ema_self_ns,
        node.gpu_memory_bytes,
        node.gpu_resources
    );
    for (i, child) in node.children.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_pass_node_json(out, child);
    }
    out.push_str("]}");
}

/// Serializes [`LiveGpuTreeSnapshot`] to JSON for `source_profiler_live_gpu_tree`.
pub fn live_gpu_tree_json(snapshot: &LiveGpuTreeSnapshot) -> String {
    let mut out = String::with_capacity(512);
    let _ = write!(
        out,
        "{{\"active\":{},\"consumers\":{},\"frame_index\":{},\"skipped_frames\":{},\"frame_budget_ns\":{},\"total_gpu_ns\":{},\"ema_total_gpu_ns\":{},\"adapter_id\":",
        snapshot.active,
        snapshot.consumers,
        snapshot.frame_index,
        snapshot.skipped_frames,
        snapshot.frame_budget_ns,
        snapshot.total_gpu_ns,
        snapshot.ema_total_gpu_ns,
    );
    push_opt_str(&mut out, snapshot.adapter_id.as_deref());
    out.push_str(",\"passes\":[");
    for (i, node) in snapshot.passes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_pass_node_json(&mut out, node);
    }
    out.push_str("],\"encode_lane\":[");
    for (i, enc) in snapshot.encode_lane.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        push_json_str(&mut out, &enc.name);
        out.push_str(",\"plugin\":");
        push_json_str(&mut out, &enc.plugin);
        out.push_str(",\"adapter_id\":");
        push_opt_str(&mut out, enc.adapter_id.as_deref());
        out.push_str(",\"lane\":");
        push_json_str(&mut out, enc.lane.as_str());
        let _ = write!(
            out,
            ",\"frame_ns\":{},\"ema_ns\":{},\"max_ns\":{},\"calls\":{}}}",
            enc.frame_ns, enc.ema_ns, enc.max_ns, enc.calls
        );
    }
    out.push_str("],\"cross_adapter_transfer\":");
    match &snapshot.cross_adapter_transfer {
        Some(xfer) => {
            out.push_str("{\"lane\":");
            push_json_str(&mut out, LaneKind::CrossAdapterTransfer.as_str());
            out.push_str(",\"source_adapter_id\":");
            push_json_str(&mut out, &xfer.source_adapter_id);
            out.push_str(",\"dest_adapter_id\":");
            push_json_str(&mut out, &xfer.dest_adapter_id);
            let throughput = if xfer.throughput_mb_s.is_finite() {
                xfer.throughput_mb_s
            } else {
                0.0
            };
            let _ = write!(
                out,
                ",\"copy_latency_ns\":{},\"throughput_mb_s\":{throughput:.1},\"dropped_offloads\":{},\"transport\":",
                xfer.copy_latency_ns, xfer.dropped_offloads
            );
            push_json_str(&mut out, &xfer.transport);
            out.push('}');
        }
        None => out.push_str("null"),
    }
    out.push('}');
    out
}
