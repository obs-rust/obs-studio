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

// The preload cache (cache.c.h).

/// Frames at 0, 40, 80 and 120 ms that last 40 ms.
const CACHED: [u64; 4] = [0, 40_000_000, 80_000_000, 120_000_000];

fn cached_seek(pos_ns: i64) -> Option<clock::Seek> {
    clock::seek(CACHED.len(), |i| CACHED[i], pos_ns, 40 * MS)
}

#[test]
fn a_seek_position_is_scaled_by_the_speed() {
    assert_eq!(clock::seek_ns(1_000_000, 100), SEC, "1 s at normal speed");
    assert_eq!(
        clock::seek_ns(1_000_000, 50),
        2 * SEC,
        "half speed: decoded pts are twice as far"
    );
    assert_eq!(clock::seek_ns(1_000_000, 200), SEC / 2);
    assert_eq!(
        clock::seek_ns(1_000_000, 0),
        SEC,
        "no speed counts as normal speed"
    );
    assert_eq!(clock::seek_ns(1_000_000, -5), SEC);
    assert_eq!(
        clock::seek_ns(1, 3),
        33_333,
        "the C's integer division, rounded down"
    );
}

#[test]
fn a_seek_lands_on_the_first_frame_at_or_after_the_position() {
    assert_eq!(
        cached_seek(0),
        Some(clock::Seek {
            index: 0,
            next_ts: 40 * MS
        })
    );
    assert_eq!(
        cached_seek(40 * MS),
        Some(clock::Seek {
            index: 1,
            next_ts: 80 * MS
        })
    );
    assert_eq!(
        cached_seek(41 * MS),
        Some(clock::Seek {
            index: 2,
            next_ts: 120 * MS
        }),
        "between two frames, the later one"
    );
    assert_eq!(
        cached_seek(-SEC),
        Some(clock::Seek {
            index: 0,
            next_ts: 40 * MS
        })
    );
}

#[test]
fn a_seek_past_the_last_frame_lands_on_it() {
    let last = Some(clock::Seek {
        index: 3,
        next_ts: 160 * MS,
    });
    assert_eq!(
        cached_seek(120 * MS),
        last,
        "the last frame, due after its own duration"
    );
    assert_eq!(cached_seek(10 * SEC), last);
}

#[test]
fn a_seek_in_one_frame_or_none() {
    assert_eq!(
        clock::seek(1, |_| 5 * MS as u64, 0, 40 * MS),
        Some(clock::Seek {
            index: 0,
            next_ts: 45 * MS
        })
    );
    assert_eq!(clock::seek(0, |_| unreachable!(), 0, 40 * MS), None);
}

#[test]
fn a_seek_takes_the_first_match_in_frame_order() {
    // Timestamps need not grow; the C walks them in order.
    let frames = [30u64, 10, 50, 20];
    let seek = clock::seek(frames.len(), |i| frames[i], 15, 7);
    assert_eq!(
        seek,
        Some(clock::Seek {
            index: 0,
            next_ts: 10
        })
    );
}

#[test]
fn a_seek_reads_timestamps_as_signed() {
    // A timestamp above i64::MAX is negative to the C's (int64_t) cast.
    let frames = [u64::MAX, 100];
    let seek = clock::seek(frames.len(), |i| frames[i], 50, 7);
    assert_eq!(
        seek,
        Some(clock::Seek {
            index: 1,
            next_ts: 107
        })
    );
}

#[test]
fn the_next_cached_frame_is_due_after_the_distance_to_it() {
    assert_eq!(
        clock::next_ts(SEC, Some(80_000_000), 40_000_000, 33 * MS),
        SEC + 40 * MS
    );
    assert_eq!(
        clock::next_ts(SEC, None, 40_000_000, 33 * MS),
        SEC + 33 * MS,
        "after the last frame, its duration"
    );
    assert_eq!(
        clock::next_ts(SEC, Some(10), 20, 0),
        SEC - 10,
        "a frame before the one sent moves the clock back, as the C's"
    );
    assert_eq!(
        clock::next_ts(i64::MAX, None, 0, 1),
        i64::MIN,
        "an overflow wraps"
    );
}

#[test]
fn a_cached_timestamp_counts_from_the_start_time() {
    assert_eq!(clock::cache_ts(5_000, 2_000), 3_000);
    assert_eq!(clock::cache_ts(2_000, 2_000), 0);
    assert_eq!(clock::cache_ts(1_000, 2_000), 0, "before the start time");
    assert_eq!(
        clock::cache_ts(1_000, -2_000),
        3_000,
        "a negative start time"
    );
    assert_eq!(
        clock::cache_ts(u64::MAX, 0),
        0,
        "above i64::MAX is negative, as the C's cast"
    );
}

