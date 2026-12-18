//! Tier 1: the safe core of `libobs/obs-video-mix-init.c.h` (#7097).
//!
//! A recording `Host` poses as the core, the caller's `obs_video_info` and the
//! mix: it logs every step in order, with the arguments and the answer each
//! method gave, and takes its answers from the test's script. That pins the
//! C's order — the two mutex marks first, the video info built and copied
//! before the mix lock, the FPS share under the lock only when mixes exist,
//! the stored conversion flag gating the conversion textures inside the
//! graphics context, and every failure unwinding through the exact steps of
//! its label before the video output is closed.

use obs_core::video_mix_init::{
    FAIL, Host, INVALID_PARAM, SUCCESS, VIDEO_OUTPUT_INVALIDPARAM, VIDEO_OUTPUT_SUCCESS,
    create_video_mix, init_video_mix,
};

/// The mix handle the fake hands out.
const MIX: usize = 0x100;
/// The caller's `struct obs_video_info`.
const OVI: usize = 0x200;

/// One call the core made, in order, with what it got back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    MarkGpuEncoderMutex(usize),
    MarkGpuEncoderLifecycleMutex(usize),
    MakeVideoInfo(usize),
    CopyOvi(usize, usize),
    LockMixes,
    MixCount(usize),
    ShareMainFps(usize),
    UnlockMixes,
    SetGpuConversion(usize, usize, bool),
    ClearActivity(usize),
    SetVideoMatrix(usize),
    OpenVideoOutput(usize, i32),
    InitGpuEncoderMutex(usize, bool),
    InitGpuEncoderLifecycleMutex(usize, bool),
    InitGpuEncoderTeardownCond(usize, bool),
    ClearTearingDown(usize),
    EnterGraphics,
    InitGpuConversion(usize, bool),
    InitTextures(usize, bool),
    LeaveGraphics,
    FreeRenderTextures(usize),
    DestroyGpuEncoderTeardownCond(usize),
    DestroyGpuEncoderLifecycleMutex(usize),
    DestroyGpuEncoderMutex(usize),
    CloseVideoOutput(usize),
    LogInvalidVideoParameters,
    LogVideoOutputOpenFailed,
    LogGpuEncoderMutexFailed,
    LogGpuEncoderLifecycleMutexFailed,
    LogGpuEncoderTeardownCondFailed,
    LogGpuConversionTexturesFailed,
    LogVideoMixTexturesFailed,
    AllocMix,
    FreeMix(usize),
}

/// What the host answers each step.
#[derive(Debug, Clone)]
struct Answers {
    /// One read of `obs->video.mixes.num`.
    mixes: usize,
    /// `set_gpu_conversion` stores this and returns it.
    gpu_conversion: bool,
    /// `video_output_open`'s `VIDEO_OUTPUT_*` code.
    open: i32,
    init_encoder_mutex: bool,
    init_lifecycle_mutex: bool,
    init_teardown_cond: bool,
    init_gpu_conversion: bool,
    init_textures: bool,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            mixes: 0,
            gpu_conversion: false,
            open: VIDEO_OUTPUT_SUCCESS,
            init_encoder_mutex: true,
            init_lifecycle_mutex: true,
            init_teardown_cond: true,
            init_gpu_conversion: true,
            init_textures: true,
        }
    }
}

#[derive(Debug, Default)]
struct Fake {
    answers: Answers,
    steps: Vec<Step>,
}

impl Fake {
    fn mixes(self, count: usize) -> Self {
        Self {
            answers: Answers {
                mixes: count,
                ..self.answers
            },
            ..self
        }
    }

    fn gpu_conversion(self, on: bool) -> Self {
        Self {
            answers: Answers {
                gpu_conversion: on,
                ..self.answers
            },
            ..self
        }
    }

    fn open(self, code: i32) -> Self {
        Self {
            answers: Answers {
                open: code,
                ..self.answers
            },
            ..self
        }
    }

    fn encoder_mutex(self, ok: bool) -> Self {
        Self {
            answers: Answers {
                init_encoder_mutex: ok,
                ..self.answers
            },
            ..self
        }
    }

    fn lifecycle_mutex(self, ok: bool) -> Self {
        Self {
            answers: Answers {
                init_lifecycle_mutex: ok,
                ..self.answers
            },
            ..self
        }
    }

