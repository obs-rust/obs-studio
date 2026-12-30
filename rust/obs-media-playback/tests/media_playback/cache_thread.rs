//! Tier 1: the loop of the preload cache's thread
//! (`obs_media_playback::cache_thread`) against a scripted cache that
//! records every step the loop calls. Each case gives the answers of the
//! steps in order; a step whose answers ran out gives its default, and the
//! turns end with a kill.

use std::collections::VecDeque;

use core::ffi::c_void;

use obs_media_playback::cache_thread::{CacheHost, Facts, State, run};
use obs_media_playback::control::{Action, Reset, Turn};
use obs_media_playback::ffi::cache_thread::MpCacheHost;

/// One step the loop called, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Decode,
    Facts,
    State,
    Wait,
    Sleep,
    Take,
    ResetTs,
    SeekTo(i64),
    SeekNextTs,
    DueNow,
    NextVideo(bool),
    NextAudio,
    SendPreloadFrame,
    ReachEnd,
    Looping,
    Hold,
    Ended,
    End,
    BeginRestart,
    Restart(i64),
    ClearPause,
    StopSuperseded,
    ReportStop,
    Advance,
}

/// A cache that answers from its script and records the calls.
#[derive(Clone, Debug, Default)]
pub(crate) struct Script {
    pub decode_fails: bool,
    pub facts: Facts,
    pub states: VecDeque<State>,
    /// `false` answers of the wait; the default is `true`.
    pub waits: VecDeque<bool>,
    pub sleeps: VecDeque<bool>,
    /// The turns; the default is a kill.
    pub turns: VecDeque<Turn>,
    pub reach_ends: VecDeque<bool>,
    pub loopings: VecDeque<bool>,
    pub endeds: VecDeque<bool>,
    pub offsets: VecDeque<i64>,
    pub resets: VecDeque<Reset>,
    pub superseded: VecDeque<bool>,
    pub log: Vec<Call>,
}

impl CacheHost for Script {
    fn decode(&mut self) -> bool {
        self.log.push(Call::Decode);
        !self.decode_fails
    }
    fn facts(&mut self) -> Facts {
        self.log.push(Call::Facts);
        self.facts
    }
    fn state(&mut self) -> State {
        self.log.push(Call::State);
        self.states.pop_front().unwrap_or_default()
    }
    fn wait(&mut self) -> bool {
        self.log.push(Call::Wait);
        self.waits.pop_front().unwrap_or(true)
    }
    fn sleep(&mut self) -> bool {
        self.log.push(Call::Sleep);
        self.sleeps.pop_front().unwrap_or(false)
    }
    fn take(&mut self) -> Turn {
        self.log.push(Call::Take);
        self.turns.pop_front().unwrap_or(Turn {
            action: Action::Kill,
            ..Turn::default()
        })
    }
    fn reset_ts(&mut self) {
        self.log.push(Call::ResetTs);
    }
    fn seek_to(&mut self, pos: i64) {
        self.log.push(Call::SeekTo(pos));
    }
    fn seek_next_ts(&mut self) {
        self.log.push(Call::SeekNextTs);
    }
    fn due_now(&mut self) {
        self.log.push(Call::DueNow);
    }
    fn next_video(&mut self, preload: bool) {
        self.log.push(Call::NextVideo(preload));
    }
    fn next_audio(&mut self) {
        self.log.push(Call::NextAudio);
    }
    fn send_preload_frame(&mut self) {
        self.log.push(Call::SendPreloadFrame);
    }
    fn reach_end(&mut self) -> bool {
        self.log.push(Call::ReachEnd);
        self.reach_ends.pop_front().unwrap_or(false)
    }
    fn looping(&mut self) -> bool {
        self.log.push(Call::Looping);
        self.loopings.pop_front().unwrap_or(false)
    }
    fn hold(&mut self) {
        self.log.push(Call::Hold);
    }
    fn ended(&mut self) -> bool {
        self.log.push(Call::Ended);
        self.endeds.pop_front().unwrap_or(false)
    }
    fn end(&mut self) {
        self.log.push(Call::End);
    }
    fn begin_restart(&mut self) -> i64 {
        self.log.push(Call::BeginRestart);
        self.offsets.pop_front().unwrap_or(0)
    }
    fn restart(&mut self, offset: i64) -> Reset {
        self.log.push(Call::Restart(offset));
        self.resets.pop_front().unwrap_or_default()
    }
    fn clear_pause(&mut self) {
        self.log.push(Call::ClearPause);
    }
    fn stop_superseded(&mut self) -> bool {
        self.log.push(Call::StopSuperseded);
        self.superseded.pop_front().unwrap_or(false)
    }
    fn report_stop(&mut self) {
        self.log.push(Call::ReportStop);
    }
    fn advance(&mut self) {
        self.log.push(Call::Advance);
    }
}

