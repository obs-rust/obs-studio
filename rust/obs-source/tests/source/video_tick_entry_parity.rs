//! Tier 3: the original C `obs_source_video_tick()`
//! (`source_video_tick_entry.c`, the extracted file compiled renamed, with
//! the oracle's original decisions) against the Rust export, each side on
//! its own real-layout source and filters set up the same way. Both go
//! through the oracle's stand-ins for the validity check,
//! `obs_transition_tick()`, `async_tick()`, `process_media_actions()`,
//! `obs_source_deferred_update()`, `gs_texrender_reset()`, the show, hide,
//! activate and deactivate steps and the plugin's `video_tick` (the Rust
//! side through the production adapters), so one log holds every call in
//! order with the fields it is about at that moment. With the clobber bits
//! the stand-ins also rewrite the output flags after `async_tick()`, flip
//! the activate count from the show and hide steps, drop a filter from the
//! source's own step, flip `filter_texrender` from the deferred update, set
//! the rendered flags from the plugin's callback, clear `context.data` from
//! the activate steps, raise the defer and show counts from the media and
//! transition steps and flip each step's own flag, so a field read or
//! written out of place shows. The log, the fields, the filters' flags and
//! every other byte of the source and the filters must match over a grid
//! and a proptest. The filter walk's lock, references and releases are
//! logged too (#6497), with filters whose last reference is gone. Twelve
//! mutants, built on the same adapters and the same safe core, must not
//! match. No intentional differences or exclusions.
use core::ffi::{c_int, c_long, c_void};
use obs_source::ffi::source_video_tick_entry as rust;
use obs_source::video_tick_entry::{self, Host};
use proptest::prelude::*;
use std::cell::Cell;

const FILTERS: usize = 6;
const EVENTS: usize = 256;
const SECONDS: f32 = 0.016_666_668;

const VIDEO: u32 = 1;
const ASYNC: u32 = 1 << 2;
const MEDIA: u32 = 1 << 13;

