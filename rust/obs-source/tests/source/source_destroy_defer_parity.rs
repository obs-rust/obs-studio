//! Tier 3: the original C `obs_source_destroy_defer()` against the Rust
//! export, on a noise-filled real-header source in a per-thread fixture
//! (one heap block, the same for both runs of a case) and a stand-in core, with the context wait, the signal, the type's
//! destroy, the log, the monitor, the hotkeys, the frame destroy, the
//! graphics context, the texrender and texture destroys, the frees, the
//! resampler, the transition, the list frees, the mutex destroys, the
//! settings release and the context free recorded by the oracle's
//! stand-ins: the log of every call, every byte of the source and the
//! cached frames' reference counts.
use core::ffi::{CStr, c_char, c_void};
use obs_source::ffi::async_frames::{AsyncFrames, Source};
use obs_source::ffi::source_destroy_defer::obs_source_destroy_defer;
use obs_source::source_destroy_defer::{
    MAX_AUDIO_CHANNELS, MAX_AV_PLANES, OBS_SOURCE_TYPE_TRANSITION, SourceDestroyDefer,
    destroy_defer,
};
use proptest::prelude::*;
use std::cell::{Cell, RefCell};

type DestroyFn = unsafe extern "C" fn(*mut c_void);

const CACHE: usize = 6;

/// `struct sdd_case` of the oracle.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    noise: u8,
    with_data: bool,
    private: bool,
    owns_info_id: bool,
    /// Bit 0 async, 1 previous async, 2 filter, 3 colour space.
    texrenders: u8,
    /// A bit per plane: `async_textures[plane]` set.
    textures: u8,
    /// A bit per plane: `async_prev_textures[plane]` set.
    prev_textures: u8,
    /// A bit per plane: `audio_data.data[plane]` set.
    audio_planes: u8,
    with_preload: bool,
    clobber_data: bool,
    clobber_owns: bool,
    clobber_texrenders: u8,
    source_type: u32,
    /// Up to `CACHE`.
    cache: u32,
    /// A bit per cached frame: its last reference (refs 1), else refs 2.
    last_refs: u32,
    clobber_type: u32,
    clobber_cache: u32,
    /// The stand-in call (from 0) after which the source changes, or -1.
    clobber_at: i64,
}

