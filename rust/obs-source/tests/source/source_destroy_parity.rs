//! Tier 3: the original C `obs_source_destroy()` against the Rust export,
//! on a noise-filled real-header source, its two audio list neighbours and
//! a noise-filled stand-in core, with the validity check, the log, the
//! mutexes, the two list frees, `obs_transition_clear()`, the filter
//! removals, the UUID, name and canvas removals, the weak canvas release,
//! the profiler and the task queue recorded by the oracle's stand-ins: the
//! log of every call and every byte of the source, its neighbours, the
//! filter array and the core data, each pointer to a fixture object
//! compared as a fixed number.
use core::ffi::{CStr, c_char, c_void};
use obs_source::ffi::source_destroy::obs_source_destroy;
use obs_source::source_destroy::{
    OBS_SOURCE_AUDIO, OBS_SOURCE_REQUIRES_CANVAS, OBS_SOURCE_TYPE_TRANSITION, SourceDestroy,
    destroy,
};
use proptest::prelude::*;
use std::cell::Cell;

type DestroyFn = unsafe extern "C" fn(*mut c_void);

const FILTERS: usize = 4;

/// `struct sdy_case` of the oracle.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    noise: u8,
    null_source: bool,
    private: bool,
    with_canvas: bool,
    with_parent: bool,
    clobber_private: bool,
    clobber_canvas: bool,
    clobber_parent: bool,
    destroying: i64,
    flags: u32,
    source_type: u32,
    /// 0 off the list, 1 alone, 2 head, 3 middle, 4 tail.
    list_place: u32,
    filters: u32,
    /// The stand-in call (from 0) after which the source changes, or -1.
    clobber_at: i64,
    clobber_flags: u32,
    clobber_type: u32,
    clobber_filters: u32,
    /// Non-zero: the clobber also clears the source's `next_audio_source`.
    clobber_list: u32,
}

unsafe extern "C" {
    fn oracle_sdy_source_size() -> usize;
    fn oracle_sdy_data_size() -> usize;
    fn oracle_sdy_case_size() -> usize;
    fn oracle_sdy_run(
        destroy_fn: Option<DestroyFn>,
        case: *const Case,
        log: *mut c_char,
        log_size: usize,
        source_bytes: *mut u8,
        prev_bytes: *mut u8,
        next_bytes: *mut u8,
        source_size: usize,
        data_bytes: *mut u8,
        data_size: usize,
        filter_values: *mut u64,
        filter_count: usize,
    ) -> bool;
    fn obs_source_destroy_valid(source: *mut c_void) -> bool;
    fn obs_source_destroy_set_destroying(source: *mut c_void) -> bool;
    fn obs_source_destroy_log_double_destroy();
    fn obs_source_destroy_output_flags(source: *const c_void) -> u32;
    fn obs_source_destroy_lock_audio_cb(source: *mut c_void);
    fn obs_source_destroy_free_audio_cb_list(source: *mut c_void);
    fn obs_source_destroy_unlock_audio_cb(source: *mut c_void);
    fn obs_source_destroy_lock_caption_cb(source: *mut c_void);
    fn obs_source_destroy_free_caption_cb_list(source: *mut c_void);
    fn obs_source_destroy_unlock_caption_cb(source: *mut c_void);
    fn obs_source_destroy_info_type(source: *const c_void) -> u32;
    fn obs_source_destroy_transition_clear(source: *mut c_void);
    fn obs_source_destroy_lock_audio_sources();
    fn obs_source_destroy_has_prev_next(source: *const c_void) -> bool;
    fn obs_source_destroy_unlink(source: *mut c_void);
    fn obs_source_destroy_has_next(source: *const c_void) -> bool;
    fn obs_source_destroy_link_next_back(source: *mut c_void);
    fn obs_source_destroy_unlock_audio_sources();
    fn obs_source_destroy_has_filter_parent(source: *const c_void) -> bool;
    fn obs_source_destroy_remove_from_parent(source: *mut c_void);
    fn obs_source_destroy_has_filters(source: *const c_void) -> bool;
    fn obs_source_destroy_remove_first_filter(source: *mut c_void);
    fn obs_source_destroy_remove_uuid(source: *mut c_void);
    fn obs_source_destroy_is_private(source: *const c_void) -> bool;
    fn obs_source_destroy_canvas_remove(source: *mut c_void);
    fn obs_source_destroy_remove_name(source: *mut c_void);
    fn obs_source_destroy_has_canvas(source: *const c_void) -> bool;
    fn obs_source_destroy_release_weak_canvas(source: *mut c_void);
    fn obs_source_destroy_clear_canvas(source: *mut c_void);
    fn obs_source_destroy_profiler_remove(source: *mut c_void);
    fn obs_source_destroy_queue_defer(source: *mut c_void);
}

