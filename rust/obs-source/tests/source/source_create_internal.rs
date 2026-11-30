//! Tier 1: `obs_source_create_internal()` over a recording model of the
//! allocation, the type lookup, the source's stores and reads, the log
//! lines, the type callbacks and the creation steps it calls, without FFI
//! or unsafe code.
use obs_source::source_create_internal::{
    OBS_SOURCE_REQUIRES_CANVAS, OBS_SOURCE_TYPE_FILTER, SourceCreateInternal, create,
};

/// `OBS_SOURCE_TYPE_INPUT`.
const INPUT: u32 = 0;
/// `OBS_SOURCE_TYPE_SCENE`.
const SCENE: u32 = 3;
/// `OBS_SOURCE_VIDEO`.
const VIDEO: u32 = 1;

/// A canvas, by number.
type Canvas = u8;
const MAIN: Canvas = 1;
const OTHER: Canvas = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Alloc,
    FindInfo,
    LogNotFound,
    SetUnknownId,
    SetOwnsInfoId,
    SetUnknownUnversionedId,
    CopyInfo,
    InfoType,
    SetMuteUnmuteKey,
    SetMonitorOnOffKey,
    SetPushToMuteKey,
    SetPushToTalkKey,
    SetLastObsVer,
    InitContext(bool),
    SetOwner,
    HasGetDefaults,
    GetDefaults,
    HasGetDefaults2,
    GetDefaults2,
    Init,
    OutputFlags,
    LogNoCanvas,
    MainCanvas,
    InitAudioHotkeys,
    SetFlagsToDefault,
    SetEnabled,
    HasCreate,
    CallCreate,
    HasData,
    LogCreateFailed,
    LogCreated(bool),
    FlagsChanged,
    ClearAudioIsDuplicated,
    Finalize(Option<Canvas>),
    SignalCreateCanvas(Canvas),
    SignalCreate,
    LogFailed,
    Destroy,
}

use Event::*;

/// What the host answers, and the change one of its calls can make.
#[derive(Clone, Debug)]
struct Model {
    known: bool,
    info_type: u32,
    context_ok: bool,
    init_ok: bool,
    output_flags: u32,
    get_defaults: bool,
    get_defaults2: bool,
    has_create: bool,
    /// What `create` leaves in `context.data`.
    create_data: bool,
    /// Whether `create` changes `flags`.
    create_changes_flags: bool,
    main: Option<Canvas>,
    data: bool,
    flags_changed: bool,
    /// After the n-th event (from 1): the main canvas, the output flags and
    /// whether the info has `create` become these.
    change: Option<(usize, Option<Canvas>, u32, bool)>,
    events: Vec<Event>,
}

impl Model {
    /// A registered public video input with every callback, whose create
    /// returns data and leaves the flags.
    fn new() -> Self {
        Self {
            known: true,
            info_type: INPUT,
            context_ok: true,
            init_ok: true,
            output_flags: VIDEO,
            get_defaults: true,
            get_defaults2: true,
            has_create: true,
            create_data: true,
            create_changes_flags: false,
            main: Some(MAIN),
            data: false,
            flags_changed: false,
            change: None,
            events: Vec::new(),
        }
    }

    fn push(&mut self, event: Event) {
        self.events.push(event);
        if let Some((at, main, flags, has_create)) = self.change
            && at == self.events.len()
        {
            self.main = main;
            self.output_flags = flags;
            self.has_create = has_create;
        }
    }

    fn run(&mut self, private: bool, canvas: Option<Canvas>) -> bool {
        create(self, private, canvas)
    }
}

impl SourceCreateInternal for Model {
    type Canvas = Canvas;

