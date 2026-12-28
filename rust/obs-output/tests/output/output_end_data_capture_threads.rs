//! Tier 1 (#6862): `end_data_capture_thread()`,
//! `shutdown_unstarted_encoders()` and `shutdown_unstarted_encoders_thread()`
//! on a recording model of their steps. An encoded output stops its video
//! then audio encoders with the callback its capture started with
//! (`process_delay` with a delay, else `interleave_packets` with video and
//! audio, else `default_encoded_callback`); a raw output stops its raw video
//! (with `default_raw_video_callback`) then raw audio; the service is
//! deactivated only with its flag and the delay cleaned up only while one
//! runs; then `active` is cleared, "deactivate" sent, `stopping_event`
//! signalled and the thread flag cleared, in that order. The shutdown visits
//! only set slots, video before audio, and its thread form clears the flag
//! after. A proptest runs any flags, delay and slots over a model of the C.
use obs_output::output_end_data_capture_threads::{
    EndCaptureThreadsFields, Track, end_data_capture_thread, shutdown_unstarted_encoders,
    shutdown_unstarted_encoders_thread,
};
use proptest::prelude::*;

const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const SERVICE: u32 = 1 << 3;

const VIDEO_SLOTS: usize = 10;
const AUDIO_SLOTS: usize = 6;

/// An encoded callback, by the function the adapter named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cb {
    ProcessDelay,
    Interleave,
    Default,
}

/// The raw video callback the adapter named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RawCb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    StopVideo(Cb),
    StopAudio(Cb),
    StopRawVideo,
    StopRawAudio,
    DeactivateService,
    CleanupDelay,
    ClearActive,
    /// "deactivate", with `active` as the handler sees it.
    SignalDeactivate {
        active: bool,
    },
    /// `stopping_event`, with `active` as the waiter sees it.
    SignalStopping {
        active: bool,
    },
    ClearEndThreadActive,
    Shutdown(Track, usize),
}

#[derive(Debug)]
struct Model {
    flags: u32,
    active_delay_ns: u64,
    video: [bool; VIDEO_SLOTS],
    audio: [bool; AUDIO_SLOTS],
    active: bool,
    end_thread_active: bool,
    ops: Vec<Op>,
    /// The steps before each `finish_owed_stop()`.
    finished_after: Vec<Vec<Op>>,
    flag_reads: usize,
    delay_reads: usize,
}

impl Model {
    fn new(flags: u32, active_delay_ns: u64) -> Self {
        Self {
            flags,
            active_delay_ns,
            video: [false; VIDEO_SLOTS],
            audio: [false; AUDIO_SLOTS],
            active: true,
            end_thread_active: true,
            ops: Vec::new(),
            finished_after: Vec::new(),
            flag_reads: 0,
            delay_reads: 0,
        }
    }
    fn slots(mut self, video: u32, audio: u32) -> Self {
        for (i, s) in self.video.iter_mut().enumerate() {
            *s = video & (1 << i) != 0;
        }
        for (i, s) in self.audio.iter_mut().enumerate() {
            *s = audio & (1 << i) != 0;
        }
        self
    }
    fn assert_thread_alive(&self) {
        assert!(
            self.end_thread_active,
            "a step after the thread flag cleared"
        );
    }
}

impl EndCaptureThreadsFields for Model {
    type EncodedCallback = Cb;
    type RawVideoCallback = RawCb;
    fn flags(&mut self) -> u32 {
        self.flag_reads += 1;
        self.flags
    }
    fn active_delay_ns(&mut self) -> u64 {
        self.delay_reads += 1;
        self.active_delay_ns
    }
    fn process_delay(&mut self) -> Cb {
        Cb::ProcessDelay
    }
    fn interleave_packets(&mut self) -> Cb {
        Cb::Interleave
    }
    fn default_encoded_callback(&mut self) -> Cb {
        Cb::Default
    }
    fn stop_video_encoders(&mut self, encoded_callback: Cb) {
        self.assert_thread_alive();
        self.ops.push(Op::StopVideo(encoded_callback));
    }
    fn stop_audio_encoders(&mut self, encoded_callback: Cb) {
        self.assert_thread_alive();
        self.ops.push(Op::StopAudio(encoded_callback));
    }
    fn default_raw_video_callback(&mut self) -> RawCb {
        RawCb
    }
    fn stop_raw_video(&mut self, callback: RawCb) {
        let RawCb = callback;
        self.assert_thread_alive();
        self.ops.push(Op::StopRawVideo);
    }
    fn stop_raw_audio(&mut self) {
        self.assert_thread_alive();
        self.ops.push(Op::StopRawAudio);
    }
    fn deactivate_service(&mut self) {
        self.assert_thread_alive();
        self.ops.push(Op::DeactivateService);
    }
    fn cleanup_delay(&mut self) {
        self.assert_thread_alive();
        self.ops.push(Op::CleanupDelay);
    }
    fn clear_active(&mut self) {
        self.assert_thread_alive();
        self.active = false;
        self.ops.push(Op::ClearActive);
    }
    fn signal_deactivate(&mut self) {
        self.assert_thread_alive();
        self.ops.push(Op::SignalDeactivate {
            active: self.active,
        });
    }
    fn finish_owed_stop(&mut self) {
        self.finished_after.push(self.ops.clone());
    }
    fn signal_stopping(&mut self) {
        self.assert_thread_alive();
        self.ops.push(Op::SignalStopping {
            active: self.active,
        });
    }
    fn clear_end_thread_active(&mut self) {
        self.assert_thread_alive();
        self.end_thread_active = false;
        self.ops.push(Op::ClearEndThreadActive);
    }
    fn has_encoder(&mut self, track: Track, idx: usize) -> bool {
        match track {
            Track::Video => self.video[idx],
            Track::Audio => self.audio[idx],
        }
    }
    fn shutdown_unstarted(&mut self, track: Track, idx: usize) {
        assert!(self.has_encoder(track, idx), "shut down an empty slot");
        self.assert_thread_alive();
        self.ops.push(Op::Shutdown(track, idx));
    }
}

