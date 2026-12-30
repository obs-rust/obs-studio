//! Tier 1: the playback cursor of the preload cache's thread
//! (`obs_media_playback::cursor`, `cursor.h`), on cached frames given as
//! plain timestamps.

use obs_media_playback::clock::NO_FRAME;
use obs_media_playback::cursor::{Cursor, Frames, Next, Send, Stream};

/// 30 fps video: frames at 0, 33.3 and 66.7 ms.
const VIDEO: [u64; 3] = [0, 33_333_333, 66_666_667];
const FRAME: i64 = 33_333_333;
/// 20 ms audio segments.
const AUDIO: [u64; 4] = [0, 20_000_000, 40_000_000, 60_000_000];
const SEGMENT: i64 = 20_000_000;

/// Runs `body` on the given streams: `None` for one the media lacks.
fn with_frames<R>(
    video: Option<&[u64]>,
    audio: Option<&[u64]>,
    body: impl FnOnce(&Frames<'_>) -> R,
) -> R {
    let v = video.unwrap_or(&[]);
    let a = audio.unwrap_or(&[]);
    let v_ts = |i: usize| v[i];
    let a_ts = |i: usize| a[i];
    body(&Frames {
        video: Stream {
            present: video.is_some(),
            count: v.len(),
            timestamp: &v_ts,
        },
        audio: Stream {
            present: audio.is_some(),
            count: a.len(),
            timestamp: &a_ts,
        },
    })
}

/// A cursor at the start of the frames, as a restart leaves it.
fn started(f: &Frames<'_>) -> Cursor {
    let mut c = Cursor {
        final_v_duration: FRAME,
        final_a_duration: SEGMENT,
        ..Cursor::default()
    };
    c.restart(f, false, 0, 1_000);
    c
}

/// Plays every frame that is due now, as one turn of the thread does, and
/// returns the video and audio frames it sent.
fn turn(c: &mut Cursor, f: &Frames<'_>) -> (Vec<usize>, Vec<usize>) {
    let mut video = Vec::new();
    let mut audio = Vec::new();
    if f.video.present {
        let next = c.next_video(f, false, false, false, 0);
        if next.send == Send::Frame {
            video.push(next.index);
            c.video_sent(f);
        }
    }
    if f.audio.present {
        let next = c.next_audio(f, 0);
        if next.send == Send::Frame {
            audio.push(next.index);
            c.audio_sent(f);
        }
    }
    (video, audio)
}

#[test]
fn a_restart_puts_frame_0_next() {
    with_frames(Some(&VIDEO), Some(&AUDIO), |f| {
        let c = started(f);
        assert_eq!((c.cur_v_idx, c.next_v_idx), (0, 0));
        assert_eq!((c.cur_a_idx, c.next_a_idx), (0, 0));
        // #8337: frame 0's timestamps, not frame 1's.
        assert_eq!(c.next_v_ts, 0);
        assert_eq!(c.next_a_ts, 0);
        assert_eq!(c.next_pts_ns, 0);
        assert_eq!(c.start_ts, 0);
        assert_eq!(c.play_sys_ts, 1_000, "stopped: the clock starts at now");
        assert_eq!(c.next_ns, 0);
    });
}

#[test]
fn playback_sends_each_frame_once_and_ends() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        let mut sent = Vec::new();
        for _ in 0..10 {
            sent.extend(turn(&mut c, f).0);
            if c.reach_end(f) {
                break;
            }
            c.advance(f);
        }
        assert_eq!(sent, [0, 1, 2]);
        assert!(c.ended(f));
        assert_eq!(c.cur_v_idx, VIDEO.len());
        assert_eq!(
            c.next_v_ts,
            VIDEO[2] as i64 + FRAME,
            "the last frame lasts its final duration"
        );
    });
}

#[test]
fn a_sent_frame_moves_the_next_timestamp_to_the_frame_after_it() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        let next = c.next_video(f, false, false, false, 0);
        assert_eq!(next.send, Send::Frame);
        assert_eq!(next.index, 0);
        c.video_sent(f);
        assert_eq!(c.next_v_idx, 1);
        assert_eq!(c.cur_v_idx, 0, "frame 0 is shown until frame 1 is sent");
        assert_eq!(c.next_v_ts, VIDEO[1] as i64);
    });
}