    fn alloc(&mut self) {
        assert!(self.events.is_empty(), "allocated first");
        self.push(Alloc);
    }
    fn find_info(&mut self) -> bool {
        self.push(FindInfo);
        self.known
    }
    fn log_not_found(&mut self) {
        self.push(LogNotFound);
    }
    fn set_unknown_id(&mut self) {
        self.push(SetUnknownId);
    }
    fn set_owns_info_id(&mut self) {
        self.push(SetOwnsInfoId);
    }
    fn set_unknown_unversioned_id(&mut self) {
        self.push(SetUnknownUnversionedId);
    }
    fn copy_info(&mut self) {
        assert!(self.known);
        self.push(CopyInfo);
    }
    fn info_type(&mut self) -> u32 {
        assert!(self.known);
        self.push(InfoType);
        self.info_type
    }
    fn set_mute_unmute_key(&mut self) {
        self.push(SetMuteUnmuteKey);
    }
    fn set_monitor_on_off_key(&mut self) {
        self.push(SetMonitorOnOffKey);
    }
    fn set_push_to_mute_key(&mut self) {
        self.push(SetPushToMuteKey);
    }
    fn set_push_to_talk_key(&mut self) {
        self.push(SetPushToTalkKey);
    }
    fn set_last_obs_ver(&mut self) {
        self.push(SetLastObsVer);
    }
    fn init_context(&mut self, private: bool) -> bool {
        self.push(InitContext(private));
        self.context_ok
    }
    fn set_owner(&mut self) {
        assert!(self.known);
        self.push(SetOwner);
    }
    fn has_get_defaults(&mut self) -> bool {
        assert!(self.known);
        self.push(HasGetDefaults);
        self.get_defaults
    }
    fn get_defaults(&mut self) {
        assert!(self.get_defaults);
        self.push(GetDefaults);
    }
    fn has_get_defaults2(&mut self) -> bool {
        assert!(self.known);
        self.push(HasGetDefaults2);
        self.get_defaults2
    }
    fn get_defaults2(&mut self) {
        assert!(self.get_defaults2);
        self.push(GetDefaults2);
    }
    fn init(&mut self) -> bool {
        self.push(Init);
        self.init_ok
    }
    fn output_flags(&mut self) -> u32 {
        let flags = self.output_flags;
        self.push(OutputFlags);
        flags
    }
    fn log_no_canvas(&mut self) {
        self.push(LogNoCanvas);
    }
    fn main_canvas(&mut self) -> Option<Canvas> {
        let main = self.main;
        self.push(MainCanvas);
        main
    }
    fn init_audio_hotkeys(&mut self) {
        self.push(InitAudioHotkeys);
    }
    fn set_flags_to_default(&mut self) {
        self.flags_changed = false;
        self.push(SetFlagsToDefault);
    }
    fn set_enabled(&mut self) {
        self.push(SetEnabled);
    }
    fn has_create(&mut self) -> bool {
        assert!(self.known);
        let has = self.has_create;
        self.push(HasCreate);
        has
    }
    fn call_create(&mut self) {
        assert!(self.known && self.has_create);
        self.data = self.create_data;
        self.flags_changed = self.create_changes_flags;
        self.push(CallCreate);
    }
    fn has_data(&mut self) -> bool {
        self.push(HasData);
        self.data
    }
    fn log_create_failed(&mut self) {
        self.push(LogCreateFailed);
    }
    fn log_created(&mut self, private: bool) {
        self.push(LogCreated(private));
    }
    fn flags_changed(&mut self) -> bool {
        self.push(FlagsChanged);
        self.flags_changed
    }
    fn clear_audio_is_duplicated(&mut self) {
        self.push(ClearAudioIsDuplicated);
    }
    fn finalize(&mut self, canvas: Option<Canvas>) {
        self.push(Finalize(canvas));
    }
    fn signal_create_canvas(&mut self, canvas: Canvas) {
        self.push(SignalCreateCanvas(canvas));
    }
    fn signal_create(&mut self) {
        self.push(SignalCreate);
    }
    fn log_failed(&mut self) {
        self.push(LogFailed);
    }
    fn destroy(&mut self) {
        self.push(Destroy);
    }
}

/// The steps up to `obs_source_init_context()` for a registered type.
const KNOWN_HEAD: [Event; 9] = [
    Alloc,
    FindInfo,
    CopyInfo,
    InfoType,
    SetMuteUnmuteKey,
    SetMonitorOnOffKey,
    SetPushToMuteKey,
    SetPushToTalkKey,
    SetLastObsVer,
];