/// The tail every end-capture thread runs, in order.
const TAIL: [Op; 4] = [
    Op::ClearActive,
    Op::SignalDeactivate { active: false },
    Op::SignalStopping { active: false },
    Op::ClearEndThreadActive,
];

fn end(flags: u32, delay: u64) -> Model {
    let mut m = Model::new(flags, delay);
    end_data_capture_thread(&mut m);
    m
}

fn with_tail(head: &[Op]) -> Vec<Op> {
    head.iter().copied().chain(TAIL).collect()
}

#[test]
fn encoded_av_without_a_delay_interleaves() {
    let m = end(VIDEO | AUDIO | ENCODED, 0);
    assert_eq!(
        m.ops,
        with_tail(&[Op::StopVideo(Cb::Interleave), Op::StopAudio(Cb::Interleave)])
    );
    assert!(!m.active && !m.end_thread_active);
}

#[test]
fn encoded_video_only_uses_the_default_callback() {
    let m = end(VIDEO | ENCODED, 0);
    assert_eq!(m.ops, with_tail(&[Op::StopVideo(Cb::Default)]));
}

#[test]
fn encoded_audio_only_uses_the_default_callback() {
    let m = end(AUDIO | ENCODED, 0);
    assert_eq!(m.ops, with_tail(&[Op::StopAudio(Cb::Default)]));
}

#[test]
fn a_delay_stops_through_process_delay_and_is_cleaned_up() {
    for flags in [VIDEO | AUDIO | ENCODED, VIDEO | ENCODED, AUDIO | ENCODED] {
        let m = end(flags, 1);
        let mut head = Vec::new();
        if flags & VIDEO != 0 {
            head.push(Op::StopVideo(Cb::ProcessDelay));
        }
        if flags & AUDIO != 0 {
            head.push(Op::StopAudio(Cb::ProcessDelay));
        }
        head.push(Op::CleanupDelay);
        assert_eq!(m.ops, with_tail(&head), "{flags:#x}");
    }
    let m = end(VIDEO | AUDIO | ENCODED, u64::MAX);
    assert_eq!(m.ops[2], Op::CleanupDelay);
}

#[test]
fn a_raw_output_stops_raw_video_then_raw_audio() {
    let m = end(VIDEO | AUDIO, 0);
    assert_eq!(m.ops, with_tail(&[Op::StopRawVideo, Op::StopRawAudio]));
    let m = end(VIDEO, 0);
    assert_eq!(m.ops, with_tail(&[Op::StopRawVideo]));
    let m = end(AUDIO, 0);
    assert_eq!(m.ops, with_tail(&[Op::StopRawAudio]));
}

#[test]
fn a_raw_output_with_a_delay_still_cleans_it_up() {
    let m = end(VIDEO | AUDIO, 7);
    assert_eq!(
        m.ops,
        with_tail(&[Op::StopRawVideo, Op::StopRawAudio, Op::CleanupDelay])
    );
}

#[test]
fn the_service_is_deactivated_only_with_its_flag() {
    let m = end(VIDEO | AUDIO | ENCODED | SERVICE, 0);
    assert_eq!(
        m.ops,
        with_tail(&[
            Op::StopVideo(Cb::Interleave),
            Op::StopAudio(Cb::Interleave),
            Op::DeactivateService
        ])
    );
    let m = end(VIDEO | AUDIO | ENCODED | SERVICE, 3);
    assert_eq!(
        m.ops,
        with_tail(&[
            Op::StopVideo(Cb::ProcessDelay),
            Op::StopAudio(Cb::ProcessDelay),
            Op::DeactivateService,
            Op::CleanupDelay
        ])
    );
    assert!(
        !end(VIDEO | AUDIO | ENCODED, 0)
            .ops
            .contains(&Op::DeactivateService)
    );
}

#[test]
fn no_media_flags_runs_only_the_tail() {
    assert_eq!(end(0, 0).ops, TAIL);
    assert_eq!(end(ENCODED, 0).ops, TAIL);
    assert_eq!(end(SERVICE, 0).ops, with_tail(&[Op::DeactivateService]));
}