    fn teardown_cond(self, ok: bool) -> Self {
        Self {
            answers: Answers {
                init_teardown_cond: ok,
                ..self.answers
            },
            ..self
        }
    }

    fn conversion_step(self, ok: bool) -> Self {
        Self {
            answers: Answers {
                init_gpu_conversion: ok,
                ..self.answers
            },
            ..self
        }
    }

    fn textures(self, ok: bool) -> Self {
        Self {
            answers: Answers {
                init_textures: ok,
                ..self.answers
            },
            ..self
        }
    }
}

impl Host for Fake {
    type Mix = usize;
    type Ovi = usize;

    fn mark_gpu_encoder_mutex(&mut self, mix: usize) {
        self.steps.push(Step::MarkGpuEncoderMutex(mix));
    }

    fn mark_gpu_encoder_lifecycle_mutex(&mut self, mix: usize) {
        self.steps.push(Step::MarkGpuEncoderLifecycleMutex(mix));
    }

    fn make_video_info(&mut self, ovi: usize) {
        self.steps.push(Step::MakeVideoInfo(ovi));
    }

    fn copy_ovi(&mut self, mix: usize, ovi: usize) {
        self.steps.push(Step::CopyOvi(mix, ovi));
    }

    fn lock_mixes(&mut self) {
        self.steps.push(Step::LockMixes);
    }

    fn mix_count(&mut self) -> usize {
        let answer = self.answers.mixes;
        self.steps.push(Step::MixCount(answer));
        answer
    }

    fn share_main_fps(&mut self, mix: usize) {
        self.steps.push(Step::ShareMainFps(mix));
    }

    fn unlock_mixes(&mut self) {
        self.steps.push(Step::UnlockMixes);
    }

    fn set_gpu_conversion(&mut self, mix: usize, ovi: usize) -> bool {
        let answer = self.answers.gpu_conversion;
        self.steps.push(Step::SetGpuConversion(mix, ovi, answer));
        answer
    }

    fn clear_activity(&mut self, mix: usize) {
        self.steps.push(Step::ClearActivity(mix));
    }

    fn set_video_matrix(&mut self, mix: usize) {
        self.steps.push(Step::SetVideoMatrix(mix));
    }

    fn open_video_output(&mut self, mix: usize) -> i32 {
        let answer = self.answers.open;
        self.steps.push(Step::OpenVideoOutput(mix, answer));
        answer
    }

    fn init_gpu_encoder_mutex(&mut self, mix: usize) -> bool {
        let answer = self.answers.init_encoder_mutex;
        self.steps.push(Step::InitGpuEncoderMutex(mix, answer));
        answer
    }

    fn init_gpu_encoder_lifecycle_mutex(&mut self, mix: usize) -> bool {
        let answer = self.answers.init_lifecycle_mutex;
        self.steps
            .push(Step::InitGpuEncoderLifecycleMutex(mix, answer));
        answer
    }

    fn init_gpu_encoder_teardown_cond(&mut self, mix: usize) -> bool {
        let answer = self.answers.init_teardown_cond;
        self.steps
            .push(Step::InitGpuEncoderTeardownCond(mix, answer));
        answer
    }

    fn clear_tearing_down(&mut self, mix: usize) {
        self.steps.push(Step::ClearTearingDown(mix));
    }

    fn enter_graphics(&mut self) {
        self.steps.push(Step::EnterGraphics);
    }

    fn leave_graphics(&mut self) {
        self.steps.push(Step::LeaveGraphics);
    }

    fn init_gpu_conversion(&mut self, mix: usize) -> bool {
        let answer = self.answers.init_gpu_conversion;
        self.steps.push(Step::InitGpuConversion(mix, answer));
        answer
    }

    fn init_textures(&mut self, mix: usize) -> bool {
        let answer = self.answers.init_textures;
        self.steps.push(Step::InitTextures(mix, answer));
        answer
    }

    fn free_render_textures(&mut self, mix: usize) {
        self.steps.push(Step::FreeRenderTextures(mix));
    }

    fn destroy_gpu_encoder_teardown_cond(&mut self, mix: usize) {
        self.steps.push(Step::DestroyGpuEncoderTeardownCond(mix));
    }

    fn destroy_gpu_encoder_lifecycle_mutex(&mut self, mix: usize) {
        self.steps.push(Step::DestroyGpuEncoderLifecycleMutex(mix));
    }

