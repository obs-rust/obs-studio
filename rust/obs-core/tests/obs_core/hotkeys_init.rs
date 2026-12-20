//! Tier 1 for `obs_init_hotkeys()`, `stop_hotkeys()` and
//! `obs_free_hotkeys()` (#6536): the safe core over a recording [`Host`].
//! Every branch of the original, step by step: the default strings, the
//! mutex before the platform layer, each init step failing (only a thread
//! that never started loses its ready event), the wait after the start, the
//! stop with and without a started thread, and the free order.
use obs_core::hotkeys_init::{
    DEFAULT_STRINGS, Host, MUTE, PUSH_TO_MUTE, PUSH_TO_TALK, SCENEITEM_HIDE, SCENEITEM_SHOW,
    Strings, UNMUTE, free_hotkeys, init_hotkeys, stop_hotkeys,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    ResetFields,
    SetStrings([String; 6]),
    InitMutex,
    InitPlatform,
    InitStopEvent,
    InitReadyEvent,
    StartThread,
    DestroyReadyEvent,
    WaitReady,
    SetStrictModifiers,
    SetThreadInitialized(bool),
    ThreadInitialized,
    SignalStop,
    JoinThread,
    DestroyStopEvent,
    FreeRegistered,
    FreeStrings,
    FreeNameMap,
    FreePlatform,
    FreeBackground,
    DestroyMutex,
}

use Step::*;

struct Recorder {
    mutex: bool,
    platform: bool,
    stop_event: bool,
    ready_event: bool,
    thread: bool,
    started: bool,
    steps: Vec<Step>,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            mutex: true,
            platform: true,
            stop_event: true,
            ready_event: true,
            thread: true,
            started: false,
            steps: Vec::new(),
        }
    }
}

fn texts(s: &Strings<'_>) -> [String; 6] {
    [
        s.mute,
        s.unmute,
        s.push_to_mute,
        s.push_to_talk,
        s.sceneitem_show,
        s.sceneitem_hide,
    ]
    .map(|t| t.to_str().unwrap().to_owned())
}

impl Host for Recorder {
    fn reset_fields(&mut self) {
        self.steps.push(ResetFields);
    }
    fn set_strings(&mut self, strings: &Strings<'_>) {
        self.steps.push(SetStrings(texts(strings)));
    }
    fn init_mutex(&mut self) -> bool {
        self.steps.push(InitMutex);
        self.mutex
    }
    fn init_platform(&mut self) -> bool {
        self.steps.push(InitPlatform);
        self.platform
    }
    fn init_stop_event(&mut self) -> bool {
        self.steps.push(InitStopEvent);
        self.stop_event
    }
    fn init_ready_event(&mut self) -> bool {
        self.steps.push(InitReadyEvent);
        self.ready_event
    }
    fn start_thread(&mut self) -> bool {
        self.steps.push(StartThread);
        self.thread
    }
    fn destroy_ready_event(&mut self) {
        self.steps.push(DestroyReadyEvent);
    }
    fn wait_ready(&mut self) {
        self.steps.push(WaitReady);
    }
    fn set_strict_modifiers(&mut self) {
        self.steps.push(SetStrictModifiers);
    }
    fn set_thread_initialized(&mut self, initialized: bool) {
        self.steps.push(SetThreadInitialized(initialized));
        self.started = initialized;
    }
    fn thread_initialized(&mut self) -> bool {
        self.steps.push(ThreadInitialized);
        self.started
    }
    fn signal_stop(&mut self) {
        self.steps.push(SignalStop);
    }
    fn join_thread(&mut self) {
        self.steps.push(JoinThread);
    }
    fn destroy_stop_event(&mut self) {
        self.steps.push(DestroyStopEvent);
    }
    fn free_registered(&mut self) {
        self.steps.push(FreeRegistered);
    }
    fn free_strings(&mut self) {
        self.steps.push(FreeStrings);
    }
    fn free_name_map(&mut self) {
        self.steps.push(FreeNameMap);
    }
    fn free_platform(&mut self) {
        self.steps.push(FreePlatform);
    }
    fn free_background(&mut self) {
        self.steps.push(FreeBackground);
    }
    fn destroy_mutex(&mut self) {
        self.steps.push(DestroyMutex);
    }
}

fn defaults() -> Step {
    SetStrings(texts(&DEFAULT_STRINGS))
}

/// The steps up to and including `last` of a start where every step works.
fn started_until(last: &Step) -> Vec<Step> {
    let all = [
        ResetFields,
        defaults(),
        SetStrictModifiers,
        InitMutex,
        InitPlatform,
        InitStopEvent,
        InitReadyEvent,
        StartThread,
    ];
    let end = all.iter().position(|s| s == last).unwrap();
    all[..=end].to_vec()
}

#[test]
fn hotkeys_init_defaults_are_the_originals() {
    assert_eq!(MUTE, c"Mute");
    assert_eq!(UNMUTE, c"Unmute");
    assert_eq!(PUSH_TO_MUTE, c"Push-to-mute");
    assert_eq!(PUSH_TO_TALK, c"Push-to-talk");
    assert_eq!(SCENEITEM_SHOW, c"Show '%1'");
    assert_eq!(SCENEITEM_HIDE, c"Hide '%1'");
    assert_eq!(
        texts(&DEFAULT_STRINGS),
        [
            "Mute",
            "Unmute",
            "Push-to-mute",
            "Push-to-talk",
            "Show '%1'",
            "Hide '%1'"
        ]
        .map(str::to_owned)
    );
}

