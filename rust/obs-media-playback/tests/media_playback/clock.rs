//! Tier 1: the playback clock (`obs_media_playback::clock`), the timing
//! decisions of the media thread in `media.c.h`.

use obs_media_playback::clock::{
    self, Anchor, MAX_ADVANCE_NS, MAX_HOLD_NS, MAX_LAG_NS, MAX_TS_VAR, MAX_WAIT_MS, NO_FRAME, Wait,
};

const MS: i64 = 1_000_000;
const SEC: i64 = 1_000_000_000;

#[test]
fn a_frame_plays_when_it_is_due() {
    assert!(clock::can_play(false, true, 10 * MS, 10 * MS));
    assert!(
        clock::can_play(false, true, 5 * MS, 10 * MS),
        "late frames play at once"
    );
    assert!(
        !clock::can_play(false, true, 11 * MS, 10 * MS),
        "an early frame waits"
    );
    assert!(
        !clock::can_play(false, false, 5 * MS, 10 * MS),
        "no frame, nothing to play"
    );
}

#[test]
fn a_frame_far_ahead_is_a_timestamp_jump_and_plays() {
    assert!(
        !clock::can_play(false, true, MAX_TS_VAR, 0),
        "exactly MAX_TS_VAR ahead waits"
    );
    assert!(clock::can_play(false, true, MAX_TS_VAR + 1, 0));
    assert!(
        !clock::can_play(false, true, i64::MAX, -10),
        "a distance that wraps is negative, as the C's"
    );
}

#[test]
fn full_decode_plays_every_ready_frame() {
    assert!(clock::can_play(true, true, 11 * MS, 10 * MS));
    assert!(!clock::can_play(true, false, 0, 10 * MS));
}

#[test]
fn a_frame_is_sent_at_its_place_in_the_playback() {
    let anchor = Anchor {
        base_ts: 4 * SEC,
        start_ts: SEC,
        play_sys_ts: 100 * SEC,
        base_sys_ts: 90 * SEC,
    };
    // 4 s of earlier loops + 2 s into this one + 10 s since the first media.
    assert_eq!(clock::frame_ts(false, 3 * SEC, anchor), (16 * SEC) as u64);
    assert_eq!(
        clock::frame_ts(true, 3 * SEC, anchor),
        (3 * SEC) as u64,
        "full decode keeps the pts"
    );
    assert_eq!(
        clock::frame_ts(true, -1, anchor),
        u64::MAX,
        "a negative pts keeps its bits"
    );
}

#[test]
fn the_earliest_ready_frame_is_next() {
    assert_eq!(clock::min_pts(None, None), NO_FRAME);
    assert_eq!(clock::min_pts(Some(5), None), 5);
    assert_eq!(clock::min_pts(None, Some(7)), 7);
    assert_eq!(clock::min_pts(Some(9), Some(7)), 7);
    assert_eq!(clock::min_pts(Some(-3), Some(7)), -3);
}

#[test]
fn the_latest_stream_is_the_base_and_never_below_zero() {
    assert_eq!(clock::base_pts(None, None), 0);
    assert_eq!(clock::base_pts(Some(-5), Some(-1)), 0);
    assert_eq!(clock::base_pts(Some(5), None), 5);
    assert_eq!(clock::base_pts(Some(5), Some(9)), 9);
}

#[test]
fn the_clock_moves_by_the_time_between_frames() {
    assert_eq!(clock::advance(40 * MS, 20 * MS, false), (20 * MS) as u64);
    assert_eq!(
        clock::advance(MAX_ADVANCE_NS, 0, false),
        MAX_ADVANCE_NS as u64
    );
}

#[test]
fn a_seek_a_step_back_and_a_jump_do_not_move_the_clock() {
    assert_eq!(
        clock::advance(40 * MS, 20 * MS, true),
        0,
        "after a seek the frame is due now"
    );
    assert_eq!(clock::advance(10 * MS, 20 * MS, false), 0);
    assert_eq!(clock::advance(MAX_ADVANCE_NS + 1, 0, false), 0);
    assert_eq!(clock::advance(NO_FRAME, 0, false), 0, "no frame ready");
    assert_eq!(
        clock::advance(i64::MIN, i64::MAX, false),
        1,
        "the step wraps as the C's"
    );
}

#[test]
fn a_clock_that_has_not_started_starts_now() {
    assert_eq!(
        clock::wait(true, 1000, 0, 7),
        Wait {
            next_ns: 1000,
            play_sys_ts: 7,
            wait_ms: 0,
            timeout: false
        }
    );
}

#[test]
fn the_thread_waits_until_the_next_frame_rounded_to_the_millisecond() {
    let now = 100 * SEC as u64;
    let wait = clock::wait(true, now, now + 16_600_000, 0);
    assert_eq!((wait.wait_ms, wait.timeout), (17, false));
    assert_eq!(
        wait.next_ns,
        now + 16_600_000,
        "waiting does not move the clock"
    );
    let wait = clock::wait(true, now, now + 499_999, 0);
    assert_eq!(
        (wait.wait_ms, wait.timeout),
        (0, false),
        "under half a millisecond is due now"
    );
    let wait = clock::wait(true, now, now + 500_000, 0);
    assert_eq!((wait.wait_ms, wait.timeout), (1, false));
}

