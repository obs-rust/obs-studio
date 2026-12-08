//! Tier 1: `obs-core::module_register_encoder`, the order and decisions of
//! `obs_register_encoder_s()` (`libobs/obs-module-register-encoder.c.h`,
//! #6331), over a recording [`Registrar`].
//!
//! The cases are those of the unchanged cmocka tests that drive the C
//! (`test_module_type_rules_steps`' encoder cases, `test_register_short_info`,
//! `test_register_refused_type_data`, `test_core_module_load`): an accepted
//! video, audio and texture encoder, a duplicate id refused before any rule,
//! each missing callback, the texture-scaling refusal before the callbacks,
//! the size gate, the type data freed on every refusal but the registration
//! from outside `obs_module_load`, and the loading module's id list.

use obs_core::module_register_copy::Gate;
use obs_core::module_register_encoder::{Refusal, Registrar, Required, register_encoder};
use obs_core::module_type_rules::{
    CAP_PASS_TEXTURE, CAP_SCALING, Callbacks, ENCODER_AUDIO, ENCODER_VIDEO,
};
use proptest::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Exists,
    Callbacks,
    Type,
    Caps,
    Gate,
    Log(Refusal),
    Push,
    Loading,
    Record,
    Free,
}

struct Fake {
    exists: bool,
    callbacks: Callbacks,
    encoder_type: u32,
    caps: u32,
    gate: Gate,
    loading: bool,
    steps: Vec<Step>,
}

impl Fake {
    fn video() -> Self {
        Self {
            exists: false,
            callbacks: Callbacks {
                get_name: true,
                create: true,
                destroy: true,
                encode: true,
                ..Callbacks::default()
            },
            encoder_type: ENCODER_VIDEO,
            caps: 0,
            gate: Gate::Copy,
            loading: false,
            steps: Vec::new(),
        }
    }

    fn run(mut self) -> Vec<Step> {
        register_encoder(&mut self);
        self.steps
    }
}

impl Registrar for Fake {
    fn exists(&mut self) -> bool {
        self.steps.push(Step::Exists);
        self.exists
    }
    fn callbacks(&mut self) -> Callbacks {
        self.steps.push(Step::Callbacks);
        self.callbacks
    }
    fn encoder_type(&mut self) -> u32 {
        self.steps.push(Step::Type);
        self.encoder_type
    }
    fn caps(&mut self) -> u32 {
        self.steps.push(Step::Caps);
        self.caps
    }
    fn gate(&mut self) -> Gate {
        self.steps.push(Step::Gate);
        self.gate
    }
    fn log(&mut self, refusal: Refusal) {
        self.steps.push(Step::Log(refusal));
    }
    fn push(&mut self) {
        self.steps.push(Step::Push);
    }
    fn loading(&mut self) -> bool {
        self.steps.push(Step::Loading);
        self.loading
    }
    fn record(&mut self) {
        self.steps.push(Step::Record);
    }
    fn free_type_data(&mut self) {
        self.steps.push(Step::Free);
    }
}

const READS: [Step; 4] = [Step::Exists, Step::Callbacks, Step::Type, Step::Caps];

fn refused(refusal: Refusal) -> Vec<Step> {
    let mut steps = READS.to_vec();
    steps.extend([Step::Log(refusal), Step::Free]);
    steps
}

#[test]
fn accepted_video_encoder_is_pushed_without_a_loading_module() {
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Push, Step::Loading]);
    assert_eq!(Fake::video().run(), want);
}

#[test]
fn accepted_encoder_is_recorded_in_the_loading_module() {
    let mut fake = Fake::video();
    fake.loading = true;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Push, Step::Loading, Step::Record]);
    assert_eq!(fake.run(), want);
}