#[test]
fn active_is_cleared_before_deactivate_and_the_thread_flag_last() {
    let m = end(VIDEO | AUDIO | ENCODED | SERVICE, 1);
    let n = m.ops.len();
    assert_eq!(m.ops[n - 4..], TAIL);
    assert_eq!(m.ops.last(), Some(&Op::ClearEndThreadActive));
}

#[test]
fn the_end_thread_never_touches_the_slots() {
    let mut m = Model::new(VIDEO | AUDIO | ENCODED, 0).slots(0x3ff, 0x3f);
    end_data_capture_thread(&mut m);
    assert!(!m.ops.iter().any(|op| matches!(op, Op::Shutdown(..))));
}

#[test]
fn shutdown_visits_only_set_slots_video_first() {
    let mut m = Model::new(0, 0).slots(0x201, 0x21);
    shutdown_unstarted_encoders(&mut m);
    assert_eq!(
        m.ops,
        [
            Op::Shutdown(Track::Video, 0),
            Op::Shutdown(Track::Video, 9),
            Op::Shutdown(Track::Audio, 0),
            Op::Shutdown(Track::Audio, 5),
        ]
    );
    assert!(m.active && m.end_thread_active);
}

#[test]
fn shutdown_with_no_encoders_does_nothing() {
    let mut m = Model::new(VIDEO | AUDIO | ENCODED, 0);
    shutdown_unstarted_encoders(&mut m);
    assert!(m.ops.is_empty());
    let mut m = Model::new(0, 0);
    shutdown_unstarted_encoders_thread(&mut m);
    assert_eq!(m.ops, [Op::ClearEndThreadActive]);
}

#[test]
fn shutdown_thread_clears_its_flag_after_every_slot() {
    let mut m = Model::new(0, 0).slots(0x3ff, 0x3f);
    shutdown_unstarted_encoders_thread(&mut m);
    assert_eq!(m.ops.len(), VIDEO_SLOTS + AUDIO_SLOTS + 1);
    assert_eq!(m.ops.last(), Some(&Op::ClearEndThreadActive));
    assert!(m.active, "the shutdown thread leaves `active` alone");
    assert!(!m.end_thread_active);
}

/// A model of the C, step for step.
fn expected_end(flags: u32, delay: u64) -> Vec<Op> {
    let has_video = flags & VIDEO != 0;
    let has_audio = flags & AUDIO != 0;
    let mut ops = Vec::new();
    if flags & ENCODED != 0 {
        let cb = if delay != 0 {
            Cb::ProcessDelay
        } else if has_video && has_audio {
            Cb::Interleave
        } else {
            Cb::Default
        };
        if has_video {
            ops.push(Op::StopVideo(cb));
        }
        if has_audio {
            ops.push(Op::StopAudio(cb));
        }
    } else {
        if has_video {
            ops.push(Op::StopRawVideo);
        }
        if has_audio {
            ops.push(Op::StopRawAudio);
        }
    }
    if flags & SERVICE != 0 {
        ops.push(Op::DeactivateService);
    }
    if delay != 0 {
        ops.push(Op::CleanupDelay);
    }
    ops.extend(TAIL);
    ops
}

fn expected_shutdown(video: u32, audio: u32) -> Vec<Op> {
    let mut ops = Vec::new();
    for i in 0..VIDEO_SLOTS {
        if video & (1 << i) != 0 {
            ops.push(Op::Shutdown(Track::Video, i));
        }
    }
    for i in 0..AUDIO_SLOTS {
        if audio & (1 << i) != 0 {
            ops.push(Op::Shutdown(Track::Audio, i));
        }
    }
    ops
}

proptest! {
    #[test]
    fn end_thread_matches_a_model_of_the_c(
        flags in any::<u32>(),
        delay in prop_oneof![Just(0u64), any::<u64>()],
    ) {
        let m = end(flags, delay);
        prop_assert_eq!(m.ops, expected_end(flags, delay));
        prop_assert!(!m.active && !m.end_thread_active);
    }

    #[test]
    fn shutdown_matches_a_model_of_the_c(
        video in 0u32..(1 << VIDEO_SLOTS),
        audio in 0u32..(1 << AUDIO_SLOTS),
        thread in any::<bool>(),
    ) {
        let mut m = Model::new(0, 0).slots(video, audio);
        let mut want = expected_shutdown(video, audio);
        if thread {
            shutdown_unstarted_encoders_thread(&mut m);
            want.push(Op::ClearEndThreadActive);
        } else {
            shutdown_unstarted_encoders(&mut m);
        }
        prop_assert_eq!(m.ops, want);
        prop_assert_eq!(m.end_thread_active, !thread);
    }
}

/// #7927: a stop that waits for this end is finished once the output is
/// inactive, and before the stopping event lets a start go on.
#[test]
fn an_owed_stop_is_finished_between_deactivate_and_the_event() {
    let m = end(VIDEO | AUDIO | ENCODED, 0);
    let [before] = &m.finished_after[..] else {
        panic!("finished {} times", m.finished_after.len());
    };
    assert_eq!(before.last(), Some(&Op::SignalDeactivate { active: false }));
    assert_eq!(
        m.ops.get(before.len()),
        Some(&Op::SignalStopping { active: false })
    );
}
