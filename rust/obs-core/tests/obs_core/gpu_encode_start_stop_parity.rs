//! Tier 3 for `start_gpu_encode()` / `stop_gpu_encode()` (#6432): the
//! original C (`oracle_start_gpu_encode` / `oracle_stop_gpu_encode`) and the
//! Rust shim bodies (`start_gpu_encode_with` / `stop_gpu_encode_with`) over
//! the same fixture mix and encoders (`oracle/gpu_encode_start_stop.c`).
//! The Rust side's lookup is the oracle's recording stand-in; every other
//! step goes through the real `obs-gpu-encode-start-stop-fields.c.h`
//! adapters, compiled over the stand-ins the original runs on. Compared:
//! every call with the address it was given (locks, condition, pin, event,
//! pool, texture count, log level and text), the result, the mix's encoder
//! array, its pin count and its teardown flag. Excluded: a stop whose mix
//! is not found (the original dereferences NULL).
use core::ffi::c_long;
use std::sync::Mutex;

use obs_core::ffi::gpu_encode_start_stop::{
    Encoder, GpuEncodeCalls, Mix, Video, start_gpu_encode_with, stop_gpu_encode_with,
};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_gess_reset(
        found: bool,
        preload: u32,
        tearing_down: bool,
        active: c_long,
        wait_fail_at: u32,
        clear_at: u32,
        init_answer: bool,
        broadcast_answer: i32,
    );
    fn oracle_gess_encoder(index: usize) -> *mut Encoder;
    fn oracle_gess_encoders(out: *mut usize, max: usize) -> usize;
    fn oracle_gess_active() -> c_long;
    fn oracle_gess_tearing_down() -> bool;
    fn oracle_gess_log(out: *mut usize, max: usize) -> usize;
    fn oracle_gess_get_mix(video: *mut Video) -> *mut Mix;
    fn oracle_start_gpu_encode(encoder: *mut Encoder) -> bool;
    fn oracle_stop_gpu_encode(encoder: *mut Encoder);
}

const LOG_MAX: usize = 64;
const GET_MIX: usize = 1;
const INC: usize = 2;
const DEC: usize = 3;
const WAIT: usize = 6;
const BROADCAST: usize = 7;
const INIT: usize = 10;
const FREE: usize = 11;
const STOP_THREAD: usize = 12;
const TEX_INC: usize = 13;
const TEX_DEC: usize = 14;
const EVENT_WAIT: usize = 15;
const LOG: usize = 16;

/// The stand-ins keep one log and one fixture; one probe at a time.
static PROBE: Mutex<()> = Mutex::new(());

/// The shim's lookup, routed to the recording stand-in.
struct Recording;