#[test]
fn the_duration_is_the_longer_of_the_header_and_the_measured_one() {
    assert_eq!(clock::duration(10_000_000, 0), 10_000_000);
    // A file holding more than its header says (#6702).
    assert_eq!(clock::duration(10_000_000, 12_500_000), 12_500_000);
    assert_eq!(clock::duration(0, 0), 0);
    assert_eq!(clock::duration(-5, 0), 0);
    assert_eq!(clock::duration(i64::MAX, i64::MIN), i64::MAX);
}

#[test]
fn the_header_frame_count_wins_unless_more_were_measured() {
    // The rate is not read while the header has a count.
    assert_eq!(clock::frames(300, 999_000_000, 1, 0, 0), 300);
    assert_eq!(clock::frames(300, 10_000_000, 30, 1, 301), 301);
    assert_eq!(clock::frames(300, 10_000_000, 30, 1, 299), 300);
}

#[test]
fn without_a_header_count_the_frames_are_estimated_up() {
    // 10 s at 29.97 fps: 299.7 frames.
    assert_eq!(clock::frames(0, 10_000_000, 30_000, 1001, 0), 300);
    assert_eq!(clock::frames(-1, 10_000_000, 30_000, 1001, 0), 300);
    // Exactly 10 s at 30 fps.
    assert_eq!(clock::frames(0, 10_000_000, 30, 1, 0), 300);
    // One microsecond more is one frame more.
    assert_eq!(clock::frames(0, 10_000_001, 30, 1, 0), 301);
    assert_eq!(clock::frames(0, 10_000_000, 30, 1, 400), 400);
    assert_eq!(clock::frames(0, 0, 30, 1, 0), 0);
}

#[test]
fn an_estimate_that_is_no_number_counts_as_none() {
    // A stream without an average frame rate (FFmpeg's 0/0) and one with a
    // rate of n/0: the C converts NaN or infinity to int64_t, which is
    // undefined. Here they count as 0, so the measured count stands, as it
    // does in the C on x86-64.
    assert_eq!(clock::frames(0, 10_000_000, 0, 0, 0), 0);
    assert_eq!(clock::frames(0, 10_000_000, 0, 0, 250), 250);
    assert_eq!(clock::frames(0, 10_000_000, 30, 0, 250), 250);
    assert_eq!(clock::frames(0, 10_000_000, -30, 0, 250), 250);
    assert_eq!(clock::frames(0, 0, 30, 0, 7), 7);
    // An estimate past int64_t counts as 0 too.
    assert_eq!(clock::frames(0, i64::MAX, i32::MAX, 1, 3), 3);
    assert_eq!(clock::frames(0, i64::MIN, i32::MAX, 1, 3), 3);
}

#[test]
fn a_negative_estimate_is_kept() {
    // The C keeps a negative estimate too; the measured count, never
    // negative, then wins.
    assert_eq!(clock::frames(0, -10_000_000, 30, 1, i64::MIN), -300);
    assert_eq!(clock::frames(0, -10_000_000, 30, 1, 0), 0);
}

const READY: clock::Decoder = clock::Decoder {
    eof: false,
    frame_ready: true,
};
const AT_EOF: clock::Decoder = clock::Decoder {
    eof: true,
    frame_ready: false,
};
const WAITING: clock::Decoder = clock::Decoder {
    eof: false,
    frame_ready: false,
};

#[test]
fn the_thread_starts_once_every_stream_has_a_frame_or_its_end() {
    assert!(clock::ready(Some(READY), Some(READY)));
    assert!(
        clock::ready(Some(AT_EOF), Some(READY)),
        "an ended stream does not hold the other back"
    );
    assert!(clock::ready(Some(READY), Some(AT_EOF)));
    assert!(clock::ready(Some(AT_EOF), Some(AT_EOF)));
    assert!(
        !clock::ready(Some(WAITING), Some(READY)),
        "video still decoding"
    );
    assert!(
        !clock::ready(Some(READY), Some(WAITING)),
        "audio still decoding"
    );
    assert!(clock::ready(None, Some(READY)), "audio only");
    assert!(clock::ready(Some(READY), None), "video only");
    assert!(!clock::ready(None, Some(WAITING)));
    assert!(clock::ready(None, None), "no stream waits for nothing");
}

