//! Tier 1 for `obs_output::output_actual_start` (#6252, #8092): the cases of
//! `test/cmocka/test_output_actual_start.c` on a model output, plus the
//! order of every read and write and the checked start's gate.
use obs_output::output_actual_start::{Output, actual_start, actual_start_checked};
use obs_output::output_slots::MAX_OUTPUT_VIDEO_ENCODERS;

/// `OBS_OUTPUT_ERROR`.
const ERROR: i32 = -4;

/// The drawn and lagged frame counts the model's video reports.
const DRAWN: u32 = 120;
const LAGGED: u32 = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    WaitStopping,
    ClearStopCode,
    HasLastError,
    FreeLastError,
    ResetLock,
    SetStarting(bool),
    HasData,
    /// The plugin's start, with what it saw: the stop code, whether a last
    /// error was still set, and `starting`.
    PluginStart(i32, bool, bool),
    TakeFrameBaseline,
    DelayRestartRefs,
    DropRestartRef,
    HasCaptionTrack(usize),
    ResetCaptionTrack(usize),
    Starting,
    DelayActive,
    WarnAlreadyStarting,
    ResetUnlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Track {
    /// `caption_timestamp`, in whole units.
    timestamp: u32,
    /// Bytes in `caption_data`.
    queued: usize,
    /// `last_caption_timestamp`, which the start keeps.
    last_timestamp: u32,
}

struct Model {
    stop_code: i32,
    last_error: bool,
    starting: bool,
    delay_active: bool,
    data: bool,
    start_succeeds: bool,
    drawn: u32,
    lagged: u32,
    refs: i64,
    tracks: [Option<Track>; MAX_OUTPUT_VIDEO_ENCODERS],
    /// The stop before the start is over (#7927).
    waited: bool,
    forgot: bool,
    reset_locked: bool,
    calls: Vec<Call>,
}

impl Model {
    /// A registered output with plugin data and an old error, after a stop.
    fn new() -> Self {
        Self {
            stop_code: ERROR,
            last_error: true,
            starting: false,
            delay_active: false,
            data: true,
            start_succeeds: true,
            drawn: 3,
            lagged: 1,
            refs: 0,
            tracks: [None; MAX_OUTPUT_VIDEO_ENCODERS],
            waited: false,
            forgot: false,
            reset_locked: false,
            calls: Vec::new(),
        }
    }

    fn with_tracks(mut self) -> Self {
        let track = Track {
            timestamp: 9,
            queued: 32,
            last_timestamp: 5,
        };
        self.tracks[0] = Some(track);
        self.tracks[MAX_OUTPUT_VIDEO_ENCODERS - 1] = Some(track);
        self
    }
}

impl Output for Model {
    fn wait_stopping(&mut self) {
        self.calls.push(Call::WaitStopping);
        self.waited = true;
    }
    fn forget_stop(&mut self) {
        assert!(self.waited, "forgot a stop that has not ended");
        self.forgot = true;
    }
    fn clear_stop_code(&mut self) {
        self.calls.push(Call::ClearStopCode);
        self.stop_code = 0;
    }
    fn has_last_error(&mut self) -> bool {
        self.calls.push(Call::HasLastError);
        self.last_error
    }
    fn free_last_error(&mut self) {
        self.calls.push(Call::FreeLastError);
        assert!(self.last_error, "freed a NULL last error");
        self.last_error = false;
    }
    fn reset_lock(&mut self) {
        assert!(!self.reset_locked, "nested reset lock");
        self.reset_locked = true;
        self.calls.push(Call::ResetLock);
    }
    fn reset_unlock(&mut self) {
        assert!(self.reset_locked, "reset unlock without the lock");
        self.reset_locked = false;
        self.calls.push(Call::ResetUnlock);
    }
    fn starting(&mut self) -> bool {
        assert!(self.reset_locked, "starting gate read outside admission");
        self.calls.push(Call::Starting);
        self.starting
    }
    fn delay_active(&mut self) -> bool {
        assert!(self.reset_locked, "delay_active read outside admission");
        self.calls.push(Call::DelayActive);
        self.delay_active
    }
    fn warn_already_starting(&mut self) {
        self.calls.push(Call::WarnAlreadyStarting);
    }
    fn set_starting(&mut self, starting: bool) {
        assert!(self.reset_locked, "starting published outside the lock");
        self.calls.push(Call::SetStarting(starting));
        self.starting = starting;
    }
    fn has_data(&mut self) -> bool {
        self.calls.push(Call::HasData);
        self.data
    }
    fn plugin_start(&mut self) -> bool {
        assert!(self.data, "started without plugin data");
        assert!(!self.reset_locked, "plugin start ran under the reset lock");
        self.calls.push(Call::PluginStart(
            self.stop_code,
            self.last_error,
            self.starting,
        ));
        self.start_succeeds
    }
    fn take_frame_baseline(&mut self) {
        assert!(self.reset_locked, "baseline taken outside publication");
        self.calls.push(Call::TakeFrameBaseline);
        self.drawn = DRAWN;
        self.lagged = LAGGED;
    }
    fn delay_restart_refs(&mut self) -> i64 {
        assert!(!self.reset_locked, "restart refs read under reset lock");
        self.calls.push(Call::DelayRestartRefs);
        self.refs
    }
    fn drop_restart_ref(&mut self) {
        assert!(!self.reset_locked, "restart ref dropped under reset lock");
        self.calls.push(Call::DropRestartRef);
        self.refs -= 1;
    }
    fn has_caption_track(&mut self, idx: usize) -> bool {
        assert!(!self.reset_locked, "caption read under reset lock");
        self.calls.push(Call::HasCaptionTrack(idx));
        self.tracks[idx].is_some()
    }
    fn reset_caption_track(&mut self, idx: usize) {
        assert!(!self.reset_locked, "caption reset under reset lock");
        self.calls.push(Call::ResetCaptionTrack(idx));
        let track = self.tracks[idx].as_mut().expect("reset a missing track");
        track.timestamp = 0;
        track.queued = 0;
    }
}

