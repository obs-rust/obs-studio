//! Tier 1 for `scene_transition_active()` and `source_has_audio()` through the
//! safe core. The transition model records each flag read, so the NULL check
//! (nothing read) and the audio-before-video short-circuit (the video flag
//! read only when the audio one is false) are pinned along with the answer.
//! The real transitions stay Tier 2 (test_scene_enum_sources,
//! test_sceneitem_do_transition, test_source_transition_audio,
//! test_scene_audio_window_steps, test_scene_item_render) and Tier 3.
use obs_scene::source_predicates::{
    SOURCE_AUDIO, SOURCE_COMPOSITE, TransitionState, has_audio, transition_active,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    Audio,
    Video,
}

#[derive(Debug, Default)]
struct Model {
    audio: bool,
    video: bool,
    reads: Vec<Read>,
}

impl TransitionState for Model {
    type Transition = ();

    fn transitioning_audio(&mut self, _transition: ()) -> bool {
        self.reads.push(Read::Audio);
        self.audio
    }

    fn transitioning_video(&mut self, _transition: ()) -> bool {
        self.reads.push(Read::Video);
        self.video
    }
}

fn run(present: bool, audio: bool, video: bool) -> (bool, Vec<Read>) {
    let mut m = Model {
        audio,
        video,
        ..Model::default()
    };
    let active = transition_active(&mut m, present.then_some(()));
    (active, m.reads)
}

#[test]
fn no_transition_is_inactive_and_reads_nothing() {
    for (audio, video) in [(false, false), (true, false), (false, true), (true, true)] {
        assert_eq!(run(false, audio, video), (false, vec![]));
    }
}

#[test]
fn audio_side_running_answers_without_reading_video() {
    assert_eq!(run(true, true, false), (true, vec![Read::Audio]));
    assert_eq!(run(true, true, true), (true, vec![Read::Audio]));
}

#[test]
fn video_side_is_read_only_when_audio_is_idle() {
    assert_eq!(
        run(true, false, true),
        (true, vec![Read::Audio, Read::Video])
    );
    assert_eq!(
        run(true, false, false),
        (false, vec![Read::Audio, Read::Video])
    );
}

#[test]
fn flag_values_match_obs_source_h() {
    assert_eq!(SOURCE_AUDIO, 0x2);
    assert_eq!(SOURCE_COMPOSITE, 0x40);
}

#[test]
fn audio_or_composite_flag_has_audio() {
    assert!(!has_audio(0));
    assert!(has_audio(SOURCE_AUDIO));
    assert!(has_audio(SOURCE_COMPOSITE));
    assert!(has_audio(SOURCE_AUDIO | SOURCE_COMPOSITE));
    // OBS_SOURCE_VIDEO, ASYNC, CUSTOM_DRAW, INTERACTION and the rest alone.
    let others = !(SOURCE_AUDIO | SOURCE_COMPOSITE);
    assert!(!has_audio(others));
    for bit in 0..32 {
        let flag = 1u32 << bit;
        assert_eq!(has_audio(flag), bit == 1 || bit == 6, "bit {bit}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn has_audio_is_the_two_bit_mask(flags: u32) {
        prop_assert_eq!(has_audio(flags), flags & 0x42 != 0);
    }

    #[test]
    fn transition_active_is_present_and_either_side(present: bool, audio: bool, video: bool) {
        let (active, reads) = run(present, audio, video);
        prop_assert_eq!(active, present && (audio || video));
        let expect = match (present, audio) {
            (false, _) => vec![],
            (true, true) => vec![Read::Audio],
            (true, false) => vec![Read::Audio, Read::Video],
        };
        prop_assert_eq!(reads, expect);
    }
}
