//! Safe core of `libobs/util/source-profiler.c.h`: per-source tick and
//! render timing, and the fps of async sources.
//!
//! The graphics thread drives it once per frame, as `obs-video.c` does:
//! [`SourceProfiler::frame_begin`], the tick and render hooks of every
//! source, [`SourceProfiler::frame_collect`]. A frame's samples are kept in
//! a [`FRAME_BUFFER_SIZE`] ring per source and collected one frame later,
//! which gives the GPU timers time to finish. Collection pushes into the
//! source's [`Entry`]: fixed-size rings ([`CircleBuf`]) of the last five
//! seconds of frames. [`SourceProfiler::fill_result`] turns an entry into a
//! [`ProfilerResult`] for any thread.
//!
//! A collection also writes a [`late_line`] for a source whose tick, or
//! whose self time summed over the frame's passes, is over one frame
//! (#5903): at most once a [`LATE_WINDOW_SECONDS`] for each source and
//! phase, with a count of the frames in between, after the locks are
//! released. The C reference does the same.
//!
//! Each collected sample also adds to its plugin's totals (#5936): self
//! time and tick summed, the highest render sum of one frame, and the
//! frames in which one of the plugin's sources was over one frame. A
//! disable, a video reset and a removed source keep them;
//! [`SourceProfiler::free`] writes them as one [`totals_lines`] block and
//! clears them. The C reference does the same.
//!
//! A run (#5939) is a period of profiling that a client starts and stops
//! ([`SourceProfiler::run_start`]): its own plugin and source totals, a
//! timed end after a frame count with [`Host::run_finished`], and the
//! profiler on while the setting or a run asks for it. Its status and
//! results go out as [`status_json`] and [`results_json`]; the contract is
//! in `docs/source-profiler.md`. The C reference does the same.
//!
//! Everything libobs supplies (the clock, GPU timers, the graphics context,
//! a source's flags, name, owner and last rendered async timestamp, the log
//! lines and the profiler scope of a collection) goes through [`Host`]. Sources and
//! GPU timers are opaque [`Handle`]s; 0 is NULL.
//!
//! Kept as the C has it, characterized and not endorsed:
//!
//! - a source that is not ticked in a frame keeps its last tick in the
//!   sample ring, and collection pushes that stale tick again;
//! - sums and averages wrap like the C's `uint64_t`;
//! - `gpu_enable(true)` while the profiler is not enabled is dropped.
//!
//! Intentional differences (also in rust/README.md and #1886):
//!
//! - a [`CircleBuf`] of capacity 0 drops pushes, and a GPU frequency of 0
//!   converts to 0 ns; the C divides by zero in both;
//! - removing a source takes the entry table's write lock; the C mutates it
//!   under the read lock;
//! - the graphics context is never waited for while the sample table is
//!   locked: timers of destroyed samples are destroyed after the lock is
//!   released, in one enter/leave instead of one per sample;
//! - collection enters the graphics context before it destroys GPU timers,
//!   also without a timer range (OpenGL has none) and after GPU timing was
//!   turned off; the C destroyed them outside it, where
//!   `gs_timer_destroy()` frees nothing, so they leaked (#5892);
//! - [`SourceProfiler::free`] at `obs_shutdown()` destroys what is left; the
//!   C freed nothing there.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use obs_util::util_uint64::mul_div64;

use crate::source_profiler_live::{
    CrossAdapterTransferStats, LiveGpuProfiler, LiveGpuTreeSnapshot, LiveSourceKind, PassKind,
};

/// Frames a sample waits before it is collected: `NUM_TEXTURES` in
/// `obs-internal.h`, the depth of the render buffer.
pub const FRAME_BUFFER_SIZE: usize = 2;

/// Sources are rendered more than once per frame at times; room for two
/// passes is kept per frame sample.
const RENDER_TIMES_RESERVATION: usize = 2;

/// The frame queue counters of an async video source (#5992), as
/// `struct obs_source_async_counters`: the frames queued when pacing last
/// looked, and running totals that wrap at 2^32 of the frames the source
/// output, pacing dropped, and `cache_video()` refused with a full queue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AsyncCounters {
    pub queued: u32,
    pub received: u32,
    pub dropped: u32,
    pub refused: u32,
}

/// The audio queue counters of an input source with audio (#5996), as
/// `struct obs_source_audio_counters`: the sample frames buffered after the
/// last mix, the audio sample rate, and running totals that wrap at 2^32
/// of the ms of audio buffering libobs added because of the source, the
/// sample frames it dropped, and the times it restarted the source's audio.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioCounters {
    pub queued: u32,
    pub sample_rate: u32,
    pub buffering_ms: u32,
    pub dropped: u32,
    pub restarts: u32,
}

/// The audio queue of a source over a run, or of a plugin over a run or a
/// session (#5996), times in ns: the frames it was collected in, the
/// buffered audio summed and the highest, the buffering added, the audio
/// dropped and the restarts. A plugin's has the highest buffered audio of
/// its sources and the sums of the rest; its `frames` and `queued_sum`
/// stay 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioTotal {
    pub frames: u64,
    pub queued_sum: u64,
    pub queued_max: u64,
    pub buffering_added: u64,
    pub dropped: u64,
    pub restarts: u64,
}

/// The audio filter counters of a filter with `filter_audio` (#6015), as
/// `struct obs_source_audio_filter_counters`: running totals that wrap at
/// 2^32 of the ns its `filter_audio` calls took and of the calls, and the
/// slowest call since the counters were read before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioFilterCounters {
    pub ns: u32,
    pub calls: u32,
    pub max_ns: u32,
}

/// The time in a filter's `filter_audio` calls over a run, or of a
/// plugin's filters over a run or a session (#6015): the ns summed, the
/// calls, and the slowest call in ns.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioFilterTotal {
    pub ns: u64,
    pub calls: u64,
    pub max_ns: u64,
}

/// One encoder as `obs_encoder_profiler_enum()` reports it at a collection
/// (#6046): the serial number libobs gave it at create (an address can come
/// back for a new encoder), its name, the `mod_name` of the module that
/// registered its type, video or audio, and its counters: running totals
/// that wrap at 2^32 of the ns its `encode`, `encode_texture` and
/// `encode_texture2` calls took and of the calls, and the slowest call
/// since the read before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EncoderSample {
    pub serial: u64,
    pub name: String,
    pub plugin: Option<String>,
    pub video: bool,
    pub ns: u32,
    pub calls: u32,
    pub max_ns: u32,
}

/// One output as `obs_output_profiler_enum()` reports it at a collection
/// (#6057): as an [`EncoderSample`], with encoded or raw for the kind, and
/// the counters of its `raw_video`, `raw_audio`, `raw_audio2` and
/// `encoded_packet` calls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputSample {
    pub serial: u64,
    pub name: String,
    pub plugin: Option<String>,
    pub encoded: bool,
    pub ns: u32,
    pub calls: u32,
    pub max_ns: u32,
}

/// One output's totals over a run (#6057), with the name and plugin it had
/// when the run first saw a call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputTotal {
    pub name: String,
    pub plugin: String,
    pub encoded: bool,
    pub output: EncodeTotal,
    /// The output was destroyed during the run.
    pub removed: bool,
}

/// The time in an encoder's encode calls over a run, or of a plugin's
/// encoders over a run or a session (#6046): the ns summed, the calls, and
/// the slowest call in ns.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EncodeTotal {
    pub ns: u64,
    pub calls: u64,
    pub max_ns: u64,
}

/// One encoder's totals over a run (#6046), with the name and plugin it had
/// when the run first saw a call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EncoderTotal {
    pub name: String,
    pub plugin: String,
    pub video: bool,
    pub encode: EncodeTotal,
    /// The encoder was destroyed during the run.
    pub removed: bool,
}

/// The frame queue of an async video source over a run or a session
/// (#5992): the frames it was collected in, the queued frames summed and
/// the highest, the frames it output and that were drawn, and the frames
/// dropped and refused. A plugin's has the highest queue of its sources
/// and the sums of their dropped and refused frames; its other fields
/// stay 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueTotal {
    pub frames: u64,
    pub queued_sum: u64,
    pub queued_max: u64,
    pub received: u64,
    pub rendered: u64,
    pub dropped: u64,
    pub refused: u64,
}

/// An opaque libobs pointer (a source, a `gs_timer_t`, a
/// `gs_timer_range_t`) as an address. 0 is NULL.
pub type Handle = usize;

/// What `gs_timer_range_get_data` reports. The C starts from `false` and 0
/// and keeps them when the device does not write them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RangeData {
    pub disjoint: bool,
    pub frequency: u64,
}

/// What the profiler needs from libobs.
pub trait Host {
    /// `os_gettime_ns`.
    fn now_ns(&self) -> u64;
    /// `gs_enter_context(obs->video.graphics)`.
    fn enter_graphics(&self);
    /// `gs_leave_context`.
    fn leave_graphics(&self);
    /// `gs_timer_create`; 0 for NULL.
    fn timer_create(&self) -> Handle;
    fn timer_begin(&self, timer: Handle);
    fn timer_end(&self, timer: Handle);
    /// `gs_timer_get_data`: the ticks, or `None` when it returns false.
    fn timer_get_data(&self, timer: Handle) -> Option<u64>;
    fn timer_destroy(&self, timer: Handle);
    /// `gs_timer_range_create`; 0 for NULL.
    fn range_create(&self) -> Handle;
    fn range_begin(&self, range: Handle);
    fn range_end(&self, range: Handle);
    fn range_get_data(&self, range: Handle) -> RangeData;
    /// Non-blocking `gs_timer_range_get_data` for the live GPU pass tree:
    /// returns `None` when the backend reports the range is not ready yet.
    fn range_try_get_data(&self, range: Handle) -> Option<RangeData> {
        let data = self.range_get_data(range);
        (data.frequency != 0 || data.disjoint).then_some(data)
    }
    fn range_destroy(&self, range: Handle);
    /// The source's output flags include `OBS_SOURCE_ASYNC_VIDEO`.
    fn is_async_video(&self, source: Handle) -> bool;
    /// `obs_source_get_last_async_ts`.
    fn last_async_ts(&self, source: Handle) -> u64;
    /// `obs_source_profiler_async_counters` (#5992): the frame queue
    /// counters of an async video source, `None` for any other source.
    fn async_counters(&self, _source: Handle) -> Option<AsyncCounters> {
        None
    }
    /// `obs_source_profiler_audio_counters` (#5996): the audio queue
    /// counters of an input source with audio, `None` for any other source.
    fn audio_counters(&self, _source: Handle) -> Option<AudioCounters> {
        None
    }
    /// `obs_source_profiler_audio_filter_counters` (#6015): the audio
    /// filter counters of a filter with `filter_audio`, `None` for any
    /// other source.
    fn audio_filter_counters(&self, _source: Handle) -> Option<AudioFilterCounters> {
        None
    }
    /// `obs_encoder_profiler_enum` (#6046): every encoder in the encoder
    /// list into `out`, which it clears first. Each read puts an encoder's
    /// slowest call back to 0. Called with no profiler lock held and outside
    /// the graphics context: the walk takes the encoder list's mutex.
    fn encoders(&self, out: &mut Vec<EncoderSample>) {
        out.clear();
    }
    /// `obs_output_profiler_enum` (#6057): every output in the output list
    /// into `out`, as [`Host::encoders`].
    fn outputs(&self, out: &mut Vec<OutputSample>) {
        out.clear();
    }
    /// The "GPU Timers were disjoint, discarding samples." warning.
    fn warn_disjoint(&self);
    /// `profile_start` / `profile_end` of `source_profiler_frame_collect`.
    fn collect_scope_begin(&self);
    fn collect_scope_end(&self);

    /// A source's name and the module that registered its type, read while
    /// the source is alive: at its first profiled tick (#5903). The
    /// collection runs a frame later, when the source can already be gone.
    fn source_label(&self, _source: Handle) -> SourceLabel {
        SourceLabel::default()
    }
    /// [`Host::source_label`] for a caller that only looks at it: `read` gets
    /// the name and the plugin, borrowed where the host can (#7446).
    fn with_source_label(&self, source: Handle, read: &mut dyn FnMut(&str, Option<&str>)) {
        let label = self.source_label(source);
        read(&label.name, label.plugin.as_deref());
    }
    /// A source's OBS type (input, filter, transition, scene) for live GPU
    /// pass tree classification and filter-chain normalization (#6900).
    fn source_kind(&self, _source: Handle) -> LiveSourceKind {
        LiveSourceKind::Input
    }
    /// Active graphics adapter identifier for #6894 multi-adapter span tagging.
    fn active_adapter_id(&self) -> Option<String> {
        None
    }
    /// A [`late_line`] (`blog(LOG_WARNING, ...)`).
    fn warn_late(&self, _line: &str) {}
    /// A line of the [`totals_lines`] block (`blog(LOG_INFO, ...)`), written
    /// by [`SourceProfiler::free`] (#5936), or a run's start or end line
    /// (#5956).
    fn info(&self, _line: &str) {}
    /// A timed run ended (#5939): the global `source_profiler_run_finished`
    /// signal, emitted after the locks are released.
    fn run_finished(&self) {}
}

/// How a run ended, for its [`run_ended_line`] (#5956).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    /// `source_profiler_run_stop`.
    Stopped,
    /// A timed run reached its frames.
    Finished,
    /// `obs_shutdown()` with a run active.
    Shutdown,
}

/// The info line at a run's start (#5956): the duration (or "until
/// stopped") and what it measures.
pub fn run_started_line(gpu: bool, seconds: u32) -> String {
    let duration = if seconds == 0 {
        "until stopped".to_owned()
    } else {
        format!("{seconds} s")
    };
    let measures = if gpu { "CPU and GPU" } else { "CPU" };
    format!("Source profiler run: started ({duration}, {measures})")
}

/// The info line at a run's end (#5956), with its profiled frames.
pub fn run_ended_line(end: RunEnd, frames: u64) -> String {
    let how = match end {
        RunEnd::Stopped => "stopped",
        RunEnd::Finished => "finished",
        RunEnd::Shutdown => "stopped at shutdown",
    };
    format!("Source profiler run: {how} after {frames} profiled frames")
}

/// What `source_profiler_run_status` reports (#5939).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunStatus {
    pub active: bool,
    pub gpu: bool,
    /// Profiled frames of the active or the last run.
    pub frames: u64,
    /// Whole seconds left, rounded up; `None` without a duration or when
    /// no run is active.
    pub seconds_left: Option<u64>,
}

/// One source's totals over a run (#5939), as a [`PluginTotal`] with the
/// name it had at its first profiled tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceTotal {
    pub name: String,
    pub plugin: String,
    pub render_sum: u64,
    pub render_max: u64,
    pub tick_sum: u64,
    pub late_frames: u64,
    /// GPU self time (#5957): the frames with a GPU value, their sum and
    /// the highest one, in ns. A frame counts only when every render pass
    /// counted has timer data and so do the passes drawn inside it.
    pub gpu_frames: u64,
    pub gpu_sum: u64,
    pub gpu_max: u64,
    /// The frame queue (#5992); `None` without an async video source.
    pub queue: Option<QueueTotal>,
    /// The audio queue (#5996); `None` without a source with audio.
    pub audio: Option<AudioTotal>,
    /// The time in `filter_audio` (#6015); `None` without a filter with
    /// `filter_audio`.
    pub audio_filter: Option<AudioFilterTotal>,
    /// The source was removed during the run.
    pub removed: bool,
}

/// A settings callback the profiler times (#6085): `update`, or
/// `get_properties`/`get_properties2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCall {
    Update,
    Properties,
}

/// The kind of object whose settings callback ran (#6085).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettingsObject {
    #[default]
    Source,
    Encoder,
    Output,
}

impl SettingsObject {
    /// The `type` of its row in the run results JSON.
    pub const fn json_name(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Encoder => "encoder",
            Self::Output => "output",
        }
    }
}

/// One object's settings callbacks over a run (#6085), known by its kind,
/// name and plugin: the time in its `update` calls and in its
/// `get_properties` calls, in ns, not per frame (they are rare).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsTotal {
    pub name: String,
    pub plugin: String,
    pub object: SettingsObject,
    pub update: EncodeTotal,
    pub properties: EncodeTotal,
}

