//! Tier 1 for `obs_output::encoder_set_video` (#6153): the cases of
//! `test/cmocka/test_encoder_set_video.c` on a model encoder, plus the order
//! of every read and write.
use core::ffi::CStr;
use obs_output::encoder_set_video::{ACTIVE, Encoder, INITIALIZED, NOT_VIDEO, bind, set_video};

const AUDIO: i32 = 0;
const VIDEO: i32 = 1;

/// A video: its index, 1 for 30/1 and 2 for 60000/1001.
type Video = u8;

fn fps_of(video: Video) -> (u32, u32) {
    match video {
        1 => (30, 1),
        2 => (60000, 1001),
        _ => (24, 1),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid,
    Kind,
    Active,
    Initialized,
    Warn(&'static CStr),
    HasOverride,
    Free(Option<(Video, u32)>),
    Fps(Video),
    Media(Option<Video>),
    Timebase(u32, u32),
    Divisor,
    Create(Video, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    null: bool,
    kind: i32,
    active: bool,
    initialized: bool,
    media: Option<Video>,
    timebase: (u32, u32),
    divisor: u32,
    /// The divisor output: its video and divisor.
    fps_override: Option<(Video, u32)>,
    calls: Vec<Call>,
}

impl Model {
    fn ready(divisor: u32) -> Self {
        Self {
            null: false,
            kind: VIDEO,
            active: false,
            initialized: false,
            media: None,
            timebase: (7, 90000),
            divisor,
            fps_override: None,
            calls: Vec::new(),
        }
    }

    /// The model without its call log.
    fn state(&self) -> Self {
        Self {
            calls: Vec::new(),
            ..self.clone()
        }
    }
}

impl Encoder for Model {
    type Video = Video;

    fn valid(&mut self) -> bool {
        self.calls.push(Call::Valid);
        !self.null
    }
    fn kind(&mut self) -> i32 {
        self.calls.push(Call::Kind);
        self.kind
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn initialized(&mut self) -> bool {
        self.calls.push(Call::Initialized);
        self.initialized
    }
    fn warn(&mut self, format: &'static CStr) {
        self.calls.push(Call::Warn(format));
    }
    fn has_override(&mut self) -> bool {
        self.calls.push(Call::HasOverride);
        self.fps_override.is_some()
    }
    fn free_override(&mut self) {
        self.calls.push(Call::Free(self.fps_override));
        self.fps_override = None;
    }
    fn fps(&mut self, video: Video) -> (u32, u32) {
        self.calls.push(Call::Fps(video));
        fps_of(video)
    }
    fn set_media(&mut self, video: Option<Video>) {
        self.calls.push(Call::Media(video));
        self.media = video;
    }
    fn set_timebase(&mut self, num: u32, den: u32) {
        self.calls.push(Call::Timebase(num, den));
        self.timebase = (num, den);
    }
    fn divisor(&mut self) -> u32 {
        self.calls.push(Call::Divisor);
        self.divisor
    }
    fn create_override(&mut self, video: Video, divisor: u32) {
        self.calls.push(Call::Create(video, divisor));
        // video_output_create_with_frame_rate_divisor() makes none for 1.
        self.fps_override = (divisor > 1).then_some((video, divisor));
    }
}

const MEDIA: [Option<Video>; 3] = [None, Some(1), Some(2)];

#[test]
fn null_encoder_only_logs() {
    for video in MEDIA {
        let mut encoder = Model::ready(2);
        encoder.null = true;
        set_video(&mut encoder, video);
        assert_eq!(encoder.calls, [Call::Valid]);
    }
}

#[test]
fn refusals_in_order_change_nothing() {
    for kind in [AUDIO, VIDEO] {
        for active in [false, true] {
            for initialized in [false, true] {
                if kind == VIDEO && !active && !initialized {
                    continue;
                }
                for old in MEDIA {
                    for next in MEDIA {
                        let mut encoder = Model::ready(2);
                        encoder.kind = kind;
                        encoder.active = active;
                        encoder.initialized = initialized;
                        encoder.media = old;
                        encoder.fps_override = Some((9, 2));
                        let before = encoder.state();
                        set_video(&mut encoder, next);
                        let expected: &[Call] = if kind != VIDEO {
                            &[Call::Valid, Call::Kind, Call::Warn(NOT_VIDEO)]
                        } else if active {
                            &[Call::Valid, Call::Kind, Call::Active, Call::Warn(ACTIVE)]
                        } else {
                            &[
                                Call::Valid,
                                Call::Kind,
                                Call::Active,
                                Call::Initialized,
                                Call::Warn(INITIALIZED),
                            ]
                        };
                        assert_eq!(encoder.calls, expected);
                        assert_eq!(encoder.state(), before);
                    }
                }
            }
        }
    }
}

/// Every encoder type other than video is refused as not a video encoder.
#[test]
fn any_other_type_is_not_video() {
    for kind in [-1, AUDIO, 2, 7, i32::MIN, i32::MAX] {
        let mut encoder = Model::ready(0);
        encoder.kind = kind;
        set_video(&mut encoder, Some(1));
        assert_eq!(
            encoder.calls,
            [Call::Valid, Call::Kind, Call::Warn(NOT_VIDEO)]
        );
        assert_eq!(encoder.media, None);
    }
}

#[test]
fn accepted_binds_media_timebase_and_override() {
    for divisor in [0, 1, 2, 5] {
        for old in MEDIA {
            for next in MEDIA {
                let mut encoder = Model::ready(divisor);
                encoder.media = old;
                set_video(&mut encoder, next);
                assert_eq!(encoder.media, next);
                match next {
                    Some(video) => {
                        let (num, den) = fps_of(video);
                        assert_eq!(encoder.timebase, (den, num));
                        let expected = (divisor > 1).then_some((video, divisor));
                        assert_eq!(encoder.fps_override, expected);
                    }
                    None => {
                        assert_eq!(encoder.timebase, (0, 0));
                        assert_eq!(encoder.fps_override, None);
                    }
                }
                assert!(!encoder.calls.iter().any(|c| matches!(c, Call::Warn(_))));

                set_video(&mut encoder, None);
                assert_eq!(encoder.media, None);
                assert_eq!(encoder.timebase, (0, 0));
                assert_eq!(encoder.fps_override, None);
            }
        }
    }
}

#[test]
fn call_order_with_a_video() {
    let mut encoder = Model::ready(3);
    encoder.fps_override = Some((1, 2));
    set_video(&mut encoder, Some(2));
    assert_eq!(
        encoder.calls,
        [
            Call::Valid,
            Call::Kind,
            Call::Active,
            Call::Initialized,
            Call::HasOverride,
            Call::Free(Some((1, 2))),
            Call::Fps(2),
            Call::Media(Some(2)),
            Call::Timebase(1001, 60000),
            Call::Divisor,
            Call::Create(2, 3),
        ]
    );
}

#[test]
fn call_order_without_a_video() {
    let mut encoder = Model::ready(3);
    encoder.fps_override = Some((1, 2));
    encoder.media = Some(1);
    set_video(&mut encoder, None);
    assert_eq!(
        encoder.calls,
        [
            Call::Valid,
            Call::Kind,
            Call::Active,
            Call::Initialized,
            Call::HasOverride,
            Call::Free(Some((1, 2))),
            Call::Media(None),
            Call::Timebase(0, 0),
        ]
    );
}

/// No divisor output to free: only the check; divisor 0: no create.
#[test]
fn nothing_to_free_and_divisor_zero() {
    let mut encoder = Model::ready(0);
    bind(&mut encoder, Some(1));
    assert_eq!(
        encoder.calls,
        [
            Call::HasOverride,
            Call::Fps(1),
            Call::Media(Some(1)),
            Call::Timebase(1, 30),
            Call::Divisor,
        ]
    );
}

/// The binding alone, as the video mix and rebinding paths call it: no
/// refusal, even for an active, initialized or audio encoder.
#[test]
fn bind_skips_the_refusals() {
    let mut encoder = Model::ready(2);
    encoder.kind = AUDIO;
    encoder.active = true;
    encoder.initialized = true;
    bind(&mut encoder, Some(1));
    assert_eq!(encoder.media, Some(1));
    assert_eq!(encoder.timebase, (1, 30));
    assert_eq!(encoder.fps_override, Some((1, 2)));
    assert_eq!(encoder.calls[0], Call::HasOverride);
}

/// Each call replaces the output, with the divisor held at that call; the
/// same video again still makes a new one.
#[test]
fn replace_follows_the_current_divisor() {
    let mut encoder = Model::ready(2);
    set_video(&mut encoder, Some(1));
    assert_eq!(encoder.fps_override, Some((1, 2)));
    encoder.calls.clear();
    set_video(&mut encoder, Some(1));
    assert!(encoder.calls.contains(&Call::Free(Some((1, 2)))));
    assert!(encoder.calls.contains(&Call::Create(1, 2)));
    encoder.divisor = 3;
    set_video(&mut encoder, Some(2));
    assert_eq!(encoder.fps_override, Some((2, 3)));
    assert_eq!(encoder.timebase, (1001, 60000));
    encoder.divisor = 1;
    set_video(&mut encoder, Some(1));
    assert_eq!(encoder.fps_override, None);
    assert_eq!(encoder.media, Some(1));
}