#[test]
fn a_frame_that_is_not_due_is_not_sent() {
    with_frames(Some(&VIDEO), Some(&AUDIO), |f| {
        let mut c = started(f);
        c.next_v_ts = 10 * FRAME;
        c.next_a_ts = 10 * SEGMENT;
        c.next_pts_ns = 0;
        assert_eq!(c.next_video(f, false, false, false, 0).send, Send::None);
        assert_eq!(c.next_audio(f, 0), Next::default());
        assert_eq!((c.next_v_idx, c.next_a_idx), (0, 0));
    });
}

#[test]
fn the_sent_timestamp_counts_from_the_playback_start() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        c.base_ts = 5_000;
        c.start_ts = 0;
        c.play_sys_ts = 2_000_000;
        let next = c.next_video(f, false, false, false, 1_000_000);
        // base_ts + pts - start_ts + play_sys_ts - base_sys_ts
        assert_eq!(next.timestamp, 5_000 + 2_000_000 - 1_000_000);
    });
}

#[test]
fn a_seek_lands_on_the_first_frame_at_or_after_it() {
    with_frames(Some(&VIDEO), Some(&AUDIO), |f| {
        let mut c = started(f);
        // 40 ms of the media at 100 %: video frame 2 (66.7 ms), audio 2.
        assert!(c.seek(f, 40_000, 100_000, 100));
        assert_eq!((c.cur_v_idx, c.next_v_idx), (2, 2));
        assert_eq!((c.cur_a_idx, c.next_a_idx), (2, 2));
        assert_eq!(c.next_v_ts, VIDEO[2] as i64 + FRAME);
        assert_eq!(c.next_a_ts, AUDIO[3] as i64);
    });
}

#[test]
fn a_seek_scales_by_the_speed() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        // 20 ms at 50 %: 40 ms of the decoded frames, frame 2.
        assert!(c.seek(f, 20_000, 100_000, 50));
        assert_eq!(c.next_v_idx, 2);
    });
}

#[test]
fn a_seek_past_the_end_changes_nothing() {
    with_frames(Some(&VIDEO), Some(&AUDIO), |f| {
        let mut c = started(f);
        turn(&mut c, f);
        let before = c;
        assert!(!c.seek(f, 100_001, 100_000, 100));
        assert_eq!(c, before);
    });
}

#[test]
fn a_seek_frame_goes_to_the_seek_callback_while_paused() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        c.seek_next_ts = true;
        assert!(c.seek(f, 34_000, 100_000, 100));
        let next = c.next_video(f, true, true, false, 0);
        assert_eq!(next.send, Send::Seek);
        assert_eq!(next.index, 2);
        assert_eq!(c.next_v_idx, 2, "a published frame is not played");

        // Without a seek callback it is a preload frame, unless the source
        // asks for those itself.
        assert_eq!(c.next_video(f, true, false, false, 0).send, Send::Preload);
        assert_eq!(c.next_video(f, true, false, true, 0).send, Send::None);
    });
}

#[test]
fn an_empty_audio_track_stays_at_its_end() {
    // #8275: the audio decoder opened, but decoded no segments.
    with_frames(Some(&VIDEO), Some(&[]), |f| {
        let mut c = started(f);
        assert_eq!(c.next_audio(f, 0), Next::default());
        let mut sent = Vec::new();
        for _ in 0..10 {
            sent.extend(turn(&mut c, f).0);
            if c.ended(f) {
                break;
            }
            c.advance(f);
        }
        assert_eq!(sent, [0, 1, 2], "the video plays to its end");
        assert_eq!((c.cur_a_idx, c.next_a_idx), (0, 0));

        let offset = c.begin_restart(f);
        assert!(c.seek(f, 0, 100_000, 100));
        c.restart(f, true, offset, 0);
        assert_eq!(c.next_v_idx, 0);
        assert!(!c.ended(f));
    });
}