    fn destroy_gpu_encoder_mutex(&mut self, mix: usize) {
        self.steps.push(Step::DestroyGpuEncoderMutex(mix));
    }

    fn close_video_output(&mut self, mix: usize) {
        self.steps.push(Step::CloseVideoOutput(mix));
    }

    fn log_invalid_video_parameters(&mut self) {
        self.steps.push(Step::LogInvalidVideoParameters);
    }

    fn log_video_output_open_failed(&mut self) {
        self.steps.push(Step::LogVideoOutputOpenFailed);
    }

    fn log_gpu_encoder_mutex_failed(&mut self) {
        self.steps.push(Step::LogGpuEncoderMutexFailed);
    }

    fn log_gpu_encoder_lifecycle_mutex_failed(&mut self) {
        self.steps.push(Step::LogGpuEncoderLifecycleMutexFailed);
    }

    fn log_gpu_encoder_teardown_cond_failed(&mut self) {
        self.steps.push(Step::LogGpuEncoderTeardownCondFailed);
    }

    fn log_gpu_conversion_textures_failed(&mut self) {
        self.steps.push(Step::LogGpuConversionTexturesFailed);
    }

    fn log_video_mix_textures_failed(&mut self) {
        self.steps.push(Step::LogVideoMixTexturesFailed);
    }

    fn alloc_mix(&mut self) -> usize {
        self.steps.push(Step::AllocMix);
        MIX
    }

    fn free_mix(&mut self, mix: usize) {
        self.steps.push(Step::FreeMix(mix));
    }
}

/// The steps before the mix lock: both mutexes marked, the video info built
/// and copied into the mix.
fn before_lock() -> Vec<Step> {
    vec![
        Step::MarkGpuEncoderMutex(MIX),
        Step::MarkGpuEncoderLifecycleMutex(MIX),
        Step::MakeVideoInfo(OVI),
        Step::CopyOvi(MIX, OVI),
    ]
}

/// The lock section: one count read, the FPS share only for a nonzero count,
/// the unlock always.
fn lock_section(mixes: usize) -> Vec<Step> {
    let mut steps = vec![Step::LockMixes, Step::MixCount(mixes)];
    if mixes != 0 {
        steps.push(Step::ShareMainFps(MIX));
    }
    steps.push(Step::UnlockMixes);
    steps
}

/// From the stored conversion flag through the video output open answering
/// `code`.
fn through_open(gpu_conversion: bool, code: i32) -> Vec<Step> {
    vec![
        Step::SetGpuConversion(MIX, OVI, gpu_conversion),
        Step::ClearActivity(MIX),
        Step::SetVideoMatrix(MIX),
        Step::OpenVideoOutput(MIX, code),
    ]
}

/// The three mutex and condition-variable initializations, with the answers
/// the fake gave.
fn primitives(encoder_mutex: bool, lifecycle_mutex: bool, teardown_cond: bool) -> Vec<Step> {
    vec![
        Step::InitGpuEncoderMutex(MIX, encoder_mutex),
        Step::InitGpuEncoderLifecycleMutex(MIX, lifecycle_mutex),
        Step::InitGpuEncoderTeardownCond(MIX, teardown_cond),
    ]
}

/// The `fail_gpu_encoder_teardown_cond` unwind: the condition variable, the
/// lifecycle mutex and the encoder mutex destroyed and marked, the video
/// output closed.
fn unwind_from_teardown_cond() -> Vec<Step> {
    vec![
        Step::DestroyGpuEncoderTeardownCond(MIX),
        Step::DestroyGpuEncoderLifecycleMutex(MIX),
        Step::MarkGpuEncoderLifecycleMutex(MIX),
        Step::DestroyGpuEncoderMutex(MIX),
        Step::MarkGpuEncoderMutex(MIX),
        Step::CloseVideoOutput(MIX),
    ]
}

/// Concatenates trace pieces.
fn chain(parts: Vec<Vec<Step>>) -> Vec<Step> {
    parts.into_iter().flatten().collect()
}

/// A run that takes every step up to the video output open, which answers
/// `code`.
fn through_open_trace(gpu_conversion: bool, code: i32) -> Vec<Step> {
    chain(vec![
        before_lock(),
        lock_section(0),
        through_open(gpu_conversion, code),
    ])
}

