//! C ABI for `libobs/util/source-profiler.c.h`.
//!
//! The four `EXPORT` functions of `util/source-profiler.h` are exported.
//! The eleven hooks `obs.c`, `obs-video.c` and `obs-source.c` call are
//! declared in `obs-internal.h` without `EXPORT`, so their shims stay hidden
//! (`libobs/cmake/rust-hidden.d`). The C file's other non-static names
//! (`ucirclebuf_*`, `source_samples_create`, `hm_*`) are used by nothing
//! else and hidden by `-fvisibility=hidden`; they have no shim.
//!
//! The profiler is one process-wide [`SourceProfiler`], as the C's statics.
//! [`LibobsHost`] is libobs for the safe core: the graphics context through
//! `obs_enter_graphics` / `obs_leave_graphics` (which do what the C's
//! `gs_enter_context(obs->video.graphics)` does, and nothing when there is
//! no graphics, where the C logs two debug lines), the async flag through
//! `obs_source_get_output_flags`, and the rest through the functions the C
//! calls. Cargo tests link stand-ins for them
//! (`obs-c-oracle/oracle/source_profiler_host.c`).
//!
//! Intentional difference: a NULL `timer` out-pointer to
//! `source_profiler_source_render_begin` is not written (C dereferences it).

use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use std::borrow::Cow;

use obs_util::ffi::bmem::{bfree, bmalloc};

use obs_callback::ffi::calldata::calldata;
use obs_callback::ffi::signal::{signal_handler, signal_handler_signal};

use crate::source_profiler::{
    AsyncCounters, AudioCounters, AudioFilterCounters, EncoderSample, Fill, GpuOwner, Handle, Host,
    OutputSample, ProfilerResult, RangeData, SettingsCall, SettingsObject, SourceLabel,
    SourceProfiler, results_json, status_json,
};
use crate::source_profiler_live::{LiveSourceKind, PassKind, live_gpu_tree_json};

/// `LOG_WARNING` in `util/base.h`.
const LOG_WARNING: c_int = 200;
/// `LOG_INFO` in `util/base.h`.
const LOG_INFO: c_int = 300;
/// `OBS_SOURCE_ASYNC_VIDEO` in `obs-source.h`.
const OBS_SOURCE_ASYNC_VIDEO: u32 = (1 << 2) | (1 << 0);
/// `OBS_SOURCE_TYPE_INPUT` in `obs-source.h`.
const OBS_SOURCE_TYPE_INPUT: c_int = 0;
/// `OBS_SOURCE_AUDIO` and `OBS_SOURCE_COMPOSITE` in `obs-source.h`.
const OBS_SOURCE_AUDIO: u32 = 1 << 1;
const OBS_SOURCE_COMPOSITE: u32 = 1 << 6;
/// `OBS_TASK_GRAPHICS` in `obs.h`.
const OBS_TASK_GRAPHICS: c_int = 1;

/// The profiler scope name; profiler names are compared by pointer, so this
/// is one static string, as the C's.
static COLLECT_NAME: &core::ffi::CStr = c"source_profiler_frame_collect";
static DISJOINT_WARNING: &core::ffi::CStr = c"GPU Timers were disjoint, discarding samples.";
static LINE_FORMAT: &core::ffi::CStr = c"%s";

static PROFILER: SourceProfiler = SourceProfiler::new();