#[test]
fn the_media_ends_once_no_stream_has_a_frame_left() {
    assert!(clock::ended(Some(false), Some(false)));
    assert!(!clock::ended(Some(true), Some(false)), "video left");
    assert!(!clock::ended(Some(false), Some(true)), "audio left");
    assert!(clock::ended(None, Some(false)), "audio only, ended");
    assert!(!clock::ended(None, Some(true)), "audio only, playing");
    assert!(clock::ended(Some(false), None), "video only, ended");
    assert!(!clock::ended(Some(true), None), "video only, playing");
    assert!(clock::ended(None, None));
}

#[test]
fn an_exact_seek_drops_the_frames_that_end_before_its_target() {
    assert!(clock::before_seek_target(true, 10 * MS, 20 * MS));
    assert!(
        clock::before_seek_target(true, 20 * MS, 20 * MS),
        "a frame that ends at the target is before it"
    );
    assert!(
        !clock::before_seek_target(true, 20 * MS + 1, 20 * MS),
        "the frame the target falls in plays"
    );
    assert!(
        !clock::before_seek_target(false, 10 * MS, 20 * MS),
        "no frame, nothing to drop"
    );
}

#[test]
fn a_preloaded_frame_after_a_seek_goes_to_the_seek_callback() {
    use clock::Preload;
    assert_eq!(clock::preload_target(true, true, false), Preload::Seek);
    assert_eq!(
        clock::preload_target(true, true, true),
        Preload::Seek,
        "also when the source asks for its preload frames"
    );
    assert_eq!(
        clock::preload_target(true, false, false),
        Preload::Frame,
        "no seek callback: the preload callback"
    );
    assert_eq!(clock::preload_target(false, true, false), Preload::Frame);
    assert_eq!(clock::preload_target(false, false, false), Preload::Frame);
    assert_eq!(
        clock::preload_target(false, true, true),
        Preload::None,
        "the source asks for its preload frames itself"
    );
    assert_eq!(clock::preload_target(true, false, true), Preload::None);
    assert_eq!(clock::preload_target(false, false, true), Preload::None);
}

#[test]
fn a_packet_without_a_pts_is_measured_at_its_dts() {
    assert_eq!(clock::packet_ts(Some(40), Some(30)), Some(40));
    assert_eq!(clock::packet_ts(None, Some(30)), Some(30));
    assert_eq!(clock::packet_ts(Some(40), None), Some(40));
    assert_eq!(
        clock::packet_ts(None, None),
        None,
        "a packet with neither is not measured"
    );
}

#[test]
fn a_video_packet_without_a_duration_lasts_one_frame() {
    // A 25 fps stream in a 1/90000 time base: 3600 ticks a frame.
    assert_eq!(clock::packet_end(9000, 3600, true, 3600), 12_600);
    assert_eq!(
        clock::packet_end(9000, 1800, true, 3600),
        10_800,
        "a duration of its own stands"
    );
    assert_eq!(clock::packet_end(9000, 0, true, 3600), 12_600);
    assert_eq!(clock::packet_end(9000, -5, true, 3600), 12_600);
    assert_eq!(
        clock::packet_end(9000, 0, true, 0),
        9000,
        "a stream without a frame rate: the packet ends where it starts"
    );
    assert_eq!(
        clock::packet_end(9000, 0, false, 3600),
        9000,
        "an audio packet does not get the frame's duration"
    );
    assert_eq!(
        clock::packet_end(9000, -5, false, 3600),
        9000,
        "no packet lasts less than 0"
    );
    assert_eq!(
        clock::packet_end(i64::MAX, 1, false, 0),
        i64::MIN,
        "wraps where the C's sum is undefined"
    );
}

#[test]
fn the_measured_duration_runs_to_the_latest_packet_end() {
    assert_eq!(clock::measured_end(None, 5), 5, "the first packet");
    assert_eq!(clock::measured_end(Some(10), 5), 10, "an earlier packet");
    assert_eq!(clock::measured_end(Some(10), 12), 12);
    assert_eq!(
        clock::measured_end(None, i64::MIN + 1),
        i64::MIN + 1,
        "any end counts for the first packet"
    );

    // The file starts at 1.4 s (an MPEG-TS start time).
    assert_eq!(
        clock::measured_duration(0, Some(11_400_000), 1_400_000),
        10_000_000
    );
    assert_eq!(
        clock::measured_duration(7, None, 1_400_000),
        7,
        "no packet: the earlier value stays"
    );
    assert_eq!(
        clock::measured_duration(7, Some(1_400_000), 1_400_000),
        7,
        "nothing after the start"
    );
    assert_eq!(clock::measured_duration(7, Some(900_000), 1_400_000), 7);
}
