//! Tier 3 of `get_mix_for_video()` (#6416): the original extracted C
//! (renamed `oracle_get_mix_for_video`) versus the shim on one recording
//! fixture core (oracle/get_mix_for_video.c), through the real-named mutex,
//! list and video adapters. Compared: the answer (which pool mix, or NULL);
//! the trace of every core read (one per list element indexed, so where the
//! walk stops shows), lock and unlock; the mutex released; and the untouched
//! bytes of the list and every mix. Lists: empty, one, many and duplicate
//! entries, mixes with a NULL video, a NULL video asked, and proptest lists.
//!
//! Excluded: an uninitialized core, a NULL or dead listed mix and a
//! concurrent list change, outside the original's contract. No intentional
//! differences. Mutants show the probe catches each broken step.
use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use obs_core::ffi::get_mix_for_video::get_mix_for_video;
use proptest::prelude::*;

const POOL: usize = 8;
const VIDEOS: u8 = 4;

type Lookup = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
unsafe extern "C" {
    fn oracle_get_mix_for_video_probe(
        candidate: Lookup,
        list: *const u8,
        count: usize,
        videos: *const u8,
        video: u8,
    ) -> u32;
    fn oracle_get_mix_for_video_original(
        list: *const u8,
        count: usize,
        videos: *const u8,
        video: u8,
        trace: *mut c_char,
        trace_size: usize,
    ) -> i32;
    fn oracle_get_mix_for_video_adapters() -> bool;
    fn obs_get_mix_for_video_lock();
    fn obs_get_mix_for_video_unlock();
    fn obs_get_mix_for_video_count() -> usize;
    fn obs_get_mix_for_video_at(index: usize) -> *mut c_void;
    fn obs_get_mix_for_video_video(mix: *const c_void) -> *mut c_void;
}

fn probe(candidate: Lookup, list: &[u8], videos: &[u8; POOL], video: u8) -> u32 {
    // SAFETY: the oracle owns the fixture core and mixes every adapter
    // reaches; the list and videos outlive the call.
    unsafe {
        oracle_get_mix_for_video_probe(candidate, list.as_ptr(), list.len(), videos.as_ptr(), video)
    }
}

/// The original's answer (pool index, -1 for NULL) and trace.
fn original(list: &[u8], videos: &[u8; POOL], video: u8) -> (i32, String) {
    let mut trace = [0 as c_char; 160];
    // SAFETY: the buffer is writable for its size; the oracle writes
    // NUL-terminated text.
    let answer = unsafe {
        oracle_get_mix_for_video_original(
            list.as_ptr(),
            list.len(),
            videos.as_ptr(),
            video,
            trace.as_mut_ptr(),
            trace.len(),
        )
    };
    // SAFETY: NUL-terminated by the oracle.
    let text = unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned();
    (answer, text)
}

#[test]
fn real_adapters_read_the_real_fields() {
    // SAFETY: the oracle arms and frees its own fixture.
    assert!(unsafe { oracle_get_mix_for_video_adapters() });
}

#[test]
fn original_c_is_the_characterized_walk() {
    // Pool mixes 0..3 drive videos 0 (NULL), 1, 2, 2.
    let videos = [0, 1, 2, 2, 3, 0, 0, 0];
    // An empty list reads only its count.
    assert_eq!(original(&[], &videos, 1), (-1, "oLooU".into()));
    // The walk stops at the first match: one core read per element indexed.
    assert_eq!(original(&[1, 2, 3], &videos, 1), (1, "oLoooU".into()));
    assert_eq!(original(&[1, 2, 3], &videos, 2), (2, "oLooooU".into()));
    // No match reads every element and answers NULL.
    assert_eq!(original(&[1, 2, 3], &videos, 3), (-1, "oLoooooU".into()));
    // A NULL video matches a mix without video.
    assert_eq!(original(&[1, 0], &videos, 0), (0, "oLooooU".into()));
}

#[test]
fn characterized_edges() {
    let shim: Lookup = get_mix_for_video;
    let videos = [0, 1, 2, 2, 3, 0, 1, 3];
    for list in [
        &[][..],
        &[0],
        &[1],
        &[1, 2, 3],
        &[3, 2, 1],
        &[2, 3],
        &[0, 5],
        &[4, 4, 4],
        &[1, 6, 7, 4],
    ] {
        for video in 0..VIDEOS {
            assert_eq!(probe(shim, list, &videos, video), 0, "{list:?} {video}");
        }
    }
}

/// Mutant: the walk returns the last match, not the first.
unsafe extern "C" fn last_match(video: *mut c_void) -> *mut c_void {
    let mut found = ptr::null_mut();
    // SAFETY: the oracle fixture's adapters, in the original's bracket.
    unsafe {
        obs_get_mix_for_video_lock();
        for index in 0..obs_get_mix_for_video_count() {
            let mix = obs_get_mix_for_video_at(index);
            if obs_get_mix_for_video_video(mix) == video {
                found = mix;
            }
        }
        obs_get_mix_for_video_unlock();
    }
    found
}

/// Mutant: the walk forgets to unlock after a match.
unsafe extern "C" fn no_unlock_on_match(video: *mut c_void) -> *mut c_void {
    // SAFETY: the oracle fixture's adapters.
    unsafe {
        obs_get_mix_for_video_lock();
        for index in 0..obs_get_mix_for_video_count() {
            let mix = obs_get_mix_for_video_at(index);
            if obs_get_mix_for_video_video(mix) == video {
                return mix;
            }
        }
        obs_get_mix_for_video_unlock();
    }
    ptr::null_mut()
}

/// Mutant: the count is read before the lock.
unsafe extern "C" fn count_outside_lock(video: *mut c_void) -> *mut c_void {
    let mut found = ptr::null_mut();
    // SAFETY: the oracle fixture's adapters.
    unsafe {
        let num = obs_get_mix_for_video_count();
        obs_get_mix_for_video_lock();
        for index in 0..num {
            let mix = obs_get_mix_for_video_at(index);
            if obs_get_mix_for_video_video(mix) == video {
                found = mix;
                break;
            }
        }
        obs_get_mix_for_video_unlock();
    }
    found
}

/// Mutant: a NULL video answers NULL without a walk.
unsafe extern "C" fn null_video_skips(video: *mut c_void) -> *mut c_void {
    if video.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: the shim's own contract, passed through.
    unsafe { get_mix_for_video(video) }
}

#[test]
fn mutants_are_caught() {
    let videos = [0, 1, 2, 2, 3, 0, 1, 3];
    assert_ne!(probe(last_match, &[2, 3], &videos, 2), 0);
    assert_ne!(probe(no_unlock_on_match, &[1], &videos, 1), 0);
    assert_ne!(probe(count_outside_lock, &[1], &videos, 1), 0);
    assert_ne!(probe(null_video_skips, &[1, 0], &videos, 0), 0);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_list_matches_original_c(
        list in proptest::collection::vec(0..POOL as u8, 0..=16),
        videos in proptest::array::uniform8(0..VIDEOS),
        video in 0..VIDEOS,
    ) {
        prop_assert_eq!(probe(get_mix_for_video, &list, &videos, video), 0);
    }
}
