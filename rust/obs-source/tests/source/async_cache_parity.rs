//! Tier 3: the original C `cache_video()` and `free_async_cache()`
//! (`source_async_cache.c`, the extracted file compiled renamed, with its
//! `clean_cache()` and key helpers and the oracle's original cache step,
//! ageing and conversion plan) against the Rust exports, each side on its
//! own real-layout source and frames set up the same way. Both go through
//! the oracle's stand-ins for `async_mutex`, `obs_source_frame_create()`,
//! `obs_source_frame_destroy()` and `obs_source_frame_copy()` (the Rust
//! side through the production adapters), so one log holds every lock,
//! unlock and call in order with what it got and how deep the thread held
//! `async_mutex`; with the clobber bits each destroy also rewrites the
//! cache's key or the output frame's size, format, range and trc, so a
//! field read or written out of place shows. The log, the returned frame,
//! the cache's entries, the queue, both slots, the key, every frame's
//! refs, format, size, `prev_frame` and destroy, and every other byte of
//! the source and the frames must match over a grid of keys (kept, a new
//! width, height or convert type, another format of the same convert type,
//! a YUV range change), queues of 0 to 40 frames around
//! `MAX_ASYNC_FRAMES`, cache layouts with used, unused and ageing entries,
//! held frames, slots and clobbers, for both exports, and a proptest. Ten
//! mutants, built on the same adapters and the same safe core, must not
//! match. No intentional differences or exclusions.
use core::ffi::{c_int, c_long, c_void};
use obs_source::async_cache::{self, Host};
use obs_source::conversion_plan::{video_format as vf, video_trc};
use obs_source::ffi::source_async_cache as rust;
use proptest::prelude::*;
use std::cell::Cell;

const FRAMES: usize = 64;
const MADE: usize = 48;
const EVENTS: usize = 512;
const INPUT: i32 = 100;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    refs: [i32; MADE],
    format: [i32; MADE],
    entry_frame: [i32; MADE],
    entry_count: [i32; MADE],
    queue: [i32; MADE],
    entries: u32,
    queued: u32,
    cur: i32,
    prev: i32,
    cache_width: u32,
    cache_height: u32,
    cache_format: i32,
    width: u32,
    height: u32,
    frame_format: i32,
    clobber: u32,
    cache_trc: u8,
    trc: u8,
    cache_full_range: bool,
    full_range: bool,
    entry_used: [bool; MADE],
    prev_frame: [bool; MADE],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawEvent {
    kind: u32,
    depth: i32,
    a: i64,
    b: i64,
    c: i64,
}

