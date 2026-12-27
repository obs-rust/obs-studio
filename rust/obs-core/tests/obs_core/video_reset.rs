//! Tier 1: the safe core of `libobs/obs-video-reset.c.h` (#6469).
//!
//! A recording `Host` poses as the core and the steps of the reset: it logs
//! every gate, step and log line in order, and answers each from the test's
//! script. That pins the C's order — no step after a gate that refused, the
//! `core_video_release` signal before the mixes are freed, the aligned size
//! written before a graphics device sees it, the two log lines, and the
//! re-pointing even when the internal reset returned a failure.

use obs_core::video_reset::{self, Host, Info, Line, Yuv, reset_video};
use obs_media_io::ffi::video_io::{
    get_video_colorspace_name, get_video_format_name, get_video_range_name,
};
use obs_media_io::video_io::VideoFormat;

/// One call the core made, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Core,
    Lock,
    Unlock,
    VideoActive,
    OutputsStarting,
    OutputSize(u32, u32),
    BaseSize(u32, u32),
    Collect,
    ReleaseSignal,
    Unbind,
    StopVideo,
    FreeCanvasMixes,
    FreeVideo,
    SetOutputSize(u32, u32),
    GraphicsPresent,
    InitGraphics,
    FreeGraphics,
    Log(Line),
    ProfilerResetVideo,
    InitVideo,
    Repoint,
    Rebind,
    ReleaseFreed,
}

/// What the core and the device answer.
#[derive(Debug, Clone)]
struct Answers {
    core: bool,
    /// Answers of `video_active()` in order; the last answer repeats.
    active: Vec<bool>,
    /// Answers of `outputs_starting()` in order; the last answer repeats.
    starting: Vec<bool>,
    output_size_ok: bool,
    base_size_ok: bool,
    graphics_present: bool,
    init_graphics: i32,
    init_video: i32,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            core: true,
            active: vec![false],
            starting: vec![false],
            output_size_ok: true,
            base_size_ok: true,
            graphics_present: true,
            init_graphics: video_reset::SUCCESS,
            init_video: video_reset::SUCCESS,
        }
    }
}

/// The next scripted answer; when one is left it repeats.
fn scripted(answers: &mut Vec<bool>) -> bool {
    if answers.len() > 1 {
        answers.remove(0)
    } else {
        answers.first().copied().unwrap_or(false)
    }
}

#[derive(Debug, Default)]
struct Fake {
    answers: Answers,
    steps: Vec<Step>,
}

impl Host for Fake {
    fn core_present(&mut self) -> bool {
        self.steps.push(Step::Core);
        self.answers.core
    }

    fn lock_reset(&mut self) {
        self.steps.push(Step::Lock);
    }

    fn unlock_reset(&mut self) {
        self.steps.push(Step::Unlock);
    }

    fn video_active(&mut self) -> bool {
        self.steps.push(Step::VideoActive);
        scripted(&mut self.answers.active)
    }

    fn outputs_starting(&mut self) -> bool {
        self.steps.push(Step::OutputsStarting);
        scripted(&mut self.answers.starting)
    }

    fn output_size_valid(&mut self, width: u32, height: u32) -> bool {
        self.steps.push(Step::OutputSize(width, height));
        self.answers.output_size_ok
    }

    fn base_size_valid(&mut self, width: u32, height: u32) -> bool {
        self.steps.push(Step::BaseSize(width, height));
        self.answers.base_size_ok
    }

    fn collect_mix_videos(&mut self) {
        self.steps.push(Step::Collect);
    }

    fn signal_core_video_release(&mut self) {
        self.steps.push(Step::ReleaseSignal);
    }

    fn unbind_encoders(&mut self) {
        self.steps.push(Step::Unbind);
    }

    fn stop_video(&mut self) {
        self.steps.push(Step::StopVideo);
    }

    fn free_canvas_mixes(&mut self) {
        self.steps.push(Step::FreeCanvasMixes);
    }

    fn free_video(&mut self) {
        self.steps.push(Step::FreeVideo);
    }

    fn repoint_outputs(&mut self) {
        self.steps.push(Step::Repoint);
    }

    fn rebind_encoders(&mut self) {
        self.steps.push(Step::Rebind);
    }

    fn release_freed_videos(&mut self) {
        self.steps.push(Step::ReleaseFreed);
    }

    fn set_output_size(&mut self, width: u32, height: u32) {
        self.steps.push(Step::SetOutputSize(width, height));
    }

    fn graphics_present(&mut self) -> bool {
        self.steps.push(Step::GraphicsPresent);
        self.answers.graphics_present
    }

