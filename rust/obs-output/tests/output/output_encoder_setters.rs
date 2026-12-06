//! Tier 1 for `obs_output::output_encoder_setters` (#6200): the cases of
//! `test/cmocka/test_output_video_encoder_setters.c` and
//! `test/cmocka/test_output_audio_encoder_setter.c` on a model output, plus
//! the order of every read and write.
use core::ffi::CStr;
use obs_output::output_encoder_setters::{
    AUDIO_ACTIVE, NOT_AUDIO, NOT_VIDEO, Output, SET_AUDIO, SET_VIDEO, SET_VIDEO2, VIDEO_ACTIVE,
    set_audio_encoder, set_video_encoder, set_video_encoder2,
};
use obs_output::output_slots::SlotKind;

const AUDIO: i32 = 0;
const VIDEO: i32 = 1;
const ENCODED: u32 = 1 << 2;
const VIDEO_FLAG: u32 = 1 << 0;
const AUDIO_FLAG: u32 = 1 << 1;
const MULTI_AUDIO: u32 = 1 << 4;
const MULTI_VIDEO: u32 = 1 << 6;

/// An encoder: its index into [`Model::types`].
type Enc = u8;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    FlagEncoded(&'static CStr),
    FlagKind(SlotKind, &'static CStr),
    Type(Enc),
    Warn(&'static CStr),
    Active,
    WarnActive(SlotKind, &'static CStr, usize),
    Flags,
    Slot(SlotKind, usize),
    Remove(Option<Enc>),
    Release(Option<Enc>),
    GetRef(Option<Enc>),
    Store(SlotKind, usize, Option<Enc>),
    Add(Option<Enc>),
    DestroyCaption(usize),
    CreateCaption(usize),
    ClearCaption(usize),
    ScaledWidth,
    ScaledHeight,
    SetScaled(Enc, u32, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    null: bool,
    flags: u32,
    active: bool,
    /// Each encoder's `info.type`.
    types: Vec<i32>,
    /// Encoders being destroyed: `obs_encoder_get_ref()` gives NULL.
    dying: Vec<Enc>,
    video: [Option<Enc>; 10],
    audio: [Option<Enc>; 6],
    /// Each video slot's caption track: `Some(n)` for the n-th track made.
    captions: [Option<u32>; 10],
    made: u32,
    scaled: (u32, u32),
    calls: Vec<Call>,
}

impl Model {
    fn new(flags: u32) -> Self {
        Self {
            null: false,
            flags,
            active: false,
            types: vec![VIDEO, VIDEO, AUDIO, AUDIO, 7],
            dying: Vec::new(),
            video: [None; 10],
            audio: [None; 6],
            captions: [None; 10],
            made: 0,
            scaled: (0, 0),
            calls: Vec::new(),
        }
    }

    fn video() -> Self {
        Self::new(ENCODED | VIDEO_FLAG)
    }

    fn audio() -> Self {
        Self::new(ENCODED | AUDIO_FLAG)
    }

    fn take_calls(&mut self) -> Vec<Call> {
        core::mem::take(&mut self.calls)
    }
}

impl Output for Model {
    type Encoder = Enc;

    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn flag_encoded(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::FlagEncoded(func));
        self.flags & ENCODED != 0
    }
    fn flag_kind(&mut self, kind: SlotKind, func: &'static CStr) -> bool {
        self.calls.push(Call::FlagKind(kind, func));
        let flag = match kind {
            SlotKind::Video => VIDEO_FLAG,
            SlotKind::Audio => AUDIO_FLAG,
        };
        self.flags & flag != 0
    }
    fn encoder_type(&mut self, encoder: Enc) -> i32 {
        self.calls.push(Call::Type(encoder));
        self.types[usize::from(encoder)]
    }
    fn warn(&mut self, format: &'static CStr) {
        self.calls.push(Call::Warn(format));
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn warn_active(&mut self, kind: SlotKind, func: &'static CStr, idx: usize) {
        self.calls.push(Call::WarnActive(kind, func, idx));
    }
    fn flags(&mut self) -> u32 {
        self.calls.push(Call::Flags);
        self.flags
    }
    fn slot(&mut self, kind: SlotKind, idx: usize) -> Option<Enc> {
        self.calls.push(Call::Slot(kind, idx));
        match kind {
            SlotKind::Video => self.video[idx],
            SlotKind::Audio => self.audio[idx],
        }
    }
    fn remove_output(&mut self, encoder: Option<Enc>) {
        self.calls.push(Call::Remove(encoder));
    }
    fn release(&mut self, encoder: Option<Enc>) {
        self.calls.push(Call::Release(encoder));
    }
    fn get_ref(&mut self, encoder: Option<Enc>) -> Option<Enc> {
        self.calls.push(Call::GetRef(encoder));
        encoder.filter(|e| !self.dying.contains(e))
    }
    fn store(&mut self, kind: SlotKind, idx: usize, encoder: Option<Enc>) {
        self.calls.push(Call::Store(kind, idx, encoder));
        match kind {
            SlotKind::Video => self.video[idx] = encoder,
            SlotKind::Audio => self.audio[idx] = encoder,
        }
    }
    fn add_output(&mut self, encoder: Option<Enc>) {
        self.calls.push(Call::Add(encoder));
    }
    fn destroy_caption(&mut self, idx: usize) {
        self.calls.push(Call::DestroyCaption(idx));
        self.captions[idx] = None;
    }
    fn create_caption(&mut self, idx: usize) {
        self.calls.push(Call::CreateCaption(idx));
        self.made += 1;
        self.captions[idx] = Some(self.made);
    }
    fn clear_caption(&mut self, idx: usize) {
        self.calls.push(Call::ClearCaption(idx));
        self.captions[idx] = None;
    }
    fn scaled_width(&mut self) -> u32 {
        self.calls.push(Call::ScaledWidth);
        self.scaled.0
    }
    fn scaled_height(&mut self) -> u32 {
        self.calls.push(Call::ScaledHeight);
        self.scaled.1
    }
    fn set_scaled_size(&mut self, encoder: Enc, width: u32, height: u32) {
        self.calls.push(Call::SetScaled(encoder, width, height));
    }
}

#[test]
fn a_null_output_stops_at_its_check() {
    let mut m = Model::video();
    m.null = true;
    set_video_encoder(&mut m, Some(0));
    assert_eq!(m.take_calls(), [Call::Valid(SET_VIDEO)]);
    set_video_encoder2(&mut m, Some(0), 0);
    assert_eq!(m.take_calls(), [Call::Valid(SET_VIDEO2)]);
    set_audio_encoder(&mut m, Some(2), 0);
    assert_eq!(m.take_calls(), [Call::Valid(SET_AUDIO)]);
}

#[test]
fn the_wrapper_checks_twice_then_sets_index_0() {
    let mut m = Model::video();
    set_video_encoder(&mut m, Some(1));
    assert_eq!(
        m.take_calls(),
        [
            Call::Valid(SET_VIDEO),
            Call::Valid(SET_VIDEO2),
            Call::FlagEncoded(SET_VIDEO2),
            Call::FlagKind(SlotKind::Video, SET_VIDEO2),
            Call::Type(1),
            Call::Active,
            Call::Flags,
            Call::Slot(SlotKind::Video, 0),
            Call::Remove(None),
            Call::Release(None),
            Call::GetRef(Some(1)),
            Call::Store(SlotKind::Video, 0, Some(1)),
            Call::Add(Some(1)),
            Call::DestroyCaption(0),
            Call::CreateCaption(0),
            Call::ScaledWidth,
        ]
    );
    assert_eq!(m.video[0], Some(1));
    assert_eq!(m.captions[0], Some(1));
}

#[test]
fn a_raw_output_stops_at_the_encoded_flag() {
    let mut m = Model::new(VIDEO_FLAG | AUDIO_FLAG);
    set_video_encoder2(&mut m, Some(0), 0);
    assert_eq!(
        m.take_calls(),
        [Call::Valid(SET_VIDEO2), Call::FlagEncoded(SET_VIDEO2)]
    );
    set_audio_encoder(&mut m, Some(2), 0);
    assert_eq!(
        m.take_calls(),
        [Call::Valid(SET_AUDIO), Call::FlagEncoded(SET_AUDIO)]
    );
}

#[test]
fn a_missing_kind_flag_stops_after_the_encoded_flag() {
    let mut m = Model::audio();
    set_video_encoder2(&mut m, Some(0), 0);
    assert_eq!(
        m.take_calls(),
        [
            Call::Valid(SET_VIDEO2),
            Call::FlagEncoded(SET_VIDEO2),
            Call::FlagKind(SlotKind::Video, SET_VIDEO2),
        ]
    );
    let mut m = Model::video();
    set_audio_encoder(&mut m, Some(2), 0);
    assert_eq!(
        m.take_calls(),
        [
            Call::Valid(SET_AUDIO),
            Call::FlagEncoded(SET_AUDIO),
            Call::FlagKind(SlotKind::Audio, SET_AUDIO),
        ]
    );
}

#[test]
fn the_wrong_type_warns_before_the_active_check() {
    let mut m = Model::new(ENCODED | VIDEO_FLAG | AUDIO_FLAG);
    m.active = true;
    for wrong in [2, 4] {
        set_video_encoder2(&mut m, Some(wrong), 0);
        let calls = m.take_calls();
        assert_eq!(calls[3..], [Call::Type(wrong), Call::Warn(NOT_VIDEO)]);
    }
    for wrong in [0, 4] {
        set_audio_encoder(&mut m, Some(wrong), 0);
        let calls = m.take_calls();
        assert_eq!(calls[3..], [Call::Type(wrong), Call::Warn(NOT_AUDIO)]);
    }
    assert_eq!(m.video, [None; 10]);
    assert_eq!(m.audio, [None; 6]);
}

#[test]
fn an_active_output_warns_with_the_index() {
    let mut m = Model::new(ENCODED | VIDEO_FLAG | AUDIO_FLAG | MULTI_AUDIO);
    m.active = true;
    set_video_encoder2(&mut m, None, 3);
    assert_eq!(
        m.take_calls()[3..],
        [
            Call::Active,
            Call::WarnActive(SlotKind::Video, SET_VIDEO2, 3)
        ]
    );
    set_audio_encoder(&mut m, Some(3), 5);
    assert_eq!(
        m.take_calls()[3..],
        [
            Call::Type(3),
            Call::Active,
            Call::WarnActive(SlotKind::Audio, SET_AUDIO, 5)
        ]
    );
}

#[test]
fn the_active_formats_name_their_arguments() {
    assert_eq!(
        VIDEO_ACTIVE.to_bytes(),
        b"%s: tried to set video encoder on output \"%s\" while the output is still active!"
    );
    assert_eq!(
        AUDIO_ACTIVE.to_bytes(),
        b"%s: tried to set audio encoder %d on output \"%s\" while the output is still active!"
    );
}

#[test]
fn an_index_the_flags_refuse_is_silent() {
    for (flags, idx) in [
        (ENCODED | VIDEO_FLAG, 1),
        (ENCODED | VIDEO_FLAG | MULTI_VIDEO, 10),
        (ENCODED | VIDEO_FLAG | MULTI_AUDIO, 1),
    ] {
        let mut m = Model::new(flags);
        set_video_encoder2(&mut m, Some(0), idx);
        assert_eq!(
            m.take_calls().last(),
            Some(&Call::Flags),
            "{flags:#x} {idx}"
        );
    }
    for (flags, idx) in [
        (ENCODED | AUDIO_FLAG, 1),
        (ENCODED | AUDIO_FLAG | MULTI_AUDIO, 6),
        (ENCODED | AUDIO_FLAG | MULTI_VIDEO, 2),
    ] {
        let mut m = Model::new(flags);
        set_audio_encoder(&mut m, Some(2), idx);
        assert_eq!(
            m.take_calls().last(),
            Some(&Call::Flags),
            "{flags:#x} {idx}"
        );
    }
}

#[test]
fn a_multitrack_index_reaches_its_slot() {
    let mut m = Model::new(ENCODED | VIDEO_FLAG | MULTI_VIDEO);
    m.scaled = (1280, 720);
    set_video_encoder2(&mut m, Some(0), 9);
    assert_eq!(m.video[9], Some(0));
    assert_eq!(m.captions[9], Some(1));
    // Not the default index: the scaled size is never asked for.
    assert!(!m.calls.contains(&Call::ScaledWidth));

    let mut m = Model::new(ENCODED | AUDIO_FLAG | MULTI_AUDIO);
    set_audio_encoder(&mut m, Some(3), 5);
    assert_eq!(m.audio[5], Some(3));
}

#[test]
fn the_same_encoder_is_a_no_op() {
    let mut m = Model::video();
    m.video[0] = Some(1);
    m.captions[0] = Some(9);
    set_video_encoder2(&mut m, Some(1), 0);
    assert_eq!(m.take_calls().last(), Some(&Call::Slot(SlotKind::Video, 0)));
    assert_eq!(m.captions[0], Some(9));

    let mut m = Model::audio();
    set_audio_encoder(&mut m, None, 0);
    assert_eq!(m.take_calls().last(), Some(&Call::Slot(SlotKind::Audio, 0)));
}

#[test]
fn a_replacement_detaches_and_releases_the_old_encoder_first() {
    let mut m = Model::audio();
    m.audio[0] = Some(2);
    set_audio_encoder(&mut m, Some(3), 0);
    assert_eq!(
        m.take_calls()[6..],
        [
            Call::Slot(SlotKind::Audio, 0),
            Call::Remove(Some(2)),
            Call::Release(Some(2)),
            Call::GetRef(Some(3)),
            Call::Store(SlotKind::Audio, 0, Some(3)),
            Call::Add(Some(3)),
        ]
    );
}

#[test]
fn clearing_a_slot_stores_null_and_clears_the_caption() {
    let mut m = Model::video();
    m.video[0] = Some(0);
    m.captions[0] = Some(4);
    m.scaled = (1920, 1080);
    set_video_encoder2(&mut m, None, 0);
    assert_eq!(
        m.take_calls()[3..],
        [
            Call::Active,
            Call::Flags,
            Call::Slot(SlotKind::Video, 0),
            Call::Remove(Some(0)),
            Call::Release(Some(0)),
            Call::GetRef(None),
            Call::Store(SlotKind::Video, 0, None),
            Call::Add(None),
            Call::DestroyCaption(0),
            Call::ClearCaption(0),
        ]
    );
    assert_eq!(m.captions[0], None);
}

#[test]
fn a_dying_encoder_leaves_the_slot_empty_without_a_caption() {
    let mut m = Model::video();
    m.dying.push(1);
    m.scaled = (1920, 1080);
    set_video_encoder2(&mut m, Some(1), 0);
    let calls = m.take_calls();
    assert_eq!(
        calls[calls.len() - 4..],
        [
            Call::Store(SlotKind::Video, 0, None),
            Call::Add(None),
            Call::DestroyCaption(0),
            Call::ClearCaption(0),
        ]
    );
    assert_eq!(m.video[0], None);

    let mut m = Model::audio();
    m.dying.push(2);
    set_audio_encoder(&mut m, Some(2), 0);
    assert_eq!(m.audio[0], None);
    assert_eq!(m.take_calls().last(), Some(&Call::Add(None)));
}

#[test]
fn the_default_index_takes_the_scaled_size_when_both_axes_are_set() {
    for (scaled, expected) in [
        ((0, 720), vec![Call::ScaledWidth]),
        ((1280, 0), vec![Call::ScaledWidth, Call::ScaledHeight]),
        (
            (1280, 720),
            vec![
                Call::ScaledWidth,
                Call::ScaledHeight,
                Call::SetScaled(0, 1280, 720),
            ],
        ),
    ] {
        let mut m = Model::video();
        m.scaled = scaled;
        set_video_encoder2(&mut m, Some(0), 0);
        let calls = m.take_calls();
        let tail = calls
            .iter()
            .position(|c| *c == Call::CreateCaption(0))
            .map(|i| &calls[i + 1..]);
        assert_eq!(tail, Some(&expected[..]), "{scaled:?}");
    }
}

#[test]
fn the_audio_setter_has_no_caption_or_size_step() {
    let mut m = Model::new(ENCODED | AUDIO_FLAG | VIDEO_FLAG);
    m.scaled = (1280, 720);
    set_audio_encoder(&mut m, Some(2), 0);
    assert_eq!(m.take_calls().last(), Some(&Call::Add(Some(2))));
    assert_eq!(m.captions, [None; 10]);
}