/// The owner and both defaults of a registered type with every callback.
const KNOWN_DEFAULTS: [Event; 5] = [
    SetOwner,
    HasGetDefaults,
    GetDefaults,
    HasGetDefaults2,
    GetDefaults2,
];

fn events(parts: &[&[Event]]) -> Vec<Event> {
    parts.concat()
}

#[test]
fn a_public_input_runs_every_step_in_the_c_order() {
    let mut m = Model::new();
    assert!(m.run(false, None));
    assert_eq!(
        m.events,
        events(&[
            &KNOWN_HEAD,
            &[InitContext(false)],
            &KNOWN_DEFAULTS,
            &[
                Init,
                OutputFlags,
                InitAudioHotkeys,
                SetFlagsToDefault,
                SetEnabled,
                HasCreate,
                CallCreate,
                HasCreate,
                HasData,
                LogCreated(false),
                FlagsChanged,
                ClearAudioIsDuplicated,
                Finalize(None),
                // No canvas: the main canvas is not read.
                SignalCreate,
            ],
        ])
    );
}

#[test]
fn an_unknown_id_copies_its_ids_and_logs_both_errors() {
    let mut m = Model::new();
    m.known = false;
    assert!(m.run(false, None));
    assert_eq!(
        m.events,
        vec![
            Alloc,
            FindInfo,
            LogNotFound,
            SetUnknownId,
            SetOwnsInfoId,
            SetUnknownUnversionedId,
            SetMuteUnmuteKey,
            SetMonitorOnOffKey,
            SetPushToMuteKey,
            SetPushToTalkKey,
            SetLastObsVer,
            InitContext(false),
            // No owner, no defaults, no create.
            Init,
            OutputFlags,
            InitAudioHotkeys,
            SetFlagsToDefault,
            SetEnabled,
            HasData,
            LogCreateFailed,
            LogCreated(false),
            FlagsChanged,
            ClearAudioIsDuplicated,
            Finalize(None),
            SignalCreate,
        ]
    );
}

#[test]
fn a_filter_is_always_private() {
    let mut m = Model::new();
    m.info_type = OBS_SOURCE_TYPE_FILTER;
    assert!(m.run(false, None));
    assert!(m.events.contains(&InitContext(true)));
    assert!(m.events.contains(&LogCreated(true)));
    assert!(!m.events.contains(&InitAudioHotkeys));
    assert!(!m.events.contains(&SignalCreate));

    // Any other type keeps the caller's privacy.
    for info_type in [INPUT, 2, SCENE, 4, u32::MAX] {
        for private in [false, true] {
            let mut m = Model::new();
            m.info_type = info_type;
            assert!(m.run(private, None));
            assert!(m.events.contains(&InitContext(private)));
            assert_eq!(m.events.contains(&InitAudioHotkeys), !private);
            assert_eq!(m.events.contains(&SignalCreate), !private);
        }
    }
}

#[test]
fn a_private_source_gets_no_hotkeys_and_no_signals() {
    let mut m = Model::new();
    m.output_flags = OBS_SOURCE_REQUIRES_CANVAS;
    assert!(m.run(true, Some(OTHER)));
    assert!(!m.events.contains(&InitAudioHotkeys));
    assert_eq!(m.events.last(), Some(&Finalize(Some(OTHER))));
}

#[test]
fn a_failed_context_destroys_the_source() {
    for known in [false, true] {
        let mut m = Model::new();
        m.known = known;
        m.context_ok = false;
        assert!(!m.run(false, Some(OTHER)));
        let at = m.events.iter().position(|e| *e == InitContext(false));
        assert_eq!(m.events[at.unwrap() + 1..], [LogFailed, Destroy]);
    }
}

#[test]
fn a_failed_init_destroys_the_source_after_the_defaults() {
    let mut m = Model::new();
    m.init_ok = false;
    assert!(!m.run(false, None));
    assert_eq!(
        m.events,
        events(&[
            &KNOWN_HEAD,
            &[InitContext(false)],
            &KNOWN_DEFAULTS,
            &[Init, LogFailed, Destroy],
        ])
    );
}

