//! Tier 1 for `obs_output::output_actual_stop` (#6256): the cases of
//! `test/cmocka/test_output_actual_stop.c` on a model output, plus the
//! order of every read and write and the routes after the plugin's stop
//! (#3739, #3799), and the one-stop-at-a-time guard (#6491), whose pending
//! forced stop is dropped once the stop before it finished (#6678), but not
//! while the output is still active (#6682), and the shutdown stop that
//! asks under the guard whether anything is left to stop (#7577).
use obs_output::output_actual_stop::{Output, actual_stop, shutdown_stop};
use obs_output::output_slots::MAX_OUTPUT_VIDEO_ENCODERS;

/// `OBS_OUTPUT_SUCCESS`, `OBS_OUTPUT_ERROR`, `OBS_OUTPUT_DISCONNECTED`.
const SUCCESS: i32 = 0;
const ERROR: i32 = -4;
const DISCONNECTED: i32 = -5;

/// `OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO`, `OBS_OUTPUT_ENCODED`.
const RAW: u32 = 0b11;
const ENCODED: u32 = 1 << 2;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Stopping,
    Unpause,
    ResetStopping,
    Reconnecting,
    DelayActive,
    SignalReconnectStop,
    WaitReconnectThread,
    Active,
    DataActive,
    DelayCapturing,
    DeliveredPacket,
    WaitsForVideo,
    Flags,
    HasData,
    ClearDelayActive,
    ClearDelayCapturing,
    SetStopSuccess,
    EndDataCapture,
    SignalStopping,
    /// The plugin's stop, with its timestamp and what it saw: the stopping
    /// event reset, `starting`, `delay_active`, `delay_capturing`.
    PluginStop(u64, bool, bool, bool, bool),
    SignalStop(i32),
    ClearStarting,
    HasCaptionTrack(usize),
    FreeCaptions(usize),
    ClearKeyframeTracking,
    JoinEndCapture,
}

/// The guard's steps (#6491), logged apart from `calls` so the cases of
/// the stop itself keep their exact call lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guard {
    /// `take_stop()`: waited for a running stop to end, then took the state.
    Take,
    Begin,
    Defer,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Track {
    /// Queued captions.
    queued: usize,
    /// The tail is set.
    tail: bool,
}

#[derive(Debug)]
struct Model {
    /// The stopping event is reset: a stop is in progress.
    stopping: bool,
    paused: bool,
    reconnecting: bool,
    reconnect_stop_signalled: bool,
    /// The stop waited for the reconnect thread.
    reconnect_waited: bool,
    active: bool,
    data_active: bool,
    delay_active: bool,
    delay_capturing: bool,
    delivered_packet: bool,
    /// Only the video is missing (#8296).
    waits_for_video: bool,
    flags: u32,
    data: bool,
    starting: bool,
    stop_code: i32,
    /// The code the plugin's stop leaves (0 leaves it).
    plugin_stop_code: i32,
    /// The plugin's stop ends the data capture itself.
    plugin_ends_capture: bool,
    /// The plugin's stop leaves the output active.
    plugin_keeps_active: bool,
    /// The plugin's stop signals the stopping event itself.
    plugin_signals_stopping: bool,
    tracks: [Option<Track>; MAX_OUTPUT_VIDEO_ENCODERS],
    keyframe_groups: usize,
    stop_signals: Vec<i32>,
    /// The plugin, or the end-capture thread, answers this stop (#7927).
    answered: bool,
    /// What `ask()` and `settle()` were given.
    asked: Vec<bool>,
    settled: Vec<(bool, bool)>,
    settles: usize,
    /// A reconnect was given up while this stop ran (#7880).
    dropped: bool,
    calls: Vec<Call>,
    /// `stop_running`: a stop holds the output.
    stop_running: bool,
    /// `stop_forced_pending`: a forced stop came in while one ran.
    forced_pending: bool,
    /// Another thread's forced stop comes in during the first plugin stop
    /// (it finds this one running and marks itself pending).
    forced_during_stop: bool,
    /// The stop that held the output ends between a forced stop's failed
    /// take and its mark.
    running_ends_before_mark: bool,
    /// A stop before this one left its end-capture thread running: it
    /// clears `active` and signals the stopping event when joined.
    end_capture_thread: bool,
    /// The end of a stop in progress lands right after the next look at the
    /// stopping event (#7577): it clears `active` and signals the event.
    ends_after_look: bool,
    /// The end-capture thread of a delayed stop finishes right after the
    /// next read of `active` (#7577 review): it clears `active` and signals
    /// the stopping event for the last time.
    ends_after_active_read: bool,
    /// The reconnect thread left its capture wait and is about to start the
    /// output, which first waits on the stopping event (#7577 review): the
    /// wait for it only returns while that event is signalled.
    retry_waits_on_stopping: bool,
    /// The capture of an active output ends on its end-capture thread: the
    /// end leaves it running, and an encoder error's forced stop asked for
    /// by `forced_during_stop` comes in meanwhile.
    async_end: bool,
    guard: Vec<Guard>,
}