/// GPU memory that libobs made for an owner (#6087): textures, depth and
/// stage surfaces, vertex and index buffers made through `gs_*`, with the
/// logical size of each (see [`texture_bytes`]), not the driver's.
///
/// In a run: `bytes` and `resources` are live now (an active run) or at
/// the run's end; `peak_bytes` is the highest live value during the run,
/// from the value at its start; `creates` and `destroys` count the run's
/// calls. In the session totals at `obs_shutdown()`: `peak_bytes` over the
/// session, and `bytes` and `resources` the sources' resources that are
/// still alive (not freed); libobs' own (`core`) are freed later and not
/// reported.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GpuMemoryTotal {
    pub bytes: u64,
    pub peak_bytes: u64,
    pub resources: u64,
    pub creates: u64,
    pub destroys: u64,
}

/// The source a GPU resource is made for (#6087): libobs sets it around
/// the source callbacks that can make one (`create`, `destroy`, `update`,
/// `video_tick`, `video_render` and filter renders). Its name and plugin
/// are read while the source is alive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuOwner<'a> {
    pub source: Handle,
    pub name: &'a str,
    pub plugin: Option<&'a str>,
}

/// One source's GPU memory over a run (#6087). A removed source with live
/// resources leaked them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GpuMemorySource {
    pub name: String,
    pub plugin: String,
    pub memory: GpuMemoryTotal,
    pub removed: bool,
}

/// The logical size of a texture (#6087): `depth` layers of `width` ×
/// `height` pixels of `bits_per_pixel` (`gs_get_format_bpp`), summed over
/// `levels` mip levels. Each level halves width and height (at least 1
/// pixel), not the layers, and is rounded up to whole bytes. `levels` 0
/// counts as 1. A cube texture is `depth` 6; a volume texture its depth.
/// Saturates at `u64::MAX`.
pub fn texture_bytes(width: u32, height: u32, depth: u32, bits_per_pixel: u32, levels: u32) -> u64 {
    if width == 0 || height == 0 {
        return 0;
    }
    let levels = levels.max(1);
    let (mut w, mut h) = (u128::from(width), u128::from(height));
    let mut layer: u128 = 0;
    for level in 0..levels {
        let bytes = (w * h * u128::from(bits_per_pixel)).div_ceil(8);
        if w == 1 && h == 1 {
            // The rest of the levels are 1x1 too.
            layer = layer.saturating_add(bytes.saturating_mul(u128::from(levels - level)));
            break;
        }
        layer = layer.saturating_add(bytes);
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    u64::try_from(layer.saturating_mul(u128::from(depth))).unwrap_or(u64::MAX)
}

/// What one owner or plugin holds now (#6087).
#[derive(Debug, Clone, Copy, Default)]
struct GpuLive {
    bytes: u64,
    resources: u64,
}

impl GpuLive {
    fn add(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_add(bytes);
        self.resources = self.resources.saturating_add(1);
    }

    fn sub(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_sub(bytes);
        self.resources = self.resources.saturating_sub(1);
    }

    /// A total that starts from this value: no calls yet.
    const fn start(self) -> GpuMemoryTotal {
        GpuMemoryTotal {
            bytes: self.bytes,
            peak_bytes: self.bytes,
            resources: self.resources,
            creates: 0,
            destroys: 0,
        }
    }
}

/// Moves a total to the live value after one create or destroy (#6087).
fn gpu_change(total: &mut GpuMemoryTotal, live: GpuLive, created: bool) {
    total.bytes = live.bytes;
    total.resources = live.resources;
    total.peak_bytes = total.peak_bytes.max(live.bytes);
    if created {
        total.creates = total.creates.saturating_add(1);
    } else {
        total.destroys = total.destroys.saturating_add(1);
    }
}

/// The source (or libobs, `source` `None`) that made GPU resources
/// (#6087). It stays while it has live resources, also after the source
/// is gone.
#[derive(Debug)]
struct GpuOwnerState {
    source: Option<Handle>,
    name: String,
    /// Its index in [`GpuMemory::plugins`].
    plugin: usize,
    live: GpuLive,
    gone: bool,
}

/// One live GPU resource: its owner and size.
#[derive(Debug, Clone, Copy)]
struct GpuResource {
    owner: u64,
    bytes: u64,
}

/// A plugin's GPU memory (#6087). It is found by index, so a create or a
/// destroy neither clones nor compares its name (#7446).
#[derive(Debug)]
struct GpuPlugin {
    name: String,
    live: GpuLive,
    session: GpuMemoryTotal,
    /// The active or the last run's total; `None` without resources in it.
    run: Option<GpuMemoryTotal>,
}

/// A run's GPU memory (#6087) per owner (a source row). Each plugin's is in
/// its [`GpuPlugin`].
#[derive(Debug, Default)]
struct GpuRun {
    active: bool,
    sources: BTreeMap<u64, GpuMemorySource>,
}

/// The table of live GPU resources (#6087), from startup to
/// [`SourceProfiler::free`], with the session's and the run's totals. In
/// its own lock: `gs_*` creates and destroys never wait on the graphics
/// state.
#[derive(Debug, Default)]
struct GpuMemory {
    resources: BTreeMap<Handle, GpuResource>,
    /// Owner 0 is libobs (`core`).
    owners: BTreeMap<u64, GpuOwnerState>,
    next_owner: u64,
    /// The owner of each source that is alive.
    by_source: BTreeMap<Handle, u64>,
    /// Every plugin that made a resource, in order of its first one.
    plugins: Vec<GpuPlugin>,
    run: GpuRun,
}

const GPU_CORE_OWNER: u64 = 0;

impl GpuMemory {
    const fn new() -> Self {
        Self {
            resources: BTreeMap::new(),
            owners: BTreeMap::new(),
            next_owner: GPU_CORE_OWNER + 1,
            by_source: BTreeMap::new(),
            plugins: Vec::new(),
            run: GpuRun {
                active: false,
                sources: BTreeMap::new(),
            },
        }
    }

    /// The index of the plugin `name`, added at its first owner.
    fn plugin(&mut self, name: &str) -> usize {
        if let Some(idx) = self.plugins.iter().position(|p| p.name == name) {
            return idx;
        }
        self.plugins.push(GpuPlugin {
            name: name.to_owned(),
            live: GpuLive::default(),
            session: GpuMemoryTotal::default(),
            run: None,
        });
        self.plugins.len() - 1
    }

    /// The owner of a create: the source's, made at its first resource.
    fn owner(&mut self, owner: Option<GpuOwner<'_>>) -> u64 {
        let Some(owner) = owner else {
            if !self.owners.contains_key(&GPU_CORE_OWNER) {
                let plugin = self.plugin("core");
                self.owners.insert(
                    GPU_CORE_OWNER,
                    GpuOwnerState {
                        source: None,
                        name: String::new(),
                        plugin,
                        live: GpuLive::default(),
                        gone: false,
                    },
                );
            }
            return GPU_CORE_OWNER;
        };
        if let Some(&id) = self.by_source.get(&owner.source) {
            return id;
        }
        let id = self.next_owner;
        self.next_owner = self.next_owner.wrapping_add(1).max(GPU_CORE_OWNER + 1);
        let plugin = self.plugin(owner.plugin.unwrap_or("core"));
        self.owners.insert(
            id,
            GpuOwnerState {
                source: Some(owner.source),
                name: owner.name.to_owned(),
                plugin,
                live: GpuLive::default(),
                gone: false,
            },
        );
        self.by_source.insert(owner.source, id);
        id
    }

    fn create(&mut self, resource: Handle, owner: Option<GpuOwner<'_>>, bytes: u64) {
        if self.resources.contains_key(&resource) {
            self.destroy(resource);
        }
        let id = self.owner(owner);
        self.resources
            .insert(resource, GpuResource { owner: id, bytes });
        self.change(id, bytes, true);
    }

    fn destroy(&mut self, resource: Handle) {
        if let Some(r) = self.resources.remove(&resource) {
            self.change(r.owner, r.bytes, false);
            self.drop_if_done(r.owner);
        }
    }

    fn owner_gone(&mut self, source: Handle) {
        let Some(id) = self.by_source.remove(&source) else {
            return;
        };
        if let Some(owner) = self.owners.get_mut(&id) {
            owner.gone = true;
        }
        if let Some(row) = self.run.sources.get_mut(&id) {
            row.removed = true;
        }
        self.drop_if_done(id);
    }

    /// Forgets a gone owner without live resources.
    fn drop_if_done(&mut self, id: u64) {
        if self
            .owners
            .get(&id)
            .is_some_and(|o| o.gone && o.live.resources == 0)
        {
            self.owners.remove(&id);
        }
    }

    /// One create or destroy of `bytes` for owner `id`: its live value, its
    /// plugin's, the session totals and the run.
    fn change(&mut self, id: u64, bytes: u64, created: bool) {
        let Some(owner) = self.owners.get_mut(&id) else {
            return;
        };
        let Some(plugin) = self.plugins.get_mut(owner.plugin) else {
            return;
        };
        if created {
            owner.live.add(bytes);
            plugin.live.add(bytes);
        } else {
            owner.live.sub(bytes);
            plugin.live.sub(bytes);
        }
        gpu_change(&mut plugin.session, plugin.live, created);
        if !self.run.active {
            return;
        }
        gpu_change(plugin.run.get_or_insert_default(), plugin.live, created);
        if owner.source.is_some() {
            let row = self
                .run
                .sources
                .entry(id)
                .or_insert_with(|| GpuMemorySource {
                    name: owner.name.clone(),
                    plugin: plugin.name.clone(),
                    memory: GpuMemoryTotal::default(),
                    removed: owner.gone,
                });
            gpu_change(&mut row.memory, owner.live, created);
        }
    }

    /// A run starts from what is live now.
    fn run_start(&mut self) {
        for plugin in &mut self.plugins {
            plugin.run = (plugin.live.resources != 0).then(|| plugin.live.start());
        }
        let plugins = &self.plugins;
        self.run = GpuRun {
            active: true,
            sources: self
                .owners
                .iter()
                .filter(|(_, o)| o.source.is_some() && o.live.resources != 0)
                .map(|(&id, o)| {
                    (
                        id,
                        GpuMemorySource {
                            name: o.name.clone(),
                            plugin: plugins
                                .get(o.plugin)
                                .map_or_else(String::new, |p| p.name.clone()),
                            memory: o.live.start(),
                            removed: o.gone,
                        },
                    )
                })
                .collect(),
        };
    }

    /// Each plugin's total in the active or the last run.
    fn run_plugins(&self) -> impl Iterator<Item = (&str, GpuMemoryTotal)> {
        self.plugins
            .iter()
            .filter_map(|p| Some((p.name.as_str(), p.run?)))
    }

    /// Each plugin's total since startup.
    fn session(&self) -> impl Iterator<Item = (&str, GpuMemoryTotal)> {
        self.plugins.iter().map(|p| (p.name.as_str(), p.session))
    }

    /// The run's source rows, highest peak first, then by name and plugin.
    fn run_sources(&self) -> Vec<GpuMemorySource> {
        let mut rows: Vec<GpuMemorySource> = self.run.sources.values().cloned().collect();
        rows.sort_by(|a, b| {
            b.memory
                .peak_bytes
                .cmp(&a.memory.peak_bytes)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.plugin.cmp(&b.plugin))
        });
        rows
    }

    /// Current live `(bytes, resources)` held by `source` (#6087 / #6900).
    fn live_for_source(&self, source: Handle) -> (u64, u64) {
        self.by_source
            .get(&source)
            .and_then(|id| self.owners.get(id))
            .map_or((0, 0), |o| (o.live.bytes, o.live.resources))
    }
}

/// Sets each plugin's GPU memory (#6087), adding the plugins that have
/// only GPU memory, and sorts them again as [`Totals::sorted`] does.
fn merge_gpu_plugins<'a>(
    plugins: &mut Vec<PluginTotal>,
    gpu: impl Iterator<Item = (&'a str, GpuMemoryTotal)>,
) {
    for (name, total) in gpu {
        if let Some(p) = plugins.iter_mut().find(|p| p.plugin == name) {
            p.gpu_memory = Some(total);
        } else {
            plugins.push(PluginTotal {
                plugin: name.to_owned(),
                gpu_memory: Some(total),
                ..PluginTotal::default()
            });
        }
    }
    plugins.sort_by(|a, b| {
        b.render_sum
            .cmp(&a.render_sum)
            .then_with(|| a.plugin.cmp(&b.plugin))
    });
}

/// What `source_profiler_run_results` reports (#5939): the active or the
/// last run, plugins and sources highest render sum first, then by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunResults {
    pub active: bool,
    pub frames: u64,
    pub plugins: Vec<PluginTotal>,
    pub sources: Vec<SourceTotal>,
    /// The encoders with encode calls in the run (#6046), highest encode
    /// time first, then by name.
    pub encoders: Vec<EncoderTotal>,
    /// The outputs with data calls in the run (#6057), highest output time
    /// first, then by name.
    pub outputs: Vec<OutputTotal>,
    /// The objects whose settings callbacks ran in the run (#6085),
    /// highest time first, then by name, plugin and kind.
    pub settings: Vec<SettingsTotal>,
    /// The sources with GPU memory in the run (#6087): live at its start,
    /// or with a create or a destroy in it; highest peak first, then by
    /// name and plugin.
    pub gpu_memory: Vec<GpuMemorySource>,
    /// The frame rate at the run's start, for the fps of a source's frame
    /// queue (#5992); 0/0 before a video reset.
    pub fps_num: u64,
    pub fps_den: u64,
}

/// [`RunStatus`] as the JSON object of `source_profiler_run_status`.
pub fn status_json(status: &RunStatus) -> String {
    let left = status
        .seconds_left
        .map_or_else(|| "null".to_owned(), |s| s.to_string());
    format!(
        "{{\"active\":{},\"gpu\":{},\"frames\":{},\"seconds_left\":{left}}}",
        status.active, status.gpu, status.frames
    )
}

/// A JSON string literal.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The objects with settings calls (#6085), only when one had a call.
fn settings_list_json(settings: &[SettingsTotal]) -> String {
    if settings.is_empty() {
        return String::new();
    }
    let rows: Vec<String> = settings
        .iter()
        .map(|s| {
            format!(
                "{{\"name\":{},\"plugin\":{},\"type\":\"{}\"{}{}}}",
                json_string(&s.name),
                json_string(&s.plugin),
                s.object.json_name(),
                settings_json("update", &s.update),
                settings_json("properties", &s.properties)
            )
        })
        .collect();
    format!(",\"settings\":[{}]", rows.join(","))
}