/// The script behind `opaque`.
///
/// # Safety
///
/// `o` is the `&mut Script` [`c_table`] was given, alive and used by no one
/// else during the loop.
unsafe fn script<'a>(o: *mut c_void) -> &'a mut Script {
    // SAFETY: the caller's contract.
    unsafe { &mut *o.cast::<Script>() }
}

macro_rules! trampolines {
    ($($name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void $(, $arg: $ty)*) $(-> $ret)? {
                // SAFETY: the table's opaque is the script (c_table).
                unsafe { script(o) }.$name($($arg),*)
            }
        )*
    };
}

trampolines! {
    decode() -> bool;
    facts() -> Facts;
    state() -> State;
    wait() -> bool;
    sleep() -> bool;
    take() -> Turn;
    reset_ts();
    seek_to(pos: i64);
    seek_next_ts();
    due_now();
    next_video(preload: bool);
    next_audio();
    send_preload_frame();
    reach_end() -> bool;
    looping() -> bool;
    hold();
    ended() -> bool;
    end();
    begin_restart() -> i64;
    restart(offset: i64) -> Reset;
    clear_pause();
    stop_superseded() -> bool;
    report_stop();
    advance();
}

/// `script` as the C table `cache.c.h` builds; valid while `script` is.
pub(crate) fn c_table(script: &mut Script) -> MpCacheHost {
    MpCacheHost {
        opaque: core::ptr::from_mut(script).cast(),
        decode,
        facts,
        state,
        wait,
        sleep,
        take,
        reset_ts,
        seek_to,
        seek_next_ts,
        due_now,
        next_video,
        next_audio,
        send_preload_frame,
        reach_end,
        looping,
        hold,
        ended,
        end,
        begin_restart,
        restart,
        clear_pause,
        stop_superseded,
        report_stop,
        advance,
    }
}

const VIDEO_AUDIO: Facts = Facts {
    has_video: true,
    has_audio: true,
    has_video_frames: true,
    has_seek_cb: true,
    has_preload_cb: true,
    has_stop_cb: true,
};

const PLAYING: State = State {
    active: true,
    pause: false,
};

const PAUSED: State = State {
    active: true,
    pause: true,
};

fn turn(action: Action) -> Turn {
    Turn {
        action,
        ..Turn::default()
    }
}

fn played(mut s: Script) -> (bool, Vec<Call>) {
    let ok = run(&mut s);
    (ok, s.log)
}

#[test]
fn a_failed_decode_ends_the_thread_before_any_turn() {
    let (ok, log) = played(Script {
        decode_fails: true,
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log, [Call::Decode]);
}

#[test]
fn a_kill_ends_the_loop_at_once() {
    let (ok, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PLAYING].into(),
        ..Script::default()
    });
    assert!(ok);
    assert_eq!(
        log,
        [
            Call::Decode,
            Call::Facts,
            Call::State,
            Call::Sleep,
            Call::Take
        ]
    );
}