/// `profiler_result_t` (`util/source-profiler.h`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[allow(non_camel_case_types)]
pub struct profiler_result {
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

impl From<ProfilerResult> for profiler_result {
    fn from(r: ProfilerResult) -> Self {
        Self {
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
}

/// The head of `struct obs_video_info` (`obs.h`): the profiler reads only
/// the frame rate. Never constructed here; read through the caller's
/// pointer.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_video_info_head {
    pub graphics_module: *const c_char,
    pub fps_num: u32,
    pub fps_den: u32,
}

type ObsTask = unsafe extern "C" fn(param: *mut c_void);

/// `struct obs_source_audio_filter_counters` (obs-internal.h, #6015).
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct AudioFilterCountersC {
    ns: u32,
    calls: u32,
    max_ns: u32,
}

/// `struct obs_encoder_profiler_info` (obs-internal.h, #6046).
#[repr(C)]
struct EncoderProfilerInfoC {
    serial: u64,
    name: *const c_char,
    plugin: *const c_char,
    video: bool,
    ns: u32,
    calls: u32,
    max_ns: u32,
}

type EncoderProfilerCb =
    unsafe extern "C" fn(param: *mut c_void, info: *const EncoderProfilerInfoC);

/// The walk's callback: one encoder into the `Vec<EncoderSample>` behind
/// `param`, its strings copied (they live only during the call).
///
/// # Safety
/// `param` is the `Vec` [`LibobsHost::encoders`] passes, `info` NULL or a
/// live info whose strings are NULL or NUL-terminated.
unsafe extern "C" fn encoder_list_add(param: *mut c_void, info: *const EncoderProfilerInfoC) {
    // SAFETY: the caller's contract.
    let (list, info) = unsafe { (&mut *param.cast::<Vec<EncoderSample>>(), info.as_ref()) };
    let Some(info) = info else {
        return;
    };
    list.push(EncoderSample {
        serial: info.serial,
        // SAFETY: the info's strings, live for this call.
        name: unsafe { owned(info.name) }.unwrap_or_default(),
        // SAFETY: as above.
        plugin: unsafe { owned(info.plugin) },
        video: info.video,
        ns: info.ns,
        calls: info.calls,
        max_ns: info.max_ns,
    });
}

/// `struct obs_output_profiler_info` (obs-internal.h, #6057).
#[repr(C)]
struct OutputProfilerInfoC {
    serial: u64,
    name: *const c_char,
    plugin: *const c_char,
    encoded: bool,
    ns: u32,
    calls: u32,
    max_ns: u32,
}

type OutputProfilerCb = unsafe extern "C" fn(param: *mut c_void, info: *const OutputProfilerInfoC);

/// The output walk's callback, as [`encoder_list_add`].
///
/// # Safety
/// `param` is the `Vec` [`LibobsHost::outputs`] passes, `info` NULL or a
/// live info whose strings are NULL or NUL-terminated.
unsafe extern "C" fn output_list_add(param: *mut c_void, info: *const OutputProfilerInfoC) {
    // SAFETY: the caller's contract.
    let (list, info) = unsafe { (&mut *param.cast::<Vec<OutputSample>>(), info.as_ref()) };
    let Some(info) = info else {
        return;
    };
    list.push(OutputSample {
        serial: info.serial,
        // SAFETY: the info's strings, live for this call.
        name: unsafe { owned(info.name) }.unwrap_or_default(),
        // SAFETY: as above.
        plugin: unsafe { owned(info.plugin) },
        encoded: info.encoded,
        ns: info.ns,
        calls: info.calls,
        max_ns: info.max_ns,
    });
}

/// `struct obs_source_audio_counters` (obs-internal.h, #5996).
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct AudioCountersC {
    queued: u32,
    sample_rate: u32,
    buffering_ms: u32,
    dropped: u32,
    restarts: u32,
}

/// `struct obs_source_async_counters` (obs-internal.h, #5992).
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct AsyncCountersC {
    queued: u32,
    received: u32,
    dropped: u32,
    refused: u32,
}

unsafe extern "C" {
    fn blog(level: c_int, fmt: *const c_char, ...);
    fn os_gettime_ns() -> u64;
    fn profile_start(name: *const c_char);
    fn profile_end(name: *const c_char);
    fn obs_enter_graphics();
    fn obs_leave_graphics();
    fn obs_queue_task(ty: c_int, task: ObsTask, param: *mut c_void, wait: bool);
    fn obs_source_get_output_flags(source: *const c_void) -> u32;
    fn obs_source_get_type(source: *const c_void) -> c_int;
    fn obs_source_get_last_async_ts(source: *const c_void) -> u64;
    fn obs_source_profiler_async_counters(source: *const c_void, out: *mut AsyncCountersC);
    fn obs_source_profiler_audio_counters(source: *const c_void, out: *mut AudioCountersC);
    fn obs_source_profiler_audio_filter_counters(
        source: *mut c_void,
        out: *mut AudioFilterCountersC,
    ) -> bool;
    fn obs_encoder_profiler_enum(cb: EncoderProfilerCb, param: *mut c_void);
    fn obs_output_profiler_enum(cb: OutputProfilerCb, param: *mut c_void);
    fn obs_get_audio() -> *mut c_void;
    fn audio_output_get_sample_rate(audio: *const c_void) -> u32;
    fn obs_source_get_name(source: *const c_void) -> *const c_char;
    fn obs_source_get_owner_mod_name(source: *const c_void) -> *const c_char;
    fn gs_timer_create() -> *mut c_void;
    fn gs_timer_destroy(timer: *mut c_void);
    fn gs_timer_begin(timer: *mut c_void);
    fn gs_timer_end(timer: *mut c_void);
    fn gs_timer_get_data(timer: *mut c_void, ticks: *mut u64) -> bool;
    fn gs_timer_range_create() -> *mut c_void;
    fn gs_timer_range_destroy(range: *mut c_void);
    fn gs_timer_range_begin(range: *mut c_void);
    fn gs_timer_range_end(range: *mut c_void);
    fn gs_timer_range_get_data(
        range: *mut c_void,
        disjoint: *mut bool,
        frequency: *mut u64,
    ) -> bool;
}

fn handle<T>(p: *const T) -> Handle {
    p.expose_provenance()
}

fn pointer(h: Handle) -> *mut c_void {
    ptr::with_exposed_provenance_mut(h)
}

/// A C string as an owned string; NULL is `None`.
///
/// # Safety
/// `s` is NULL or NUL-terminated and stays live for the call.
unsafe fn owned(s: *const c_char) -> Option<String> {
    // SAFETY: the caller's contract.
    unsafe { borrowed(s) }.map(Cow::into_owned)
}

/// The string `s`, copied only when it is not UTF-8.
///
/// # Safety
/// `s` is NULL or NUL-terminated and stays live for `'a`.
unsafe fn borrowed<'a>(s: *const c_char) -> Option<Cow<'a, str>> {
    // SAFETY: the caller's contract.
    (!s.is_null()).then(|| unsafe { core::ffi::CStr::from_ptr(s) }.to_string_lossy())
}

/// libobs, for the safe core. Every handle it is given came from libobs
/// (a source the caller passed, or a timer or range libobs created).
pub struct LibobsHost;

impl Host for LibobsHost {
    fn now_ns(&self) -> u64 {
        // SAFETY: no arguments.
        unsafe { os_gettime_ns() }
    }
    fn enter_graphics(&self) {
        // SAFETY: no arguments; balanced by leave_graphics.
        unsafe { obs_enter_graphics() }
    }
    fn leave_graphics(&self) {
        // SAFETY: no arguments.
        unsafe { obs_leave_graphics() }
    }
    fn timer_create(&self) -> Handle {
        // SAFETY: no arguments.
        handle(unsafe { gs_timer_create() })
    }
    fn timer_begin(&self, timer: Handle) {
        // SAFETY: a timer from gs_timer_create (or NULL, which it checks).
        unsafe { gs_timer_begin(pointer(timer)) }
    }
    fn timer_end(&self, timer: Handle) {
        // SAFETY: as timer_begin.
        unsafe { gs_timer_end(pointer(timer)) }
    }
    fn timer_get_data(&self, timer: Handle) -> Option<u64> {
        let mut ticks = 0u64;
        // SAFETY: a live timer and a local out-value.
        unsafe { gs_timer_get_data(pointer(timer), &raw mut ticks) }.then_some(ticks)
    }
    fn timer_destroy(&self, timer: Handle) {
        // SAFETY: a timer the profiler owns, destroyed once.
        unsafe { gs_timer_destroy(pointer(timer)) }
    }
    fn range_create(&self) -> Handle {
        // SAFETY: no arguments.
        handle(unsafe { gs_timer_range_create() })
    }
    fn range_begin(&self, range: Handle) {
        // SAFETY: a range from gs_timer_range_create (or NULL, which it checks).
        unsafe { gs_timer_range_begin(pointer(range)) }
    }
    fn range_end(&self, range: Handle) {
        // SAFETY: as range_begin.
        unsafe { gs_timer_range_end(pointer(range)) }
    }
    fn range_get_data(&self, range: Handle) -> RangeData {
        let mut disjoint = false;
        let mut frequency = 0u64;
        // SAFETY: a live range and local out-values.
        unsafe { gs_timer_range_get_data(pointer(range), &raw mut disjoint, &raw mut frequency) };
        RangeData {
            disjoint,
            frequency,
        }
    }
    fn range_try_get_data(&self, range: Handle) -> Option<RangeData> {
        let mut disjoint = false;
        let mut frequency = 0u64;
        // SAFETY: a live range and local out-values; returns false immediately
        // when the backend query is not ready yet (non-blocking).
        unsafe { gs_timer_range_get_data(pointer(range), &raw mut disjoint, &raw mut frequency) }
            .then_some(RangeData {
                disjoint,
                frequency,
            })
    }
    fn range_destroy(&self, range: Handle) {
        // SAFETY: a range the profiler owns, destroyed once.
        unsafe { gs_timer_range_destroy(pointer(range)) }
    }
    fn is_async_video(&self, source: Handle) -> bool {
        // SAFETY: a source libobs ticked or passed in; it is live until its
        // removal task ran.
        let flags = unsafe { obs_source_get_output_flags(pointer(source)) };
        flags & OBS_SOURCE_ASYNC_VIDEO == OBS_SOURCE_ASYNC_VIDEO
    }
    fn last_async_ts(&self, source: Handle) -> u64 {
        // SAFETY: as is_async_video.
        unsafe { obs_source_get_last_async_ts(pointer(source)) }
    }
    fn audio_filter_counters(&self, source: Handle) -> Option<AudioFilterCounters> {
        let mut out = AudioFilterCountersC::default();
        // SAFETY: as is_async_video; `out` is a local of the C layout. The
        // reader sets the slowest call back to 0 with an atomic exchange.
        let filter =
            unsafe { obs_source_profiler_audio_filter_counters(pointer(source), &raw mut out) };
        filter.then_some(AudioFilterCounters {
            ns: out.ns,
            calls: out.calls,
            max_ns: out.max_ns,
        })
    }
    fn encoders(&self, out: &mut Vec<EncoderSample>) {
        out.clear();
        // SAFETY: the walk calls encoder_list_add with `out` under
        // encoders_mutex and returns before `out` is used again.
        unsafe { obs_encoder_profiler_enum(encoder_list_add, ptr::from_mut(out).cast()) };
    }
    fn outputs(&self, out: &mut Vec<OutputSample>) {
        out.clear();
        // SAFETY: the walk calls output_list_add with `out` under
        // outputs_mutex and returns before `out` is used again.
        unsafe { obs_output_profiler_enum(output_list_add, ptr::from_mut(out).cast()) };
    }
    fn audio_counters(&self, source: Handle) -> Option<AudioCounters> {
        // SAFETY: as is_async_video.
        let (kind, flags) = unsafe {
            (
                obs_source_get_type(pointer(source)),
                obs_source_get_output_flags(pointer(source)),
            )
        };
        // An input source only: a filter's audio waits in its source's
        // buffer (#6015).
        if kind != OBS_SOURCE_TYPE_INPUT
            || flags & OBS_SOURCE_AUDIO == 0
            || flags & OBS_SOURCE_COMPOSITE != 0
        {
            return None;
        }
        let mut out = AudioCountersC::default();
        // SAFETY: as is_async_video; `out` is a local of the C layout. The
        // audio output lives as long as libobs.
        let sample_rate = unsafe {
            obs_source_profiler_audio_counters(pointer(source), &raw mut out);
            let audio = obs_get_audio();
            if audio.is_null() {
                0
            } else {
                audio_output_get_sample_rate(audio)
            }
        };
        Some(AudioCounters {
            queued: out.queued,
            sample_rate,
            buffering_ms: out.buffering_ms,
            dropped: out.dropped,
            restarts: out.restarts,
        })
    }
    fn async_counters(&self, source: Handle) -> Option<AsyncCounters> {
        if !self.is_async_video(source) {
            return None;
        }
        let mut out = AsyncCountersC::default();
        // SAFETY: as is_async_video; `out` is a local of the C layout.
        unsafe { obs_source_profiler_async_counters(pointer(source), &raw mut out) };
        Some(AsyncCounters {
            queued: out.queued,
            received: out.received,
            dropped: out.dropped,
            refused: out.refused,
        })
    }
    fn warn_disjoint(&self) {
        // SAFETY: a static format with no conversions.
        unsafe { blog(LOG_WARNING, DISJOINT_WARNING.as_ptr()) }
    }
    fn collect_scope_begin(&self) {
        // SAFETY: a static name, as profile_start requires.
        unsafe { profile_start(COLLECT_NAME.as_ptr()) }
    }
    fn collect_scope_end(&self) {
        // SAFETY: the same static name.
        unsafe { profile_end(COLLECT_NAME.as_ptr()) }
    }
    fn source_label(&self, source: Handle) -> SourceLabel {
        // SAFETY: the source libobs is ticking, so it is live; both getters
        // return NULL or a string the source or its module owns.
        unsafe {
            SourceLabel {
                name: owned(obs_source_get_name(pointer(source))).unwrap_or_default(),
                plugin: owned(obs_source_get_owner_mod_name(pointer(source))),
            }
        }
    }
    fn with_source_label(&self, source: Handle, read: &mut dyn FnMut(&str, Option<&str>)) {
        // SAFETY: called during source_render_end while the source is live;
        // both getters return NULL or a string the source or its module owns.
        let (name, plugin) = unsafe {
            (
                borrowed(obs_source_get_name(pointer(source))),
                borrowed(obs_source_get_owner_mod_name(pointer(source))),
            )
        };
        read(name.as_deref().unwrap_or(""), plugin.as_deref());
    }
    fn source_kind(&self, source: Handle) -> LiveSourceKind {
        // SAFETY: called during source_render_end while the source is live.
        let ty = unsafe { obs_source_get_type(pointer(source)) };
        LiveSourceKind::from_obs_type(ty)
    }
    fn warn_late(&self, line: &str) {
        // A name with a NUL byte cannot come from C; the line is cut there.
        let line =
            std::ffi::CString::new(line.split('\0').next().unwrap_or_default()).unwrap_or_default();
        // SAFETY: "%s" with one NUL-terminated string.
        unsafe { blog(LOG_WARNING, LINE_FORMAT.as_ptr(), line.as_ptr()) }
    }
    fn run_finished(&self) {
        let mut data = calldata {
            stack: ptr::null_mut(),
            size: 0,
            capacity: 0,
            fixed: false,
        };
        // SAFETY: the core's global signal handler, live while libobs runs
        // (the graphics thread calls this); a signal without parameters.
        unsafe {
            let handler = super::global_getters::obs_get_signal_handler();
            signal_handler_signal(
                handler.cast::<signal_handler>(),
                c"source_profiler_run_finished".as_ptr(),
                &mut data,
            );
        }
    }
    fn info(&self, line: &str) {
        // A plugin name with a NUL byte cannot come from C; cut there.
        let line =
            std::ffi::CString::new(line.split('\0').next().unwrap_or_default()).unwrap_or_default();
        // SAFETY: "%s" with one NUL-terminated string.
        unsafe { blog(LOG_INFO, LINE_FORMAT.as_ptr(), line.as_ptr()) }
    }
}

/// Same contract as C `source_profiler_enable`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_enable(enable: bool) {
    PROFILER.enable(enable);
}

/// Same contract as C `source_profiler_gpu_enable`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_gpu_enable(enable: bool) {
    PROFILER.gpu_enable(enable);
}