/// [`RunResults`] as the JSON object of `source_profiler_run_results`:
/// averages over the run's frames, times in nanoseconds.
pub fn results_json(results: &RunResults) -> String {
    let avg = |sum: u64| sum.checked_div(results.frames).unwrap_or(0);
    let plugins: Vec<String> = results
        .plugins
        .iter()
        .map(|p| {
            format!(
                "{{\"plugin\":{},\"render_avg_ns\":{},\"render_max_ns\":{}{},\"tick_avg_ns\":{},\"late_frames\":{}{}{}{}{}{}{}{}{}}}",
                json_string(&p.plugin),
                avg(p.render_sum),
                p.render_max,
                gpu_json(p.gpu_frames, p.gpu_sum, p.gpu_max),
                avg(p.tick_sum),
                p.late_frames,
                p.queue.map_or_else(String::new, |q| plugin_queue_json(&q)),
                p.audio.map_or_else(String::new, |a| audio_json(&a, false)),
                p.audio_filter
                    .map_or_else(String::new, |f| audio_filter_json(&f, results.frames)),
                p.encode
                    .map_or_else(String::new, |e| encode_json(&e, results.frames)),
                p.output
                    .map_or_else(String::new, |o| output_json(&o, results.frames)),
                p.update
                    .map_or_else(String::new, |u| settings_json("update", &u)),
                p.properties
                    .map_or_else(String::new, |t| settings_json("properties", &t)),
                p.gpu_memory.map_or_else(String::new, |m| gpu_memory_json(&m))
            )
        })
        .collect();
    let sources: Vec<String> = results
        .sources
        .iter()
        .map(|s| {
            format!(
                "{{\"name\":{},\"plugin\":{},\"render_avg_ns\":{},\"render_max_ns\":{}{},\"tick_avg_ns\":{},\"late_frames\":{}{}{}{},\"removed\":{}}}",
                json_string(&s.name),
                json_string(&s.plugin),
                avg(s.render_sum),
                s.render_max,
                gpu_json(s.gpu_frames, s.gpu_sum, s.gpu_max),
                avg(s.tick_sum),
                s.late_frames,
                s.queue.map_or_else(String::new, |q| {
                    source_queue_json(&q, results.fps_num, results.fps_den)
                }),
                s.audio.map_or_else(String::new, |a| audio_json(&a, true)),
                s.audio_filter
                    .map_or_else(String::new, |f| audio_filter_json(&f, results.frames)),
                s.removed
            )
        })
        .collect();
    // The encoders (#6046), only when one had calls in the run.
    let encoders = if results.encoders.is_empty() {
        String::new()
    } else {
        let rows: Vec<String> = results
            .encoders
            .iter()
            .map(|e| {
                format!(
                    "{{\"name\":{},\"plugin\":{},\"type\":\"{}\"{},\"removed\":{}}}",
                    json_string(&e.name),
                    json_string(&e.plugin),
                    if e.video { "video" } else { "audio" },
                    encode_json(&e.encode, results.frames),
                    e.removed
                )
            })
            .collect();
        format!(",\"encoders\":[{}]", rows.join(","))
    };
    // The outputs (#6057), only when one had calls in the run.
    let outputs = if results.outputs.is_empty() {
        String::new()
    } else {
        let rows: Vec<String> = results
            .outputs
            .iter()
            .map(|o| {
                format!(
                    "{{\"name\":{},\"plugin\":{},\"type\":\"{}\"{},\"removed\":{}}}",
                    json_string(&o.name),
                    json_string(&o.plugin),
                    if o.encoded { "encoded" } else { "raw" },
                    output_json(&o.output, results.frames),
                    o.removed
                )
            })
            .collect();
        format!(",\"outputs\":[{}]", rows.join(","))
    };
    let settings = settings_list_json(&results.settings);
    let gpu_memory = gpu_memory_list_json(&results.gpu_memory);
    format!(
        "{{\"active\":{},\"frames\":{},\"plugins\":[{}],\"sources\":[{}]{encoders}{outputs}{settings}{gpu_memory}}}",
        results.active,
        results.frames,
        plugins.join(","),
        sources.join(",")
    )
}

/// A plugin's GPU memory fields (#6087).
fn gpu_memory_json(m: &GpuMemoryTotal) -> String {
    format!(
        ",\"gpu_mem_bytes\":{},\"gpu_mem_peak_bytes\":{},\"gpu_mem_resources\":{},\"gpu_mem_creates\":{},\"gpu_mem_destroys\":{}",
        m.bytes, m.peak_bytes, m.resources, m.creates, m.destroys
    )
}

/// The sources with GPU memory in the run (#6087), only when one had.
fn gpu_memory_list_json(rows: &[GpuMemorySource]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let rows: Vec<String> = rows
        .iter()
        .map(|r| {
            let m = &r.memory;
            format!(
                "{{\"name\":{},\"plugin\":{},\"bytes\":{},\"peak_bytes\":{},\"resources\":{},\"creates\":{},\"destroys\":{},\"removed\":{}}}",
                json_string(&r.name),
                json_string(&r.plugin),
                m.bytes,
                m.peak_bytes,
                m.resources,
                m.creates,
                m.destroys,
                r.removed
            )
        })
        .collect();
    format!(",\"gpu_memory\":[{}]", rows.join(","))
}

/// One settings callback's fields (#6085): the time in ns over the run
/// (not per frame: the calls are rare), the slowest call, and the calls.
fn settings_json(prefix: &str, t: &EncodeTotal) -> String {
    format!(
        ",\"{prefix}_ns\":{},\"{prefix}_max_ns\":{},\"{prefix}_calls\":{}",
        t.ns, t.max_ns, t.calls
    )
}

/// Adds one settings call of `ns` to a total (#6085).
fn add_settings_call(total: &mut EncodeTotal, ns: u64) {
    total.ns = total.ns.wrapping_add(ns);
    total.calls = total.calls.wrapping_add(1);
    total.max_ns = total.max_ns.max(ns);
}

/// The total of a settings callback in a plugin's totals (#6085).
const fn settings_total(total: &mut PluginTotal, call: SettingsCall) -> &mut Option<EncodeTotal> {
    match call {
        SettingsCall::Update => &mut total.update,
        SettingsCall::Properties => &mut total.properties,
    }
}

/// The output fields (#6057): the time per profiled frame, the slowest call
/// in ns, and the calls.
fn output_json(o: &EncodeTotal, frames: u64) -> String {
    format!(
        ",\"output_ns\":{},\"output_max_ns\":{},\"output_calls\":{}",
        o.ns.checked_div(frames).unwrap_or(0),
        o.max_ns,
        o.calls
    )
}

/// The encoder fields (#6046): the time per profiled frame, the slowest
/// call in ns, and the calls.
fn encode_json(e: &EncodeTotal, frames: u64) -> String {
    format!(
        ",\"encode_ns\":{},\"encode_max_ns\":{},\"encode_calls\":{}",
        e.ns.checked_div(frames).unwrap_or(0),
        e.max_ns,
        e.calls
    )
}

/// The audio filter fields (#6015): the time per profiled frame, the
/// slowest call in ns, and the calls.
fn audio_filter_json(f: &AudioFilterTotal, frames: u64) -> String {
    format!(
        ",\"audio_filter_ns\":{},\"audio_filter_max_ns\":{},\"audio_filter_calls\":{}",
        f.ns.checked_div(frames).unwrap_or(0),
        f.max_ns,
        f.calls
    )
}

/// The audio queue fields (#5996), in ns: a source's average and highest
/// buffered audio, a plugin's highest only, and both the buffering added,
/// the audio dropped and the restarts.
fn audio_json(a: &AudioTotal, source: bool) -> String {
    let avg = if source {
        format!(
            ",\"audio_queued_avg_ns\":{}",
            a.queued_sum.checked_div(a.frames).unwrap_or(0)
        )
    } else {
        String::new()
    };
    format!(
        "{avg},\"audio_queued_max_ns\":{},\"audio_buffering_added_ns\":{},\"audio_dropped_ns\":{},\"audio_restarts\":{}",
        a.queued_max, a.buffering_added, a.dropped, a.restarts
    )
}

/// A plugin's frame queue fields (#5992): its sources' highest queue and
/// their dropped and refused frames.
fn plugin_queue_json(q: &QueueTotal) -> String {
    format!(
        ",\"queue_max\":{},\"dropped_frames\":{},\"refused_frames\":{}",
        q.queued_max, q.dropped, q.refused
    )
}

/// A source's frame queue fields (#5992). The average queue and the rates
/// are integer thousandths, so Rust and the C give the same text: frames
/// per second over the source's collected frames at the run's frame rate.
fn source_queue_json(q: &QueueTotal, fps_num: u64, fps_den: u64) -> String {
    let milli = |count: u64| {
        let per = fps_den.wrapping_mul(q.frames);
        if per == 0 {
            0
        } else {
            mul_div64(count.wrapping_mul(1000), fps_num, per)
        }
    };
    format!(
        ",\"queue_avg_milli\":{},\"queue_max\":{},\"dropped_frames\":{},\"refused_frames\":{},\"input_fps_milli\":{},\"rendered_fps_milli\":{}",
        q.queued_sum
            .wrapping_mul(1000)
            .checked_div(q.frames)
            .unwrap_or(0),
        q.queued_max,
        q.dropped,
        q.refused,
        milli(q.received),
        milli(q.rendered)
    )
}

/// The GPU fields of a results row (#5957): averaged over the frames with
/// a GPU value, and only on a row that has one.
fn gpu_json(frames: u64, sum: u64, max: u64) -> String {
    match sum.checked_div(frames) {
        Some(avg) => format!(",\"gpu_render_avg_ns\":{avg},\"gpu_render_max_ns\":{max}"),
        None => String::new(),
    }
}

/// Reads the timers of the frame being collected and works out each pass's
/// GPU self time (#5957): its timer minus the timers of the passes drawn
/// directly inside it, clamped at 0, and no value when it or one of them
/// has none. Fills `gpu_sources` and clears the frame's table. Nothing is
/// read when the frame's GPU data is not valid (no range, disjoint).
fn gpu_self_times<H: Host>(graphics: &mut Graphics, valid: bool, frequency: u64, host: &H) {
    let idx = graphics.pass_idx.wrapping_add(1) % FRAME_BUFFER_SIZE;
    let sources = &mut graphics.gpu_sources;
    sources.clear();
    let Some(table) = graphics.gpu_passes.get_mut(idx) else {
        return;
    };
    if valid {
        for pass in table.iter_mut() {
            pass.ns = if pass.dropped {
                None
            } else {
                host.timer_get_data(pass.timer)
                    .map(|ticks| ticks_to_ns(ticks, frequency))
            };
        }
        for i in 0..table.len() {
            let Some(&GpuPass { parent, ns, .. }) = table.get(i) else {
                continue;
            };
            if let Some(outer) = parent.and_then(|p| table.get_mut(p)) {
                match ns {
                    Some(ns) => outer.inner_ns = outer.inner_ns.wrapping_add(ns),
                    None => outer.inner_missing = true,
                }
            }
        }
        for pass in table.iter().filter(|pass| !pass.dropped) {
            let ns = pass
                .ns
                .filter(|_| !pass.inner_missing)
                .map(|ns| ns.saturating_sub(pass.inner_ns));
            sources.push(SourceGpu {
                source: pass.source,
                ns,
            });
        }
        sources.sort_by_key(|s| s.source);
        sources.dedup_by(|later, kept| {
            if later.source != kept.source {
                return false;
            }
            kept.ns = kept.ns.zip(later.ns).map(|(a, b)| a.wrapping_add(b));
            true
        });
    }
    table.clear();
}

/// The GPU self time of a collected source (#5957): the sum over its passes
/// with a timer; 0 when it was not drawn; `None` when one pass has no value
/// or a pass of it had no timer.
fn source_gpu(sources: &[SourceGpu], source: Handle, sample: &FrameSample) -> Option<u64> {
    match sources.binary_search_by_key(&source, |s| s.source) {
        Ok(i) => sources.get(i).and_then(|s| s.ns),
        Err(_) if sample.render_cpu.is_empty() => Some(0),
        Err(_) => None,
    }
}

/// A collected frame's tick time and its self time summed over the passes:
/// what the late line and the totals use.
fn sample_times(sample: &FrameSample) -> [u64; 2] {
    let render = sample
        .render_self
        .iter()
        .fold(0u64, |acc, &v| acc.wrapping_add(v));
    [sample.tick, render]
}

/// What a collection takes from one source's sample: its tick and render
/// self time, whether it was late (#5936), its GPU self time (#5957) and
/// its frame queue (#5992).
#[derive(Debug, Clone, Copy)]
struct Collected {
    times: [u64; 2],
    late: bool,
    gpu: Option<u64>,
    queue: Option<QueueFrame>,
    audio: Option<AudioFrame>,
    audio_filter: Option<AudioFilterFrame>,
}

/// Adds one source's collected frame to the session's and the active run's
/// totals (#5936, #5939).
fn add_to_totals(
    totals: &mut Totals,
    run: &mut Run,
    source: Handle,
    samples: &SourceSamples,
    c: Collected,
) {
    let [tick, render] = c.times;
    totals.add(samples.plugin_slot, tick, render, c.late, c.gpu);
    totals.add_queue(samples.plugin_slot, c.queue);
    totals.add_audio(samples.plugin_slot, c.audio);
    totals.add_audio_filter(samples.plugin_slot, c.audio_filter);
    if run.active {
        // GPU time only in a run with GPU timing: after a GPU run, timing
        // ends a collection late, and that one counts for the next run.
        let gpu = c.gpu.filter(|_| run.gpu);
        let slot = run.plugin(totals, samples.plugin_slot);
        run.plugins.add(slot, tick, render, c.late, gpu);
        run.plugins.add_queue(slot, c.queue);
        run.plugins.add_audio(slot, c.audio);
        run.plugins.add_audio_filter(slot, c.audio_filter);
        let idx = run.source(source, &samples.label);
        run.add_source(idx, tick, render, c.late, gpu);
        run.add_source_queue(idx, c.queue);
        run.add_source_audio(idx, c.audio);
        run.add_source_audio_filter(idx, c.audio_filter);
    }
}

/// One collected frame of a filter's audio filter time (#6015): the ns and
/// the calls since the frame before, and the slowest call since the read
/// before.
#[derive(Debug, Clone, Copy)]
struct AudioFilterFrame {
    ns: u64,
    calls: u64,
    max_ns: u64,
}

/// The audio filter frame of a collected sample: the differences to
/// `last`, which it then replaces. The totals wrap at 2^32. `None` for a
/// source that is not a filter with `filter_audio`.
fn filter_frame(
    last: &mut Option<AudioFilterCounters>,
    now: Option<AudioFilterCounters>,
) -> Option<AudioFilterFrame> {
    let counters = now?;
    let before = last.unwrap_or(counters);
    *last = Some(counters);
    Some(AudioFilterFrame {
        ns: u64::from(counters.ns.wrapping_sub(before.ns)),
        calls: u64::from(counters.calls.wrapping_sub(before.calls)),
        max_ns: u64::from(counters.max_ns),
    })
}

/// Adds one collected frame to a filter's or a plugin's audio filter time
/// (#6015): the ns and the calls summed, the slowest call.
fn add_audio_filter(total: &mut AudioFilterTotal, f: AudioFilterFrame) {
    total.ns = total.ns.wrapping_add(f.ns);
    total.calls = total.calls.wrapping_add(f.calls);
    total.max_ns = total.max_ns.max(f.max_ns);
}

/// One collected frame of a source's audio queue (#5996), in ns: the audio
/// buffered, and the buffering added, the audio dropped and the restarts
/// since the frame before.
#[derive(Debug, Clone, Copy)]
struct AudioFrame {
    queued: u64,
    buffering_added: u64,
    dropped: u64,
    restarts: u64,
}

/// The audio frame of a collected sample: the differences to `last`, which
/// it then replaces, at the sample rate. The totals wrap at 2^32. `None`
/// for a source without audio.
fn audio_frame(last: &mut Option<AudioCounters>, now: Option<AudioCounters>) -> Option<AudioFrame> {
    let counters = now?;
    let before = last.unwrap_or(counters);
    *last = Some(counters);
    let rate = u64::from(counters.sample_rate);
    let ns = |frames: u32| mul_div64(u64::from(frames), 1_000_000_000, rate);
    Some(AudioFrame {
        queued: ns(counters.queued),
        buffering_added: u64::from(counters.buffering_ms.wrapping_sub(before.buffering_ms))
            .wrapping_mul(1_000_000),
        dropped: ns(counters.dropped.wrapping_sub(before.dropped)),
        restarts: u64::from(counters.restarts.wrapping_sub(before.restarts)),
    })
}

/// One collected frame of an async video source's frame queue (#5992):
/// the frames queued, and the frames output, drawn, dropped and refused
/// since the frame before.
#[derive(Debug, Clone, Copy)]
struct QueueFrame {
    queued: u64,
    received: u64,
    rendered: u64,
    dropped: u64,
    refused: u64,
}

/// The queue frame of a collected sample: the differences to `last`,
/// which it then replaces. The totals wrap at 2^32. `None` for a source
/// without a frame queue.
fn queue_frame(
    last: &mut Option<(AsyncCounters, u64)>,
    now: Option<(AsyncCounters, u64)>,
) -> Option<QueueFrame> {
    let (counters, drawn) = now?;
    let (before, drawn_before) = last.unwrap_or((counters, drawn));
    *last = Some((counters, drawn));
    Some(QueueFrame {
        queued: u64::from(counters.queued),
        received: u64::from(counters.received.wrapping_sub(before.received)),
        rendered: u64::from(drawn != drawn_before),
        dropped: u64::from(counters.dropped.wrapping_sub(before.dropped)),
        refused: u64::from(counters.refused.wrapping_sub(before.refused)),
    })
}

/// Ends a collection's totals; true when it ends a timed run.
fn end_totals_frame(totals: &mut Totals, run: &mut Run, collected_any: bool) -> bool {
    totals.end_frame(collected_any);
    if !run.active {
        return false;
    }
    run.plugins.end_frame(collected_any);
    if run.target != 0 && run.plugins.frames >= run.target {
        run.active = false;
        return true;
    }
    false
}

