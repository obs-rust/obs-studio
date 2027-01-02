//! Tier 1: the requests to the media thread (`obs_media_playback::control`),
//! what `mp_media_play()` and the other requests in `media.c.h` set and what
//! one turn of the thread takes from them.

use obs_media_playback::control::{Action, Control, Reset, Turn};

fn playing() -> Control {
    let mut c = Control::default();
    c.play(false, false);
    c
}

#[test]
fn a_play_while_stopped_starts_without_a_reset() {
    let mut c = Control::default();
    c.play(true, true);
    assert_eq!(
        c,
        Control {
            active: true,
            looping: true,
            reconnecting: true,
            ..Control::default()
        }
    );
}

#[test]
fn a_play_while_playing_restarts_the_media() {
    let mut c = playing();
    c.play(false, false);
    assert!(c.reset && c.active);
}

#[test]
fn a_play_after_an_unhandled_stop_clears_the_stop() {
    let mut c = playing();
    c.stop();
    assert!(c.stopping && c.reset && !c.active);
    c.play(false, false);
    assert!(!c.stopping, "a play that follows must not report the stop");
    assert!(c.active && c.reset);
}

#[test]
fn stop_pause_and_seek_do_nothing_while_stopped() {
    let stopped = Control {
        looping: true,
        seek_pos: 7,
        ..Control::default()
    };
    let mut c = stopped;
    c.stop();
    c.play_pause(true);
    c.play_pause(false);
    c.seek(1_000);
    assert_eq!(c, stopped);
}

#[test]
fn a_stop_while_playing_resets_and_reports() {
    let mut c = playing();
    c.stop();
    assert_eq!(
        c,
        Control {
            reset: true,
            stopping: true,
            ..Control::default()
        }
    );
}

#[test]
fn pausing_holds_and_unpausing_restarts_the_clock() {
    let mut c = playing();
    c.play_pause(true);
    assert!(c.pause && !c.reset_ts);
    c.play_pause(false);
    assert!(!c.pause && c.reset_ts);
}

#[test]
fn a_seek_is_kept_in_microseconds() {
    let mut c = playing();
    c.seek(1_500);
    assert!(c.seek);
    assert_eq!(c.seek_pos, 1_500_000);
    c.seek(-2);
    assert_eq!(c.seek_pos, -2_000);
}

#[test]
fn a_seek_past_the_range_wraps() {
    // The C multiplies in int64_t, which is undefined past the range.
    let mut c = playing();
    c.seek(i64::MAX);
    assert_eq!(c.seek_pos, i64::MAX.wrapping_mul(1_000));
}

#[test]
fn a_preload_request_and_a_kill_are_kept_while_stopped() {
    let mut c = Control::default();
    c.preload_frame();
    c.kill();
    assert!(c.preload_frame && c.kill);
}

#[test]
fn a_turn_with_nothing_asked_runs() {
    let mut c = playing();
    assert_eq!(c.take(), Turn::default());
    assert_eq!(c.take().action, Action::Run);
}

#[test]
fn a_turn_takes_every_one_shot_command_at_once() {
    let mut c = Control {
        active: true,
        stopping: true,
        looping: true,
        reconnecting: true,
        pause: true,
        reset: true,
        kill: true,
        preload_frame: true,
        reset_ts: true,
        seek: true,
        seek_pos: 42,
    };
    let turn = c.take();
    assert_eq!(
        turn,
        Turn {
            action: Action::Kill,
            preload_frame: true,
            pause: true,
            seek_pos: 42,
        }
    );
    assert_eq!(
        c,
        Control {
            active: true,
            stopping: true,
            looping: true,
            reconnecting: true,
            pause: true,
            seek_pos: 42,
            ..Control::default()
        },
        "the persistent state stays, the one-shot commands are gone"
    );
    assert_eq!(c.take().action, Action::Pause, "pause persists");
}

#[test]
fn a_turn_acts_on_the_first_command_in_order() {
    let cases = [
        (
            Control {
                kill: true,
                reset: true,
                ..Control::default()
            },
            Action::Kill,
        ),
        (
            Control {
                reset: true,
                seek: true,
                ..Control::default()
            },
            Action::Reset,
        ),
        (
            Control {
                seek: true,
                reset_ts: true,
                pause: true,
                ..Control::default()
            },
            Action::Seek,
        ),
        (
            Control {
                reset_ts: true,
                pause: true,
                ..Control::default()
            },
            Action::ResetTime,
        ),
        (
            Control {
                pause: true,
                preload_frame: true,
                ..Control::default()
            },
            Action::Pause,
        ),
        (
            Control {
                preload_frame: true,
                ..Control::default()
            },
            Action::Run,
        ),
    ];
    for (mut c, action) in cases {
        let before = c;
        assert_eq!(c.take().action, action, "{before:?}");
    }
}

#[test]
fn a_seek_turn_carries_its_position() {
    let mut c = playing();
    c.seek(250);
    let turn = c.take();
    assert_eq!(turn.action, Action::Seek);
    assert_eq!(turn.seek_pos, 250_000);
    assert!(!c.seek);
}

#[test]
fn a_reset_takes_the_pending_stop() {
    let mut c = playing();
    c.stop();
    assert_eq!(
        c.begin_reset(),
        Reset {
            stopping: true,
            active: false,
        }
    );
    assert!(!c.stopping);
    assert_eq!(c.begin_reset(), Reset::default(), "taken once");
}

#[test]
fn a_play_after_the_stop_was_taken_supersedes_it() {
    let mut c = playing();
    c.stop();
    let _ = c.begin_reset();
    assert!(!c.stop_superseded());
    c.play(false, false);
    assert!(c.stop_superseded());
}

#[test]
fn the_end_stops_playback_unless_it_loops() {
    let mut c = playing();
    assert!(!c.end());
    assert!(!c.active && c.stopping);

    let mut c = Control::default();
    c.play(true, false);
    assert!(c.end());
    assert!(c.active && !c.stopping);
}

#[test]
fn an_open_or_read_is_abandoned_on_a_kill_or_a_stop() {
    let mut c = playing();
    assert!(!c.interrupted());
    c.stop();
    assert!(c.interrupted());

    let mut c = playing();
    c.kill();
    assert!(c.interrupted());
}

/// The preload cache's thread publishes the seek frame only when the seek
/// came while paused, so the turn carries the pause it took with the seek
/// (step 4b).
#[test]
fn a_seek_turn_carries_the_pause_it_took() {
    let mut c = playing();
    c.play_pause(true);
    c.seek(5);
    let turn = c.take();
    assert_eq!(turn.action, Action::Seek);
    assert!(turn.pause, "a seek while paused");

    c.play_pause(false);
    c.seek(6);
    let turn = c.take();
    assert_eq!(turn.action, Action::Seek);
    assert!(!turn.pause, "a seek while playing");
}