/// `source_profiler_free` (#5892): at `obs_shutdown()`, before the
/// graphics subsystem is freed.
///
/// # Safety
/// The core is live; called once the graphics thread has stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_profiler_free() {
    PROFILER.free(&LibobsHost);
}

/// Same contract as C `source_profiler_reset_video`.
///
/// # Safety
///
/// `ovi` points to a `struct obs_video_info` with a nonzero `fps_den`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_profiler_reset_video(ovi: *const obs_video_info_head) {
    // SAFETY: the caller's obs_video_info; only its head is read.
    let (num, den) = unsafe { ((*ovi).fps_num, (*ovi).fps_den) };
    PROFILER.reset_video(num, den, &LibobsHost);
}

/// Same contract as C `source_profiler_render_begin`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_render_begin() {
    PROFILER.render_begin(&LibobsHost);
}

/// Same contract as C `source_profiler_render_end`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_render_end() {
    PROFILER.render_end(&LibobsHost);
}

/// Same contract as C `source_profiler_frame_begin`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_frame_begin() {
    PROFILER.frame_begin();
}

/// Same contract as C `source_profiler_frame_collect`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_frame_collect() {
    PROFILER.frame_collect(&LibobsHost);
}

/// Same contract as C `source_profiler_measures_filters` (#6015).
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_measures_filters() -> bool {
    PROFILER.measures_filters()
}

