//! Tier 1: `obs-core::module_register_service`, the order and decisions of
//! `obs_register_service_s()` (`libobs/obs-module-register-service.c.h`,
//! #6335), over a recording [`Registrar`].
//!
//! The cases are those of the unchanged cmocka tests that drive the C
//! (`test_module_type_rules_steps`' service cases, `test_register_short_info`,
//! `test_register_refused_type_data`, `test_core_module_load`): an accepted
//! service, a duplicate id refused before any rule, each missing callback in
//! rule order, the size gate, the type data freed on every refusal but the
//! registration from outside `obs_module_load`, and the loading module's id
//! list.

use obs_core::module_register_copy::Gate;
use obs_core::module_register_service::{Refusal, Registrar, Required, register_service};
use obs_core::module_type_rules::{Broken, Callbacks};
use proptest::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Exists,
    Callbacks,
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
    gate: Gate,
    loading: bool,
    steps: Vec<Step>,
}

impl Fake {
    fn service() -> Self {
        Self {
            exists: false,
            callbacks: Callbacks {
                get_name: true,
                create: true,
                destroy: true,
                get_protocol: true,
                ..Callbacks::default()
            },
            gate: Gate::Copy,
            loading: false,
            steps: Vec::new(),
        }
    }

    fn run(mut self) -> Vec<Step> {
        register_service(&mut self);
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

const READS: [Step; 2] = [Step::Exists, Step::Callbacks];

fn refused(refusal: Refusal) -> Vec<Step> {
    let mut steps = READS.to_vec();
    steps.extend([Step::Log(refusal), Step::Free]);
    steps
}

#[test]
fn accepted_service_is_pushed_without_a_loading_module() {
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Push, Step::Loading]);
    assert_eq!(Fake::service().run(), want);
}

#[test]
fn accepted_service_is_recorded_in_the_loading_module() {
    let mut fake = Fake::service();
    fake.loading = true;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Push, Step::Loading, Step::Record]);
    assert_eq!(fake.run(), want);
}

#[test]
fn callbacks_the_rules_do_not_read_change_nothing() {
    let mut fake = Fake::service();
    fake.callbacks.encode = true;
    fake.callbacks.start = true;
    fake.callbacks.protocols = true;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Push, Step::Loading]);
    assert_eq!(fake.run(), want);
}

#[test]
fn duplicate_id_is_refused_before_any_rule() {
    let mut fake = Fake::service();
    fake.exists = true;
    fake.callbacks = Callbacks::default();
    assert_eq!(
        fake.run(),
        [Step::Exists, Step::Log(Refusal::Duplicate), Step::Free]
    );
}

#[test]
fn each_missing_callback_is_refused_in_rule_order() {
    let mut fake = Fake::service();
    fake.callbacks = Callbacks::default();
    assert_eq!(fake.run(), refused(Refusal::Required(Required::GetName)));

    let mut fake = Fake::service();
    fake.callbacks.create = false;
    fake.callbacks.destroy = false;
    fake.callbacks.get_protocol = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Create)));

    let mut fake = Fake::service();
    fake.callbacks.destroy = false;
    fake.callbacks.get_protocol = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Destroy)));

    let mut fake = Fake::service();
    fake.callbacks.get_protocol = false;
    assert_eq!(
        fake.run(),
        refused(Refusal::Required(Required::GetProtocol))
    );
}

#[test]
fn only_service_rules_have_a_log_line() {
    use obs_core::module_register_service::refusal;
    assert_eq!(
        refusal(Broken::NoGetProtocol),
        Some(Refusal::Required(Required::GetProtocol))
    );
    for broken in [
        Broken::TextureScaling,
        Broken::NoStart,
        Broken::NoStop,
        Broken::NoProtocols,
        Broken::NoEncodedPacket,
        Broken::NoRawVideo,
        Broken::NoRawAudio,
        Broken::NoRawAudio2,
        Broken::NoEncodeTexture,
        Broken::NoEncode,
        Broken::NoGetFrameSize,
    ] {
        assert_eq!(refusal(broken), None, "{broken:?}");
    }
}

#[test]
fn outside_load_returns_without_freeing_the_type_data() {
    let mut fake = Fake::service();
    fake.gate = Gate::OutsideLoad;
    fake.loading = true;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Log(Refusal::OutsideLoad)]);
    assert_eq!(fake.run(), want);
}

#[test]
fn too_large_is_refused_and_frees_the_type_data() {
    let mut fake = Fake::service();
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
        gate in gate_strategy(),
        loading in any::<bool>(),
    ) {
        let steps = Fake {
            exists,
            callbacks: Callbacks::from_bits(bits),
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
