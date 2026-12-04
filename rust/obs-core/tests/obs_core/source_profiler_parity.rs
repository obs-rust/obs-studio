//! Tier 2 layout and Tier 3 parity: `obs_core::source_profiler` against the
//! original `libobs/util/source-profiler.c.h`.
//!
//! The oracle (`rust/obs-c-oracle/oracle/source_profiler.c`) is the C file,
//! unmodified, with its names renamed and everything it asks libobs for
//! (clock, GPU timers and ranges, graphics context, task queue, async
//! timestamp, log) replaced by deterministic stand-ins. The Rust core runs
//! the same operations with a [`Host`] that answers alike: the same clock
//! readings, the same handle numbers (timers and ranges counted from
//! `0x9000` in steps of `0x10`), the same ticks per timer, the same range
//! data. Sources are the oracle's zeroed `struct obs_source` blocks, so both
//! sides key on the same addresses.
//!
//! Compared after every operation of a random sequence (enable, GPU enable,
//! video reset, whole frames with ticks, render passes, GPU ticks, disjoint
//! ranges and NULL timers, async frames, last rendered timestamps, source
//! removal): the flags, the timer slot and ranges, the ring capacity, every
//! source's samples and every ring of its entry (values, `num`, `idx`,
//! capacity), `fill_result` for every source and an unknown one (result
//! bytes, or untouched / zeroed), which timers and ranges were destroyed,
//! the disjoint warnings, the self time of every render pass (#5890), the
//! text of every late line (#5903, sorted: the C writes them in hash
//! order; the oracle's sources are named "Source N", and an async one comes
//! from a plugin), how many clock readings were
//! taken, and that the graphics context is left as entered. Also the ring on its own, and the
//! tick/render/fps math over any values.
//!
//! Excluded inputs, the intentional differences (#1886): a ring capacity of
//! 0 (no video reset yet, which the C divides by zero on) and a GPU
//! frequency of 0 (the C divides by zero). Not compared: the order of timer
//! destruction within one operation and the number of graphics context
//! entries (the port destroys dropped samples' timers in one context, after
//! its sample lock is released).
//!
//! The shim itself runs once at the end of this file against the cargo-test
//! stand-ins of `oracle/source_profiler_host.c` (no graphics).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::ptr;
use std::sync::Mutex;

use obs_c_oracle::source_profiler::*;
use obs_core::ffi::source_profiler::{
    obs_video_info_head, profiler_result, source_profiler_async_frame_received,
    source_profiler_enable, source_profiler_fill_result, source_profiler_frame_begin,
    source_profiler_frame_collect, source_profiler_get_result, source_profiler_gpu_enable,
    source_profiler_remove_source, source_profiler_render_begin, source_profiler_render_end,
    source_profiler_reset_video, source_profiler_source_render_begin,
    source_profiler_source_render_end, source_profiler_source_tick_end,
    source_profiler_source_tick_start,
};
use obs_core::source_profiler::{
    AsyncCounters, AudioCounters, AudioFilterCounters, CircleBuf, EncoderSample, Entry,
    FRAME_BUFFER_SIZE, Fill, GpuOwner, Handle, Host, LATE_WINDOW_SECONDS, OutputSample,
    ProfilerResult, RangeData, SettingsCall, SettingsObject, SourceLabel, SourceProfiler,
    calculate_fps, calculate_render, calculate_tick, results_json, status_json, texture_bytes,
};
use proptest::prelude::*;

/// The oracle is one process-wide profiler.
static ORACLE: Mutex<()> = Mutex::new(());

const OBS_SOURCE_VIDEO: u32 = 1;
const OBS_SOURCE_ASYNC_VIDEO: u32 = 5;
/// `OBS_SOURCE_AUDIO`: source 0 also has audio (#5996).
const OBS_SOURCE_AUDIO: u32 = 2;
const SOURCE_FLAGS: [u32; 3] = [
    OBS_SOURCE_VIDEO | OBS_SOURCE_AUDIO,
    OBS_SOURCE_ASYNC_VIDEO,
    OBS_SOURCE_VIDEO,
];
const RINGS: usize = 7;

unsafe extern "C" {
    fn bfree(ptr: *mut c_void);
}

// ---------------------------------------------------------------------------
// the Rust side's host, answering as the oracle's stand-ins do

struct Fake {
    times: RefCell<VecDeque<u64>>,
    next_handle: Cell<Handle>,
    null_handles: Cell<bool>,
    next_ticks: Cell<Option<u64>>,
    ticks: RefCell<HashMap<Handle, Option<u64>>>,
    range: Cell<RangeData>,
    async_flags: RefCell<HashMap<Handle, bool>>,
    last_async: RefCell<HashMap<Handle, u64>>,
    /// The frame queue counters of each source (#5992).
    queues: RefCell<HashMap<Handle, AsyncCounters>>,
    /// The sources with audio, their audio counters and the audio sample
    /// rate (#5996); 0 stands for no audio output.
    audio_sources: RefCell<Vec<Handle>>,
    audio: RefCell<HashMap<Handle, AudioCounters>>,
    audio_rate: Cell<u32>,
    /// The audio filter counters of the sources the ops made filters with
    /// `filter_audio` (#6015).
    audio_filters: RefCell<HashMap<Handle, AudioFilterCounters>>,
    /// The encoder list (#6046), as the oracle's.
    encoders: RefCell<Vec<EncoderSample>>,
    /// The output list (#6057), as the oracle's.
    outputs: RefCell<Vec<OutputSample>>,
    destroyed_timers: RefCell<Vec<Handle>>,
    destroyed_ranges: RefCell<Vec<Handle>>,
    warnings: Cell<usize>,
    late_lines: RefCell<String>,
    /// The plugin totals block (#5936).
    info_lines: RefCell<String>,
    /// Late lines written, and those with a count (#5903).
    late_written: Cell<(usize, usize)>,
    depth: Cell<i64>,
    /// `source_profiler_run_finished` signals (#5939).
    run_finished: Cell<usize>,
}

impl Fake {
    fn new() -> Self {
        Self {
            times: RefCell::new(VecDeque::new()),
            next_handle: Cell::new(0x9000),
            null_handles: Cell::new(false),
            next_ticks: Cell::new(Some(0)),
            ticks: RefCell::new(HashMap::new()),
            range: Cell::new(RangeData {
                disjoint: false,
                frequency: 1_000_000_000,
            }),
            async_flags: RefCell::new(HashMap::new()),
            last_async: RefCell::new(HashMap::new()),
            queues: RefCell::new(HashMap::new()),
            audio_sources: RefCell::new(Vec::new()),
            audio: RefCell::new(HashMap::new()),
            audio_rate: Cell::new(0),
            audio_filters: RefCell::new(HashMap::new()),
            encoders: RefCell::new(Vec::new()),
            outputs: RefCell::new(Vec::new()),
            destroyed_timers: RefCell::new(Vec::new()),
            destroyed_ranges: RefCell::new(Vec::new()),
            warnings: Cell::new(0),
            late_lines: RefCell::new(String::new()),
            info_lines: RefCell::new(String::new()),
            late_written: Cell::new((0, 0)),
            depth: Cell::new(0),
            run_finished: Cell::new(0),
        }
    }

    fn handle(&self) -> Handle {
        if self.null_handles.get() {
            return 0;
        }
        let h = self.next_handle.get();
        self.next_handle.set(h + 0x10);
        h
    }
}

impl Host for Fake {
    fn now_ns(&self) -> u64 {
        self.times.borrow_mut().pop_front().unwrap_or(0)
    }
    fn enter_graphics(&self) {
        self.depth.set(self.depth.get() + 1);
    }
    fn leave_graphics(&self) {
        self.depth.set(self.depth.get() - 1);
    }
    fn timer_create(&self) -> Handle {
        let h = self.handle();
        if h != 0 {
            self.ticks.borrow_mut().insert(h, self.next_ticks.get());
        }
        h
    }
    fn timer_begin(&self, _timer: Handle) {}
    fn timer_end(&self, _timer: Handle) {}
    fn timer_get_data(&self, timer: Handle) -> Option<u64> {
        self.ticks.borrow().get(&timer).copied().flatten()
    }
    fn timer_destroy(&self, timer: Handle) {
        self.destroyed_timers.borrow_mut().push(timer);
    }
    fn range_create(&self) -> Handle {
        self.handle()
    }
    fn range_begin(&self, _range: Handle) {}
    fn range_end(&self, _range: Handle) {}
    fn range_get_data(&self, _range: Handle) -> RangeData {
        self.range.get()
    }
    fn range_destroy(&self, range: Handle) {
        self.destroyed_ranges.borrow_mut().push(range);
    }
    fn is_async_video(&self, source: Handle) -> bool {
        self.async_flags
            .borrow()
            .get(&source)
            .copied()
            .unwrap_or(false)
    }
    fn last_async_ts(&self, source: Handle) -> u64 {
        self.last_async.borrow().get(&source).copied().unwrap_or(0)
    }
    fn audio_filter_counters(&self, source: Handle) -> Option<AudioFilterCounters> {
        // As the libobs reader: the slowest call goes back to 0.
        let mut filters = self.audio_filters.borrow_mut();
        let counters = filters.get_mut(&source)?;
        let read = *counters;
        counters.max_ns = 0;
        Some(read)
    }
    fn encoders(&self, out: &mut Vec<EncoderSample>) {
        // As the libobs walk: each read puts the slowest call back to 0.
        let mut list = self.encoders.borrow_mut();
        out.clear();
        out.extend(list.iter().cloned());
        for e in list.iter_mut() {
            e.max_ns = 0;
        }
    }
    fn outputs(&self, out: &mut Vec<OutputSample>) {
        // As the libobs walk: each read puts the slowest call back to 0.
        let mut list = self.outputs.borrow_mut();
        out.clear();
        out.extend(list.iter().cloned());
        for o in list.iter_mut() {
            o.max_ns = 0;
        }
    }
    fn audio_counters(&self, source: Handle) -> Option<AudioCounters> {
        // As the libobs host: an input source with audio, with an audio
        // output; a filter has none (#6015).
        let rate = self.audio_rate.get();
        if rate == 0
            || !self.audio_sources.borrow().contains(&source)
            || self.audio_filters.borrow().contains_key(&source)
        {
            return None;
        }
        let mut counters = self
            .audio
            .borrow()
            .get(&source)
            .copied()
            .unwrap_or_default();
        counters.sample_rate = rate;
        Some(counters)
    }
    fn async_counters(&self, source: Handle) -> Option<AsyncCounters> {
        // As the libobs host: only an async video source has them.
        self.is_async_video(source).then(|| {
            self.queues
                .borrow()
                .get(&source)
                .copied()
                .unwrap_or_default()
        })
    }
    fn warn_disjoint(&self) {
        self.warnings.set(self.warnings.get() + 1);
    }
    fn collect_scope_begin(&self) {}
    fn collect_scope_end(&self) {}
    fn source_label(&self, source: Handle) -> SourceLabel {
        let text = |s: *const core::ffi::c_char| {
            // SAFETY: NULL or a string the oracle source or stand-in owns.
            (!s.is_null()).then(|| {
                unsafe { core::ffi::CStr::from_ptr(s) }
                    .to_string_lossy()
                    .into_owned()
            })
        };
        let source: *const c_void = ptr::with_exposed_provenance(source);
        // SAFETY: an oracle source, live while the test holds it.
        unsafe {
            SourceLabel {
                name: text(oracle_sp_source_name(source)).unwrap_or_default(),
                plugin: text(oracle_sp_owner_mod_name(source)),
            }
        }
    }
    fn warn_late(&self, line: &str) {
        let (all, counted) = self.late_written.get();
        let counted = counted + usize::from(line.contains("since the last line"));
        self.late_written.set((all + 1, counted));
        let mut lines = self.late_lines.borrow_mut();
        lines.push_str(line);
        lines.push('\n');
    }
    fn run_finished(&self) {
        self.run_finished.set(self.run_finished.get() + 1);
    }
    fn info(&self, line: &str) {
        let mut lines = self.info_lines.borrow_mut();
        lines.push_str(line);
        lines.push('\n');
    }
}

