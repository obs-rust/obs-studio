//! Tier 1: the loop of the media thread (`obs_media_playback::media_thread`)
//! against a scripted media that records every step the loop calls. Each
//! case gives the answers of the steps in order; a step whose answers ran out
//! gives its default, and the turns end with a kill.

use std::collections::VecDeque;

use core::ffi::c_void;

use obs_media_playback::control::{Action, Reset, Turn};
use obs_media_playback::ffi::media_thread::MpMediaHost;
use obs_media_playback::media_thread::{Facts, MediaHost, State, eof, reset, run};

/// One step the loop called, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Facts,
    State,
    Wait,
    Sleep,
    Take,
    ResetTs,
    SeekTo(i64, bool),
    SeekNextTs,
    DueNow,
    PreloadReady,
    SendPreloadFrame,
    NextVideo(bool),
    NextAudio,
    Prepare,
    Ended,
    Held,
    SetHeld(bool),
    Looping,
    Hold,
    End,
    BeginReset,
    TakeReset,
    RestartClock(bool, i64),
    ClearPause,
    StopSuperseded,
    ReportStop,
    Advance,
}

/// A media that answers from its script and records the calls.
#[derive(Clone, Debug, Default)]
pub(crate) struct Script {
    pub facts: Facts,
    pub states: VecDeque<State>,
    /// `false` answers of the wait; the default is `true`.
    pub waits: VecDeque<bool>,
    pub sleeps: VecDeque<bool>,
    /// The turns; the default is a kill.
    pub turns: VecDeque<Turn>,
    pub preload_readies: VecDeque<bool>,
    /// The default is `true`.
    pub prepares: VecDeque<bool>,
    pub endeds: VecDeque<bool>,
    pub loopings: VecDeque<bool>,
    /// The default is `true`: a last frame with a duration.
    pub holds: VecDeque<bool>,
    pub offsets: VecDeque<i64>,
    pub resets: VecDeque<Reset>,
    pub superseded: VecDeque<bool>,
    /// What `set_held` last stored, as `last_frame_held` of `media.c.h`.
    pub held: bool,
    pub log: Vec<Call>,
}

impl MediaHost for Script {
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
    fn seek_to(&mut self, pos: i64, exact: bool) {
        self.log.push(Call::SeekTo(pos, exact));
    }
    fn seek_next_ts(&mut self) {
        self.log.push(Call::SeekNextTs);
    }
    fn due_now(&mut self) {
        self.log.push(Call::DueNow);
    }
    fn preload_ready(&mut self) -> bool {
        self.log.push(Call::PreloadReady);
        self.preload_readies.pop_front().unwrap_or(false)
    }
    fn send_preload_frame(&mut self) {
        self.log.push(Call::SendPreloadFrame);
    }
    fn next_video(&mut self, preload: bool) {
        self.log.push(Call::NextVideo(preload));
    }
    fn next_audio(&mut self) {
        self.log.push(Call::NextAudio);
    }
    fn prepare(&mut self) -> bool {
        self.log.push(Call::Prepare);
        self.prepares.pop_front().unwrap_or(true)
    }
    fn ended(&mut self) -> bool {
        self.log.push(Call::Ended);
        self.endeds.pop_front().unwrap_or(false)
    }
    fn held(&mut self) -> bool {
        self.log.push(Call::Held);
        self.held
    }
    fn set_held(&mut self, held: bool) {
        self.log.push(Call::SetHeld(held));
        self.held = held;
    }
    fn looping(&mut self) -> bool {
        self.log.push(Call::Looping);
        self.loopings.pop_front().unwrap_or(false)
    }
    fn hold(&mut self) -> bool {
        self.log.push(Call::Hold);
        self.holds.pop_front().unwrap_or(true)
    }
    fn end(&mut self) {
        self.log.push(Call::End);
    }
    fn begin_reset(&mut self) -> i64 {
        self.log.push(Call::BeginReset);
        self.offsets.pop_front().unwrap_or(0)
    }
    fn take_reset(&mut self) -> Reset {
        self.log.push(Call::TakeReset);
        self.resets.pop_front().unwrap_or_default()
    }
    fn restart_clock(&mut self, active: bool, offset: i64) {
        self.log.push(Call::RestartClock(active, offset));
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
/// else during the call.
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
    facts() -> Facts;
    state() -> State;
    wait() -> bool;
    sleep() -> bool;
    take() -> Turn;
    reset_ts();
    seek_to(pos: i64, exact: bool);
    seek_next_ts();
    due_now();
    preload_ready() -> bool;
    send_preload_frame();
    next_video(preload: bool);
    next_audio();
    prepare() -> bool;
    ended() -> bool;
    held() -> bool;
    set_held(held: bool);
    looping() -> bool;
    hold() -> bool;
    end();
    begin_reset() -> i64;
    take_reset() -> Reset;
    restart_clock(active: bool, offset: i64);
    clear_pause();
    stop_superseded() -> bool;
    report_stop();
    advance();
}

/// `script` as the C table `media.c.h` builds; valid while `script` is.
pub(crate) fn c_table(script: &mut Script) -> MpMediaHost {
    MpMediaHost {
        opaque: core::ptr::from_mut(script).cast(),
        facts,
        state,
        wait,
        sleep,
        take,
        reset_ts,
        seek_to,
        seek_next_ts,
        due_now,
        preload_ready,
        send_preload_frame,
        next_video,
        next_audio,
        prepare,
        ended,
        held,
        set_held,
        looping,
        hold,
        end,
        begin_reset,
        take_reset,
        restart_clock,
        clear_pause,
        stop_superseded,
        report_stop,
        advance,
    }
}

/// A local file with video and audio and every callback, starting at 0.
const LOCAL: Facts = Facts {
    has_video: true,
    has_audio: true,
    is_local_file: true,
    has_preload_cb: true,
    has_stop_cb: true,
    start_time: 0,
};

const PLAYING: State = State {
    active: true,
    pause: false,
};

const PAUSED: State = State {
    active: true,
    pause: true,
};

/// A reset that plays on, with nothing pending.
const PLAYS_ON: Reset = Reset {
    stopping: false,
    active: true,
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

/// The steps of a reset that plays on (`active`) with no pending stop, of a
/// media starting at `start`.
fn reset_steps(start: i64, offset: i64, active: bool) -> Vec<Call> {
    vec![
        Call::BeginReset,
        Call::SeekTo(start, false),
        Call::TakeReset,
        Call::Prepare,
        Call::RestartClock(active, offset),
        Call::ClearPause,
    ]
}

/// The first reset of a playing media, its first turn's wait, and what the
/// turn took.
fn playing_start() -> Vec<Call> {
    let mut log = vec![Call::Facts];
    log.extend(reset_steps(0, 0, true));
    log.extend([Call::State, Call::Sleep, Call::Take]);
    log
}

#[test]
fn a_kill_ends_the_loop_after_the_first_reset() {
    let (ok, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PLAYING].into(),
        ..Script::default()
    });
    assert!(ok);
    assert_eq!(log, playing_start());
}