impl Model {
    /// The C test's `setup()`: a registered encoded output, idle, with no
    /// stop in progress.
    fn new() -> Self {
        Self {
            stopping: false,
            paused: false,
            reconnecting: false,
            reconnect_stop_signalled: false,
            reconnect_waited: false,
            active: false,
            data_active: false,
            delay_active: false,
            delay_capturing: false,
            delivered_packet: false,
            waits_for_video: false,
            flags: ENCODED,
            data: true,
            starting: false,
            stop_code: SUCCESS,
            plugin_stop_code: 0,
            plugin_ends_capture: false,
            plugin_keeps_active: false,
            plugin_signals_stopping: false,
            tracks: [None; MAX_OUTPUT_VIDEO_ENCODERS],
            keyframe_groups: 0,
            stop_signals: Vec::new(),
            answered: false,
            asked: Vec::new(),
            settled: Vec::new(),
            settles: 0,
            dropped: false,
            calls: Vec::new(),
            stop_running: false,
            forced_pending: false,
            forced_during_stop: false,
            running_ends_before_mark: false,
            end_capture_thread: false,
            ends_after_look: false,
            ends_after_active_read: false,
            retry_waits_on_stopping: false,
            async_end: false,
            guard: Vec::new(),
        }
    }

    /// `install_tracks()`: the first and the last slot, two captions each.
    fn with_tracks(mut self) -> Self {
        let track = Track {
            queued: 2,
            tail: true,
        };
        self.tracks[0] = Some(track);
        self.tracks[MAX_OUTPUT_VIDEO_ENCODERS - 1] = Some(track);
        self
    }

    fn with_keyframe_groups(mut self, count: usize) -> Self {
        self.keyframe_groups = count;
        self
    }

    /// `assert_captions_freed()`.
    fn assert_captions_freed(&self) {
        for idx in [0, MAX_OUTPUT_VIDEO_ENCODERS - 1] {
            assert_eq!(
                self.tracks[idx],
                Some(Track {
                    queued: 0,
                    tail: false
                }),
                "track {idx}"
            );
        }
    }

    fn plugin_stops(&self) -> Vec<&Call> {
        self.calls
            .iter()
            .filter(|c| matches!(c, Call::PluginStop(..)))
            .collect()
    }

    fn signal_stop_now(&mut self) {
        self.stop_signals.push(self.stop_code);
    }
}

impl Output for Model {
    fn begin_stop(&mut self) -> bool {
        self.guard.push(Guard::Begin);
        !core::mem::replace(&mut self.stop_running, true)
    }
    /// A running stop ends while this waits (when it ends with a forced
    /// stop pending, that one runs on its own thread first, which the model
    /// does not run).
    fn take_stop(&mut self) {
        self.guard.push(Guard::Take);
        self.forced_pending = false;
        self.stop_running = true;
    }
    fn defer_forced_stop(&mut self) -> bool {
        self.guard.push(Guard::Defer);
        if self.running_ends_before_mark {
            self.stop_running = false;
        }
        self.forced_pending = true;
        !core::mem::replace(&mut self.stop_running, true)
    }
    fn end_stop(&mut self) -> bool {
        self.guard.push(Guard::End);
        assert!(self.stop_running, "ended a stop it did not hold");
        if core::mem::take(&mut self.forced_pending) {
            return true;
        }
        self.stop_running = false;
        false
    }
    fn stopping(&mut self) -> bool {
        self.calls.push(Call::Stopping);
        let seen = self.stopping;
        if core::mem::take(&mut self.ends_after_look) {
            self.active = false;
            self.stopping = false;
        }
        seen
    }
    fn unpause(&mut self) {
        self.calls.push(Call::Unpause);
        self.paused = false;
    }
    fn reset_stopping(&mut self) {
        self.calls.push(Call::ResetStopping);
        self.stopping = true;
    }
    fn reconnecting(&mut self) -> bool {
        self.calls.push(Call::Reconnecting);
        self.reconnecting
    }
    fn delay_active(&mut self) -> bool {
        self.calls.push(Call::DelayActive);
        self.delay_active
    }
    fn signal_reconnect_stop(&mut self) {
        self.calls.push(Call::SignalReconnectStop);
        self.reconnect_stop_signalled = true;
    }
    fn wait_reconnect_thread(&mut self) {
        self.calls.push(Call::WaitReconnectThread);
        assert!(
            !(self.retry_waits_on_stopping && self.stopping),
            "the retry waits on the stopping event this stop reset: the wait never returns"
        );
        self.reconnect_waited = true;
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        let seen = self.active;
        if core::mem::take(&mut self.ends_after_active_read) {
            self.end_capture_thread = false;
            self.active = false;
            self.stopping = false;
        }
        seen
    }
    fn data_active(&mut self) -> bool {
        self.calls.push(Call::DataActive);
        self.data_active
    }
    fn delay_capturing(&mut self) -> bool {
        self.calls.push(Call::DelayCapturing);
        self.delay_capturing
    }
    fn delivered_packet(&mut self) -> bool {
        self.calls.push(Call::DeliveredPacket);
        self.delivered_packet
    }
    fn waits_for_video(&mut self) -> bool {
        self.calls.push(Call::WaitsForVideo);
        self.waits_for_video
    }
    fn flags(&mut self) -> u32 {
        self.calls.push(Call::Flags);
        self.flags
    }
    fn has_data(&mut self) -> bool {
        self.calls.push(Call::HasData);
        self.data
    }
    fn clear_delay_active(&mut self) {
        self.calls.push(Call::ClearDelayActive);
        self.delay_active = false;
    }
    fn clear_delay_capturing(&mut self) {
        self.calls.push(Call::ClearDelayCapturing);
        self.delay_capturing = false;
    }
    fn set_stop_success(&mut self) {
        self.calls.push(Call::SetStopSuccess);
        self.stop_code = SUCCESS;
    }
    /// The model's `obs_output_end_data_capture()`: an output that is not
    /// active, or whose data is not, sends "stop", resets the code and sets
    /// the stopping event; an active one only ends its data.
    fn ask(&mut self, in_progress: bool) {
        self.asked.push(in_progress);
    }
    fn settle(&mut self, was_reconnecting: bool, ending: bool, stopping: bool) -> bool {
        self.settles += 1;
        if self.dropped {
            return true;
        }
        if !was_reconnecting {
            return false;
        }
        self.settled.push((ending, stopping));
        // The plugin that signalled the event answered.
        !ending && !self.answered && !self.plugin_signals_stopping
    }
    fn end_data_capture(&mut self) {
        self.calls.push(Call::EndDataCapture);
        self.starting = false;
        if !self.active || !self.data_active {
            self.signal_stop_now();
            self.stop_code = SUCCESS;
            self.stopping = false;
        } else {
            self.data_active = false;
        }
        if self.async_end && self.active {
            self.end_capture_thread = true;
            self.ends_after_active_read = true;
            if core::mem::take(&mut self.forced_during_stop) {
                assert!(self.stop_running, "capture end outside the guard");
                self.forced_pending = true;
            }
        }
    }
    fn signal_stopping(&mut self) {
        self.calls.push(Call::SignalStopping);
        self.stopping = false;
    }
    /// The C test's `output_stop()`: marks the output inactive and may
    /// leave a stop code.
    fn plugin_stop(&mut self, ts: u64) {
        assert!(self.data, "stopped without plugin data");
        self.calls.push(Call::PluginStop(
            ts,
            self.stopping,
            self.starting,
            self.delay_active,
            self.delay_capturing,
        ));
        if core::mem::take(&mut self.forced_during_stop) {
            assert!(self.stop_running, "plugin stop outside the guard");
            self.forced_pending = true;
        }
        if self.plugin_stop_code != 0 {
            self.stop_code = self.plugin_stop_code;
        }
        if !self.plugin_keeps_active {
            self.active = false;
        }
        if self.plugin_signals_stopping {
            self.stopping = false;
        }
        if self.plugin_ends_capture {
            self.data_active = false;
        }
    }
    fn signal_stop(&mut self) {
        self.calls.push(Call::SignalStop(self.stop_code));
        self.signal_stop_now();
    }
    fn clear_starting(&mut self) {
        self.calls.push(Call::ClearStarting);
        self.starting = false;
    }
    fn has_caption_track(&mut self, idx: usize) -> bool {
        self.calls.push(Call::HasCaptionTrack(idx));
        self.tracks[idx].is_some()
    }
    fn free_captions(&mut self, idx: usize) {
        self.calls.push(Call::FreeCaptions(idx));
        let track = self.tracks[idx].as_mut().expect("freed a NULL track");
        if track.queued > 0 {
            track.queued = 0;
            track.tail = false;
        }
    }
    fn clear_keyframe_tracking(&mut self) {
        self.calls.push(Call::ClearKeyframeTracking);
        self.keyframe_groups = 0;
    }
    fn join_end_capture(&mut self) {
        self.calls.push(Call::JoinEndCapture);
        if core::mem::take(&mut self.end_capture_thread) {
            self.ends_after_active_read = false;
            self.active = false;
            self.stopping = false;
        }
    }
}