/// The complete success trace: `gpu_conversion` decides whether the
/// conversion-textures step sits between entering the context and the mix
/// textures.
fn success_trace(mixes: usize, gpu_conversion: bool) -> Vec<Step> {
    let mut steps = before_lock();
    steps.extend(lock_section(mixes));
    steps.extend(through_open(gpu_conversion, VIDEO_OUTPUT_SUCCESS));
    steps.extend(primitives(true, true, true));
    steps.push(Step::ClearTearingDown(MIX));
    steps.push(Step::EnterGraphics);
    if gpu_conversion {
        steps.push(Step::InitGpuConversion(MIX, true));
    }
    steps.push(Step::InitTextures(MIX, true));
    steps.push(Step::LeaveGraphics);
    steps
}

/// The steps `init_video_mix` takes on `fake`'s script alone.
fn init_only(fake: &Fake) -> Vec<Step> {
    let mut solo = Fake {
        answers: fake.answers.clone(),
        steps: Vec::new(),
    };
    init_video_mix(&mut solo, OVI, MIX);
    solo.steps
}

#[test]
fn the_constants_are_the_c_values() {
    assert_eq!(SUCCESS, 0);
    assert_eq!(FAIL, -1);
    assert_eq!(INVALID_PARAM, -3);
    assert_eq!(VIDEO_OUTPUT_SUCCESS, 0);
    assert_eq!(VIDEO_OUTPUT_INVALIDPARAM, -1);
}

#[test]
fn a_successful_init_takes_every_step_in_order() {
    let mut fake = Fake::default();

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), SUCCESS);
    assert_eq!(fake.steps, success_trace(0, false));
}

#[test]
fn the_conversion_textures_sit_between_entering_graphics_and_the_mix_textures() {
    let mut fake = Fake::default().gpu_conversion(true);

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), SUCCESS);
    assert_eq!(fake.steps, success_trace(0, true));
    let enter = fake
        .steps
        .iter()
        .position(|step| *step == Step::EnterGraphics)
        .expect("the graphics context");
    let conversion = fake
        .steps
        .iter()
        .position(|step| *step == Step::InitGpuConversion(MIX, true))
        .expect("the conversion textures");
    let textures = fake
        .steps
        .iter()
        .position(|step| *step == Step::InitTextures(MIX, true))
        .expect("the mix textures");
    let leave = fake
        .steps
        .iter()
        .position(|step| *step == Step::LeaveGraphics)
        .expect("leaving the graphics context");
    assert_eq!(
        (enter + 1, conversion + 1, textures + 1),
        (conversion, textures, leave),
        "the conversion runs first and the mix textures last, inside the context"
    );
}

#[test]
fn the_fps_is_shared_under_the_mix_lock_only_when_mixes_exist() {
    for mixes in [0, 1, 2] {
        let mut fake = Fake::default().mixes(mixes);

        assert_eq!(init_video_mix(&mut fake, OVI, MIX), SUCCESS);
        assert_eq!(fake.steps, success_trace(mixes, false), "{mixes} mixes");
        let lock = fake
            .steps
            .iter()
            .position(|step| *step == Step::LockMixes)
            .expect("the mix lock");
        let count = fake
            .steps
            .iter()
            .position(|step| *step == Step::MixCount(mixes))
            .expect("the count read");
        let share = fake
            .steps
            .iter()
            .position(|step| *step == Step::ShareMainFps(MIX));
        let unlock = fake
            .steps
            .iter()
            .position(|step| *step == Step::UnlockMixes)
            .expect("the unlock");
        assert_eq!(lock + 1, count, "one count read, under the lock");
        assert_eq!(
            share,
            (mixes != 0).then_some(count + 1),
            "the share follows the count read, and only for a nonzero count"
        );
        assert!(count < unlock, "the unlock comes after the count and share");
    }
}

#[test]
fn the_flag_returned_by_set_gpu_conversion_gates_the_conversion_step() {
    for on in [false, true] {
        let mut fake = Fake::default().gpu_conversion(on);

        assert_eq!(init_video_mix(&mut fake, OVI, MIX), SUCCESS);
        assert_eq!(
            fake.steps.contains(&Step::InitGpuConversion(MIX, true)),
            on,
            "the conversion textures are created exactly when the flag is set"
        );
    }
}