    fn init_graphics(&mut self) -> i32 {
        self.steps.push(Step::InitGraphics);
        self.answers.init_graphics
    }

    fn free_graphics(&mut self) {
        self.steps.push(Step::FreeGraphics);
    }

    fn log(&mut self, line: Line) {
        self.steps.push(Step::Log(line));
    }

    fn profiler_reset_video(&mut self) {
        self.steps.push(Step::ProfilerResetVideo);
    }

    fn init_video(&mut self) -> i32 {
        self.steps.push(Step::InitVideo);
        self.answers.init_video
    }
}

fn info() -> Info {
    Info {
        fps_num: 60,
        fps_den: 1,
        base_width: 1920,
        base_height: 1080,
        output_width: 1920,
        output_height: 1080,
        output_format: VideoFormat::I420 as i32,
        output_colorspace: 1,
        range: 0,
        scale_type: 2,
    }
}

fn gates() -> Vec<Step> {
    vec![
        Step::Core,
        Step::Lock,
        Step::VideoActive,
        Step::OutputsStarting,
        Step::VideoActive,
        Step::OutputSize(1920, 1080),
        Step::BaseSize(1920, 1080),
    ]
}

/// The first `count` gates, and the lock let go after the last one refused.
fn refused_after(count: usize) -> Vec<Step> {
    let mut steps = gates();
    steps.truncate(count + 1);
    steps.push(Step::Unlock);
    steps
}

fn settings(info: &Info, yuv: Option<Yuv>) -> Line {
    Line::Settings {
        base_width: info.base_width,
        base_height: info.base_height,
        output_width: info.output_width,
        output_height: info.output_height,
        scale_type: "Bicubic",
        fps_num: info.fps_num,
        fps_den: info.fps_den,
        format: get_video_format_name(info.output_format),
        yuv,
    }
}