/// The calls of a start with no last error, no restart reference and no
/// caption track.
fn plain_calls(success: bool) -> Vec<Call> {
    let mut calls = vec![
        Call::WaitStopping,
        Call::ClearStopCode,
        Call::HasLastError,
        Call::ResetLock,
        Call::SetStarting(true),
        Call::ResetUnlock,
        Call::HasData,
        Call::PluginStart(0, false, true),
        Call::ResetLock,
    ];
    if success {
        calls.push(Call::TakeFrameBaseline);
    } else {
        calls.push(Call::SetStarting(false));
    }
    calls.push(Call::ResetUnlock);
    calls.push(Call::DelayRestartRefs);
    calls.extend((0..MAX_OUTPUT_VIDEO_ENCODERS).map(Call::HasCaptionTrack));
    calls
}

#[test]
fn clears_then_marks_starting_before_plugin() {
    let mut output = Model::new();
    assert!(actual_start(&mut output));
    assert_eq!(
        output.calls[..9],
        [
            Call::WaitStopping,
            Call::ClearStopCode,
            Call::HasLastError,
            Call::FreeLastError,
            Call::ResetLock,
            Call::SetStarting(true),
            Call::ResetUnlock,
            Call::HasData,
            Call::PluginStart(0, false, true),
        ]
    );
    assert_eq!(output.stop_code, 0);
    assert!(!output.last_error);
    assert!(output.starting);
}

#[test]
fn failed_start_clears_starting() {
    let mut output = Model::new();
    output.start_succeeds = false;
    assert!(!actual_start(&mut output));
    assert!(!output.starting);
    assert_eq!(output.stop_code, 0);
    assert!(!output.last_error);
}

#[test]
fn successful_start_takes_frame_baseline() {
    let mut output = Model::new();
    assert!(actual_start(&mut output));
    assert_eq!((output.drawn, output.lagged), (DRAWN, LAGGED));
}

#[test]
fn failed_start_keeps_frame_baseline() {
    let mut output = Model::new();
    output.start_succeeds = false;
    assert!(!actual_start(&mut output));
    assert_eq!((output.drawn, output.lagged), (3, 1));
    assert!(!output.calls.contains(&Call::TakeFrameBaseline));
}

#[test]
fn no_plugin_data_fails_without_calling_the_plugin() {
    let mut output = Model::new();
    output.last_error = false;
    output.data = false;
    assert!(!actual_start(&mut output));
    let mut expected = plain_calls(false);
    expected.retain(|call| !matches!(call, Call::PluginStart(..)));
    assert_eq!(output.calls, expected);
    assert!(!output.starting);
}

#[test]
fn drops_one_restart_reference() {
    for success in [true, false] {
        for (before, after) in [(2, 1), (1, 0), (0, 0), (-1, -2)] {
            let mut output = Model::new();
            output.start_succeeds = success;
            output.refs = before;
            assert_eq!(actual_start(&mut output), success);
            assert_eq!(output.refs, after, "{before} on success {success}");
            let drops = output
                .calls
                .iter()
                .filter(|call| **call == Call::DropRestartRef)
                .count();
            assert_eq!(drops, usize::from(before != 0));
        }
    }
}