#[test]
fn invalid_video_parameters_are_logged_and_returned_without_an_unwind() {
    let mut fake = Fake::default().open(VIDEO_OUTPUT_INVALIDPARAM);

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), INVALID_PARAM);
    let mut expected = through_open_trace(false, VIDEO_OUTPUT_INVALIDPARAM);
    expected.push(Step::LogInvalidVideoParameters);
    assert_eq!(fake.steps, expected);
    assert_eq!(
        fake.steps.last(),
        Some(&Step::LogInvalidVideoParameters),
        "nothing follows the log"
    );
}

#[test]
fn other_open_failures_are_logged_and_returned_without_closing_the_output() {
    for code in [-2, 1, -100] {
        let mut fake = Fake::default().open(code);

        assert_eq!(init_video_mix(&mut fake, OVI, MIX), FAIL, "code {code}");
        let mut expected = through_open_trace(false, code);
        expected.push(Step::LogVideoOutputOpenFailed);
        assert_eq!(fake.steps, expected);
        assert!(!fake.steps.contains(&Step::CloseVideoOutput(MIX)));
    }
}

#[test]
fn an_encoder_mutex_failure_unwinds_to_the_video_output() {
    let mut fake = Fake::default().encoder_mutex(false);

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), FAIL);
    let expected = chain(vec![
        through_open_trace(false, VIDEO_OUTPUT_SUCCESS),
        vec![
            Step::InitGpuEncoderMutex(MIX, false),
            Step::LogGpuEncoderMutexFailed,
            Step::CloseVideoOutput(MIX),
        ],
    ]);
    assert_eq!(fake.steps, expected);
}

#[test]
fn a_lifecycle_mutex_failure_destroys_the_encoder_mutex() {
    let mut fake = Fake::default().lifecycle_mutex(false);

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), FAIL);
    let expected = chain(vec![
        through_open_trace(false, VIDEO_OUTPUT_SUCCESS),
        vec![
            Step::InitGpuEncoderMutex(MIX, true),
            Step::InitGpuEncoderLifecycleMutex(MIX, false),
            Step::LogGpuEncoderLifecycleMutexFailed,
            Step::DestroyGpuEncoderMutex(MIX),
            Step::MarkGpuEncoderMutex(MIX),
            Step::CloseVideoOutput(MIX),
        ],
    ]);
    assert_eq!(fake.steps, expected);
}

#[test]
fn a_teardown_cond_failure_unwinds_the_lifecycle_and_encoder_mutexes() {
    let mut fake = Fake::default().teardown_cond(false);

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), FAIL);
    let expected = chain(vec![
        through_open_trace(false, VIDEO_OUTPUT_SUCCESS),
        primitives(true, true, false),
        vec![
            Step::LogGpuEncoderTeardownCondFailed,
            Step::DestroyGpuEncoderLifecycleMutex(MIX),
            Step::MarkGpuEncoderLifecycleMutex(MIX),
            Step::DestroyGpuEncoderMutex(MIX),
            Step::MarkGpuEncoderMutex(MIX),
            Step::CloseVideoOutput(MIX),
        ],
    ]);
    assert_eq!(fake.steps, expected);
    assert!(
        !fake
            .steps
            .contains(&Step::DestroyGpuEncoderTeardownCond(MIX))
    );
    assert!(!fake.steps.contains(&Step::ClearTearingDown(MIX)));
    assert!(!fake.steps.contains(&Step::EnterGraphics));
}

#[test]
fn the_tearing_down_flag_is_cleared_after_the_cond_init_and_before_graphics() {
    let mut fake = Fake::default();

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), SUCCESS);
    let cond = fake
        .steps
        .iter()
        .position(|step| *step == Step::InitGpuEncoderTeardownCond(MIX, true))
        .expect("the condition variable");
    let clear = fake
        .steps
        .iter()
        .position(|step| *step == Step::ClearTearingDown(MIX))
        .expect("the tearing-down reset");
    let enter = fake
        .steps
        .iter()
        .position(|step| *step == Step::EnterGraphics)
        .expect("the graphics context");
    assert_eq!((cond + 1, clear + 1), (clear, enter));

    for mut fake in [
        Fake::default().encoder_mutex(false),
        Fake::default().lifecycle_mutex(false),
        Fake::default().teardown_cond(false),
    ] {
        assert_eq!(init_video_mix(&mut fake, OVI, MIX), FAIL);
        assert!(!fake.steps.contains(&Step::ClearTearingDown(MIX)));
        assert!(!fake.steps.contains(&Step::EnterGraphics));
    }
}