/// `unforced_stop_in_progress_changes_nothing`.
#[test]
fn unforced_stop_in_progress_changes_nothing() {
    let mut o = Model::new().with_tracks().with_keyframe_groups(3);
    o.active = true;
    o.starting = true;
    o.stopping = true;
    actual_stop(&mut o, false, 5);
    assert_eq!(o.calls, [Call::Stopping]);
    assert!(o.starting);
    assert!(o.active);
    assert!(o.stopping);
    assert_eq!(o.keyframe_groups, 3);
    for idx in [0, MAX_OUTPUT_VIDEO_ENCODERS - 1] {
        assert_eq!(
            o.tracks[idx],
            Some(Track {
                queued: 2,
                tail: true
            })
        );
    }
    assert!(o.stop_signals.is_empty());
}

/// `unforced_stop_runs_plugin_then_clears`.
#[test]
fn unforced_stop_runs_plugin_then_clears() {
    let mut o = Model::new().with_tracks().with_keyframe_groups(2);
    o.active = true;
    o.starting = true;
    o.delivered_packet = true;
    actual_stop(&mut o, false, 4242);
    assert_eq!(
        o.plugin_stops(),
        [&Call::PluginStop(4242, true, true, false, false)]
    );
    assert!(!o.starting);
    assert!(o.stopping);
    assert_eq!(o.keyframe_groups, 0);
    o.assert_captions_freed();
    assert!(o.stop_signals.is_empty());
}

/// `forced_stop_of_idle_output_runs_plugin`.
#[test]
fn forced_stop_of_idle_output_runs_plugin() {
    let mut o = Model::new().with_tracks().with_keyframe_groups(1);
    o.starting = true;
    actual_stop(&mut o, true, 0);
    assert_eq!(
        o.plugin_stops(),
        [&Call::PluginStop(0, true, true, false, false)]
    );
    assert!(!o.starting);
    assert_eq!(o.keyframe_groups, 0);
    o.assert_captions_freed();
    assert!(o.stop_signals.is_empty());
}

/// `empty_queue_keeps_tail`.
#[test]
fn empty_queue_keeps_tail() {
    let mut o = Model::new().with_tracks();
    o.tracks[0] = Some(Track {
        queued: 0,
        tail: true,
    });
    actual_stop(&mut o, true, 0);
    assert_eq!(
        o.tracks[0],
        Some(Track {
            queued: 0,
            tail: true
        })
    );
    assert_eq!(
        o.tracks[MAX_OUTPUT_VIDEO_ENCODERS - 1],
        Some(Track {
            queued: 0,
            tail: false
        })
    );
}

