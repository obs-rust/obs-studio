//! Tier 3: the original C `async_tick()` (`source_async_tick.c`, the
//! extracted file compiled renamed, with its `filter_frame()` and
//! `get_closest_frame()` and the oracle's original route and pacing)
//! against the Rust export, each side on its own real-layout source and
//! frames set up the same way. Both go through the oracle's stand-ins for
//! `async_mutex`, the canvas frame time, `deinterlace_process_last_frame()`,
//! `remove_async_frame()`, `filter_async_video()`, the graphics context and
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
//! replace, texture formats and results, a draw that comes first,
//! deinterlace scripts and clobbers, and a proptest. Eleven mutants, built on the same adapters and the same safe
//! core, must not match. No intentional differences or exclusions.
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicU64, Ordering};
use obs_source::async_tick::{self, Host, Released, Slot};
use obs_source::async_upload::Format;
use obs_source::ffi::async_frames::{AsyncFrames, Fields, Frame, Source};
use obs_source::ffi::source_async_tick as rust;
use obs_source::ffi::source_async_upload::obs_source_async_upload_format;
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
    texture_differs: u8,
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
    fn obs_source_async_frames_lock(source: *mut c_void, out: *mut Fields);
    fn obs_source_async_frames_unlock(source: *mut c_void);
    fn obs_source_async_tick_deinterlacing(source: *const c_void) -> bool;
    fn obs_source_async_tick_deinterlace_last_frame(source: *mut c_void, sys_time: u64);
    fn obs_source_async_tick_remove_frame(source: *mut c_void, frame: *mut c_void);
    fn obs_source_async_tick_last_sys_timestamp(source: *const c_void) -> u64;
    fn obs_source_async_tick_set_last_sys_timestamp(source: *mut c_void, ts: u64);
    fn obs_source_async_tick_last_frame_ts(source: *const c_void) -> u64;
    fn obs_source_async_tick_last_frame_ts_ptr(source: *mut c_void) -> *mut u64;
    fn obs_source_async_tick_unbuffered(source: *const c_void) -> bool;
    fn obs_source_async_tick_filter(source: *mut c_void, frame: *mut c_void) -> *mut c_void;
    fn obs_source_async_tick_texture_format(
        source: *const c_void,
    ) -> obs_source_async_upload_format;
    fn obs_source_async_tick_enter_context();
    fn obs_source_async_tick_leave_context();
    fn obs_source_async_tick_set_texture_size(
        source: *mut c_void,
        shape: obs_source_async_upload_format,
    ) -> bool;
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
    /// `async_update_texture` stays true when the textures fail.
    UpdateAlwaysTrue,
    /// Graphics is entered with `async_mutex` held, as before #7690.
    GraphicsUnderLock,
    /// Every frame has the textures remade.
    AlwaysRefit,
    /// The textures are remade though a draw took the frame first.
    RefitTakenFrame,
    /// `last_sys_timestamp` is not stored.
    NoSysTimestamp,
    /// `last_frame_ts` is not stored.
    NoLastFrameTs,
}

const MUTANTS: [Mutant; 11] = [
    Mutant::NoNullStore,
    Mutant::DropRefOnInput,
    Mutant::ModeReadAgain,
    Mutant::RemoveBeforeErase,
    Mutant::FilterUnlocked,
    Mutant::UpdateAlwaysTrue,
    Mutant::GraphicsUnderLock,
    Mutant::AlwaysRefit,
    Mutant::RefitTakenFrame,
    Mutant::NoSysTimestamp,
    Mutant::NoLastFrameTs,
];

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

struct MutantHost {
    mutant: Mutant,
    mode: Cell<Option<bool>>,
    last_ref: Cell<Option<Frame>>,
    pending_erase: Cell<bool>,
    in_graphics: Cell<Option<Frame>>,
    cur: Cell<Option<Frame>>,
    source: Source,
}

impl MutantHost {
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
    /// The erase a `RemoveBeforeErase` mutant put off.
    fn flush(&self) {
        if self.pending_erase.replace(false) {
            self.held().frames.erase_front();
        }
    }
    /// The mutex is held already, by the core's guard.
    fn held(&self) -> MutantGuard<'_> {
        MutantGuard {
            host: self,
            // SAFETY: the oracle's live source, inside the core's lock.
            frames: unsafe { AsyncFrames::held(self.source) },
            flush: false,
        }
    }
}