unsafe extern "C" {
    fn oracle_sdd_source_size() -> usize;
    fn oracle_sdd_case_size() -> usize;
    fn oracle_sdd_cache_max() -> usize;
    fn oracle_sdd_fixture_size() -> usize;
    fn oracle_sdd_run(
        destroy_fn: Option<DestroyFn>,
        case: *const Case,
        fixture: *mut c_void,
        fixture_size: usize,
        log: *mut c_char,
        log_size: usize,
        source_bytes: *mut u8,
        source_size: usize,
        refs: *mut i64,
        refs_count: usize,
    ) -> bool;
    fn obs_source_destroy_defer_context_wait(source: *mut c_void);
    fn obs_source_destroy_defer_signal_destroy(source: *mut c_void);
    fn obs_source_destroy_defer_has_data(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_type_destroy(source: *mut c_void);
    fn obs_source_destroy_defer_clear_data(source: *mut c_void);
    fn obs_source_destroy_defer_log_destroyed(source: *const c_void);
    fn obs_source_destroy_defer_monitor_destroy(source: *mut c_void);
    fn obs_source_destroy_defer_unregister_push_to_talk(source: *mut c_void);
    fn obs_source_destroy_defer_unregister_push_to_mute(source: *mut c_void);
    fn obs_source_destroy_defer_unregister_mute_pair(source: *mut c_void);
    fn obs_source_destroy_defer_unregister_monitor_pair(source: *mut c_void);
    fn obs_source_destroy_defer_enter_graphics();
    fn obs_source_destroy_defer_has_async_texrender(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_destroy_async_texrender(source: *mut c_void);
    fn obs_source_destroy_defer_has_async_prev_texrender(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_destroy_async_prev_texrender(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_async_texture(source: *mut c_void, plane: usize);
    fn obs_source_destroy_defer_destroy_async_prev_texture(source: *mut c_void, plane: usize);
    fn obs_source_destroy_defer_has_filter_texrender(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_destroy_filter_texrender(source: *mut c_void);
    fn obs_source_destroy_defer_has_color_space_texrender(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_destroy_color_space_texrender(source: *mut c_void);
    fn obs_source_destroy_defer_leave_graphics();
    fn obs_source_destroy_defer_free_audio_data(source: *mut c_void, plane: usize);
    fn obs_source_destroy_defer_free_audio_input(source: *mut c_void, channel: usize);
    fn obs_source_destroy_defer_destroy_resampler(source: *mut c_void);
    fn obs_source_destroy_defer_free_audio_output(source: *mut c_void);
    fn obs_source_destroy_defer_free_audio_mix(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_preload_frame(source: *mut c_void);
    fn obs_source_destroy_defer_info_type(source: *const c_void) -> u32;
    fn obs_source_destroy_defer_transition_free(source: *mut c_void);
    fn obs_source_destroy_defer_free_audio_actions(source: *mut c_void);
    fn obs_source_destroy_defer_free_audio_cb_list(source: *mut c_void);
    fn obs_source_destroy_defer_free_caption_cb_list(source: *mut c_void);
    fn obs_source_destroy_defer_free_filters(source: *mut c_void);
    fn obs_source_destroy_defer_free_media_actions(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_filter_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_audio_actions_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_audio_buf_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_audio_cb_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_audio_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_caption_cb_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_async_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_media_actions_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_settings_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_release_private_settings(source: *mut c_void);
    fn obs_source_destroy_defer_context_data_free(source: *mut c_void);
    fn obs_source_destroy_defer_owns_info_id(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_free_info_id(source: *mut c_void);
    fn obs_source_destroy_defer_free_unversioned_id(source: *mut c_void);
    fn obs_source_destroy_defer_free_source(source: *mut c_void);
}

const TRANSITION: u32 = OBS_SOURCE_TYPE_TRANSITION;
/// `OBS_SOURCE_TYPE_INPUT`.
const INPUT: u32 = 0;

fn case() -> Case {
    Case {
        noise: 0xa5,
        with_data: true,
        private: false,
        owns_info_id: false,
        texrenders: 0,
        textures: 0xff,
        prev_textures: 0xff,
        audio_planes: 0xff,
        with_preload: true,
        clobber_data: false,
        clobber_owns: false,
        clobber_texrenders: 0,
        source_type: INPUT,
        cache: 0,
        last_refs: 0,
        clobber_type: INPUT,
        clobber_cache: 0,
        clobber_at: -1,
    }
}

/// What one call left: the log, the source's bytes and the cached frames'
/// reference counts.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    log: String,
    source: Vec<u8>,
    refs: [i64; CACHE],
}

thread_local! {
    /// The oracle's fixture: one heap block per thread, so the C run and
    /// the Rust run of a case see the same addresses.
    static FIXTURE: RefCell<Vec<u128>> = RefCell::new({
        // SAFETY: a plain size query.
        let size = unsafe { oracle_sdd_fixture_size() };
        vec![0u128; size.div_ceil(size_of::<u128>())]
    });
}

/// One call; `None` runs the original C.
fn run(case: &Case, destroy_fn: Option<DestroyFn>) -> Outcome {
    // SAFETY: plain size queries.
    let (source_size, case_size, cache_max) = unsafe {
        (
            oracle_sdd_source_size(),
            oracle_sdd_case_size(),
            oracle_sdd_cache_max(),
        )
    };
    assert_eq!(case_size, size_of::<Case>());
    assert_eq!(cache_max, CACHE);
    let mut source = vec![0u8; source_size];
    let mut refs = [0i64; CACHE];
    let mut log = vec![0 as c_char; 4096];
    // SAFETY: the oracle fills the fixture block and writes within the
    // sizes given.
    let ok = FIXTURE.with_borrow_mut(|fixture| unsafe {
        oracle_sdd_run(
            destroy_fn,
            case,
            fixture.as_mut_ptr().cast(),
            oracle_sdd_fixture_size(),
            log.as_mut_ptr(),
            log.len(),
            source.as_mut_ptr(),
            source_size,
            refs.as_mut_ptr(),
            CACHE,
        )
    });
    assert!(ok, "the oracle's buffers fit {case:?}");
    // SAFETY: the oracle wrote a NUL-terminated log.
    let log = unsafe { CStr::from_ptr(log.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    Outcome { log, source, refs }
}

fn check(case: &Case) -> Outcome {
    let c = run(case, None);
    let rust = run(case, Some(obs_source_destroy_defer));
    assert_eq!(c.log, rust.log, "log {case:?}");
    assert!(c.source == rust.source, "source bytes {case:?}");
    assert_eq!(c.refs, rust.refs, "frame refs {case:?}");
    c
}

const HEAD: &str = "W(source);S(source,source_destroy,destroy);";
const HOTKEYS: &str = "M(monitor);K(11);K(12);KP(13);KP(14);";
const LISTS: &str = "F(audio_actions);F(audio_cb_list);F(caption_cb_list);F(async_cache);\
    F(async_frames);F(filters);WF(source);F(media_actions);X(filter_mutex);X(audio_actions_mutex);\
    X(audio_buf_mutex);X(audio_cb_mutex);X(audio_mutex);X(caption_cb_mutex);X(async_mutex);\
    X(media_actions_mutex);X(settings_mutex);DR(settings);CF(source);";

/// The graphics part with no texrenders and every plane texture set.
fn graphics() -> String {
    let mut text = String::from("GE(graphics);");
    for plane in 0..MAX_AV_PLANES {
        text += &format!("TX(tx{plane});TX(ptx{plane});");
    }
    text + "GL;"
}

/// The audio part with every plane set.
fn audio() -> String {
    let mut text = String::new();
    for plane in 0..MAX_AV_PLANES {
        text += &format!("BF(a{plane});");
    }
    for channel in 0..MAX_AUDIO_CHANNELS {
        text += &format!("DQ(in{channel});");
    }
    text + "RS(resampler);BF(out);BF(mix);FD(preload);"
}

#[test]
fn the_c_order_is_pinned() {
    assert_eq!(
        check(&case()).log,
        format!(
            "{HEAD}D(data);B(400,source 'src' destroyed);{HOTKEYS}{}{}{LISTS}BF(source);",
            graphics(),
            audio()
        )
    );
    let mut full = case();
    full.with_data = false;
    full.private = true;
    full.owns_info_id = true;
    full.texrenders = 0xf;
    full.textures = 0b10;
    full.prev_textures = 0;
    full.audio_planes = 1;
    full.with_preload = false;
    full.source_type = TRANSITION;
    full.cache = 2;
    full.last_refs = 0b10;
    let mut audio = String::from("BF(a0);");
    for _ in 1..MAX_AV_PLANES {
        audio += "BF(null);";
    }
    for channel in 0..MAX_AUDIO_CHANNELS {
        audio += &format!("DQ(in{channel});");
    }
    audio += "RS(resampler);BF(out);BF(mix);FD(null);";
    let mut textures = String::new();
    for plane in 0..MAX_AV_PLANES {
        let tx = if plane == 1 { "tx1" } else { "null" };
        textures += &format!("TX({tx});TX(null);");
    }
    let out = check(&full);
    assert_eq!(
        out.log,
        format!(
            "{HEAD}B(400,private source 'src' destroyed);{HOTKEYS}FD(frame1);\
             GE(graphics);TR(tr0);TR(tr1);{textures}TR(tr2);TR(tr3);GL;{audio}TF(source);\
             {LISTS}BF(id);BF(uid);BF(source);"
        )
    );
    // The first frame keeps a reference, the second is destroyed at 0.
    assert_eq!(out.refs[..2], [1, 0]);
}

#[test]
fn grid_matches_c() {
    let mut cases = 0u32;
    for with_data in [false, true] {
        for private in [false, true] {
            for owns_info_id in [false, true] {
                for texrenders in [0u8, 1, 2, 4, 8, 0x5, 0xa, 0xf] {
                    for source_type in [INPUT, 1, TRANSITION, 3, u32::MAX] {
                        for cache in [0u32, 1, 3, 6] {
                            for last_refs in [0u32, 0b101, 0x3f] {
                                let c = Case {
                                    noise: (cases as u8).wrapping_mul(37),
                                    with_data,
                                    private,
                                    owns_info_id,
                                    texrenders,
                                    textures: (cases as u8).wrapping_mul(11),
                                    prev_textures: (cases as u8).wrapping_mul(13),
                                    audio_planes: (cases as u8).wrapping_mul(7),
                                    with_preload: !cases.is_multiple_of(3),
                                    source_type,
                                    cache,
                                    last_refs,
                                    ..case()
                                };
                                check(&c);
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 2 * 2 * 2 * 8 * 5 * 4 * 3);
}

#[test]
fn every_clobber_point_matches_c() {
    // A transition with data, two cached frames, every texrender and owned
    // ids makes the most calls; every call can change what the C reads
    // after it.
    let mut base = case();
    base.source_type = TRANSITION;
    base.cache = 2;
    base.texrenders = 0xf;
    base.owns_info_id = true;
    base.last_refs = 0b11;
    let calls = check(&base).log.matches(';').count() as i64;
    let mut cases = 0;
    for clobber_at in 0..calls {
        for bits in 0..8u8 {
            for (clobber_cache, clobber_texrenders) in [(0u32, 0u8), (1, 0x5), (4, 0xa)] {
                let c = Case {
                    clobber_at,
                    clobber_data: bits & 1 != 0,
                    clobber_owns: bits & 2 != 0,
                    clobber_type: if bits & 4 != 0 { TRANSITION } else { INPUT },
                    clobber_cache,
                    clobber_texrenders,
                    ..base
                };
                check(&c);
                cases += 1;
            }
        }
    }
    assert!(cases > 0);
}

#[test]
fn every_clobber_reaches_the_c() {
    // Data set by the signal: the type's destroy runs.
    let mut c = case();
    c.with_data = false;
    c.clobber_at = 1;
    c.clobber_data = true;
    assert!(check(&c).log.contains("D(data)"));
    // The cache grows when the first frame is destroyed (call 9): the
    // third frame is decref'd too.
    let mut c = case();
    c.cache = 1;
    c.last_refs = 1;
    c.clobber_at = 9;
    c.clobber_cache = 3;
    let out = check(&c);
    assert!(out.log.contains("FD(frame0);!;"), "{}", out.log);
    assert_eq!(out.refs[..3], [0, 1, 1]);
    // The texrenders appear before the context is entered.
    let mut c = case();
    c.clobber_at = 7;
    c.clobber_texrenders = 0xf;
    assert_eq!(check(&c).log.matches("TR(").count(), 4);
    // The type changes with the preload frame.
    let mut c = case();
    let at = check(&case())
        .log
        .split(';')
        .position(|call| call == "FD(preload)");
    c.clobber_at = at.map_or(-1, |at| at as i64);
    c.clobber_type = TRANSITION;
    assert!(check(&c).log.contains("TF(source)"));
    // The owned flag changes with the context free.
    let mut c = case();
    let at = check(&case())
        .log
        .split(';')
        .position(|call| call == "CF(source)");
    c.clobber_at = at.map_or(-1, |at| at as i64);
    c.clobber_owns = true;
    assert!(check(&c).log.contains("BF(id);BF(uid)"));
}

// ---------------------------------------------------------------------------
// Mutants: the core over the real adapters, with one step changed.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mutant {
    /// No context wait.
    NoWait,
    /// The type's destroy without the data check.
    DestroyWithoutData,
    /// The data not cleared.
    DataKept,
    /// The cache count read once.
    CacheCountOnce,
    /// The last cached frame skipped.
    LastFrameKept,
    /// The textures destroyed after the graphics context is left.
    TexturesOutside,
    /// The colour space texrender destroyed without its check.
    ColorSpaceUnchecked,
    /// The last audio input deque kept.
    LastInputKept,
    /// No transition free.
    NoTransitionFree,
    /// Borrowed ids freed too.
    IdsAlwaysFreed,
    /// Two mutexes destroyed in the other order.
    MutexesSwapped,
    /// The source freed before the context.
    SourceFirst,
}

thread_local! {
    static MUTANT: Cell<Option<Mutant>> = const { Cell::new(None) };
}

/// The real adapters over the oracle's live fixture.
struct Host {
    source: *mut c_void,
}

/// The source's async frames, as the export reaches them (#7690).
///
/// # Safety
/// `source` is the oracle's live source, on this thread only.
unsafe fn held(source: *mut c_void) -> AsyncFrames {
    unsafe { AsyncFrames::held(Source::new(source).unwrap()) }
}

// SAFETY (every adapter call below): the oracle's live fixture.
impl SourceDestroyDefer for Host {
    fn context_wait(&mut self) {
        unsafe { obs_source_destroy_defer_context_wait(self.source) }
    }
    fn signal_destroy(&mut self) {
        unsafe { obs_source_destroy_defer_signal_destroy(self.source) }
    }
    fn has_data(&mut self) -> bool {
        unsafe { obs_source_destroy_defer_has_data(self.source) }
    }
    fn type_destroy(&mut self) {
        unsafe { obs_source_destroy_defer_type_destroy(self.source) }
    }
    fn clear_data(&mut self) {
        unsafe { obs_source_destroy_defer_clear_data(self.source) }
    }
    fn log_destroyed(&mut self) {
        unsafe { obs_source_destroy_defer_log_destroyed(self.source) }
    }
    fn monitor_destroy(&mut self) {
        unsafe { obs_source_destroy_defer_monitor_destroy(self.source) }
    }
    fn unregister_push_to_talk(&mut self) {
        unsafe { obs_source_destroy_defer_unregister_push_to_talk(self.source) }
    }
    fn unregister_push_to_mute(&mut self) {
        unsafe { obs_source_destroy_defer_unregister_push_to_mute(self.source) }
    }
    fn unregister_mute_pair(&mut self) {
        unsafe { obs_source_destroy_defer_unregister_mute_pair(self.source) }
    }
    fn unregister_monitor_pair(&mut self) {
        unsafe { obs_source_destroy_defer_unregister_monitor_pair(self.source) }
    }
    fn async_cache_num(&mut self) -> usize {
        unsafe { held(self.source) }.cached()
    }
    fn decref_cached_frame(&mut self, index: usize) {
        let frame = unsafe { held(self.source) }.entry_frame(index).unwrap();
        // SAFETY: the entry's reference, dropped once.
        unsafe { frame.release() };
    }
    fn enter_graphics(&mut self) {
        unsafe { obs_source_destroy_defer_enter_graphics() }
    }
    fn has_async_texrender(&mut self) -> bool {
        unsafe { obs_source_destroy_defer_has_async_texrender(self.source) }
    }
    fn destroy_async_texrender(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_async_texrender(self.source) }
    }
    fn has_async_prev_texrender(&mut self) -> bool {
        unsafe { obs_source_destroy_defer_has_async_prev_texrender(self.source) }
    }
    fn destroy_async_prev_texrender(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_async_prev_texrender(self.source) }
    }
    fn destroy_async_texture(&mut self, plane: usize) {
        unsafe { obs_source_destroy_defer_destroy_async_texture(self.source, plane) }
    }
    fn destroy_async_prev_texture(&mut self, plane: usize) {
        unsafe { obs_source_destroy_defer_destroy_async_prev_texture(self.source, plane) }
    }
    fn has_filter_texrender(&mut self) -> bool {
        unsafe { obs_source_destroy_defer_has_filter_texrender(self.source) }
    }
    fn destroy_filter_texrender(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_filter_texrender(self.source) }
    }
    fn has_color_space_texrender(&mut self) -> bool {
        unsafe { obs_source_destroy_defer_has_color_space_texrender(self.source) }
    }
    fn destroy_color_space_texrender(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_color_space_texrender(self.source) }
    }
    fn leave_graphics(&mut self) {
        unsafe { obs_source_destroy_defer_leave_graphics() }
    }
    fn free_audio_data(&mut self, plane: usize) {
        unsafe { obs_source_destroy_defer_free_audio_data(self.source, plane) }
    }
    fn free_audio_input(&mut self, channel: usize) {
        unsafe { obs_source_destroy_defer_free_audio_input(self.source, channel) }
    }
    fn destroy_resampler(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_resampler(self.source) }
    }
    fn free_audio_output(&mut self) {
        unsafe { obs_source_destroy_defer_free_audio_output(self.source) }
    }
    fn free_audio_mix(&mut self) {
        unsafe { obs_source_destroy_defer_free_audio_mix(self.source) }
    }
    fn destroy_preload_frame(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_preload_frame(self.source) }
    }
    fn info_type(&mut self) -> u32 {
        unsafe { obs_source_destroy_defer_info_type(self.source) }
    }
    fn transition_free(&mut self) {
        unsafe { obs_source_destroy_defer_transition_free(self.source) }
    }
    fn free_audio_actions(&mut self) {
        unsafe { obs_source_destroy_defer_free_audio_actions(self.source) }
    }
    fn free_audio_cb_list(&mut self) {
        unsafe { obs_source_destroy_defer_free_audio_cb_list(self.source) }
    }
    fn free_caption_cb_list(&mut self) {
        unsafe { obs_source_destroy_defer_free_caption_cb_list(self.source) }
    }
    fn free_async_cache(&mut self) {
        unsafe { held(self.source) }.free_cache_array();
    }
    fn free_async_frames(&mut self) {
        unsafe { held(self.source) }.free_queue_array();
    }
    fn free_filters(&mut self) {
        unsafe { obs_source_destroy_defer_free_filters(self.source) }
    }
    fn free_media_actions(&mut self) {
        unsafe { obs_source_destroy_defer_free_media_actions(self.source) }
    }
    fn destroy_filter_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_filter_mutex(self.source) }
    }
    fn destroy_audio_actions_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_audio_actions_mutex(self.source) }
    }
    fn destroy_audio_buf_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_audio_buf_mutex(self.source) }
    }
    fn destroy_audio_cb_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_audio_cb_mutex(self.source) }
    }
    fn destroy_audio_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_audio_mutex(self.source) }
    }
    fn destroy_caption_cb_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_caption_cb_mutex(self.source) }
    }
    fn destroy_async_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_async_mutex(self.source) }
    }
    fn destroy_media_actions_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_media_actions_mutex(self.source) }
    }
    fn destroy_settings_mutex(&mut self) {
        unsafe { obs_source_destroy_defer_destroy_settings_mutex(self.source) }
    }
    fn release_private_settings(&mut self) {
        unsafe { obs_source_destroy_defer_release_private_settings(self.source) }
    }
    fn context_data_free(&mut self) {
        unsafe { obs_source_destroy_defer_context_data_free(self.source) }
    }
    fn owns_info_id(&mut self) -> bool {
        unsafe { obs_source_destroy_defer_owns_info_id(self.source) }
    }
    fn free_info_id(&mut self) {
        unsafe { obs_source_destroy_defer_free_info_id(self.source) }
    }
    fn free_unversioned_id(&mut self) {
        unsafe { obs_source_destroy_defer_free_unversioned_id(self.source) }
    }
    fn free_source(&mut self) {
        unsafe { obs_source_destroy_defer_free_source(self.source) }
    }
}