/// `reconnecting_stop_is_finished`.
#[test]
fn reconnecting_stop_is_finished() {
    let mut o = Model::new().with_tracks();
    o.reconnecting = true;
    o.plugin_stop_code = DISCONNECTED;
    actual_stop(&mut o, false, 7);
    assert_eq!(o.plugin_stops().len(), 1);
    assert!(matches!(o.plugin_stops()[0], Call::PluginStop(7, true, ..)));
    assert!(o.reconnect_stop_signalled);
    assert!(o.reconnect_waited);
    assert_eq!(o.stop_signals, [SUCCESS]);
    assert_eq!(o.stop_code, SUCCESS);
    assert!(!o.stopping);
    o.assert_captions_freed();
}

/// `forced_delayed_stop_not_capturing`.
#[test]
fn forced_delayed_stop_not_capturing() {
    let mut o = Model::new().with_tracks().with_keyframe_groups(2);
    o.delay_active = true;
    o.starting = true;
    o.stop_code = ERROR;
    actual_stop(&mut o, true, 0);
    assert!(o.plugin_stops().is_empty());
    assert!(!o.delay_active);
    assert!(!o.delay_capturing);
    assert_eq!(o.stop_signals, [SUCCESS]);
    assert_eq!(o.stop_code, SUCCESS);
    assert!(!o.stopping);
    assert!(!o.starting);
    assert_eq!(o.keyframe_groups, 0);
    o.assert_captions_freed();
}

/// `forced_delayed_stop_capturing_runs_plugin`.
#[test]
fn forced_delayed_stop_capturing_runs_plugin() {
    let mut o = Model::new().with_tracks();
    o.delay_active = true;
    o.delay_capturing = true;
    actual_stop(&mut o, true, 0);
    assert_eq!(
        o.plugin_stops(),
        [&Call::PluginStop(0, false, false, false, false)]
    );
    assert_eq!(o.stop_signals, [SUCCESS]);
    assert!(!o.stopping);
    o.assert_captions_freed();
}

/// `caption_frees_wait_for_track_mutex`: the plugin's stop and the
/// `starting` clear come before the first caption free, and the keyframe
/// clear after the last.
#[test]
fn caption_frees_come_after_plugin_and_starting() {
    let mut o = Model::new().with_tracks().with_keyframe_groups(2);
    o.starting = true;
    actual_stop(&mut o, true, 0);
    let at = |call: &Call| o.calls.iter().position(|c| c == call).unwrap();
    let plugin = o
        .calls
        .iter()
        .position(|c| matches!(c, Call::PluginStop(..)))
        .unwrap();
    assert!(plugin < at(&Call::ClearStarting));
    assert!(at(&Call::ClearStarting) < at(&Call::FreeCaptions(0)));
    assert!(
        at(&Call::FreeCaptions(MAX_OUTPUT_VIDEO_ENCODERS - 1)) < at(&Call::ClearKeyframeTracking)
    );
    assert_eq!(o.calls.last(), Some(&Call::ClearKeyframeTracking));
}

/// The whole call order of an unforced stop of an active, delivered,
/// encoded output with one track.
#[test]
fn call_order_of_a_plain_stop() {
    let mut o = Model::new();
    o.active = true;
    o.data_active = true;
    o.delivered_packet = true;
    o.tracks[1] = Some(Track {
        queued: 1,
        tail: true,
    });
    actual_stop(&mut o, false, 9);
    let mut want = vec![
        Call::Stopping,
        Call::Unpause,
        Call::Reconnecting,
        Call::Reconnecting,
        Call::ResetStopping,
        Call::Active,
        Call::DataActive,
        Call::DelayActive,
        Call::DelayCapturing,
        Call::DeliveredPacket,
        Call::Flags,
        Call::HasData,
        Call::HasData,
        Call::PluginStop(9, true, false, false, false),
        Call::Stopping,
        Call::Active,
        Call::DataActive,
        Call::DelayActive,
        Call::DeliveredPacket,
        Call::Flags,
        Call::ClearStarting,
    ];
    for idx in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        want.push(Call::HasCaptionTrack(idx));
        if idx == 1 {
            want.push(Call::FreeCaptions(1));
        }
    }
    want.push(Call::ClearKeyframeTracking);
    assert_eq!(o.calls, want);
}

/// A reconnect wait is told to stop and its thread waited for, whatever the
/// thread's flag says: the wait looks at it (#7653). The delay test of `was_reconnecting` reads `delay_active` only while
/// reconnecting.
#[test]
fn reconnect_thread_is_waited_for() {
    let mut o = Model::new();
    o.reconnecting = true;
    actual_stop(&mut o, false, 1);
    assert!(o.reconnect_stop_signalled);
    assert!(o.reconnect_waited);
    assert_eq!(
        &o.calls[2..7],
        [
            Call::Reconnecting,
            Call::DelayActive,
            Call::Reconnecting,
            Call::SignalReconnectStop,
            Call::WaitReconnectThread,
        ]
    );
    assert_eq!(o.calls[7], Call::ResetStopping);
}

/// A reconnect behind an active delay is not finished: `was_reconnecting`
/// needs no delay.
#[test]
fn delayed_reconnect_is_not_finished() {
    let mut o = Model::new();
    o.reconnecting = true;
    o.delay_active = true;
    o.delay_capturing = true;
    actual_stop(&mut o, false, 1);
    assert!(o.reconnect_stop_signalled);
    assert_eq!(o.plugin_stops().len(), 1);
    assert!(o.stop_signals.is_empty());
    assert!(!o.calls.contains(&Call::SignalStop(SUCCESS)));
}

