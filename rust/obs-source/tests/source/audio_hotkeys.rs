//! Tier 1 for `obs_source_init_audio_hotkeys()`: the cases of
//! test_source_audio_hotkeys.c on a model that records every read,
//! registration and store in order, plus a proptest over any flags, type
//! and returned IDs.
use core::ffi::CStr;
use obs_source::audio_hotkeys::{
    AudioHotkeys, Description, INVALID_ID, Key, OBS_SOURCE_AUDIO, OBS_SOURCE_TYPE_INPUT, Pair,
    Push, init_audio_hotkeys,
};
use proptest::prelude::*;

const SOURCE: u8 = 7;
const OBS_SOURCE_VIDEO: u32 = 1 << 0;
const OBS_SOURCE_TYPE_FILTER: i32 = 1;
const OBS_SOURCE_TYPE_TRANSITION: i32 = 2;
const OBS_SOURCE_TYPE_SCENE: i32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Flags(u8),
    Type(u8),
    Description(Description),
    RegisterPair(u8, Pair, [String; 2], [Option<Description>; 2]),
    Register(u8, Push, String, Option<Description>),
    Set(u8, Key, usize),
}

struct Model {
    flags: u32,
    kind: i32,
    /// The core's descriptions that are NULL.
    null: Vec<Description>,
    /// What each registration returns, in turn.
    ids: Vec<usize>,
    steps: Vec<Step>,
}

impl Model {
    /// A public audio input whose registrations return 10, 11, 12, 13.
    fn new() -> Self {
        Self {
            flags: OBS_SOURCE_AUDIO,
            kind: OBS_SOURCE_TYPE_INPUT,
            null: Vec::new(),
            ids: vec![10, 11, 12, 13],
            steps: Vec::new(),
        }
    }

    fn run(mut self) -> Vec<Step> {
        init_audio_hotkeys(&mut self, SOURCE);
        self.steps
    }

    fn next_id(&mut self) -> usize {
        if self.ids.is_empty() {
            INVALID_ID
        } else {
            self.ids.remove(0)
        }
    }
}

fn name(name: &CStr) -> String {
    name.to_str().unwrap().to_owned()
}

impl AudioHotkeys for Model {
    type Source = u8;
    type Description = Option<Description>;