#[repr(C)]
struct Log {
    events: u32,
    event: [RawEvent; EVENTS],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outcome {
    entry_frame: [i32; FRAMES],
    entry_count: [i32; FRAMES],
    queue: [i32; MADE],
    refs: [i32; FRAMES],
    format: [i32; FRAMES],
    width: [u32; FRAMES],
    height: [u32; FRAMES],
    entries: u32,
    queued: u32,
    cur: i32,
    prev: i32,
    cache_width: u32,
    cache_height: u32,
    cache_format: i32,
    input_format: i32,
    input_width: u32,
    input_height: u32,
    made: i32,
    cache_trc: u8,
    cache_full_range: bool,
    entry_used: [bool; FRAMES],
    prev_frame: [bool; FRAMES],
    destroyed: [bool; FRAMES],
}

unsafe extern "C" {
    fn oracle_ac_new(spec: *const Spec, side: i32) -> *mut c_void;
    fn oracle_ac_free(side: i32);
    fn oracle_ac_watch(side: i32);
    fn oracle_ac_log(out: *mut Log);
    fn oracle_ac_result(side: i32, out: *mut Outcome);
    fn oracle_ac_same() -> bool;
    fn oracle_ac_frames() -> usize;
    fn oracle_ac_token(frame: *const c_void) -> i32;
    fn oracle_ac_input(side: i32) -> *const c_void;
    fn oracle_ac_run_cache() -> *mut c_void;
    fn oracle_ac_run_free();

    // The production adapters, for the mutants.
    fn obs_source_async_cache_lock(source: *mut c_void);
    fn obs_source_async_cache_unlock(source: *mut c_void);
    fn obs_source_async_cache_queued(source: *const c_void) -> usize;
    fn obs_source_async_cache_width(source: *const c_void) -> u32;
    fn obs_source_async_cache_height(source: *const c_void) -> u32;
    fn obs_source_async_cache_format(source: *const c_void) -> c_int;
    fn obs_source_async_cache_full_range(source: *const c_void) -> bool;
    fn obs_source_async_cache_trc(source: *const c_void) -> u8;
    fn obs_source_async_cache_set_width(source: *mut c_void, width: u32);
    fn obs_source_async_cache_set_height(source: *mut c_void, height: u32);
    fn obs_source_async_cache_set_format(source: *mut c_void, format: c_int);
    fn obs_source_async_cache_set_full_range(source: *mut c_void, full_range: bool);
    fn obs_source_async_cache_set_trc(source: *mut c_void, trc: u8);
    fn obs_source_async_cache_frame_width(frame: *const c_void) -> u32;
    fn obs_source_async_cache_frame_height(frame: *const c_void) -> u32;
    fn obs_source_async_cache_frame_format(frame: *const c_void) -> c_int;
    fn obs_source_async_cache_frame_full_range(frame: *const c_void) -> bool;
    fn obs_source_async_cache_frame_trc(frame: *const c_void) -> u8;
    fn obs_source_async_cache_frame_set_format(frame: *mut c_void, format: c_int);
    fn obs_source_async_cache_frame_clear_prev(frame: *mut c_void);
    fn obs_source_async_cache_frame_set_refs(frame: *mut c_void, refs: c_long);
    fn obs_source_async_cache_frame_add_ref(frame: *mut c_void);
    fn obs_source_async_cache_frame_drop_ref(frame: *mut c_void) -> c_long;
    fn obs_source_async_cache_len(source: *const c_void) -> usize;
    fn obs_source_async_cache_entry_frame(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_async_cache_entry_used(source: *const c_void, index: usize) -> bool;
    fn obs_source_async_cache_entry_set_used(source: *mut c_void, index: usize, used: bool);
    fn obs_source_async_cache_entry_unused_count(source: *const c_void, index: usize) -> c_long;
    fn obs_source_async_cache_entry_set_unused_count(
        source: *mut c_void,
        index: usize,
        count: c_long,
    );
    fn obs_source_async_cache_erase(source: *mut c_void, index: usize);
    fn obs_source_async_cache_push(source: *mut c_void, frame: *mut c_void);
    fn obs_source_async_cache_clear(source: *mut c_void);
    fn obs_source_async_cache_clear_queue(source: *mut c_void);
    fn obs_source_async_cache_clear_cur(source: *mut c_void);
    fn obs_source_async_cache_clear_prev(source: *mut c_void);
    fn obs_source_async_cache_create(format: c_int, width: u32, height: u32) -> *mut c_void;
    fn obs_source_async_cache_destroy(frame: *mut c_void);
    fn obs_source_async_cache_copy(dst: *mut c_void, src: *const c_void);
}

/// The exports' core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// A reused frame keeps `prev_frame`.
    KeepPrevFrame,
    /// A reused frame keeps its old format.
    KeepOldFormat,
    /// A created frame is not given `refs = 1`.
    NoRefsOne,
    /// `free_async_cache()` never destroys a frame.
    NeverDestroyOnFree,
    /// The ageing's counts are not stored.
    CountNotStored,
    /// An aged-out entry is erased at index 0.
    EraseFirst,
    /// The copy runs under `async_mutex`.
    CopyUnderLock,
    /// The cache's key ignores its trc.
    KeyIgnoresTrc,
    /// The frame's width is read once and reused after the free.
    WidthReadOnce,
    /// `cur_async_frame` is not cleared.
    KeepCur,
}

const MUTANTS: [Mutant; 10] = [
    Mutant::KeepPrevFrame,
    Mutant::KeepOldFormat,
    Mutant::NoRefsOne,
    Mutant::NeverDestroyOnFree,
    Mutant::CountNotStored,
    Mutant::EraseFirst,
    Mutant::CopyUnderLock,
    Mutant::KeyIgnoresTrc,
    Mutant::WidthReadOnce,
    Mutant::KeepCur,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Cache,
    Free,
}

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

struct MutantHost {
    mutant: Mutant,
    width: Cell<Option<u32>>,
    unlock_after_copy: Cell<Option<Src>>,
}

impl MutantHost {
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
}

// SAFETY (every call): the oracle's live source and its frames, called as
// the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    type Frame = Frm;
    fn lock(&self, s: Src) {
        unsafe { obs_source_async_cache_lock(s.0) }
    }
    fn unlock(&self, s: Src) {
        if self.is(Mutant::CopyUnderLock) {
            self.unlock_after_copy.set(Some(s));
        } else {
            unsafe { obs_source_async_cache_unlock(s.0) }
        }
    }
    fn queued(&self, s: Src) -> usize {
        unsafe { obs_source_async_cache_queued(s.0) }
    }
    fn cache_width(&self, s: Src) -> u32 {
        unsafe { obs_source_async_cache_width(s.0) }
    }
    fn cache_height(&self, s: Src) -> u32 {
        unsafe { obs_source_async_cache_height(s.0) }
    }
    fn cache_format(&self, s: Src) -> i32 {
        unsafe { obs_source_async_cache_format(s.0) }
    }
    fn cache_full_range(&self, s: Src) -> bool {
        unsafe { obs_source_async_cache_full_range(s.0) }
    }
    fn cache_trc(&self, s: Src) -> u8 {
        if self.is(Mutant::KeyIgnoresTrc) {
            return 0;
        }
        unsafe { obs_source_async_cache_trc(s.0) }
    }
    fn set_cache_width(&self, s: Src, width: u32) {
        unsafe { obs_source_async_cache_set_width(s.0, width) }
    }
    fn set_cache_height(&self, s: Src, height: u32) {
        unsafe { obs_source_async_cache_set_height(s.0, height) }
    }
    fn set_cache_format(&self, s: Src, format: i32) {
        unsafe { obs_source_async_cache_set_format(s.0, format) }
    }
    fn set_cache_full_range(&self, s: Src, full_range: bool) {
        unsafe { obs_source_async_cache_set_full_range(s.0, full_range) }
    }
    fn set_cache_trc(&self, s: Src, trc: u8) {
        unsafe { obs_source_async_cache_set_trc(s.0, trc) }
    }
    fn width(&self, f: Frm) -> u32 {
        if self.is(Mutant::WidthReadOnce)
            && let Some(width) = self.width.get()
        {
            return width;
        }
        let width = unsafe { obs_source_async_cache_frame_width(f.0) };
        self.width.set(Some(width));
        width
    }
    fn height(&self, f: Frm) -> u32 {
        unsafe { obs_source_async_cache_frame_height(f.0) }
    }
    fn format(&self, f: Frm) -> i32 {
        unsafe { obs_source_async_cache_frame_format(f.0) }
    }
    fn full_range(&self, f: Frm) -> bool {
        unsafe { obs_source_async_cache_frame_full_range(f.0) }
    }
    fn trc(&self, f: Frm) -> u8 {
        unsafe { obs_source_async_cache_frame_trc(f.0) }
    }
    fn set_format(&self, f: Frm, format: i32) {
        if !self.is(Mutant::KeepOldFormat) {
            unsafe { obs_source_async_cache_frame_set_format(f.0, format) }
        }
    }
    fn clear_prev_frame(&self, f: Frm) {
        if !self.is(Mutant::KeepPrevFrame) {
            unsafe { obs_source_async_cache_frame_clear_prev(f.0) }
        }
    }
    fn set_refs(&self, f: Frm, refs: c_long) {
        if !self.is(Mutant::NoRefsOne) {
            unsafe { obs_source_async_cache_frame_set_refs(f.0, refs) }
        }
    }
    fn add_ref(&self, f: Frm) {
        unsafe { obs_source_async_cache_frame_add_ref(f.0) }
    }
    fn drop_ref(&self, f: Frm) -> c_long {
        let left = unsafe { obs_source_async_cache_frame_drop_ref(f.0) };
        if self.is(Mutant::NeverDestroyOnFree) {
            left.wrapping_add(1)
        } else {
            left
        }
    }
    fn cache_len(&self, s: Src) -> usize {
        unsafe { obs_source_async_cache_len(s.0) }
    }
    fn entry_frame(&self, s: Src, index: usize) -> Frm {
        Frm(unsafe { obs_source_async_cache_entry_frame(s.0, index) })
    }
    fn entry_used(&self, s: Src, index: usize) -> bool {
        unsafe { obs_source_async_cache_entry_used(s.0, index) }
    }
    fn set_entry_used(&self, s: Src, index: usize, used: bool) {
        unsafe { obs_source_async_cache_entry_set_used(s.0, index, used) }
    }
    fn entry_unused_count(&self, s: Src, index: usize) -> c_long {
        unsafe { obs_source_async_cache_entry_unused_count(s.0, index) }
    }
    fn set_entry_unused_count(&self, s: Src, index: usize, count: c_long) {
        if !(self.is(Mutant::CountNotStored) && count != 0) {
            unsafe { obs_source_async_cache_entry_set_unused_count(s.0, index, count) }
        }
    }
    fn erase_entry(&self, s: Src, index: usize) {
        let index = if self.is(Mutant::EraseFirst) {
            0
        } else {
            index
        };
        unsafe { obs_source_async_cache_erase(s.0, index) }
    }
    fn push_entry(&self, s: Src, f: Frm) {
        unsafe { obs_source_async_cache_push(s.0, f.0) }
    }
    fn clear_cache(&self, s: Src) {
        unsafe { obs_source_async_cache_clear(s.0) }
    }
    fn clear_queue(&self, s: Src) {
        unsafe { obs_source_async_cache_clear_queue(s.0) }
    }
    fn clear_cur_async_frame(&self, s: Src) {
        if !self.is(Mutant::KeepCur) {
            unsafe { obs_source_async_cache_clear_cur(s.0) }
        }
    }
    fn clear_prev_async_frame(&self, s: Src) {
        unsafe { obs_source_async_cache_clear_prev(s.0) }
    }
    fn create(&self, format: i32, width: u32, height: u32) -> Frm {
        Frm(unsafe { obs_source_async_cache_create(format, width, height) })
    }
    fn destroy(&self, f: Frm) {
        unsafe { obs_source_async_cache_destroy(f.0) }
    }
    fn copy(&self, dst: Frm, src: Frm) {
        unsafe { obs_source_async_cache_copy(dst.0, src.0) }
        if let Some(s) = self.unlock_after_copy.take() {
            unsafe { obs_source_async_cache_unlock(s.0) }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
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
            c: 0,
        }; EVENTS],
    });
    unsafe { oracle_ac_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

fn outcome(side: i32, made: i32) -> Outcome {
    let mut out = Outcome {
        entry_frame: [0; FRAMES],
        entry_count: [0; FRAMES],
        queue: [0; MADE],
        refs: [0; FRAMES],
        format: [0; FRAMES],
        width: [0; FRAMES],
        height: [0; FRAMES],
        entries: 0,
        queued: 0,
        cur: 0,
        prev: 0,
        cache_width: 0,
        cache_height: 0,
        cache_format: 0,
        input_format: 0,
        input_width: 0,
        input_height: 0,
        made: 0,
        cache_trc: 0,
        cache_full_range: false,
        entry_used: [false; FRAMES],
        prev_frame: [false; FRAMES],
        destroyed: [false; FRAMES],
    };
    unsafe { oracle_ac_result(side, &mut out) };
    out.made = made;
    out
}

/// One call of `run` by `side` on its own source (side 0 for the C, 1 for
/// the others), the source left for `oracle_ac_same()`.
fn call(spec: &Spec, run: Run, side: Side) -> Call {
    let k = i32::from(!matches!(side, Side::C));
    let source = unsafe { oracle_ac_new(spec, k) };
    let input = unsafe { oracle_ac_input(k) };
    unsafe { oracle_ac_watch(k) };
    let made: *mut c_void = match (side, run) {
        (Side::C, Run::Cache) => unsafe { oracle_ac_run_cache() },
        (Side::C, Run::Free) => {
            unsafe { oracle_ac_run_free() };
            core::ptr::null_mut()
        }
        (Side::Rust, Run::Cache) => unsafe { rust::cache_video(source, input) },
        (Side::Rust, Run::Free) => {
            unsafe { rust::free_async_cache(source) };
            core::ptr::null_mut()
        }
        (Side::Mutant(mutant), run) => {
            let host = MutantHost {
                mutant,
                width: Cell::new(None),
                unlock_after_copy: Cell::new(None),
            };
            match run {
                Run::Cache => async_cache::cache_video(&host, Src(source), Frm(input.cast_mut()))
                    .map_or(core::ptr::null_mut(), |f| f.0),
                Run::Free => {
                    async_cache::free_async_cache(&host, Src(source));
                    core::ptr::null_mut()
                }
            }
        }
    };
    let made = unsafe { oracle_ac_token(made) };
    Call {
        outcome: outcome(k, made),
        log: take_log(),
    }
}

/// The C and `side` over `spec`: both results, and whether the two sources
/// and frames are byte for byte the same.
fn compare(spec: &Spec, run: Run, side: Side) -> (Call, Call, bool) {
    let c = call(spec, run, Side::C);
    let other = call(spec, run, side);
    let same = unsafe { oracle_ac_same() };
    unsafe {
        oracle_ac_free(0);
        oracle_ac_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, run: Run, side: Side) -> bool {
    let (c, other, same) = compare(spec, run, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// The cache's key against the frame's: (cache format, range, trc, frame
/// format, range, trc, frame width, frame height); the cache is 4x2.
type KeyCase = (i32, bool, u8, i32, bool, u8, u32, u32);

const KEYS: [KeyCase; 8] = [
    // kept
    (
        vf::BGRA,
        true,
        video_trc::SRGB,
        vf::BGRA,
        true,
        video_trc::SRGB,
        4,
        2,
    ),
    // a new width, a new height
    (
        vf::BGRA,
        true,
        video_trc::SRGB,
        vf::BGRA,
        true,
        video_trc::SRGB,
        8,
        2,
    ),
    (
        vf::BGRA,
        true,
        video_trc::SRGB,
        vf::BGRA,
        true,
        video_trc::SRGB,
        4,
        1,
    ),
    // a new convert type through the trc, and through the format
    (
        vf::I420,
        true,
        video_trc::SRGB,
        vf::I420,
        true,
        video_trc::PQ,
        4,
        2,
    ),
    (
        vf::I420,
        false,
        video_trc::SRGB,
        vf::NV12,
        false,
        video_trc::SRGB,
        4,
        2,
    ),
    // another format of the same convert type, a YUV range change
    (
        vf::BGRA,
        true,
        video_trc::SRGB,
        vf::BGRX,
        true,
        video_trc::PQ,
        4,
        2,
    ),
    (
        vf::I420,
        true,
        video_trc::SRGB,
        vf::I420,
        false,
        video_trc::HLG,
        4,
        2,
    ),
    // kept on a PQ key, which the cache's trc decides
    (
        vf::I420,
        true,
        video_trc::PQ,
        vf::I420,
        true,
        video_trc::PQ,
        4,
        2,
    ),
];

/// Cache layouts: (used, unused_count) per entry, entry i holding frame i.
const LAYOUTS: [&[(bool, i32)]; 8] = [
    &[],
    &[(true, 0)],
    &[(false, 0)],
    &[(true, 0), (false, 0), (false, 4)],
    &[(false, 4), (false, 3), (true, 2), (false, 1)],
    &[(false, 4), (false, 4), (false, 4), (false, 4), (false, 4)],
    &[(true, 4), (true, 0)],
    &[
        (true, 0),
        (true, 0),
        (false, 4),
        (true, 1),
        (false, 5),
        (false, 2),
        (true, 0),
        (false, 4),
        (false, 0),
        (false, 6),
    ],
];

fn spec(key: usize, queued: u32, layout: usize) -> Spec {
    let (cache_format, cache_full_range, cache_trc, frame_format, full_range, trc, width, height) =
        KEYS[key];
    let mut s = Spec {
        refs: [1; MADE],
        format: [cache_format; MADE],
        entry_frame: [0; MADE],
        entry_count: [0; MADE],
        queue: [0; MADE],
        entries: 0,
        queued,
        cur: -1,
        prev: -1,
        cache_width: 4,
        cache_height: 2,
        cache_format,
        width,
        height,
        frame_format,
        clobber: 0,
        cache_trc,
        trc,
        cache_full_range,
        full_range,
        entry_used: [false; MADE],
        prev_frame: [false; MADE],
    };
    for (i, &(used, count)) in LAYOUTS[layout].iter().enumerate() {
        s.entry_frame[i] = i32::try_from(i).unwrap();
        s.entry_used[i] = used;
        s.entry_count[i] = count;
        s.prev_frame[i] = i % 2 == 1;
    }
    s.entries = u32::try_from(LAYOUTS[layout].len()).unwrap();
    for (i, q) in s.queue.iter_mut().enumerate() {
        *q = 40 + i32::try_from(i % 8).unwrap();
    }
    s
}

const CLOBBERS: [u32; 4] = [0, 1, 2, 3];

/// Visits every case of the grid with its index; `visit` returns false to
/// stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec, Run) -> bool) {
    let mut index = 0_u64;
    for key in 0..KEYS.len() {
        for queued in [0, 1, 29, 30, 31, 40] {
            for layout in 0..LAYOUTS.len() {
                let base = spec(key, queued, layout);
                for held in [false, true] {
                    for slots in [false, true] {
                        for clobber in CLOBBERS {
                            for run in [Run::Cache, Run::Free] {
                                let mut s = base;
                                if held {
                                    // the render holds frame 0 (when cached)
                                    // and a queued frame
                                    s.refs[0] = 2;
                                    s.refs[40] = 2;
                                }
                                if slots {
                                    s.cur = 0;
                                    s.prev = 41;
                                }
                                s.clobber = clobber;
                                if !visit(index, &s, run) {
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

/// Whether the parity level runs case `index`: the cases without a clobber
/// always, the rest sampled.
fn sampled(index: u64, s: &Spec) -> bool {
    s.clobber == 0 || obs_c_oracle::parity::keep(index)
}

#[test]
fn the_oracle_has_the_frames_the_test_mirrors() {
    assert_eq!(unsafe { oracle_ac_frames() }, FRAMES * 1000 + MADE);
}

#[test]
fn matches_c_over_the_grid() {
    let mut ran = 0_u32;
    for_each_case(|index, s, run| {
        if sampled(index, s) {
            let (c, r, same) = compare(s, run, Side::Rust);
            assert_eq!(c, r, "{run:?} {s:?}");
            assert!(same, "bytes differ: {run:?} {s:?}");
            ran += 1;
        }
        true
    });
    assert!(ran > 0);
}

/// The logs see the frame made under the lock and copied after it, and
/// the aged-out frames destroyed from the last.
#[test]
fn the_logs_see_the_lock_and_the_calls() {
    let s = spec(0, 1, 6);
    let (c, r, same) = compare(&s, Run::Cache, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    let kinds: Vec<(u32, i32, i64, i64, i64)> = c
        .log
        .iter()
        .map(|e| (e.kind, e.depth, e.a, e.b, e.c))
        .collect();
    assert_eq!(
        kinds,
        [
            (1, 1, 0, 0, 0),
            (4, 1, i64::from(vf::BGRA), 4, 2),
            (2, 0, 0, 0, 0),
            (6, 0, 48, i64::from(INPUT), 0),
        ]
    );
    assert_eq!(c.outcome.made, 48);
    assert_eq!(c.outcome.refs[48], 2);
    assert_eq!(c.outcome.entries, 3);

    let s = spec(0, 1, 5);
    let (c, r, same) = compare(&s, Run::Cache, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    let destroyed: Vec<i64> = c.log.iter().filter(|e| e.kind == 5).map(|e| e.a).collect();
    assert_eq!(destroyed, [4, 3, 2, 1]);
    assert_eq!(c.outcome.made, 0);
    assert_eq!(c.outcome.entries, 1);
}

#[test]
fn rejects_the_mutants() {
    for mutant in MUTANTS {
        let mut caught = false;
        for_each_case(|_, s, run| {
            caught = !matches(s, run, Side::Mutant(mutant));
            !caught
        });
        assert!(caught, "{mutant:?} survives");
    }
}

const FORMATS: [i32; 10] = [
    vf::NONE,
    vf::I420,
    vf::NV12,
    vf::BGRA,
    vf::BGRX,
    vf::RGBA,
    vf::Y800,
    vf::I010,
    vf::P010,
    vf::V210,
];

fn any_token() -> impl Strategy<Value = i32> {
    prop_oneof![Just(-1), 0..i32::try_from(MADE).unwrap()]
}

fn any_spec() -> impl Strategy<Value = (Spec, Run)> {
    (
        (
            0..FORMATS.len(),
            0..FORMATS.len(),
            0..4_u8,
            0..4_u8,
            any::<[bool; 3]>(),
            1..3_u32,
            1..3_u32,
        ),
        (0..=40_u32, any_token(), any_token(), 0..4_u32),
        prop::collection::vec((any::<bool>(), 0..=6_i32, 0..3_i32, any::<bool>()), 0..12),
    )
        .prop_map(
            |(
                (cache_format, frame_format, cache_trc, trc, flags, width, height),
                (queued, cur, prev, clobber),
                entries,
            )| {
                let mut s = spec(0, queued, 0);
                s.cache_format = FORMATS[cache_format];
                s.frame_format = FORMATS[frame_format];
                s.cache_trc = cache_trc;
                s.trc = trc;
                s.cache_full_range = flags[0];
                s.full_range = flags[1];
                s.cache_width = 2;
                s.cache_height = 2;
                s.width = width;
                s.height = height;
                s.cur = cur;
                s.prev = prev;
                s.clobber = clobber;
                s.entries = u32::try_from(entries.len()).unwrap();
                for (i, &(used, count, refs, prev_frame)) in entries.iter().enumerate() {
                    s.entry_frame[i] = i32::try_from(i).unwrap();
                    s.entry_used[i] = used;
                    s.entry_count[i] = count;
                    s.refs[i] = refs;
                    s.prev_frame[i] = prev_frame;
                }
                let run = if flags[2] { Run::Free } else { Run::Cache };
                (s, run)
            },
        )
}

#[test]
fn matches_c_on_random_calls() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(&any_spec(), |(s, run)| {
            let (c, r, same) = compare(&s, run, Side::Rust);
            prop_assert_eq!(c, r);
            prop_assert!(same);
            Ok(())
        })
        .unwrap();
}
