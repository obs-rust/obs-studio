//! Tier 1 for `obs_output::output_can_begin_data_capture` (#6231): the cases
//! of `test/cmocka/test_output_can_begin_data_capture.c` on a model output,
//! plus the order of every read and call.
use core::ffi::CStr;
use obs_output::output_can_begin_data_capture::{
    CAN_BEGIN_DATA_CAPTURE, Output, can_begin_data_capture,
};
use obs_output::output_threads::{EndMirror, EndThreads};
use obs_output::video_checks::{Presence, capture_ready};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread;
use std::time::Duration;

/// `OBS_OUTPUT_VIDEO`, `OBS_OUTPUT_AUDIO`, `OBS_OUTPUT_ENCODED`,
/// `OBS_OUTPUT_SERVICE`.
const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const SERVICE: u32 = 1 << 3;
const AV_FLAGS: u32 = ENCODED | VIDEO | AUDIO;

/// `MAX_OUTPUT_VIDEO_ENCODERS`, `MAX_OUTPUT_AUDIO_ENCODERS`.
const VIDEO_SLOTS: u32 = 10;
const AUDIO_SLOTS: u32 = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    DelayActive,
    Active,
    /// The join, and whether a thread was there to join.
    Join(bool),
    Ready,
}

#[derive(Debug, Default)]
struct Model {
    null: bool,
    delay_active: bool,
    active: bool,
    /// `end_data_capture_thread_joinable`.
    joinable: bool,
    /// The end-capture thread has finished (it finishes when joined).
    thread_done: bool,
    flags: u32,
    video_encoders: u32,
    audio_encoders: u32,
    video: bool,
    audio: bool,
    service: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new() -> Self {
        Self {
            flags: AV_FLAGS,
            ..Self::default()
        }
    }

    fn take(&mut self) -> Vec<Call> {
        core::mem::take(&mut self.calls)
    }

    /// The cmocka test's `start_end_thread()`: a running thread, joinable.
    fn start_end_thread(&mut self) {
        self.thread_done = false;
        self.joinable = true;
    }

    /// The cmocka test's `can_begin()`: the same answer for every flags
    /// argument.
    fn can_begin(&mut self) -> bool {
        let result = can_begin_data_capture(self, 0);
        assert_eq!(can_begin_data_capture(self, VIDEO), result);
        assert_eq!(can_begin_data_capture(self, u32::MAX), result);
        result
    }
}

