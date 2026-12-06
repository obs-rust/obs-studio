//! Tier 1 for `obs_output::output_set_preferred_size2` (#6218): the cases of
//! `test/cmocka/test_output_preferred_size2.c` on a model output, plus the
//! order of every read and write.
use core::ffi::CStr;
use obs_output::output_set_preferred_size2::{Output, SET_PREFERRED_SIZE2, set_preferred_size2};
use obs_output::output_slots::SlotKind;

/// A video encoder: its index into [`Model::encoders`].
type Enc = u8;

/// The output's scaled size, its slots and each encoder's scaled size.
type State = ((u32, u32), Vec<Option<Enc>>, Vec<(u32, u32)>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    FlagVideo(&'static CStr),
    Active,
    WarnActive,
    StoreScaled(u32, u32),
    FlagEncoded,
    Slot(usize),
    SetScaledSize(Enc, u32, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    null: bool,
    video: bool,
    encoded: bool,
    active: bool,
    scaled: (u32, u32),
    /// Each video slot's encoder.
    slots: Vec<Option<Enc>>,
    /// Each encoder's scaled size.
    encoders: Vec<(u32, u32)>,
    calls: Vec<Call>,
}

const SLOTS: usize = 10;

impl Model {
    fn new(video: bool, encoded: bool) -> Self {
        Self {
            null: false,
            video,
            encoded,
            active: false,
            scaled: (37, 53),
            slots: vec![None; SLOTS],
            encoders: (0..SLOTS as u32).map(|i| (i + 11, i + 13)).collect(),
            calls: Vec::new(),
        }
    }

    fn fill(&mut self) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            *slot = Some(i as Enc);
        }
    }

    fn take_calls(&mut self) -> Vec<Call> {
        core::mem::take(&mut self.calls)
    }

    fn state(&self) -> State {
        (self.scaled, self.slots.clone(), self.encoders.clone())
    }
}

impl Output for Model {
    type Encoder = Enc;

    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn flag_video(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::FlagVideo(func));
        self.video
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn warn_active(&mut self) {
        self.calls.push(Call::WarnActive);
    }
    fn store_scaled(&mut self, width: u32, height: u32) {
        self.calls.push(Call::StoreScaled(width, height));
        self.scaled = (width, height);
    }
    fn flag_encoded(&mut self) -> bool {
        self.calls.push(Call::FlagEncoded);
        self.encoded
    }
    fn slot(&mut self, idx: usize) -> Option<Enc> {
        self.calls.push(Call::Slot(idx));
        self.slots[idx]
    }
    fn set_scaled_size(&mut self, encoder: Enc, width: u32, height: u32) {
        self.calls.push(Call::SetScaledSize(encoder, width, height));
        self.encoders[usize::from(encoder)] = (width, height);
    }
}

#[test]
fn the_slot_count_is_the_video_encoder_count() {
    assert_eq!(SlotKind::Video.count(), SLOTS);
}

#[test]
fn a_null_output_stops_at_its_check() {
    for idx in [0, 1, SLOTS, usize::MAX] {
        let mut m = Model::new(true, true);
        m.null = true;
        set_preferred_size2(&mut m, 0, u32::MAX, idx);
        assert_eq!(m.take_calls(), [Call::Valid(SET_PREFERRED_SIZE2)]);
    }
}

#[test]
fn the_video_gate_precedes_index_and_active() {
    for encoded in [false, true] {
        for active in [false, true] {
            for idx in [0, 1, SLOTS, usize::MAX] {
                let mut m = Model::new(false, encoded);
                m.active = active;
                m.fill();
                let before = m.state();
                set_preferred_size2(&mut m, 0, u32::MAX, idx);
                assert_eq!(
                    m.take_calls(),
                    [
                        Call::Valid(SET_PREFERRED_SIZE2),
                        Call::FlagVideo(SET_PREFERRED_SIZE2)
                    ]
                );
                assert_eq!(m.state(), before);
            }
        }
    }
}