/// Same contract as C `source_profiler_settings_call` (#6085): `call` is
/// `SOURCE_PROFILER_SETTINGS_UPDATE` (0) or `_PROPERTIES` (1); `object` is
/// `SOURCE_PROFILER_SETTINGS_SOURCE` (0), `_ENCODER` (1) or `_OUTPUT` (2).
/// Any thread.
///
/// # Safety
/// `name` and `plugin` are NULL or NUL-terminated and live for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_profiler_settings_call(
    call: c_int,
    object: c_int,
    name: *const c_char,
    plugin: *const c_char,
    ns: u64,
) {
    if !PROFILER.measures_filters() {
        return;
    }
    let call = if call == 0 {
        SettingsCall::Update
    } else {
        SettingsCall::Properties
    };
    let object = match object {
        1 => SettingsObject::Encoder,
        2 => SettingsObject::Output,
        _ => SettingsObject::Source,
    };
    // SAFETY: the caller's contract.
    let (name, plugin) = unsafe { (owned(name), owned(plugin)) };
    PROFILER.settings_call(
        call,
        object,
        name.as_deref().unwrap_or(""),
        plugin.as_deref(),
        ns,
    );
}

/// Same contract as C `source_profiler_async_frame_received`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_async_frame_received(source: *mut c_void) {
    PROFILER.async_frame_received(handle(source), &LibobsHost);
}