#[test]
fn a_long_wait_is_cut_to_200_ms() {
    let now = 100 * SEC as u64;
    let wait = clock::wait(false, now, now + 200 * MS as u64, 0);
    assert_eq!(
        (wait.wait_ms, wait.timeout),
        (MAX_WAIT_MS, false),
        "exactly 200 ms is due after it"
    );
    let wait = clock::wait(false, now, now + 201 * MS as u64, 0);
    assert_eq!((wait.wait_ms, wait.timeout), (MAX_WAIT_MS, true));
    let wait = clock::wait(false, now, now + 10 * SEC as u64, 0);
    assert_eq!((wait.wait_ms, wait.timeout), (MAX_WAIT_MS, true));
}

#[test]
fn a_late_frame_is_sent_without_a_wait() {
    let now = 100 * SEC as u64;
    let next = now - 100 * MS as u64;
    assert_eq!(
        clock::wait(true, now, next, 5),
        Wait {
            next_ns: next,
            play_sys_ts: 5,
            wait_ms: 0,
            timeout: false
        },
        "behind by less than MAX_LAG_NS: catch up"
    );
}

#[test]
fn a_local_file_far_behind_goes_on_from_now_with_a_timestamp_jump() {
    let now = 100 * SEC as u64;
    let lag = 2 * SEC;
    let wait = clock::wait(true, now, now - lag as u64, 5 * SEC);
    assert_eq!(wait.next_ns, now);
    assert_eq!(wait.play_sys_ts, 5 * SEC + lag + MAX_TS_VAR + MAX_LAG_NS);
    assert_eq!((wait.wait_ms, wait.timeout), (0, false));
    assert!(
        wait.play_sys_ts - 5 * SEC > MAX_TS_VAR,
        "the jump is one libobs re-anchors on"
    );
}

#[test]
fn only_more_than_max_lag_behind_is_a_stall() {
    let now = 100 * SEC as u64;
    let at_limit = clock::wait(true, now, now - MAX_LAG_NS as u64, 0);
    assert_eq!(
        at_limit.next_ns,
        now - MAX_LAG_NS as u64,
        "exactly MAX_LAG_NS catches up"
    );
    let over = clock::wait(true, now, now - MAX_LAG_NS as u64 - 1, 0);
    assert_eq!(over.next_ns, now);
}

#[test]
fn a_network_stream_far_behind_catches_up() {
    let now = 100 * SEC as u64;
    let next = now - 2 * SEC as u64;
    assert_eq!(clock::wait(false, now, next, 5).next_ns, next);
    assert_eq!(clock::wait(false, now, next, 5).play_sys_ts, 5);
}

#[test]
fn the_last_frame_is_held_until_the_next_would_be_due() {
    assert_eq!(
        clock::hold(140 * MS, 100 * MS, None, 16 * MS as u64),
        40 * MS
    );
    // + one output interval of the video and two output frames.
    assert_eq!(
        clock::hold(140 * MS, 100 * MS, Some(33 * MS), 16 * MS as u64),
        40 * MS + 33 * MS + 32 * MS
    );
}

#[test]
fn a_hold_out_of_range_counts_as_zero() {
    assert_eq!(clock::hold(100 * MS, 140 * MS, None, 0), 0);
    assert_eq!(clock::hold(MAX_HOLD_NS + 1, 0, None, 0), 0);
    assert_eq!(clock::hold(MAX_HOLD_NS, 0, None, 0), MAX_HOLD_NS);
    assert_eq!(clock::hold(0, 0, Some(-1), 16 * MS as u64), 32 * MS);
    assert_eq!(
        clock::hold(0, 0, Some(MAX_HOLD_NS + 1), 16 * MS as u64),
        32 * MS
    );
    assert_eq!(clock::hold(0, 0, Some(0), 0), 0, "nothing to hold");
}

#[test]
fn a_loop_goes_on_where_the_last_one_ended() {
    // The last loop sent 1 s .. 5 s of the file (start 1 s): 4 s played.
    assert_eq!(clock::loop_base(10 * SEC, 5 * SEC, SEC), 14 * SEC);
    // No frame was ready: start_ts is NO_FRAME and counts as 0.
    assert_eq!(clock::loop_base(10 * SEC, 5 * SEC, NO_FRAME), 15 * SEC);
    // reset_ts: the whole of next_ts.
    assert_eq!(clock::loop_base(10 * SEC, 5 * SEC, 0), 15 * SEC);
}

#[test]
fn a_restart_shifts_a_running_clock_only() {
    assert_eq!(clock::shift(0, 5), 0);
    assert_eq!(clock::shift(100, 5), 105);
    assert_eq!(clock::shift(100, -5), 95);
    assert_eq!(clock::shift(1, -2), u64::MAX, "the shift wraps as the C's");
}

#[test]
fn the_position_counts_from_the_start_time_at_the_speed() {
    assert_eq!(clock::position_ms(5 * SEC, 100, 0), 5000);
    assert_eq!(clock::position_ms(5 * SEC, 200, 0), 10_000);
    assert_eq!(clock::position_ms(5 * SEC, 50, 0), 2500);
    assert_eq!(
        clock::position_ms(5 * SEC, 100, 1_400_000),
        3600,
        "start time in microseconds"
    );
    assert_eq!(
        clock::position_ms(SEC, 100, 2_000_000),
        0,
        "before the start is 0"
    );
    assert_eq!(
        clock::position_ms(1_999_999, 100, 0),
        1,
        "truncated to the millisecond"
    );
}