#[test]
fn a_loop_keeps_the_timestamps_without_a_gap() {
    // #8337: the second pass follows the first one frame later, not two.
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        let mut stamps = Vec::new();
        for _ in 0..20 {
            let next = c.next_video(f, false, false, false, 0);
            if next.send == Send::Frame {
                stamps.push(next.timestamp);
                c.video_sent(f);
            }
            if c.ended(f) {
                if stamps.len() >= 6 {
                    break;
                }
                let offset = c.begin_restart(f);
                assert!(c.seek(f, 0, 100_000, 100));
                c.restart(f, true, offset, 0);
                continue;
            }
            c.advance(f);
        }
        assert_eq!(stamps.len(), 6);
        let steps: Vec<u64> = stamps.windows(2).map(|w| w[1] - w[0]).collect();
        let longest = *steps.iter().max().unwrap();
        assert!(
            longest <= FRAME as u64 + 1,
            "a step of {longest} ns in {stamps:?}"
        );
    });
}

#[test]
fn a_restart_while_playing_keeps_the_clock() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        c.next_ns = 500;
        c.play_sys_ts = 7;
        c.next_pts_ns = 0;
        c.next_v_ts = 2 * FRAME;
        let offset = c.begin_restart(f);
        assert_eq!(offset, 2 * FRAME);
        assert_eq!(c.base_ts, 2 * FRAME, "the pass so far goes into base_ts");
        c.restart(f, true, offset, 99);
        assert_eq!(c.play_sys_ts, 7, "a started clock keeps its start");
        assert_eq!(c.next_ns, 500 + 2 * FRAME as u64);
    });
}

#[test]
fn begin_restart_clears_the_end_and_the_seek() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        c.eof = true;
        c.seek_next_ts = true;
        c.begin_restart(f);
        assert!(!c.eof);
        assert!(!c.seek_next_ts);
    });
}

#[test]
fn reset_ts_restarts_the_clock_at_the_position() {
    with_frames(Some(&VIDEO), Some(&AUDIO), |f| {
        let mut c = started(f);
        turn(&mut c, f);
        c.next_ns = 123;
        c.reset_ts(f, 4_000);
        assert_eq!(c.base_ts, VIDEO[1] as i64, "the later next frame");
        assert_eq!(c.play_sys_ts, 4_000);
        assert_eq!(c.start_ts, AUDIO[1] as i64, "the earliest next frame");
        assert_eq!(c.next_pts_ns, c.start_ts);
        assert_eq!(c.next_ns, 0);
    });
}

#[test]
fn advance_moves_the_clock_to_the_next_frames() {
    with_frames(Some(&VIDEO), Some(&AUDIO), |f| {
        let mut c = started(f);
        turn(&mut c, f);
        c.next_ns = 1_000;
        c.advance(f);
        assert_eq!(c.next_pts_ns, SEGMENT);
        assert_eq!(c.next_ns, 1_000 + SEGMENT as u64);

        // Right after a seek the clock does not move.
        c.seek_next_ts = true;
        turn(&mut c, f);
        c.advance(f);
        assert_eq!(c.next_ns, 1_000 + SEGMENT as u64);
        assert!(!c.seek_next_ts);
    });
}

#[test]
fn without_frames_left_the_next_time_is_none() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        c.cur_v_idx = VIDEO.len();
        c.next_v_idx = VIDEO.len();
        c.advance(f);
        assert_eq!(c.next_pts_ns, NO_FRAME);
    });
}

#[test]
fn the_end_is_reached_once() {
    with_frames(Some(&VIDEO), None, |f| {
        let mut c = started(f);
        assert!(!c.reach_end(f));
        c.cur_v_idx = VIDEO.len();
        c.next_v_idx = VIDEO.len();
        assert!(c.reach_end(f));
        assert!(c.last_frame_held);
        assert!(!c.reach_end(f), "only the first turn at the end");
        // A seek back leaves the end: the next end holds again.
        assert!(c.seek(f, 0, 100_000, 100));
        assert!(!c.reach_end(f));
        assert!(!c.last_frame_held);
    });
}

#[test]
fn hold_waits_one_video_interval_and_two_output_frames() {
    let mut c = Cursor {
        final_v_duration: FRAME,
        next_ns: 1_000,
        ..Cursor::default()
    };
    c.hold(16_666_667);
    assert_eq!(c.next_ns, 1_000 + FRAME as u64 + 2 * 16_666_667);
}

#[test]
fn a_media_without_a_stream_has_ended() {
    with_frames(None, None, |f| {
        let c = started(f);
        assert!(c.ended(f));
    });
}
