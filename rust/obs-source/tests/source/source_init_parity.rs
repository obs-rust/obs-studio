//! Tier 3: the original C `obs_source_init()` (with
//! `allocate_audio_output_buffer()` and `allocate_audio_mix_buffer()`,
//! through its wrapper) against the Rust export, on noise-filled
//! real-header sources, with the mutex init value, the plain and recursive
//! inits, `bzalloc()`, `obs_transition_init()`,
//! `obs_context_init_control()` and `obs_data_create()` recorded by the
//! oracle's stand-ins: the log of every call, the result, and every byte
//! of the source, with each buffer pointer compared as its allocation and
//! offset.
use core::ffi::{CStr, c_char, c_int, c_long, c_void};
use core::ptr::NonNull;
use obs_core::ffi::source_audio_buffers::AudioBuffers;
use obs_source::ffi::source_init::obs_source_create_internal_init;
use obs_source::source_init::{Mutex, OBS_SOURCE_AUDIO, OBS_SOURCE_COMPOSITE, SourceInit, init};
use proptest::prelude::*;
use std::cell::Cell;

type InitFn = unsafe extern "C" fn(*mut c_void) -> bool;

unsafe extern "C" {
    fn oracle_sin_source_size() -> usize;
    fn oracle_sin_run(
        init_fn: Option<InitFn>,
        noise: u8,
        output_flags: u32,
        audio_mix: bool,
        source_type: c_int,
        fail_mutex: c_int,
        fail_transition: bool,
        clobber_at: c_long,
        clobber_flags: u32,
        clobber_mix: bool,
        clobber_type: c_int,
        log: *mut c_char,
        log_size: usize,
        bytes: *mut u8,
        bytes_size: usize,
        result: *mut c_int,
    ) -> bool;
    fn obs_source_init_set_user_volume(source: *mut c_void, volume: f32);
    fn obs_source_init_set_volume(source: *mut c_void, volume: f32);
    fn obs_source_init_set_balance(source: *mut c_void, balance: f32);
    fn obs_source_init_set_audio_active(source: *mut c_void, active: bool);
    fn obs_source_init_mutex_init_value(source: *mut c_void, mutex: c_int);
    fn obs_source_init_mutex_init(source: *mut c_void, mutex: c_int) -> bool;
    fn obs_source_init_mutex_init_recursive(source: *mut c_void, mutex: c_int) -> bool;
    fn obs_source_init_output_flags(source: *const c_void) -> u32;
    fn obs_source_init_has_audio_mix(source: *const c_void) -> bool;
    fn obs_source_init_type(source: *const c_void) -> c_int;
    fn obs_source_init_bzalloc(size: usize) -> *mut f32;
    fn obs_source_init_set_output_buf(source: *mut c_void, mix: usize, ch: usize, buf: *mut f32);
    fn obs_source_init_set_mix_buf(source: *mut c_void, ch: usize, buf: *mut f32);
    fn obs_source_init_transition_init(source: *mut c_void) -> bool;
    fn obs_source_init_control(source: *mut c_void);
    fn obs_source_init_set_deinterlace_top_first(source: *mut c_void, top_first: bool);
    fn obs_source_init_set_audio_mixers(source: *mut c_void, mixers: u32);
    fn obs_source_init_create_private_settings(source: *mut c_void);
}

/// `OBS_SOURCE_VIDEO`.
const VIDEO: u32 = 1;
const TRANSITION: c_int = 2;

#[derive(Clone, Copy, Debug)]
struct Case {
    noise: u8,
    flags: u32,
    audio_mix: bool,
    source_type: c_int,
    /// The mutex init (from 0) that fails, or -1.
    fail_mutex: c_int,
    fail_transition: bool,
    /// The stand-in call (from 0) after which the info changes, or -1.
    clobber_at: c_long,
    clobber_flags: u32,
    clobber_mix: bool,
    clobber_type: c_int,
}

fn case(flags: u32, audio_mix: bool, source_type: c_int) -> Case {
    Case {
        noise: 0xa5,
        flags,
        audio_mix,
        source_type,
        fail_mutex: -1,
        fail_transition: false,
        clobber_at: -1,
        clobber_flags: 0,
        clobber_mix: false,
        clobber_type: 0,
    }
}

/// What one call left: the log, the result and the source's normalized
/// bytes.
type Outcome = (String, c_int, Vec<u8>);