// ---------------------------------------------------------------------------
// operations

#[derive(Debug, Clone)]
struct FrameOp {
    ticks: [Option<u64>; 3],
    renders: [Vec<u64>; 3],
    gpu_ticks: Option<u64>,
    /// Pass `k` of the frame reports `gpu_ticks + k * gpu_step` (#5957).
    gpu_step: u64,
    /// Every `gpu_gap`-th pass (from the first) reports no data; 0 none.
    gpu_gap: usize,
    /// Source 0's first pass draws the passes of sources 1 and 2 inside
    /// it, as a scene does (#5957).
    nest: bool,
    disjoint: bool,
    frequency: u64,
    null_handles: bool,
}

#[derive(Debug, Clone)]
enum Op {
    Enable(bool),
    GpuEnable(bool),
    Reset(u32, u32),
    Frame(FrameOp),
    Async(usize, u64),
    LastAsync(usize, u64),
    /// A source's frame queue counters: queued, received, dropped, refused
    /// (#5992).
    Queue(usize, [u32; 4]),
    /// A source's audio counters: queued frames, buffering ms, dropped
    /// frames, restarts (#5996).
    Audio(usize, [u32; 4]),
    /// A filter's audio filter counters: ns, calls, slowest call; the
    /// source is a filter with `filter_audio` from then on (#6015).
    AudioFilter(usize, [u32; 3]),
    /// The encoder list from now on (#6046).
    Encoders(Vec<EncOp>),
    /// The output list from now on (#6057); `video` is encoded.
    Outputs(Vec<EncOp>),
    Remove(usize),
    /// A run with GPU timing or not, and its seconds (#5939).
    RunStart(bool, u32),
    RunStop,
    /// One settings call (#6085): properties or update, the object kind
    /// (0 source, 1 encoder, 2 output), the indexes of its name and plugin
    /// in [`ENCODER_NAMES`] and [`ENCODER_PLUGINS`], and its time.
    Settings(bool, u8, u32, u32, u64),
    /// GPU memory (#6087).
    Gpu(GpuOp),
}

/// A GPU memory call (#6087): resources and owners are small indexes, the
/// owner's name and plugin indexes in [`ENCODER_NAMES`] and
/// [`ENCODER_PLUGINS`].
#[derive(Debug, Clone, Copy)]
enum GpuOp {
    /// A create of a resource of bytes, for an owner (name, plugin) or
    /// for core.
    Create(u8, Option<(u8, u32, u32)>, u64),
    Destroy(u8),
    OwnerGone(u8),
}

/// The keys of the GPU resources and owners (#6087): only keys, never
/// read.
const fn gpu_resource(i: u8) -> usize {
    0x9000 + i as usize * 0x10
}

const fn gpu_owner(i: u8) -> usize {
    0x7000 + i as usize * 0x10
}

/// One encoder of an [`Op::Encoders`] list (#6046): its serial number, the
/// indexes of its name and plugin in the oracle's tables, video, and its
/// counters (ns, calls, slowest call).
#[derive(Debug, Clone)]
struct EncOp {
    serial: u64,
    name: u32,
    plugin: u32,
    video: bool,
    counters: [u32; 3],
}

/// The oracle's encoder tables (`sp_encoder_names`, `sp_encoder_plugins`).
const ENCODER_NAMES: [&str; 4] = ["Video", "Audio", "Stream", "Record"];
const ENCODER_PLUGINS: [Option<&str>; 4] = [
    Some("obs-x264"),
    Some("obs-ffmpeg"),
    Some("obs-nvenc"),
    None,
];

fn enc(serial: u64, name: u32, plugin: u32, video: bool, counters: [u32; 3]) -> EncOp {
    EncOp {
        serial,
        name,
        plugin,
        video,
        counters,
    }
}

/// The oracle's output tables (`sp_output_names`, `sp_output_plugins`).
const OUTPUT_NAMES: [&str; 4] = ["Recording", "NDI", "Stream", "Virtual Camera"];
const OUTPUT_PLUGINS: [Option<&str>; 4] = [
    Some("obs-ffmpeg"),
    Some("obs-avip"),
    Some("obs-outputs"),
    None,
];

fn outputs_op() -> impl Strategy<Value = Op> {
    encoders_op().prop_map(|op| match op {
        Op::Encoders(list) => Op::Outputs(list),
        other => other,
    })
}

fn encoders_op() -> impl Strategy<Value = Op> {
    let one = (
        1u64..6,
        0u32..4,
        0u32..4,
        any::<bool>(),
        prop_oneof![0u32..5_000_000, (u32::MAX - 1_000)..=u32::MAX],
        0u32..100,
        0u32..400_000,
    )
        .prop_map(|(s, n, p, v, ns, c, m)| enc(s, n, p, v, [ns, c, m]));
    prop::collection::vec(one, 0..4).prop_map(|mut list| {
        // A serial number is one encoder's.
        let mut seen = Vec::new();
        list.retain(|e| {
            let new = !seen.contains(&e.serial);
            seen.push(e.serial);
            new
        });
        Op::Encoders(list)
    })
}

fn frame_op() -> impl Strategy<Value = FrameOp> {
    // Mostly short; now and then longer than a frame, for the late line.
    let time = || prop_oneof![9 => 0u64..1_000_000, 1 => 1_000_000u64..1_500_000_000];
    let tick = prop::option::weighted(0.8, time());
    let renders = prop::collection::vec(time(), 0..3);
    (
        [tick.clone(), tick.clone(), tick],
        [renders.clone(), renders.clone(), renders],
        prop::option::weighted(0.8, 0u64..1_000_000),
        prop::bool::weighted(0.15),
        // frequency 0 is excluded: the C divides by zero
        prop_oneof![Just(1_000_000_000u64), 1u64..=1_000_000_000],
        prop::bool::weighted(0.05),
        (0u64..400_000, 0usize..4, prop::bool::weighted(0.5)),
    )
        .prop_map(
            |(
                ticks,
                renders,
                gpu_ticks,
                disjoint,
                frequency,
                null_handles,
                (gpu_step, gpu_gap, nest),
            )| FrameOp {
                ticks,
                renders,
                gpu_ticks,
                gpu_step,
                gpu_gap,
                nest,
                disjoint,
                frequency,
                null_handles,
            },
        )
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        2 => any::<bool>().prop_map(Op::Enable),
        2 => any::<bool>().prop_map(Op::GpuEnable),
        // fps_num 0 is excluded: a ring of capacity 0 (the C divides by zero)
        1 => prop_oneof![(1u32..=3, 1u32..=2), (1u32..=240, 1u32..=1001)]
            .prop_map(|(n, d)| Op::Reset(n, d)),
        10 => frame_op().prop_map(Op::Frame),
        2 => (0usize..3, 1u64..u64::MAX).prop_map(|(s, t)| Op::Async(s, t)),
        1 => (0usize..3, 0u64..1_000).prop_map(|(s, t)| Op::LastAsync(s, t)),
        // Counters that also wrap at 2^32.
        2 => (
            0usize..3,
            0u32..40,
            prop_oneof![0u32..100, (u32::MAX - 5)..=u32::MAX],
            0u32..100,
            0u32..100,
        )
            .prop_map(|(s, q, r, d, f)| Op::Queue(s, [q, r, d, f])),
        2 => (
            0usize..3,
            0u32..4800,
            prop_oneof![0u32..100, (u32::MAX - 5)..=u32::MAX],
            0u32..5000,
            0u32..4,
        )
            .prop_map(|(s, q, b, d, r)| Op::Audio(s, [q, b, d, r])),
        2 => (
            0usize..3,
            prop_oneof![0u32..5_000_000, (u32::MAX - 1_000)..=u32::MAX],
            0u32..100,
            0u32..400_000,
        )
            .prop_map(|(s, n, c, m)| Op::AudioFilter(s, [n, c, m])),
        2 => encoders_op(),
        2 => outputs_op(),
        1 => (0usize..3).prop_map(Op::Remove),
        1 => (any::<bool>(), 0u32..3).prop_map(|(g, s)| Op::RunStart(g, s)),
        1 => Just(Op::RunStop),
        // Calls over 2^32 ns too: the settings totals are u64 (#6085).
        2 => (
            any::<bool>(),
            0u8..3,
            0u32..4,
            0u32..4,
            prop_oneof![0u64..50_000_000, (1u64 << 32)..(1u64 << 34)],
        )
            .prop_map(|(p, o, n, g, ns)| Op::Settings(p, o, n, g, ns)),
        // GPU memory (#6087): sizes near u64::MAX too (the totals saturate).
        3 => gpu_op().prop_map(Op::Gpu),
    ]
}

