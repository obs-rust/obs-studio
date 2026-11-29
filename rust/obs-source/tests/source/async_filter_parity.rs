//! Tier 3: the original C `filter_async_video()` and `filter_async_audio()`
//! (`source_async_filter.c`, the extracted file compiled renamed) against
//! the Rust exports, each call on its own real-layout source with the same
//! filters. Both lock `filter_mutex` through the oracle's recording
//! `pthread_mutex_lock()`/`_unlock()` (the Rust side through the production
//! adapters), and the filters' callbacks are the oracle's recording
//! stand-ins, so one log holds every lock, unlock and call in order: which
//! filter, what it got, and how deep the thread held `filter_mutex` then.
//! The log and the result must match over every chain of up to three
//! filters from ten kinds (enabled or not, with or without data, with
//! either callback, returning what it got, NULL or another frame or
//! packet), with a frame or NULL, and a proptest of up to eight filters.
//! The audio walk runs as its callers run it, with `filter_mutex` held.
//! Six mutants, built on the same adapters and the same safe core, must
//! not match. No intentional differences or exclusions.
use core::ffi::c_void;
use obs_source::async_filter::{self, Host};
use obs_source::ffi::source_async_filter as rust;
use proptest::prelude::*;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Spec {
    /// -1 what it got, -2 NULL, `k` the stand-in `k`.
    ret: i32,
    enabled: bool,
    data: bool,
    video: bool,
    audio: bool,
}

const EVENTS: usize = 128;
const TOKENS: i32 = 8;

#[repr(C)]
struct Log {
    events: u32,
    kind: [u32; EVENTS],
    filter: [i32; EVENTS],
    token: [i32; EVENTS],
    depth: [i32; EVENTS],
}

unsafe extern "C" {
    fn oracle_af_source_new(specs: *const Spec, num: usize) -> *mut c_void;
    fn oracle_af_source_free(source: *mut c_void);
    fn oracle_af_watch(source: *mut c_void);
    fn oracle_af_log(out: *mut Log);
    fn oracle_af_frame(token: i32) -> *mut c_void;
    fn oracle_af_audio(token: i32) -> *mut c_void;
    fn oracle_af_frame_token(frame: *const c_void) -> i32;
    fn oracle_af_audio_token(audio: *const c_void) -> i32;
    fn oracle_af_video(source: *mut c_void, frame: *mut c_void) -> *mut c_void;
    fn oracle_af_audio_walk(source: *mut c_void, audio: *mut c_void) -> *mut c_void;

    // The production adapters, for the callers' hold and the mutants.
    fn obs_source_async_filter_lock(source: *mut c_void);
    fn obs_source_async_filter_unlock(source: *mut c_void);
    fn obs_source_async_filter_count(source: *const c_void) -> usize;
    fn obs_source_async_filter_get(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_async_filter_enabled(filter: *const c_void) -> bool;
    fn obs_source_async_filter_has_data(filter: *const c_void) -> bool;
    fn obs_source_async_filter_has_video(filter: *const c_void) -> bool;
    fn obs_source_async_filter_has_audio(filter: *const c_void) -> bool;
    fn obs_source_async_filter_video(filter: *mut c_void, frame: *mut c_void) -> *mut c_void;
    fn obs_source_async_filter_audio(filter: *mut c_void, audio: *mut c_void) -> *mut c_void;
}

/// The exports' core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// The video walk takes no lock.
    NoLock,
    /// A disabled filter is not skipped.
    AlwaysEnabled,
    /// A filter without data is not skipped.
    AlwaysData,
    /// The walk goes from the first in the array to the last.
    Forward,
    /// A NULL does not stop the walk: the next filter gets what the one
    /// before got.
    NeverStops,
    /// The audio walk checks the video callback.
    VideoForAudio,
}

const MUTANTS: [Mutant; 6] = [
    Mutant::NoLock,
    Mutant::AlwaysEnabled,
    Mutant::AlwaysData,
    Mutant::Forward,
    Mutant::NeverStops,
    Mutant::VideoForAudio,
];

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

#[derive(Clone, Copy)]
struct Src(*mut c_void);

#[derive(Clone, Copy)]
struct Filt(*mut c_void);

#[derive(Clone, Copy)]
struct Data(*mut c_void);

fn data(ptr: *mut c_void) -> Option<Data> {
    (!ptr.is_null()).then_some(Data(ptr))
}