#[test]
fn no_core_fails_first_and_touches_nothing() {
    let mut fake = Fake {
        answers: Answers {
            core: false,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::FAIL);
    assert_eq!(fake.steps, [Step::Core]);
}

/// The original read nothing of the caller's struct before its output-size
/// gate, so every refusal before that one left a bad pointer untouched.
#[test]
fn every_gate_before_the_output_size_leaves_the_callers_info_unread() {
    let refusals = [
        (
            Answers {
                core: false,
                ..Answers::default()
            },
            video_reset::FAIL,
        ),
        (
            Answers {
                active: vec![true],
                ..Answers::default()
            },
            video_reset::CURRENTLY_ACTIVE,
        ),
        (
            Answers {
                starting: vec![true],
                ..Answers::default()
            },
            video_reset::CURRENTLY_ACTIVE,
        ),
    ];

    for (answers, code) in refusals {
        let mut fake = Fake {
            answers,
            ..Fake::default()
        };
        assert_eq!(reset_video(&mut fake, || panic!("info read")), code);
    }
}

#[test]
fn active_video_refuses_before_the_starting_query() {
    let mut fake = Fake {
        answers: Answers {
            active: vec![true],
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::CURRENTLY_ACTIVE);
    assert_eq!(fake.steps, refused_after(2));
}

#[test]
fn a_starting_output_refuses_before_the_third_active_query() {
    let mut fake = Fake {
        answers: Answers {
            starting: vec![true],
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::CURRENTLY_ACTIVE);
    assert_eq!(fake.steps, refused_after(3));
}

#[test]
fn a_starting_to_active_transition_refuses_at_the_last_active_query() {
    let mut fake = Fake {
        answers: Answers {
            // Idle at the first gate, then the output starts and connects
            // before the starting query, which no longer sees it starting.
            active: vec![false, true],
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::CURRENTLY_ACTIVE);
    assert_eq!(fake.steps, refused_after(4));
}

#[test]
fn an_active_to_starting_transition_refuses_at_the_first_active_query() {
    let mut fake = Fake {
        answers: Answers {
            active: vec![true, false],
            starting: vec![true],
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::CURRENTLY_ACTIVE);
    assert_eq!(fake.steps, refused_after(2));
}

#[test]
fn an_invalid_output_size_refuses_before_the_base_size() {
    let mut fake = Fake {
        answers: Answers {
            output_size_ok: false,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::INVALID_PARAM);
    assert_eq!(fake.steps, refused_after(5));
}

#[test]
fn an_invalid_base_size_refuses_before_any_video_step() {
    let mut fake = Fake {
        answers: Answers {
            base_size_ok: false,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::INVALID_PARAM);
    assert_eq!(fake.steps, refused_after(6));
}

#[test]
fn a_zero_frame_interval_refuses_without_touching_the_mixes() {
    let mut fake = Fake::default();
    let mut info = info();
    info.fps_den = 0;

    assert_eq!(reset_video(&mut fake, || info), video_reset::INVALID_PARAM);
    assert_eq!(fake.steps, refused_after(6));
}

#[test]
fn a_successful_reset_takes_every_step_in_order() {
    let mut fake = Fake::default();
    let info = info();

    assert_eq!(reset_video(&mut fake, || info), video_reset::SUCCESS);
    let yuv = Yuv {
        colorspace: get_video_colorspace_name(info.output_colorspace),
        range: get_video_range_name(info.output_format, info.range),
    };
    let mut expected = gates();
    expected.extend([
        Step::Collect,
        Step::ReleaseSignal,
        Step::Unbind,
        Step::StopVideo,
        Step::FreeCanvasMixes,
        Step::FreeVideo,
        Step::SetOutputSize(1920, 1080),
        Step::GraphicsPresent,
        Step::Log(Line::Separator),
        Step::Log(settings(&info, Some(yuv))),
        Step::ProfilerResetVideo,
        Step::InitVideo,
        Step::Repoint,
        Step::Rebind,
        Step::ReleaseFreed,
        Step::Unlock,
    ]);
    assert_eq!(fake.steps, expected);
}

#[test]
fn the_output_size_is_aligned_before_the_graphics_device_sees_it() {
    let mut fake = Fake::default();
    let mut info = info();
    info.output_width = 1923;
    info.output_height = 1083;

    assert_eq!(reset_video(&mut fake, || info), video_reset::SUCCESS);
    // The caller's own struct gets the aligned size through `set_output_size`,
    // as the C wrote it into `*ovi`, and the log and the video see it too.
    assert!(
        fake.steps
            .windows(2)
            .any(|pair| pair == [Step::SetOutputSize(1920, 1082), Step::GraphicsPresent])
    );
    assert!(fake.steps.iter().any(|step| match step {
        Step::Log(Line::Settings {
            output_width,
            output_height,
            ..
        }) => *output_width == 1920 && *output_height == 1082,
        _ => false,
    }));
}

#[test]
fn a_missing_graphics_device_is_created() {
    let mut fake = Fake {
        answers: Answers {
            graphics_present: false,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::SUCCESS);
    assert!(
        fake.steps
            .windows(2)
            .any(|pair| pair == [Step::GraphicsPresent, Step::InitGraphics])
    );
    assert!(!fake.steps.contains(&Step::FreeGraphics));
}

#[test]
fn a_failed_graphics_creation_is_freed_and_the_reset_stops_there() {
    let mut fake = Fake {
        answers: Answers {
            graphics_present: false,
            init_graphics: video_reset::FAIL,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), video_reset::FAIL);
    assert!(
        fake.steps
            .windows(2)
            .any(|pair| pair == [Step::InitGraphics, Step::FreeGraphics])
    );
    assert!(!fake.steps.contains(&Step::Log(Line::Separator)));
    assert!(!fake.steps.contains(&Step::ProfilerResetVideo));
    assert!(!fake.steps.contains(&Step::InitVideo));
    // The caller still gets its mix and encoder pointers back.
    assert_eq!(
        fake.steps[fake.steps.len() - 4..],
        [
            Step::Repoint,
            Step::Rebind,
            Step::ReleaseFreed,
            Step::Unlock
        ]
    );
}

#[test]
fn a_non_yuv_format_logs_none_and_nothing_else() {
    let mut fake = Fake::default();
    let mut info = info();
    info.output_format = VideoFormat::Rgba as i32;

    assert_eq!(reset_video(&mut fake, || info), video_reset::SUCCESS);
    assert_eq!(
        fake.steps
            .iter()
            .filter_map(|step| match step {
                Step::Log(Line::Settings { yuv, .. }) => Some(*yuv),
                _ => None,
            })
            .next(),
        Some(None)
    );
}

#[test]
fn a_failed_video_init_still_repoints_and_returns_its_code() {
    let code = -7;
    let mut fake = Fake {
        answers: Answers {
            init_video: code,
            ..Answers::default()
        },
        ..Fake::default()
    };

    assert_eq!(reset_video(&mut fake, info), code);
    assert_eq!(
        fake.steps[fake.steps.len() - 5..],
        [
            Step::InitVideo,
            Step::Repoint,
            Step::Rebind,
            Step::ReleaseFreed,
            Step::Unlock
        ]
    );
}