#[test]
fn a_gpu_conversion_failure_releases_the_textures_and_unwinds_the_cond() {
    let mut fake = Fake::default().gpu_conversion(true).conversion_step(false);

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), FAIL);
    let expected = chain(vec![
        through_open_trace(true, VIDEO_OUTPUT_SUCCESS),
        primitives(true, true, true),
        vec![
            Step::ClearTearingDown(MIX),
            Step::EnterGraphics,
            Step::InitGpuConversion(MIX, false),
            Step::LeaveGraphics,
            Step::FreeRenderTextures(MIX),
            Step::LogGpuConversionTexturesFailed,
        ],
        unwind_from_teardown_cond(),
    ]);
    assert_eq!(fake.steps, expected);
    assert!(!fake.steps.contains(&Step::InitTextures(MIX, true)));
}

#[test]
fn a_texture_failure_releases_the_textures_and_unwinds_the_cond() {
    let mut fake = Fake::default().textures(false);

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), FAIL);
    let expected = chain(vec![
        through_open_trace(false, VIDEO_OUTPUT_SUCCESS),
        primitives(true, true, true),
        vec![
            Step::ClearTearingDown(MIX),
            Step::EnterGraphics,
            Step::InitTextures(MIX, false),
            Step::LeaveGraphics,
            Step::FreeRenderTextures(MIX),
            Step::LogVideoMixTexturesFailed,
        ],
        unwind_from_teardown_cond(),
    ]);
    assert_eq!(fake.steps, expected);
}

#[test]
fn a_texture_failure_after_the_conversion_keeps_the_conversion_step() {
    let mut fake = Fake::default().gpu_conversion(true).textures(false);

    assert_eq!(init_video_mix(&mut fake, OVI, MIX), FAIL);
    let expected = chain(vec![
        through_open_trace(true, VIDEO_OUTPUT_SUCCESS),
        primitives(true, true, true),
        vec![
            Step::ClearTearingDown(MIX),
            Step::EnterGraphics,
            Step::InitGpuConversion(MIX, true),
            Step::InitTextures(MIX, false),
            Step::LeaveGraphics,
            Step::FreeRenderTextures(MIX),
            Step::LogVideoMixTexturesFailed,
        ],
        unwind_from_teardown_cond(),
    ]);
    assert_eq!(fake.steps, expected);
}

#[test]
fn create_video_mix_allocates_first_and_initializes_that_mix() {
    let mut fake = Fake::default();

    assert_eq!(create_video_mix(&mut fake, OVI), Some(MIX));
    let mut expected = vec![Step::AllocMix];
    expected.extend(success_trace(0, false));
    assert_eq!(fake.steps, expected);
    assert!(!fake.steps.contains(&Step::FreeMix(MIX)));
}

#[test]
fn create_video_mix_frees_the_mix_as_the_very_last_step_on_every_failure() {
    let failures = [
        (
            "invalid parameters",
            Fake::default().open(VIDEO_OUTPUT_INVALIDPARAM),
        ),
        ("an open failure", Fake::default().open(-2)),
        (
            "an encoder mutex failure",
            Fake::default().encoder_mutex(false),
        ),
        (
            "a lifecycle mutex failure",
            Fake::default().lifecycle_mutex(false),
        ),
        ("a cond failure", Fake::default().teardown_cond(false)),
        (
            "a conversion failure",
            Fake::default().gpu_conversion(true).conversion_step(false),
        ),
        ("a texture failure", Fake::default().textures(false)),
    ];
    for (name, mut fake) in failures {
        assert_eq!(create_video_mix(&mut fake, OVI), None, "{name}");
        assert_eq!(fake.steps.first(), Some(&Step::AllocMix), "{name}");
        assert_eq!(fake.steps.last(), Some(&Step::FreeMix(MIX)), "{name}");
        assert_eq!(
            fake.steps
                .iter()
                .filter(|step| **step == Step::FreeMix(MIX))
                .count(),
            1,
            "{name}"
        );
        let mut expected = vec![Step::AllocMix];
        expected.extend(init_only(&fake));
        expected.push(Step::FreeMix(MIX));
        assert_eq!(fake.steps, expected, "{name}");
    }
}