fn gpu_op() -> impl Strategy<Value = GpuOp> {
    prop_oneof![
        4 => (
            0u8..6,
            proptest::option::weighted(0.8, (0u8..3, 0u32..4, 0u32..4)),
            prop_oneof![9 => 0u64..50_000_000, 1 => (u64::MAX - 100)..=u64::MAX],
        )
            .prop_map(|(r, o, b)| GpuOp::Create(r, o, b)),
        3 => (0u8..7).prop_map(GpuOp::Destroy),
        1 => (0u8..4).prop_map(GpuOp::OwnerGone),
    ]
}

/// A render pass started on both sides.
struct PassStart {
    c_start: u64,
    c_timer: *mut c_void,
    start: u64,
    timer: Handle,
    clock: u64,
}

/// One sequence on both sides.
struct Pair {
    p: SourceProfiler,
    host: Fake,
    sources: [*mut c_void; 3],
    clock: u64,
}

impl Pair {
    /// The oracle reset and a first video reset (so rings have room).
    fn new(num: u32, den: u32) -> Self {
        // SAFETY: the caller holds ORACLE; the sources are freed in Drop.
        let sources = unsafe {
            oracle_sp_reset();
            SOURCE_FLAGS.map(|f| oracle_sp_source_new(f))
        };
        let host = Fake::new();
        // A 48 kHz audio output on both sides (#5996).
        host.audio_rate.set(48_000);
        // SAFETY: an oracle setting under ORACLE.
        unsafe { oracle_sp_set_audio_rate(48_000) };
        for (i, &s) in sources.iter().enumerate() {
            if SOURCE_FLAGS[i] & OBS_SOURCE_AUDIO != 0 {
                host.audio_sources.borrow_mut().push(s.addr());
            }
            host.async_flags
                .borrow_mut()
                .insert(s.addr(), SOURCE_FLAGS[i] == OBS_SOURCE_ASYNC_VIDEO);
        }
        let pair = Self {
            p: SourceProfiler::new(),
            host,
            sources,
            clock: 1_000,
        };
        pair.apply(&Op::Reset(num, den));
        pair
    }

    fn push_time(&self, t: u64) {
        self.host.times.borrow_mut().push_back(t);
        // SAFETY: the oracle's clock queue.
        unsafe { oracle_sp_push_time(t) };
    }

    fn timed(&mut self, delta: u64) {
        self.push_time(self.clock);
        self.push_time(self.clock.wrapping_add(delta));
        self.clock = self.clock.wrapping_add(1_000_000_007);
    }

    fn apply(&self, op: &Op) {
        let h = &self.host;
        // SAFETY (whole block): oracle calls on its own sources and stand-ins,
        // under ORACLE.
        unsafe {
            match *op {
                Op::Enable(on) => {
                    oracle_source_profiler_enable(on);
                    self.p.enable(on);
                }
                Op::GpuEnable(on) => {
                    oracle_source_profiler_gpu_enable(on);
                    self.p.gpu_enable(on);
                }
                Op::Reset(num, den) => {
                    let ovi = OracleVideoInfoHead {
                        graphics_module: ptr::null(),
                        fps_num: num,
                        fps_den: den,
                    };
                    oracle_source_profiler_reset_video(&raw const ovi);
                    self.p.reset_video(num, den, h);
                }
                Op::Async(i, ts) => {
                    self.push_time(ts);
                    oracle_source_profiler_async_frame_received(self.sources[i]);
                    self.p.async_frame_received(self.sources[i].addr(), h);
                }
                Op::LastAsync(i, ts) => {
                    oracle_sp_source_set_last_async_ts(self.sources[i], ts);
                    h.last_async.borrow_mut().insert(self.sources[i].addr(), ts);
                }
                Op::AudioFilter(i, [ns, calls, max_ns]) => {
                    oracle_sp_source_set_audio_filter_counters(self.sources[i], ns, calls, max_ns);
                    h.audio_filters.borrow_mut().insert(
                        self.sources[i].addr(),
                        AudioFilterCounters { ns, calls, max_ns },
                    );
                }
                Op::Encoders(ref list) => self.set_encoders(list),
                Op::Outputs(ref list) => self.set_outputs(list),
                Op::Audio(i, [queued, buffering, dropped, restarts]) => {
                    oracle_sp_source_set_audio_counters(
                        self.sources[i],
                        queued,
                        buffering,
                        dropped,
                        restarts,
                    );
                    h.audio.borrow_mut().insert(
                        self.sources[i].addr(),
                        AudioCounters {
                            queued,
                            sample_rate: 0,
                            buffering_ms: buffering,
                            dropped,
                            restarts,
                        },
                    );
                }
                Op::Queue(i, [queued, received, dropped, refused]) => {
                    oracle_sp_source_set_async_counters(
                        self.sources[i],
                        queued,
                        received,
                        dropped,
                        refused,
                    );
                    h.queues.borrow_mut().insert(
                        self.sources[i].addr(),
                        AsyncCounters {
                            queued,
                            received,
                            dropped,
                            refused,
                        },
                    );
                }
                Op::Remove(i) => {
                    oracle_source_profiler_remove_source(self.sources[i]);
                    if self.p.should_queue_removal() {
                        self.p.delete_source(self.sources[i].addr(), h);
                    }
                }
                Op::RunStart(gpu, seconds) => {
                    assert_eq!(
                        oracle_source_profiler_run_start(gpu, seconds),
                        self.p.run_start(gpu, seconds, &self.host),
                        "run started"
                    );
                }
                Op::RunStop => {
                    oracle_source_profiler_run_stop();
                    self.p.run_stop(&self.host);
                }
                Op::Settings(properties, object, name, plugin, ns) => {
                    self.settings(properties, object, name, plugin, ns);
                }
                Op::Gpu(gpu) => self.gpu(gpu),
                Op::Frame(_) => unreachable!("frames go through frame()"),
            }
        }
    }

    /// The encoder list on both sides (#6046).
    fn set_encoders(&self, list: &[EncOp]) {
        for (i, e) in list.iter().enumerate() {
            let [ns, calls, max_ns] = e.counters;
            // SAFETY: an oracle setting under ORACLE.
            unsafe {
                oracle_sp_set_encoder(i, e.serial, e.name, e.plugin, e.video, ns, calls, max_ns);
            }
        }
        // SAFETY: as above.
        unsafe { oracle_sp_set_encoder_count(list.len()) };
        *self.host.encoders.borrow_mut() = list
            .iter()
            .map(|e| EncoderSample {
                serial: e.serial,
                name: ENCODER_NAMES[e.name as usize].to_owned(),
                plugin: ENCODER_PLUGINS[e.plugin as usize].map(str::to_owned),
                video: e.video,
                ns: e.counters[0],
                calls: e.counters[1],
                max_ns: e.counters[2],
            })
            .collect();
    }

    /// The output list on both sides (#6057).
    /// One settings call (#6085) on both sides: `object` 1 is an encoder,
    /// 2 an output, anything else a source.
    fn settings(&self, properties: bool, object: u8, name: u32, plugin: u32, ns: u64) {
        let name_text = ENCODER_NAMES[name as usize];
        let plugin_text = ENCODER_PLUGINS[plugin as usize];
        let c_name = std::ffi::CString::new(name_text).unwrap();
        let c_plugin = plugin_text.map(|p| std::ffi::CString::new(p).unwrap());
        // SAFETY: the oracle copies both strings before it returns; called
        // under ORACLE like every op.
        unsafe {
            oracle_source_profiler_settings_call(
                i32::from(properties),
                i32::from(object),
                c_name.as_ptr(),
                c_plugin.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
                ns,
            );
        }
        self.p.settings_call(
            if properties {
                SettingsCall::Properties
            } else {
                SettingsCall::Update
            },
            match object {
                1 => SettingsObject::Encoder,
                2 => SettingsObject::Output,
                _ => SettingsObject::Source,
            },
            name_text,
            plugin_text,
            ns,
        );
    }

    /// A GPU memory call (#6087) on both sides.
    fn gpu(&self, op: GpuOp) {
        match op {
            GpuOp::Create(resource, owner, bytes) => {
                let key = gpu_resource(resource);
                let texts = owner.map(|(_, name, plugin)| {
                    (
                        ENCODER_NAMES[name as usize],
                        ENCODER_PLUGINS[plugin as usize],
                    )
                });
                let c_texts = texts.map(|(name, plugin)| {
                    (
                        std::ffi::CString::new(name).unwrap(),
                        plugin.map(|p| std::ffi::CString::new(p).unwrap()),
                    )
                });
                let owner_key = owner.map_or(0, |(o, _, _)| gpu_owner(o));
                // SAFETY: keys only; the oracle copies the strings. Under
                // ORACLE like every op.
                unsafe {
                    oracle_source_profiler_gpu_create(
                        ptr::without_provenance(key),
                        ptr::without_provenance(owner_key),
                        c_texts.as_ref().map_or(ptr::null(), |(n, _)| n.as_ptr()),
                        c_texts
                            .as_ref()
                            .and_then(|(_, p)| p.as_ref())
                            .map_or(ptr::null(), |p| p.as_ptr()),
                        bytes,
                    );
                }
                let owner = owner
                    .zip(texts)
                    .map(|((o, _, _), (name, plugin))| GpuOwner {
                        source: gpu_owner(o),
                        name,
                        plugin,
                    });
                self.p.gpu_create(key, owner, bytes);
            }
            GpuOp::Destroy(resource) => {
                // SAFETY: a key only.
                unsafe {
                    oracle_source_profiler_gpu_destroy(ptr::without_provenance(gpu_resource(
                        resource,
                    )));
                }
                self.p.gpu_destroy(gpu_resource(resource));
            }
            GpuOp::OwnerGone(owner) => {
                // SAFETY: a key only.
                unsafe {
                    oracle_source_profiler_gpu_owner_gone(ptr::without_provenance(gpu_owner(
                        owner,
                    )));
                }
                self.p.gpu_owner_gone(gpu_owner(owner));
            }
        }
    }