/// #3739: an encoded output that never got a packet, with its data still
/// active after the plugin's stop, has its capture ended; with a packet,
/// raw, or the capture already ended by the plugin, it does not.
#[test]
fn undelivered_encoded_output_ends_capture() {
    let run = |flags: u32, delivered: bool, plugin_ends: bool| {
        let mut o = Model::new();
        o.active = true;
        o.data_active = true;
        o.flags = flags;
        o.delivered_packet = delivered;
        o.plugin_ends_capture = plugin_ends;
        actual_stop(&mut o, false, 3);
        o.calls
            .iter()
            .filter(|c| **c == Call::EndDataCapture)
            .count()
    };
    assert_eq!(run(ENCODED, false, false), 1);
    assert_eq!(run(ENCODED, true, false), 0);
    assert_eq!(run(RAW, false, false), 0);
    assert_eq!(run(ENCODED, false, true), 0);
}

/// #8296: a stop without a packet does not end the capture while only the
/// video is missing, unless it is forced. A delivered packet needs no look.
#[test]
fn stop_waits_for_the_first_video_packet() {
    let run = |force: bool, waits: bool, delivered: bool| {
        let mut o = Model::new();
        o.active = true;
        o.data_active = true;
        o.waits_for_video = waits;
        o.delivered_packet = delivered;
        actual_stop(&mut o, force, 3);
        assert_eq!(o.plugin_stops().len(), 1);
        (
            o.calls.contains(&Call::EndDataCapture),
            o.calls.contains(&Call::WaitsForVideo),
        )
    };
    assert_eq!(run(false, true, false), (false, true));
    assert_eq!(run(false, false, false), (true, true));
    assert_eq!(run(true, true, false), (true, false));
    assert_eq!(run(false, true, true), (false, false));
}

/// #3799: after the plugin's stop, a reconnect wait is finished only when
/// the plugin left the output stopping and inactive; without plugin data it
/// is finished with no plugin call.
#[test]
fn reconnect_finish_reads_the_state_the_plugin_left() {
    let run = |keeps_active: bool, signals_stopping: bool| {
        let mut o = Model::new();
        o.reconnecting = true;
        o.active = true;
        o.plugin_keeps_active = keeps_active;
        o.plugin_signals_stopping = signals_stopping;
        actual_stop(&mut o, false, 1);
        o.stop_signals
    };
    assert_eq!(run(false, false), [SUCCESS]);
    assert!(run(true, false).is_empty());
    assert!(run(false, true).is_empty());

    let mut no_data = Model::new();
    no_data.reconnecting = true;
    no_data.data = false;
    no_data.stop_code = ERROR;
    actual_stop(&mut no_data, false, 1);
    assert!(no_data.plugin_stops().is_empty());
    assert_eq!(no_data.stop_signals, [SUCCESS]);
    assert_eq!(no_data.stop_code, SUCCESS);
    assert!(!no_data.stopping);

    let mut idle = Model::new();
    idle.data = false;
    actual_stop(&mut idle, false, 1);
    assert!(idle.stop_signals.is_empty());
    assert!(idle.stopping);
}

/// #6491: every stop takes the guard first and releases it last.
#[test]
fn a_stop_takes_and_releases_the_guard() {
    let mut o = Model::new();
    o.active = true;
    actual_stop(&mut o, false, 4);
    assert_eq!(o.guard, [Guard::Begin, Guard::End]);
    assert_eq!(o.plugin_stops().len(), 1);
    assert!(!o.stop_running);
    assert!(!o.forced_pending);
}

/// #6491: an unforced stop while another runs returns before any step.
#[test]
fn unforced_stop_while_one_runs_returns() {
    let mut o = Model::new().with_tracks().with_keyframe_groups(2);
    o.active = true;
    o.stop_running = true;
    actual_stop(&mut o, false, 4);
    assert_eq!(o.guard, [Guard::Begin]);
    assert!(o.calls.is_empty());
    assert!(o.stop_running);
    assert!(!o.forced_pending);
    assert_eq!(o.keyframe_groups, 2);
}

/// #6491: a forced stop while another runs (an encoder error during a stop)
/// marks itself pending for that stop and returns before any step.
#[test]
fn forced_stop_while_one_runs_is_left_to_it() {
    let mut o = Model::new().with_tracks().with_keyframe_groups(2);
    o.active = true;
    o.stop_running = true;
    actual_stop(&mut o, true, 0);
    assert_eq!(o.guard, [Guard::Begin, Guard::Defer]);
    assert!(o.calls.is_empty());
    assert!(o.stop_running);
    assert!(o.forced_pending);
    assert_eq!(o.keyframe_groups, 2);
}

/// #6491: a forced stop that came in while a stop ran runs right after it,
/// forced with timestamp 0, and the guard is released after both.
#[test]
fn forced_stop_during_a_stop_runs_next() {
    let mut o = Model::new().with_keyframe_groups(2);
    o.active = true;
    o.data_active = true;
    o.delivered_packet = true;
    o.plugin_keeps_active = true;
    o.forced_during_stop = true;
    actual_stop(&mut o, false, 7);
    assert_eq!(o.guard, [Guard::Begin, Guard::End, Guard::End]);
    let stops: Vec<u64> = o
        .calls
        .iter()
        .filter_map(|c| match c {
            Call::PluginStop(ts, ..) => Some(*ts),
            _ => None,
        })
        .collect();
    assert_eq!(stops, [7, 0]);
    // The second stop is a whole one, after the first's last step.
    let first_end = o
        .calls
        .iter()
        .position(|c| *c == Call::ClearKeyframeTracking)
        .unwrap();
    let second_stop = o
        .calls
        .iter()
        .rposition(|c| matches!(c, Call::PluginStop(0, ..)))
        .unwrap();
    assert!(first_end < second_stop);
    assert_eq!(o.calls[first_end + 1], Call::Stopping);
    assert_eq!(o.calls.last(), Some(&Call::ClearKeyframeTracking));
    assert!(!o.stop_running);
    assert!(!o.forced_pending);
}