/// Same contract as C `source_profiler_source_tick_start`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_source_tick_start() -> u64 {
    PROFILER.source_tick_start(&LibobsHost)
}

/// Same contract as C `source_profiler_source_tick_end`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_source_tick_end(source: *mut c_void, start: u64) {
    PROFILER.source_tick_end(handle(source), start, &LibobsHost);
}

/// Same contract as C `source_profiler_source_render_begin`: `*timer` is
/// written only while the profiler is enabled.
///
/// # Safety
///
/// `timer` is NULL or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_profiler_source_render_begin(timer: *mut *mut c_void) -> u64 {
    let Some((start, created)) = PROFILER.source_render_begin(&LibobsHost) else {
        return 0;
    };
    if !timer.is_null() {
        // SAFETY: checked non-null; the caller's out-pointer.
        unsafe { *timer = pointer(created) };
    }
    start
}

/// Same contract as C `source_profiler_source_render_end`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_source_render_end(
    source: *mut c_void,
    start: u64,
    timer: *mut c_void,
) {
    PROFILER.source_render_end(handle(source), start, handle(timer), &LibobsHost);
}

/// `task_delete_source`, run on the graphics thread.
unsafe extern "C" fn task_delete_source(source: *mut c_void) {
    PROFILER.delete_source(handle(source), &LibobsHost);
}