    fn set_outputs(&self, list: &[EncOp]) {
        for (i, o) in list.iter().enumerate() {
            let [ns, calls, max_ns] = o.counters;
            // SAFETY: an oracle setting under ORACLE.
            unsafe {
                oracle_sp_set_output(i, o.serial, o.name, o.plugin, o.video, ns, calls, max_ns);
            }
        }
        // SAFETY: as above.
        unsafe { oracle_sp_set_output_count(list.len()) };
        *self.host.outputs.borrow_mut() = list
            .iter()
            .map(|o| OutputSample {
                serial: o.serial,
                name: OUTPUT_NAMES[o.name as usize].to_owned(),
                plugin: OUTPUT_PLUGINS[o.plugin as usize].map(str::to_owned),
                encoded: o.video,
                ns: o.counters[0],
                calls: o.counters[1],
                max_ns: o.counters[2],
            })
            .collect();
    }

    fn frame(&mut self, f: &FrameOp) {
        // SAFETY (whole function): as apply.
        unsafe {
            oracle_sp_set_next_ticks(f.gpu_ticks.is_some(), f.gpu_ticks.unwrap_or(0));
            oracle_sp_set_range(f.disjoint, f.frequency);
            oracle_sp_set_null_handles(f.null_handles);
        }
        self.host.next_ticks.set(f.gpu_ticks);
        self.host.range.set(RangeData {
            disjoint: f.disjoint,
            frequency: f.frequency,
        });
        self.host.null_handles.set(f.null_handles);

        // SAFETY: as apply.
        unsafe { oracle_source_profiler_frame_begin() };
        self.p.frame_begin();
        for i in 0..3 {
            if let Some(delta) = f.ticks[i] {
                self.timed(delta);
                let src = self.sources[i];
                // SAFETY: as apply.
                unsafe {
                    let s = oracle_source_profiler_source_tick_start();
                    oracle_source_profiler_source_tick_end(src, s);
                }
                let s = self.p.source_tick_start(&self.host);
                self.p.source_tick_end(src.addr(), s, &self.host);
            }
        }
        // SAFETY: as apply.
        unsafe { oracle_source_profiler_render_begin() };
        self.p.render_begin(&self.host);
        let mut pass = 0usize;
        if f.nest && !f.renders[0].is_empty() {
            let outer = self.pass_begin(f, &mut pass);
            for i in 1..3 {
                for &delta in &f.renders[i] {
                    let inner = self.pass_begin(f, &mut pass);
                    self.pass_end(i, delta, inner);
                }
            }
            self.pass_end(0, f.renders[0][0], outer);
            for &delta in &f.renders[0][1..] {
                let p = self.pass_begin(f, &mut pass);
                self.pass_end(0, delta, p);
            }
        } else {
            for i in 0..3 {
                for &delta in &f.renders[i] {
                    let p = self.pass_begin(f, &mut pass);
                    self.pass_end(i, delta, p);
                }
            }
        }
        // SAFETY: as apply.
        unsafe { oracle_source_profiler_render_end() };
        self.p.render_end(&self.host);
        // SAFETY: as apply.
        unsafe { oracle_source_profiler_frame_collect() };
        self.p.frame_collect(&self.host);
    }

    /// Starts a render pass on both sides; its timer reports pass `pass`'s
    /// ticks. The CPU time is pushed at [`Pair::pass_end`].
    fn pass_begin(&mut self, f: &FrameOp, pass: &mut usize) -> PassStart {
        let k = *pass;
        *pass += 1;
        let gap = f.gpu_gap != 0 && k.is_multiple_of(f.gpu_gap);
        let ticks = f
            .gpu_ticks
            .filter(|_| !gap)
            .map(|t| t.wrapping_add(f.gpu_step.wrapping_mul(u64::try_from(k).unwrap_or(0))));
        // SAFETY: as apply.
        unsafe { oracle_sp_set_next_ticks(ticks.is_some(), ticks.unwrap_or(0)) };
        self.host.next_ticks.set(ticks);
        // The begin hooks read the clock first: push the start now.
        self.push_time(self.clock);
        let mut c_timer: *mut c_void = ptr::null_mut();
        // SAFETY: as apply; the timer out-pointer is a local.
        let c_start = unsafe { oracle_source_profiler_source_render_begin(&raw mut c_timer) };
        let (start, timer) = self.p.source_render_begin(&self.host).unwrap_or((0, 0));
        PassStart {
            c_start,
            c_timer,
            start,
            timer,
            clock: self.clock,
        }
    }

    /// Ends a pass of source `i` that took `delta` on the CPU.
    fn pass_end(&mut self, i: usize, delta: u64, s: PassStart) {
        self.push_time(s.clock.wrapping_add(delta));
        self.clock = self.clock.wrapping_add(1_000_000_007);
        let src = self.sources[i];
        // SAFETY: as apply.
        unsafe { oracle_source_profiler_source_render_end(src, s.c_start, s.c_timer) };
        self.p
            .source_render_end(src.addr(), s.start, s.timer, &self.host);
    }

    fn run(&mut self, op: &Op) {
        match op {
            Op::Frame(f) => self.frame(f),
            other => self.apply(other),
        }
    }

    /// Everything observable, compared; `step` names the operation.
    fn compare(&self, step: &str) {
        let h = &self.host;
        // SAFETY (whole function): oracle reads under ORACLE, into locals.
        unsafe {
            let (mut en, mut gpu, mut idx, mut samples) = (false, false, 0u8, 0u64);
            let mut ranges = [0usize; 2];
            oracle_sp_state(
                &raw mut en,
                &raw mut gpu,
                &raw mut idx,
                ranges.as_mut_ptr(),
                &raw mut samples,
            );
            assert_eq!(oracle_sp_frame_buffer_size(), FRAME_BUFFER_SIZE);
            assert_eq!(
                (en, gpu, usize::from(idx), ranges, samples),
                (
                    self.p.is_enabled(),
                    self.p.is_gpu_enabled(),
                    self.p.timer_ranges().0,
                    self.p.timer_ranges().1,
                    self.p.samples_per_entry()
                ),
                "state after {step}"
            );
            assert_eq!(
                oracle_sp_samples_count(),
                self.p.sampled_sources().len(),
                "sample count after {step}"
            );
            assert_eq!(
                oracle_sp_entries_count(),
                self.p.entry_sources().len(),
                "entry count after {step}"
            );

            for (i, &src) in self.sources.iter().enumerate() {
                assert_eq!(
                    oracle_samples(src),
                    self.p.samples(src.addr()).map(|s| {
                        (
                            s.frame_idx,
                            s.frames
                                .map(|f| (f.tick, f.render_cpu, f.render_timers))
                                .to_vec(),
                        )
                    }),
                    "samples of source {i} after {step}"
                );
                assert_eq!(
                    oracle_entry(src),
                    self.p.entry(src.addr()).map(|e| rings(&e)),
                    "entry of source {i} after {step}"
                );
                assert_eq!(
                    oracle_fill(src),
                    rust_fill(self.p.fill_result(src.addr(), h)),
                    "fill_result of source {i} after {step}"
                );
            }
            let unknown = 0x77usize;
            assert_eq!(
                oracle_fill(ptr::with_exposed_provenance_mut(unknown)),
                rust_fill(self.p.fill_result(unknown, h)),
                "fill_result of an unknown source after {step}"
            );

            let mut out = vec![0usize; 4096];
            let n = oracle_sp_take_destroyed_timers(out.as_mut_ptr(), out.len());
            let mut c_timers = out[..n].to_vec();
            let mut r_timers = std::mem::take(&mut *h.destroyed_timers.borrow_mut());
            c_timers.sort_unstable();
            r_timers.sort_unstable();
            assert_eq!(c_timers, r_timers, "destroyed timers after {step}");
            let n = oracle_sp_take_destroyed_ranges(out.as_mut_ptr(), out.len());
            let mut c_ranges = out[..n].to_vec();
            let mut r_ranges = std::mem::take(&mut *h.destroyed_ranges.borrow_mut());
            c_ranges.sort_unstable();
            r_ranges.sort_unstable();
            assert_eq!(c_ranges, r_ranges, "destroyed ranges after {step}");

            assert_eq!(
                oracle_sp_warnings(),
                h.warnings.get(),
                "warnings after {step}"
            );
            self.compare_late_and_self(step);
            self.compare_run(step);
            assert_eq!(oracle_sp_context_depth(), 0, "C context after {step}");
            assert_eq!(h.depth.get(), 0, "Rust context after {step}");
            assert_eq!(
                oracle_sp_pending_times(),
                h.times.borrow().len(),
                "clock readings after {step}"
            );
            while oracle_sp_pending_times() > 0 {
                oracle_sp_gettime_ns();
            }
            h.times.borrow_mut().clear();
        }
    }