#[test]
fn failed_first_frames_end_the_thread_before_any_turn() {
    let (ok, log) = played(Script {
        facts: LOCAL,
        prepares: [false].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::BeginReset,
            Call::SeekTo(0, false),
            Call::TakeReset,
            Call::Prepare,
        ]
    );
}

#[test]
fn the_reset_seeks_to_the_start_time_and_shifts_the_clock() {
    let (_, log) = played(Script {
        facts: Facts {
            start_time: 1_400_000,
            ..LOCAL
        },
        offsets: [-33_000].into(),
        resets: [PLAYS_ON].into(),
        states: [PLAYING].into(),
        ..Script::default()
    });
    assert_eq!(log[1..7], reset_steps(1_400_000, -33_000, true)[..]);
}

#[test]
fn a_stopped_local_file_publishes_its_first_frame_after_the_reset() {
    let (_, log) = played(Script {
        facts: LOCAL,
        ..Script::default()
    });
    let mut want = vec![Call::Facts];
    want.extend(reset_steps(0, 0, false));
    want.extend([Call::NextVideo(true), Call::State, Call::Wait, Call::Take]);
    assert_eq!(log, want);
}

#[test]
fn a_stopped_network_stream_or_no_preload_callback_publishes_nothing() {
    for facts in [
        Facts {
            is_local_file: false,
            ..LOCAL
        },
        Facts {
            has_preload_cb: false,
            ..LOCAL
        },
    ] {
        let (_, log) = played(Script {
            facts,
            ..Script::default()
        });
        assert!(!log.contains(&Call::NextVideo(true)), "{facts:?}: {log:?}");
    }
}

