//! Tier 3: the original C `async_tick()` (`source_async_tick.c`, the
//! extracted file compiled renamed, with its `filter_frame()` and
//! `get_closest_frame()` and the oracle's original route and pacing)
//! against the Rust export, each side on its own real-layout source and
//! frames set up the same way. Both go through the oracle's stand-ins for
//! `async_mutex`, the canvas frame time, `deinterlace_process_last_frame()`,
//! `remove_async_frame()`, `filter_async_video()` and
//! `set_async_texture_size()` (the Rust side through the production
//! adapters), so one log holds every lock, unlock and call in order with
//! what it got and how deep the thread held `async_mutex`; with the clobber
//! bits the stand-ins also flip the deinterlace mode, rewrite
//! `last_frame_ts`, `async_unbuffered`, `last_sys_timestamp` and the
//! current slot mid-call, so a field read or written out of place shows.
//! The log, both slots, the queue, every frame's refs and `prev_frame`
//! flag, the fields and every other byte of the source and the frames must
//! match over a grid of routes, held frames, queues of 0 to 40 frames in
//! four timestamp patterns (around `MAX_ASYNC_FRAMES` for the heap copy),
//! buffered and unbuffered clocks, filter chains that keep, drop or
//! replace, texture results, deinterlace scripts and clobbers, and a
//! proptest. Eight mutants, built on the same adapters and the same safe
//! core, must not match. No intentional differences or exclusions.
use core::ffi::c_void;
use core::sync::atomic::{AtomicU64, Ordering};
use obs_source::async_tick::{self, Host, Slot};
use obs_source::ffi::source_async_tick as rust;
use proptest::prelude::*;
use std::cell::Cell;

const FRAMES: usize = 72;
const EVENTS: usize = 512;
const MS: u64 = 1_000_000;
const SEC: u64 = 1_000_000_000;
const T: u64 = 1000 * SEC;
const NOW: u64 = 7000 * SEC;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    frame_time: u64,
    last_sys_timestamp: u64,
    last_frame_ts: u64,
    ts: [u64; FRAMES],
    refs: [i32; FRAMES],
    chain: [i32; FRAMES],
    cur: i32,
    prev: i32,
    queued: u32,
    dl_prev: i32,
    dl_cur: i32,
    dl_mode: i32,
    clobber: u32,
    clob_cur: i32,
    unbuffered: bool,
    deinterlacing: bool,
    update_texture: bool,
    texture_size: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawEvent {
    kind: u32,
    depth: i32,
    a: i64,
    b: i64,
}