    /// The run's status and results JSON and its signals (#5939).
    fn compare_run(&self, step: &str) {
        let h = &self.host;
        // SAFETY: oracle reads under ORACLE, into locals.
        let c_json = |results: bool| unsafe {
            let mut text = vec![0u8; 1 << 16];
            let n = oracle_sp_run_json(results, text.as_mut_ptr().cast(), text.len());
            assert!(n < text.len(), "run JSON fits");
            text.truncate(n);
            String::from_utf8_lossy(&text).into_owned()
        };
        assert_eq!(
            c_json(false),
            status_json(&self.p.run_status()),
            "run status after {step}"
        );
        assert_eq!(
            c_json(true),
            results_json(&self.p.run_results()),
            "run results after {step}"
        );
        // SAFETY: an oracle counter under ORACLE.
        let c_finished = unsafe { oracle_sp_run_finished() };
        assert_eq!(c_finished, h.run_finished.get(), "run signals after {step}");
        // The run's start and end lines (#5956), the same text in order.
        // SAFETY: oracle reads under ORACLE, into a local.
        let c_info = unsafe {
            let mut text = vec![0u8; 1 << 16];
            let n = oracle_sp_take_info_lines(text.as_mut_ptr().cast(), text.len());
            assert!(n < text.len(), "info lines fit");
            text.truncate(n);
            String::from_utf8_lossy(&text).into_owned()
        };
        let rust_info = std::mem::take(&mut *h.info_lines.borrow_mut());
        assert_eq!(c_info, rust_info, "run info lines after {step}");
    }

    /// `source_profiler_free()` on both sides: the plugin totals block
    /// (#5936) must be the same text, in the same order.
    fn free_and_compare(&self, step: &str) -> String {
        let h = &self.host;
        // SAFETY: oracle calls under ORACLE, into a local.
        let c = unsafe {
            oracle_source_profiler_free();
            let mut text = vec![0u8; 1 << 16];
            let n = oracle_sp_take_info_lines(text.as_mut_ptr().cast(), text.len());
            assert!(n < text.len(), "info lines fit");
            text.truncate(n);
            String::from_utf8_lossy(&text).into_owned()
        };
        self.p.free(h);
        let rust = std::mem::take(&mut *h.info_lines.borrow_mut());
        assert_eq!(c, rust, "plugin totals block after {step}");
        rust
    }

    /// The late lines and the self times (#5890, #5903).
    fn compare_late_and_self(&self, step: &str) {
        let h = &self.host;
        // SAFETY (whole function): oracle reads under ORACLE, into locals.
        unsafe {
            let mut text = vec![0u8; 1 << 16];
            let n = oracle_sp_take_late_lines(text.as_mut_ptr().cast(), text.len());
            assert!(n < text.len(), "late lines fit");
            text.truncate(n);
            // Sources come in hash order in the C and in address order in
            // the port; within a source, the tick line comes first in both.
            let sorted = |text: &str| {
                let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
                lines.sort();
                lines
            };
            assert_eq!(
                sorted(&String::from_utf8_lossy(&text)),
                sorted(&std::mem::take(&mut *h.late_lines.borrow_mut())),
                "late lines after {step}"
            );
            for (i, &src) in self.sources.iter().enumerate() {
                assert_eq!(
                    oracle_self_times(src),
                    self.p
                        .samples(src.addr())
                        .map(|s| s.frames.map(|f| f.render_self).to_vec()),
                    "self times of source {i} after {step}"
                );
            }
        }
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        // SAFETY: under ORACLE; drop the oracle's state before its sources.
        unsafe {
            oracle_sp_reset();
            for s in self.sources {
                oracle_sp_source_free(s);
            }
        }
    }
}

type SampleView = (usize, Vec<(u64, Vec<u64>, Vec<Handle>)>);

/// # Safety
///
/// Under ORACLE.
unsafe fn oracle_self_times(src: *mut c_void) -> Option<Vec<Vec<u64>>> {
    let mut frames = Vec::new();
    for frame in 0..FRAME_BUFFER_SIZE {
        let mut out = vec![0u64; 64];
        let mut num = 0usize;
        // SAFETY: locals sized as passed.
        if !unsafe { oracle_sp_sample_self(src, frame, out.as_mut_ptr(), out.len(), &raw mut num) }
        {
            return None;
        }
        out.truncate(num);
        frames.push(out);
    }
    Some(frames)
}
type RingView = (Vec<u64>, usize, usize);

/// # Safety
///
/// Under ORACLE.
unsafe fn oracle_samples(src: *mut c_void) -> Option<SampleView> {
    let mut frames = Vec::new();
    let mut frame_idx = 0u8;
    for frame in 0..FRAME_BUFFER_SIZE {
        let (mut tick, mut cpu_num, mut timers_num) = (0u64, 0usize, 0usize);
        let mut cpu = vec![0u64; 64];
        let mut timers = vec![0usize; 64];
        // SAFETY: locals sized as passed.
        let found = unsafe {
            oracle_sp_sample(
                src,
                frame,
                &raw mut frame_idx,
                &raw mut tick,
                cpu.as_mut_ptr(),
                cpu.len(),
                &raw mut cpu_num,
                timers.as_mut_ptr(),
                timers.len(),
                &raw mut timers_num,
            )
        };
        if !found {
            return None;
        }
        cpu.truncate(cpu_num);
        timers.truncate(timers_num);
        frames.push((tick, cpu, timers));
    }
    Some((usize::from(frame_idx), frames))
}

/// # Safety
///
/// Under ORACLE.
unsafe fn oracle_entry(src: *mut c_void) -> Option<Vec<RingView>> {
    let mut out = Vec::new();
    for which in 0..RINGS {
        let mut values = vec![0u64; 4096];
        let (mut num, mut idx, mut cap) = (0usize, 0usize, 0usize);
        // SAFETY: locals sized as passed.
        let found = unsafe {
            oracle_sp_entry_ring(
                src,
                which as core::ffi::c_int,
                values.as_mut_ptr(),
                values.len(),
                &raw mut num,
                &raw mut idx,
                &raw mut cap,
            )
        };
        if !found {
            return None;
        }
        values.truncate(num);
        out.push((values, idx, cap));
    }
    Some(out)
}

fn rings(e: &Entry) -> Vec<RingView> {
    [
        &e.tick,
        &e.render_cpu,
        &e.render_gpu,
        &e.render_cpu_sum,
        &e.render_gpu_sum,
        &e.async_frame_ts,
        &e.async_rendered_ts,
    ]
    .iter()
    .map(|b| (b.values().to_vec(), b.idx(), b.capacity()))
    .collect()
}

/// What a C `fill_result` call shows: the return value and the result's
/// bytes (a sentinel shows an untouched result).
type FillView = (bool, [u64; 14]);

const SENTINEL: u64 = 0xABAB_ABAB_ABAB_ABAB;

fn result_words(r: &OracleProfilerResult) -> [u64; 14] {
    [
        r.tick_avg,
        r.tick_max,
        r.render_avg,
        r.render_max,
        r.render_gpu_avg,
        r.render_gpu_max,
        r.render_sum,
        r.render_gpu_sum,
        r.async_input.to_bits(),
        r.async_rendered.to_bits(),
        r.async_input_best,
        r.async_input_worst,
        r.async_rendered_best,
        r.async_rendered_worst,
    ]
}

fn sentinel() -> OracleProfilerResult {
    let s = SENTINEL;
    let f = f64::from_bits(SENTINEL);
    OracleProfilerResult {
        tick_avg: s,
        tick_max: s,
        render_avg: s,
        render_max: s,
        render_gpu_avg: s,
        render_gpu_max: s,
        render_sum: s,
        render_gpu_sum: s,
        async_input: f,
        async_rendered: f,
        async_input_best: s,
        async_input_worst: s,
        async_rendered_best: s,
        async_rendered_worst: s,
    }
}

/// # Safety
///
/// Under ORACLE.
unsafe fn oracle_fill(src: *mut c_void) -> FillView {
    let mut r = sentinel();
    // SAFETY: a local result.
    let ok = unsafe { oracle_source_profiler_fill_result(src, &raw mut r) };
    (ok, result_words(&r))
}

fn to_oracle(r: &ProfilerResult) -> OracleProfilerResult {
    OracleProfilerResult {
        tick_avg: r.tick_avg,
        tick_max: r.tick_max,
        render_avg: r.render_avg,
        render_max: r.render_max,
        render_gpu_avg: r.render_gpu_avg,
        render_gpu_max: r.render_gpu_max,
        render_sum: r.render_sum,
        render_gpu_sum: r.render_gpu_sum,
        async_input: r.async_input,
        async_rendered: r.async_rendered,
        async_input_best: r.async_input_best,
        async_input_worst: r.async_input_worst,
        async_rendered_best: r.async_rendered_best,
        async_rendered_worst: r.async_rendered_worst,
    }
}

fn rust_fill(fill: Fill) -> FillView {
    match fill {
        Fill::Disabled => (false, result_words(&sentinel())),
        Fill::Missing => (false, [0; 14]),
        Fill::Found(r) => (true, result_words(&to_oracle(&r))),
    }
}

/// Runs `ops` on both sides, then frees both; the late lines written,
/// and those with a count.
fn run_sequence(reset: (u32, u32), ops: &[Op]) -> (usize, usize) {
    run_sequence_with_totals(reset, ops).0
}

/// As [`run_sequence`], also returning the plugin totals block that
/// `source_profiler_free()` wrote on both sides (#5936).
fn run_sequence_with_totals(reset: (u32, u32), ops: &[Op]) -> ((usize, usize), String) {
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(reset.0, reset.1);
    pair.compare("the first video reset");
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
    }
    let late = pair.host.late_written.get();
    let block = pair.free_and_compare("the last op");
    (late, block)
}

// ---------------------------------------------------------------------------
// fixed sequences

fn frame_all(tick: u64, render: u64, gpu_ticks: Option<u64>) -> Op {
    Op::Frame(FrameOp {
        ticks: [Some(tick); 3],
        renders: [vec![render, render / 2], vec![render], vec![]],
        gpu_ticks,
        disjoint: false,
        frequency: 1_000_000,
        null_handles: false,
        gpu_step: 0,
        gpu_gap: 0,
        nest: false,
    })
}

#[test]
fn parity_cpu_frames_fill_and_wrap_rings() {
    let mut ops = vec![Op::Enable(true)];
    for n in 0..12 {
        ops.push(frame_all(10 + n, 100 + 7 * n, None));
        ops.push(Op::Async(1, 1_000 + 33 * n * n));
        ops.push(Op::LastAsync(1, 500 + 10 * n));
    }
    ops.push(Op::Remove(2));
    ops.push(frame_all(1, 1, None));
    ops.push(Op::Enable(false));
    ops.push(frame_all(1, 1, None));
    // 1/2 fps: rings of 5, wrapped twice
    run_sequence((1, 2), &ops);
}