fn ptr(data: Option<Data>) -> *mut c_void {
    data.map_or(core::ptr::null_mut(), |d| d.0)
}

struct MutantHost(Mutant);

// SAFETY (every call): the oracle's live source and its filters, called as
// the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    type Filter = Filt;
    type Frame = Data;
    type Audio = Data;
    fn lock_filters(&self, s: Src) {
        if self.0 != Mutant::NoLock {
            unsafe { obs_source_async_filter_lock(s.0) }
        }
    }
    fn unlock_filters(&self, s: Src) {
        if self.0 != Mutant::NoLock {
            unsafe { obs_source_async_filter_unlock(s.0) }
        }
    }
    fn filter_count(&self, s: Src) -> usize {
        unsafe { obs_source_async_filter_count(s.0) }
    }
    fn filter(&self, s: Src, index: usize) -> Filt {
        let index = if self.0 == Mutant::Forward {
            let count = unsafe { obs_source_async_filter_count(s.0) };
            count - 1 - index
        } else {
            index
        };
        Filt(unsafe { obs_source_async_filter_get(s.0, index) })
    }
    fn enabled(&self, f: Filt) -> bool {
        self.0 == Mutant::AlwaysEnabled || unsafe { obs_source_async_filter_enabled(f.0) }
    }
    fn has_data(&self, f: Filt) -> bool {
        self.0 == Mutant::AlwaysData || unsafe { obs_source_async_filter_has_data(f.0) }
    }
    fn has_filter_video(&self, f: Filt) -> bool {
        unsafe { obs_source_async_filter_has_video(f.0) }
    }
    fn has_filter_audio(&self, f: Filt) -> bool {
        if self.0 == Mutant::VideoForAudio {
            unsafe { obs_source_async_filter_has_video(f.0) }
        } else {
            unsafe { obs_source_async_filter_has_audio(f.0) }
        }
    }
    fn filter_video(&self, f: Filt, frame: Option<Data>) -> Option<Data> {
        let out = data(unsafe { obs_source_async_filter_video(f.0, ptr(frame)) });
        if self.0 == Mutant::NeverStops {
            out.or(frame)
        } else {
            out
        }
    }
    fn filter_audio(&self, f: Filt, audio: Option<Data>) -> Option<Data> {
        let out = data(unsafe { obs_source_async_filter_audio(f.0, ptr(audio)) });
        if self.0 == Mutant::NeverStops {
            out.or(audio)
        } else {
            out
        }
    }
}

/// One event of the log: kind, filter, token, depth.
type Event = (u32, i32, i32, i32);

/// The result's token and the log.
type Outcome = (i32, Vec<Event>);

