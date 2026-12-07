//! Tier 1 for `obs_output::output_create` (#6268): the cases of
//! `test/cmocka/test_output_create.c` and `test_pthread_init_failures.c`'s
//! output steps on a model, plus every failure point and the full order of
//! every step.
use obs_output::output_create::{Create, Mutex, create};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Find,
    Alloc,
    InitMutex(Mutex),
    InitStopping,
    InitContext,
    AddSignals,
    SignalStopping,
    LogNotFound,
    OwnId,
    CopyInfo,
    SetOwner,
    Encoded,
    CoreVideo,
    CoreAudio,
    HasDefaults,
    Defaults,
    InitReconnect,
    ReconnectDefaults,
    SetValid,
    InitControl,
    Serial,
    Insert,
    PluginCreate,
    HasData,
    LogFailed,
    LogCreated,
    Destroy,
}

/// The step that fails, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fail {
    Mutex(Mutex),
    Stopping,
    Context,
    Reconnect,
}

#[derive(Debug)]
struct Model {
    registered: bool,
    encoded_flag: bool,
    get_defaults: bool,
    plugin_gives_data: bool,
    fail: Option<Fail>,
    // State the steps build.
    info_copied: bool,
    data: bool,
    calls: Vec<Call>,
}

impl Model {
    /// A registered raw output type with defaults whose create succeeds.
    fn new() -> Self {
        Self {
            registered: true,
            encoded_flag: false,
            get_defaults: true,
            plugin_gives_data: true,
            fail: None,
            info_copied: false,
            data: false,
            calls: Vec::new(),
        }
    }

    fn run(mut self) -> (bool, Vec<Call>) {
        let returned = create(&mut self);
        (returned, self.calls)
    }

    fn fails(&self, step: Fail) -> bool {
        self.fail == Some(step)
    }
}

impl Create for Model {
    fn find_info(&mut self) -> bool {
        self.calls.push(Call::Find);
        self.registered
    }
    fn alloc(&mut self) {
        self.calls.push(Call::Alloc);
    }
    fn init_mutex(&mut self, mutex: Mutex) -> bool {
        self.calls.push(Call::InitMutex(mutex));
        !self.fails(Fail::Mutex(mutex))
    }
    fn init_stopping_event(&mut self) -> bool {
        self.calls.push(Call::InitStopping);
        !self.fails(Fail::Stopping)
    }
    fn init_context(&mut self) -> bool {
        self.calls.push(Call::InitContext);
        !self.fails(Fail::Context)
    }
    fn add_signals(&mut self) {
        self.calls.push(Call::AddSignals);
    }
    fn signal_stopping(&mut self) {
        self.calls.push(Call::SignalStopping);
    }
    fn log_not_found(&mut self) {
        self.calls.push(Call::LogNotFound);
    }
    fn own_id(&mut self) {
        self.calls.push(Call::OwnId);
    }
    fn copy_info(&mut self) {
        self.calls.push(Call::CopyInfo);
        self.info_copied = true;
    }
    fn set_owner(&mut self) {
        self.calls.push(Call::SetOwner);
    }
    fn encoded(&mut self) -> bool {
        self.calls.push(Call::Encoded);
        // An unknown id's zeroed info has no flags.
        self.info_copied && self.encoded_flag
    }
    fn use_core_video(&mut self) {
        self.calls.push(Call::CoreVideo);
    }
    fn use_core_audio(&mut self) {
        self.calls.push(Call::CoreAudio);
    }
    fn has_get_defaults(&mut self) -> bool {
        self.calls.push(Call::HasDefaults);
        self.info_copied && self.get_defaults
    }
    fn get_defaults(&mut self) {
        self.calls.push(Call::Defaults);
    }
    fn init_reconnect_event(&mut self) -> bool {
        self.calls.push(Call::InitReconnect);
        !self.fails(Fail::Reconnect)
    }
    fn set_reconnect_defaults(&mut self) {
        self.calls.push(Call::ReconnectDefaults);
    }
    fn set_valid(&mut self) {
        self.calls.push(Call::SetValid);
    }
    fn init_control(&mut self) {
        self.calls.push(Call::InitControl);
    }
    fn assign_serial(&mut self) {
        self.calls.push(Call::Serial);
    }
    fn insert(&mut self) {
        self.calls.push(Call::Insert);
    }
    fn plugin_create(&mut self) {
        self.calls.push(Call::PluginCreate);
        self.data = self.plugin_gives_data;
    }
    fn has_data(&mut self) -> bool {
        self.calls.push(Call::HasData);
        self.data
    }
    fn log_create_failed(&mut self) {
        self.calls.push(Call::LogFailed);
    }
    fn log_created(&mut self) {
        self.calls.push(Call::LogCreated);
    }
    fn destroy(&mut self) {
        self.calls.push(Call::Destroy);
    }
}