/// #6491: an unforced stop during a forced one is not run again.
#[test]
fn unforced_stop_is_never_deferred() {
    let mut o = Model::new();
    o.stop_running = true;
    actual_stop(&mut o, false, 3);
    assert!(!o.forced_pending);
    o.stop_running = false;
    actual_stop(&mut o, false, 3);
    assert_eq!(o.guard, [Guard::Begin, Guard::Begin, Guard::End]);
    assert_eq!(o.plugin_stops().len(), 1);
}

/// #6491: when the running stop ended between a forced stop's failed take
/// and its mark, the forced stop takes the guard and runs itself.
#[test]
fn forced_stop_runs_itself_when_the_other_ended_first() {
    let mut o = Model::new();
    o.active = true;
    // The other stop left the output stopping (waiting for a packet).
    o.stopping = true;
    o.stop_running = true;
    o.running_ends_before_mark = true;
    actual_stop(&mut o, true, 9);
    assert_eq!(
        o.guard,
        [Guard::Begin, Guard::Defer, Guard::End, Guard::End]
    );
    let stops: Vec<&Call> = o.plugin_stops();
    assert_eq!(stops.len(), 1);
    assert!(matches!(stops[0], Call::PluginStop(0, ..)));
    assert!(!o.stop_running);
    assert!(!o.forced_pending);
}

/// #6678: a forced stop that came in while a stop ran is dropped when that
/// stop finished (its plugin stop signalled the stopping event): it has
/// nothing left to end, and running it would reset the stopping event with
/// nothing to signal it again.
#[test]
fn forced_stop_after_a_finished_stop_is_dropped() {
    let mut o = Model::new().with_keyframe_groups(2);
    o.active = true;
    o.data_active = true;
    o.delivered_packet = true;
    o.plugin_signals_stopping = true;
    o.forced_during_stop = true;
    actual_stop(&mut o, false, 7);
    assert_eq!(o.guard, [Guard::Begin, Guard::End, Guard::End]);
    assert_eq!(o.plugin_stops().len(), 1);
    let resets = o
        .calls
        .iter()
        .filter(|c| **c == Call::ResetStopping)
        .count();
    assert_eq!(resets, 1);
    assert!(!o.stopping);
    assert!(o.calls.ends_with(&[Call::Stopping, Call::Active]));
    assert!(!o.stop_running);
    assert!(!o.forced_pending);
}

/// #6678: when the running stop finished between a forced stop's failed
/// take and its mark, the forced stop takes the guard and drops itself.
#[test]
fn forced_stop_drops_itself_when_the_other_finished_first() {
    let mut o = Model::new();
    o.stop_running = true;
    o.running_ends_before_mark = true;
    actual_stop(&mut o, true, 9);
    assert_eq!(
        o.guard,
        [Guard::Begin, Guard::Defer, Guard::End, Guard::End]
    );
    assert!(o.plugin_stops().is_empty());
    assert_eq!(o.calls, [Call::Stopping, Call::Active]);
    assert!(!o.stop_running);
    assert!(!o.forced_pending);
}

/// #6682: a delayed output stopped and started again within the delay keeps
/// the delay for the restart, so its stop's end of capture signals the
/// stopping event while the output is still active. A forced stop that came
/// in during that stop still runs: it ends the delay and the capture.
#[test]
fn forced_stop_after_a_stop_that_kept_the_delay_runs() {
    let mut o = Model::new().with_keyframe_groups(2);
    o.active = true;
    o.data_active = true;
    o.delay_active = true;
    o.plugin_keeps_active = true;
    o.plugin_signals_stopping = true;
    o.forced_during_stop = true;
    actual_stop(&mut o, false, 7);
    assert_eq!(o.guard, [Guard::Begin, Guard::End, Guard::End]);
    // Only the first stop calls the plugin: the delay no longer captures.
    assert_eq!(o.plugin_stops().len(), 1);
    let second = o
        .calls
        .iter()
        .position(|c| *c == Call::ClearKeyframeTracking)
        .unwrap();
    assert_eq!(
        o.calls[second + 1..second + 3],
        [Call::Stopping, Call::Active]
    );
    assert!(o.calls[second..].contains(&Call::ClearDelayActive));
    assert!(o.calls[second..].contains(&Call::EndDataCapture));
    assert!(!o.delay_active);
    assert!(!o.data_active);
    assert!(!o.stopping);
    assert!(!o.stop_running);
    assert!(!o.forced_pending);
}

/// #7577: the shutdown stop of an output with nothing left to end (a stop
/// that finished between `obs_shutdown()`'s look and the take) asks under
/// the guard and leaves the stopping event alone.
#[test]
fn shutdown_stop_of_a_stopped_output_does_nothing() {
    let mut o = Model::new().with_keyframe_groups(2);
    shutdown_stop(&mut o);
    assert_eq!(o.guard, [Guard::Take, Guard::End]);
    assert_eq!(
        o.calls,
        [
            Call::JoinEndCapture,
            Call::Stopping,
            Call::Active,
            Call::Reconnecting
        ]
    );
    assert!(!o.stopping);
    assert_eq!(o.keyframe_groups, 2);
    assert!(!o.stop_running);
}

