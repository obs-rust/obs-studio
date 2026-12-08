//! Tier 1 for `obs_output::encoder_set_audio` (#5653): the cases of
//! `test/cmocka/test_encoder_set_audio.c` on a model encoder, plus the order
//! of every read and write.
use core::ffi::CStr;
use obs_output::encoder_set_audio::{ACTIVE, Encoder, NOT_AUDIO, set_audio};

const AUDIO: i32 = 0;
const VIDEO: i32 = 1;

/// An audio: its index, 1 for 48000 Hz and 2 for 44100 Hz.
type Audio = u8;

fn rate_of(audio: Audio) -> u32 {
    match audio {
        1 => 48000,
        2 => 44100,
        _ => 8000,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid,
    Kind,
    Active,
    Warn(&'static CStr),
    Media(Option<Audio>),
    Rate(Audio),
    Timebase(u32, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    null: bool,
    kind: i32,
    active: bool,
    /// Never read by the setter.
    initialized: bool,
    media: Option<Audio>,
    timebase: (u32, u32),
    calls: Vec<Call>,
}

impl Model {
    fn ready() -> Self {
        Self {
            null: false,
            kind: AUDIO,
            active: false,
            initialized: false,
            media: None,
            timebase: (7, 90000),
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
    type Audio = Audio;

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
    fn warn(&mut self, format: &'static CStr) {
        self.calls.push(Call::Warn(format));
    }
    fn set_media(&mut self, audio: Option<Audio>) {
        self.calls.push(Call::Media(audio));
        self.media = audio;
    }
    fn sample_rate(&mut self, audio: Audio) -> u32 {
        self.calls.push(Call::Rate(audio));
        rate_of(audio)
    }
    fn set_timebase(&mut self, num: u32, den: u32) {
        self.calls.push(Call::Timebase(num, den));
        self.timebase = (num, den);
    }
}

const MEDIA: [Option<Audio>; 3] = [None, Some(1), Some(2)];

#[test]
fn null_encoder_only_logs() {
    for audio in MEDIA {
        let mut encoder = Model::ready();
        encoder.null = true;
        set_audio(&mut encoder, audio);
        assert_eq!(encoder.calls, [Call::Valid]);
    }
}

/// The cmocka grid: type, active, initialized, old and new media. The type
/// refusal wins over the active one; initialized never refuses.
#[test]
fn cmocka_grid() {
    for kind in [AUDIO, VIDEO] {
        for active in [false, true] {
            for initialized in [false, true] {
                for old in MEDIA {
                    for next in MEDIA {
                        let mut encoder = Model::ready();
                        encoder.kind = kind;
                        encoder.active = active;
                        encoder.initialized = initialized;
                        encoder.media = old;
                        let before = encoder.state();
                        set_audio(&mut encoder, next);
                        if kind != AUDIO {
                            assert_eq!(
                                encoder.calls,
                                [Call::Valid, Call::Kind, Call::Warn(NOT_AUDIO)]
                            );
                            assert_eq!(encoder.state(), before);
                        } else if active {
                            assert_eq!(
                                encoder.calls,
                                [Call::Valid, Call::Kind, Call::Active, Call::Warn(ACTIVE)]
                            );
                            assert_eq!(encoder.state(), before);
                        } else {
                            let expected = Model {
                                media: next,
                                timebase: match next {
                                    Some(audio) => (1, rate_of(audio)),
                                    None => (0, 0),
                                },
                                ..before
                            };
                            assert_eq!(encoder.state(), expected);
                            assert!(!encoder.calls.iter().any(|c| matches!(c, Call::Warn(_))));
                        }
                    }
                }
            }
        }
    }
}

/// Every encoder type other than audio is refused as not an audio encoder,
/// before the active flag is read.
#[test]
fn any_other_type_is_not_audio() {
    for kind in [-1, VIDEO, 2, 7, i32::MIN, i32::MAX] {
        let mut encoder = Model::ready();
        encoder.kind = kind;
        encoder.active = true;
        set_audio(&mut encoder, Some(1));
        assert_eq!(
            encoder.calls,
            [Call::Valid, Call::Kind, Call::Warn(NOT_AUDIO)]
        );
        assert_eq!(encoder.media, None);
    }
}

/// With an audio, the media is stored before the sample rate is asked.
#[test]
fn call_order_with_an_audio() {
    let mut encoder = Model::ready();
    encoder.initialized = true;
    set_audio(&mut encoder, Some(2));
    assert_eq!(
        encoder.calls,
        [
            Call::Valid,
            Call::Kind,
            Call::Active,
            Call::Media(Some(2)),
            Call::Rate(2),
            Call::Timebase(1, 44100),
        ]
    );
}

#[test]
fn call_order_without_an_audio() {
    let mut encoder = Model::ready();
    encoder.media = Some(1);
    set_audio(&mut encoder, None);
    assert_eq!(
        encoder.calls,
        [
            Call::Valid,
            Call::Kind,
            Call::Active,
            Call::Media(None),
            Call::Timebase(0, 0),
        ]
    );
}

/// The same audio again still refreshes both timebase fields; another
/// audio asks its own rate.
#[test]
fn rebinding_refreshes_the_timebase() {
    let mut encoder = Model::ready();
    encoder.media = Some(1);
    encoder.timebase = (3, 5);
    set_audio(&mut encoder, Some(1));
    assert_eq!(encoder.timebase, (1, 48000));
    encoder.calls.clear();
    set_audio(&mut encoder, Some(0));
    assert_eq!(encoder.timebase, (1, 8000));
    assert!(encoder.calls.contains(&Call::Rate(0)));
}