fn take_log() -> Vec<Event> {
    let mut log = Log {
        events: 0,
        kind: [0; EVENTS],
        filter: [0; EVENTS],
        token: [0; EVENTS],
        depth: [0; EVENTS],
    };
    // SAFETY: a writable log.
    unsafe { oracle_af_log(&mut log) };
    let n = usize::try_from(log.events).unwrap();
    (0..n)
        .map(|i| (log.kind[i], log.filter[i], log.token[i], log.depth[i]))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Walk {
    Video,
    Audio,
}

/// `walk` over a new source with `specs` (in array order) and the stand-in
/// `input` (-1 NULL), on `side`.
fn run(specs: &[Spec], input: i32, walk: Walk, side: Side) -> Outcome {
    // SAFETY: the oracle's source, used on this thread and freed once.
    unsafe {
        let source = oracle_af_source_new(specs.as_ptr(), specs.len());
        oracle_af_watch(source);
        let token = match walk {
            Walk::Video => {
                let frame = oracle_af_frame(input);
                let out = match side {
                    Side::C => oracle_af_video(source, frame),
                    Side::Rust => rust::filter_async_video(source, frame),
                    Side::Mutant(m) => ptr(async_filter::filter_async_video(
                        &MutantHost(m),
                        Src(source),
                        data(frame),
                    )),
                };
                oracle_af_frame_token(out)
            }
            Walk::Audio => {
                let audio = oracle_af_audio(input);
                // As obs_source_output_audio() calls it: with filter_mutex.
                obs_source_async_filter_lock(source);
                let out = match side {
                    Side::C => oracle_af_audio_walk(source, audio),
                    Side::Rust => rust::filter_async_audio(source, audio),
                    Side::Mutant(m) => ptr(async_filter::filter_async_audio(
                        &MutantHost(m),
                        Src(source),
                        data(audio),
                    )),
                };
                obs_source_async_filter_unlock(source);
                oracle_af_audio_token(out)
            }
        };
        let log = take_log();
        oracle_af_source_free(source);
        (token, log)
    }
}

const fn spec(ret: i32, enabled: bool, data: bool, video: bool, audio: bool) -> Spec {
    Spec {
        ret,
        enabled,
        data,
        video,
        audio,
    }
}

/// Ten kinds of filter.
const KINDS: [Spec; 10] = [
    spec(-1, true, true, true, true),
    spec(-2, true, true, true, true),
    spec(1, true, true, true, true),
    spec(2, true, true, true, true),
    spec(-1, false, true, true, true),
    spec(-2, false, true, true, true),
    spec(-2, true, false, true, true),
    spec(-2, true, true, false, true),
    spec(-2, true, true, true, false),
    spec(-2, true, true, false, false),
];

/// Every chain of up to three filters from [`KINDS`].
fn chains() -> Vec<Vec<Spec>> {
    let mut out = vec![Vec::new()];
    let mut last = vec![Vec::new()];
    for _ in 0..3 {
        let mut next = Vec::new();
        for chain in &last {
            for kind in KINDS {
                let mut c: Vec<Spec> = chain.clone();
                c.push(kind);
                next.push(c);
            }
        }
        out.extend(next.iter().cloned());
        last = next;
    }
    out
}

fn grid() -> Vec<(Vec<Spec>, i32, Walk)> {
    let mut cases = Vec::new();
    let mut i = 0_u64;
    for chain in chains() {
        for input in [0, -1] {
            for walk in [Walk::Video, Walk::Audio] {
                if obs_c_oracle::parity::keep(i) {
                    cases.push((chain.clone(), input, walk));
                }
                i += 1;
            }
        }
    }
    cases
}

#[test]
fn matches_c_over_every_chain_of_up_to_three_filters() {
    for (specs, input, walk) in grid() {
        let c = run(&specs, input, walk, Side::C);
        let r = run(&specs, input, walk, Side::Rust);
        assert_eq!(c, r, "{walk:?} {input} {specs:?}");
    }
}

#[test]
fn the_logs_see_the_lock_and_the_callbacks() {
    // Two filters that pass the frame on: the video walk locks, calls both
    // (the last in the array first) with the lock held once, and unlocks.
    let both = [KINDS[0], KINDS[0]];
    let (token, log) = run(&both, 0, Walk::Video, Side::C);
    assert_eq!(token, 0);
    assert_eq!(
        log,
        [(1, -1, -1, 1), (4, 1, 0, 1), (4, 0, 0, 1), (2, -1, -1, 0)]
    );
    // The audio walk adds no lock to the caller's.
    let (token, log) = run(&both, 0, Walk::Audio, Side::C);
    assert_eq!(token, 0);
    assert_eq!(
        log,
        [(1, -1, -1, 1), (5, 1, 0, 1), (5, 0, 0, 1), (2, -1, -1, 0)]
    );
}

#[test]
fn rejects_the_mutants() {
    let cases = grid();
    for mutant in MUTANTS {
        let caught = cases.iter().any(|(specs, input, walk)| {
            run(specs, *input, *walk, Side::C) != run(specs, *input, *walk, Side::Mutant(mutant))
        });
        assert!(caught, "{mutant:?} survives");
    }
}

fn any_spec() -> impl Strategy<Value = Spec> {
    (-2..TOKENS, any::<[bool; 4]>()).prop_map(|(ret, [enabled, data, video, audio])| Spec {
        ret,
        enabled,
        data,
        video,
        audio,
    })
}

#[test]
fn matches_c_on_random_chains() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    let strategy = (
        prop::collection::vec(any_spec(), 0..=8),
        -1..TOKENS,
        prop_oneof![Just(Walk::Video), Just(Walk::Audio)],
    );
    runner
        .run(&strategy, |(specs, input, walk)| {
            let c = run(&specs, input, walk, Side::C);
            let r = run(&specs, input, walk, Side::Rust);
            prop_assert_eq!(c, r);
            Ok(())
        })
        .unwrap();
}