#[test]
fn accepted_audio_and_texture_encoders() {
    let mut audio = Fake::video();
    audio.encoder_type = ENCODER_AUDIO;
    audio.callbacks.get_frame_size = true;
    assert!(audio.run().contains(&Step::Push));

    for second in [false, true] {
        let mut texture = Fake::video();
        texture.caps = CAP_PASS_TEXTURE;
        texture.callbacks.encode = false;
        texture.callbacks.encode_texture = !second;
        texture.callbacks.encode_texture2 = second;
        assert!(
            texture.run().contains(&Step::Push),
            "encode_texture2: {second}"
        );
    }
}

#[test]
fn duplicate_id_is_refused_before_any_rule() {
    let mut fake = Fake::video();
    fake.exists = true;
    fake.callbacks = Callbacks::default();
    assert_eq!(
        fake.run(),
        [Step::Exists, Step::Log(Refusal::Duplicate), Step::Free]
    );
}

#[test]
fn each_missing_callback_is_refused_in_rule_order() {
    let mut fake = Fake::video();
    fake.callbacks = Callbacks::default();
    assert_eq!(fake.run(), refused(Refusal::Required(Required::GetName)));

    let mut fake = Fake::video();
    fake.callbacks.create = false;
    fake.callbacks.destroy = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Create)));

    let mut fake = Fake::video();
    fake.callbacks.destroy = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Destroy)));

    let mut fake = Fake::video();
    fake.callbacks.encode = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Encode)));

    let mut fake = Fake::video();
    fake.encoder_type = ENCODER_AUDIO;
    assert_eq!(
        fake.run(),
        refused(Refusal::Required(Required::GetFrameSize))
    );

    let mut fake = Fake::video();
    fake.caps = CAP_PASS_TEXTURE;
    assert_eq!(fake.run(), refused(Refusal::NoEncodeTexture));
}

#[test]
fn texture_scaling_is_refused_whatever_the_callbacks() {
    let mut fake = Fake::video();
    fake.caps = CAP_PASS_TEXTURE | CAP_SCALING;
    fake.callbacks = Callbacks::default();
    assert_eq!(fake.run(), refused(Refusal::TextureScaling));
}

#[test]
fn outside_load_returns_without_freeing_the_type_data() {
    let mut fake = Fake::video();
    fake.gate = Gate::OutsideLoad;
    fake.loading = true;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Log(Refusal::OutsideLoad)]);
    assert_eq!(fake.run(), want);
}

#[test]
fn too_large_is_refused_and_frees_the_type_data() {
    let mut fake = Fake::video();
    fake.gate = Gate::TooLarge;
    fake.loading = true;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Log(Refusal::TooLarge), Step::Free]);
    assert_eq!(fake.run(), want);
}

fn gate_strategy() -> impl Strategy<Value = Gate> {
    prop_oneof![
        Just(Gate::Copy),
        Just(Gate::OutsideLoad),
        Just(Gate::TooLarge)
    ]
}

proptest! {
    /// Whatever it reads, a registration pushes at most once, logs at most
    /// one line, frees only after a log and never both pushes and frees.
    #[test]
    fn one_outcome_per_registration(
        exists in any::<bool>(),
        bits in any::<u32>(),
        encoder_type in 0u32..3,
        caps in any::<u32>(),
        gate in gate_strategy(),
        loading in any::<bool>(),
    ) {
        let steps = Fake {
            exists,
            callbacks: Callbacks::from_bits(bits),
            encoder_type,
            caps,
            gate,
            loading,
            steps: Vec::new(),
        }
        .run();
        let pushes = steps.iter().filter(|s| **s == Step::Push).count();
        let logs = steps.iter().filter(|s| matches!(s, Step::Log(_))).count();
        let frees = steps.iter().filter(|s| **s == Step::Free).count();
        prop_assert!(pushes <= 1 && logs <= 1 && frees <= 1);
        prop_assert_eq!(pushes + logs, 1);
        prop_assert!(frees == 0 || logs == 1);
        prop_assert_eq!(steps.first(), Some(&Step::Exists));
        prop_assert_eq!(steps.contains(&Step::Record), pushes == 1 && loading);
    }
}