/// Same contract as C `source_profiler_remove_source`: queues the deletion
/// on the graphics thread.
///
/// # Safety
///
/// Called with libobs running (its graphics task queue). `source` is only a
/// key.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_profiler_remove_source(source: *mut c_void) {
    if !PROFILER.should_queue_removal() {
        return;
    }
    // SAFETY: a static task; the source pointer is only a key to it.
    unsafe { obs_queue_task(OBS_TASK_GRAPHICS, task_delete_source, source, false) };
}

/// Same contract as C `source_profiler_gpu_create` (#6087): libobs made
/// the GPU resource `resource` of `bytes` for the source `owner` (named
/// `name`, of the plugin `plugin`), or for itself with `owner` NULL. Any
/// thread, also while the profiler is off.
///
/// # Safety
/// `name` and `plugin` are NULL or NUL-terminated and live for the call;
/// `resource` and `owner` are only keys.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_profiler_gpu_create(
    resource: *const c_void,
    owner: *const c_void,
    name: *const c_char,
    plugin: *const c_char,
    bytes: u64,
) {
    // SAFETY: the caller's contract.
    let (name, plugin) = unsafe { (borrowed(name), borrowed(plugin)) };
    let owner = (!owner.is_null()).then(|| GpuOwner {
        source: handle(owner),
        name: name.as_deref().unwrap_or(""),
        plugin: plugin.as_deref(),
    });
    PROFILER.gpu_create(handle(resource), owner, bytes);
}

/// Same contract as C `source_profiler_gpu_destroy` (#6087). Any thread.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_gpu_destroy(resource: *const c_void) {
    PROFILER.gpu_destroy(handle(resource));
}