/// A source's running totals in a run and the name it was profiled with.
#[derive(Debug, Clone, Default)]
struct RunSource {
    total: SourceTotal,
}

/// The active or last run (#5939): its own plugin totals, slot for slot
/// beside the session's, and each source's totals.
#[derive(Debug, Default)]
struct Run {
    active: bool,
    gpu: bool,
    /// Profiled frames that end a timed run; 0 runs until stopped.
    target: u64,
    /// The frame rate at the start (#5992).
    fps_num: u64,
    fps_den: u64,
    plugins: Totals,
    sources: Vec<RunSource>,
    /// The run slot of each source that has samples and is not removed.
    by_handle: BTreeMap<Handle, usize>,
    /// The encoders with calls in the run (#6046).
    encoders: RunCalls,
    /// The outputs with data calls in the run (#6057).
    outputs: RunCalls,
    /// The objects with settings calls in the run (#6085), and the row of
    /// each by kind, name and plugin.
    settings: Vec<SettingsTotal>,
    settings_by_key: BTreeMap<(SettingsObject, String, String), usize>,
}

impl Run {
    /// The run's plugin slot of a session slot.
    fn plugin(&mut self, session: &Totals, slot: usize) -> usize {
        while self.plugins.slots.len() < session.slots.len() {
            let idx = self.plugins.slots.len();
            self.plugins.slots.push(PluginSlot {
                total: PluginTotal {
                    plugin: session.slots[idx].total.plugin.clone(),
                    ..PluginTotal::default()
                },
                ..PluginSlot::default()
            });
        }
        slot
    }

    /// The run slot of a source, created at its first collected sample.
    fn source(&mut self, source: Handle, label: &SourceLabel) -> usize {
        if let Some(&idx) = self.by_handle.get(&source) {
            return idx;
        }
        self.sources.push(RunSource {
            total: SourceTotal {
                name: label.name.clone(),
                plugin: label.plugin.as_deref().unwrap_or("core").to_owned(),
                ..SourceTotal::default()
            },
        });
        let idx = self.sources.len() - 1;
        self.by_handle.insert(source, idx);
        idx
    }

    /// Adds one settings call to the row of its object (#6085), created at
    /// its first call in the run.
    fn add_settings(
        &mut self,
        object: SettingsObject,
        label: &SourceLabel,
        call: SettingsCall,
        ns: u64,
    ) {
        let plugin = label.plugin.as_deref().unwrap_or("core");
        let key = (object, label.name.clone(), plugin.to_owned());
        let idx = *self.settings_by_key.entry(key).or_insert_with(|| {
            self.settings.push(SettingsTotal {
                name: label.name.clone(),
                plugin: plugin.to_owned(),
                object,
                ..SettingsTotal::default()
            });
            self.settings.len() - 1
        });
        if let Some(row) = self.settings.get_mut(idx) {
            let total = match call {
                SettingsCall::Update => &mut row.update,
                SettingsCall::Properties => &mut row.properties,
            };
            add_settings_call(total, ns);
        }
    }

    /// The run rows of a list of counted calls.
    fn calls(&mut self, kind: CallKind) -> &mut RunCalls {
        match kind {
            CallKind::Encoder => &mut self.encoders,
            CallKind::Output => &mut self.outputs,
        }
    }

    fn add_source(&mut self, idx: usize, tick: u64, render: u64, late: bool, gpu: Option<u64>) {
        if let Some(s) = self.sources.get_mut(idx) {
            let t = &mut s.total;
            t.tick_sum = t.tick_sum.wrapping_add(tick);
            t.render_sum = t.render_sum.wrapping_add(render);
            t.render_max = t.render_max.max(render);
            if late {
                t.late_frames = t.late_frames.wrapping_add(1);
            }
            if let Some(gpu) = gpu {
                t.gpu_frames = t.gpu_frames.wrapping_add(1);
                t.gpu_sum = t.gpu_sum.wrapping_add(gpu);
                t.gpu_max = t.gpu_max.max(gpu);
            }
        }
    }

    fn add_source_queue(&mut self, idx: usize, queue: Option<QueueFrame>) {
        if let (Some(s), Some(q)) = (self.sources.get_mut(idx), queue) {
            let total = s.total.queue.get_or_insert_with(QueueTotal::default);
            total.frames = total.frames.wrapping_add(1);
            total.queued_sum = total.queued_sum.wrapping_add(q.queued);
            total.queued_max = total.queued_max.max(q.queued);
            total.received = total.received.wrapping_add(q.received);
            total.rendered = total.rendered.wrapping_add(q.rendered);
            total.dropped = total.dropped.wrapping_add(q.dropped);
            total.refused = total.refused.wrapping_add(q.refused);
        }
    }

    fn add_source_audio_filter(&mut self, idx: usize, filter: Option<AudioFilterFrame>) {
        if let (Some(s), Some(f)) = (self.sources.get_mut(idx), filter) {
            add_audio_filter(
                s.total
                    .audio_filter
                    .get_or_insert_with(AudioFilterTotal::default),
                f,
            );
        }
    }

    fn add_source_audio(&mut self, idx: usize, audio: Option<AudioFrame>) {
        if let (Some(s), Some(a)) = (self.sources.get_mut(idx), audio) {
            let total = s.total.audio.get_or_insert_with(AudioTotal::default);
            total.frames = total.frames.wrapping_add(1);
            total.queued_sum = total.queued_sum.wrapping_add(a.queued);
            total.queued_max = total.queued_max.max(a.queued);
            total.buffering_added = total.buffering_added.wrapping_add(a.buffering_added);
            total.dropped = total.dropped.wrapping_add(a.dropped);
            total.restarts = total.restarts.wrapping_add(a.restarts);
        }
    }

    fn results(&self) -> RunResults {
        let (frames, plugins) = self.plugins.sorted();
        let mut sources: Vec<SourceTotal> = self.sources.iter().map(|s| s.total.clone()).collect();
        sources.sort_by(|a, b| {
            b.render_sum
                .cmp(&a.render_sum)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.plugin.cmp(&b.plugin))
        });
        RunResults {
            active: self.active,
            frames,
            plugins,
            sources,
            encoders: self
                .encoders
                .sorted()
                .into_iter()
                .map(|c| EncoderTotal {
                    name: c.name,
                    plugin: c.plugin,
                    video: c.flag,
                    encode: c.total,
                    removed: c.removed,
                })
                .collect(),
            outputs: self
                .outputs
                .sorted()
                .into_iter()
                .map(|c| OutputTotal {
                    name: c.name,
                    plugin: c.plugin,
                    encoded: c.flag,
                    output: c.total,
                    removed: c.removed,
                })
                .collect(),
            settings: {
                let mut rows = self.settings.clone();
                rows.sort_by(|a, b| {
                    let time = |s: &SettingsTotal| s.update.ns.wrapping_add(s.properties.ns);
                    time(b)
                        .cmp(&time(a))
                        .then_with(|| a.name.cmp(&b.name))
                        .then_with(|| a.plugin.cmp(&b.plugin))
                        .then_with(|| a.object.cmp(&b.object))
                });
                rows
            },
            gpu_memory: Vec::new(),
            fps_num: self.fps_num,
            fps_den: self.fps_den,
        }
    }
}

/// One plugin's totals over the profiled frames (#5936): the self time of
/// its sources' render passes and their tick times, summed over the
/// frames, the highest render sum of one frame, and the frames in which
/// one of its sources was over one frame in its tick or render.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginTotal {
    /// `mod_name` of the module, `core` for a type libobs registers.
    pub plugin: String,
    pub render_sum: u64,
    pub render_max: u64,
    pub tick_sum: u64,
    pub late_frames: u64,
    /// GPU self time (#5957): the frames with a GPU value, their sum and
    /// the highest one, in ns. A frame counts only when every render pass
    /// counted has timer data and so do the passes drawn inside it.
    pub gpu_frames: u64,
    pub gpu_sum: u64,
    pub gpu_max: u64,
    /// The frame queue (#5992); `None` without an async video source.
    pub queue: Option<QueueTotal>,
    /// The audio queue (#5996); `None` without a source with audio.
    pub audio: Option<AudioTotal>,
    /// The time in `filter_audio` (#6015); `None` without a filter with
    /// `filter_audio`.
    pub audio_filter: Option<AudioFilterTotal>,
    /// The time in its encoders' encode calls (#6046); `None` without an
    /// encoder call.
    pub encode: Option<EncodeTotal>,
    /// The time in its outputs' data calls (#6057); `None` without an
    /// output call.
    pub output: Option<EncodeTotal>,
    /// The time in its objects' `update` calls (#6085); `None` without
    /// a call.
    pub update: Option<EncodeTotal>,
    /// The time in its objects' `get_properties` calls (#6085); `None`
    /// without a call.
    pub properties: Option<EncodeTotal>,
    /// The GPU memory of its sources (#6087), or of libobs itself for
    /// `core`; `None` without a GPU resource.
    pub gpu_memory: Option<GpuMemoryTotal>,
}

/// The settings part of a totals line (#6085): calls and the slowest call,
/// not per frame; each callback only when it had calls.
fn settings_part(total: &PluginTotal) -> String {
    let parts: Vec<String> = [("update", total.update), ("properties", total.properties)]
        .into_iter()
        .filter_map(|(what, t)| {
            t.filter(|t| t.calls != 0).map(|t| {
                let hundredths = t.max_ns / 10_000;
                format!(
                    "{what} {} call{}, max {}.{:02} ms",
                    t.calls,
                    if t.calls == 1 { "" } else { "s" },
                    hundredths / 100,
                    hundredths % 100
                )
            })
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(", settings: {}", parts.join("; "))
    }
}

/// The GPU memory part of a totals line (#6087): the session peak, and
/// the resources of the plugin's sources that are still alive. libobs'
/// own (`core`) are freed later in shutdown and not reported. MB is
/// 1,000,000 bytes, two decimals, rounded down.
fn gpu_memory_part(total: &PluginTotal) -> String {
    let Some(m) = total.gpu_memory else {
        return String::new();
    };
    let mb = |bytes: u64| {
        let hundredths = bytes / 10_000;
        format!("{}.{:02} MB", hundredths / 100, hundredths % 100)
    };
    let leaked = if total.plugin != "core" && m.resources != 0 {
        format!(
            ", {} resource{} ({}) not freed",
            m.resources,
            if m.resources == 1 { "" } else { "s" },
            mb(m.bytes)
        )
    } else {
        String::new()
    };
    format!(", gpu memory: peak {}{leaked}", mb(m.peak_bytes))
}

/// The block [`SourceProfiler::free`] writes at `obs_shutdown()`: a header
/// and one line per plugin, in the order given, times per frame in
/// milliseconds with two decimals, rounded down. No lines without frames.
pub fn totals_lines(frames: u64, totals: &[PluginTotal]) -> Vec<String> {
    if frames == 0 {
        return Vec::new();
    }
    let ms = |ns: u64| {
        let hundredths = ns / 10_000;
        format!("{}.{:02}", hundredths / 100, hundredths % 100)
    };
    let plural = |n: u64| if n == 1 { "" } else { "s" };
    let any_gpu = totals.iter().any(|t| t.gpu_frames != 0);
    let mut lines = Vec::with_capacity(totals.len() + 1);
    lines.push(format!(
        "Source profiler: plugin totals over {frames} profiled frame{} (CPU time{})",
        plural(frames),
        if any_gpu {
            ", GPU time where measured"
        } else {
            ""
        }
    ));
    for total in totals {
        // GPU self time (#5957), over the frames that have a value.
        let gpu = total
            .gpu_sum
            .checked_div(total.gpu_frames)
            .map_or_else(String::new, |avg| {
                format!(
                    ", gpu render {} ms per frame (max {} ms) over {} frame{}",
                    ms(avg),
                    ms(total.gpu_max),
                    total.gpu_frames,
                    plural(total.gpu_frames)
                )
            });
        // The frame queue (#5992), when a frame was dropped or refused.
        let queue = total
            .queue
            .filter(|q| q.dropped != 0 || q.refused != 0)
            .map_or_else(String::new, |q| {
                format!(", {} dropped and {} refused frames", q.dropped, q.refused)
            });
        // The audio queue (#5996), when buffering was added, audio dropped
        // or restarted.
        let audio = total
            .audio
            .filter(|a| a.buffering_added != 0 || a.dropped != 0 || a.restarts != 0)
            .map_or_else(String::new, |a| {
                format!(
                    ", audio: {} ms buffering added, {} ms dropped, {} restart{}",
                    ms(a.buffering_added),
                    ms(a.dropped),
                    a.restarts,
                    plural(a.restarts)
                )
            });
        // The audio filter time (#6015), when a filter had calls.
        let filters = total
            .audio_filter
            .filter(|f| f.calls != 0)
            .map_or_else(String::new, |f| {
                format!(
                    ", audio filters: {} ms per frame (max {} ms)",
                    ms(f.ns / frames),
                    ms(f.max_ns)
                )
            });
        // The encoder time (#6046), when an encoder had calls.
        let encoders = total
            .encode
            .filter(|e| e.calls != 0)
            .map_or_else(String::new, |e| {
                format!(
                    ", encoders: {} ms per frame (max {} ms)",
                    ms(e.ns / frames),
                    ms(e.max_ns)
                )
            });
        // The output time (#6057), when an output had calls.
        let outputs = total
            .output
            .filter(|o| o.calls != 0)
            .map_or_else(String::new, |o| {
                format!(
                    ", outputs: {} ms per frame (max {} ms)",
                    ms(o.ns / frames),
                    ms(o.max_ns)
                )
            });
        let settings = settings_part(total);
        let gpu_memory = gpu_memory_part(total);
        lines.push(format!(
            "  {}: render {} ms per frame (max {} ms){gpu}, tick {} ms per frame, {} late frame{}{queue}{audio}{filters}{encoders}{outputs}{settings}{gpu_memory}",
            total.plugin,
            ms(total.render_sum / frames),
            ms(total.render_max),
            ms(total.tick_sum / frames),
            total.late_frames,
            if total.late_frames == 1 { "" } else { "s" },
        ));
    }
    lines
}

/// A plugin's running totals and the sums of the frame being collected.
#[derive(Debug, Clone, Default)]
struct PluginSlot {
    total: PluginTotal,
    /// A sample of the plugin was collected: it gets a line.
    seen: bool,
    frame_render: u64,
    frame_late: bool,
    /// The GPU self time of the frame being collected (#5957): its sum, a
    /// collected source of the plugin, and a source without a value.
    frame_gpu: u64,
    frame_any: bool,
    frame_gpu_missing: bool,
}

/// The totals of every plugin since the start or the last
/// [`SourceProfiler::free`] (#5936). A reset or a disable drops the
/// samples and entries, not these.
#[derive(Debug, Default)]
struct Totals {
    frames: u64,
    slots: Vec<PluginSlot>,
}

impl Totals {
    /// The slot of a source's plugin, found once when its samples are
    /// created, so a collection allocates nothing.
    fn slot(&mut self, label: &SourceLabel) -> usize {
        let plugin = label.plugin.as_deref().unwrap_or("core");
        if let Some(idx) = self.slots.iter().position(|s| s.total.plugin == plugin) {
            return idx;
        }
        self.slots.push(PluginSlot {
            total: PluginTotal {
                plugin: plugin.to_owned(),
                ..PluginTotal::default()
            },
            ..PluginSlot::default()
        });
        self.slots.len() - 1
    }

    /// Adds one source's collected frame to its plugin.
    fn add(&mut self, slot: usize, tick: u64, render: u64, late: bool, gpu: Option<u64>) {
        if let Some(s) = self.slots.get_mut(slot) {
            s.seen = true;
            s.frame_any = true;
            match gpu {
                Some(gpu) => s.frame_gpu = s.frame_gpu.wrapping_add(gpu),
                None => s.frame_gpu_missing = true,
            }
            s.total.tick_sum = s.total.tick_sum.wrapping_add(tick);
            s.total.render_sum = s.total.render_sum.wrapping_add(render);
            s.frame_render = s.frame_render.wrapping_add(render);
            s.frame_late |= late;
        }
    }

    /// Adds one collected frame of a source's frame queue to its plugin
    /// (#5992): the highest queue, and the dropped and refused frames.
    fn add_queue(&mut self, slot: usize, queue: Option<QueueFrame>) {
        if let (Some(s), Some(q)) = (self.slots.get_mut(slot), queue) {
            let total = s.total.queue.get_or_insert_with(QueueTotal::default);
            total.queued_max = total.queued_max.max(q.queued);
            total.dropped = total.dropped.wrapping_add(q.dropped);
            total.refused = total.refused.wrapping_add(q.refused);
        }
    }

    /// Adds one collected frame of a filter's audio filter time to its
    /// plugin (#6015).
    fn add_audio_filter(&mut self, slot: usize, filter: Option<AudioFilterFrame>) {
        if let (Some(s), Some(f)) = (self.slots.get_mut(slot), filter) {
            add_audio_filter(
                s.total
                    .audio_filter
                    .get_or_insert_with(AudioFilterTotal::default),
                f,
            );
        }
    }

    /// Adds one collection's time of an object of a list of counted calls
    /// (an encoder, #6046) to its plugin: the plugin gets a line, also
    /// without sources.
    fn add_calls(&mut self, slot: usize, kind: CallKind, f: CallFrame) {
        if let Some(s) = self.slots.get_mut(slot) {
            s.seen = true;
            add_calls(
                kind.plugin_total(&mut s.total)
                    .get_or_insert_with(EncodeTotal::default),
                f,
            );
        }
    }

    /// Adds one settings call to its plugin (#6085): the plugin gets a
    /// line, also without sources.
    fn add_settings(&mut self, slot: usize, call: SettingsCall, ns: u64) {
        if let Some(s) = self.slots.get_mut(slot) {
            s.seen = true;
            add_settings_call(
                settings_total(&mut s.total, call).get_or_insert_with(EncodeTotal::default),
                ns,
            );
        }
    }

    /// Adds one collected frame of a source's audio queue to its plugin
    /// (#5996): the highest buffered audio, and the rest summed.
    fn add_audio(&mut self, slot: usize, audio: Option<AudioFrame>) {
        if let (Some(s), Some(a)) = (self.slots.get_mut(slot), audio) {
            let total = s.total.audio.get_or_insert_with(AudioTotal::default);
            total.queued_max = total.queued_max.max(a.queued);
            total.buffering_added = total.buffering_added.wrapping_add(a.buffering_added);
            total.dropped = total.dropped.wrapping_add(a.dropped);
            total.restarts = total.restarts.wrapping_add(a.restarts);
        }
    }

    /// Ends a collection: a frame when any sample was collected.
    fn end_frame(&mut self, collected_any: bool) {
        if collected_any {
            self.frames = self.frames.wrapping_add(1);
        }
        for s in &mut self.slots {
            s.total.render_max = s.total.render_max.max(s.frame_render);
            if s.frame_late {
                s.total.late_frames = s.total.late_frames.wrapping_add(1);
            }
            if s.frame_any && !s.frame_gpu_missing {
                let t = &mut s.total;
                t.gpu_frames = t.gpu_frames.wrapping_add(1);
                t.gpu_sum = t.gpu_sum.wrapping_add(s.frame_gpu);
                t.gpu_max = t.gpu_max.max(s.frame_gpu);
            }
            s.frame_render = 0;
            s.frame_late = false;
            s.frame_gpu = 0;
            s.frame_any = false;
            s.frame_gpu_missing = false;
        }
    }

    /// The frames and the totals of the plugins with a collected sample,
    /// highest render sum first, then by name.
    fn sorted(&self) -> (u64, Vec<PluginTotal>) {
        let mut totals: Vec<PluginTotal> = self
            .slots
            .iter()
            .filter(|s| s.seen)
            .map(|s| s.total.clone())
            .collect();
        totals.sort_by(|a, b| {
            b.render_sum
                .cmp(&a.render_sum)
                .then_with(|| a.plugin.cmp(&b.plugin))
        });
        (self.frames, totals)
    }
}

/// Seconds between two lines about the same source and phase (#5903).
pub const LATE_WINDOW_SECONDS: u64 = 60;

/// What a [`late_line`] names: the source and its plugin, the module file
/// name without the extension (`mod_name`). `None` is a type libobs itself
/// registers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceLabel {
    pub name: String,
    pub plugin: Option<String>,
}