/// The cached frames and the graphics part of [`mutant_destroy`].
fn mutant_frames_and_graphics(host: &mut Host, mutant: Mutant) {
    if mutant == Mutant::CacheCountOnce {
        let count = host.async_cache_num();
        for index in 0..count {
            host.decref_cached_frame(index);
        }
    } else {
        let mut index = 0;
        loop {
            let count = host.async_cache_num();
            let count = if mutant == Mutant::LastFrameKept {
                count.saturating_sub(1)
            } else {
                count
            };
            if index >= count {
                break;
            }
            host.decref_cached_frame(index);
            index += 1;
        }
    }
    host.enter_graphics();
    if host.has_async_texrender() {
        host.destroy_async_texrender();
    }
    if host.has_async_prev_texrender() {
        host.destroy_async_prev_texrender();
    }
    if mutant == Mutant::TexturesOutside {
        if host.has_filter_texrender() {
            host.destroy_filter_texrender();
        }
        if host.has_color_space_texrender() {
            host.destroy_color_space_texrender();
        }
        host.leave_graphics();
    }
    for plane in 0..MAX_AV_PLANES {
        host.destroy_async_texture(plane);
        host.destroy_async_prev_texture(plane);
    }
    if mutant != Mutant::TexturesOutside {
        if host.has_filter_texrender() {
            host.destroy_filter_texrender();
        }
        if host.has_color_space_texrender() || mutant == Mutant::ColorSpaceUnchecked {
            host.destroy_color_space_texrender();
        }
        host.leave_graphics();
    }
}