#[test]
fn a_failed_wait_while_stopped_ends_the_thread() {
    let (ok, log) = played(Script {
        facts: LOCAL,
        waits: [false].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log[log.len() - 2..], [Call::State, Call::Wait]);
}

#[test]
fn a_paused_turn_waits_and_restarts_the_clock() {
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PAUSED].into(),
        turns: [turn(Action::Pause)].into(),
        ..Script::default()
    });
    assert_eq!(
        log[7..],
        [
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
fn a_seek_plays_exactly_from_the_start_time_plus_the_position_now() {
    // #6564: the seek frame is due at once, not at the old next frame. The
    // position is a time of the media, the demuxer counts from start_time.
    let seek = Turn {
        action: Action::Seek,
        pause: true,
        seek_pos: 1_500_000,
        ..Turn::default()
    };
    let (_, log) = played(Script {
        facts: Facts {
            start_time: 200_000,
            ..LOCAL
        },
        resets: [PLAYS_ON].into(),
        states: [PAUSED].into(),
        turns: [seek].into(),
        ..Script::default()
    });
    assert_eq!(
        log[7..],
        [
            Call::State,
            Call::Wait,
            Call::ResetTs,
            Call::Take,
            Call::SeekNextTs,
            Call::SeekTo(1_700_000, true),
            Call::DueNow,
            // the seek frame is published from inside seek_to (FFmpeg glue)
            Call::State,
            Call::Wait,
            Call::Take,
        ]
    );
}

#[test]
fn a_reset_time_turn_restarts_the_clock_only() {
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PLAYING].into(),
        turns: [turn(Action::ResetTime)].into(),
        ..Script::default()
    });
    assert_eq!(
        log[7..],
        [
            Call::State,
            Call::Sleep,
            Call::Take,
            Call::ResetTs,
            Call::State,
            Call::Wait,
            Call::Take,
        ]
    );
}

#[test]
fn a_reset_turn_resets_to_the_start() {
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON, PLAYS_ON].into(),
        states: [PLAYING, PLAYING].into(),
        turns: [turn(Action::Reset)].into(),
        ..Script::default()
    });
    let mut want = playing_start();
    want.extend(reset_steps(0, 0, true));
    want.extend([Call::State, Call::Sleep, Call::Take]);
    assert_eq!(log, want);
}

#[test]
fn a_running_turn_sends_video_and_audio_then_steps_the_clock() {
    let (ok, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        ..Script::default()
    });
    assert!(ok);
    let mut want = playing_start();
    want.extend([
        Call::NextVideo(false),
        Call::NextAudio,
        Call::Prepare,
        // not at the end: the hold is forgotten, then the end check
        Call::Ended,
        Call::SetHeld(false),
        Call::Ended,
        Call::Advance,
        Call::State,
        Call::Wait,
        Call::Take,
    ]);
    assert_eq!(log, want);
}

#[test]
fn audio_only_or_video_only_sends_only_its_stream() {
    for (facts, absent) in [
        (
            Facts {
                has_video: false,
                ..LOCAL
            },
            Call::NextVideo(false),
        ),
        (
            Facts {
                has_audio: false,
                ..LOCAL
            },
            Call::NextAudio,
        ),
    ] {
        let (_, log) = played(Script {
            facts,
            resets: [PLAYS_ON].into(),
            states: [PLAYING].into(),
            turns: [turn(Action::Run)].into(),
            ..Script::default()
        });
        assert!(!log.contains(&absent), "{facts:?}: {log:?}");
        assert!(log.contains(&Call::Advance));
    }
}

#[test]
fn failed_frames_on_a_running_turn_end_the_thread() {
    let (ok, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        prepares: [true, false].into(),
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log.last(), Some(&Call::Prepare));
}

#[test]
fn a_turn_past_its_wait_sends_nothing() {
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PLAYING].into(),
        sleeps: [true].into(),
        turns: [turn(Action::Run)].into(),
        ..Script::default()
    });
    assert_eq!(
        log[7..],
        [
            Call::State,
            Call::Sleep,
            Call::Take,
            Call::State,
            Call::Wait,
            Call::Take
        ]
    );
}

#[test]
fn a_preload_request_sends_the_built_frame_only_while_stopped() {
    let preload = Turn {
        action: Action::Run,
        preload_frame: true,
        ..Turn::default()
    };
    let (_, stopped) = played(Script {
        facts: LOCAL,
        turns: [preload].into(),
        preload_readies: [true].into(),
        ..Script::default()
    });
    assert_eq!(
        stopped[11..],
        [
            Call::PreloadReady,
            Call::SendPreloadFrame,
            Call::State,
            Call::Wait,
            Call::Take,
        ]
    );

    let (_, playing) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PLAYING].into(),
        turns: [preload].into(),
        preload_readies: [true].into(),
        sleeps: [true].into(),
        ..Script::default()
    });
    assert_eq!(playing[10], Call::PreloadReady);
    assert!(!playing.contains(&Call::SendPreloadFrame));

    // no frame was built yet
    let (_, none) = played(Script {
        facts: LOCAL,
        turns: [preload].into(),
        ..Script::default()
    });
    assert!(none.contains(&Call::PreloadReady));
    assert!(!none.contains(&Call::SendPreloadFrame));
}