#[test]
fn each_default_callback_runs_only_when_set() {
    for (get_defaults, get_defaults2) in [(false, false), (true, false), (false, true)] {
        let mut m = Model::new();
        m.get_defaults = get_defaults;
        m.get_defaults2 = get_defaults2;
        assert!(m.run(false, None));
        assert_eq!(m.events.contains(&GetDefaults), get_defaults);
        assert_eq!(m.events.contains(&GetDefaults2), get_defaults2);
        assert!(m.events.contains(&HasGetDefaults));
        assert!(m.events.contains(&HasGetDefaults2));
    }
}

#[test]
fn a_canvas_type_without_a_canvas_uses_the_main_canvas() {
    let mut m = Model::new();
    m.info_type = SCENE;
    m.output_flags = OBS_SOURCE_REQUIRES_CANVAS;
    assert!(m.run(false, None));
    let init = m.events.iter().position(|e| *e == Init).unwrap();
    assert_eq!(
        m.events[init..],
        [
            Init,
            OutputFlags,
            LogNoCanvas,
            MainCanvas,
            InitAudioHotkeys,
            SetFlagsToDefault,
            SetEnabled,
            HasCreate,
            CallCreate,
            HasCreate,
            HasData,
            LogCreated(false),
            FlagsChanged,
            ClearAudioIsDuplicated,
            Finalize(Some(MAIN)),
            SignalCreateCanvas(MAIN),
            // Read again: still the main canvas.
            MainCanvas,
            SignalCreate,
        ]
    );
}

#[test]
fn a_canvas_type_with_no_main_canvas_stays_without_one() {
    let mut m = Model::new();
    m.output_flags = OBS_SOURCE_REQUIRES_CANVAS;
    m.main = None;
    assert!(m.run(false, None));
    assert!(m.events.contains(&Finalize(None)));
    assert!(!m.events.iter().any(|e| matches!(e, SignalCreateCanvas(_))));
    // NULL canvas: announced globally without reading the main canvas
    // again.
    assert_eq!(
        m.events.iter().filter(|e| **e == MainCanvas).count(),
        1,
        "{:?}",
        m.events
    );
    assert_eq!(m.events.last(), Some(&SignalCreate));
}

#[test]
fn a_given_canvas_is_kept_and_compared_with_the_main_canvas() {
    for (flags, canvas) in [
        (VIDEO, OTHER),
        (OBS_SOURCE_REQUIRES_CANVAS, OTHER),
        (VIDEO, MAIN),
        (OBS_SOURCE_REQUIRES_CANVAS, MAIN),
    ] {
        let mut m = Model::new();
        m.output_flags = flags;
        assert!(m.run(false, Some(canvas)));
        assert!(!m.events.contains(&LogNoCanvas));
        let finalize = m.events.iter().position(|e| *e == Finalize(Some(canvas)));
        let mut tail = vec![
            Finalize(Some(canvas)),
            SignalCreateCanvas(canvas),
            MainCanvas,
        ];
        if canvas == MAIN {
            tail.push(SignalCreate);
        }
        assert_eq!(m.events[finalize.unwrap()..], tail);
    }
}

#[test]
fn the_main_canvas_is_read_again_for_the_global_signal() {
    // The main canvas changes after the fallback read: the source keeps the
    // old one and is not announced globally.
    let mut m = Model::new();
    m.output_flags = OBS_SOURCE_REQUIRES_CANVAS;
    let at = 3 + KNOWN_HEAD.len() + 1 + KNOWN_DEFAULTS.len() + 1;
    m.change = Some((at, Some(OTHER), OBS_SOURCE_REQUIRES_CANVAS, true));
    assert!(m.run(false, None));
    assert_eq!(m.events[at - 1], MainCanvas);
    assert!(m.events.contains(&Finalize(Some(MAIN))));
    assert!(m.events.contains(&SignalCreateCanvas(MAIN)));
    assert!(!m.events.contains(&SignalCreate));
}

#[test]
fn the_canvas_flag_is_read_after_init() {
    // Init gives the source the canvas flag: the fallback follows it.
    let mut m = Model::new();
    let init = KNOWN_HEAD.len() + 1 + KNOWN_DEFAULTS.len() + 1;
    m.change = Some((init, Some(MAIN), OBS_SOURCE_REQUIRES_CANVAS, true));
    assert!(m.run(false, None));
    assert_eq!(m.events[init - 1], Init);
    assert!(m.events.contains(&LogNoCanvas));
    assert!(m.events.contains(&Finalize(Some(MAIN))));
}