/// The core's steps with one changed.
fn mutant_destroy(host: &mut Host, mutant: Mutant) {
    if mutant != Mutant::NoWait {
        host.context_wait();
    }
    host.signal_destroy();
    if host.has_data() || mutant == Mutant::DestroyWithoutData {
        host.type_destroy();
        if mutant != Mutant::DataKept {
            host.clear_data();
        }
    }
    host.log_destroyed();
    host.monitor_destroy();
    host.unregister_push_to_talk();
    host.unregister_push_to_mute();
    host.unregister_mute_pair();
    host.unregister_monitor_pair();
    mutant_frames_and_graphics(host, mutant);
    for plane in 0..MAX_AV_PLANES {
        host.free_audio_data(plane);
    }
    let channels = if mutant == Mutant::LastInputKept {
        MAX_AUDIO_CHANNELS - 1
    } else {
        MAX_AUDIO_CHANNELS
    };
    for channel in 0..channels {
        host.free_audio_input(channel);
    }
    host.destroy_resampler();
    host.free_audio_output();
    host.free_audio_mix();
    host.destroy_preload_frame();
    if host.info_type() == TRANSITION && mutant != Mutant::NoTransitionFree {
        host.transition_free();
    }
    host.free_audio_actions();
    host.free_audio_cb_list();
    host.free_caption_cb_list();
    host.free_async_cache();
    host.free_async_frames();
    host.free_filters();
    host.free_media_actions();
    if mutant == Mutant::MutexesSwapped {
        host.destroy_audio_actions_mutex();
        host.destroy_filter_mutex();
    } else {
        host.destroy_filter_mutex();
        host.destroy_audio_actions_mutex();
    }
    host.destroy_audio_buf_mutex();
    host.destroy_audio_cb_mutex();
    host.destroy_audio_mutex();
    host.destroy_caption_cb_mutex();
    host.destroy_async_mutex();
    host.destroy_media_actions_mutex();
    host.destroy_settings_mutex();
    host.release_private_settings();
    if mutant == Mutant::SourceFirst {
        host.free_source();
    }
    host.context_data_free();
    if host.owns_info_id() || mutant == Mutant::IdsAlwaysFreed {
        host.free_info_id();
        host.free_unversioned_id();
    }
    if mutant != Mutant::SourceFirst {
        host.free_source();
    }
}