const AUDIO: u32 = OBS_SOURCE_AUDIO;
const CANVAS: u32 = OBS_SOURCE_REQUIRES_CANVAS;
const TRANSITION: u32 = OBS_SOURCE_TYPE_TRANSITION;
/// `OBS_SOURCE_TYPE_INPUT`.
const INPUT: u32 = 0;

fn case() -> Case {
    Case {
        noise: 0xa5,
        null_source: false,
        private: false,
        with_canvas: false,
        with_parent: false,
        clobber_private: false,
        clobber_canvas: false,
        clobber_parent: false,
        destroying: 0,
        flags: 0,
        source_type: INPUT,
        list_place: 0,
        filters: 0,
        clobber_at: -1,
        clobber_flags: 0,
        clobber_type: INPUT,
        clobber_filters: 0,
        clobber_list: 0,
    }
}

/// What one call left: the log and the normalized bytes of the source, its
/// two neighbours, the core data and the filter array.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    log: String,
    source: Vec<u8>,
    prev: Vec<u8>,
    next: Vec<u8>,
    data: Vec<u8>,
    filters: [u64; FILTERS],
}

/// One call; `None` runs the original C.
fn run(case: &Case, destroy_fn: Option<DestroyFn>) -> Outcome {
    // SAFETY: plain size queries.
    let (source_size, data_size, case_size) = unsafe {
        (
            oracle_sdy_source_size(),
            oracle_sdy_data_size(),
            oracle_sdy_case_size(),
        )
    };
    assert_eq!(case_size, size_of::<Case>());
    let mut source = vec![0u8; source_size];
    let mut prev = vec![0u8; source_size];
    let mut next = vec![0u8; source_size];
    let mut data = vec![0u8; data_size];
    let mut filters = [0u64; FILTERS];
    let mut log = vec![0 as c_char; 2048];
    // SAFETY: the oracle builds and frees its own fixture and writes within
    // the sizes given.
    let ok = unsafe {
        oracle_sdy_run(
            destroy_fn,
            case,
            log.as_mut_ptr(),
            log.len(),
            source.as_mut_ptr(),
            prev.as_mut_ptr(),
            next.as_mut_ptr(),
            source_size,
            data.as_mut_ptr(),
            data_size,
            filters.as_mut_ptr(),
            FILTERS,
        )
    };
    assert!(ok, "the oracle's buffers fit {case:?}");
    // SAFETY: the oracle wrote a NUL-terminated log.
    let log = unsafe { CStr::from_ptr(log.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    Outcome {
        log,
        source,
        prev,
        next,
        data,
        filters,
    }
}

fn check(case: &Case) -> Outcome {
    let c = run(case, None);
    let rust = run(case, Some(obs_source_destroy));
    assert_eq!(c.log, rust.log, "log {case:?}");
    assert!(c.source == rust.source, "source bytes {case:?}");
    assert!(c.prev == rust.prev, "prev bytes {case:?}");
    assert!(c.next == rust.next, "next bytes {case:?}");
    assert!(c.data == rust.data, "core data bytes {case:?}");
    assert_eq!(c.filters, rust.filters, "filter array {case:?}");
    c
}

const VALID: &str = "V(source,obs_source_destroy,source);";
const CAPTION: &str = "L(caption_cb_mutex);F(caption_cb_list);U(caption_cb_mutex);";
const AUDIO_CB: &str = "L(audio_cb_mutex);F(audio_cb_list);U(audio_cb_mutex);";
const LIST: &str = "L(audio_sources_mutex);U(audio_sources_mutex);";
const UUID: &str = "Hu(source,sources_mutex,sources);";
const NAME: &str = "Hn(source,sources_mutex,public_sources);";
const TAIL: &str = "Pr(source);Q(queue,source);defer;";

#[test]
fn the_c_order_is_pinned() {
    assert_eq!(
        check(&case()).log,
        format!("{VALID}{CAPTION}{LIST}{UUID}{NAME}{TAIL}")
    );
    let mut null = case();
    null.null_source = true;
    assert_eq!(check(&null).log, "V(null,obs_source_destroy,source);");
    let mut double = case();
    double.destroying = 1;
    assert_eq!(
        check(&double).log,
        format!(
            "{VALID}B(100,Double destroy just occurred. Something called addref on a source \
             after it was already fully released, I guess.);"
        )
    );
    let mut full = case();
    full.flags = AUDIO | CANVAS;
    full.source_type = TRANSITION;
    full.list_place = 3;
    full.with_parent = true;
    full.filters = 2;
    assert_eq!(
        check(&full).log,
        format!(
            "{VALID}{AUDIO_CB}{CAPTION}T(source);{LIST}P(parent,source);\
             R(source,f0);R(source,f1);{UUID}N(source);{TAIL}"
        )
    );
    let mut private = case();
    private.private = true;
    private.with_canvas = true;
    assert_eq!(
        check(&private).log,
        format!("{VALID}{CAPTION}{LIST}{UUID}W(canvas);{TAIL}")
    );
}

#[test]
fn grid_matches_c() {
    let flag_sets = [
        0,
        AUDIO,
        CANVAS,
        AUDIO | CANVAS,
        u32::MAX,
        !(AUDIO | CANVAS),
    ];
    let mut cases = 0u32;
    for destroying in [0, 1, 2, -1] {
        for &flags in &flag_sets {
            for source_type in [INPUT, 1, TRANSITION, 3] {
                for list_place in 0..5 {
                    for filters in [0, 1, 3] {
                        for bits in 0..8u8 {
                            let c = Case {
                                noise: (cases as u8).wrapping_mul(37),
                                destroying,
                                flags,
                                source_type,
                                list_place,
                                filters,
                                with_parent: bits & 1 != 0,
                                private: bits & 2 != 0,
                                with_canvas: bits & 4 != 0,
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
    assert_eq!(cases, 4 * 6 * 4 * 5 * 3 * 8);
}

#[test]
fn every_clobber_point_matches_c() {
    // A public audio transition in the middle of the list with a parent and
    // two filters makes the most calls; every call can change what the C
    // reads after it.
    let mut base = case();
    base.flags = AUDIO;
    base.source_type = TRANSITION;
    base.list_place = 3;
    base.with_parent = true;
    base.filters = 2;
    let calls = check(&base).log.matches(';').count() as i64;
    let mut cases = 0;
    for clobber_at in 0..calls {
        for bits in 0..16u8 {
            for clobber_filters in [0, 1, 3] {
                let c = Case {
                    clobber_at,
                    clobber_flags: if bits & 1 != 0 { CANVAS } else { AUDIO },
                    clobber_type: if bits & 2 != 0 { TRANSITION } else { INPUT },
                    clobber_private: bits & 4 != 0,
                    clobber_canvas: bits & 8 != 0,
                    clobber_parent: bits & 4 == 0,
                    clobber_filters,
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
    // The flags change after the audio check: the canvas check sees them.
    let mut c = case();
    c.clobber_at = 1;
    c.clobber_flags = CANVAS;
    let log = check(&c).log;
    assert!(
        log.contains("N(source)") && !log.contains("audio_cb"),
        "{log}"
    );
    // The type changes while the caption list is freed.
    let mut c = case();
    c.clobber_at = 2;
    c.clobber_type = TRANSITION;
    assert!(check(&c).log.contains("T(source)"));
    // The parent and the privacy change at the list lock; the canvas too.
    let mut c = case();
    c.clobber_at = 4;
    c.clobber_parent = true;
    c.clobber_private = true;
    c.clobber_canvas = true;
    let log = check(&c).log;
    assert!(
        log.contains("P(parent,source)") && log.contains("W(canvas)"),
        "{log}"
    );
    // Filters appear after the parent's removal.
    let mut c = case();
    c.with_parent = true;
    c.clobber_at = 6;
    c.clobber_filters = 2;
    c.clobber_parent = true;
    assert_eq!(check(&c).log.matches("R(source,").count(), 2);
    // The list comes out linked past the source.
    let mut c = case();
    c.list_place = 3;
    let unlinked = check(&c);
    let mut off = case();
    off.list_place = 3;
    off.null_source = true;
    assert!(unlinked.prev != run(&off, None).prev);
}

// ---------------------------------------------------------------------------
// Mutants: the core over the real adapters, with one step changed.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mutant {
    /// A second destroy goes on after its log line.
    DoubleGoesOn,
    /// The audio callback list freed without its mutex.
    NoAudioCbLock,
    /// The caption list freed only for an audio source.
    CaptionOnlyForAudio,
    /// No transition clear.
    NoTransitionClear,
    /// The next source not linked back.
    NoLinkBack,
    /// The audio list unlinked after the unlock.
    UnlinkAfterUnlock,
    /// The flags read once for both checks.
    FlagsOnce,
    /// The filter count read once.
    FilterCountOnce,
    /// No refless removal from the parent.
    NoParentRemove,
    /// A private source's canvas released but not cleared.
    CanvasNotCleared,
    /// A public canvas source removed from the name list.
    NameForCanvas,
    /// The deferred destroy queued before the profiler removal.
    QueueFirst,
}

thread_local! {
    static MUTANT: Cell<Option<Mutant>> = const { Cell::new(None) };
}

/// The real adapters over the oracle's live fixture.
struct Host {
    source: *mut c_void,
}

// SAFETY (every adapter call below): the oracle's live fixture.
impl SourceDestroy for Host {
    fn valid(&mut self) -> bool {
        unsafe { obs_source_destroy_valid(self.source) }
    }
    fn set_destroying(&mut self) -> bool {
        unsafe { obs_source_destroy_set_destroying(self.source) }
    }
    fn log_double_destroy(&mut self) {
        unsafe { obs_source_destroy_log_double_destroy() }
    }
    fn output_flags(&mut self) -> u32 {
        unsafe { obs_source_destroy_output_flags(self.source) }
    }
    fn lock_audio_cb(&mut self) {
        unsafe { obs_source_destroy_lock_audio_cb(self.source) }
    }
    fn free_audio_cb_list(&mut self) {
        unsafe { obs_source_destroy_free_audio_cb_list(self.source) }
    }
    fn unlock_audio_cb(&mut self) {
        unsafe { obs_source_destroy_unlock_audio_cb(self.source) }
    }
    fn lock_caption_cb(&mut self) {
        unsafe { obs_source_destroy_lock_caption_cb(self.source) }
    }
    fn free_caption_cb_list(&mut self) {
        unsafe { obs_source_destroy_free_caption_cb_list(self.source) }
    }
    fn unlock_caption_cb(&mut self) {
        unsafe { obs_source_destroy_unlock_caption_cb(self.source) }
    }
    fn info_type(&mut self) -> u32 {
        unsafe { obs_source_destroy_info_type(self.source) }
    }
    fn transition_clear(&mut self) {
        unsafe { obs_source_destroy_transition_clear(self.source) }
    }
    fn lock_audio_sources(&mut self) {
        unsafe { obs_source_destroy_lock_audio_sources() }
    }
    fn has_prev_next(&mut self) -> bool {
        unsafe { obs_source_destroy_has_prev_next(self.source) }
    }
    fn unlink(&mut self) {
        unsafe { obs_source_destroy_unlink(self.source) }
    }
    fn has_next(&mut self) -> bool {
        unsafe { obs_source_destroy_has_next(self.source) }
    }
    fn link_next_back(&mut self) {
        unsafe { obs_source_destroy_link_next_back(self.source) }
    }
    fn unlock_audio_sources(&mut self) {
        unsafe { obs_source_destroy_unlock_audio_sources() }
    }
    fn has_filter_parent(&mut self) -> bool {
        unsafe { obs_source_destroy_has_filter_parent(self.source) }
    }
    fn remove_from_parent(&mut self) {
        unsafe { obs_source_destroy_remove_from_parent(self.source) }
    }
    fn has_filters(&mut self) -> bool {
        unsafe { obs_source_destroy_has_filters(self.source) }
    }
    fn remove_first_filter(&mut self) {
        unsafe { obs_source_destroy_remove_first_filter(self.source) }
    }
    fn remove_uuid(&mut self) {
        unsafe { obs_source_destroy_remove_uuid(self.source) }
    }
    fn is_private(&mut self) -> bool {
        unsafe { obs_source_destroy_is_private(self.source) }
    }
    fn canvas_remove(&mut self) {
        unsafe { obs_source_destroy_canvas_remove(self.source) }
    }
    fn remove_name(&mut self) {
        unsafe { obs_source_destroy_remove_name(self.source) }
    }
    fn has_canvas(&mut self) -> bool {
        unsafe { obs_source_destroy_has_canvas(self.source) }
    }
    fn release_weak_canvas(&mut self) {
        unsafe { obs_source_destroy_release_weak_canvas(self.source) }
    }
    fn clear_canvas(&mut self) {
        unsafe { obs_source_destroy_clear_canvas(self.source) }
    }
    fn profiler_remove(&mut self) {
        unsafe { obs_source_destroy_profiler_remove(self.source) }
    }
    fn queue_defer(&mut self) {
        unsafe { obs_source_destroy_queue_defer(self.source) }
    }
}

/// The core's steps with one changed.
fn mutant_destroy(host: &mut Host, mutant: Mutant) {
    if !host.valid() {
        return;
    }
    if host.set_destroying() {
        host.log_double_destroy();
        if mutant != Mutant::DoubleGoesOn {
            return;
        }
    }
    let flags = host.output_flags();
    let audio = flags & AUDIO != 0;
    if audio {
        if mutant != Mutant::NoAudioCbLock {
            host.lock_audio_cb();
        }
        host.free_audio_cb_list();
        if mutant != Mutant::NoAudioCbLock {
            host.unlock_audio_cb();
        }
    }
    if audio || mutant != Mutant::CaptionOnlyForAudio {
        host.lock_caption_cb();
        host.free_caption_cb_list();
        host.unlock_caption_cb();
    }
    if host.info_type() == TRANSITION && mutant != Mutant::NoTransitionClear {
        host.transition_clear();
    }
    host.lock_audio_sources();
    if mutant == Mutant::UnlinkAfterUnlock {
        host.unlock_audio_sources();
    }
    if host.has_prev_next() {
        host.unlink();
        if host.has_next() && mutant != Mutant::NoLinkBack {
            host.link_next_back();
        }
    }
    if mutant != Mutant::UnlinkAfterUnlock {
        host.unlock_audio_sources();
    }
    if host.has_filter_parent() && mutant != Mutant::NoParentRemove {
        host.remove_from_parent();
    }
    if mutant == Mutant::FilterCountOnce {
        if host.has_filters() {
            host.remove_first_filter();
        }
    } else {
        while host.has_filters() {
            host.remove_first_filter();
        }
    }
    host.remove_uuid();
    if !host.is_private() {
        let flags = if mutant == Mutant::FlagsOnce {
            flags
        } else {
            host.output_flags()
        };
        if flags & CANVAS != 0 && mutant != Mutant::NameForCanvas {
            host.canvas_remove();
        } else {
            host.remove_name();
        }
    } else if host.has_canvas() {
        host.release_weak_canvas();
        if mutant != Mutant::CanvasNotCleared {
            host.clear_canvas();
        }
    }
    if mutant == Mutant::QueueFirst {
        host.queue_defer();
        host.profiler_remove();
    } else {
        host.profiler_remove();
        host.queue_defer();
    }
}

unsafe extern "C" fn mutant_run_fn(source: *mut c_void) {
    let mutant = MUTANT.get().expect("a mutant is chosen");
    mutant_destroy(&mut Host { source }, mutant);
}

/// The unchanged core over the same adapters, as the mutants run.
unsafe extern "C" fn core_run_fn(source: *mut c_void) {
    destroy(&mut Host { source });
}

fn mutant_run(case: &Case, mutant: Mutant) -> Outcome {
    MUTANT.set(Some(mutant));
    let out = run(case, Some(mutant_run_fn));
    MUTANT.set(None);
    out
}

#[test]
fn the_comparison_rejects_mutants() {
    let mut double = case();
    double.destroying = 1;
    let mut audio = case();
    audio.flags = AUDIO;
    let mut transition = case();
    transition.source_type = TRANSITION;
    let mut middle = case();
    middle.list_place = 3;
    // The next link goes at the unlock: only an unlink under the lock
    // still sees it.
    let mut unlock = middle;
    unlock.clobber_at = 5;
    unlock.clobber_list = 1;
    let mut flags = case();
    flags.clobber_at = 1;
    flags.clobber_flags = CANVAS;
    let mut count = case();
    count.filters = 1;
    count.clobber_at = 6;
    count.clobber_filters = 2;
    let mut parent = case();
    parent.with_parent = true;
    let mut private = case();
    private.private = true;
    private.with_canvas = true;
    let mut canvas = case();
    canvas.flags = CANVAS;
    for (mutant, c) in [
        (Mutant::DoubleGoesOn, double),
        (Mutant::NoAudioCbLock, audio),
        (Mutant::CaptionOnlyForAudio, case()),
        (Mutant::NoTransitionClear, transition),
        (Mutant::NoLinkBack, middle),
        (Mutant::UnlinkAfterUnlock, unlock),
        (Mutant::FlagsOnce, flags),
        (Mutant::FilterCountOnce, count),
        (Mutant::NoParentRemove, parent),
        (Mutant::CanvasNotCleared, private),
        (Mutant::NameForCanvas, canvas),
        (Mutant::QueueFirst, case()),
    ] {
        // The unchanged core over the same host matches the C...
        assert_eq!(run(&c, None), run(&c, Some(core_run_fn)), "{mutant:?}");
        // ...and the mutant does not.
        assert_ne!(run(&c, None), mutant_run(&c, mutant), "{mutant:?}");
    }
}

proptest! {
    #[test]
    fn random_cases_match_c(
        noise in any::<u8>(),
        null_source in proptest::bool::weighted(0.05),
        destroying in prop_oneof![Just(0i64), Just(1), any::<i64>()],
        flags in any::<u32>(),
        source_type in 0u32..5,
        list_place in 0u32..5,
        filters in 0u32..=4,
        bits in any::<u8>(),
        clobber_at in -1i64..24,
        clobber_flags in any::<u32>(),
        clobber_type in 0u32..5,
        clobber_filters in 0u32..=4,
    ) {
        let c = Case {
            noise,
            null_source,
            private: bits & 1 != 0,
            with_canvas: bits & 2 != 0,
            with_parent: bits & 4 != 0,
            clobber_private: bits & 8 != 0,
            clobber_canvas: bits & 16 != 0,
            clobber_parent: bits & 32 != 0,
            destroying,
            flags,
            source_type,
            list_place,
            filters,
            clobber_at,
            clobber_flags,
            clobber_type,
            clobber_filters,
            clobber_list: u32::from(bits & 64 != 0),
        };
        let c_side = run(&c, None);
        let rust = run(&c, Some(obs_source_destroy));
        prop_assert_eq!(c_side, rust);
    }
}