/// The line for a source that took longer than one frame in `phase`
/// (`video_tick` or `video_render`), times in ns, printed in tenths of a
/// millisecond rounded down. `missed` counts the frames over the limit
/// since the last line, which the rate limit did not write.
pub fn late_line(label: &SourceLabel, phase: &str, ns: u64, limit_ns: u64, missed: u64) -> String {
    let (took, limit) = (ns / 100_000, limit_ns / 100_000);
    let mut line = format!(
        "Source '{}' (plugin: {}) took {}.{} ms in {phase} (limit {}.{} ms)",
        label.name,
        label.plugin.as_deref().unwrap_or("core"),
        took / 10,
        took % 10,
        limit / 10,
        limit % 10,
    );
    match missed {
        0 => {}
        1 => line.push_str(" (1 more time since the last line)"),
        n => line.push_str(&format!(" ({n} more times since the last line)")),
    }
    line
}

/// The rate limit of one source and phase: the collection that wrote the
/// last line, and the frames over the limit since then.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LateState {
    pub last: Option<u64>,
    pub missed: u64,
}

impl LateState {
    /// A frame over the limit at collection `frame`: the count to write
    /// with the line, or `None` inside the window of the last line.
    fn note(&mut self, frame: u64, window: u64) -> Option<u64> {
        match self.last {
            Some(last) if frame.wrapping_sub(last) < window => {
                self.missed = self.missed.wrapping_add(1);
                None
            }
            _ => {
                self.last = Some(frame);
                Some(std::mem::take(&mut self.missed))
            }
        }
    }
}

/// The phases a [`late_line`] names, in the order of [`SourceSamples::late`].
const LATE_PHASES: [&str; 2] = ["video_tick", "video_render"];

/// `struct ucirclebuf`: the most recent `capacity` values; older ones are
/// overwritten. [`CircleBuf::values`] is the storage order, as the C walks
/// `array[0..num]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CircleBuf {
    idx: usize,
    capacity: usize,
    values: Vec<u64>,
}

impl CircleBuf {
    /// `ucirclebuf_init`.
    pub fn new(capacity: usize) -> Self {
        Self {
            idx: 0,
            capacity,
            values: Vec::with_capacity(capacity),
        }
    }

    /// `ucirclebuf_push`. Capacity 0 drops the value (the C divides by
    /// zero).
    pub fn push(&mut self, value: u64) {
        if self.capacity == 0 {
            return;
        }
        if self.values.len() == self.capacity {
            self.idx %= self.capacity;
            if let Some(slot) = self.values.get_mut(self.idx) {
                *slot = value;
            }
        } else {
            self.values.push(value);
        }
        self.idx = self.idx.wrapping_add(1);
    }

    /// `array[0..num]`.
    pub fn values(&self) -> &[u64] {
        &self.values
    }

    /// The next write position before wrapping (`idx`).
    pub fn idx(&self) -> usize {
        self.idx
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// `num`.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// `profiler_result_t`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ProfilerResult {
    pub tick_avg: u64,
    pub tick_max: u64,
    pub render_avg: u64,
    pub render_max: u64,
    pub render_gpu_avg: u64,
    pub render_gpu_max: u64,
    pub render_sum: u64,
    pub render_gpu_sum: u64,
    pub async_input: f64,
    pub async_rendered: f64,
    pub async_input_best: u64,
    pub async_input_worst: u64,
    pub async_rendered_best: u64,
    pub async_rendered_worst: u64,
}

/// Self time of a source's render passes (#5890): each pass's time minus
/// the inclusive time of the sources rendered inside it, in ns. Like
/// `render_avg`, `render_max` and `render_sum`: the first pass of each
/// frame's average and maximum, and the average per-frame sum of passes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SelfTime {
    pub avg: u64,
    pub max: u64,
    pub sum: u64,
}

/// Average and maximum of `values` (`calculate_tick`): `None` for no
/// values. The sum wraps like the C's.
pub fn average_max(values: &[u64]) -> Option<(u64, u64)> {
    let count = u64::try_from(values.len()).ok().filter(|&n| n != 0)?;
    let mut sum = 0u64;
    let mut max = 0u64;
    for &v in values {
        max = max.max(v);
        sum = sum.wrapping_add(v);
    }
    Some((sum.checked_div(count)?, max))
}

/// `calculate_tick`: writes `tick_avg` and `tick_max`.
pub fn calculate_tick(ticks: &[u64], result: &mut ProfilerResult) {
    if let Some((avg, max)) = average_max(ticks) {
        result.tick_avg = avg;
        result.tick_max = max;
    }
}

/// The average, maximum and average sum of a first-pass ring and its
/// sum-of-passes ring, walked to the length of the first (the C indexes
/// the sum ring by the first ring's `num`; both are pushed together).
fn render_stats(first: &[u64], sums: &[u64]) -> Option<(u64, u64, u64)> {
    let count = u64::try_from(first.len()).ok().filter(|&n| n != 0)?;
    let mut sum = 0u64;
    let mut sum_sum = 0u64;
    let mut max = 0u64;
    for (i, &v) in first.iter().enumerate() {
        max = max.max(v);
        sum = sum.wrapping_add(v);
        sum_sum = sum_sum.wrapping_add(sums.get(i).copied().unwrap_or(0));
    }
    Some((sum.checked_div(count)?, max, sum_sum.checked_div(count)?))
}

/// `calculate_render`: the CPU fields, and the GPU fields when `gpu` is
/// given (GPU timing enabled).
pub fn calculate_render(
    cpu: &[u64],
    cpu_sum: &[u64],
    gpu: Option<(&[u64], &[u64])>,
    result: &mut ProfilerResult,
) {
    if let Some((avg, max, sum)) = render_stats(cpu, cpu_sum) {
        result.render_avg = avg;
        result.render_max = max;
        result.render_sum = sum;
    }
    if let Some((avg, max, sum)) = gpu.and_then(|(first, sums)| render_stats(first, sums)) {
        result.render_gpu_avg = avg;
        result.render_gpu_max = max;
        result.render_gpu_sum = sum;
    }
}

/// What `calculate_fps` reports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FpsStats {
    pub fps: f64,
    pub best: u64,
    pub worst: u64,
}

/// `calculate_fps` over timestamps in storage order: each timestamp's
/// delta to the one stored before it (the first to the last), skipping
/// zero or non-increasing pairs and stopping at the first zero timestamp.
/// `None` (the C writes nothing) when no delta counted or they sum to 0.
pub fn calculate_fps(frames: &[u64]) -> Option<FpsStats> {
    let last = frames.len().checked_sub(1)?;
    let mut deltas = 0u64;
    let mut delta_sum = 0u64;
    let mut best = 0u64;
    let mut worst = 0u64;
    for (idx, &ts) in frames.iter().enumerate() {
        if ts == 0 {
            break;
        }
        let prev_idx = idx.checked_sub(1).unwrap_or(last);
        let prev_ts = frames.get(prev_idx).copied().unwrap_or(0);
        if prev_ts == 0 || prev_ts >= ts {
            continue;
        }
        let delta = ts.wrapping_sub(prev_ts);
        if delta < best || best == 0 {
            best = delta;
        }
        worst = worst.max(delta);
        delta_sum = delta_sum.wrapping_add(delta);
        deltas = deltas.wrapping_add(1);
    }
    if deltas == 0 || delta_sum == 0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let fps = 1.0e9 / (delta_sum as f64 / deltas as f64);
    Some(FpsStats { fps, best, worst })
}

/// `struct frame_sample`: one frame of one source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameSample {
    /// Tick time; 0 is "no data yet".
    pub tick: u64,
    /// CPU time of each render pass.
    pub render_cpu: Vec<u64>,
    /// GPU timer of each render pass.
    pub render_timers: Vec<Handle>,
    /// Self time of each render pass: its CPU time minus the sources
    /// rendered inside it (#5890).
    pub render_self: Vec<u64>,
    /// An async video source's frame queue counters after this frame's
    /// tick, with its last drawn frame's timestamp (#5992).
    pub queue: Option<(AsyncCounters, u64)>,
    /// A source with audio's audio counters after this frame's tick
    /// (#5996).
    pub audio: Option<AudioCounters>,
    /// A filter with `filter_audio`'s audio filter counters after this
    /// frame's tick (#6015).
    pub audio_filter: Option<AudioFilterCounters>,
}

impl FrameSample {
    fn new() -> Self {
        Self {
            tick: 0,
            render_cpu: Vec::with_capacity(RENDER_TIMES_RESERVATION),
            render_timers: Vec::with_capacity(RENDER_TIMES_RESERVATION),
            render_self: Vec::with_capacity(RENDER_TIMES_RESERVATION),
            queue: None,
            audio: None,
            audio_filter: None,
        }
    }
}

/// `struct source_samples`: a source's last [`FRAME_BUFFER_SIZE`] frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSamples {
    /// The frame being written.
    pub frame_idx: usize,
    pub frames: [FrameSample; FRAME_BUFFER_SIZE],
    /// What a late line names, read at the first tick (#5903).
    pub label: SourceLabel,
    /// The rate limit of the tick and the render line (#5903).
    pub late: [LateState; 2],
    /// The source's plugin in the totals (#5936).
    pub plugin_slot: usize,
    /// The frame queue counters of the last collected frame, or of the first
    /// tick: what the next collection takes its differences from (#5992).
    pub queue_last: Option<(AsyncCounters, u64)>,
    /// The audio counters of the last collected frame, or of the first
    /// tick (#5996).
    pub audio_last: Option<AudioCounters>,
    /// The audio filter counters of the last collected frame, or of the
    /// first tick (#6015).
    pub audio_filter_last: Option<AudioFilterCounters>,
}

impl SourceSamples {
    fn new(label: SourceLabel, plugin_slot: usize) -> Self {
        Self {
            frame_idx: 0,
            frames: [FrameSample::new(), FrameSample::new()],
            label,
            late: [LateState::default(); 2],
            plugin_slot,
            queue_last: None,
            audio_last: None,
            audio_filter_last: None,
        }
    }

    fn current(&mut self) -> Option<&mut FrameSample> {
        self.frames.get_mut(self.frame_idx)
    }

    /// Every GPU timer still held, which destroying the samples destroys.
    fn take_timers(&mut self, out: &mut Vec<Handle>) {
        for frame in &mut self.frames {
            out.append(&mut frame.render_timers);
        }
    }
}

/// `struct profiler_entry`: a source's collected frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Tick times.
    pub tick: CircleBuf,
    /// Time of the first render pass of a frame.
    pub render_cpu: CircleBuf,
    pub render_gpu: CircleBuf,
    /// Sum of all render passes of a frame.
    pub render_cpu_sum: CircleBuf,
    pub render_gpu_sum: CircleBuf,
    /// Self time of the first render pass of a frame, and of all passes
    /// (#5890).
    pub render_self: CircleBuf,
    pub render_self_sum: CircleBuf,
    /// Timestamps of async frame submissions.
    pub async_frame_ts: CircleBuf,
    /// Timestamps of the async frames rendered, one per frame.
    pub async_rendered_ts: CircleBuf,
}

impl Entry {
    fn new(capacity: usize) -> Self {
        Self {
            tick: CircleBuf::new(capacity),
            render_cpu: CircleBuf::new(capacity),
            render_gpu: CircleBuf::new(capacity),
            render_cpu_sum: CircleBuf::new(capacity),
            render_gpu_sum: CircleBuf::new(capacity),
            render_self: CircleBuf::new(capacity),
            render_self_sum: CircleBuf::new(capacity),
            async_frame_ts: CircleBuf::new(capacity),
            async_rendered_ts: CircleBuf::new(capacity),
        }
    }
}

/// What [`SourceProfiler::fill_result`] found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// The profiler is not enabled: false, the result is left alone.
    Disabled,
    /// No entry for the source: false, the result is zeroed.
    Missing,
    /// True, with the result.
    Found(ProfilerResult),
}

/// A render pass with a GPU timer, in the frame it was drawn (#5957).
#[derive(Debug, Clone, Copy)]
struct GpuPass {
    source: Handle,
    timer: Handle,
    /// The pass drawn around it in the same frame.
    parent: Option<usize>,
    /// Its timer may not be read: the pass did not end, or its timer was
    /// destroyed (a source without samples, a removed source).
    dropped: bool,
    /// Its timer in ns, read at collection.
    ns: Option<u64>,
    /// The timers of the passes drawn directly inside it.
    inner_ns: u64,
    /// A pass drawn inside it has no value.
    inner_missing: bool,
}

