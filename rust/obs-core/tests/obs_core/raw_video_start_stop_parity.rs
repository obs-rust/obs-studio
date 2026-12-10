//! Tier 3 for `start_raw_video()` / `stop_raw_video()` (#6420): the
//! original C (`oracle_start_raw_video` / `oracle_stop_raw_video`) and the
//! Rust shim's bodies (`start_raw_video_with` / `stop_raw_video_with`) over
//! the same recording stand-ins for the mix lookup and the connection, and
//! the real `obs-raw-video-start-stop-fields.c.h` adapters for the count
//! (`oracle/raw_video_start_stop.c`). Compared: every call with its
//! arguments, each count move with the count's address, both fixture mixes'
//! `raw_active` after, and every other byte of the mixes untouched. No
//! exclusions.
use core::ffi::c_void;
use core::ptr;
use std::sync::Mutex;

use obs_core::ffi::raw_video_start_stop::{
    Callback, Conversion, Mix, RawVideoCalls, Video, start_raw_video_with, stop_raw_video_with,
};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_rvss_reset(found: usize, answer: bool, start: core::ffi::c_long);
    fn oracle_rvss_counter(index: usize) -> *mut core::ffi::c_long;
    fn oracle_rvss_raw_active(index: usize) -> core::ffi::c_long;
    fn oracle_rvss_untouched() -> bool;
    fn oracle_rvss_get_mix(video: *mut Video) -> *mut Mix;
    fn oracle_rvss_connect(
        video: *mut Video,
        conversion: *const Conversion,
        frame_rate_divisor: u32,
        callback: Callback,
        param: *mut c_void,
    ) -> bool;
    fn oracle_rvss_disconnect(video: *mut Video, callback: Callback, param: *mut c_void) -> bool;
    fn oracle_rvss_raise(mix: *mut Mix);
    fn oracle_rvss_lower(mix: *mut Mix);
    fn oracle_rvss_log(out: *mut usize, max: usize) -> usize;
    fn oracle_start_raw_video(
        video: *mut Video,
        conversion: *const Conversion,
        frame_rate_divisor: u32,
        callback: Callback,
        param: *mut c_void,
    );
    fn oracle_stop_raw_video(video: *mut Video, callback: Callback, param: *mut c_void);
}

/// The stand-ins keep one log and one fixture; one probe at a time.
static PROBE: Mutex<()> = Mutex::new(());

/// The shim's calls, routed to the C stand-ins and the real adapters.
struct Recording;