impl GpuEncodeCalls for Recording {
    unsafe fn get_mix(&mut self, video: *mut Video) -> *mut Mix {
        // SAFETY: the stand-in only records the pointer.
        unsafe { oracle_gess_get_mix(video) }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    result: Option<bool>,
    log: Vec<[usize; 3]>,
    encoders: Vec<usize>,
    active: c_long,
    tearing_down: bool,
}

#[derive(Debug, Clone, Copy)]
struct Args {
    stop: bool,
    found: bool,
    preload: u32,
    encoder: usize,
    tearing_down: bool,
    active: c_long,
    fail_at: u32,
    clear_at: u32,
    init: bool,
    broadcast: i32,
}

fn run(original: bool, a: Args) -> Outcome {
    // SAFETY: the fixture is reset first; the stand-ins only record and
    // answer, and every adapter touches only the fixture mix.
    unsafe {
        oracle_gess_reset(
            a.found,
            a.preload,
            a.tearing_down,
            a.active,
            a.fail_at,
            a.clear_at,
            a.init,
            a.broadcast,
        );
        let encoder = oracle_gess_encoder(a.encoder);
        let result = match (original, a.stop) {
            (true, false) => Some(oracle_start_gpu_encode(encoder)),
            (true, true) => {
                oracle_stop_gpu_encode(encoder);
                None
            }
            (false, false) => Some(start_gpu_encode_with(&mut Recording, encoder)),
            (false, true) => {
                stop_gpu_encode_with(&mut Recording, encoder);
                None
            }
        };
        let mut words = [0usize; LOG_MAX * 3];
        let count = oracle_gess_log(words.as_mut_ptr(), LOG_MAX);
        assert!(count <= LOG_MAX);
        let mut encoders = [0usize; 8];
        let held = oracle_gess_encoders(encoders.as_mut_ptr(), encoders.len());
        assert!(held <= encoders.len());
        Outcome {
            result,
            log: words[..count * 3]
                .chunks(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
            encoders: encoders[..held].to_vec(),
            active: oracle_gess_active(),
            tearing_down: oracle_gess_tearing_down(),
        }
    }
}

fn check(a: Args) -> Outcome {
    let _probe = PROBE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let c = run(true, a);
    let rust = run(false, a);
    assert_eq!(rust, c, "{a:?}");
    rust
}

fn args(stop: bool) -> Args {
    Args {
        stop,
        found: true,
        preload: 0,
        encoder: 0,
        tearing_down: false,
        active: 0,
        fail_at: 0,
        clear_at: 1,
        init: true,
        broadcast: 0,
    }
}

fn kinds(outcome: &Outcome) -> Vec<usize> {
    outcome.log.iter().map(|row| row[0]).collect()
}

#[test]
fn every_fixture_matches_c() {
    for stop in [false, true] {
        for found in [false, true] {
            if stop && !found {
                continue;
            }
            for preload in 0..8 {
                for encoder in 0..3 {
                    for tearing_down in [false, true] {
                        for fail_at in 0..3 {
                            for clear_at in 1..4 {
                                for init in [false, true] {
                                    for broadcast in [0, 22] {
                                        for active in [0, 3] {
                                            check(Args {
                                                stop,
                                                found,
                                                preload,
                                                encoder,
                                                tearing_down,
                                                active,
                                                fail_at,
                                                clear_at,
                                                init,
                                                broadcast,
                                            });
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
}

#[test]
fn the_first_start_creates_the_pool_and_adds_the_encoder() {
    let outcome = check(args(false));
    assert_eq!(outcome.result, Some(true));
    assert_eq!(outcome.log[0], [GET_MIX, 0x7100, 0]);
    assert!(kinds(&outcome).contains(&INIT));
    assert!(kinds(&outcome).contains(&TEX_INC));
    assert_eq!(outcome.encoders, [0]);
    assert_eq!(outcome.active, 1);
}

#[test]
fn a_start_without_a_mix_only_looks_it_up() {
    let mut a = args(false);
    a.found = false;
    a.encoder = 2;
    let outcome = check(a);
    assert_eq!(outcome.result, Some(false));
    assert_eq!(outcome.log, [[GET_MIX, 0x7120, 0]]);
}

#[test]
fn a_failed_teardown_wait_logs_and_unpins() {
    let mut a = args(false);
    a.tearing_down = true;
    a.clear_at = 5;
    a.fail_at = 2;
    a.active = 1;
    let outcome = check(a);
    assert_eq!(outcome.result, Some(false));
    let kinds = kinds(&outcome);
    assert_eq!(kinds.iter().filter(|&&k| k == WAIT).count(), 2);
    assert!(kinds.contains(&LOG));
    assert_eq!(kinds.last(), Some(&DEC));
    assert_eq!(outcome.active, 1);
}

#[test]
fn the_last_stop_tears_down_and_unpins_last() {
    let mut a = args(true);
    a.preload = 0b001;
    a.active = 1;
    let outcome = check(a);
    let kinds = kinds(&outcome);
    for k in [TEX_DEC, EVENT_WAIT, STOP_THREAD, FREE, BROADCAST] {
        assert!(kinds.contains(&k), "{k}");
    }
    assert_eq!(kinds.last(), Some(&DEC));
    assert!(outcome.encoders.is_empty());
    assert_eq!(outcome.active, 0);
    assert!(!outcome.tearing_down);
    assert!(!kinds.contains(&LOG));
}

#[test]
fn a_failed_wake_is_logged() {
    let mut a = args(true);
    a.preload = 0b010;
    a.encoder = 1;
    a.active = 1;
    a.broadcast = 22;
    let outcome = check(a);
    assert!(kinds(&outcome).contains(&LOG));
    assert!(!outcome.tearing_down);
}

#[test]
fn a_non_last_stop_unpins_and_keeps_the_pool() {
    let mut a = args(true);
    a.preload = 0b011;
    a.active = 2;
    let outcome = check(a);
    let kinds = kinds(&outcome);
    assert!(!kinds.contains(&FREE));
    assert!(!kinds.contains(&INC));
    assert_eq!(outcome.encoders, [1]);
    assert_eq!(outcome.active, 1);
}

proptest! {
    #[test]
    fn arbitrary_fixtures_match_c(
        stop in any::<bool>(),
        found in any::<bool>(),
        preload in 0u32..8,
        encoder in 0usize..3,
        tearing_down in any::<bool>(),
        active in (c_long::MIN + 1)..c_long::MAX,
        fail_at in 0u32..10,
        clear_at in 0u32..10,
        init in any::<bool>(),
        broadcast in prop_oneof![Just(0), any::<i32>()],
    ) {
        check(Args {
            stop,
            found: found || stop,
            preload,
            encoder,
            tearing_down,
            active,
            fail_at,
            clear_at,
            init,
            broadcast,
        });
    }
}