#[test]
fn empties_caption_tracks() {
    for success in [true, false] {
        let mut output = Model::new().with_tracks();
        output.start_succeeds = success;
        assert_eq!(actual_start(&mut output), success);
        for (idx, track) in output.tracks.iter().enumerate() {
            match track {
                Some(track) => assert_eq!(
                    *track,
                    Track {
                        timestamp: 0,
                        queued: 0,
                        last_timestamp: 5
                    },
                    "track {idx}"
                ),
                None => assert!(idx != 0 && idx != MAX_OUTPUT_VIDEO_ENCODERS - 1),
            }
        }
    }
}

#[test]
fn plain_start_order() {
    for success in [true, false] {
        let mut output = Model::new();
        output.last_error = false;
        output.start_succeeds = success;
        assert_eq!(actual_start(&mut output), success);
        assert_eq!(output.calls, plain_calls(success));
    }
}

/// The reference drop comes after the plugin's start and the baseline,
/// and the caption reset after the drop, slot by slot.
#[test]
fn full_start_order() {
    let mut output = Model::new().with_tracks();
    output.refs = 1;
    assert!(actual_start(&mut output));
    let mut expected = vec![
        Call::WaitStopping,
        Call::ClearStopCode,
        Call::HasLastError,
        Call::FreeLastError,
        Call::ResetLock,
        Call::SetStarting(true),
        Call::ResetUnlock,
        Call::HasData,
        Call::PluginStart(0, false, true),
        Call::ResetLock,
        Call::TakeFrameBaseline,
        Call::ResetUnlock,
        Call::DelayRestartRefs,
        Call::DropRestartRef,
    ];
    for idx in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        expected.push(Call::HasCaptionTrack(idx));
        if idx == 0 || idx == MAX_OUTPUT_VIDEO_ENCODERS - 1 {
            expected.push(Call::ResetCaptionTrack(idx));
        }
    }
    assert_eq!(output.calls, expected);
}

/// #7927: a start is not answered with the stop before it, which it forgets
/// once that stop ended.
#[test]
fn a_start_forgets_the_stop_before_it() {
    let mut o = Model::new();
    actual_start(&mut o);
    assert!(o.forgot);
}

#[test]
fn checked_start_refuses_under_lock_without_changing_the_output() {
    let mut output = Model::new().with_tracks();
    output.starting = true;
    output.refs = 2;
    assert!(!actual_start_checked(&mut output));
    assert_eq!(
        output.calls,
        [
            Call::WaitStopping,
            Call::ResetLock,
            Call::Starting,
            Call::DelayActive,
            Call::WarnAlreadyStarting,
            Call::ResetUnlock,
        ]
    );
    assert_eq!(output.stop_code, ERROR);
    assert!(output.last_error);
    assert!(output.starting);
    assert_eq!(output.refs, 2);
    assert_eq!((output.drawn, output.lagged), (3, 1));
    assert!(!output.forgot);
    assert!(!output.calls.contains(&Call::FreeLastError));
    assert!(!output.calls.contains(&Call::PluginStart(0, false, true)));
    assert!(
        !output
            .calls
            .iter()
            .any(|call| matches!(call, Call::ResetCaptionTrack(_)))
    );
}

#[test]
fn checked_start_holds_the_lock_for_admission_and_outcome() {
    for success in [true, false] {
        let mut output = Model::new();
        output.last_error = false;
        output.start_succeeds = success;
        assert_eq!(actual_start_checked(&mut output), success);
        let mut expected = vec![
            Call::WaitStopping,
            Call::ResetLock,
            Call::Starting,
            Call::ClearStopCode,
            Call::HasLastError,
            Call::SetStarting(true),
            Call::ResetUnlock,
            Call::HasData,
            Call::PluginStart(0, false, true),
            Call::ResetLock,
        ];
        if success {
            expected.push(Call::TakeFrameBaseline);
        } else {
            expected.push(Call::SetStarting(false));
        }
        expected.push(Call::ResetUnlock);
        expected.push(Call::DelayRestartRefs);
        expected.extend((0..MAX_OUTPUT_VIDEO_ENCODERS).map(Call::HasCaptionTrack));
        assert_eq!(output.calls, expected);
        assert!(output.forgot);
    }
}

#[test]
fn checked_start_allows_a_starting_delayed_output() {
    let mut output = Model::new();
    output.starting = true;
    output.delay_active = true;
    assert!(actual_start_checked(&mut output));
    assert_eq!(
        output.calls[..7],
        [
            Call::WaitStopping,
            Call::ResetLock,
            Call::Starting,
            Call::DelayActive,
            Call::ClearStopCode,
            Call::HasLastError,
            Call::FreeLastError,
        ]
    );
    assert_eq!(
        &output.calls[7..15],
        [
            Call::SetStarting(true),
            Call::ResetUnlock,
            Call::HasData,
            Call::PluginStart(0, false, true),
            Call::ResetLock,
            Call::TakeFrameBaseline,
            Call::ResetUnlock,
            Call::DelayRestartRefs,
        ]
    );
}