#[test]
fn a_type_without_create_logs_no_failure() {
    let mut m = Model::new();
    m.has_create = false;
    assert!(m.run(false, None));
    let enabled = m.events.iter().position(|e| *e == SetEnabled).unwrap();
    assert_eq!(
        m.events[enabled..enabled + 4],
        [SetEnabled, HasCreate, HasCreate, LogCreated(false)]
    );
}

#[test]
fn create_returning_no_data_keeps_the_source() {
    let mut m = Model::new();
    m.create_data = false;
    assert!(m.run(false, None));
    let create = m.events.iter().position(|e| *e == CallCreate).unwrap();
    assert_eq!(
        m.events[create..create + 5],
        [
            CallCreate,
            HasCreate,
            HasData,
            LogCreateFailed,
            LogCreated(false)
        ]
    );
    assert!(!m.events.contains(&Destroy));
}

#[test]
fn create_is_read_again_for_the_failure_log() {
    // create clears the type's create callback and returns no data: the
    // second read finds none, so nothing is logged.
    let mut m = Model::new();
    m.create_data = false;
    let create = KNOWN_HEAD.len() + 1 + KNOWN_DEFAULTS.len() + 7;
    m.change = Some((create, Some(MAIN), VIDEO, false));
    assert!(m.run(false, None));
    assert_eq!(m.events[create - 1], CallCreate);
    assert_eq!(m.events[create..create + 2], [HasCreate, LogCreated(false)]);
}

#[test]
fn flags_go_back_to_the_default_only_when_create_changed_them() {
    for changed in [false, true] {
        let mut m = Model::new();
        m.create_changes_flags = changed;
        assert!(m.run(false, None));
        let at = m.events.iter().position(|e| *e == FlagsChanged).unwrap();
        let next = if changed {
            vec![FlagsChanged, SetFlagsToDefault, ClearAudioIsDuplicated]
        } else {
            vec![FlagsChanged, ClearAudioIsDuplicated]
        };
        assert_eq!(m.events[at..at + next.len()], next);
        assert_eq!(
            m.events.iter().filter(|e| **e == SetFlagsToDefault).count(),
            1 + usize::from(changed)
        );
    }
}

#[test]
fn every_combination_keeps_the_invariants() {
    for bits in 0u32..1 << 10 {
        let bit = |n: u32| bits & (1 << n) != 0;
        let mut m = Model::new();
        m.known = bit(0);
        m.info_type = if bit(1) {
            OBS_SOURCE_TYPE_FILTER
        } else {
            INPUT
        };
        m.context_ok = !bit(2);
        m.init_ok = !bit(3);
        m.output_flags = if bit(4) {
            OBS_SOURCE_REQUIRES_CANVAS
        } else {
            VIDEO
        };
        m.has_create = !bit(5);
        m.create_data = !bit(6);
        m.create_changes_flags = bit(7);
        let private = bit(8);
        let canvas = bit(9).then_some(OTHER);
        let created = m.run(private, canvas);
        assert_eq!(created, m.context_ok && m.init_ok, "{bits:#x}");
        assert_eq!(m.events[0], Alloc);
        assert_eq!(m.events[1], FindInfo);
        let destroyed = m.events.ends_with(&[LogFailed, Destroy]);
        assert_eq!(destroyed, !created, "{bits:#x}");
        assert_eq!(
            m.events.contains(&CallCreate),
            created && m.known && m.has_create
        );
        let private = private || (m.known && m.info_type == OBS_SOURCE_TYPE_FILTER);
        if created {
            assert_eq!(m.events.contains(&InitAudioHotkeys), !private);
            assert!(m.events.contains(&LogCreated(private)));
            assert!(m.events.iter().any(|e| matches!(e, Finalize(_))));
            if private {
                assert!(matches!(m.events.last(), Some(Finalize(_))));
            }
        }
    }
}