/// One call; `None` runs the original C.
fn run(case: &Case, init_fn: Option<InitFn>) -> Outcome {
    // SAFETY: a plain size query.
    let size = unsafe { oracle_sin_source_size() };
    let mut bytes = vec![0u8; size];
    let mut log = vec![0 as c_char; 4096];
    let mut result = -1;
    // SAFETY: the oracle builds and frees its own fixture and writes within
    // the sizes given.
    let ok = unsafe {
        oracle_sin_run(
            init_fn,
            case.noise,
            case.flags,
            case.audio_mix,
            case.source_type,
            case.fail_mutex,
            case.fail_transition,
            case.clobber_at,
            case.clobber_flags,
            case.clobber_mix,
            case.clobber_type,
            log.as_mut_ptr(),
            log.len(),
            bytes.as_mut_ptr(),
            bytes.len(),
            &mut result,
        )
    };
    assert!(ok, "the oracle's buffers fit {case:?}");
    // SAFETY: the oracle wrote a NUL-terminated log.
    let log = unsafe { CStr::from_ptr(log.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    (log, result, bytes)
}

fn check(case: &Case) -> Outcome {
    let c = run(case, None);
    let rust = run(case, Some(obs_source_create_internal_init));
    assert_eq!(c.0, rust.0, "log {case:?}");
    assert_eq!(c.1, rust.1, "result {case:?}");
    assert!(c.2 == rust.2, "bytes {case:?}");
    c
}

const VALUES: &str = "V(filter);V(async);V(audio);V(audio_buf);V(audio_cb);V(caption_cb);V(media_actions);V(settings);";
const INITS: &str = "R(filter);I(audio_buf);I(audio_actions);I(audio_cb);I(audio);R(async);I(caption_cb);I(media_actions);I(settings);";
const TAIL: &str = "C(context,S,destroy);P;";

#[test]
fn the_c_order_is_pinned() {
    let (log, result, _) = check(&case(VIDEO, false, 0));
    assert_eq!(log, format!("{VALUES}{INITS}{TAIL}"));
    assert_eq!(result, 1);
    let (log, _, _) = check(&case(OBS_SOURCE_AUDIO, true, TRANSITION));
    assert_eq!(
        log,
        format!("{VALUES}{INITS}Z(196608);Z(32768);T(S);{TAIL}")
    );
}

#[test]
fn a_failure_at_each_mutex_ends_it_there() {
    for fail in 0..9 {
        let mut c = case(OBS_SOURCE_AUDIO, true, TRANSITION);
        c.fail_mutex = fail;
        let (log, result, _) = check(&c);
        assert_eq!(result, 0);
        assert!(log.ends_with(")=fail;"), "{log}");
        assert!(!log.contains('Z'), "{log}");
    }
}

#[test]
fn a_failed_transition_init_ends_it() {
    let mut c = case(OBS_SOURCE_COMPOSITE, true, TRANSITION);
    c.fail_transition = true;
    let (log, result, _) = check(&c);
    assert_eq!(result, 0);
    assert!(log.ends_with("Z(196608);Z(32768);T(S)=fail;"), "{log}");
}

#[test]
fn every_single_flag_matches_c() {
    for bit in 0..32 {
        for audio_mix in [false, true] {
            check(&case(1 << bit, audio_mix, 0));
        }
    }
}

#[test]
fn grid_matches_c() {
    let flag_sets = [
        0,
        VIDEO,
        OBS_SOURCE_AUDIO,
        OBS_SOURCE_COMPOSITE,
        OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE,
        u32::MAX,
        !(OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE),
    ];
    let types = [0, 1, TRANSITION, 3, -1, 99];
    // No failure, each mutex, the transition.
    let failures = (-1..9).map(|m| (m, false)).chain([(-1, true)]);
    // The last init value, the last mutex init, the first and second call
    // after the mutexes.
    let clobbers = [-1, 7, 16, 17, 18];
    let mut cases = 0u32;
    for (fail_mutex, fail_transition) in failures {
        for (i, &flags) in flag_sets.iter().enumerate() {
            for audio_mix in [false, true] {
                for &source_type in &types {
                    for &clobber_at in &clobbers {
                        let c = Case {
                            noise: (cases as u8).wrapping_mul(37),
                            flags,
                            audio_mix,
                            source_type,
                            fail_mutex,
                            fail_transition,
                            clobber_at,
                            clobber_flags: flag_sets[(i + 2) % flag_sets.len()],
                            clobber_mix: !audio_mix,
                            clobber_type: if source_type == TRANSITION {
                                0
                            } else {
                                TRANSITION
                            },
                        };
                        check(&c);
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 11 * 7 * 2 * 6 * 5);
}

#[test]
fn every_clobber_reaches_the_c() {
    // A change after the last mutex init is seen; after the last call the
    // source is done.
    let mut c = case(0, false, 0);
    c.clobber_at = 16;
    c.clobber_flags = OBS_SOURCE_AUDIO;
    c.clobber_mix = true;
    c.clobber_type = TRANSITION;
    let (log, _, _) = check(&c);
    assert!(log.contains("!;Z(196608);Z(32768);T(S);"), "{log}");
    // After the output buffer: the mix and the transition are read later.
    let mut c = case(OBS_SOURCE_AUDIO, false, 0);
    c.clobber_at = 17;
    c.clobber_flags = OBS_SOURCE_AUDIO;
    c.clobber_mix = true;
    c.clobber_type = TRANSITION;
    let (log, _, _) = check(&c);
    assert!(log.contains("Z(196608);!;Z(32768);T(S);"), "{log}");
}

// ---------------------------------------------------------------------------
// Mutants: the core over the real adapters, with one step changed.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mutant {
    /// Every mutex initialized plain.
    NoRecursive,
    /// A failed mutex init ignored.
    IgnoreMutexFailure,
    /// A failed transition init ignored.
    IgnoreTransitionFailure,
    /// The output buffer laid out channel first.
    ChannelMajor,
    /// The mix buffer's channels half as far apart.
    MixHalfStride,
    /// The info read before the mutexes.
    EarlyInfo,
    /// No init value for media_actions_mutex.
    SkipInitValue,
    /// audio_mixers 0x3F.
    SixMixers,
    /// balance 0.
    ZeroBalance,
}

thread_local! {
    static MUTANT: Cell<Option<Mutant>> = const { Cell::new(None) };
}

struct MutantHost {
    source: *mut c_void,
    mutant: Mutant,
    early: Option<(u32, bool, c_int)>,
}

// SAFETY (every adapter call below): the oracle's live fixture.
impl SourceInit for MutantHost {
    type Buffer = *mut f32;
    fn set_user_volume(&mut self, volume: f32) {
        unsafe { obs_source_init_set_user_volume(self.source, volume) }
    }
    fn set_volume(&mut self, volume: f32) {
        unsafe { obs_source_init_set_volume(self.source, volume) }
    }
    fn set_sync_offset(&mut self, offset: i64) {
        unsafe { AudioBuffers::held(NonNull::new_unchecked(self.source)) }.set_sync_offset(offset);
    }
    fn set_balance(&mut self, balance: f32) {
        let balance = if self.mutant == Mutant::ZeroBalance {
            0.0
        } else {
            balance
        };
        unsafe { obs_source_init_set_balance(self.source, balance) }
    }
    fn set_audio_active(&mut self, active: bool) {
        unsafe { obs_source_init_set_audio_active(self.source, active) }
    }
    fn mutex_init_value(&mut self, mutex: Mutex) {
        if self.mutant == Mutant::SkipInitValue && mutex == Mutex::MediaActions {
            return;
        }
        unsafe { obs_source_init_mutex_init_value(self.source, mutex.value()) }
    }
    fn mutex_init(&mut self, mutex: Mutex) -> bool {
        let ok = unsafe { obs_source_init_mutex_init(self.source, mutex.value()) };
        ok || self.mutant == Mutant::IgnoreMutexFailure
    }
    fn mutex_init_recursive(&mut self, mutex: Mutex) -> bool {
        if self.mutant == Mutant::NoRecursive {
            return self.mutex_init(mutex);
        }
        let ok = unsafe { obs_source_init_mutex_init_recursive(self.source, mutex.value()) };
        ok || self.mutant == Mutant::IgnoreMutexFailure
    }
    fn output_flags(&mut self) -> u32 {
        match self.early {
            Some((flags, _, _)) => flags,
            None => unsafe { obs_source_init_output_flags(self.source) },
        }
    }
    fn has_audio_mix(&mut self) -> bool {
        match self.early {
            Some((_, audio_mix, _)) => audio_mix,
            None => unsafe { obs_source_init_has_audio_mix(self.source) },
        }
    }
    fn source_type(&mut self) -> i32 {
        match self.early {
            Some((_, _, source_type)) => source_type,
            None => unsafe { obs_source_init_type(self.source) },
        }
    }
    fn alloc_zeroed(&mut self, size: usize) -> *mut f32 {
        unsafe { obs_source_init_bzalloc(size) }
    }
    fn set_output_buf(&mut self, mix: usize, ch: usize, buffer: *mut f32, offset: usize) {
        let offset = if self.mutant == Mutant::ChannelMajor {
            (ch * 6 + mix) * 1024
        } else {
            offset
        };
        unsafe { obs_source_init_set_output_buf(self.source, mix, ch, buffer.wrapping_add(offset)) }
    }
    fn set_mix_buf(&mut self, ch: usize, buffer: *mut f32, offset: usize) {
        let offset = if self.mutant == Mutant::MixHalfStride {
            offset / 2
        } else {
            offset
        };
        unsafe { obs_source_init_set_mix_buf(self.source, ch, buffer.wrapping_add(offset)) }
    }
    fn transition_init(&mut self) -> bool {
        let ok = unsafe { obs_source_init_transition_init(self.source) };
        ok || self.mutant == Mutant::IgnoreTransitionFailure
    }
    fn init_control(&mut self) {
        unsafe { obs_source_init_control(self.source) }
    }
    fn set_deinterlace_top_first(&mut self, top_first: bool) {
        unsafe { obs_source_init_set_deinterlace_top_first(self.source, top_first) }
    }
    fn set_audio_mixers(&mut self, mixers: u32) {
        let mixers = if self.mutant == Mutant::SixMixers {
            0x3F
        } else {
            mixers
        };
        unsafe { obs_source_init_set_audio_mixers(self.source, mixers) }
    }
    fn create_private_settings(&mut self) {
        unsafe { obs_source_init_create_private_settings(self.source) }
    }
}

unsafe extern "C" fn mutant_init(source: *mut c_void) -> bool {
    let mutant = MUTANT.get().expect("a mutant is chosen");
    let mut host = MutantHost {
        source,
        mutant,
        early: None,
    };
    if mutant == Mutant::EarlyInfo {
        // SAFETY: the oracle's live fixture.
        host.early = Some(unsafe {
            (
                obs_source_init_output_flags(source),
                obs_source_init_has_audio_mix(source),
                obs_source_init_type(source),
            )
        });
    }
    init(&mut host)
}

fn mutant_run(case: &Case, mutant: Mutant) -> Outcome {
    MUTANT.set(Some(mutant));
    let out = run(case, Some(mutant_init));
    MUTANT.set(None);
    out
}

#[test]
fn the_comparison_rejects_mutants() {
    let plain = case(OBS_SOURCE_AUDIO, true, 0);
    let mut failing = case(0, false, 0);
    failing.fail_mutex = 3;
    let mut failing_transition = case(0, false, TRANSITION);
    failing_transition.fail_transition = true;
    let mut clobbered = case(0, false, 0);
    clobbered.clobber_at = 16;
    clobbered.clobber_flags = OBS_SOURCE_AUDIO;
    for (mutant, c) in [
        (Mutant::NoRecursive, plain),
        (Mutant::IgnoreMutexFailure, failing),
        (Mutant::IgnoreTransitionFailure, failing_transition),
        (Mutant::ChannelMajor, plain),
        (Mutant::MixHalfStride, plain),
        (Mutant::EarlyInfo, clobbered),
        (Mutant::SkipInitValue, plain),
        (Mutant::SixMixers, plain),
        (Mutant::ZeroBalance, plain),
    ] {
        // The unchanged core over the same host matches the C...
        MUTANT.set(None);
        assert_eq!(
            run(&c, None),
            run(&c, Some(obs_source_create_internal_init))
        );
        // ...and the mutant does not.
        assert_ne!(run(&c, None), mutant_run(&c, mutant), "{mutant:?}");
    }
}

proptest! {
    #[test]
    fn random_cases_match_c(
        noise in any::<u8>(),
        flags in any::<u32>(),
        audio_mix in any::<bool>(),
        source_type in prop_oneof![0..5, any::<i32>()],
        fail_mutex in -1..10,
        fail_transition in any::<bool>(),
        clobber_at in -1i64..22,
        clobber_flags in any::<u32>(),
        clobber_mix in any::<bool>(),
        clobber_type in prop_oneof![0..5, any::<i32>()],
    ) {
        let c = Case {
            noise,
            flags,
            audio_mix,
            source_type,
            fail_mutex,
            fail_transition,
            clobber_at: clobber_at as c_long,
            clobber_flags,
            clobber_mix,
            clobber_type,
        };
        let c_side = run(&c, None);
        let rust = run(&c, Some(obs_source_create_internal_init));
        prop_assert_eq!(&c_side.0, &rust.0);
        prop_assert_eq!(c_side.1, rust.1);
        prop_assert!(c_side.2 == rust.2);
    }
}