/// A render pass in progress (#5890, #5957).
#[derive(Debug, Clone, Copy)]
struct StackSlot {
    /// The inclusive CPU time of the passes that ended inside it.
    children: u64,
    /// Its entry in the frame's [`GpuPass`] table, when it has a timer.
    pass: Option<usize>,
}

/// The GPU self time of one source in the collected frame (#5957): the sum
/// over its passes, `None` when one of them has no value.
#[derive(Debug, Clone, Copy)]
struct SourceGpu {
    source: Handle,
    ns: Option<u64>,
}

/// The graphics thread's state: `hm_samples` and the GPU timer ranges.
#[derive(Debug)]
struct Graphics {
    samples: BTreeMap<Handle, SourceSamples>,
    timer_idx: usize,
    timer_ranges: [Handle; FRAME_BUFFER_SIZE],
    /// One slot per render pass in progress, innermost last.
    render_stack: Vec<StackSlot>,
    /// The passes with a GPU timer of the frame being drawn and of the
    /// frame being collected (#5957); `pass_idx` is the one being drawn.
    gpu_passes: [Vec<GpuPass>; FRAME_BUFFER_SIZE],
    pass_idx: usize,
    /// The collected frame's GPU self time per source, sorted by source;
    /// kept so a collection allocates nothing.
    gpu_sources: Vec<SourceGpu>,
    /// Collections so far: the clock of the late-line rate limit (#5903).
    collected: u64,
    /// Each plugin's totals (#5936).
    totals: Totals,
    /// The active or last run (#5939).
    run: Run,
    /// Each encoder seen at a collection, by serial number (#6046).
    encoders: BTreeMap<u64, CallState>,
    /// Each output seen at a collection, by serial number (#6057).
    outputs: BTreeMap<u64, CallState>,
}

/// A list of libobs objects whose calls the profiler counts: encoders
/// (#6046) and outputs (#6057). The kind picks the plugin total the calls
/// add to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CallKind {
    Encoder,
    Output,
}

impl CallKind {
    fn plugin_total(self, total: &mut PluginTotal) -> &mut Option<EncodeTotal> {
        match self {
            Self::Encoder => &mut total.encode,
            Self::Output => &mut total.output,
        }
    }
}

/// One object of a list as a collection reads it: its serial number, name,
/// plugin, its kind's flag (an encoder: video; an output: encoded), and its
/// counters.
#[derive(Debug, Clone, Copy)]
struct CallSample<'a> {
    serial: u64,
    name: &'a str,
    plugin: Option<&'a str>,
    flag: bool,
    ns: u32,
    calls: u32,
    max_ns: u32,
}

/// An object of a list as the profiler knows it: its label and flag from
/// the collection that first saw it, its plugin's slot, its totals at the
/// last read, and the collection that last saw it.
#[derive(Debug, Clone)]
struct CallState {
    label: SourceLabel,
    flag: bool,
    plugin_slot: usize,
    last_ns: u32,
    last_calls: u32,
    seen: u64,
}

/// One collection's time of an object: the ns and the calls since the read
/// before, and the slowest call since then.
#[derive(Debug, Clone, Copy)]
struct CallFrame {
    ns: u64,
    calls: u64,
    max_ns: u64,
}

/// Adds one collection's time to an object's or a plugin's total.
fn add_calls(total: &mut EncodeTotal, f: CallFrame) {
    total.ns = total.ns.wrapping_add(f.ns);
    total.calls = total.calls.wrapping_add(f.calls);
    total.max_ns = total.max_ns.max(f.max_ns);
}

/// A run's row of an object with calls in the run.
#[derive(Debug, Clone, Default)]
struct RunCall {
    name: String,
    plugin: String,
    flag: bool,
    total: EncodeTotal,
    removed: bool,
}

/// A run's rows of one list, and the row of each object that is not
/// destroyed, by serial number.
#[derive(Debug, Default)]
struct RunCalls {
    rows: Vec<RunCall>,
    by_serial: BTreeMap<u64, usize>,
}

impl RunCalls {
    const fn new() -> Self {
        Self {
            rows: Vec::new(),
            by_serial: BTreeMap::new(),
        }
    }

    /// The row of an object, created at its first call in the run.
    fn row(&mut self, serial: u64, state: &CallState) -> &mut RunCall {
        let idx = *self.by_serial.entry(serial).or_insert_with(|| {
            self.rows.push(RunCall {
                name: state.label.name.clone(),
                plugin: state.label.plugin.as_deref().unwrap_or("core").to_owned(),
                flag: state.flag,
                ..RunCall::default()
            });
            self.rows.len() - 1
        });
        &mut self.rows[idx]
    }

    /// A destroyed object keeps its row, marked removed.
    fn remove(&mut self, serial: u64) {
        if let Some(idx) = self.by_serial.remove(&serial)
            && let Some(row) = self.rows.get_mut(idx)
        {
            row.removed = true;
        }
    }

    /// The rows, highest time first, then by name and plugin; rows that
    /// compare equal keep their order.
    fn sorted(&self) -> Vec<RunCall> {
        let mut rows = self.rows.clone();
        rows.sort_by(|a, b| {
            b.total
                .ns
                .cmp(&a.total.ns)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.plugin.cmp(&b.plugin))
        });
        rows
    }
}

/// Counts one list of one collection, read before any lock: the differences
/// to each object's last read (the totals wrap at 2^32; an object's first
/// read is its start) go to its plugin's session totals and to the active
/// run, when it had calls. An object that left the list was destroyed: its
/// run row is marked removed, and its state goes.
fn collect_calls<'a>(
    states: &mut BTreeMap<u64, CallState>,
    totals: &mut Totals,
    run: &mut Run,
    kind: CallKind,
    list: impl Iterator<Item = CallSample<'a>>,
    collected: u64,
) {
    for e in list {
        let state = states.entry(e.serial).or_insert_with(|| {
            let label = SourceLabel {
                name: e.name.to_owned(),
                plugin: e.plugin.map(str::to_owned),
            };
            CallState {
                plugin_slot: totals.slot(&label),
                label,
                flag: e.flag,
                last_ns: e.ns,
                last_calls: e.calls,
                seen: collected,
            }
        });
        let frame = CallFrame {
            ns: u64::from(e.ns.wrapping_sub(state.last_ns)),
            calls: u64::from(e.calls.wrapping_sub(state.last_calls)),
            max_ns: u64::from(e.max_ns),
        };
        state.last_ns = e.ns;
        state.last_calls = e.calls;
        state.seen = collected;
        if frame.calls == 0 {
            continue;
        }
        totals.add_calls(state.plugin_slot, kind, frame);
        if run.active {
            let slot = run.plugin(totals, state.plugin_slot);
            run.plugins.add_calls(slot, kind, frame);
            add_calls(&mut run.calls(kind).row(e.serial, state).total, frame);
        }
    }
    states.retain(|&serial, state| {
        let alive = state.seen == collected;
        if !alive {
            run.calls(kind).remove(serial);
        }
        alive
    });
}

/// Counts the encoder list of one collection (#6046).
fn collect_encoders(graphics: &mut Graphics, list: &[EncoderSample]) {
    let Graphics {
        encoders,
        totals,
        run,
        collected,
        ..
    } = graphics;
    let samples = list.iter().map(|e| CallSample {
        serial: e.serial,
        name: &e.name,
        plugin: e.plugin.as_deref(),
        flag: e.video,
        ns: e.ns,
        calls: e.calls,
        max_ns: e.max_ns,
    });
    collect_calls(
        encoders,
        totals,
        run,
        CallKind::Encoder,
        samples,
        *collected,
    );
}

/// Counts the output list of one collection (#6057).
fn collect_outputs(graphics: &mut Graphics, list: &[OutputSample]) {
    let Graphics {
        outputs,
        totals,
        run,
        collected,
        ..
    } = graphics;
    let samples = list.iter().map(|o| CallSample {
        serial: o.serial,
        name: &o.name,
        plugin: o.plugin.as_deref(),
        flag: o.encoded,
        ns: o.ns,
        calls: o.calls,
        max_ns: o.max_ns,
    });
    collect_calls(outputs, totals, run, CallKind::Output, samples, *collected);
}

/// The profiler (the C file's statics).
#[derive(Debug)]
pub struct SourceProfiler {
    enabled: AtomicBool,
    gpu_enabled: AtomicBool,
    enable_next: AtomicBool,
    gpu_enable_next: AtomicBool,
    samples_per_entry: AtomicU64,
    /// What the setting asks for (`source_profiler_enable` and
    /// `_gpu_enable`), and what an active run asks for (#5939). The
    /// profiler is on while either asks.
    setting_enable: AtomicBool,
    setting_gpu: AtomicBool,
    run_active: AtomicBool,
    run_gpu: AtomicBool,
    /// The frame rate of the last `reset_video`, for a timed run.
    fps_num: AtomicU64,
    fps_den: AtomicU64,
    /// One frame in ns, the limit of a late line; 0 before `reset_video`.
    frame_interval: AtomicU64,
    /// [`LATE_WINDOW_SECONDS`] in frames.
    late_window: AtomicU64,
    graphics: Mutex<Graphics>,
    entries: RwLock<BTreeMap<Handle, Entry>>,
    /// The encoder list read at a collection (#6046), kept so a collection
    /// allocates only when the list grows. Only the collection uses it.
    encoder_list: Mutex<Vec<EncoderSample>>,
    /// The output list read at a collection (#6057), as `encoder_list`.
    output_list: Mutex<Vec<OutputSample>>,
    /// The live GPU resources (#6087).
    gpu_memory: Mutex<GpuMemory>,
    /// Ref-counted in-memory live GPU flame-graph consumers (#6900).
    /// Never persisted across restarts (#5956).
    live_gpu_consumers: AtomicUsize,
    /// Whether live GPU pass tree timing is active for the current frame.
    live_gpu_active: AtomicBool,
    /// Pooled 4-frame live GPU pass tree profiler (#6900).
    live: Mutex<LiveGpuProfiler>,
}