/// The production guard; an erase put off is done before it unlocks.
struct MutantGuard<'a> {
    host: &'a MutantHost,
    frames: AsyncFrames,
    flush: bool,
}

impl Drop for MutantGuard<'_> {
    fn drop(&mut self) {
        if self.flush {
            self.host.flush();
        }
    }
}

// SAFETY (every call): the oracle's live source and its frames, called as
// the core calls the production host.
impl Host for MutantHost {
    type Source = Source;
    type Frame = Frame;
    type Guard<'a> = MutantGuard<'a>;
    fn frame_time(&self) -> u64 {
        unsafe { obs_source_async_tick_frame_time() }
    }
    fn lock(&self, s: Source) -> MutantGuard<'_> {
        MutantGuard {
            host: self,
            frames: AsyncFrames::lock(s),
            flush: true,
        }
    }
    fn deinterlacing_enabled(&self, s: Source) -> bool {
        let mode = unsafe { obs_source_async_tick_deinterlacing(s.as_ptr()) };
        self.mode.set(Some(mode));
        mode
    }
    fn deinterlace_process_last_frame(&self, s: Source, sys_time: u64) {
        unsafe { obs_source_async_tick_deinterlace_last_frame(s.as_ptr(), sys_time) }
    }
    fn frame(&self, g: &MutantGuard<'_>, which: Slot) -> Option<Frame> {
        self.flush();
        let frame = g.frames.frame(which);
        if self.is(Mutant::RefitTakenFrame) && self.in_graphics.get().is_some() {
            return self.in_graphics.get();
        }
        frame
    }
    fn set_frame(&self, g: &MutantGuard<'_>, which: Slot, frame: Option<Frame>) {
        self.flush();
        if self.is(Mutant::NoNullStore) && frame.is_none() {
            return;
        }
        g.frames.set_frame(which, frame);
    }
    fn remove_async_frame(&self, s: Source, frame: Frame) {
        unsafe { obs_source_async_tick_remove_frame(s.as_ptr(), frame.as_ptr()) }
        self.flush();
    }
    fn last_sys_timestamp(&self, s: Source) -> u64 {
        unsafe { obs_source_async_tick_last_sys_timestamp(s.as_ptr()) }
    }
    fn set_last_sys_timestamp(&self, s: Source, ts: u64) {
        if !self.is(Mutant::NoSysTimestamp) {
            unsafe { obs_source_async_tick_set_last_sys_timestamp(s.as_ptr(), ts) }
        }
        if self.is(Mutant::ModeReadAgain)
            && self.mode.get() == Some(false)
            && unsafe { obs_source_async_tick_deinterlacing(s.as_ptr()) }
        {
            async_tick::filter_frame(self, s, &self.held(), Slot::Prev);
        }
    }
    fn last_frame_ts(&self, s: Source) -> u64 {
        unsafe { obs_source_async_tick_last_frame_ts(s.as_ptr()) }
    }
    fn set_last_frame_ts(&self, s: Source, ts: u64) {
        self.flush();
        if !self.is(Mutant::NoLastFrameTs) {
            unsafe { AtomicU64::from_ptr(obs_source_async_tick_last_frame_ts_ptr(s.as_ptr())) }
                .store(ts, Ordering::Relaxed);
        }
    }
    fn async_unbuffered(&self, s: Source) -> bool {
        unsafe { obs_source_async_tick_unbuffered(s.as_ptr()) }
    }
    fn queued(&self, g: &MutantGuard<'_>) -> usize {
        self.flush();
        g.frames.queued()
    }
    fn queued_frame(&self, g: &MutantGuard<'_>, index: usize) -> Option<Frame> {
        self.flush();
        g.frames.queued_frame(index)
    }
    fn erase_front(&self, g: &MutantGuard<'_>) {
        if self.is(Mutant::RemoveBeforeErase) {
            self.pending_erase.set(true);
        } else {
            g.frames.erase_front();
        }
    }
    fn timestamp(&self, frame: Frame) -> u64 {
        frame.timestamp()
    }
    fn add_ref(&self, frame: Frame) {
        self.last_ref.set(Some(frame));
        frame.add_ref();
    }
    fn drop_ref(&self, frame: Frame) {
        let frame = if self.is(Mutant::DropRefOnInput) {
            self.last_ref.get().unwrap_or(frame)
        } else {
            frame
        };
        // SAFETY: the test's frames outlive the call at any count.
        unsafe { frame.drop_ref() };
    }
    fn filter_async_video(&self, s: Source, frame: Frame) -> Option<Frame> {
        if self.is(Mutant::FilterUnlocked) {
            unsafe { obs_source_async_frames_unlock(s.as_ptr()) }
        }
        let out = unsafe { Frame::new(obs_source_async_tick_filter(s.as_ptr(), frame.as_ptr())) };
        if self.is(Mutant::FilterUnlocked) {
            let mut fields = MaybeUninit::uninit();
            unsafe { obs_source_async_frames_lock(s.as_ptr(), fields.as_mut_ptr()) }
        }
        out
    }
    fn frame_format(&self, frame: Frame) -> Format {
        self.cur.set(Some(frame));
        Format {
            width: frame.width(),
            height: frame.height(),
            format: frame.format(),
            full_range: frame.full_range(),
            trc: frame.trc(),
        }
    }
    fn texture_format(&self, s: Source) -> Format {
        if self.is(Mutant::AlwaysRefit) {
            return Format::default();
        }
        unsafe { obs_source_async_tick_texture_format(s.as_ptr()) }.into()
    }
    fn enter_context(&self, _: &Released) {
        if self.is(Mutant::GraphicsUnderLock) {
            let mut fields = MaybeUninit::uninit();
            unsafe { obs_source_async_frames_lock(self.source.as_ptr(), fields.as_mut_ptr()) }
        }
        self.in_graphics.set(self.cur.get());
        unsafe { obs_source_async_tick_enter_context() }
    }
    fn leave_context(&self) {
        unsafe { obs_source_async_tick_leave_context() }
        if self.is(Mutant::GraphicsUnderLock) {
            unsafe { obs_source_async_frames_unlock(self.source.as_ptr()) }
        }
    }
    fn set_async_texture_size(&self, s: Source, frame: Format) -> bool {
        unsafe { obs_source_async_tick_set_texture_size(s.as_ptr(), frame.into()) }
    }
    fn set_async_update_texture(&self, s: Source, update: bool) {
        let update = update || self.is(Mutant::UpdateAlwaysTrue);
        unsafe { obs_source_async_tick_set_update_texture(s.as_ptr(), update) }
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
                in_graphics: Cell::new(None),
                cur: Cell::new(None),
                source: unsafe { Source::new(source) }.unwrap(),
            },
            unsafe { Source::new(source) }.unwrap(),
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
        texture_differs: 1,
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

const CLOBBERS: [u32; 7] = [0, 1, 2, 4, 8, 16, 31];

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
                                for (chain, texture_size, texture_differs) in [
                                    (Chain::Keep, true, 1),
                                    (Chain::Keep, true, 0),
                                    (Chain::Null, true, 1),
                                    (Chain::Replace, false, 4),
                                    (Chain::Mixed, false, 2),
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
                                        s.texture_differs = texture_differs;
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

/// The logs see the frame time before the lock, the filters under it,
/// graphics and the textures after it (#7690), and the drops with the queue already shortened.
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
            (2, 0, 0, 0),
            (9, 0, 2, 1),
            (1, 1, 0, 0),
            (2, 0, 0, 0),
            (8, 0, (4 << 32) | 6, (2 << 32) | (7 << 16) | (1 << 8) | 2),
            (10, 0, 1, 0),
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
        (
            0..=45_u32,
            any::<[u64; 3]>(),
            any::<[bool; 5]>(),
            0..32_u32,
            0..32_u8,
        ),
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
                (queued, [t0, last_sys, last_frame], flags, clobber, differs),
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
                s.texture_differs = differs;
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