#[repr(C)]
struct Log {
    events: u32,
    event: [RawEvent; EVENTS],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outcome {
    last_sys_timestamp: u64,
    last_frame_ts: u64,
    cur: i32,
    prev: i32,
    queue: [i32; FRAMES],
    refs: [i32; FRAMES],
    queued: u32,
    deinterlace_mode: u32,
    unbuffered: bool,
    update_texture: bool,
    prev_frame: [bool; FRAMES],
}

unsafe extern "C" {
    fn oracle_at_new(spec: *const Spec, side: i32) -> *mut c_void;
    fn oracle_at_free(side: i32);
    fn oracle_at_watch(side: i32);
    fn oracle_at_log(out: *mut Log);
    fn oracle_at_result(side: i32, out: *mut Outcome);
    fn oracle_at_same() -> bool;
    fn oracle_at_frames() -> usize;
    fn oracle_at_run();

    // The production adapters, for the mutants.
    fn obs_source_async_tick_frame_time() -> u64;
    fn obs_source_async_tick_lock(source: *mut c_void);
    fn obs_source_async_tick_unlock(source: *mut c_void);
    fn obs_source_async_tick_deinterlacing(source: *const c_void) -> bool;
    fn obs_source_async_tick_deinterlace_last_frame(source: *mut c_void, sys_time: u64);
    fn obs_source_async_tick_frame(source: *const c_void, slot: i32) -> *mut c_void;
    fn obs_source_async_tick_set_frame(source: *mut c_void, slot: i32, frame: *mut c_void);
    fn obs_source_async_tick_remove_frame(source: *mut c_void, frame: *mut c_void);
    fn obs_source_async_tick_last_sys_timestamp(source: *const c_void) -> u64;
    fn obs_source_async_tick_set_last_sys_timestamp(source: *mut c_void, ts: u64);
    fn obs_source_async_tick_last_frame_ts(source: *const c_void) -> u64;
    fn obs_source_async_tick_last_frame_ts_ptr(source: *mut c_void) -> *mut u64;
    fn obs_source_async_tick_unbuffered(source: *const c_void) -> bool;
    fn obs_source_async_tick_queued(source: *const c_void) -> usize;
    fn obs_source_async_tick_queued_frame(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_async_tick_erase_front(source: *mut c_void);
    fn obs_source_async_tick_timestamp(frame: *const c_void) -> u64;
    fn obs_source_async_tick_add_ref(frame: *mut c_void);
    fn obs_source_async_tick_drop_ref(frame: *mut c_void);
    fn obs_source_async_tick_filter(source: *mut c_void, frame: *mut c_void) -> *mut c_void;
    fn obs_source_async_tick_set_texture_size(source: *mut c_void, frame: *const c_void) -> bool;
    fn obs_source_async_tick_set_update_texture(source: *mut c_void, update: bool);
}

/// The exports' core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// A NULL is never stored in a slot.
    NoNullStore,
    /// The walk's reference is dropped from the frame passed in.
    DropRefOnInput,
    /// The deinterlace mode is read again for the previous frame's filter
    /// (#7385).
    ModeReadAgain,
    /// A dropped frame is released before it is erased.
    RemoveBeforeErase,
    /// The filters run without `async_mutex`.
    FilterUnlocked,
    /// `async_update_texture` is always set true.
    UpdateAlwaysTrue,
    /// `last_sys_timestamp` is not stored.
    NoSysTimestamp,
    /// `last_frame_ts` is not stored.
    NoLastFrameTs,
}

const MUTANTS: [Mutant; 8] = [
    Mutant::NoNullStore,
    Mutant::DropRefOnInput,
    Mutant::ModeReadAgain,
    Mutant::RemoveBeforeErase,
    Mutant::FilterUnlocked,
    Mutant::UpdateAlwaysTrue,
    Mutant::NoSysTimestamp,
    Mutant::NoLastFrameTs,
];

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

#[derive(Clone, Copy)]
struct Src(*mut c_void);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Frm(*mut c_void);

fn frm(ptr: *mut c_void) -> Option<Frm> {
    (!ptr.is_null()).then_some(Frm(ptr))
}

fn ptr(frame: Option<Frm>) -> *mut c_void {
    frame.map_or(core::ptr::null_mut(), |f| f.0)
}

fn slot(slot: Slot) -> i32 {
    match slot {
        Slot::Cur => 0,
        Slot::Prev => 1,
    }
}

struct MutantHost {
    mutant: Mutant,
    mode: Cell<Option<bool>>,
    last_ref: Cell<Option<Frm>>,
    pending_erase: Cell<bool>,
    source: Src,
}

impl MutantHost {
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
    /// The erase a `RemoveBeforeErase` mutant put off.
    fn flush(&self) {
        if self.pending_erase.replace(false) {
            unsafe { obs_source_async_tick_erase_front(self.source.0) }
        }
    }
}

// SAFETY (every call): the oracle's live source and its frames, called as
// the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    type Frame = Frm;
    fn frame_time(&self) -> u64 {
        unsafe { obs_source_async_tick_frame_time() }
    }
    fn lock(&self, s: Src) {
        unsafe { obs_source_async_tick_lock(s.0) }
    }
    fn unlock(&self, s: Src) {
        self.flush();
        unsafe { obs_source_async_tick_unlock(s.0) }
    }
    fn deinterlacing_enabled(&self, s: Src) -> bool {
        let mode = unsafe { obs_source_async_tick_deinterlacing(s.0) };
        self.mode.set(Some(mode));
        mode
    }
    fn deinterlace_process_last_frame(&self, s: Src, sys_time: u64) {
        unsafe { obs_source_async_tick_deinterlace_last_frame(s.0, sys_time) }
    }
    fn frame(&self, s: Src, which: Slot) -> Option<Frm> {
        self.flush();
        frm(unsafe { obs_source_async_tick_frame(s.0, slot(which)) })
    }
    fn set_frame(&self, s: Src, which: Slot, frame: Option<Frm>) {
        self.flush();
        if self.is(Mutant::NoNullStore) && frame.is_none() {
            return;
        }
        unsafe { obs_source_async_tick_set_frame(s.0, slot(which), ptr(frame)) }
    }
    fn remove_async_frame(&self, s: Src, frame: Frm) {
        unsafe { obs_source_async_tick_remove_frame(s.0, frame.0) }
        self.flush();
    }
    fn last_sys_timestamp(&self, s: Src) -> u64 {
        unsafe { obs_source_async_tick_last_sys_timestamp(s.0) }
    }
    fn set_last_sys_timestamp(&self, s: Src, ts: u64) {
        if !self.is(Mutant::NoSysTimestamp) {
            unsafe { obs_source_async_tick_set_last_sys_timestamp(s.0, ts) }
        }
        if self.is(Mutant::ModeReadAgain)
            && self.mode.get() == Some(false)
            && unsafe { obs_source_async_tick_deinterlacing(s.0) }
        {
            async_tick::filter_frame(self, s, Slot::Prev);
        }
    }
    fn last_frame_ts(&self, s: Src) -> u64 {
        unsafe { obs_source_async_tick_last_frame_ts(s.0) }
    }
    fn set_last_frame_ts(&self, s: Src, ts: u64) {
        self.flush();
        if !self.is(Mutant::NoLastFrameTs) {
            unsafe { AtomicU64::from_ptr(obs_source_async_tick_last_frame_ts_ptr(s.0)) }
                .store(ts, Ordering::Relaxed);
        }
    }
    fn async_unbuffered(&self, s: Src) -> bool {
        unsafe { obs_source_async_tick_unbuffered(s.0) }
    }
    fn queued(&self, s: Src) -> usize {
        self.flush();
        unsafe { obs_source_async_tick_queued(s.0) }
    }
    fn queued_frame(&self, s: Src, index: usize) -> Frm {
        self.flush();
        Frm(unsafe { obs_source_async_tick_queued_frame(s.0, index) })
    }
    fn erase_front(&self, s: Src) {
        if self.is(Mutant::RemoveBeforeErase) {
            self.pending_erase.set(true);
        } else {
            unsafe { obs_source_async_tick_erase_front(s.0) }
        }
    }
    fn timestamp(&self, frame: Frm) -> u64 {
        unsafe { obs_source_async_tick_timestamp(frame.0) }
    }
    fn add_ref(&self, frame: Frm) {
        self.last_ref.set(Some(frame));
        unsafe { obs_source_async_tick_add_ref(frame.0) }
    }
    fn drop_ref(&self, frame: Frm) {
        let frame = if self.is(Mutant::DropRefOnInput) {
            self.last_ref.get().unwrap_or(frame)
        } else {
            frame
        };
        unsafe { obs_source_async_tick_drop_ref(frame.0) }
    }
    fn filter_async_video(&self, s: Src, frame: Frm) -> Option<Frm> {
        if self.is(Mutant::FilterUnlocked) {
            unsafe { obs_source_async_tick_unlock(s.0) }
        }
        let out = frm(unsafe { obs_source_async_tick_filter(s.0, frame.0) });
        if self.is(Mutant::FilterUnlocked) {
            unsafe { obs_source_async_tick_lock(s.0) }
        }
        out
    }
    fn set_async_texture_size(&self, s: Src, frame: Frm) -> bool {
        unsafe { obs_source_async_tick_set_texture_size(s.0, frame.0) }
    }
    fn set_async_update_texture(&self, s: Src, update: bool) {
        let update = update || self.is(Mutant::UpdateAlwaysTrue);
        unsafe { obs_source_async_tick_set_update_texture(s.0, update) }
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
        event: [RawEvent {
            kind: 0,
            depth: 0,
            a: 0,
            b: 0,
        }; EVENTS],
    });
    unsafe { oracle_at_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

fn outcome(side: i32) -> Outcome {
    let mut out = Outcome {
        last_sys_timestamp: 0,
        last_frame_ts: 0,
        cur: 0,
        prev: 0,
        queue: [0; FRAMES],
        refs: [0; FRAMES],
        queued: 0,
        deinterlace_mode: 0,
        unbuffered: false,
        update_texture: false,
        prev_frame: [false; FRAMES],
    };
    unsafe { oracle_at_result(side, &mut out) };
    out
}

/// One tick of `side` on its own source (side 0 for the C, 1 for the
/// others), the source left for [`same`].
fn tick(spec: &Spec, side: Side) -> Run {
    let k = i32::from(!matches!(side, Side::C));
    let source = unsafe { oracle_at_new(spec, k) };
    unsafe { oracle_at_watch(k) };
    match side {
        Side::C => unsafe { oracle_at_run() },
        Side::Rust => unsafe { rust::async_tick(source) },
        Side::Mutant(mutant) => async_tick::async_tick(
            &MutantHost {
                mutant,
                mode: Cell::new(None),
                last_ref: Cell::new(None),
                pending_erase: Cell::new(false),
                source: Src(source),
            },
            Src(source),
        ),
    }
    Run {
        outcome: outcome(k),
        log: take_log(),
    }
}

/// The C and `side` over `spec`: both runs, and whether the two sources
/// and frames are byte for byte the same.
fn compare(spec: &Spec, side: Side) -> (Run, Run, bool) {
    let c = tick(spec, Side::C);
    let other = tick(spec, side);
    let same = unsafe { oracle_at_same() };
    unsafe {
        oracle_at_free(0);
        oracle_at_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, side: Side) -> bool {
    let (c, other, same) = compare(spec, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// The queue's timestamp patterns: on time, past a jump, not due yet, the
/// clock past the first frames.
#[derive(Debug, Clone, Copy)]
enum Pattern {
    OnTime,
    Jump,
    Future,
    Passed,
}

const PATTERNS: [Pattern; 4] = [
    Pattern::OnTime,
    Pattern::Jump,
    Pattern::Future,
    Pattern::Passed,
];

fn timestamp(pattern: Pattern, i: u64) -> u64 {
    match pattern {
        Pattern::OnTime => T + i * 33 * MS,
        Pattern::Jump => T + 10 * SEC + i * 33 * MS,
        Pattern::Future => T + SEC + i * 100 * MS,
        Pattern::Passed => T - 100 * MS + i * 50 * MS,
    }
}

/// A held current frame, a held previous frame, a replacement, the
/// deinterlace stand-in's frames and the clobber's frame.
const HELD_CUR: i32 = 60;
const HELD_PREV: i32 = 61;
const REPLACEMENT: i32 = 62;
const DL_PREV: i32 = 63;
const DL_CUR: i32 = 64;
const CLOB_CUR: i32 = 65;

/// What the filters do with every frame.
#[derive(Debug, Clone, Copy)]
enum Chain {
    Keep,
    Null,
    Replace,
    /// The previous frame's filter drops it; the current one is kept.
    Mixed,
}

fn spec(pattern: Pattern, queued: u32, last_frame_ts: u64, unbuffered: bool) -> Spec {
    let mut ts = [0; FRAMES];
    for (i, t) in ts.iter_mut().enumerate() {
        *t = timestamp(pattern, u64::try_from(i).unwrap());
    }
    Spec {
        frame_time: NOW,
        last_sys_timestamp: NOW - 33 * MS,
        last_frame_ts,
        ts,
        refs: [1; FRAMES],
        chain: [-1; FRAMES],
        cur: -1,
        prev: -1,
        queued,
        dl_prev: -2,
        dl_cur: -2,
        dl_mode: -1,
        clobber: 0,
        clob_cur: CLOB_CUR,
        unbuffered,
        deinterlacing: false,
        update_texture: false,
        texture_size: true,
    }
}

fn set_chain(spec: &mut Spec, chain: Chain) {
    for (i, c) in spec.chain.iter_mut().enumerate() {
        *c = match chain {
            Chain::Keep => -1,
            Chain::Null => -2,
            Chain::Replace => REPLACEMENT,
            Chain::Mixed => {
                if [HELD_PREV, DL_PREV].contains(&i32::try_from(i).unwrap()) {
                    -2
                } else {
                    -1
                }
            }
        };
    }
}

/// The deinterlace stand-in's scripts: the slots as found, both set, both
/// cleared, and both set with the mode left disabled or enabled.
const DEINTERLACE: [(i32, i32, i32); 5] = [
    (-2, -2, -1),
    (DL_PREV, DL_CUR, -1),
    (-1, -1, -1),
    (DL_PREV, DL_CUR, 0),
    (-1, DL_CUR, 1),
];

const CLOBBERS: [u32; 6] = [0, 1, 2, 4, 8, 15];

/// Visits every case of the grid with its index, built one at a time (a
/// `Spec` is about 1.2 KB, so the grid is never held); `visit` returns
/// false to stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec) -> bool) {
    let mut index = 0_u64;
    for pattern in PATTERNS {
        for queued in [0, 1, 2, 3, 29, 30, 31, 40] {
            for last_frame_ts in [0, T] {
                for unbuffered in [false, true] {
                    let base = spec(pattern, queued, last_frame_ts, unbuffered);
                    for deinterlacing in [false, true] {
                        let scripts: &[(i32, i32, i32)] = if deinterlacing {
                            &DEINTERLACE
                        } else {
                            &DEINTERLACE[..1]
                        };
                        for &(dl_prev, dl_cur, dl_mode) in scripts {
                            for (cur, prev) in [
                                (-1, -1),
                                (HELD_CUR, -1),
                                (-1, HELD_PREV),
                                (HELD_CUR, HELD_PREV),
                            ] {
                                for (chain, texture_size) in [
                                    (Chain::Keep, true),
                                    (Chain::Null, true),
                                    (Chain::Replace, false),
                                    (Chain::Mixed, false),
                                ] {
                                    for clobber in CLOBBERS {
                                        let mut s = base;
                                        s.deinterlacing = deinterlacing;
                                        s.dl_prev = dl_prev;
                                        s.dl_cur = dl_cur;
                                        s.dl_mode = dl_mode;
                                        s.cur = cur;
                                        s.prev = prev;
                                        s.texture_size = texture_size;
                                        s.clobber = clobber;
                                        set_chain(&mut s, chain);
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

/// Whether the parity level runs case `index`: the edge scripts always
/// (no clobber, the deinterlace mode left as it was), the rest sampled.
fn sampled(index: u64, s: &Spec) -> bool {
    (s.clobber == 0 && s.dl_mode == -1) || obs_c_oracle::parity::keep(index)
}

#[test]
fn the_oracle_has_the_frames_the_test_mirrors() {
    assert_eq!(unsafe { oracle_at_frames() }, FRAMES);
}

#[test]
fn matches_c_over_the_grid() {
    let mut ran = 0_u32;
    for_each_case(|index, s| {
        if sampled(index, s) {
            let (c, r, same) = compare(s, Side::Rust);
            assert_eq!(c, r, "{s:?}");
            assert!(same, "bytes differ: {s:?}");
            ran += 1;
        }
        true
    });
    assert!(ran > 0);
}

/// The logs see the frame time before the lock, the filters under it and
/// the drops with the queue already shortened.
#[test]
fn the_logs_see_the_lock_and_the_calls() {
    let s = spec(Pattern::OnTime, 3, T, true);
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    let kinds: Vec<(u32, i32, i64, i64)> =
        c.log.iter().map(|e| (e.kind, e.depth, e.a, e.b)).collect();
    assert_eq!(
        kinds,
        [
            (4, 0, 0, 0),
            (1, 1, 0, 0),
            (6, 1, 0, 2),
            (6, 1, 1, 1),
            (7, 1, 2, 2),
            (8, 1, 2, 2),
            (2, 0, 0, 0),
        ]
    );
    assert_eq!(c.outcome.cur, 2);
    assert_eq!(c.outcome.refs[2], 1);
    assert!(c.outcome.update_texture);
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

fn any_token() -> impl Strategy<Value = i32> {
    prop_oneof![Just(-1), 0..i32::try_from(FRAMES).unwrap()]
}

fn any_spec() -> impl Strategy<Value = Spec> {
    (
        (0..=45_u32, any::<[u64; 3]>(), any::<[bool; 5]>(), 0..16_u32),
        (
            any_token(),
            any_token(),
            any_token(),
            any_token(),
            -1..=1_i32,
        ),
        (
            prop::collection::vec(any::<u32>(), FRAMES),
            prop::collection::vec(-2..i32::try_from(FRAMES).unwrap(), FRAMES),
        ),
    )
        .prop_map(
            |(
                (queued, [t0, last_sys, last_frame], flags, clobber),
                (cur, prev, dl_prev, dl_cur, dl_mode),
                (gaps, chain),
            )| {
                let mut s = spec(Pattern::OnTime, queued, 0, flags[0]);
                // Timestamps from random gaps after a random start, the
                // last frame time and the clock around them.
                let mut t = t0 >> 2;
                for (ts, gap) in s.ts.iter_mut().zip(&gaps) {
                    *ts = t;
                    t = t.wrapping_add(u64::from(*gap) * 1000);
                }
                s.frame_time = last_sys.wrapping_add(t0 % (3 * SEC));
                s.last_sys_timestamp = last_sys;
                s.last_frame_ts = if flags[1] { 0 } else { last_frame >> 2 };
                s.deinterlacing = flags[2];
                s.texture_size = flags[3];
                s.update_texture = flags[4];
                s.clobber = clobber;
                s.cur = cur;
                s.prev = prev;
                s.dl_prev = dl_prev;
                s.dl_cur = dl_cur;
                s.dl_mode = dl_mode;
                for (c, v) in s.chain.iter_mut().zip(&chain) {
                    *c = *v;
                }
                s
            },
        )
}

#[test]
fn matches_c_on_random_ticks() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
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