/// #7577: an active output gets the forced stop its destroy would give it.
#[test]
fn shutdown_stop_of_an_active_output_forces_its_stop() {
    let mut o = Model::new();
    o.active = true;
    o.data_active = true;
    o.delivered_packet = true;
    shutdown_stop(&mut o);
    assert_eq!(o.guard, [Guard::Take, Guard::End]);
    assert_eq!(
        o.calls[..4],
        [
            Call::JoinEndCapture,
            Call::Stopping,
            Call::Active,
            Call::Unpause
        ]
    );
    assert!(o.calls.contains(&Call::ResetStopping));
    let stops = o.plugin_stops();
    assert_eq!(stops.len(), 1);
    assert!(matches!(stops[0], Call::PluginStop(0, ..)));
    assert!(!o.stop_running);
}

/// #7577: an output that is already stopping (a replay buffer waiting for
/// its next packet) is forced too, as its destroy would, on the one look:
/// its stopping event is already reset, so it is not reset again.
#[test]
fn shutdown_stop_of_a_stopping_output_forces_its_stop() {
    let mut o = Model::new();
    o.stopping = true;
    shutdown_stop(&mut o);
    assert_eq!(
        o.calls[..3],
        [Call::JoinEndCapture, Call::Stopping, Call::Unpause]
    );
    assert!(!o.calls.contains(&Call::ResetStopping));
    assert_eq!(o.plugin_stops().len(), 1);
    assert_eq!(o.guard, [Guard::Take, Guard::End]);
}

/// #7577 review: the end of a stop in progress (its end-capture thread,
/// which does not take `stop_state`) lands after the shutdown stop's look
/// and before the forced stop. The forced stop must not reset the event that
/// end signalled: nothing would signal it again, and the shutdown's wait on
/// it would block forever.
#[test]
fn shutdown_stop_keeps_an_end_that_lands_after_the_look() {
    let mut o = Model::new();
    o.stopping = true;
    o.active = true;
    o.ends_after_look = true;
    shutdown_stop(&mut o);
    assert!(!o.calls.contains(&Call::ResetStopping));
    assert!(!o.stopping, "the end's signal was undone");
    assert!(!o.stop_running);
}

/// #7577 review: the same end landing after a pending forced stop's look
/// (#6678) is kept too.
#[test]
fn pending_stop_keeps_an_end_that_lands_after_the_look() {
    let mut o = Model::new();
    o.stopping = true;
    o.active = true;
    o.stop_running = true;
    o.running_ends_before_mark = true;
    o.ends_after_look = true;
    actual_stop(&mut o, true, 0);
    assert_eq!(
        o.guard,
        [Guard::Begin, Guard::Defer, Guard::End, Guard::End]
    );
    assert!(!o.calls.contains(&Call::ResetStopping));
    assert!(!o.stopping, "the end's signal was undone");
    assert!(!o.stop_running);
}

/// #7577 review: a delayed output's end signals the stopping event before
/// its end-capture thread clears `active` and signals it again. The
/// shutdown stop joins that thread under the guard before it looks, so it
/// sees the end finished and leaves the event alone.
#[test]
fn shutdown_stop_joins_an_end_capture_thread_before_it_looks() {
    let mut o = Model::new();
    o.active = true;
    o.end_capture_thread = true;
    shutdown_stop(&mut o);
    assert_eq!(
        o.calls,
        [
            Call::JoinEndCapture,
            Call::Stopping,
            Call::Active,
            Call::Reconnecting
        ]
    );
    assert!(!o.stopping);
    assert!(o.plugin_stops().is_empty());
}

/// #7577: an output waiting to reconnect has its reconnect wait stopped and
/// its thread waited for.
#[test]
fn shutdown_stop_of_a_reconnecting_output_ends_the_wait() {
    let mut o = Model::new();
    o.reconnecting = true;
    shutdown_stop(&mut o);
    assert_eq!(
        o.calls[..4],
        [
            Call::JoinEndCapture,
            Call::Stopping,
            Call::Active,
            Call::Reconnecting
        ]
    );
    assert!(o.reconnect_stop_signalled);
    assert!(o.reconnect_waited);
    assert_eq!(o.stop_signals, [SUCCESS]);
    assert!(!o.stopping);
}

/// #7577 review: a shutdown stop while another stop runs waits for it to
/// end instead of leaving itself to it, then asks under the guard whether
/// anything is left (#6678) and stops what is.
#[test]
fn shutdown_stop_while_one_runs_waits_for_it() {
    let mut o = Model::new();
    o.active = true;
    o.data_active = true;
    o.delivered_packet = true;
    o.stop_running = true;
    shutdown_stop(&mut o);
    assert_eq!(o.guard, [Guard::Take, Guard::End]);
    assert_eq!(o.plugin_stops().len(), 1);
    assert!(!o.stop_running);
    assert!(!o.forced_pending);
}

/// #7577: when the stop it waited for left nothing to end, the shutdown
/// stop drops itself.
#[test]
fn shutdown_stop_after_a_stop_that_finished_does_nothing() {
    let mut o = Model::new();
    o.stop_running = true;
    shutdown_stop(&mut o);
    assert_eq!(o.guard, [Guard::Take, Guard::End]);
    assert!(o.plugin_stops().is_empty());
    assert_eq!(
        o.calls,
        [
            Call::JoinEndCapture,
            Call::Stopping,
            Call::Active,
            Call::Reconnecting
        ]
    );
    assert!(!o.stop_running);
}