#[test]
fn parity_gpu_frames() {
    let mut ops = vec![Op::Enable(true), Op::GpuEnable(true)];
    for n in 0..8 {
        ops.push(frame_all(10, 100, Some(1_000 * (n + 1))));
    }
    ops.push(Op::Frame(FrameOp {
        ticks: [Some(1); 3],
        renders: [vec![1], vec![2], vec![3]],
        gpu_ticks: None,
        disjoint: true,
        frequency: 1,
        null_handles: false,
        gpu_step: 0,
        gpu_gap: 0,
        nest: false,
    }));
    ops.push(frame_all(10, 100, Some(7)));
    ops.push(Op::GpuEnable(false));
    ops.push(frame_all(10, 100, Some(7)));
    ops.push(frame_all(10, 100, Some(7)));
    ops.push(Op::Remove(0));
    ops.push(Op::Reset(30, 1));
    run_sequence((30, 1), &ops);
}

#[test]
fn parity_late_lines_and_their_rate_limit() {
    // 1 fps: a limit of 1 s and a window of 60 frames. Every source is
    // late in its tick and render on most frames, so the window runs out
    // twice with counts; a removal and a new frame rate restart it.
    let window = LATE_WINDOW_SECONDS;
    let slow = || {
        Op::Frame(FrameOp {
            ticks: [Some(1_100_000_000), Some(2), Some(1_000_000_001)],
            renders: [vec![600_000_000, 600_000_000], vec![1_000_000_000], vec![3]],
            gpu_ticks: None,
            disjoint: false,
            frequency: 1_000_000_000,
            null_handles: false,
            gpu_step: 0,
            gpu_gap: 0,
            nest: false,
        })
    };
    let mut ops = vec![Op::Enable(true)];
    for n in 0..2 * window + 5 {
        ops.push(slow());
        if n % 7 == 0 {
            ops.push(frame_all(1, 1, None));
        }
    }
    ops.push(Op::Remove(0));
    ops.push(slow());
    ops.push(slow());
    ops.push(Op::Reset(2, 1));
    ops.push(slow());
    ops.push(slow());
    let (lines, counted) = run_sequence((1, 1), &ops);
    // Three phases late in three windows, the last two with a count; then
    // a new window for source 0 after its removal (tick and render), and
    // for every source after the reset, where the limit is 0.5 s and the
    // render of source 1 is late too.
    assert_eq!(
        (lines, counted),
        (3 * 3 + 2 + 4, 3 * 2),
        "{lines} lines, {counted} counted"
    );
}

#[test]
fn parity_plugin_totals_block() {
    // Source 2 is async, so it comes from "oracle-plugin"; 0 and 1 are
    // core. At 1 fps, the slow frames are late; a disable, a removal and a
    // new frame rate keep the totals.
    let slow = || {
        Op::Frame(FrameOp {
            ticks: [Some(1_100_000_000), Some(2), Some(5)],
            renders: [vec![600_000_000, 600_000_000], vec![7], vec![300_000_000]],
            gpu_ticks: None,
            disjoint: false,
            frequency: 1_000_000_000,
            null_handles: false,
            gpu_step: 0,
            gpu_gap: 0,
            nest: false,
        })
    };
    let mut ops = vec![Op::Enable(true)];
    for n in 0..9 {
        ops.push(if n % 3 == 0 {
            slow()
        } else {
            frame_all(3, 40, None)
        });
    }
    ops.push(Op::Enable(false));
    ops.push(frame_all(3, 40, None));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::Enable(true));
    ops.push(slow());
    ops.push(Op::Remove(1));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::Reset(30, 1));
    ops.push(slow());
    ops.push(frame_all(3, 40, None));
    let (_, block) = run_sequence_with_totals((1, 1), &ops);
    let lines: Vec<&str> = block.lines().collect();
    assert_eq!(lines.len(), 3, "a header and two plugins: {block}");
    assert!(
        lines[0].starts_with("Source profiler: plugin totals over "),
        "{block}"
    );
    assert!(lines[1].starts_with("  core: "), "{block}");
    assert!(lines[2].starts_with("  oracle-plugin: "), "{block}");
}

#[test]
fn parity_settings_calls() {
    // Settings calls (#6085): none while the profiler is off, the session
    // totals while it is on, a run's rows per object kind, name and plugin,
    // a plugin with only settings calls, and a call over 2^32 ns.
    let ops = vec![
        Op::Settings(false, 0, 0, 0, 5_000_000),
        Op::Enable(true),
        frame_all(3, 40, None),
        Op::Settings(false, 0, 0, 0, 1_000_000),
        Op::RunStart(false, 0),
        Op::Settings(false, 0, 0, 0, 2_000_000),
        Op::Settings(true, 0, 0, 0, 30_000_000),
        Op::Settings(false, 1, 0, 0, 2_000_000),
        Op::Settings(false, 2, 1, 2, 3_000_000),
        Op::Settings(true, 2, 2, 3, (1u64 << 32) + 7),
        frame_all(3, 40, None),
        Op::RunStop,
        Op::Settings(false, 0, 3, 1, 9_000_000),
        frame_all(3, 40, None),
    ];
    let (_, block) = run_sequence_with_totals((30, 1), &ops);
    assert!(
        block.contains("settings: update 1 call, max 3.00 ms"),
        "{block}"
    );
    assert!(
        block.contains("properties 1 call, max 4294.96 ms"),
        "{block}"
    );
}

#[test]
fn parity_gpu_memory() {
    // GPU memory (#6087): resources before a run, sources and core, a
    // missed destroy, a source gone with a leak and a new owner at its
    // address, a late destroy, an unknown destroy, a run's end, and the
    // totals block with what was not freed.
    let cam = Some((0, 0, 0));
    let overlay = Some((1, 1, 0));
    let ops = vec![
        Op::Gpu(GpuOp::Create(0, cam, 8_000_000)),
        Op::Gpu(GpuOp::Create(1, None, 2_000_000)),
        Op::Enable(true),
        frame_all(3, 40, None),
        Op::RunStart(false, 0),
        Op::Gpu(GpuOp::Create(2, cam, 3_000_000)),
        Op::Gpu(GpuOp::Create(2, cam, 1_000_000)),
        Op::Gpu(GpuOp::Create(3, overlay, 6_000_000)),
        Op::Gpu(GpuOp::Destroy(3)),
        Op::Gpu(GpuOp::Destroy(6)),
        Op::Gpu(GpuOp::OwnerGone(0)),
        Op::Gpu(GpuOp::Create(4, Some((0, 2, 3)), 1_234_567)),
        Op::Gpu(GpuOp::Destroy(2)),
        Op::Gpu(GpuOp::OwnerGone(3)),
        frame_all(3, 40, None),
        Op::RunStop,
        Op::Gpu(GpuOp::Create(5, overlay, 500_000)),
        frame_all(3, 40, None),
    ];
    let (_, block) = run_sequence_with_totals((30, 1), &ops);
    assert!(
        block.contains("gpu memory: peak 15.00 MB, 2 resources (8.50 MB) not freed"),
        "Cam and Overlay are obs-x264: {block}"
    );
    assert!(
        block.contains("  core: ") && block.contains("gpu memory: peak 3.23 MB\n"),
        "core and the owner without a plugin: {block}"
    );
}

#[test]
fn parity_runs_and_their_json() {
    // At 2 fps a 1 s run is 2 profiled frames. A timed run ends and
    // signals, a restart drops its results, a removed source keeps its
    // line, and the setting and a run overlap (#5939).
    let mut ops = vec![
        Op::RunStart(false, 1),
        frame_all(3, 40, None),
        frame_all(3, 40, None),
        frame_all(3, 40, None),
        frame_all(3, 40, None),
        Op::Enable(true),
        Op::RunStart(true, 0),
    ];
    for _ in 0..4 {
        ops.push(frame_all(5, 900_000_000, Some(7)));
    }
    ops.push(Op::Remove(1));
    ops.push(frame_all(5, 30, Some(7)));
    ops.push(Op::Enable(false));
    ops.push(frame_all(5, 30, Some(7)));
    ops.push(Op::RunStop);
    ops.push(frame_all(5, 30, None));
    ops.push(frame_all(5, 30, None));
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(2, 1);
    pair.compare("the first video reset");
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
    }
    assert_eq!(pair.host.run_finished.get(), 1, "one timed run ended");
    let results = pair.p.run_results();
    assert!(!results.active);
    assert!(results.frames > 0);
    assert!(results.sources.iter().any(|s| s.removed), "{results:?}");
    pair.free_and_compare("the last op");
}

#[test]
fn parity_gpu_self_time_of_nested_passes() {
    // Source 0 draws sources 1 and 2 inside its first pass, as a scene
    // does (#5957). Each pass reports other ticks; a gap, a frame without
    // data, a disjoint frame, a removal and a run without GPU timing come
    // in between. Both sides must give the same GPU self times in the run
    // results and the totals block.
    let nested = |gpu_ticks: Option<u64>, gpu_step: u64, gpu_gap: usize, disjoint: bool| {
        Op::Frame(FrameOp {
            ticks: [Some(5); 3],
            renders: [vec![40, 20], vec![30], vec![10, 10]],
            gpu_ticks,
            gpu_step,
            gpu_gap,
            nest: true,
            disjoint,
            frequency: 1_000_000,
            null_handles: false,
        })
    };
    let mut ops = vec![Op::RunStart(true, 0)];
    for n in 0..6u64 {
        // The outer pass is created first, so it reports the least: the
        // self time of source 0 is clamped at 0 when the step is large.
        ops.push(nested(Some(9_000 + n), 100 * (n % 3), 0, false));
    }
    ops.push(nested(Some(9_000), 50, 2, false));
    ops.push(nested(None, 0, 0, false));
    ops.push(nested(Some(9_000), 50, 0, true));
    ops.push(nested(Some(9_000), 50, 0, false));
    ops.push(Op::Remove(2));
    ops.push(nested(Some(9_000), 50, 0, false));
    ops.push(nested(Some(9_000), 50, 0, false));
    ops.push(Op::RunStop);
    ops.push(Op::RunStart(false, 0));
    ops.push(nested(Some(9_000), 50, 0, false));
    ops.push(nested(Some(9_000), 50, 0, false));
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(30, 1);
    pair.compare("the first video reset");
    let mut gpu_seen = false;
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
        gpu_seen |= pair
            .p
            .run_results()
            .sources
            .iter()
            .any(|s| s.gpu_frames > 0);
    }
    assert!(gpu_seen, "a run had GPU self times");
    pair.free_and_compare("the last op");
}