impl Output for Model {
    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn delay_active(&mut self) -> bool {
        self.calls.push(Call::DelayActive);
        self.delay_active
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn join_end_data_capture_thread(&mut self) {
        let joinable = core::mem::take(&mut self.joinable);
        self.calls.push(Call::Join(joinable));
        if joinable {
            self.thread_done = true;
        }
    }
    /// `can_begin_data_capture()`: the presence of what the flags ask for,
    /// through the (already ported) presence check.
    fn ready(&mut self) -> bool {
        self.calls.push(Call::Ready);
        capture_ready(&Presence {
            flags: self.flags,
            video_encoders: self.video_encoders,
            audio_encoders: self.audio_encoders,
            video: self.video,
            audio: self.audio,
            service: self.service,
        })
    }
}

/// The calls of one answer that reaches the check.
fn checked(joined: bool) -> Vec<Call> {
    vec![
        Call::Valid(CAN_BEGIN_DATA_CAPTURE),
        Call::DelayActive,
        Call::Active,
        Call::Join(joined),
        Call::Ready,
    ]
}

#[test]
fn the_name_is_the_public_entry() {
    assert_eq!(CAN_BEGIN_DATA_CAPTURE, c"obs_output_can_begin_data_capture");
}

#[test]
fn null_output_diagnostic() {
    let mut m = Model::new();
    m.null = true;
    m.delay_active = true;
    m.joinable = true;
    assert!(!can_begin_data_capture(&mut m, 0));
    assert_eq!(m.take(), vec![Call::Valid(CAN_BEGIN_DATA_CAPTURE)]);
    assert!(m.joinable);
}

/// An encoded audio/video output needs a video and an audio encoder, at any
/// index.
#[test]
fn encoded_needs_both_encoders() {
    let mut m = Model::new();
    assert!(!m.can_begin());

    m.video_encoders = 1;
    assert!(!m.can_begin());

    m.video_encoders = 0;
    m.audio_encoders = 1;
    assert!(!m.can_begin());

    m.video_encoders = 1;
    assert!(m.can_begin());

    // Not only the first slot counts.
    m.video_encoders = 1 << (VIDEO_SLOTS - 1);
    m.audio_encoders = 1 << (AUDIO_SLOTS - 1);
    assert!(m.can_begin());

    // An encoded output ignores its video and audio.
    m.video_encoders = 0;
    m.video = true;
    m.audio = true;
    assert!(!m.can_begin());
}

/// What the output's flags ask for is what it needs.
#[test]
fn flags_choose_what_is_needed() {
    let mut m = Model::new();

    m.flags = ENCODED | VIDEO;
    assert!(!m.can_begin());
    m.video_encoders = 1;
    assert!(m.can_begin());

    m.flags = ENCODED | AUDIO;
    assert!(!m.can_begin());
    m.audio_encoders = 1;
    assert!(m.can_begin());

    m.flags = AV_FLAGS | SERVICE;
    assert!(!m.can_begin());
    m.service = true;
    assert!(m.can_begin());

    // Nothing asked for: nothing needed.
    m.video_encoders = 0;
    m.audio_encoders = 0;
    m.service = false;
    m.flags = 0;
    assert!(m.can_begin());
    m.flags = ENCODED;
    assert!(m.can_begin());
}

/// A raw output needs its video and audio, and ignores encoders.
#[test]
fn raw_needs_video_and_audio() {
    let mut m = Model::new();
    m.flags = VIDEO | AUDIO;
    m.video_encoders = 1;
    m.audio_encoders = 1;
    assert!(!m.can_begin());

    m.video = true;
    assert!(!m.can_begin());

    m.video = false;
    m.audio = true;
    assert!(!m.can_begin());

    m.video = true;
    assert!(m.can_begin());
}

/// An active delay answers true whatever the output has or is, and joins
/// nothing.
#[test]
fn active_delay_is_ready_without_join() {
    let mut m = Model::new();
    m.delay_active = true;
    assert!(m.can_begin());

    m.active = true;
    m.start_end_thread();
    assert!(m.can_begin());
    assert!(m.joinable);
    assert!(!m.thread_done);

    m.take();
    assert!(can_begin_data_capture(&mut m, 0));
    assert_eq!(
        m.take(),
        vec![
            Call::Valid(CAN_BEGIN_DATA_CAPTURE),
            Call::DelayActive,
            Call::Active
        ]
    );
}

/// An active output answers false even when it has everything, and joins
/// nothing.
#[test]
fn active_output_refuses_without_join() {
    let mut m = Model::new();
    m.video_encoders = 1;
    m.audio_encoders = 1;
    assert!(m.can_begin());

    m.active = true;
    m.start_end_thread();
    assert!(!m.can_begin());
    assert!(m.joinable);
    assert!(!m.thread_done);

    m.take();
    assert!(!can_begin_data_capture(&mut m, 0));
    assert_eq!(
        m.take(),
        vec![
            Call::Valid(CAN_BEGIN_DATA_CAPTURE),
            Call::DelayActive,
            Call::Active
        ]
    );
}

/// Otherwise an end-capture thread still running is joined first, whether
/// the answer is then true or false.
#[test]
fn joins_end_thread_before_check() {
    let mut m = Model::new();

    m.start_end_thread();
    assert!(!can_begin_data_capture(&mut m, 0));
    assert!(m.thread_done);
    assert!(!m.joinable);
    assert_eq!(m.take(), checked(true));

    m.video_encoders = 1;
    m.audio_encoders = 1;
    m.start_end_thread();
    assert!(can_begin_data_capture(&mut m, 0));
    assert!(m.thread_done);
    assert!(!m.joinable);
    assert_eq!(m.take(), checked(true));

    // Nothing left to join: it answers again without one.
    assert!(can_begin_data_capture(&mut m, 0));
    assert_eq!(m.take(), checked(false));
}

/// `end_data_capture_thread_joinable`.
#[derive(Clone, Default)]
struct Joinable(Arc<AtomicBool>);

impl EndMirror for Joinable {
    fn copy(&self, joinable: bool, _: bool) {
        self.0.store(joinable, SeqCst);
    }
}

/// An output with a real end-capture thread and the production owner of it.
struct Slow {
    joinable: Joinable,
    threads: Arc<EndThreads<Joinable>>,
    done: Arc<AtomicBool>,
    complete: bool,
    /// What the check saw: the thread had finished.
    checked_after_the_end: Option<bool>,
}

impl Slow {
    /// The cmocka test's `slow_end_thread()`: a caller that returns after it
    /// set `done` must have joined it.
    fn start_end_thread(&mut self) {
        self.done.store(false, SeqCst);
        let done = Arc::clone(&self.done);
        let threads = Arc::clone(&self.threads);
        let work = move || {
            thread::sleep(Duration::from_millis(100));
            done.store(true, SeqCst);
            threads.finish();
        };
        let start = self.threads.start().unwrap();
        assert!(start.spawn(|thread| thread.spawn(work)));
        assert!(self.joinable.0.load(SeqCst));
        self.checked_after_the_end = None;
    }
}

impl Output for Slow {
    fn valid(&mut self, _: &'static CStr) -> bool {
        true
    }
    fn delay_active(&mut self) -> bool {
        false
    }
    fn active(&mut self) -> bool {
        false
    }
    fn join_end_data_capture_thread(&mut self) {
        self.threads.join();
    }
    fn ready(&mut self) -> bool {
        self.checked_after_the_end = Some(self.done.load(SeqCst));
        self.complete
    }
}

/// `joins_end_thread_before_check` with a thread that really runs: the check
/// comes after it finished, whether the answer is then true or false.
#[test]
fn joins_a_running_end_thread_before_check() {
    let joinable = Joinable::default();
    let mut output = Slow {
        joinable: joinable.clone(),
        threads: Arc::new(EndThreads::new(joinable)),
        done: Arc::default(),
        complete: false,
        checked_after_the_end: None,
    };
    for complete in [false, true] {
        output.complete = complete;
        output.start_end_thread();
        assert_eq!(can_begin_data_capture(&mut output, 0), complete);
        assert_eq!(output.checked_after_the_end, Some(true));
        assert!(!output.joinable.0.load(SeqCst));
    }
    // Nothing left to join: it answers again without one.
    assert!(can_begin_data_capture(&mut output, 0));
}

/// The flags argument never changes the calls either.
#[test]
fn flags_argument_is_ignored() {
    for flags in [0, VIDEO, AUDIO, ENCODED, SERVICE, AV_FLAGS, u32::MAX] {
        for (delay_active, active) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut m = Model::new();
            m.delay_active = delay_active;
            m.active = active;
            let expected = {
                let mut base = Model::new();
                base.delay_active = delay_active;
                base.active = active;
                let result = can_begin_data_capture(&mut base, 0);
                (result, base.take())
            };
            let result = can_begin_data_capture(&mut m, flags);
            assert_eq!((result, m.take()), expected, "{flags:#x}");
        }
    }
}