use Call::*;

/// Everything up to and including the stopping event's signal.
const SETUP: [Call; 10] = [
    Find,
    Alloc,
    InitMutex(Mutex::Interleaved),
    InitMutex(Mutex::Delay),
    InitMutex(Mutex::Pause),
    InitMutex(Mutex::PktCallbacks),
    InitStopping,
    InitContext,
    AddSignals,
    SignalStopping,
];

/// From the reconnect event to the list insertion.
const FINISH: [Call; 6] = [
    InitReconnect,
    ReconnectDefaults,
    SetValid,
    InitControl,
    Serial,
    Insert,
];

fn expected(middle: &[Call], tail: &[Call]) -> Vec<Call> {
    let mut calls = SETUP.to_vec();
    calls.extend_from_slice(middle);
    calls.extend_from_slice(&FINISH);
    calls.extend_from_slice(tail);
    calls
}

/// test_output_create: a registered raw output with defaults: the info is
/// copied and owned by its module, it takes core video then audio, its
/// defaults run before the reconnect event, and the plugin's create runs
/// after the insertion, then the "created" line.
#[test]
fn registered_raw_output_runs_every_step_in_order() {
    let (returned, calls) = Model::new().run();
    assert!(returned);
    assert_eq!(
        calls,
        expected(
            &[
                CopyInfo,
                SetOwner,
                Encoded,
                CoreVideo,
                CoreAudio,
                HasDefaults,
                Defaults
            ],
            &[PluginCreate, HasData, LogCreated],
        )
    );
}

/// test_output_create: an encoded output gets neither core video nor audio.
#[test]
fn encoded_output_takes_no_core_media() {
    let mut model = Model::new();
    model.encoded_flag = true;
    model.get_defaults = false;
    let (returned, calls) = model.run();
    assert!(returned);
    assert_eq!(
        calls,
        expected(
            &[CopyInfo, SetOwner, Encoded, HasDefaults],
            &[PluginCreate, HasData, LogCreated],
        )
    );
}

/// test_output_create: a plugin create that gives no data logs the failure,
/// then the "created" line, and the output is still returned.
#[test]
fn plugin_without_data_logs_failure_and_still_returns() {
    let mut model = Model::new();
    model.plugin_gives_data = false;
    let (returned, calls) = model.run();
    assert!(returned);
    assert_eq!(
        calls[calls.len() - 4..],
        [PluginCreate, HasData, LogFailed, LogCreated]
    );
    assert!(!calls.contains(&Destroy));
}

/// test_output_create: an unregistered id logs "not found" and owns a copy
/// of the id, takes core media (no flags), has no defaults, never calls a
/// plugin, logs the failed line and then the "created" line.
#[test]
fn unregistered_id_owns_its_id_and_calls_no_plugin() {
    let mut model = Model::new();
    model.registered = false;
    let (returned, calls) = model.run();
    assert!(returned);
    assert_eq!(
        calls,
        expected(
            &[
                LogNotFound,
                OwnId,
                Encoded,
                CoreVideo,
                CoreAudio,
                HasDefaults
            ],
            &[HasData, LogFailed, LogCreated],
        )
    );
}