unsafe extern "C" fn mutant_run_fn(source: *mut c_void) {
    let mutant = MUTANT.get().expect("a mutant is chosen");
    mutant_destroy(&mut Host { source }, mutant);
}

/// The unchanged core over the same adapters, as the mutants run.
unsafe extern "C" fn core_run_fn(source: *mut c_void) {
    destroy_defer(&mut Host { source });
}

fn mutant_run(case: &Case, mutant: Mutant) -> Outcome {
    MUTANT.set(Some(mutant));
    let out = run(case, Some(mutant_run_fn));
    MUTANT.set(None);
    out
}

#[test]
fn the_comparison_rejects_mutants() {
    let mut no_data = case();
    no_data.with_data = false;
    let mut cache = case();
    cache.cache = 2;
    let mut grows = case();
    // The first frame's destroy (call 9) grows the cache to three.
    grows.cache = 1;
    grows.last_refs = 1;
    grows.clobber_at = 9;
    grows.clobber_cache = 3;
    let mut transition = case();
    transition.source_type = TRANSITION;
    for (mutant, c) in [
        (Mutant::NoWait, case()),
        (Mutant::DestroyWithoutData, no_data),
        (Mutant::DataKept, case()),
        (Mutant::CacheCountOnce, grows),
        (Mutant::LastFrameKept, cache),
        (Mutant::TexturesOutside, case()),
        (Mutant::ColorSpaceUnchecked, case()),
        (Mutant::LastInputKept, case()),
        (Mutant::NoTransitionFree, transition),
        (Mutant::IdsAlwaysFreed, case()),
        (Mutant::MutexesSwapped, case()),
        (Mutant::SourceFirst, case()),
    ] {
        // The unchanged core over the same host matches the C...
        assert_eq!(run(&c, None), run(&c, Some(core_run_fn)), "{mutant:?}");
        // ...and the mutant does not.
        assert_ne!(run(&c, None), mutant_run(&c, mutant), "{mutant:?}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn random_cases_match_c(
        noise in any::<u8>(),
        bits in any::<u8>(),
        texrenders in 0u8..16,
        textures in any::<u8>(),
        prev_textures in any::<u8>(),
        audio_planes in any::<u8>(),
        source_type in prop_oneof![0u32..5, Just(u32::MAX)],
        cache in 0u32..=6,
        last_refs in 0u32..64,
        clobber_at in -1i64..120,
        clobber_texrenders in 0u8..16,
        clobber_type in 0u32..5,
        clobber_cache in 0u32..=6,
    ) {
        let c = Case {
            noise,
            with_data: bits & 1 != 0,
            private: bits & 2 != 0,
            owns_info_id: bits & 4 != 0,
            texrenders,
            textures,
            prev_textures,
            audio_planes,
            with_preload: bits & 8 != 0,
            clobber_data: bits & 16 != 0,
            clobber_owns: bits & 32 != 0,
            clobber_texrenders,
            source_type,
            cache,
            last_refs,
            clobber_type,
            clobber_cache,
            clobber_at,
        };
        let c_side = run(&c, None);
        let rust = run(&c, Some(obs_source_destroy_defer));
        prop_assert_eq!(c_side, rust);
    }
}