impl Default for SourceProfiler {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceProfiler {
    pub const fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            gpu_enabled: AtomicBool::new(false),
            enable_next: AtomicBool::new(false),
            gpu_enable_next: AtomicBool::new(false),
            samples_per_entry: AtomicU64::new(0),
            setting_enable: AtomicBool::new(false),
            setting_gpu: AtomicBool::new(false),
            run_active: AtomicBool::new(false),
            run_gpu: AtomicBool::new(false),
            fps_num: AtomicU64::new(0),
            fps_den: AtomicU64::new(0),
            frame_interval: AtomicU64::new(0),
            late_window: AtomicU64::new(0),
            graphics: Mutex::new(Graphics {
                samples: BTreeMap::new(),
                timer_idx: 0,
                timer_ranges: [0; FRAME_BUFFER_SIZE],
                render_stack: Vec::new(),
                gpu_passes: [Vec::new(), Vec::new()],
                pass_idx: 0,
                gpu_sources: Vec::new(),
                collected: 0,
                totals: Totals {
                    frames: 0,
                    slots: Vec::new(),
                },
                run: Run {
                    active: false,
                    gpu: false,
                    target: 0,
                    fps_num: 0,
                    fps_den: 0,
                    plugins: Totals {
                        frames: 0,
                        slots: Vec::new(),
                    },
                    sources: Vec::new(),
                    by_handle: BTreeMap::new(),
                    encoders: RunCalls::new(),
                    outputs: RunCalls::new(),
                    settings: Vec::new(),
                    settings_by_key: BTreeMap::new(),
                },
                encoders: BTreeMap::new(),
                outputs: BTreeMap::new(),
            }),
            entries: RwLock::new(BTreeMap::new()),
            encoder_list: Mutex::new(Vec::new()),
            output_list: Mutex::new(Vec::new()),
            gpu_memory: Mutex::new(GpuMemory::new()),
            live_gpu_consumers: AtomicUsize::new(0),
            live_gpu_active: AtomicBool::new(false),
            live: Mutex::new(LiveGpuProfiler::new()),
        }
    }

    fn live(&self) -> MutexGuard<'_, LiveGpuProfiler> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn graphics(&self) -> MutexGuard<'_, Graphics> {
        self.graphics.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn gpu_memory(&self) -> MutexGuard<'_, GpuMemory> {
        self.gpu_memory
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn entries_read(&self) -> RwLockReadGuard<'_, BTreeMap<Handle, Entry>> {
        self.entries.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn entries_write(&self) -> RwLockWriteGuard<'_, BTreeMap<Handle, Entry>> {
        self.entries.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The profiler collects (`sp_enabled`).
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// `source_profiler_measures_filters` (#6015): the profiler is on or
    /// turns on at the next frame, so `filter_audio` calls are timed. Any
    /// thread.
    pub fn measures_filters(&self) -> bool {
        self.enable_next.load(Ordering::Relaxed)
    }

    /// GPU timing is on (`gpu_enabled`).
    pub fn is_gpu_enabled(&self) -> bool {
        self.gpu_enabled.load(Ordering::Relaxed)
    }

    /// Acquires a ref-counted live GPU flame-graph consumer (#6900).
    /// Strictly in-memory (never persisted per #5956) and independent of
    /// batch `Run`s and user profiler settings. Returns the new consumer count.
    pub fn live_gpu_acquire(&self) -> usize {
        self.live_gpu_consumers
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1)
    }

    /// Releases a ref-counted live GPU flame-graph consumer (#6900).
    /// Saturates at 0 so mismatched releases cannot underflow. Returns the
    /// remaining consumer count.
    pub fn live_gpu_release(&self) -> usize {
        let mut prev = self.live_gpu_consumers.load(Ordering::Relaxed);
        loop {
            let next = prev.saturating_sub(1);
            match self.live_gpu_consumers.compare_exchange_weak(
                prev,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return next,
                Err(actual) => prev = actual,
            }
        }
    }

    /// Number of active live GPU flame-graph consumers (#6900).
    pub fn live_gpu_consumers(&self) -> usize {
        self.live_gpu_consumers.load(Ordering::Relaxed)
    }

    /// Whether the live 4-frame GPU pass tree is currently recording.
    pub fn is_live_gpu_active(&self) -> bool {
        self.live_gpu_active.load(Ordering::Relaxed)
    }

    /// Updates optional #6894 cross-adapter transfer metrics included in live
    /// GPU flame-graph snapshots.
    pub fn set_cross_adapter_transfer(&self, stats: Option<CrossAdapterTransferStats>) {
        self.live().set_cross_adapter_transfer(stats);
    }

    /// Returns the latest resolved live GPU flame-graph snapshot (#6900).
    pub fn live_gpu_tree(&self) -> LiveGpuTreeSnapshot {
        let consumers = self.live_gpu_consumers();
        let budget = self.frame_interval.load(Ordering::Relaxed);
        self.live().snapshot(consumers, budget)
    }

    /// Destroys all pooled live GPU timers and ranges inside a single
    /// graphics context.
    fn reset_live_gpu_timers<H: Host>(&self, host: &H) {
        let (timers, ranges) = self.live().drain_resources();
        if timers.is_empty() && ranges.is_empty() {
            return;
        }
        host.enter_graphics();
        for timer in timers {
            if timer != 0 {
                host.timer_destroy(timer);
            }
        }
        for range in ranges {
            if range != 0 {
                host.range_destroy(range);
            }
        }
        host.leave_graphics();
    }

    /// Ring capacity of new entries: five seconds of frames.
    pub fn samples_per_entry(&self) -> u64 {
        self.samples_per_entry.load(Ordering::Relaxed)
    }

    /// `source_profiler_enable`: applied at the next frame.
    pub fn enable(&self, enable: bool) {
        self.setting_enable.store(enable, Ordering::Relaxed);
        self.update_next();
    }

    /// `source_profiler_gpu_enable`: applied at the next frame, and only
    /// while the setting's enable is pending or applied.
    pub fn gpu_enable(&self, enable: bool) {
        let next = enable && self.setting_enable.load(Ordering::Relaxed);
        self.setting_gpu.store(next, Ordering::Relaxed);
        self.update_next();
    }

    /// The profiler is on while the setting or a run asks for it, GPU
    /// timing likewise (#5939).
    fn update_next(&self) {
        let setting = self.setting_enable.load(Ordering::Relaxed);
        let run = self.run_active.load(Ordering::Relaxed);
        // The setting's GPU flag alone, as the C keeps a pending GPU enable
        // after a disable: gpu_enable() already dropped it without an enable.
        let gpu = self.setting_gpu.load(Ordering::Relaxed)
            || (run && self.run_gpu.load(Ordering::Relaxed));
        self.enable_next.store(setting || run, Ordering::Relaxed);
        self.gpu_enable_next.store(gpu, Ordering::Relaxed);
    }

    /// `source_profiler_reset_video`: five seconds of frames at
    /// `ceil(fps_num / fps_den)` fps, and everything dropped. The video
    /// thread is not running.
    pub fn reset_video<H: Host>(&self, fps_num: u32, fps_den: u32, host: &H) {
        let fps = (f64::from(fps_num) / f64::from(fps_den)).ceil();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let samples = (fps * 5.0) as u64;
        self.samples_per_entry.store(samples, Ordering::Relaxed);
        self.fps_num.store(u64::from(fps_num), Ordering::Relaxed);
        self.fps_den.store(u64::from(fps_den), Ordering::Relaxed);
        let (num, den) = (u64::from(fps_num), u64::from(fps_den));
        let (interval, window) = if num == 0 || den == 0 {
            (0, 0)
        } else {
            (
                mul_div64(1_000_000_000, den, num),
                (LATE_WINDOW_SECONDS * num / den).max(1),
            )
        };
        self.frame_interval.store(interval, Ordering::Relaxed);
        self.late_window.store(window, Ordering::Relaxed);
        self.shutdown(host);
        self.reset_live_gpu_timers(host);
    }

    /// `profiler_shutdown`: drop every sample and entry, destroy their
    /// timers and the timer ranges.
    fn shutdown<H: Host>(&self, host: &H) {
        let mut timers = Vec::new();
        {
            let mut graphics = self.graphics();
            for (_, mut samples) in std::mem::take(&mut graphics.samples) {
                samples.take_timers(&mut timers);
            }
            for table in &mut graphics.gpu_passes {
                table.clear();
            }
            // A new start reads each encoder's and output's counters as its
            // start (#6046, #6057).
            graphics.encoders.clear();
            graphics.outputs.clear();
        }
        destroy_timers(&timers, host);
        self.entries_write().clear();
        self.reset_gpu_timers(host);
        if self.live_gpu_consumers() == 0 {
            self.reset_live_gpu_timers(host);
        }
    }

    /// `reset_gpu_timers`.
    fn reset_gpu_timers<H: Host>(&self, host: &H) {
        let ranges = std::mem::take(&mut self.graphics().timer_ranges);
        host.enter_graphics();
        for range in ranges {
            if range != 0 {
                host.range_destroy(range);
            }
        }
        host.leave_graphics();
    }

    /// `source_profiler_render_begin`: starts this frame's GPU timer range.
    pub fn render_begin<H: Host>(&self, host: &H) {
        let legacy = self.is_gpu_enabled();
        let live = self.is_live_gpu_active();
        if !legacy && !live {
            return;
        }
        host.enter_graphics();
        if legacy {
            let range = {
                let mut graphics = self.graphics();
                let idx = graphics.timer_idx;
                match graphics.timer_ranges.get_mut(idx) {
                    Some(slot) => {
                        if *slot == 0 {
                            *slot = host.range_create();
                        }
                        *slot
                    }
                    None => 0,
                }
            };
            host.range_begin(range);
        }
        if live {
            let range = self.live().render_begin(host);
            if range != 0 {
                host.range_begin(range);
            }
        }
        host.leave_graphics();
    }

    /// `source_profiler_render_end`.
    pub fn render_end<H: Host>(&self, host: &H) {
        let legacy = self.is_gpu_enabled();
        let live = self.is_live_gpu_active();
        if !legacy && !live {
            return;
        }
        let legacy_range = if legacy {
            let graphics = self.graphics();
            graphics
                .timer_ranges
                .get(graphics.timer_idx)
                .copied()
                .unwrap_or(0)
        } else {
            0
        };
        let live_range = if live { self.live().render_end() } else { 0 };
        if legacy_range == 0 && live_range == 0 {
            return;
        }
        host.enter_graphics();
        if legacy_range != 0 {
            host.range_end(legacy_range);
        }
        if live_range != 0 {
            host.range_end(live_range);
        }
        host.leave_graphics();
    }

    /// Starts a synthetic pipeline stage GPU pass (`obs-video.c.h`, #6900).
    /// Zero overhead when no live flame-graph consumer is active.
    pub fn stage_begin<H: Host>(&self, kind: PassKind, host: &H) {
        if !self.is_live_gpu_active() {
            return;
        }
        let timer = self.live().begin_stage(kind, host);
        if timer != 0 {
            host.timer_begin(timer);
        }
    }

    /// Ends the innermost synthetic pipeline stage GPU pass (#6900).
    pub fn stage_end<H: Host>(&self, host: &H) {
        if !self.is_live_gpu_active() {
            return;
        }
        let timer = self.live().end_stage();
        if timer != 0 {
            host.timer_end(timer);
        }
    }

    /// `source_profiler_frame_begin`: applies a pending enable, and
    /// advances the timer range while GPU timing runs.
    pub fn frame_begin(&self) {
        if !self.is_enabled() && self.enable_next.load(Ordering::Relaxed) {
            self.enabled.store(true, Ordering::Relaxed);
        }
        // A pass that never ended (a render hook without its end) must not
        // charge the next frame.
        {
            let mut graphics = self.graphics();
            graphics.render_stack.clear();
            graphics.pass_idx = graphics.pass_idx.wrapping_add(1) % FRAME_BUFFER_SIZE;
            let idx = graphics.pass_idx;
            if let Some(table) = graphics.gpu_passes.get_mut(idx) {
                table.clear();
            }
        }
        if !self.is_gpu_enabled()
            && self.is_enabled()
            && self.gpu_enable_next.load(Ordering::Relaxed)
        {
            self.gpu_enabled.store(true, Ordering::Relaxed);
        } else if self.is_gpu_enabled() {
            let mut graphics = self.graphics();
            graphics.timer_idx = graphics.timer_idx.wrapping_add(1) % FRAME_BUFFER_SIZE;
        }
        if !self.is_live_gpu_active() && self.live_gpu_consumers() > 0 {
            self.live_gpu_active.store(true, Ordering::Relaxed);
        }
        if self.is_live_gpu_active() {
            self.live().begin_frame();
        }
    }

    /// `source_profiler_frame_collect`: pushes each source's sample of the
    /// previous frame into its entry, then applies a pending disable.
    pub fn frame_collect<H: Host>(&self, host: &H) {
        let enabled = self.is_enabled();
        let live = self.is_live_gpu_active();
        if !enabled && !live {
            return;
        }
        if !enabled {
            self.collect_live_only(host);
            return;
        }
        host.collect_scope_begin();
        // Before any lock and outside the graphics context (#6046, #6057).
        let (encoders, outputs) = self.read_lists(host);

        // The collected timers are destroyed below, and gs_timer_destroy()
        // does nothing outside the graphics context, which the graphics
        // thread has left by now. The C entered it only with a timer range
        // (OpenGL has none), so its timers leaked (#5892), and so did the
        // timers still held when GPU timing is turned off.
        host.enter_graphics();
        let (gpu, gpu_ready) = self.collected_range(host);
        if live {
            self.collect_live_frame(host, &encoders);
        }

        // Written after the locks are released and the context is left:
        // blog() runs the frontend's log handler.
        let mut late_lines = Vec::new();
        let run_finished;
        {
            let limit = self.frame_interval.load(Ordering::Relaxed);
            let window = self.late_window.load(Ordering::Relaxed);
            let mut graphics = self.graphics();
            let graphics = &mut *graphics;
            let gpu_valid = gpu_ready && !gpu.disjoint;
            gpu_self_times(graphics, gpu_valid, gpu.frequency, host);
            graphics.collected = graphics.collected.wrapping_add(1);
            let collected = graphics.collected;
            let mut entries = self.entries_write();
            let capacity = usize::try_from(self.samples_per_entry()).unwrap_or(usize::MAX);
            let mut collected_any = false;
            for (&source, samples) in &mut graphics.samples {
                let frame_idx = samples.frame_idx.wrapping_add(1) % FRAME_BUFFER_SIZE;
                let Some(sample) = samples.frames.get_mut(frame_idx) else {
                    continue;
                };
                if sample.tick == 0 {
                    continue;
                }
                let times = sample_times(sample);
                let c = Collected {
                    times,
                    // The same values and limit as the late line (#5936).
                    late: limit != 0 && times.iter().any(|&ns| ns > limit),
                    gpu: gpu_valid
                        .then(|| source_gpu(&graphics.gpu_sources, source, sample))
                        .flatten(),
                    queue: queue_frame(&mut samples.queue_last, sample.queue),
                    audio: audio_frame(&mut samples.audio_last, sample.audio),
                    audio_filter: filter_frame(&mut samples.audio_filter_last, sample.audio_filter),
                };
                collected_any = true;
                let entry = entries
                    .entry(source)
                    .or_insert_with(|| Entry::new(capacity));
                collect_sample(
                    entry,
                    sample,
                    gpu_ready && !gpu.disjoint,
                    gpu.frequency,
                    host,
                );
                if host.is_async_video(source) {
                    entry.async_rendered_ts.push(host.last_async_ts(source));
                }
                add_to_totals(&mut graphics.totals, &mut graphics.run, source, samples, c);
                if limit == 0 {
                    continue;
                }
                for ((state, phase), ns) in samples.late.iter_mut().zip(LATE_PHASES).zip(times) {
                    if ns <= limit {
                        continue;
                    }
                    if let Some(missed) = state.note(collected, window) {
                        late_lines.push(late_line(&samples.label, phase, ns, limit, missed));
                    }
                }
            }
            collect_encoders(graphics, &encoders);
            collect_outputs(graphics, &outputs);
            run_finished = end_totals_frame(&mut graphics.totals, &mut graphics.run, collected_any);
        }
        self.keep_lists(encoders, outputs);

        host.leave_graphics();
        for line in &late_lines {
            host.warn_late(line);
        }
        self.end_run(run_finished, host);

        if !self.enable_next.load(Ordering::Relaxed) {
            self.enabled.store(false, Ordering::Relaxed);
            self.gpu_enabled.store(false, Ordering::Relaxed);
            self.shutdown(host);
        } else if !self.gpu_enable_next.load(Ordering::Relaxed) {
            self.gpu_enabled.store(false, Ordering::Relaxed);
            self.reset_gpu_timers(host);
        }
        if live && self.live_gpu_consumers() == 0 {
            self.live_gpu_active.store(false, Ordering::Relaxed);
            self.reset_live_gpu_timers(host);
        }

        host.collect_scope_end();
    }

    /// Live-only collection path when no batch `Run` or user setting is on:
    /// collects the oldest 4-frame live GPU slot and video encoder lane.
    fn collect_live_only<H: Host>(&self, host: &H) {
        let mut encoders = std::mem::take(
            &mut *self
                .encoder_list
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        host.encoders(&mut encoders);
        host.enter_graphics();
        self.collect_live_frame(host, &encoders);
        host.leave_graphics();
        *self
            .encoder_list
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = encoders;
        if self.live_gpu_consumers() == 0 {
            self.live_gpu_active.store(false, Ordering::Relaxed);
            self.reset_live_gpu_timers(host);
        }
    }

    /// Collects the oldest 4-frame live GPU slot and attaches per-source live
    /// GPU memory (#6087) without ever nesting `live` and `gpu_memory` locks.
    fn collect_live_frame<H: Host>(&self, host: &H, encoders: &[EncoderSample]) {
        let budget = self.frame_interval.load(Ordering::Relaxed);
        let consumers = self.live_gpu_consumers();
        let handles = self.live().collect_frame(host, budget, consumers, encoders);
        if let Some(handles) = handles
            && !handles.is_empty()
        {
            let memory: BTreeMap<Handle, (u64, u64)> = {
                let gpu_mem = self.gpu_memory();
                handles
                    .into_iter()
                    .map(|h| (h, gpu_mem.live_for_source(h)))
                    .collect()
            };
            self.live().apply_gpu_memory(&memory);
        }
    }

    /// The GPU timer range of the frame being collected, in the graphics
    /// context: its data, and whether there is one. A disjoint range warns.
    fn collected_range<H: Host>(&self, host: &H) -> (RangeData, bool) {
        let mut gpu = RangeData::default();
        let mut gpu_ready = false;
        if self.is_gpu_enabled() {
            let range = {
                let graphics = self.graphics();
                let idx = graphics.timer_idx.wrapping_add(1) % FRAME_BUFFER_SIZE;
                graphics.timer_ranges.get(idx).copied().unwrap_or(0)
            };
            if range != 0 {
                gpu_ready = true;
                gpu = host.range_get_data(range);
            }
            if gpu.disjoint {
                host.warn_disjoint();
            }
        }
        (gpu, gpu_ready)
    }

    /// The encoder (#6046) and output (#6057) lists of a collection, in the
    /// kept buffers.
    fn read_lists<H: Host>(&self, host: &H) -> (Vec<EncoderSample>, Vec<OutputSample>) {
        let mut encoders = std::mem::take(
            &mut *self
                .encoder_list
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let mut outputs = std::mem::take(
            &mut *self
                .output_list
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        host.encoders(&mut encoders);
        host.outputs(&mut outputs);
        (encoders, outputs)
    }

    fn keep_lists(&self, encoders: Vec<EncoderSample>, outputs: Vec<OutputSample>) {
        *self
            .encoder_list
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = encoders;
        *self
            .output_list
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = outputs;
    }

    /// `source_profiler_async_frame_received`.
    pub fn async_frame_received<H: Host>(&self, source: Handle, host: &H) {
        if !self.is_enabled() {
            return;
        }
        let ts = host.now_ns();
        if let Some(entry) = self.entries_write().get_mut(&source) {
            entry.async_frame_ts.push(ts);
        }
    }

    /// `source_profiler_source_tick_start`: the start time, 0 when off.
    pub fn source_tick_start<H: Host>(&self, host: &H) -> u64 {
        if !self.is_enabled() {
            return 0;
        }
        host.now_ns()
    }

    /// `source_profiler_source_tick_end`: a source's first tick creates its
    /// samples; later ones advance its frame first (a tick happens once, at
    /// the start of each frame).
    pub fn source_tick_end<H: Host>(&self, source: Handle, start: u64, host: &H) {
        if !self.is_enabled() {
            return;
        }
        let delta = host.now_ns().wrapping_sub(start);
        // After the tick, which paced the frame queue (#5992).
        let queue = host
            .async_counters(source)
            .map(|counters| (counters, host.last_async_ts(source)));
        // The audio queue (#5996), without an audio output none.
        let audio = host
            .audio_counters(source)
            .filter(|counters| counters.sample_rate != 0);
        // The audio filter time (#6015), on a filter with filter_audio.
        let audio_filter = host.audio_filter_counters(source);
        let mut graphics = self.graphics();
        let graphics = &mut *graphics;
        let samples = match graphics.samples.entry(source) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                let label = host.source_label(source);
                let plugin_slot = graphics.totals.slot(&label);
                let samples = slot.insert(SourceSamples::new(label, plugin_slot));
                samples.queue_last = queue;
                samples.audio_last = audio;
                samples.audio_filter_last = audio_filter;
                samples
            }
            std::collections::btree_map::Entry::Occupied(slot) => {
                let samples = slot.into_mut();
                samples.frame_idx = samples.frame_idx.wrapping_add(1) % FRAME_BUFFER_SIZE;
                samples
            }
        };
        if let Some(frame) = samples.current() {
            frame.tick = delta;
            frame.queue = queue;
            frame.audio = audio;
            frame.audio_filter = audio_filter;
        }
    }

    /// `source_profiler_source_render_begin`: `None` when off (the C
    /// returns 0 and leaves `*timer` alone), else the start time and the
    /// started GPU timer (0 without GPU timing).
    pub fn source_render_begin<H: Host>(&self, host: &H) -> Option<(u64, Handle)> {
        let enabled = self.is_enabled();
        let live = self.is_live_gpu_active();
        if !enabled && !live {
            return None;
        }
        if live {
            let live_timer = self.live().begin_source(host);
            if live_timer != 0 {
                host.timer_begin(live_timer);
            }
        }
        if !enabled {
            return Some((0, 0));
        }
        let timer = if self.is_gpu_enabled() {
            let timer = host.timer_create();
            host.timer_begin(timer);
            timer
        } else {
            0
        };
        {
            let mut graphics = self.graphics();
            let graphics = &mut *graphics;
            let parent = graphics.render_stack.last().and_then(|slot| slot.pass);
            let table = graphics.gpu_passes.get_mut(graphics.pass_idx);
            let pass = match table {
                Some(table) if timer != 0 => {
                    table.push(GpuPass {
                        source: 0,
                        timer,
                        parent,
                        dropped: true,
                        ns: None,
                        inner_ns: 0,
                        inner_missing: false,
                    });
                    Some(table.len() - 1)
                }
                // A pass without a timer inside a timed one: the outer pass
                // cannot take its time off.
                Some(table) => {
                    if let Some(outer) = parent.and_then(|idx| table.get_mut(idx)) {
                        outer.inner_missing = true;
                    }
                    None
                }
                None => None,
            };
            graphics.render_stack.push(StackSlot { children: 0, pass });
        }
        Some((host.now_ns(), timer))
    }

    /// `source_profiler_source_render_end`: records a render pass in the
    /// source's current frame. A timer of a source without samples is
    /// destroyed.
    pub fn source_render_end<H: Host>(&self, source: Handle, start: u64, timer: Handle, host: &H) {
        if self.is_live_gpu_active() {
            let live_timer = self.live().end_source(source, host);
            if live_timer != 0 {
                host.timer_end(live_timer);
            }
        }
        if !self.is_enabled() {
            return;
        }
        if timer != 0 {
            host.timer_end(timer);
        }
        let delta = host.now_ns().wrapping_sub(start);
        let kept = {
            let mut graphics = self.graphics();
            let slot = graphics.render_stack.pop();
            let children = slot.map_or(0, |slot| slot.children);
            if let Some(parent) = graphics.render_stack.last_mut() {
                parent.children = parent.children.wrapping_add(delta);
            }
            let own = delta.saturating_sub(children);
            let kept = match graphics
                .samples
                .get_mut(&source)
                .and_then(SourceSamples::current)
            {
                Some(frame) => {
                    frame.render_cpu.push(delta);
                    frame.render_self.push(own);
                    if timer != 0 {
                        frame.render_timers.push(timer);
                    }
                    true
                }
                None => false,
            };
            // The pass's timer can be read at collection only when it is
            // kept with the samples.
            let idx = graphics.pass_idx;
            if kept
                && let Some(pass) = slot
                    .and_then(|slot| slot.pass)
                    .and_then(|pass| graphics.gpu_passes.get_mut(idx)?.get_mut(pass))
                && pass.timer == timer
            {
                pass.source = source;
                pass.dropped = false;
            }
            kept
        };
        if !kept && timer != 0 {
            host.timer_destroy(timer);
        }
    }

    /// `source_profiler_run_start` (#5939): starts a run, or restarts the
    /// active one and drops its results. `seconds` 0 runs until
    /// [`SourceProfiler::run_stop`]; a duration needs a frame rate
    /// (`reset_video`), else nothing starts and the result is false. The
    /// profiler is on while the setting or a run asks for it.
    pub fn run_start<H: Host>(&self, gpu: bool, seconds: u32, host: &H) -> bool {
        let (num, den) = (
            self.fps_num.load(Ordering::Relaxed),
            self.fps_den.load(Ordering::Relaxed),
        );
        let target = if seconds == 0 {
            0
        } else if num == 0 || den == 0 {
            return false;
        } else {
            (u64::from(seconds) * num).div_ceil(den).max(1)
        };
        {
            let mut graphics = self.graphics();
            graphics.run = Run {
                active: true,
                gpu,
                target,
                fps_num: num,
                fps_den: den,
                ..Run::default()
            };
        }
        // The GPU memory starts from the resources that are live (#6087).
        self.gpu_memory().run_start();
        self.run_gpu.store(gpu, Ordering::Relaxed);
        self.run_active.store(true, Ordering::Relaxed);
        self.update_next();
        host.info(&run_started_line(gpu, seconds));
        true
    }

    /// After a collection that ended a timed run: back to what the setting
    /// asks for, and the signal (#5939).
    fn end_run<H: Host>(&self, finished: bool, host: &H) {
        if finished {
            self.gpu_memory().run.active = false;
            self.run_active.store(false, Ordering::Relaxed);
            self.update_next();
            let frames = self.graphics().run.plugins.frames;
            host.info(&run_ended_line(RunEnd::Finished, frames));
            host.run_finished();
        }
    }

    /// `source_profiler_run_stop` (#5939): the results stay until the next
    /// start.
    pub fn run_stop<H: Host>(&self, host: &H) {
        let stopped = {
            let mut graphics = self.graphics();
            let run = &mut graphics.run;
            let active = std::mem::replace(&mut run.active, false);
            active.then_some(run.plugins.frames)
        };
        self.gpu_memory().run.active = false;
        self.run_active.store(false, Ordering::Relaxed);
        self.update_next();
        if let Some(frames) = stopped {
            host.info(&run_ended_line(RunEnd::Stopped, frames));
        }
    }

    /// `source_profiler_run_status` (#5939).
    pub fn run_status(&self) -> RunStatus {
        let graphics = self.graphics();
        let run = &graphics.run;
        let (num, den) = (
            self.fps_num.load(Ordering::Relaxed),
            self.fps_den.load(Ordering::Relaxed),
        );
        let seconds_left = (run.active && run.target != 0 && num != 0).then(|| {
            let left = run.target.saturating_sub(run.plugins.frames);
            (left * den).div_ceil(num)
        });
        RunStatus {
            active: run.active,
            gpu: run.gpu,
            frames: run.plugins.frames,
            seconds_left,
        }
    }

    /// `source_profiler_settings_call` (#6085): one `update` or
    /// `get_properties` call of an object took `ns`. While the profiler
    /// measures, it goes to the plugin's session totals and to the active
    /// run. Any thread.
    pub fn settings_call(
        &self,
        call: SettingsCall,
        object: SettingsObject,
        name: &str,
        plugin: Option<&str>,
        ns: u64,
    ) {
        if !self.measures_filters() {
            return;
        }
        let label = SourceLabel {
            name: name.to_owned(),
            plugin: plugin.map(str::to_owned),
        };
        let mut graphics = self.graphics();
        let Graphics { totals, run, .. } = &mut *graphics;
        let slot = totals.slot(&label);
        totals.add_settings(slot, call, ns);
        if run.active {
            let run_slot = run.plugin(totals, slot);
            run.plugins.add_settings(run_slot, call, ns);
            run.add_settings(object, &label, call, ns);
        }
    }

    /// `source_profiler_gpu_create` (#6087): libobs made the GPU resource
    /// `resource` of `bytes` for `owner`, or for itself (`core`) with no
    /// owner. Always counted, not only while the profiler measures, so a
    /// run sees the resources made before it. A `resource` that is still
    /// live (its destroy was missed) is replaced. Any thread.
    pub fn gpu_create(&self, resource: Handle, owner: Option<GpuOwner<'_>>, bytes: u64) {
        self.gpu_memory().create(resource, owner, bytes);
    }

    /// `source_profiler_gpu_destroy` (#6087): libobs destroyed `resource`;
    /// it is credited to its owner at create, whatever thread or callback
    /// destroys it. An unknown resource is ignored. Any thread.
    pub fn gpu_destroy(&self, resource: Handle) {
        self.gpu_memory().destroy(resource);
    }

    /// `source_profiler_gpu_owner_gone` (#6087): the source `source` is
    /// destroyed. Its live resources stay with it, marked removed (a
    /// leak), and a new source at the same address is a new owner.
    pub fn gpu_owner_gone(&self, source: Handle) {
        self.gpu_memory().owner_gone(source);
    }

    /// `source_profiler_run_results` (#5939).
    pub fn run_results(&self) -> RunResults {
        let mut results = self.graphics().run.results();
        let gpu = self.gpu_memory();
        merge_gpu_plugins(&mut results.plugins, gpu.run_plugins());
        results.gpu_memory = gpu.run_sources();
        results
    }

    /// The profiled frames and each plugin's totals since the start or the
    /// last [`SourceProfiler::free`], highest render sum first, then by
    /// name (#5936).
    pub fn plugin_totals(&self) -> (u64, Vec<PluginTotal>) {
        let (frames, mut totals) = self.graphics().totals.sorted();
        merge_gpu_plugins(&mut totals, self.gpu_memory().session());
        (frames, totals)
    }

    /// At `obs_shutdown()`, while the graphics context still exists: turns
    /// the profiler off and destroys every sample, timer and range (#5892).
    pub fn free<H: Host>(&self, host: &H) {
        // An active run's end line (#5956), then the totals block (#5936),
        // written after the lock is released.
        let running = {
            let graphics = self.graphics();
            graphics.run.active.then_some(graphics.run.plugins.frames)
        };
        if let Some(frames) = running {
            host.info(&run_ended_line(RunEnd::Shutdown, frames));
        }
        let (frames, mut totals) = std::mem::take(&mut self.graphics().totals).sorted();
        // The GPU memory (#6087) goes too: libobs frees its own resources
        // later in shutdown, and the next startup starts a new table.
        let gpu = std::mem::replace(&mut *self.gpu_memory(), GpuMemory::new());
        merge_gpu_plugins(&mut totals, gpu.session());
        for line in totals_lines(frames, &totals) {
            host.info(&line);
        }
        // A run ends; its results go with it, as the C frees them.
        self.graphics().run = Run::default();
        self.setting_enable.store(false, Ordering::Relaxed);
        self.setting_gpu.store(false, Ordering::Relaxed);
        self.run_active.store(false, Ordering::Relaxed);
        self.run_gpu.store(false, Ordering::Relaxed);
        self.enable_next.store(false, Ordering::Relaxed);
        self.gpu_enable_next.store(false, Ordering::Relaxed);
        self.enabled.store(false, Ordering::Relaxed);
        self.gpu_enabled.store(false, Ordering::Relaxed);
        self.live_gpu_consumers.store(0, Ordering::Relaxed);
        self.live_gpu_active.store(false, Ordering::Relaxed);
        self.shutdown(host);
    }

    /// `source_profiler_remove_source`: whether to queue
    /// [`SourceProfiler::delete_source`] on the graphics thread.
    pub fn should_queue_removal(&self) -> bool {
        self.is_enabled()
    }

    /// `task_delete_source`: drops a source's samples and entry.
    pub fn delete_source<H: Host>(&self, source: Handle, host: &H) {
        let removed = {
            let mut graphics = self.graphics();
            if let Some(idx) = graphics.run.by_handle.remove(&source)
                && let Some(s) = graphics.run.sources.get_mut(idx)
            {
                s.total.removed = true;
            }
            // Its timers are destroyed below: they must not be read (#5957).
            for pass in graphics.gpu_passes.iter_mut().flatten() {
                if pass.source == source {
                    pass.dropped = true;
                }
            }
            graphics.samples.remove(&source)
        };
        if let Some(mut samples) = removed {
            let mut timers = Vec::new();
            samples.take_timers(&mut timers);
            destroy_timers(&timers, host);
        }
        self.entries_write().remove(&source);
    }

    /// `source_profiler_fill_result`.
    pub fn fill_result<H: Host>(&self, source: Handle, host: &H) -> Fill {
        if !self.is_enabled() {
            return Fill::Disabled;
        }
        let entries = self.entries_read();
        let Some(entry) = entries.get(&source) else {
            return Fill::Missing;
        };
        let mut result = ProfilerResult::default();
        calculate_tick(entry.tick.values(), &mut result);
        let gpu = self
            .is_gpu_enabled()
            .then(|| (entry.render_gpu.values(), entry.render_gpu_sum.values()));
        calculate_render(
            entry.render_cpu.values(),
            entry.render_cpu_sum.values(),
            gpu,
            &mut result,
        );
        if host.is_async_video(source) {
            if let Some(fps) = calculate_fps(entry.async_frame_ts.values()) {
                result.async_input = fps.fps;
                result.async_input_best = fps.best;
                result.async_input_worst = fps.worst;
            }
            if let Some(fps) = calculate_fps(entry.async_rendered_ts.values()) {
                result.async_rendered = fps.fps;
                result.async_rendered_best = fps.best;
                result.async_rendered_worst = fps.worst;
            }
        }
        Fill::Found(result)
    }

    /// A source's [`SelfTime`]: `None` while the profiler is not enabled
    /// or the source has no entry.
    pub fn fill_self_time(&self, source: Handle) -> Option<SelfTime> {
        if !self.is_enabled() {
            return None;
        }
        let entries = self.entries_read();
        let entry = entries.get(&source)?;
        let (avg, max, sum) =
            render_stats(entry.render_self.values(), entry.render_self_sum.values())
                .unwrap_or_default();
        Some(SelfTime { avg, max, sum })
    }

    /// A copy of a source's entry, for tests and the differential check.
    pub fn entry(&self, source: Handle) -> Option<Entry> {
        self.entries_read().get(&source).cloned()
    }

    /// A copy of a source's samples, for tests and the differential check.
    pub fn samples(&self, source: Handle) -> Option<SourceSamples> {
        self.graphics().samples.get(&source).cloned()
    }

    /// The sources with samples, in key order.
    pub fn sampled_sources(&self) -> Vec<Handle> {
        self.graphics().samples.keys().copied().collect()
    }

    /// The sources with entries, in key order.
    pub fn entry_sources(&self) -> Vec<Handle> {
        self.entries_read().keys().copied().collect()
    }

    /// How many sources the live GPU view keeps a label of, for tests
    /// (#7446).
    pub fn live_gpu_labels(&self) -> usize {
        self.live().label_count()
    }

    /// The current timer range slot and the ranges (`timer_idx`,
    /// `timer_ranges`).
    pub fn timer_ranges(&self) -> (usize, [Handle; FRAME_BUFFER_SIZE]) {
        let graphics = self.graphics();
        (graphics.timer_idx, graphics.timer_ranges)
    }
}