/// Same contract as C `source_profiler_gpu_owner_gone` (#6087): the source
/// `source` is destroyed. Any thread.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_gpu_owner_gone(source: *const c_void) {
    PROFILER.gpu_owner_gone(handle(source));
}

/// Same contract as C `source_profiler_fill_result`.
///
/// # Safety
///
/// `result` is NULL or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_profiler_fill_result(
    source: *mut c_void,
    result: *mut profiler_result,
) -> bool {
    if result.is_null() {
        return false;
    }
    let (out, found) = match PROFILER.fill_result(handle(source), &LibobsHost) {
        Fill::Disabled => return false,
        Fill::Missing => (profiler_result::default(), false),
        Fill::Found(r) => (profiler_result::from(r), true),
    };
    // SAFETY: checked non-null; the caller's result.
    unsafe { result.write(out) };
    found
}

/// Same contract as C `source_profiler_get_result`: a `bmalloc`'d result,
/// or NULL. Allocated before the fill and freed on failure, as the C does.
///
/// # Safety
///
/// `source` is only a key; the caller frees the result with `bfree`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_profiler_get_result(source: *mut c_void) -> *mut profiler_result {
    // SAFETY: a plain allocation of the struct's size.
    let ret = unsafe { bmalloc(size_of::<profiler_result>()) }.cast::<profiler_result>();
    // SAFETY: ret is NULL (fill returns false) or a block of the struct's size.
    if !unsafe { source_profiler_fill_result(source, ret) } {
        // SAFETY: the block allocated above (bfree(NULL) is a no-op).
        unsafe { bfree(ret.cast()) };
        return ptr::null_mut();
    }
    ret
}

/// A `bmalloc`'d, NUL-terminated copy of a JSON text (it has no NUL).
fn json_copy(text: &str) -> *mut c_char {
    let bytes = text.as_bytes();
    let Some(size) = bytes.len().checked_add(1) else {
        return ptr::null_mut();
    };
    // SAFETY: `bmalloc` returns `size` writable bytes (it aborts on
    // failure), which hold the copy and its NUL.
    unsafe {
        let out = bmalloc(size).cast::<u8>();
        ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
        *out.add(bytes.len()) = 0;
        out.cast()
    }
}

/// Same contract as C `source_profiler_run_start` (#5939).
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_run_start(gpu: bool, seconds: u32) -> bool {
    PROFILER.run_start(gpu, seconds, &LibobsHost)
}

/// Same contract as C `source_profiler_run_stop` (#5939).
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_run_stop() {
    PROFILER.run_stop(&LibobsHost);
}

/// Same contract as C `source_profiler_run_status_json` (#5939): a
/// `bmalloc`'d JSON object the caller frees with `bfree`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_run_status_json() -> *mut c_char {
    json_copy(&status_json(&PROFILER.run_status()))
}

/// Same contract as C `source_profiler_run_results_json` (#5939): a
/// `bmalloc`'d JSON object the caller frees with `bfree`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_run_results_json() -> *mut c_char {
    json_copy(&results_json(&PROFILER.run_results()))
}

/// Starts a synthetic pipeline stage GPU pass (`obs-video.c.h`, #6900).
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_stage_begin(stage: c_int) {
    if let Some(kind) = PassKind::from_stage_id(stage) {
        PROFILER.stage_begin(kind, &LibobsHost);
    }
}

/// Ends the innermost synthetic pipeline stage GPU pass (`obs-video.c.h`, #6900).
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_stage_end() {
    PROFILER.stage_end(&LibobsHost);
}

/// Acquires a ref-counted live GPU flame-graph consumer (#6900).
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_live_gpu_acquire() -> usize {
    let consumers = PROFILER.live_gpu_acquire();
    obs_gpu_offload::set_live_profiler_active(consumers > 0);
    consumers
}

/// Releases a ref-counted live GPU flame-graph consumer (#6900).
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_live_gpu_release() -> usize {
    let consumers = PROFILER.live_gpu_release();
    obs_gpu_offload::set_live_profiler_active(consumers > 0);
    consumers
}

/// Serializes the latest live GPU pass tree snapshot (#6900): a `bmalloc`'d
/// JSON string the caller frees with `bfree`.
#[unsafe(no_mangle)]
pub extern "C" fn source_profiler_live_gpu_tree_json() -> *mut c_char {
    json_copy(&live_gpu_tree_json(&PROFILER.live_gpu_tree()))
}
