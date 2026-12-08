//! Tier 1: `obs-core::module_register_source`, the order and decisions of
//! `obs_register_source_s()` (`libobs/obs-module-register-source.c.h`,
//! #6343), over a recording [`Registrar`].
//!
//! The cases are those of the unchanged cmocka tests that drive the C
//! (`test_module_source_rules_steps`, `test_register_short_info`,
//! `test_register_partial_callbacks`, `test_register_refused_type_data`,
//! `test_core_module_load`): accepted inputs, filters, transitions and
//! scenes, each on its own list and on the list of every source; an unknown
//! type refused first; a duplicate (id, version) refused before the size
//! check; a size above the supported one refused before the copy; a
//! transition's get_width and get_height warned about; the normalized flags
//! pushed; each rule of the checks in their order; the versioned id; the
//! type data freed on every refusal; the loading module's id recorded last.

use obs_core::module_register_source::{Copied, Log, Registrar, register_source};
use obs_core::module_source_rules::{
    ASYNC, AUDIO, Broken, COMPOSITE, CUSTOM_DRAW, Callbacks, List, TYPE_FILTER, TYPE_INPUT,
    TYPE_SCENE, TYPE_TRANSITION, VIDEO,
};
use proptest::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Type,
    Version,
    Exists(u32),
    Sizes,
    Copied,
    Callbacks,
    InfoFlags,
    CopiedId,
    Log(Log),
    Push(List, u32, Option<Vec<u8>>),
    Loading,
    Record,
    Free,
}

struct Fake {
    source_type: u32,
    info_flags: u32,
    version: u32,
    exists: bool,
    size: usize,
    supported: usize,
    copied: Copied,
    id: Option<Vec<u8>>,
    callbacks: Callbacks,
    loading: bool,
    steps: Vec<Step>,
}

const SUPPORTED: usize = 400;

impl Fake {
    fn input() -> Self {
        Self {
            source_type: TYPE_INPUT,
            info_flags: VIDEO,
            version: 0,
            exists: false,
            size: SUPPORTED,
            supported: SUPPORTED,
            copied: Copied {
                source_type: TYPE_INPUT,
                flags: VIDEO,
                get_width: true,
                get_height: true,
                version: 0,
            },
            id: Some(b"test_source".to_vec()),
            callbacks: Callbacks {
                get_name: true,
                get_width: true,
                get_height: true,
                audio_render: false,
            },
            loading: false,
            steps: Vec::new(),
        }
    }

    fn of(source_type: u32, flags: u32) -> Self {
        let mut fake = Self::input();
        fake.source_type = source_type;
        fake.info_flags = flags;
        fake.copied.source_type = source_type;
        fake.copied.flags = flags;
        fake
    }

    fn run(mut self) -> Vec<Step> {
        register_source(&mut self);
        self.steps
    }
}