/// `frame_sample_destroy`'s timers, in one graphics context.
fn destroy_timers<H: Host>(timers: &[Handle], host: &H) {
    if timers.is_empty() {
        return;
    }
    host.enter_graphics();
    for &timer in timers {
        host.timer_destroy(timer);
    }
    host.leave_graphics();
}

/// One source's part of `source_profiler_frame_collect`, without the async
/// timestamp.
fn collect_sample<H: Host>(
    entry: &mut Entry,
    sample: &mut FrameSample,
    gpu_valid: bool,
    frequency: u64,
    host: &H,
) {
    entry.tick.push(sample.tick);

    if let Some(&first) = sample.render_cpu.first() {
        let sum = sample
            .render_cpu
            .iter()
            .fold(0u64, |acc, &v| acc.wrapping_add(v));
        entry.render_cpu.push(first);
        entry.render_cpu_sum.push(sum);
        sample.render_cpu.clear();
    } else {
        entry.render_cpu.push(0);
        entry.render_cpu_sum.push(0);
    }

    if let Some(&first) = sample.render_self.first() {
        let sum = sample
            .render_self
            .iter()
            .fold(0u64, |acc, &v| acc.wrapping_add(v));
        entry.render_self.push(first);
        entry.render_self_sum.push(sum);
        sample.render_self.clear();
    } else {
        entry.render_self.push(0);
        entry.render_self_sum.push(0);
    }

    if sample.render_timers.is_empty() {
        entry.render_gpu.push(0);
        entry.render_gpu_sum.push(0);
        return;
    }
    let mut sum = 0u64;
    let mut first = 0u64;
    for timer in sample.render_timers.drain(..) {
        let ticks = if gpu_valid {
            host.timer_get_data(timer)
        } else {
            None
        };
        if let Some(ticks) = ticks {
            sum = sum.wrapping_add(ticks_to_ns(ticks, frequency));
            if first == 0 {
                first = sum;
            }
        }
        host.timer_destroy(timer);
    }
    if first != 0 {
        entry.render_gpu.push(first);
        entry.render_gpu_sum.push(sum);
    }
}

/// `util_mul_div64(ticks, 1000000000, frequency)`. A frequency of 0 gives
/// 0; the C divides by zero.
pub fn ticks_to_ns(ticks: u64, frequency: u64) -> u64 {
    if frequency == 0 {
        return 0;
    }
    mul_div64(ticks, 1_000_000_000, frequency)
}