impl RawVideoCalls for Recording {
    unsafe fn get_mix(&mut self, video: *mut Video) -> *mut Mix {
        // SAFETY: the stand-in only records the pointer.
        unsafe { oracle_rvss_get_mix(video) }
    }
    unsafe fn connect(
        &mut self,
        video: *mut Video,
        conversion: *const Conversion,
        frame_rate_divisor: u32,
        callback: Callback,
        param: *mut c_void,
    ) -> bool {
        // SAFETY: the stand-in only records the arguments.
        unsafe { oracle_rvss_connect(video, conversion, frame_rate_divisor, callback, param) }
    }
    unsafe fn disconnect(
        &mut self,
        video: *mut Video,
        callback: Callback,
        param: *mut c_void,
    ) -> bool {
        // SAFETY: the stand-in only records the arguments.
        unsafe { oracle_rvss_disconnect(video, callback, param) }
    }
    unsafe fn raise(&mut self, mix: *mut Mix) {
        // SAFETY: a fixture mix the lookup stand-in answered.
        unsafe { oracle_rvss_raise(mix) }
    }
    unsafe fn lower(&mut self, mix: *mut Mix) {
        // SAFETY: as in `raise`.
        unsafe { oracle_rvss_lower(mix) }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    log: Vec<[usize; 6]>,
    raw_active: [core::ffi::c_long; 2],
    untouched: bool,
}

/// The arguments of one call; pointers are only recorded, never read.
#[derive(Debug, Clone, Copy)]
struct Args {
    stop: bool,
    found: usize,
    answer: bool,
    start: core::ffi::c_long,
    video: usize,
    conversion: usize,
    divisor: u32,
    callback: usize,
    param: usize,
}

unsafe extern "C" fn callback_a(_: *mut c_void, _: *mut obs_media_io::ffi::video_io::video_data) {}
unsafe extern "C" fn callback_b(_: *mut c_void, _: *mut obs_media_io::ffi::video_io::video_data) {}

fn callback_of(which: usize) -> Callback {
    match which % 3 {
        0 => None,
        1 => Some(callback_a),
        _ => Some(callback_b),
    }
}

fn run(original: bool, a: Args) -> Outcome {
    let video: *mut Video = ptr::without_provenance_mut(a.video);
    let conversion: *const Conversion = ptr::without_provenance(a.conversion);
    let callback = callback_of(a.callback);
    let param: *mut c_void = ptr::without_provenance_mut(a.param);
    // SAFETY: the stand-ins only record and answer pointers; the count
    // moves touch only the fixture mixes.
    unsafe {
        oracle_rvss_reset(a.found, a.answer, a.start);
        match (original, a.stop) {
            (true, false) => {
                oracle_start_raw_video(video, conversion, a.divisor, callback, param);
            }
            (true, true) => oracle_stop_raw_video(video, callback, param),
            (false, false) => start_raw_video_with(
                &mut Recording,
                video,
                conversion,
                a.divisor,
                callback,
                param,
            ),
            (false, true) => stop_raw_video_with(&mut Recording, video, callback, param),
        }
        let mut words = [0usize; 16 * 6];
        let count = oracle_rvss_log(words.as_mut_ptr(), 16);
        assert!(count <= 16);
        Outcome {
            log: words[..count * 6]
                .chunks(6)
                .map(|c| [c[0], c[1], c[2], c[3], c[4], c[5]])
                .collect(),
            raw_active: [oracle_rvss_raw_active(0), oracle_rvss_raw_active(1)],
            untouched: oracle_rvss_untouched(),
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
    assert!(c.untouched);
    rust
}

fn args(stop: bool, found: usize, answer: bool) -> Args {
    Args {
        stop,
        found,
        answer,
        start: 2,
        video: 0x1000,
        conversion: 0x2000,
        divisor: 3,
        callback: 1,
        param: 0x3000,
    }
}

#[test]
fn every_lookup_and_answer_matches_c() {
    for stop in [false, true] {
        for found in 0..3 {
            for answer in [false, true] {
                for callback in 0..3 {
                    for start in [
                        core::ffi::c_long::MIN + 1,
                        -1,
                        0,
                        1,
                        core::ffi::c_long::MAX - 1,
                    ] {
                        let mut a = args(stop, found, answer);
                        a.callback = callback;
                        a.start = start;
                        check(a);
                    }
                }
            }
        }
    }
}

#[test]
fn a_connected_start_raises_the_found_mix_after_the_connect() {
    let outcome = check(args(false, 1, true));
    // SAFETY: fixture mix 1's counter address, only compared.
    let counter = unsafe { oracle_rvss_counter(1) } as usize;
    assert_eq!(outcome.log.len(), 3);
    assert_eq!(outcome.log[0], [1, 0x1000, 0, 0, 0, 0]);
    assert_eq!(outcome.log[1][..4], [2, 0x1000, 0x2000, 3]);
    assert_eq!(outcome.log[2], [4, counter, 0, 0, 0, 0]);
    assert_eq!(outcome.raw_active, [2, 3]);
}

#[test]
fn a_disconnected_stop_lowers_the_found_mix() {
    let outcome = check(args(true, 0, true));
    assert_eq!(outcome.log.len(), 3);
    assert_eq!(outcome.log[1][..2], [3, 0x1000]);
    // SAFETY: fixture mix 0's counter address, only compared.
    let counter = unsafe { oracle_rvss_counter(0) } as usize;
    assert_eq!(outcome.log[2], [5, counter, 0, 0, 0, 0]);
    assert_eq!(outcome.raw_active, [1, 2]);
}

#[test]
fn no_mix_or_a_failed_connection_counts_nothing() {
    for (found, answer) in [(2, true), (2, false), (0, false)] {
        for stop in [false, true] {
            let outcome = check(args(stop, found, answer));
            assert_eq!(outcome.log.len(), 2);
            assert_eq!(outcome.raw_active, [2, 2]);
        }
    }
}

proptest! {
    #[test]
    fn arbitrary_arguments_match_c(
        stop in any::<bool>(),
        found in 0usize..4,
        answer in any::<bool>(),
        start in (core::ffi::c_long::MIN + 1)..core::ffi::c_long::MAX,
        video in any::<usize>(),
        conversion in any::<usize>(),
        divisor in any::<u32>(),
        callback in 0usize..3,
        param in any::<usize>(),
    ) {
        check(Args { stop, found, answer, start, video, conversion, divisor, callback, param });
    }
}
