//! Tier 1: the safe core of `libobs/obs-video-init.c.h` (#6475).
//!
//! A recording `Host` poses as the core and its video state: it logs every step
//! in order and answers each from the test's script. That pins the C's order —
//! the two intervals first, the main canvas before the rest, the thread only
//! after every canvas reset, `thread_initialized` only once the thread exists,
//! and the mix walk inside its lock before the join.

use obs_core::video_init::{Host, Info, init_video, stop_video};
use obs_core::video_reset::{FAIL, SUCCESS};

/// One call the core made, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    SetIntervals(u64, u64),
    ResetMainCanvas,
    RestoreCanvases,
    CreateGraphicsThread,
    SetThreadInitialized(bool),
    SignalVideoReset,
    LockMixes,
    MixCount(usize),
    StopMixVideo(usize),
    UnlockMixes,
    ThreadInitialized(bool),
    JoinGraphicsThread,
}

/// What the core and the host answer.
#[derive(Debug, Clone)]
struct Answers {
    main_canvas: bool,
    canvases: bool,
    graphics_thread: bool,
    thread_initialized: bool,
    mixes: usize,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            main_canvas: true,
            canvases: true,
            graphics_thread: true,
            thread_initialized: false,
            mixes: 0,
        }
    }
}

#[derive(Debug, Default)]
struct Fake {
    answers: Answers,
    steps: Vec<Step>,
}

impl Host for Fake {
    fn set_intervals(&mut self, frame_ns: u64, half_frame_ns: u64) {
        self.steps.push(Step::SetIntervals(frame_ns, half_frame_ns));
    }

    fn reset_main_canvas(&mut self) -> bool {
        self.steps.push(Step::ResetMainCanvas);
        self.answers.main_canvas
    }

    fn restore_canvases(&mut self) -> bool {
        self.steps.push(Step::RestoreCanvases);
        self.answers.canvases
    }

    fn create_graphics_thread(&mut self) -> bool {
        self.steps.push(Step::CreateGraphicsThread);
        self.answers.graphics_thread
    }

    fn set_thread_initialized(&mut self, value: bool) {
        self.steps.push(Step::SetThreadInitialized(value));
    }

    fn thread_initialized(&mut self) -> bool {
        self.steps
            .push(Step::ThreadInitialized(self.answers.thread_initialized));
        self.answers.thread_initialized
    }

    fn join_graphics_thread(&mut self) {
        self.steps.push(Step::JoinGraphicsThread);
    }

    fn signal_video_reset(&mut self) {
        self.steps.push(Step::SignalVideoReset);
    }

    fn lock_mixes(&mut self) {
        self.steps.push(Step::LockMixes);
    }

    fn mix_count(&mut self) -> usize {
        self.steps.push(Step::MixCount(self.answers.mixes));
        self.answers.mixes
    }

    fn stop_mix_video(&mut self, index: usize) {
        self.steps.push(Step::StopMixVideo(index));
    }

    fn unlock_mixes(&mut self) {
        self.steps.push(Step::UnlockMixes);
    }
}

fn info(fps_num: u32, fps_den: u32) -> Info {
    Info { fps_num, fps_den }
}

#[test]
fn a_successful_init_takes_every_step_in_order() {
    let mut fake = Fake::default();

    assert_eq!(init_video(&mut fake, &info(60, 1)), SUCCESS);
    assert_eq!(
        fake.steps,
        [
            Step::SetIntervals(16_666_666, 8_333_333),
            Step::ResetMainCanvas,
            Step::RestoreCanvases,
            Step::CreateGraphicsThread,
            Step::SetThreadInitialized(true),
            Step::SignalVideoReset,
        ]
    );
}

#[test]
fn the_intervals_are_the_nanosecond_count_over_the_frame_rate() {
    let mut fake = Fake::default();

    assert_eq!(init_video(&mut fake, &info(30_000, 1001)), SUCCESS);
    assert_eq!(
        fake.steps[0],
        Step::SetIntervals(33_366_666, 16_683_333),
        "1000000000 * 1001 / 30000 and half of it, truncated"
    );
}

#[test]
fn a_failed_main_canvas_stops_before_the_other_canvases() {
    let mut fake = Fake {
        answers: Answers {
            main_canvas: false,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(init_video(&mut fake, &info(60, 1)), FAIL);
    assert_eq!(
        fake.steps,
        [
            Step::SetIntervals(16_666_666, 8_333_333),
            Step::ResetMainCanvas,
        ]
    );
}

#[test]
fn a_failed_canvas_restore_stops_before_the_graphics_thread() {
    let mut fake = Fake {
        answers: Answers {
            canvases: false,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(init_video(&mut fake, &info(60, 1)), FAIL);
    assert_eq!(
        fake.steps,
        [
            Step::SetIntervals(16_666_666, 8_333_333),
            Step::ResetMainCanvas,
            Step::RestoreCanvases,
        ]
    );
}

#[test]
fn a_failed_graphics_thread_is_never_marked_initialized() {
    let mut fake = Fake {
        answers: Answers {
            graphics_thread: false,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(init_video(&mut fake, &info(60, 1)), FAIL);
    assert_eq!(
        fake.steps,
        [
            Step::SetIntervals(16_666_666, 8_333_333),
            Step::ResetMainCanvas,
            Step::RestoreCanvases,
            Step::CreateGraphicsThread,
        ]
    );
    assert!(!fake.steps.contains(&Step::SignalVideoReset));
}

#[test]
fn stop_stops_every_mix_inside_the_lock_then_joins_the_thread() {
    let mut fake = Fake {
        answers: Answers {
            thread_initialized: true,
            mixes: 2,
            ..Answers::default()
        },
        ..Fake::default()
    };

    stop_video(&mut fake);
    assert_eq!(
        fake.steps,
        [
            Step::LockMixes,
            Step::MixCount(2),
            Step::StopMixVideo(0),
            Step::StopMixVideo(1),
            Step::UnlockMixes,
            Step::ThreadInitialized(true),
            Step::JoinGraphicsThread,
            Step::SetThreadInitialized(false),
        ]
    );
}

#[test]
fn stop_without_a_graphics_thread_never_joins_it() {
    let mut fake = Fake {
        answers: Answers {
            mixes: 1,
            ..Answers::default()
        },
        ..Fake::default()
    };

    stop_video(&mut fake);
    assert_eq!(
        fake.steps,
        [
            Step::LockMixes,
            Step::MixCount(1),
            Step::StopMixVideo(0),
            Step::UnlockMixes,
            Step::ThreadInitialized(false),
        ]
    );
    assert!(!fake.steps.contains(&Step::JoinGraphicsThread));
    assert!(!fake.steps.contains(&Step::SetThreadInitialized(false)));
}

#[test]
fn stop_without_mixes_still_takes_the_lock_and_joins_the_thread() {
    let mut fake = Fake {
        answers: Answers {
            thread_initialized: true,
            ..Answers::default()
        },
        ..Fake::default()
    };

    stop_video(&mut fake);
    assert_eq!(
        fake.steps,
        [
            Step::LockMixes,
            Step::MixCount(0),
            Step::UnlockMixes,
            Step::ThreadInitialized(true),
            Step::JoinGraphicsThread,
            Step::SetThreadInitialized(false),
        ]
    );
    assert!(
        !fake
            .steps
            .iter()
            .any(|step| matches!(step, Step::StopMixVideo(_)))
    );
}