#[test]
fn parity_video_queues_in_a_run_and_the_totals() {
    // Source 1 is the async one (#5992): its counters move between frames,
    // drops and refusals wrap at 2^32, the source is removed and comes back
    // with new samples, and a run with the frame queue ends.
    let mut ops = vec![Op::RunStart(false, 0)];
    let mut received = u32::MAX - 3;
    for n in 0..12u32 {
        received = received.wrapping_add(n % 3);
        ops.push(Op::Queue(1, [n % 5, received, 2 * n, n / 4]));
        if n % 2 == 0 {
            ops.push(Op::LastAsync(1, 100 + u64::from(n)));
        }
        ops.push(frame_all(3, 40, None));
    }
    ops.push(Op::Remove(1));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::Queue(1, [7, 9, 9, 9]));
    ops.push(frame_all(3, 40, None));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::RunStop);
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(30, 1);
    pair.compare("the first video reset");
    let mut queue_seen = false;
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
        queue_seen |= pair
            .p
            .run_results()
            .sources
            .iter()
            .any(|s| s.queue.is_some());
    }
    assert!(queue_seen, "a run had a frame queue");
    pair.free_and_compare("the last op");
}

#[test]
fn parity_audio_filters_in_a_run_and_the_totals() {
    // Source 2 becomes a filter with filter_audio (#6015): its counters
    // move between frames, the totals wrap at 2^32, the slowest call goes
    // back to 0 at each read, the filter is removed and comes back.
    let mut ops = vec![Op::RunStart(false, 0)];
    let mut ns = u32::MAX - 2_000_000;
    for n in 0..12u32 {
        ns = ns.wrapping_add(250_000 * (n % 3));
        ops.push(Op::AudioFilter(2, [ns, 10 * n, 20_000 * (n % 4)]));
        ops.push(frame_all(3, 40, None));
    }
    ops.push(Op::Remove(2));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::AudioFilter(2, [7, 9, 9]));
    ops.push(frame_all(3, 40, None));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::RunStop);
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(30, 1);
    pair.compare("the first video reset");
    let mut filter_seen = false;
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
        filter_seen |= pair
            .p
            .run_results()
            .sources
            .iter()
            .any(|s| s.audio_filter.is_some_and(|f| f.calls != 0));
    }
    assert!(filter_seen, "a run had audio filter time");
    pair.free_and_compare("the last op");
}

#[test]
fn parity_encoders_in_a_run_and_the_totals() {
    // Two encoders of two plugins and one with no plugin (#6046): the
    // counters move between frames and wrap at 2^32, the slowest call goes
    // back to 0 at each read, an encoder is destroyed and a new one with
    // the same name gets a new serial number, one never has a call.
    let mut ops = vec![Op::RunStart(false, 0)];
    let mut ns = u32::MAX - 2_000_000;
    for n in 0..12u32 {
        ns = ns.wrapping_add(250_000 * (n % 3));
        let mut list = vec![
            enc(1, 0, 0, true, [ns, 10 * n, 20_000 * (n % 4)]),
            enc(4, 3, 3, false, [5, 5, 0]),
        ];
        if n < 6 {
            list.push(enc(2, 1, 1, false, [3_000 * n, n, 1_000 * (n % 2)]));
        } else {
            list.push(enc(3, 1, 1, false, [7_000 * (n - 6), 2 * (n - 6), 900]));
        }
        ops.push(Op::Encoders(list));
        ops.push(frame_all(3, 40, None));
    }
    ops.push(Op::Encoders(vec![enc(3, 1, 1, false, [99_000, 20, 50])]));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::RunStop);
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(30, 1);
    pair.compare("the first video reset");
    let mut encoders_seen = false;
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
        encoders_seen |= pair.p.run_results().encoders.len() >= 3;
    }
    assert!(encoders_seen, "a run had encoder time");
    pair.free_and_compare("the last op");
}

#[test]
fn parity_outputs_in_a_run_and_the_totals() {
    // An encoded and a raw output of two plugins and one with no plugin
    // (#6057), as parity_encoders_in_a_run_and_the_totals, with encoders of
    // the same plugin beside them: the two lists add to their own fields.
    let mut ops = vec![Op::RunStart(false, 0)];
    let mut ns = u32::MAX - 2_000_000;
    for n in 0..12u32 {
        ns = ns.wrapping_add(250_000 * (n % 3));
        let mut list = vec![
            enc(1, 0, 0, true, [ns, 10 * n, 20_000 * (n % 4)]),
            enc(4, 3, 3, false, [5, 5, 0]),
        ];
        if n < 6 {
            list.push(enc(2, 1, 1, false, [3_000 * n, n, 1_000 * (n % 2)]));
        } else {
            list.push(enc(3, 1, 1, false, [7_000 * (n - 6), 2 * (n - 6), 900]));
        }
        ops.push(Op::Outputs(list));
        ops.push(Op::Encoders(vec![enc(
            9,
            1,
            1,
            false,
            [4_000 * n, 3 * n, 700],
        )]));
        ops.push(frame_all(3, 40, None));
    }
    ops.push(Op::Outputs(vec![enc(3, 1, 1, false, [99_000, 20, 50])]));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::RunStop);
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(30, 1);
    pair.compare("the first video reset");
    let mut outputs_seen = false;
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
        outputs_seen |= pair.p.run_results().outputs.len() >= 3;
    }
    assert!(outputs_seen, "a run had output time");
    pair.free_and_compare("the last op");
}

#[test]
fn parity_a_filter_with_audio_has_no_audio_queue() {
    // Source 0 has audio and becomes a filter with filter_audio (#6015):
    // from then on it has audio filter time and no audio queue.
    let ops = vec![
        Op::RunStart(false, 0),
        Op::Audio(0, [480, 0, 0, 0]),
        frame_all(3, 40, None),
        frame_all(3, 40, None),
        Op::AudioFilter(0, [1_000, 2, 500]),
        frame_all(3, 40, None),
        Op::Audio(0, [960, 10, 96, 1]),
        Op::AudioFilter(0, [3_000, 4, 900]),
        frame_all(3, 40, None),
        frame_all(3, 40, None),
        Op::RunStop,
    ];
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(30, 1);
    pair.compare("the first video reset");
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
    }
    pair.free_and_compare("the last op");
}

#[test]
fn parity_audio_queues_in_a_run_and_the_totals() {
    // Source 0 has audio (#5996): its counters move between frames, the
    // totals wrap at 2^32, the source is removed and comes back.
    let mut ops = vec![Op::RunStart(false, 0)];
    let mut buffering = u32::MAX - 20;
    for n in 0..12u32 {
        buffering = buffering.wrapping_add(10 * (n % 3));
        ops.push(Op::Audio(0, [480 * (n % 4), buffering, 96 * n, n / 5]));
        ops.push(frame_all(3, 40, None));
    }
    ops.push(Op::Remove(0));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::Audio(0, [7, 9, 9, 9]));
    ops.push(frame_all(3, 40, None));
    ops.push(frame_all(3, 40, None));
    ops.push(Op::RunStop);
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pair = Pair::new(30, 1);
    pair.compare("the first video reset");
    let mut audio_seen = false;
    for (n, op) in ops.iter().enumerate() {
        pair.run(op);
        pair.compare(&format!("op {n}: {op:?}"));
        audio_seen |= pair
            .p
            .run_results()
            .sources
            .iter()
            .any(|s| s.audio.is_some());
    }
    assert!(audio_seen, "a run had an audio queue");
    pair.free_and_compare("the last op");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn parity_random_sequences(
        reset in prop_oneof![(1u32..=3, 1u32..=2), (1u32..=120, 1u32..=1001)],
        ops in prop::collection::vec(op(), 0..60),
    ) {
        run_sequence(reset, &ops);
    }

    /// libobs sizes each GPU resource with gs_memory_texture_bytes() in
    /// libobs/graphics/gs-memory-size.h (#6087); `texture_bytes` is the
    /// Rust twin, saturation and the 1x1 levels included.
    #[test]
    fn parity_texture_bytes(
        width in prop_oneof![0u32..=4, 1u32..=8192, Just(u32::MAX)],
        height in prop_oneof![0u32..=4, 1u32..=8192, Just(u32::MAX)],
        depth in prop_oneof![0u32..=8, Just(u32::MAX)],
        bits_per_pixel in 0u32..=128,
        levels in prop_oneof![0u32..=16, Just(u32::MAX)],
    ) {
        // SAFETY: plain arithmetic, no state.
        let c = unsafe {
            oracle_gs_memory_texture_bytes(width, height, depth, bits_per_pixel, levels)
        };
        prop_assert_eq!(texture_bytes(width, height, depth, bits_per_pixel, levels), c);
    }

    #[test]
    fn parity_ucirclebuf(
        // capacity 0 is excluded: the C divides by zero on push
        capacity in 1usize..9,
        values in prop::collection::vec(any::<u64>(), 0..40),
    ) {
        let mut out = vec![0u64; capacity];
        let (mut num, mut idx) = (0usize, 0usize);
        // SAFETY: values and out sized as passed; no shared state.
        unsafe {
            oracle_sp_ucirclebuf_run(
                capacity,
                values.as_ptr(),
                values.len(),
                out.as_mut_ptr(),
                &raw mut num,
                &raw mut idx,
            );
        }
        out.truncate(num);
        let mut b = CircleBuf::new(capacity);
        for &v in &values {
            b.push(v);
        }
        prop_assert_eq!((b.values().to_vec(), b.idx(), b.capacity()), (out, idx, capacity));
    }

    #[test]
    fn parity_calculate(
        tick in prop::collection::vec(any::<u64>(), 0..12),
        cpu in prop::collection::vec((any::<u64>(), any::<u64>()), 0..12),
        gpu in prop::collection::vec((0u64..1 << 40, 0u64..1 << 40), 0..12),
        gpu_on in any::<bool>(),
        frames in prop::collection::vec(
            // small values repeat, so equal neighbours are common
            prop_oneof![3 => 1u64..1_000_000, 2 => 1u64..4, 1 => Just(0u64), 1 => any::<u64>()],
            0..12),
    ) {
        let mut tick_c = tick.clone();
        let (mut cpu_c, mut cpu_sum_c): (Vec<u64>, Vec<u64>) = cpu.iter().copied().unzip();
        let (mut gpu_c, mut gpu_sum_c): (Vec<u64>, Vec<u64>) = gpu.iter().copied().unzip();
        let mut frames_c = frames.clone();
        let mut c = OracleProfilerResult::default();
        // oracle_sp_calculate sets the oracle's static gpu_enabled for the
        // call, so it holds ORACLE like the sequences do (#1930).
        let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: each array sized as passed, read only; the oracle's
        // statics are under ORACLE.
        unsafe {
            oracle_sp_calculate(
                tick_c.as_mut_ptr(),
                tick_c.len(),
                cpu_c.as_mut_ptr(),
                cpu_sum_c.as_mut_ptr(),
                cpu_c.len(),
                gpu_c.as_mut_ptr(),
                gpu_sum_c.as_mut_ptr(),
                gpu_c.len(),
                gpu_on,
                frames_c.as_mut_ptr(),
                frames_c.len(),
                &raw mut c,
            );
        }
        let mut r = ProfilerResult::default();
        calculate_tick(&tick_c, &mut r);
        calculate_render(
            &cpu_c,
            &cpu_sum_c,
            gpu_on.then_some((gpu_c.as_slice(), gpu_sum_c.as_slice())),
            &mut r,
        );
        if let Some(fps) = calculate_fps(&frames_c) {
            r.async_input = fps.fps;
            r.async_input_best = fps.best;
            r.async_input_worst = fps.worst;
        }
        prop_assert_eq!(result_words(&to_oracle(&r)), result_words(&c));
    }
}