    fn output_flags(&mut self, source: u8) -> u32 {
        self.steps.push(Step::Flags(source));
        self.flags
    }
    fn source_type(&mut self, source: u8) -> i32 {
        self.steps.push(Step::Type(source));
        self.kind
    }
    fn description(&mut self, which: Description) -> Option<Description> {
        self.steps.push(Step::Description(which));
        (!self.null.contains(&which)).then_some(which)
    }
    fn register_pair(
        &mut self,
        source: u8,
        pair: Pair,
        names: [&'static CStr; 2],
        descriptions: [Option<Description>; 2],
    ) -> usize {
        self.steps.push(Step::RegisterPair(
            source,
            pair,
            [name(names[0]), name(names[1])],
            descriptions,
        ));
        self.next_id()
    }
    fn register(
        &mut self,
        source: u8,
        push: Push,
        name_: &'static CStr,
        description: Option<Description>,
    ) -> usize {
        self.steps
            .push(Step::Register(source, push, name(name_), description));
        self.next_id()
    }
    fn set_key(&mut self, source: u8, key: Key, id: usize) {
        self.steps.push(Step::Set(source, key, id));
    }
}

/// The steps of a public audio input whose registrations return `ids`,
/// with the descriptions as the model gives them.
fn registered(ids: [usize; 4], descriptions: [Option<Description>; 6]) -> Vec<Step> {
    let [mute, unmute, on, off, ptm, ptt] = descriptions;
    vec![
        Step::Flags(SOURCE),
        Step::Type(SOURCE),
        Step::Description(Description::Mute),
        Step::Description(Description::Unmute),
        Step::RegisterPair(
            SOURCE,
            Pair::MuteUnmute,
            ["libobs.mute".into(), "libobs.unmute".into()],
            [mute, unmute],
        ),
        Step::Set(SOURCE, Key::MuteUnmute, ids[0]),
        Step::Description(Description::MonitorOn),
        Step::Description(Description::MonitorOff),
        Step::RegisterPair(
            SOURCE,
            Pair::MonitorOnOff,
            ["libobs.monitor-on".into(), "libobs.monitor-off".into()],
            [on, off],
        ),
        Step::Set(SOURCE, Key::MonitorOnOff, ids[1]),
        Step::Description(Description::PushToMute),
        Step::Register(SOURCE, Push::ToMute, "libobs.push-to-mute".into(), ptm),
        Step::Set(SOURCE, Key::PushToMute, ids[2]),
        Step::Description(Description::PushToTalk),
        Step::Register(SOURCE, Push::ToTalk, "libobs.push-to-talk".into(), ptt),
        Step::Set(SOURCE, Key::PushToTalk, ids[3]),
    ]
}

fn all_descriptions() -> [Option<Description>; 6] {
    [
        Some(Description::Mute),
        Some(Description::Unmute),
        Some(Description::MonitorOn),
        Some(Description::MonitorOff),
        Some(Description::PushToMute),
        Some(Description::PushToTalk),
    ]
}

/// The four invalid stores, after the reads that decided them.
fn none(reads: &[Step]) -> Vec<Step> {
    let mut steps = reads.to_vec();
    for key in [
        Key::MuteUnmute,
        Key::MonitorOnOff,
        Key::PushToMute,
        Key::PushToTalk,
    ] {
        steps.push(Step::Set(SOURCE, key, INVALID_ID));
    }
    steps
}

// test_source_audio_hotkeys.c, audio_input_registers_four: the mute pair,
// the monitor pair, push-to-mute and push-to-talk, in that order, each ID
// stored as it comes back, with the core's descriptions.
#[test]
fn audio_input_registers_four() {
    assert_eq!(
        Model::new().run(),
        registered([10, 11, 12, 13], all_descriptions())
    );
}

// test_source_audio_hotkeys.c, null_descriptions_pass_through.
#[test]
fn null_descriptions_pass_through() {
    let mut m = Model::new();
    m.null = vec![Description::MonitorOn, Description::MonitorOff];
    let mut descriptions = all_descriptions();
    descriptions[2] = None;
    descriptions[3] = None;
    assert_eq!(m.run(), registered([10, 11, 12, 13], descriptions));
}

// An audio and video input is an audio input.
#[test]
fn audio_and_video_input_registers_four() {
    let mut m = Model::new();
    m.flags = OBS_SOURCE_AUDIO | OBS_SOURCE_VIDEO;
    assert_eq!(m.run(), registered([10, 11, 12, 13], all_descriptions()));
}

// test_source_audio_hotkeys.c, video_input_registers_nothing and
// unknown_type_registers_nothing: no audio flag, so the type is not read.
#[test]
fn no_audio_flag_registers_nothing() {
    for flags in [0, OBS_SOURCE_VIDEO, !OBS_SOURCE_AUDIO] {
        let mut m = Model::new();
        m.flags = flags;
        assert_eq!(m.run(), none(&[Step::Flags(SOURCE)]));
    }
}

// An audio filter (always private in libobs, so never here), transition or
// scene, or a type outside the enum, registers nothing.
#[test]
fn audio_source_of_another_type_registers_nothing() {
    for kind in [
        OBS_SOURCE_TYPE_FILTER,
        OBS_SOURCE_TYPE_TRANSITION,
        OBS_SOURCE_TYPE_SCENE,
        -1,
        4,
        i32::MAX,
    ] {
        let mut m = Model::new();
        m.kind = kind;
        assert_eq!(m.run(), none(&[Step::Flags(SOURCE), Step::Type(SOURCE)]));
    }
}

// A failed registration's invalid ID is stored as it is, and the rest go
// on.
#[test]
fn failed_registrations_store_what_they_return() {
    let mut m = Model::new();
    m.ids = vec![INVALID_ID, 3, INVALID_ID, 0];
    assert_eq!(
        m.run(),
        registered([INVALID_ID, 3, INVALID_ID, 0], all_descriptions())
    );
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_source(flags in any::<u32>(), kind in -2i32..6, ids in proptest::array::uniform4(any::<usize>()), null in proptest::collection::vec(0usize..6, 0..6)) {
        let all = [
            Description::Mute,
            Description::Unmute,
            Description::MonitorOn,
            Description::MonitorOff,
            Description::PushToMute,
            Description::PushToTalk,
        ];
        let mut m = Model::new();
        m.flags = flags;
        m.kind = kind;
        m.ids = ids.to_vec();
        m.null = null.iter().map(|&i| all[i]).collect();
        let mut descriptions = all_descriptions();
        for &i in &null {
            descriptions[i] = None;
        }
        let expected = if flags & OBS_SOURCE_AUDIO == 0 {
            none(&[Step::Flags(SOURCE)])
        } else if kind != OBS_SOURCE_TYPE_INPUT {
            none(&[Step::Flags(SOURCE), Step::Type(SOURCE)])
        } else {
            registered(ids, descriptions)
        };
        prop_assert_eq!(m.run(), expected);
    }
}