#[test]
fn an_invalid_index_is_silent_before_active() {
    for encoded in [false, true] {
        for active in [false, true] {
            for idx in [SLOTS, SLOTS + 1, usize::MAX] {
                let mut m = Model::new(true, encoded);
                m.active = active;
                m.fill();
                let before = m.state();
                set_preferred_size2(&mut m, 1919, 1079, idx);
                assert_eq!(
                    m.take_calls(),
                    [
                        Call::Valid(SET_PREFERRED_SIZE2),
                        Call::FlagVideo(SET_PREFERRED_SIZE2)
                    ]
                );
                assert_eq!(m.state(), before);
            }
        }
    }
}

#[test]
fn an_active_output_rejects_every_valid_slot() {
    for encoded in [false, true] {
        for idx in 0..SLOTS {
            let mut m = Model::new(true, encoded);
            m.active = true;
            m.fill();
            let before = m.state();
            set_preferred_size2(&mut m, 1919, 1079, idx);
            assert_eq!(
                m.take_calls(),
                [
                    Call::Valid(SET_PREFERRED_SIZE2),
                    Call::FlagVideo(SET_PREFERRED_SIZE2),
                    Call::Active,
                    Call::WarnActive,
                ]
            );
            assert_eq!(m.state(), before);
        }
    }
}

const SIZES: [(u32, u32); 6] = [
    (1, 3),
    (1919, 1079),
    (u32::MAX, u32::MAX - 1),
    (0, 701),
    (905, 0),
    (0, 0),
];

#[test]
fn raw_sizes_only_write_slot_zero() {
    // A raw output ignores even occupied encoder slots.
    for idx in 0..SLOTS {
        for (w, h) in SIZES {
            let mut m = Model::new(true, false);
            m.fill();
            let mut expected = m.state();
            if idx == 0 {
                expected.0 = (w, h);
            }
            set_preferred_size2(&mut m, w, h, idx);
            assert_eq!(m.state(), expected);

            let mut calls = vec![
                Call::Valid(SET_PREFERRED_SIZE2),
                Call::FlagVideo(SET_PREFERRED_SIZE2),
                Call::Active,
            ];
            if idx == 0 {
                calls.push(Call::StoreScaled(w, h));
            }
            calls.push(Call::FlagEncoded);
            assert_eq!(m.take_calls(), calls);
        }
    }
}

#[test]
fn encoded_sizes_target_the_exact_slot() {
    for idx in 0..SLOTS {
        for (w, h) in SIZES {
            let mut m = Model::new(true, true);
            m.fill();
            let mut expected = m.state();
            if idx == 0 {
                expected.0 = (w, h);
            }
            expected.2[idx] = (w, h);
            set_preferred_size2(&mut m, w, h, idx);
            assert_eq!(m.state(), expected);

            let mut calls = vec![
                Call::Valid(SET_PREFERRED_SIZE2),
                Call::FlagVideo(SET_PREFERRED_SIZE2),
                Call::Active,
            ];
            if idx == 0 {
                calls.push(Call::StoreScaled(w, h));
            }
            calls.extend([
                Call::FlagEncoded,
                Call::Slot(idx),
                Call::SetScaledSize(idx as Enc, w, h),
            ]);
            assert_eq!(m.take_calls(), calls);
        }
    }
}

#[test]
fn an_empty_selected_slot_only_writes_slot_zero() {
    for idx in 0..SLOTS {
        let mut m = Model::new(true, true);
        m.fill();
        m.slots[idx] = None;
        let mut expected = m.state();
        if idx == 0 {
            expected.0 = (320, 240);
        }
        set_preferred_size2(&mut m, 320, 240, idx);
        assert_eq!(m.state(), expected);

        let mut calls = vec![
            Call::Valid(SET_PREFERRED_SIZE2),
            Call::FlagVideo(SET_PREFERRED_SIZE2),
            Call::Active,
        ];
        if idx == 0 {
            calls.push(Call::StoreScaled(320, 240));
        }
        calls.extend([Call::FlagEncoded, Call::Slot(idx)]);
        assert_eq!(m.take_calls(), calls);
    }
}