#[test]
fn a_failed_wait_while_stopped_reports_the_stop() {
    // #8275: an empty audio track leaves the cache stopped; a failed
    // semaphore ends the thread with false, and cache.c.h reports the stop.
    let (ok, log) = played(Script {
        facts: VIDEO_AUDIO,
        waits: [false].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log, [Call::Decode, Call::Facts, Call::State, Call::Wait]);
}

#[test]
fn a_paused_turn_waits_and_restarts_the_clock() {
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PAUSED].into(),
        turns: [turn(Action::Pause)].into(),
        ..Script::default()
    });
    assert_eq!(
        log,
        [
            Call::Decode,
            Call::Facts,
            Call::State,
            Call::Wait,
            Call::ResetTs,
            Call::Take,
            // the next turn: stopped, so it waits; then the kill
            Call::State,
            Call::Wait,
            Call::Take,
        ]
    );
}

#[test]
fn a_seek_while_paused_publishes_the_seek_frame_once() {
    let seek = Turn {
        action: Action::Seek,
        pause: true,
        seek_pos: 1_500_000,
        ..Turn::default()
    };
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PAUSED].into(),
        turns: [seek].into(),
        ..Script::default()
    });
    assert_eq!(
        log[5..10],
        [
            Call::Take,
            Call::SeekNextTs,
            Call::SeekTo(1_500_000),
            Call::DueNow,
            Call::NextVideo(true),
        ]
    );
    assert_eq!(
        log.iter().filter(|c| **c == Call::NextVideo(true)).count(),
        1
    );
}

#[test]
fn a_seek_while_playing_does_not_publish_the_seek_frame() {
    let seek = Turn {
        action: Action::Seek,
        seek_pos: 7,
        ..Turn::default()
    };
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PLAYING].into(),
        turns: [seek].into(),
        ..Script::default()
    });
    assert!(log.contains(&Call::SeekTo(7)));
    assert!(!log.contains(&Call::NextVideo(true)));
}

#[test]
fn a_seek_without_a_seek_callback_or_video_publishes_nothing() {
    let seek = Turn {
        action: Action::Seek,
        pause: true,
        ..Turn::default()
    };
    for facts in [
        Facts {
            has_seek_cb: false,
            ..VIDEO_AUDIO
        },
        Facts {
            has_video: false,
            ..VIDEO_AUDIO
        },
    ] {
        let (_, log) = played(Script {
            facts,
            states: [PAUSED].into(),
            turns: [seek].into(),
            ..Script::default()
        });
        assert!(!log.contains(&Call::NextVideo(true)), "{facts:?}");
    }
}

#[test]
fn a_running_turn_sends_video_and_audio_then_steps_the_clock() {
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        ..Script::default()
    });
    assert_eq!(
        log[3..12],
        [
            Call::Sleep,
            Call::Take,
            Call::NextVideo(false),
            Call::NextAudio,
            Call::ReachEnd,
            Call::Ended,
            Call::Advance,
            // the next turn
            Call::State,
            Call::Wait,
        ]
    );
}

#[test]
fn a_turn_past_its_wait_sends_nothing() {
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PLAYING].into(),
        sleeps: [true].into(),
        turns: [turn(Action::Run)].into(),
        ..Script::default()
    });
    assert_eq!(log[3..6], [Call::Sleep, Call::Take, Call::State]);
}

#[test]
fn a_preload_request_sends_the_first_frame_even_while_stopped() {
    let preload = Turn {
        action: Action::Run,
        preload_frame: true,
        ..Turn::default()
    };
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        turns: [preload].into(),
        ..Script::default()
    });
    assert_eq!(log[3..6], [Call::Wait, Call::Take, Call::SendPreloadFrame]);
    assert!(!log.contains(&Call::NextVideo(false)));

    let (_, log) = played(Script {
        facts: Facts {
            has_video_frames: false,
            ..VIDEO_AUDIO
        },
        turns: [preload].into(),
        ..Script::default()
    });
    assert!(!log.contains(&Call::SendPreloadFrame));
}

