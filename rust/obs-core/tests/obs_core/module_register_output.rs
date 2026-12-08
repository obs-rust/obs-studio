//! Tier 1: `obs-core::module_register_output`, the order and decisions of
//! `obs_register_output_s()` (`libobs/obs-module-register-output.c.h`,
//! #6339), over a recording [`Registrar`].
//!
//! The cases are those of the unchanged cmocka tests that drive the C
//! (`test_module_type_rules_steps`' output cases, `test_register_short_info`,
//! `test_register_partial_callbacks`, `test_register_refused_type_data`,
//! `test_core_module_load`): accepted raw, encoded, multi-track and service
//! outputs, a duplicate id refused before any rule, each missing callback in
//! the rules' order for every flag combination that needs it, the size gate,
//! the type data freed on every refusal but the registration from outside
//! `obs_module_load`, a service output's protocols (split on `;`, empty ones
//! and those already listed left out) added after the push and before the
//! loading module's id list.

use obs_core::module_register_copy::Gate;
use obs_core::module_register_output::{
    Refusal, Registrar, Required, register_output, split_protocols,
};
use obs_core::module_type_rules::{
    Callbacks, OUTPUT_AUDIO, OUTPUT_ENCODED, OUTPUT_MULTI_TRACK, OUTPUT_SERVICE, OUTPUT_VIDEO,
};
use proptest::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Exists,
    Callbacks,
    Flags,
    Gate,
    Log(Refusal),
    Push,
    Protocols,
    Listed(Vec<u8>),
    Add(Vec<u8>),
    Loading,
    Record,
    Free,
}

struct Fake {
    exists: bool,
    callbacks: Callbacks,
    flags: u32,
    gate: Gate,
    protocols: Vec<u8>,
    listed: Vec<Vec<u8>>,
    loading: bool,
    steps: Vec<Step>,
}

impl Fake {
    fn raw_video() -> Self {
        Self {
            exists: false,
            callbacks: Callbacks {
                get_name: true,
                create: true,
                destroy: true,
                start: true,
                stop: true,
                raw_video: true,
                ..Callbacks::default()
            },
            flags: OUTPUT_VIDEO,
            gate: Gate::Copy,
            protocols: Vec::new(),
            listed: Vec::new(),
            loading: false,
            steps: Vec::new(),
        }
    }

    fn service(protocols: &[u8]) -> Self {
        let mut fake = Self::raw_video();
        fake.flags = OUTPUT_AUDIO | OUTPUT_VIDEO | OUTPUT_ENCODED | OUTPUT_SERVICE;
        fake.callbacks.raw_video = false;
        fake.callbacks.encoded_packet = true;
        fake.callbacks.protocols = true;
        fake.protocols = protocols.to_vec();
        fake
    }

    fn run(mut self) -> Vec<Step> {
        register_output(&mut self);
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
    fn flags(&mut self) -> u32 {
        self.steps.push(Step::Flags);
        self.flags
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
    fn protocols(&mut self) -> Vec<u8> {
        self.steps.push(Step::Protocols);
        self.protocols.clone()
    }
    fn protocol_listed(&mut self, protocol: &[u8]) -> bool {
        self.steps.push(Step::Listed(protocol.to_vec()));
        self.listed.iter().any(|listed| listed == protocol)
    }
    fn add_protocol(&mut self, protocol: &[u8]) {
        self.steps.push(Step::Add(protocol.to_vec()));
        self.listed.push(protocol.to_vec());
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

const READS: [Step; 3] = [Step::Exists, Step::Callbacks, Step::Flags];

fn refused(refusal: Refusal) -> Vec<Step> {
    let mut steps = READS.to_vec();
    steps.extend([Step::Log(refusal), Step::Free]);
    steps
}

#[test]
fn accepted_raw_video_output_is_pushed_without_a_loading_module() {
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Push, Step::Loading]);
    assert_eq!(Fake::raw_video().run(), want);
}

#[test]
fn accepted_output_is_recorded_in_the_loading_module() {
    let mut fake = Fake::raw_video();
    fake.loading = true;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Push, Step::Loading, Step::Record]);
    assert_eq!(fake.run(), want);
}

#[test]
fn accepted_audio_encoded_and_multi_track_outputs() {
    let mut audio = Fake::raw_video();
    audio.flags = OUTPUT_AUDIO;
    audio.callbacks.raw_video = false;
    audio.callbacks.raw_audio = true;
    assert!(audio.run().contains(&Step::Push));

    let mut multi = Fake::raw_video();
    multi.flags = OUTPUT_AUDIO | OUTPUT_MULTI_TRACK;
    multi.callbacks.raw_video = false;
    multi.callbacks.raw_audio2 = true;
    assert!(multi.run().contains(&Step::Push));

    // Multi-track without audio needs no audio callback; an encoded output
    // needs no raw callback.
    let mut no_audio = Fake::raw_video();
    no_audio.flags = OUTPUT_VIDEO | OUTPUT_MULTI_TRACK;
    assert!(no_audio.run().contains(&Step::Push));

    let mut encoded = Fake::raw_video();
    encoded.flags = OUTPUT_AUDIO | OUTPUT_VIDEO | OUTPUT_ENCODED;
    encoded.callbacks.raw_video = false;
    encoded.callbacks.encoded_packet = true;
    assert!(encoded.run().contains(&Step::Push));
}