#[test]
fn hotkeys_init_starts_in_the_originals_order() {
    let mut r = Recorder::default();
    assert!(init_hotkeys(&mut r));
    let mut expected = started_until(&StartThread);
    expected.extend([WaitReady, SetThreadInitialized(true)]);
    assert_eq!(r.steps, expected);
}

#[test]
fn hotkeys_init_makes_the_mutex_before_the_platform_layer() {
    let mut r = Recorder::default();
    init_hotkeys(&mut r);
    let mutex = r.steps.iter().position(|s| *s == InitMutex).unwrap();
    let platform = r.steps.iter().position(|s| *s == InitPlatform).unwrap();
    assert!(mutex < platform);
}

#[test]
fn hotkeys_init_sets_strict_modifiers_before_any_thread_can_read_them() {
    // #7379: the hotkey thread reads the field on its first poll, and the
    // portal thread that the platform layer starts on Wayland reads it when
    // it injects a shortcut. No lock orders a later write with those reads.
    let mut r = Recorder::default();
    assert!(init_hotkeys(&mut r));
    let at = |step: &Step| r.steps.iter().position(|s| s == step).unwrap();
    assert!(at(&SetStrictModifiers) < at(&InitPlatform));
    assert!(at(&SetStrictModifiers) < at(&StartThread));
}

#[test]
fn hotkeys_init_stops_at_a_failed_mutex() {
    let mut r = Recorder {
        mutex: false,
        ..Recorder::default()
    };
    assert!(!init_hotkeys(&mut r));
    assert_eq!(r.steps, started_until(&InitMutex));
}

#[test]
fn hotkeys_init_stops_at_a_failed_platform_layer() {
    let mut r = Recorder {
        platform: false,
        ..Recorder::default()
    };
    assert!(!init_hotkeys(&mut r));
    assert_eq!(r.steps, started_until(&InitPlatform));
}

#[test]
fn hotkeys_init_stops_at_a_failed_stop_event() {
    let mut r = Recorder {
        stop_event: false,
        ..Recorder::default()
    };
    assert!(!init_hotkeys(&mut r));
    assert_eq!(r.steps, started_until(&InitStopEvent));
}

#[test]
fn hotkeys_init_stops_at_a_failed_ready_event() {
    let mut r = Recorder {
        ready_event: false,
        ..Recorder::default()
    };
    assert!(!init_hotkeys(&mut r));
    assert_eq!(r.steps, started_until(&InitReadyEvent));
}

#[test]
fn hotkeys_init_destroys_the_ready_event_of_a_thread_that_never_started() {
    let mut r = Recorder {
        thread: false,
        ..Recorder::default()
    };
    assert!(!init_hotkeys(&mut r));
    let mut expected = started_until(&StartThread);
    expected.push(DestroyReadyEvent);
    assert_eq!(r.steps, expected);
    assert!(!r.started);
}

#[test]
fn hotkeys_init_keeps_the_ready_event_after_the_wait() {
    // #684: the event outlives the thread; only stop destroys it.
    let mut r = Recorder::default();
    init_hotkeys(&mut r);
    assert!(!r.steps.contains(&DestroyReadyEvent));
    let wait = r.steps.iter().position(|s| *s == WaitReady).unwrap();
    let start = r.steps.iter().position(|s| *s == StartThread).unwrap();
    assert_eq!(wait, start + 1);
}

#[test]
fn hotkeys_stop_joins_a_started_thread() {
    let mut r = Recorder {
        started: true,
        ..Recorder::default()
    };
    stop_hotkeys(&mut r);
    assert_eq!(
        r.steps,
        [
            ThreadInitialized,
            SignalStop,
            JoinThread,
            SetThreadInitialized(false),
            DestroyStopEvent,
            DestroyReadyEvent,
            FreeRegistered,
        ]
    );
    assert!(!r.started);
}

#[test]
fn hotkeys_stop_without_a_thread_only_frees() {
    let mut r = Recorder::default();
    stop_hotkeys(&mut r);
    assert_eq!(
        r.steps,
        [
            ThreadInitialized,
            DestroyStopEvent,
            DestroyReadyEvent,
            FreeRegistered,
        ]
    );
}

#[test]
fn hotkeys_free_releases_everything_mutex_last() {
    let mut r = Recorder::default();
    free_hotkeys(&mut r);
    assert_eq!(
        r.steps,
        [
            FreeStrings,
            FreeNameMap,
            FreePlatform,
            FreeBackground,
            DestroyMutex,
        ]
    );
}

#[test]
fn hotkeys_start_stop_free_round_trip() {
    let mut r = Recorder::default();
    assert!(init_hotkeys(&mut r));
    r.steps.clear();
    stop_hotkeys(&mut r);
    free_hotkeys(&mut r);
    assert_eq!(r.steps.first(), Some(&ThreadInitialized));
    assert!(r.steps.contains(&JoinThread));
    assert_eq!(r.steps.last(), Some(&DestroyMutex));
}
