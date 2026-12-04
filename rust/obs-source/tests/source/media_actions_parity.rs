//! Tier 3: the original C `process_media_actions()` (compiled unchanged from
//! `libobs/obs-source-media-actions.c.h`, with the original C dispatch and
//! signal steps) against the Rust shim, on a noise-filled real-header source
//! with a real queue and signal handler. Every lock and unlock of the queue
//! mutex (with the queue length), every callback (with its data pointer and
//! argument) and every signal (with its calldata's shape) is recorded in
//! order; the queue left behind and every other source byte must match. No
//! intentional differences or exclusions.
use core::ffi::{c_uint, c_void};
use obs_source::ffi::source_media_actions::process_media_actions as rust_process;
use obs_source::media_admission::action;
use proptest::prelude::*;

type Process = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn oracle_source_media_actions_compare(
        rust: Process,
        noise: u8,
        types: *const i32,
        values: *const i64,
        count: usize,
        react: c_uint,
        react_type: i32,
        react_value: i64,
        events: *mut usize,
        left: *mut usize,
    ) -> bool;
}

/// Runs both; returns the original's event count and queue left behind.
fn check(noise: u8, queue: &[(i32, i64)], react: (c_uint, i32, i64)) -> (usize, usize) {
    let types: Vec<i32> = queue.iter().map(|&(t, _)| t).collect();
    let values: Vec<i64> = queue.iter().map(|&(_, v)| v).collect();
    let (mut events, mut left) = (0, 0);
    // SAFETY: the oracle owns its fixture; the arrays hold `count` entries
    // and outlive the call.
    let same = unsafe {
        oracle_source_media_actions_compare(
            rust_process,
            noise,
            types.as_ptr(),
            values.as_ptr(),
            queue.len(),
            react.0,
            react.1,
            react.2,
            &mut events,
            &mut left,
        )
    };
    assert!(same, "noise {noise:#x} queue {queue:?} react {react:?}");
    (events, left)
}

const NO_REACT: (c_uint, i32, i64) = (0, 0, 0);

#[test]
fn empty_queue() {
    for noise in [0x00, 0xff, 0x5a] {
        // lock, unlock: nothing else
        assert_eq!(check(noise, &[], NO_REACT), (2, 0));
    }
}

#[test]
fn every_action_alone() {
    for noise in [0x00, 0xff, 0x5a] {
        for (action_type, value, signals) in [
            (action::PLAY_PAUSE, 1, 1),
            (action::PLAY_PAUSE, 0, 1),
            (action::RESTART, 0, 1),
            (action::STOP, 0, 1),
            (action::NEXT, 0, 1),
            (action::PREVIOUS, 0, 1),
            (action::SET_TIME, i64::MIN, 0),
            (action::SET_TIME, i64::MAX, 0),
            (action::SET_TIME, -1, 0),
            (7, 3, 0),
            (-1, 3, 0),
            (i32::MAX, 3, 0),
        ] {
            let callbacks = usize::from((0..=6).contains(&action_type) && action_type != 0);
            // two lock/unlock pairs, the callback and the signal
            let (events, left) = check(noise, &[(action_type, value)], NO_REACT);
            assert_eq!((events, left), (4 + callbacks + signals, 0));
        }
    }
}

#[test]
fn none_ends_the_tick() {
    let queue = [
        (action::STOP, 0),
        (action::NONE, 0),
        (action::NEXT, 0),
        (action::PLAY_PAUSE, 1),
    ];
    assert_eq!(check(0x5a, &queue, NO_REACT).1, 2);
}

#[test]
fn queued_from_callback_or_signal() {
    let queue = [(action::RESTART, 0), (action::PREVIOUS, 0)];
    for react in [1, 2] {
        for (action_type, value) in [
            (action::NEXT, 0),
            (action::SET_TIME, 77),
            (action::PLAY_PAUSE, 1),
            (action::NONE, 0),
            (9, 0),
        ] {
            check(0xa5, &queue, (react, action_type, value));
        }
    }
}

fn any_entry() -> impl Strategy<Value = (i32, i64)> {
    prop_oneof![
        8 => (0i32..7, any::<i64>()),
        1 => (any::<i32>(), any::<i64>()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_queue(
        noise in any::<u8>(),
        queue in proptest::collection::vec(any_entry(), 0..16),
        react in 0u32..3,
        reaction in any_entry(),
    ) {
        check(noise, &queue, (react, reaction.0, reaction.1));
    }
}