#[test]
fn the_end_without_looping_holds_the_last_frame_once() {
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PLAYING, PLAYING].into(),
        turns: [turn(Action::Run), turn(Action::Run)].into(),
        reach_ends: [true, false].into(),
        endeds: [true].into(),
        resets: [Reset {
            stopping: true,
            active: false,
        }]
        .into(),
        ..Script::default()
    });
    assert_eq!(
        log[7..11],
        [Call::ReachEnd, Call::Looping, Call::Hold, Call::State]
    );
    assert_eq!(
        log[15..],
        [
            Call::ReachEnd,
            Call::Ended,
            Call::End,
            Call::BeginRestart,
            Call::SeekTo(0),
            Call::Restart(0),
            Call::ClearPause,
            Call::NextVideo(true),
            Call::StopSuperseded,
            Call::ReportStop,
            Call::State,
            Call::Wait,
            Call::Take,
        ]
    );
}

#[test]
fn a_looping_end_does_not_hold_and_restarts() {
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        reach_ends: [true].into(),
        loopings: [true].into(),
        endeds: [true].into(),
        offsets: [42].into(),
        resets: [Reset {
            stopping: false,
            active: true,
        }]
        .into(),
        ..Script::default()
    });
    assert_eq!(
        log[7..15],
        [
            Call::ReachEnd,
            Call::Looping,
            Call::Ended,
            Call::End,
            Call::BeginRestart,
            Call::SeekTo(0),
            Call::Restart(42),
            Call::ClearPause,
        ]
    );
    assert!(!log.contains(&Call::Hold));
    assert!(!log.contains(&Call::StopSuperseded));
    assert!(!log.contains(&Call::Advance));
}

#[test]
fn audio_only_never_holds() {
    let (_, log) = played(Script {
        facts: Facts {
            has_video: false,
            ..VIDEO_AUDIO
        },
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        reach_ends: [true].into(),
        ..Script::default()
    });
    assert!(!log.contains(&Call::NextVideo(false)));
    assert!(!log.contains(&Call::Hold));
    assert!(log.contains(&Call::Advance));
}

#[test]
fn stop_and_play_on_one_tick_does_not_report_the_stop() {
    // #7000: a play after the stop was taken supersedes it.
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        turns: [turn(Action::Reset)].into(),
        resets: [Reset {
            stopping: true,
            active: true,
        }]
        .into(),
        superseded: [true].into(),
        ..Script::default()
    });
    assert!(log.contains(&Call::StopSuperseded));
    assert!(!log.contains(&Call::ReportStop));
    // playing again: no preload frame
    assert!(!log.contains(&Call::NextVideo(true)));
}

#[test]
fn a_stop_without_a_stop_callback_reports_nothing() {
    let (_, log) = played(Script {
        facts: Facts {
            has_stop_cb: false,
            has_preload_cb: false,
            ..VIDEO_AUDIO
        },
        turns: [turn(Action::Reset)].into(),
        resets: [Reset {
            stopping: true,
            active: false,
        }]
        .into(),
        ..Script::default()
    });
    assert!(log.contains(&Call::StopSuperseded));
    assert!(!log.contains(&Call::ReportStop));
    assert!(!log.contains(&Call::NextVideo(true)));
}

#[test]
fn a_reset_time_turn_restarts_the_clock_only() {
    let (_, log) = played(Script {
        facts: VIDEO_AUDIO,
        states: [PLAYING].into(),
        turns: [turn(Action::ResetTime)].into(),
        ..Script::default()
    });
    assert_eq!(
        log[3..7],
        [Call::Sleep, Call::Take, Call::ResetTs, Call::State]
    );
}

#[test]
fn the_c_table_runs_the_same_loop() {
    let mut s = Script {
        facts: VIDEO_AUDIO,
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        ..Script::default()
    };
    let mut direct = s.clone();
    let table = c_table(&mut s);
    // SAFETY: every pointer is set and `s` outlives the call.
    let ok =
        unsafe { obs_media_playback::ffi::cache_thread::mp_cache_thread_run(&raw const table) };
    assert_eq!(ok, run(&mut direct));
    assert_eq!(s.log, direct.log);
}