const VALID: u32 = 1;
const TRANSITION: u32 = 2;
const ASYNC_TICK: u32 = 3;
const MEDIA_ACTIONS: u32 = 4;
const DEFERRED: u32 = 5;
const TEXRENDER: u32 = 6;
const SHOW: u32 = 7;
const ACTIVATE: u32 = 9;
const PLUGIN_TICK: u32 = 11;
const LOCK_FILTERS: u32 = 12;
const UNLOCK_FILTERS: u32 = 13;
const GET_REF: u32 = 14;
const RELEASE: u32 = 15;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct Spec {
    defer: i64,
    show_refs: i64,
    activate_refs: i64,
    source_type: i32,
    flags: u32,
    clob_flags: u32,
    filters: u32,
    clobber: u32,
    gone: u32,
    showing: bool,
    active: bool,
    texrender: bool,
    data: bool,
    video_tick: bool,
    async_rendered: bool,
    deinterlace_rendered: bool,
    null_source: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct RawEvent {
    kind: u32,
    token: i32,
    a: i64,
    b: i64,
}

#[repr(C)]
struct Log {
    events: u32,
    event: [RawEvent; EVENTS],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Outcome {
    defer: i64,
    show_refs: i64,
    activate_refs: i64,
    flags: u32,
    filters: u32,
    texrender: i32,
    showing: bool,
    active: bool,
    data: bool,
    async_rendered: bool,
    deinterlace_rendered: bool,
    filter_showing: [bool; FILTERS],
    filter_active: [bool; FILTERS],
}

unsafe extern "C" {
    fn oracle_vte_new(spec: *const Spec, side: i32) -> *mut c_void;
    fn oracle_vte_free(side: i32);
    fn oracle_vte_watch(side: i32);
    fn oracle_vte_log(out: *mut Log);
    fn oracle_vte_result(side: i32, out: *mut Outcome);
    fn oracle_vte_same() -> bool;
    fn oracle_vte_filters() -> usize;
    fn oracle_vte_run(seconds: f32);

    // The production adapters, for the mutants.
    fn obs_source_video_tick_entry_valid(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_type(source: *const c_void) -> c_int;
    fn obs_source_video_tick_entry_transition_tick(source: *mut c_void, seconds: f32);
    fn obs_source_video_tick_entry_flags(source: *const c_void) -> u32;
    fn obs_source_video_tick_entry_async_tick(source: *mut c_void);
    fn obs_source_video_tick_entry_media_actions(source: *mut c_void);
    fn obs_source_video_tick_entry_defer_update_count(source: *mut c_void) -> c_long;
    fn obs_source_video_tick_entry_deferred_update(source: *mut c_void);
    fn obs_source_video_tick_entry_has_filter_texrender(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_reset_filter_texrender(source: *mut c_void);
    fn obs_source_video_tick_entry_show_refs(source: *mut c_void) -> c_long;
    fn obs_source_video_tick_entry_showing(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_show(source: *mut c_void);
    fn obs_source_video_tick_entry_hide(source: *mut c_void);
    fn obs_source_video_tick_entry_set_showing(source: *mut c_void, showing: bool);
    fn obs_source_video_tick_entry_activate_refs(source: *mut c_void) -> c_long;
    fn obs_source_video_tick_entry_active(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_activate(source: *mut c_void);
    fn obs_source_video_tick_entry_deactivate(source: *mut c_void);
    fn obs_source_video_tick_entry_set_active(source: *mut c_void, active: bool);
    fn obs_source_video_tick_entry_filter_count(source: *const c_void) -> usize;
    fn obs_source_video_tick_entry_lock_filters(source: *mut c_void);
    fn obs_source_video_tick_entry_unlock_filters(source: *mut c_void);
    fn obs_source_video_tick_entry_filter_get_ref(
        source: *const c_void,
        index: usize,
    ) -> *mut c_void;
    fn obs_source_video_tick_entry_release_filter(filter: *mut c_void);
    fn obs_source_video_tick_entry_has_data(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_has_video_tick(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_call_video_tick(source: *mut c_void, seconds: f32);
    fn obs_source_video_tick_entry_clear_async_rendered(source: *mut c_void);
    fn obs_source_video_tick_entry_clear_deinterlace_rendered(source: *mut c_void);
}

/// The exports' core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// The output flags are read once and reused for the media step.
    FlagsReadOnce,
    /// The activate count is loaded with the show count, before the show
    /// edge runs.
    ActivateRefsEarly,
    /// The filters are walked from the first to the last.
    FiltersForward,
    /// The source's own step runs after its filters'.
    SourceAfterFilters,
    /// The filter count is read once and reused by the second edge's walk.
    FilterCountOnce,
    /// The filter lock is not taken.
    NoFilterLock,
    /// The filters are stepped with the filter lock still held.
    StepUnderLock,
    /// The references the walk takes are not released.
    NoRelease,
    /// `showing` is not stored.
    NoShowingStore,
    /// `gs_texrender_reset()` runs without the NULL check.
    TexrenderUnchecked,
    /// The plugin's tick is called without checking the data.
    TickWithoutData,
    /// The rendered flags are cleared before the plugin's tick.
    ClearFirst,
}

const MUTANTS: [Mutant; 12] = [
    Mutant::FlagsReadOnce,
    Mutant::ActivateRefsEarly,
    Mutant::FiltersForward,
    Mutant::SourceAfterFilters,
    Mutant::FilterCountOnce,
    Mutant::NoFilterLock,
    Mutant::StepUnderLock,
    Mutant::NoRelease,
    Mutant::NoShowingStore,
    Mutant::TexrenderUnchecked,
    Mutant::TickWithoutData,
    Mutant::ClearFirst,
];

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Src(*mut c_void);

struct MutantHost {
    mutant: Mutant,
    main: Src,
    flags: Cell<Option<u32>>,
    activate_refs: Cell<Option<i64>>,
    count: Cell<Option<usize>>,
    pending: Cell<Option<(bool, bool)>>,
    /// The source whose unlock a `StepUnderLock` mutant put off.
    locked: Cell<Option<Src>>,
}

impl MutantHost {
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
    /// The source's own step a `SourceAfterFilters` mutant put off: (show
    /// or activate, on or off).
    fn flush(&self, s: Src) {
        if let Some((show, on)) = self.pending.take() {
            unsafe {
                match (show, on) {
                    (true, true) => obs_source_video_tick_entry_show(s.0),
                    (true, false) => obs_source_video_tick_entry_hide(s.0),
                    (false, true) => obs_source_video_tick_entry_activate(s.0),
                    (false, false) => obs_source_video_tick_entry_deactivate(s.0),
                }
            }
        }
    }
    /// Whether this step on `s` is put off.
    fn defer(&self, s: Src, show: bool, on: bool) -> bool {
        if self.is(Mutant::SourceAfterFilters) && s == self.main {
            self.pending.set(Some((show, on)));
            return true;
        }
        false
    }
}

fn widen(n: c_long) -> i64 {
    #[allow(clippy::useless_conversion)]
    i64::from(n)
}

// SAFETY (every call): the oracle's live source and its filters, called as
// the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    fn valid(&self, s: Option<Src>) -> bool {
        unsafe { obs_source_video_tick_entry_valid(s.map_or(core::ptr::null_mut(), |s| s.0)) }
    }
    fn source_type(&self, s: Src) -> i32 {
        unsafe { obs_source_video_tick_entry_type(s.0) }
    }
    fn transition_tick(&self, s: Src, seconds: f32) {
        unsafe { obs_source_video_tick_entry_transition_tick(s.0, seconds) }
    }
    fn output_flags(&self, s: Src) -> u32 {
        if self.is(Mutant::FlagsReadOnce)
            && let Some(flags) = self.flags.get()
        {
            return flags;
        }
        let flags = unsafe { obs_source_video_tick_entry_flags(s.0) };
        self.flags.set(Some(flags));
        flags
    }
    fn async_tick(&self, s: Src) {
        unsafe { obs_source_video_tick_entry_async_tick(s.0) }
    }
    fn process_media_actions(&self, s: Src) {
        unsafe { obs_source_video_tick_entry_media_actions(s.0) }
    }
    fn defer_update_count(&self, s: Src) -> i64 {
        widen(unsafe { obs_source_video_tick_entry_defer_update_count(s.0) })
    }
    fn deferred_update(&self, s: Src) {
        unsafe { obs_source_video_tick_entry_deferred_update(s.0) }
    }
    fn has_filter_texrender(&self, s: Src) -> bool {
        self.is(Mutant::TexrenderUnchecked)
            || unsafe { obs_source_video_tick_entry_has_filter_texrender(s.0) }
    }
    fn reset_filter_texrender(&self, s: Src) {
        unsafe { obs_source_video_tick_entry_reset_filter_texrender(s.0) }
    }
    fn show_refs(&self, s: Src) -> i64 {
        if self.is(Mutant::ActivateRefsEarly) {
            self.activate_refs.set(Some(widen(unsafe {
                obs_source_video_tick_entry_activate_refs(s.0)
            })));
        }
        widen(unsafe { obs_source_video_tick_entry_show_refs(s.0) })
    }
    fn showing(&self, s: Src) -> bool {
        unsafe { obs_source_video_tick_entry_showing(s.0) }
    }
    fn show_source(&self, s: Src) {
        if !self.defer(s, true, true) {
            unsafe { obs_source_video_tick_entry_show(s.0) }
        }
    }
    fn hide_source(&self, s: Src) {
        if !self.defer(s, true, false) {
            unsafe { obs_source_video_tick_entry_hide(s.0) }
        }
    }
    fn set_showing(&self, s: Src, showing: bool) {
        self.flush(s);
        if let Some(locked) = self.locked.take() {
            unsafe { obs_source_video_tick_entry_unlock_filters(locked.0) }
        }
        if !self.is(Mutant::NoShowingStore) {
            unsafe { obs_source_video_tick_entry_set_showing(s.0, showing) }
        }
    }
    fn activate_refs(&self, s: Src) -> i64 {
        if let Some(refs) = self.activate_refs.get() {
            return refs;
        }
        widen(unsafe { obs_source_video_tick_entry_activate_refs(s.0) })
    }
    fn active(&self, s: Src) -> bool {
        unsafe { obs_source_video_tick_entry_active(s.0) }
    }
    fn activate_source(&self, s: Src) {
        if !self.defer(s, false, true) {
            unsafe { obs_source_video_tick_entry_activate(s.0) }
        }
    }
    fn deactivate_source(&self, s: Src) {
        if !self.defer(s, false, false) {
            unsafe { obs_source_video_tick_entry_deactivate(s.0) }
        }
    }
    fn set_active(&self, s: Src, active: bool) {
        self.flush(s);
        if let Some(locked) = self.locked.take() {
            unsafe { obs_source_video_tick_entry_unlock_filters(locked.0) }
        }
        unsafe { obs_source_video_tick_entry_set_active(s.0, active) }
    }
    fn filter_count(&self, s: Src) -> usize {
        if self.is(Mutant::FilterCountOnce)
            && let Some(count) = self.count.get()
        {
            return count;
        }
        let count = unsafe { obs_source_video_tick_entry_filter_count(s.0) };
        self.count.set(Some(count));
        count
    }
    fn lock_filters(&self, s: Src) {
        if !self.is(Mutant::NoFilterLock) {
            unsafe { obs_source_video_tick_entry_lock_filters(s.0) }
        }
    }
    fn unlock_filters(&self, s: Src) {
        if self.is(Mutant::NoFilterLock) {
            return;
        }
        if self.is(Mutant::StepUnderLock) {
            self.locked.set(Some(s));
            return;
        }
        unsafe { obs_source_video_tick_entry_unlock_filters(s.0) }
    }
    fn filter_get_ref(&self, s: Src, index: usize) -> Option<Src> {
        let index = if self.is(Mutant::FiltersForward) {
            self.count.get().unwrap_or(0) - 1 - index
        } else {
            index
        };
        let filter = unsafe { obs_source_video_tick_entry_filter_get_ref(s.0, index) };
        (!filter.is_null()).then_some(Src(filter))
    }
    fn release_filter(&self, filter: Src) {
        if !self.is(Mutant::NoRelease) {
            unsafe { obs_source_video_tick_entry_release_filter(filter.0) }
        }
    }
    fn has_data(&self, s: Src) -> bool {
        self.is(Mutant::TickWithoutData) || unsafe { obs_source_video_tick_entry_has_data(s.0) }
    }
    fn has_video_tick(&self, s: Src) -> bool {
        unsafe { obs_source_video_tick_entry_has_video_tick(s.0) }
    }
    fn call_video_tick(&self, s: Src, seconds: f32) {
        if self.is(Mutant::ClearFirst) {
            unsafe {
                obs_source_video_tick_entry_clear_async_rendered(s.0);
                obs_source_video_tick_entry_clear_deinterlace_rendered(s.0);
            }
        }
        unsafe { obs_source_video_tick_entry_call_video_tick(s.0, seconds) }
    }
    fn clear_async_rendered(&self, s: Src) {
        if !self.is(Mutant::ClearFirst) {
            unsafe { obs_source_video_tick_entry_clear_async_rendered(s.0) }
        }
    }
    fn clear_deinterlace_rendered(&self, s: Src) {
        if !self.is(Mutant::ClearFirst) {
            unsafe { obs_source_video_tick_entry_clear_deinterlace_rendered(s.0) }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    outcome: Outcome,
    log: Vec<RawEvent>,
}

fn take_log() -> Vec<RawEvent> {
    let mut log = Box::new(Log {
        events: 0,
        event: [RawEvent::default(); EVENTS],
    });
    unsafe { oracle_vte_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

fn outcome(side: i32) -> Outcome {
    let mut out = Outcome::default();
    unsafe { oracle_vte_result(side, &mut out) };
    out
}

/// One tick of `side` on its own source (side 0 for the C, 1 for the
/// others), the source left for [`compare`].
fn tick(spec: &Spec, side: Side) -> Run {
    let k = i32::from(!matches!(side, Side::C));
    let source = unsafe { oracle_vte_new(spec, k) };
    unsafe { oracle_vte_watch(k) };
    let passed = if spec.null_source {
        core::ptr::null_mut()
    } else {
        source
    };
    match side {
        Side::C => unsafe { oracle_vte_run(SECONDS) },
        Side::Rust => unsafe { rust::obs_source_video_tick(passed, SECONDS) },
        Side::Mutant(mutant) => video_tick_entry::video_tick(
            &MutantHost {
                mutant,
                main: Src(source),
                flags: Cell::new(None),
                activate_refs: Cell::new(None),
                count: Cell::new(None),
                pending: Cell::new(None),
                locked: Cell::new(None),
            },
            (!passed.is_null()).then_some(Src(passed)),
            SECONDS,
        ),
    }
    Run {
        outcome: outcome(k),
        log: take_log(),
    }
}

/// The C and `side` over `spec`: both runs, and whether the two sources and
/// filters are byte for byte the same.
fn compare(spec: &Spec, side: Side) -> (Run, Run, bool) {
    let c = tick(spec, Side::C);
    let other = tick(spec, side);
    let same = unsafe { oracle_vte_same() };
    unsafe {
        oracle_vte_free(0);
        oracle_vte_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, side: Side) -> bool {
    let (c, other, same) = compare(spec, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// A count and the flag it is against: no edge off, on, no edge on, off,
/// and a negative count against false.
const EDGES: [(i64, bool); 5] = [(0, false), (1, false), (2, true), (0, true), (-1, false)];

const CLOBBERS: [u32; 10] = [0, 1, 2, 4, 8, 16, 32, 64, 128, 255];

/// Visits every case of the grid with its index, built one at a time;
/// `visit` returns false to stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec) -> bool) {
    let mut index = 0_u64;
    for clobber in CLOBBERS {
        for source_type in [0, 2] {
            for flags in [VIDEO, VIDEO | ASYNC, VIDEO | MEDIA, VIDEO | ASYNC | MEDIA] {
                for defer in [-1, 0, 1] {
                    for (show_refs, showing) in EDGES {
                        for (activate_refs, active) in EDGES {
                            for filters in [0, 3] {
                                for texrender in [false, true] {
                                    for (data, video_tick) in
                                        [(true, true), (false, true), (true, false)]
                                    {
                                        let s = Spec {
                                            defer,
                                            show_refs,
                                            activate_refs,
                                            source_type,
                                            flags,
                                            clob_flags: if flags & MEDIA == 0 {
                                                VIDEO | MEDIA
                                            } else {
                                                VIDEO
                                            },
                                            filters,
                                            clobber,
                                            gone: if clobber == 255 { 2 } else { 0 },
                                            showing,
                                            active,
                                            texrender,
                                            data,
                                            video_tick,
                                            async_rendered: true,
                                            deinterlace_rendered: true,
                                            null_source: false,
                                        };
                                        if !visit(index, &s) {
                                            return;
                                        }
                                        index += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_oracle_has_the_filters_the_test_mirrors() {
    assert_eq!(unsafe { oracle_vte_filters() }, FILTERS);
}

#[test]
fn matches_c_over_the_grid() {
    let mut ran = 0_u32;
    for_each_case(|index, s| {
        if s.clobber == 0 || obs_c_oracle::parity::keep(index) {
            let (c, r, same) = compare(s, Side::Rust);
            assert_eq!(c, r, "{s:?}");
            assert!(same, "bytes differ: {s:?}");
            ran += 1;
        }
        true
    });
    assert!(ran > 0);
}

#[test]
fn a_null_source_logs_only_the_check() {
    let s = Spec {
        null_source: true,
        data: true,
        video_tick: true,
        ..Spec::default()
    };
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    assert_eq!(
        c.log,
        [RawEvent {
            kind: VALID,
            token: -1,
            a: 0,
            b: 1
        }]
    );
}

/// The pinned behaviours, read off the C's log: the flags read again after
/// `async_tick()`, the activate count after the show edge, the filters from
/// last to first, the rendered flags cleared after the plugin's tick.
#[test]
fn the_logs_pin_the_order() {
    let base = Spec {
        source_type: 2,
        flags: VIDEO | ASYNC,
        clob_flags: VIDEO | MEDIA,
        defer: 1,
        show_refs: 1,
        filters: 3,
        texrender: true,
        data: true,
        video_tick: true,
        async_rendered: true,
        deinterlace_rendered: true,
        ..Spec::default()
    };
    // async_tick() switches the flags to the media one; the source's show
    // step raises the activate count; the plugin sets the rendered flags.
    let s = Spec {
        clobber: 1 | 2 | 16,
        ..base
    };
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    let kinds: Vec<(u32, i32)> = c.log.iter().map(|e| (e.kind, e.token)).collect();
    assert_eq!(
        kinds,
        [
            (VALID, 0),
            (TRANSITION, 0),
            (ASYNC_TICK, 0),
            (MEDIA_ACTIONS, 0),
            (DEFERRED, 0),
            (TEXRENDER, 0),
            (SHOW, 0),
            (LOCK_FILTERS, 0),
            (GET_REF, 3),
            (GET_REF, 2),
            (GET_REF, 1),
            (UNLOCK_FILTERS, 0),
            (SHOW, 3),
            (RELEASE, 3),
            (SHOW, 2),
            (RELEASE, 2),
            (SHOW, 1),
            (RELEASE, 1),
            (ACTIVATE, 0),
            (LOCK_FILTERS, 0),
            (GET_REF, 3),
            (GET_REF, 2),
            (GET_REF, 1),
            (UNLOCK_FILTERS, 0),
            (ACTIVATE, 3),
            (RELEASE, 3),
            (ACTIVATE, 2),
            (RELEASE, 2),
            (ACTIVATE, 1),
            (RELEASE, 1),
            (PLUGIN_TICK, 0),
        ]
    );
    // The plugin found both flags set (they are cleared after it) and the
    // tick's seconds.
    let tick = c.log.last().unwrap();
    assert_eq!(tick.b, 3);
    assert_eq!(f64::from_bits(tick.a.cast_unsigned()), f64::from(SECONDS));
    assert!(!c.outcome.async_rendered && !c.outcome.deinterlace_rendered);
    assert!(c.outcome.showing && c.outcome.active);
    // The steps set a filter's own flags, never the tick: here they are
    // stand-ins, so the filters' flags stay as they were.
    assert!(!c.outcome.filter_showing.iter().any(|&s| s));
    assert!(!c.outcome.filter_active.iter().any(|&s| s));
}

#[test]
fn rejects_the_mutants() {
    for mutant in MUTANTS {
        let mut caught = false;
        for_each_case(|_, s| {
            caught = !matches(s, Side::Mutant(mutant));
            !caught
        });
        assert!(caught, "{mutant:?} survives");
    }
}

fn any_spec() -> impl Strategy<Value = Spec> {
    (
        (-3..=3_i64, -3..=3_i64, -3..=3_i64, -1..=4_i32),
        (any::<u32>(), any::<u32>(), 0..=6_u32, any::<u8>()),
        any::<[bool; 8]>(),
        0..64_u32,
    )
        .prop_map(
            |(
                (defer, show_refs, activate_refs, source_type),
                (flags, clob_flags, filters, clobber),
                b,
                gone,
            )| Spec {
                defer,
                show_refs,
                activate_refs,
                source_type,
                flags,
                clob_flags,
                filters,
                clobber: u32::from(clobber),
                gone,
                showing: b[0],
                active: b[1],
                texrender: b[2],
                data: b[3],
                video_tick: b[4],
                async_rendered: b[5],
                deinterlace_rendered: b[6],
                null_source: b[7] && b[0] && b[1],
            },
        )
}

#[test]
fn matches_c_on_random_ticks() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(1024),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(&any_spec(), |s| {
            let (c, r, same) = compare(&s, Side::Rust);
            prop_assert_eq!(c, r);
            prop_assert!(same);
            Ok(())
        })
        .unwrap();
}