// ---------------------------------------------------------------------------
// Tier 2 layout

#[test]
fn profiler_result_layout_matches_c() {
    // SAFETY: pure size/offset queries.
    unsafe {
        assert_eq!(size_of::<profiler_result>(), oracle_sp_result_size());
        assert_eq!(align_of::<profiler_result>(), oracle_sp_result_align());
        let offsets = [
            core::mem::offset_of!(profiler_result, tick_avg),
            core::mem::offset_of!(profiler_result, tick_max),
            core::mem::offset_of!(profiler_result, render_avg),
            core::mem::offset_of!(profiler_result, render_max),
            core::mem::offset_of!(profiler_result, render_gpu_avg),
            core::mem::offset_of!(profiler_result, render_gpu_max),
            core::mem::offset_of!(profiler_result, render_sum),
            core::mem::offset_of!(profiler_result, render_gpu_sum),
            core::mem::offset_of!(profiler_result, async_input),
            core::mem::offset_of!(profiler_result, async_rendered),
            core::mem::offset_of!(profiler_result, async_input_best),
            core::mem::offset_of!(profiler_result, async_input_worst),
            core::mem::offset_of!(profiler_result, async_rendered_best),
            core::mem::offset_of!(profiler_result, async_rendered_worst),
        ];
        for (field, offset) in offsets.into_iter().enumerate() {
            assert_eq!(
                offset,
                oracle_sp_result_offset(field as core::ffi::c_int),
                "field {field}"
            );
        }
        assert_eq!(
            core::mem::offset_of!(obs_video_info_head, fps_num),
            oracle_sp_ovi_fps_num_offset()
        );
        assert_eq!(
            core::mem::offset_of!(obs_video_info_head, fps_den),
            oracle_sp_ovi_fps_den_offset()
        );
    }
}

// ---------------------------------------------------------------------------
// the shim, with the cargo-test stand-ins (no graphics, NULL timers)

/// The only test that touches the shim's process-wide profiler.
#[test]
fn shim_runs_without_graphics() {
    let mut b = 0u8;
    // A real zeroed source: the shim's async check reads its output flags
    // through the Rust `obs_source_get_output_flags` (#5340).
    // SAFETY: the oracle allocates it; it is freed at the end of the test.
    let src: *mut c_void = unsafe { oracle_sp_source_new(0) };
    let other: *mut c_void = (&raw mut b).cast();
    let mut r = profiler_result {
        tick_avg: 7,
        ..profiler_result::default()
    };
    let ovi = obs_video_info_head {
        graphics_module: ptr::null(),
        fps_num: 30,
        fps_den: 1,
    };

    // SAFETY (whole block): the shims with valid locals; `src` is a live
    // oracle source until its free, `other` only a key.
    unsafe {
        source_profiler_reset_video(&raw const ovi);
        assert!(!source_profiler_fill_result(src, &raw mut r));
        assert_eq!(r.tick_avg, 7, "disabled: untouched");
        assert!(source_profiler_get_result(src).is_null());
        assert_eq!(source_profiler_source_tick_start(), 0);

        source_profiler_gpu_enable(true);
        source_profiler_enable(true);
        source_profiler_gpu_enable(true);
        for _ in 0..3 {
            source_profiler_frame_begin();
            let start = source_profiler_source_tick_start();
            // os_gettime_ns() advances in steps of about 42 ns on Apple
            // silicon (24 MHz), and a tick of 0 is "no data" to the
            // collection: make the tick measurable.
            std::thread::sleep(std::time::Duration::from_micros(1));
            source_profiler_source_tick_end(src, start);
            source_profiler_render_begin();
            let mut timer: *mut c_void = other;
            let start = source_profiler_source_render_begin(&raw mut timer);
            assert!(timer.is_null(), "gs_timer_create stand-in returns NULL");
            source_profiler_source_render_end(src, start, timer);
            // a NULL out-pointer is not written (intentional difference)
            let start = source_profiler_source_render_begin(ptr::null_mut());
            source_profiler_source_render_end(src, start, ptr::null_mut());
            source_profiler_render_end();
            source_profiler_frame_collect();
        }
        source_profiler_async_frame_received(src);

        assert!(source_profiler_fill_result(src, &raw mut r));
        assert!(r.render_sum >= r.render_avg);
        assert_eq!(r.async_input, 0.0, "the zeroed source has no async flag");
        assert!(!source_profiler_fill_result(src, ptr::null_mut()));
        let got = source_profiler_get_result(src);
        assert!(!got.is_null());
        bfree(got.cast());

        r.tick_avg = 7;
        assert!(!source_profiler_fill_result(other, &raw mut r));
        assert_eq!(r, profiler_result::default(), "missing: zeroed");

        // the stand-in task queue runs the removal at once
        source_profiler_remove_source(src);
        assert!(!source_profiler_fill_result(src, &raw mut r));

        source_profiler_enable(false);
        source_profiler_frame_begin();
        source_profiler_frame_collect();
        r.tick_avg = 7;
        assert!(!source_profiler_fill_result(src, &raw mut r));
        assert_eq!(r.tick_avg, 7);
        source_profiler_remove_source(src);
        oracle_sp_source_free(src);
    }
}

// ---------------------------------------------------------------------------
// the shim's timer and timer-range calls, with obs-graphics linked

unsafe extern "C" {
    // The entry points the shim calls (ffi/source_profiler.rs), by the same
    // names: obs-graphics defines them, so a cargo-test stand-in for them
    // would be a second definition.
    fn gs_timer_destroy(timer: *mut c_void);
    fn gs_timer_range_destroy(range: *mut c_void);
    // The obs-c-oracle timer fixtures that obs-graphics' entry points log
    // through (oracle/timer_dispatch.c, oracle/timer_range_dispatch.c).
    fn oracle_td_run(
        context: bool,
        timer: bool,
        ticks: bool,
        op: u32,
        result: bool,
        write: bool,
        value: u64,
        output: *mut u64,
    ) -> bool;
    fn oracle_td_log() -> *const std::ffi::c_char;
    fn oracle_trd_run(
        context: bool,
        range: bool,
        disjoint: bool,
        frequency: bool,
        op: u32,
        result: bool,
        writes: u32,
        value_disjoint: bool,
        value: u64,
        out_disjoint: *mut bool,
        out_frequency: *mut u64,
    ) -> bool;
    fn oracle_trd_log() -> *const std::ffi::c_char;
}

/// `gs_timer_*` and `gs_timer_range_*` resolve to obs-graphics' dispatch,
/// not to do-nothing stand-ins: with no graphics context they log the
/// same debug line libobs does. Two definitions of these names broke the
/// `port_comparison` link (#4786, #4615).
#[test]
fn shim_timers_are_obs_graphics_dispatch() {
    let mut ticks = 0u64;
    let mut disjoint = false;
    let mut frequency = 0u64;
    // SAFETY: op 4 runs no entry point; it only clears this thread's
    // fixture logs and leaves no graphics context. The entry points take
    // NULL handles and return before touching them.
    let (timer_log, range_log) = unsafe {
        oracle_td_run(false, false, false, 4, false, false, 0, &raw mut ticks);
        oracle_trd_run(
            false,
            false,
            false,
            false,
            4,
            false,
            0,
            false,
            0,
            &raw mut disjoint,
            &raw mut frequency,
        );
        gs_timer_destroy(ptr::null_mut());
        gs_timer_range_destroy(ptr::null_mut());
        (
            std::ffi::CStr::from_ptr(oracle_td_log()).to_owned(),
            std::ffi::CStr::from_ptr(oracle_trd_log()).to_owned(),
        )
    };
    assert_eq!(
        timer_log.to_str(),
        Ok("gs_timer_destroy: called while not in a graphics context")
    );
    assert_eq!(
        range_log.to_str(),
        Ok("gs_timer_range_destroy: called while not in a graphics context")
    );
}