/// test_pthread_init_failures: each mutex, the stopping event and the
/// context failing destroys the output at once and returns NULL; nothing
/// after the failed step runs.
#[test]
fn an_early_failure_destroys_and_returns_null() {
    let failures = [
        (Fail::Mutex(Mutex::Interleaved), 3),
        (Fail::Mutex(Mutex::Delay), 4),
        (Fail::Mutex(Mutex::Pause), 5),
        (Fail::Mutex(Mutex::PktCallbacks), 6),
        (Fail::Stopping, 7),
        (Fail::Context, 8),
    ];
    for registered in [true, false] {
        for (fail, done) in failures {
            let mut model = Model::new();
            model.registered = registered;
            model.fail = Some(fail);
            let (returned, calls) = model.run();
            assert!(!returned, "{fail:?}");
            let mut want = SETUP[..done].to_vec();
            want.push(Destroy);
            assert_eq!(calls, want, "{fail:?} registered={registered}");
        }
    }
}

/// test_pthread_init_failures: the reconnect event failing destroys the
/// output after its info, media and defaults, before it is valid, listed
/// or handed to the plugin.
#[test]
fn reconnect_event_failure_destroys_before_listing() {
    for registered in [true, false] {
        let mut model = Model::new();
        model.registered = registered;
        model.fail = Some(Fail::Reconnect);
        let (returned, calls) = model.run();
        assert!(!returned);
        assert_eq!(calls.last(), Some(&Destroy));
        assert_eq!(calls[calls.len() - 2], InitReconnect);
        for never in [
            ReconnectDefaults,
            SetValid,
            InitControl,
            Serial,
            Insert,
            PluginCreate,
            HasData,
            LogFailed,
            LogCreated,
        ] {
            assert!(!calls.contains(&never), "{never:?} after the failure");
        }
    }
}

/// The type is looked up before the allocation, and the plugin is called
/// only after the output is valid, has its control block and is listed.
#[test]
fn lookup_precedes_alloc_and_plugin_follows_listing() {
    let (_, calls) = Model::new().run();
    let at = |c: Call| calls.iter().position(|x| *x == c).unwrap();
    assert!(at(Find) < at(Alloc));
    assert!(at(SetValid) < at(PluginCreate));
    assert!(at(InitControl) < at(PluginCreate));
    assert!(at(Insert) < at(PluginCreate));
    assert!(at(SignalStopping) < at(CopyInfo));
}

/// Every combination of the model's flags returns the output exactly when
/// nothing failed, and the "created" line is the last call of every
/// returned output.
#[test]
fn every_combination_returns_unless_a_step_failed() {
    let fails = [
        None,
        Some(Fail::Mutex(Mutex::Interleaved)),
        Some(Fail::Mutex(Mutex::Delay)),
        Some(Fail::Mutex(Mutex::Pause)),
        Some(Fail::Mutex(Mutex::PktCallbacks)),
        Some(Fail::Stopping),
        Some(Fail::Context),
        Some(Fail::Reconnect),
    ];
    for bits in 0..16u8 {
        for fail in fails {
            let model = Model {
                registered: bits & 1 != 0,
                encoded_flag: bits & 2 != 0,
                get_defaults: bits & 4 != 0,
                plugin_gives_data: bits & 8 != 0,
                fail,
                ..Model::new()
            };
            let (returned, calls) = model.run();
            assert_eq!(returned, fail.is_none(), "{bits} {fail:?}");
            let last = if returned { LogCreated } else { Destroy };
            assert_eq!(calls.last(), Some(&last));
            assert_eq!(
                calls.iter().filter(|c| **c == Destroy).count(),
                usize::from(!returned)
            );
        }
    }
}