/// #7577 review: a shutdown stop that comes in while another thread's
/// forced stop of a delayed output runs. That stop starts the end-capture
/// thread and signals the stopping event early, so the event reads
/// signalled while `active` is still set, and the thread then clears
/// `active` and signals for the last time right after the read of `active`.
/// The shutdown stop must not reset the event after that last signal:
/// nothing would signal it again, and shutdown's wait on it would block
/// forever. It waits for the running stop to end instead of leaving itself
/// to it, then joins the end-capture thread before it looks.
#[test]
fn shutdown_stop_during_a_delayed_forced_stop_keeps_its_end() {
    let mut o = Model::new();
    o.stop_running = true;
    o.running_ends_before_mark = true;
    o.active = true;
    o.end_capture_thread = true;
    o.ends_after_active_read = true;
    shutdown_stop(&mut o);
    assert!(!o.guard.contains(&Guard::Defer), "left to the running stop");
    assert!(!o.calls.contains(&Call::ResetStopping));
    assert!(!o.stopping, "the end's last signal was undone");
    assert!(!o.stop_running);
}

/// #7577 review: the shutdown stop's own forced stop of a delayed output
/// ends the delay: its capture ends on the end-capture thread and the
/// stopping event is signalled early, while `active` is still set. An
/// encoder error's forced stop comes in meanwhile and is pending. The
/// shutdown stop runs it after joining that thread, so the thread's last
/// signal, which lands right after a read of `active`, is not undone.
#[test]
fn shutdown_stop_joins_before_a_pending_stop_looks() {
    let mut o = Model::new();
    o.active = true;
    o.data_active = true;
    o.delay_active = true;
    o.async_end = true;
    o.forced_during_stop = true;
    shutdown_stop(&mut o);
    assert!(!o.stopping, "the pending stop undid the end's last signal");
    assert!(!o.forced_pending);
    assert_eq!(
        o.calls
            .iter()
            .filter(|c| **c == Call::JoinEndCapture)
            .count(),
        2
    );
    assert_eq!(
        o.calls
            .iter()
            .filter(|c| **c == Call::ResetStopping)
            .count(),
        1
    );
    assert!(!o.active);
    assert!(!o.stop_running);
}

/// #7577 review: a stop of an output whose reconnect thread is about to
/// start it again: that start waits on the stopping event first. The stop
/// tells the reconnect wait to stop and waits for its thread before it resets
/// the event, so the wait cannot hang on a signal the stop just cleared.
#[test]
fn forced_stop_waits_for_the_reconnect_thread_before_the_reset() {
    let mut o = Model::new();
    o.reconnecting = true;
    o.retry_waits_on_stopping = true;
    actual_stop(&mut o, true, 0);
    assert!(o.reconnect_waited);
    let at = |c: &Call| o.calls.iter().position(|x| x == c).unwrap();
    assert!(at(&Call::WaitReconnectThread) < at(&Call::ResetStopping));
}

/// #7577 review: the same reconnect handoff under the shutdown stop, after
/// its join of the end-capture thread let the retry leave its capture wait.
#[test]
fn shutdown_stop_waits_for_the_reconnect_thread_before_the_reset() {
    let mut o = Model::new();
    o.reconnecting = true;
    o.retry_waits_on_stopping = true;
    o.end_capture_thread = true;
    shutdown_stop(&mut o);
    assert!(o.reconnect_waited);
    let at = |c: &Call| o.calls.iter().position(|x| x == c).unwrap();
    assert!(at(&Call::WaitReconnectThread) < at(&Call::ResetStopping));
    assert!(!o.stopping);
}

/// #7927: a stop that found the output waiting to reconnect is settled once,
/// with what `active` was after the plugin's stop; any other stop is not.
#[test]
fn a_stop_of_a_reconnect_is_settled_once() {
    let run = |reconnecting: bool, keeps_active: bool, answered: bool| {
        let mut o = Model::new();
        o.reconnecting = reconnecting;
        o.active = true;
        o.plugin_keeps_active = keeps_active;
        o.answered = answered;
        actual_stop(&mut o, false, 1);
        assert_eq!(o.asked, [false]);
        (o.settled, o.stop_signals)
    };
    assert_eq!(
        run(true, false, false),
        (vec![(false, true)], vec![SUCCESS])
    );
    assert_eq!(run(true, true, false), (vec![(true, true)], vec![]));
    assert_eq!(run(true, false, true), (vec![(false, true)], vec![]));
    assert_eq!(run(false, true, false), (vec![], vec![]));
}

/// #7927: the end thread that finished after the stop reset the event, and
/// before it looked, signalled the event and answered nothing.
#[test]
fn a_stop_is_settled_although_the_event_is_signalled() {
    let mut o = Model::new();
    o.reconnecting = true;
    o.active = true;
    o.plugin_keeps_active = true;
    o.plugin_signals_stopping = true;
    actual_stop(&mut o, false, 1);
    assert_eq!(o.settled, [(true, false)]);
}

/// #7927: a stop beside one that has not ended says so.
#[test]
fn a_stop_beside_a_running_one_asks_for_the_same_answer() {
    let mut o = Model::new();
    o.active = true;
    o.stopping = true;
    o.reconnecting = true;
    actual_stop(&mut o, true, 1);
    assert_eq!(o.asked, [true]);
}

/// #7880: every stop that asks settles, once, whether or not it calls the
/// plugin, and finishes a reconnect that was given up while it ran.
#[test]
fn every_stop_settles_once() {
    for bits in 0..16 {
        let [data, reconnecting, force, dropped] = [1, 2, 4, 8].map(|bit| bits & bit != 0);
        let mut o = Model::new();
        o.active = true;
        o.data = data;
        o.reconnecting = reconnecting;
        o.dropped = dropped;
        actual_stop(&mut o, force, 1);
        assert_eq!((o.asked.len(), o.settles), (1, 1));
        if dropped {
            assert_eq!(o.stop_signals, [SUCCESS]);
        }
    }
}