#[test]
fn the_end_without_looping_holds_the_last_frame_once_then_resets() {
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PLAYING, PLAYING].into(),
        turns: [turn(Action::Run), turn(Action::Run)].into(),
        endeds: [true, true, true].into(),
        ..Script::default()
    });
    let mut want = playing_start();
    want.extend([
        Call::NextVideo(false),
        Call::NextAudio,
        Call::Prepare,
        Call::Ended,
        Call::Held,
        Call::SetHeld(true),
        Call::Looping,
        Call::Hold,
        // the next turn: held already, so the end
        Call::State,
        Call::Sleep,
        Call::Take,
        Call::NextVideo(false),
        Call::NextAudio,
        Call::Prepare,
        Call::Ended,
        Call::Held,
        Call::Ended,
        Call::End,
    ]);
    // the reset after the end, stopped now: the first frame is published
    want.extend(reset_steps(0, 0, false));
    want.extend([Call::NextVideo(true), Call::State, Call::Wait, Call::Take]);
    assert_eq!(log, want);
}

#[test]
fn a_looping_end_does_not_hold_and_resets() {
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON, PLAYS_ON].into(),
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        endeds: [true, true].into(),
        loopings: [true].into(),
        ..Script::default()
    });
    let mut want = playing_start();
    want.extend([
        Call::NextVideo(false),
        Call::NextAudio,
        Call::Prepare,
        Call::Ended,
        Call::Held,
        Call::SetHeld(true),
        Call::Looping,
        Call::Ended,
        Call::End,
    ]);
    want.extend(reset_steps(0, 0, true));
    want.extend([Call::State, Call::Wait, Call::Take]);
    assert_eq!(log, want);
}

#[test]
fn a_last_frame_without_a_duration_ends_at_once() {
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        endeds: [true, true].into(),
        holds: [false].into(),
        ..Script::default()
    });
    let hold = log.iter().position(|c| *c == Call::Hold).unwrap();
    assert_eq!(log[hold + 1..hold + 3], [Call::Ended, Call::End]);
}

#[test]
fn stop_and_play_on_one_tick_does_not_report_the_stop() {
    // #7000: a Play since the reset took the stop supersedes it.
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [Reset {
            stopping: true,
            active: true,
        }]
        .into(),
        superseded: [true].into(),
        states: [PLAYING].into(),
        ..Script::default()
    });
    assert_eq!(log[7], Call::StopSuperseded);
    assert!(!log.contains(&Call::ReportStop));
}

#[test]
fn a_pending_stop_is_reported_once_unless_there_is_no_stop_callback() {
    let stop = Reset {
        stopping: true,
        active: false,
    };
    let (_, log) = played(Script {
        facts: LOCAL,
        resets: [stop].into(),
        ..Script::default()
    });
    assert_eq!(
        log[7..10],
        [
            Call::NextVideo(true),
            Call::StopSuperseded,
            Call::ReportStop
        ]
    );

    let (_, log) = played(Script {
        facts: Facts {
            has_stop_cb: false,
            ..LOCAL
        },
        resets: [stop].into(),
        ..Script::default()
    });
    assert!(log.contains(&Call::StopSuperseded));
    assert!(!log.contains(&Call::ReportStop));
}

#[test]
fn reset_and_eof_alone_read_the_facts_first() {
    // The preload cache's decode calls them through mp_media_reset() and
    // mp_media_eof().
    let mut s = Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        ..Script::default()
    };
    assert!(reset(&mut s));
    let mut want = vec![Call::Facts];
    want.extend(reset_steps(0, 0, true));
    assert_eq!(s.log, want);

    let mut s = Script {
        facts: LOCAL,
        ..Script::default()
    };
    assert!(!eof(&mut s));
    assert_eq!(s.log, [Call::Facts, Call::Ended]);

    let mut s = Script {
        facts: LOCAL,
        endeds: [true].into(),
        resets: [PLAYS_ON].into(),
        ..Script::default()
    };
    assert!(eof(&mut s));
    let mut want = vec![Call::Facts, Call::Ended, Call::End];
    want.extend(reset_steps(0, 0, true));
    assert_eq!(s.log, want);
}

#[test]
fn a_failed_reset_inside_eof_still_reports_the_end() {
    let mut s = Script {
        facts: LOCAL,
        endeds: [true].into(),
        prepares: [false].into(),
        ..Script::default()
    };
    assert!(eof(&mut s));
    assert_eq!(s.log.last(), Some(&Call::Prepare));
}

#[test]
fn the_c_table_runs_the_same_loop() {
    let mut s = Script {
        facts: LOCAL,
        resets: [PLAYS_ON].into(),
        states: [PLAYING].into(),
        turns: [turn(Action::Run)].into(),
        ..Script::default()
    };
    let mut direct = s.clone();
    let table = c_table(&mut s);
    // SAFETY: every pointer is set and `s` outlives the call.
    let ok =
        unsafe { obs_media_playback::ffi::media_thread::mp_media_thread_run(&raw const table) };
    assert_eq!(ok, run(&mut direct));
    assert_eq!(s.log, direct.log);
    assert!(s.log.contains(&Call::Advance));
}