#[test]
fn a_service_output_adds_its_new_protocols_after_the_push() {
    let mut fake = Fake::service(b"RTMP;;SRT;RTMP;");
    fake.listed = vec![b"SRT".to_vec()];
    fake.loading = true;
    let mut want = READS.to_vec();
    want.extend([
        Step::Gate,
        Step::Push,
        Step::Protocols,
        Step::Listed(b"RTMP".to_vec()),
        Step::Add(b"RTMP".to_vec()),
        Step::Listed(b"SRT".to_vec()),
        Step::Listed(b"RTMP".to_vec()),
        Step::Loading,
        Step::Record,
    ]);
    assert_eq!(fake.run(), want);
}

#[test]
fn a_service_output_with_only_empty_protocols_adds_none() {
    for protocols in [&b""[..], b";", b";;;"] {
        let mut want = READS.to_vec();
        want.extend([Step::Gate, Step::Push, Step::Protocols, Step::Loading]);
        assert_eq!(Fake::service(protocols).run(), want, "{protocols:?}");
    }
}

#[test]
fn a_refused_service_output_adds_no_protocols() {
    let mut fake = Fake::service(b"RTMP");
    fake.gate = Gate::TooLarge;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Log(Refusal::TooLarge), Step::Free]);
    assert_eq!(fake.run(), want);
}

#[test]
fn protocols_split_as_strlist_split_without_empties() {
    let split = |s: &'static [u8]| split_protocols(s).collect::<Vec<_>>();
    assert!(split(b"").is_empty());
    assert!(split(b";;").is_empty());
    assert_eq!(split(b"RTMP"), [&b"RTMP"[..]]);
    assert_eq!(split(b";RTMP;;RTMPS;"), [&b"RTMP"[..], b"RTMPS"]);
    assert_eq!(split(b"a; b"), [&b"a"[..], b" b"]);
}

#[test]
fn duplicate_id_is_refused_before_any_rule() {
    let mut fake = Fake::raw_video();
    fake.exists = true;
    fake.callbacks = Callbacks::default();
    assert_eq!(
        fake.run(),
        [Step::Exists, Step::Log(Refusal::Duplicate), Step::Free]
    );
}

#[test]
fn each_missing_callback_is_refused_in_rule_order() {
    let mut fake = Fake::raw_video();
    fake.callbacks = Callbacks::default();
    assert_eq!(fake.run(), refused(Refusal::Required(Required::GetName)));

    let mut fake = Fake::raw_video();
    fake.callbacks.create = false;
    fake.callbacks.destroy = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Create)));

    let mut fake = Fake::raw_video();
    fake.callbacks.destroy = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Destroy)));

    let mut fake = Fake::raw_video();
    fake.callbacks.start = false;
    fake.callbacks.stop = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Start)));

    let mut fake = Fake::raw_video();
    fake.callbacks.stop = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Stop)));

    let mut fake = Fake::service(b"RTMP");
    fake.callbacks.protocols = false;
    fake.callbacks.encoded_packet = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::Protocols)));

    let mut fake = Fake::service(b"RTMP");
    fake.callbacks.encoded_packet = false;
    assert_eq!(
        fake.run(),
        refused(Refusal::Required(Required::EncodedPacket))
    );

    let mut fake = Fake::raw_video();
    fake.callbacks.raw_video = false;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::RawVideo)));

    let mut fake = Fake::raw_video();
    fake.flags = OUTPUT_AUDIO | OUTPUT_VIDEO;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::RawAudio)));

    let mut fake = Fake::raw_video();
    fake.flags = OUTPUT_AUDIO | OUTPUT_MULTI_TRACK;
    fake.callbacks.raw_audio = true;
    assert_eq!(fake.run(), refused(Refusal::Required(Required::RawAudio2)));
}

#[test]
fn outside_load_returns_without_freeing_the_type_data() {
    let mut fake = Fake::raw_video();
    fake.gate = Gate::OutsideLoad;
    fake.loading = true;
    let mut want = READS.to_vec();
    want.extend([Step::Gate, Step::Log(Refusal::OutsideLoad)]);
    assert_eq!(fake.run(), want);
}

#[test]
fn too_large_is_refused_and_frees_the_type_data() {
    let mut fake = Fake::raw_video();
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
    /// one line, frees only after a log, never both pushes and frees, and
    /// touches the protocols only for a pushed service output.
    #[test]
    fn one_outcome_per_registration(
        exists in any::<bool>(),
        bits in prop_oneof![any::<u32>(), any::<u32>().prop_map(|b| b | 0x3ff)],
        flags in any::<u32>(),
        gate in gate_strategy(),
        protocols in proptest::collection::vec(prop_oneof![Just(b';'), Just(b'a'), Just(b'b')], 0..8),
        loading in any::<bool>(),
    ) {
        let steps = Fake {
            exists,
            callbacks: Callbacks::from_bits(bits),
            flags,
            gate,
            protocols: protocols.clone(),
            listed: Vec::new(),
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
        let service = pushes == 1 && flags & OUTPUT_SERVICE != 0;
        prop_assert_eq!(steps.contains(&Step::Protocols), service);
        let added: Vec<Vec<u8>> = steps
            .iter()
            .filter_map(|s| if let Step::Add(p) = s { Some(p.clone()) } else { None })
            .collect();
        let mut want: Vec<Vec<u8>> = Vec::new();
        if service {
            for p in split_protocols(&protocols) {
                if !want.iter().any(|w| w == p) {
                    want.push(p.to_vec());
                }
            }
        }
        prop_assert_eq!(added, want);
    }
}