impl Registrar for Fake {
    fn source_type(&mut self) -> u32 {
        self.steps.push(Step::Type);
        self.source_type
    }
    fn info_flags(&mut self) -> u32 {
        self.steps.push(Step::InfoFlags);
        self.info_flags
    }
    fn version(&mut self) -> u32 {
        self.steps.push(Step::Version);
        self.version
    }
    fn exists(&mut self, version: u32) -> bool {
        self.steps.push(Step::Exists(version));
        self.exists
    }
    fn sizes(&mut self) -> (usize, usize) {
        self.steps.push(Step::Sizes);
        (self.size, self.supported)
    }
    fn copied(&mut self) -> Copied {
        self.steps.push(Step::Copied);
        self.copied
    }
    fn copied_id(&mut self) -> Option<Vec<u8>> {
        self.steps.push(Step::CopiedId);
        self.id.clone()
    }
    fn callbacks(&mut self) -> Callbacks {
        self.steps.push(Step::Callbacks);
        self.callbacks
    }
    fn log(&mut self, log: Log) {
        self.steps.push(Step::Log(log));
    }
    fn push(&mut self, list: List, flags: u32, id: Option<&[u8]>) {
        self.steps
            .push(Step::Push(list, flags, id.map(<[u8]>::to_vec)));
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

/// The steps up to the rule checks, for a supported size.
fn checked(version: u32) -> Vec<Step> {
    vec![
        Step::Type,
        Step::Version,
        Step::Exists(version),
        Step::Sizes,
        Step::Copied,
        Step::Callbacks,
        Step::InfoFlags,
    ]
}

fn accepted(list: List, flags: u32, id: &[u8], loading: bool) -> Vec<Step> {
    let mut steps = checked(0);
    steps.push(Step::CopiedId);
    steps.push(Step::Push(list, flags, Some(id.to_vec())));
    steps.push(Step::Loading);
    if loading {
        steps.push(Step::Record);
    }
    steps
}

fn refused_by(broken: Broken) -> Vec<Step> {
    let mut steps = checked(0);
    steps.push(Step::Log(Log::Broken(broken)));
    steps.push(Step::Free);
    steps
}

#[test]
fn an_input_goes_on_the_input_list_and_the_module_records_it() {
    let mut fake = Fake::input();
    fake.loading = true;
    assert_eq!(
        fake.run(),
        accepted(List::Input, VIDEO, b"test_source", true)
    );
    assert_eq!(
        Fake::input().run(),
        accepted(List::Input, VIDEO, b"test_source", false)
    );
}

#[test]
fn each_type_goes_on_its_own_list() {
    let mut fake = Fake::of(TYPE_FILTER, VIDEO);
    fake.callbacks.get_width = false;
    fake.callbacks.get_height = false;
    assert_eq!(
        fake.run(),
        accepted(List::Filter, VIDEO, b"test_source", false)
    );

    let mut fake = Fake::of(TYPE_SCENE, VIDEO);
    fake.loading = true;
    assert_eq!(
        fake.run(),
        accepted(List::None, VIDEO, b"test_source", true)
    );
}

#[test]
fn an_audio_only_filter_is_made_async() {
    let mut fake = Fake::of(TYPE_FILTER, AUDIO);
    fake.callbacks.get_width = false;
    fake.callbacks.get_height = false;
    assert_eq!(
        fake.run(),
        accepted(List::Filter, AUDIO | ASYNC, b"test_source", false)
    );
}

#[test]
fn a_transition_is_made_composite_and_its_size_callbacks_are_warned_about() {
    let mut fake = Fake::of(TYPE_TRANSITION, 0);
    fake.callbacks.audio_render = true;
    let mut steps = checked(0);
    steps.insert(5, Step::Log(Log::IgnoredWidth));
    steps.insert(6, Step::Log(Log::IgnoredHeight));
    steps.push(Step::CopiedId);
    steps.push(Step::Push(
        List::Transition,
        COMPOSITE | VIDEO | CUSTOM_DRAW,
        Some(b"test_source".to_vec()),
    ));
    steps.push(Step::Loading);
    assert_eq!(fake.run(), steps);

    // Only the callbacks the copy has are warned about.
    let mut fake = Fake::of(TYPE_TRANSITION, 0);
    fake.callbacks.audio_render = true;
    fake.copied.get_width = false;
    let steps = fake.run();
    assert!(!steps.contains(&Step::Log(Log::IgnoredWidth)));
    assert!(steps.contains(&Step::Log(Log::IgnoredHeight)));

    // A composite transition without audio_render is refused after the
    // warnings.
    let mut fake = Fake::of(TYPE_TRANSITION, 0);
    let mut steps = checked(0);
    steps.insert(5, Step::Log(Log::IgnoredWidth));
    steps.insert(6, Step::Log(Log::IgnoredHeight));
    steps.push(Step::Log(Log::Broken(Broken::NoAudioRender)));
    steps.push(Step::Free);
    fake.callbacks.audio_render = false;
    assert_eq!(fake.run(), steps);
}

#[test]
fn an_unknown_type_is_refused_first() {
    for source_type in [4, 5, 0x8000_0000, u32::MAX] {
        let mut fake = Fake::input();
        fake.source_type = source_type;
        fake.exists = true;
        assert_eq!(
            fake.run(),
            vec![
                Step::Type,
                Step::Log(Log::UnknownType(source_type)),
                Step::Free
            ]
        );
    }
}

#[test]
fn a_duplicate_is_looked_up_with_the_version_and_refused_before_the_size() {
    for version in [0, 1, 7, u32::MAX] {
        let mut fake = Fake::input();
        fake.version = version;
        fake.exists = true;
        fake.size = SUPPORTED + 1;
        assert_eq!(
            fake.run(),
            vec![
                Step::Type,
                Step::Version,
                Step::Exists(version),
                Step::Log(Log::Duplicate),
                Step::Free
            ]
        );
    }
}

#[test]
fn a_size_above_the_supported_one_is_refused_before_the_copy() {
    let mut fake = Fake::input();
    fake.size = SUPPORTED + 8;
    assert_eq!(
        fake.run(),
        vec![
            Step::Type,
            Step::Version,
            Step::Exists(0),
            Step::Sizes,
            Step::Log(Log::TooLarge),
            Step::Free
        ]
    );
    // The supported size itself and anything below it are accepted.
    for size in [0, 8, SUPPORTED] {
        let mut fake = Fake::input();
        fake.size = size;
        assert_eq!(
            fake.run(),
            accepted(List::Input, VIDEO, b"test_source", false)
        );
    }
}

#[test]
fn the_rules_refuse_in_their_order() {
    // Composite audio, before composite async and before a missing name.
    let mut fake = Fake::of(TYPE_INPUT, COMPOSITE | AUDIO | ASYNC);
    fake.callbacks = Callbacks::default();
    assert_eq!(fake.run(), refused_by(Broken::CompositeAudio));

    let mut fake = Fake::of(TYPE_INPUT, COMPOSITE | ASYNC);
    fake.callbacks = Callbacks::default();
    assert_eq!(fake.run(), refused_by(Broken::CompositeAsync));

    let mut fake = Fake::input();
    fake.callbacks = Callbacks::default();
    assert_eq!(fake.run(), refused_by(Broken::NoGetName));

    let mut fake = Fake::input();
    fake.callbacks.get_width = false;
    fake.callbacks.get_height = false;
    assert_eq!(fake.run(), refused_by(Broken::NoGetWidth));

    let mut fake = Fake::input();
    fake.callbacks.get_height = false;
    assert_eq!(fake.run(), refused_by(Broken::NoGetHeight));

    let fake = Fake::of(TYPE_INPUT, COMPOSITE | VIDEO);
    assert_eq!(fake.run(), refused_by(Broken::NoAudioRender));
}

#[test]
fn the_size_rule_reads_the_callers_type_and_flags_the_composite_rules_the_copys() {
    // The caller's flags say async video (no size callbacks needed); the
    // copy, cut by the size, has none: accepted with the copy's flags.
    let mut fake = Fake::input();
    fake.info_flags = VIDEO | ASYNC;
    fake.copied.flags = 0;
    fake.callbacks.get_width = false;
    fake.callbacks.get_height = false;
    assert_eq!(fake.run(), accepted(List::Input, 0, b"test_source", false));

    // The caller's flags say composite audio; the copy has none.
    let mut fake = Fake::input();
    fake.info_flags = VIDEO | COMPOSITE | AUDIO;
    fake.copied.flags = VIDEO;
    assert_eq!(
        fake.run(),
        accepted(List::Input, VIDEO, b"test_source", false)
    );
}

#[test]
fn a_version_names_the_pushed_type() {
    let mut fake = Fake::input();
    fake.version = 2;
    fake.copied.version = 2;
    let mut steps = checked(2);
    steps.push(Step::CopiedId);
    steps.push(Step::Push(
        List::Input,
        VIDEO,
        Some(b"test_source_v2".to_vec()),
    ));
    steps.push(Step::Loading);
    assert_eq!(fake.run(), steps);

    // The version printed as an int, as the C prints it.
    let mut fake = Fake::input();
    fake.copied.version = u32::MAX;
    let steps = fake.run();
    assert!(steps.contains(&Step::Push(
        List::Input,
        VIDEO,
        Some(b"test_source_v-1".to_vec())
    )));

    // A NULL id stays NULL for version 0.
    let mut fake = Fake::input();
    fake.id = None;
    assert!(fake.run().contains(&Step::Push(List::Input, VIDEO, None)));
}

proptest! {
    /// Every registration ends one way: refused (one log, then the free,
    /// nothing pushed or recorded) or pushed once, then the loading module
    /// asked.
    #[test]
    fn every_registration_has_one_outcome(
        source_type in prop_oneof![0u32..5, any::<u32>()],
        info_flags in prop_oneof![0u32..(1 << 11), any::<u32>()],
        copied_type in 0u32..5,
        copied_flags in 0u32..(1 << 11),
        version in any::<u32>(),
        exists in any::<bool>(),
        size in 0usize..(SUPPORTED * 2),
        get_width in any::<bool>(),
        get_height in any::<bool>(),
        callbacks in 0u32..16,
        loading in any::<bool>(),
    ) {
        let mut fake = Fake::input();
        fake.source_type = source_type;
        fake.info_flags = info_flags;
        fake.copied = Copied { source_type: copied_type, flags: copied_flags, get_width, get_height, version };
        fake.version = version;
        fake.exists = exists;
        fake.size = size;
        fake.callbacks = Callbacks::from_bits(callbacks);
        fake.loading = loading;
        let steps = fake.run();
        let pushes = steps.iter().filter(|s| matches!(s, Step::Push(..))).count();
        let frees = steps.iter().filter(|s| **s == Step::Free).count();
        prop_assert_eq!(pushes + frees, 1, "{:?}", steps);
        if frees == 1 {
            prop_assert_eq!(steps.last(), Some(&Step::Free));
            prop_assert!(!steps.contains(&Step::Loading));
            let refusals = steps.iter().filter(|s| matches!(s, Step::Log(log) if !matches!(log, Log::IgnoredWidth | Log::IgnoredHeight))).count();
            prop_assert_eq!(refusals, 1, "{:?}", steps);
        } else {
            prop_assert_eq!(steps.contains(&Step::Record), loading);
            prop_assert!(size <= SUPPORTED && !exists && source_type < 4);
        }
    }
}
