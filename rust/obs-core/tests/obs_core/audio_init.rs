//! Tier 1 for `obs_init_audio()`, `stop_audio()` and `obs_free_audio()`
//! (#6528): the safe core over a recording [`Host`]. Every branch of the
//! original, step by step: each mutex failing (the first destroyed again
//! when the second fails), the monitoring mix off, on and failing, each
//! output open code, the stop with and without an output, and the free with
//! and without an output and with and without the mutexes (#2910).
use core::ffi::CStr;

use obs_core::audio_init::{
    DEFAULT_DEVICE_ID, DEFAULT_DEVICE_NAME, Host, INVALID_PARAMETERS, MIX_FAILED, OPEN_FAILED,
    OUTPUT_INVALIDPARAM, OUTPUT_SUCCESS, free_audio, init_audio, stop_audio,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    InitMonitoringMutex,
    InitTaskMutex,
    DestroyMonitoringMutex,
    DestroyTaskMutex,
    SetMutexesInitialised,
    MutexesInitialised,
    QueueAudioThread,
    SetMonitoringDevice(String, String),
    ClearDuplicatingSource,
    MonitoringMixEnabled,
    CreateMonitoringMix,
    ConnectDeduplication,
    OpenOutput,
    LogError(String),
    HasOutput,
    CloseOutput,
    ClearOutput,
    FreeRenderLists,
    FreeMonitoring,
    DestroyMonitoringMix,
    FreeTasks,
    Clear,
}

use Step::*;

struct Recorder {
    monitoring_mutex: bool,
    task_mutex: bool,
    mix_enabled: bool,
    mix_created: bool,
    open: i32,
    output: bool,
    mutexes: bool,
    steps: Vec<Step>,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            monitoring_mutex: true,
            task_mutex: true,
            mix_enabled: false,
            mix_created: true,
            open: OUTPUT_SUCCESS,
            output: false,
            mutexes: false,
            steps: Vec::new(),
        }
    }
}

fn text(s: &CStr) -> String {
    s.to_str().unwrap().to_owned()
}

impl Host for Recorder {
    fn init_monitoring_mutex(&mut self) -> bool {
        self.steps.push(InitMonitoringMutex);
        self.monitoring_mutex
    }
    fn init_task_mutex(&mut self) -> bool {
        self.steps.push(InitTaskMutex);
        self.task_mutex
    }
    fn destroy_monitoring_mutex(&mut self) {
        self.steps.push(DestroyMonitoringMutex);
    }
    fn destroy_task_mutex(&mut self) {
        self.steps.push(DestroyTaskMutex);
    }
    fn set_mutexes_initialised(&mut self) {
        self.steps.push(SetMutexesInitialised);
        self.mutexes = true;
    }
    fn mutexes_initialised(&mut self) -> bool {
        self.steps.push(MutexesInitialised);
        self.mutexes
    }
    fn queue_audio_thread(&mut self) {
        self.steps.push(QueueAudioThread);
    }
    fn set_monitoring_device(&mut self, name: &CStr, id: &CStr) {
        self.steps.push(SetMonitoringDevice(text(name), text(id)));
    }
    fn clear_duplicating_source(&mut self) {
        self.steps.push(ClearDuplicatingSource);
    }
    fn monitoring_mix_enabled(&mut self) -> bool {
        self.steps.push(MonitoringMixEnabled);
        self.mix_enabled
    }
    fn create_monitoring_mix(&mut self) -> bool {
        self.steps.push(CreateMonitoringMix);
        self.mix_created
    }
    fn connect_deduplication(&mut self) {
        self.steps.push(ConnectDeduplication);
    }
    fn open_output(&mut self) -> i32 {
        self.steps.push(OpenOutput);
        if self.open == OUTPUT_SUCCESS {
            self.output = true;
        }
        self.open
    }
    fn log_error(&mut self, message: &CStr) {
        self.steps.push(LogError(text(message)));
    }
    fn has_output(&mut self) -> bool {
        self.steps.push(HasOutput);
        self.output
    }
    fn close_output(&mut self) {
        self.steps.push(CloseOutput);
    }
    fn clear_output(&mut self) {
        self.steps.push(ClearOutput);
        self.output = false;
    }
    fn free_render_lists(&mut self) {
        self.steps.push(FreeRenderLists);
    }
    fn free_monitoring(&mut self) {
        self.steps.push(FreeMonitoring);
    }
    fn destroy_monitoring_mix(&mut self) {
        self.steps.push(DestroyMonitoringMix);
    }
    fn free_tasks(&mut self) {
        self.steps.push(FreeTasks);
    }
    fn clear(&mut self) {
        self.steps.push(Clear);
        self.output = false;
        self.mutexes = false;
    }
}

fn device() -> Step {
    SetMonitoringDevice("Default".into(), "default".into())
}

/// The steps of an init that gets past both mutexes, up to the open.
fn opened(mix: &[Step]) -> Vec<Step> {
    let mut steps = vec![
        InitMonitoringMutex,
        InitTaskMutex,
        SetMutexesInitialised,
        QueueAudioThread,
        device(),
        ClearDuplicatingSource,
        MonitoringMixEnabled,
    ];
    steps.extend_from_slice(mix);
    steps.extend([ConnectDeduplication, OpenOutput]);
    steps
}

#[test]
fn audio_init_defaults_are_the_originals() {
    assert_eq!(DEFAULT_DEVICE_NAME, c"Default");
    assert_eq!(DEFAULT_DEVICE_ID, c"default");
    assert_eq!(MIX_FAILED, c"Failed to create audio monitoring mix");
    assert_eq!(INVALID_PARAMETERS, c"Invalid audio parameters specified");
    assert_eq!(OPEN_FAILED, c"Could not open audio output");
    assert_eq!(OUTPUT_SUCCESS, 0);
    assert_eq!(OUTPUT_INVALIDPARAM, -1);
}

#[test]
fn audio_init_opens_in_the_originals_order() {
    let mut host = Recorder::default();
    assert!(init_audio(&mut host));
    assert_eq!(host.steps, opened(&[]));
    assert!(host.mutexes);
}

#[test]
fn audio_init_creates_the_mix_when_the_host_enables_it() {
    let mut host = Recorder {
        mix_enabled: true,
        ..Recorder::default()
    };
    assert!(init_audio(&mut host));
    assert_eq!(host.steps, opened(&[CreateMonitoringMix]));
}

#[test]
fn audio_init_logs_a_failed_mix_and_goes_on() {
    let mut host = Recorder {
        mix_enabled: true,
        mix_created: false,
        ..Recorder::default()
    };
    assert!(init_audio(&mut host));
    assert_eq!(
        host.steps,
        opened(&[CreateMonitoringMix, LogError(text(MIX_FAILED))])
    );
}

#[test]
fn audio_init_stops_at_a_failed_monitoring_mutex() {
    let mut host = Recorder {
        monitoring_mutex: false,
        ..Recorder::default()
    };
    assert!(!init_audio(&mut host));
    assert_eq!(host.steps, [InitMonitoringMutex]);
    assert!(!host.mutexes);
}

#[test]
fn audio_init_destroys_the_first_mutex_when_the_second_fails() {
    let mut host = Recorder {
        task_mutex: false,
        ..Recorder::default()
    };
    assert!(!init_audio(&mut host));
    assert_eq!(
        host.steps,
        [InitMonitoringMutex, InitTaskMutex, DestroyMonitoringMutex]
    );
    assert!(!host.mutexes);
}

#[test]
fn audio_init_logs_invalid_parameters() {
    let mut host = Recorder {
        open: OUTPUT_INVALIDPARAM,
        ..Recorder::default()
    };
    assert!(!init_audio(&mut host));
    let mut expected = opened(&[]);
    expected.push(LogError(text(INVALID_PARAMETERS)));
    assert_eq!(host.steps, expected);
    // The mutexes stay for obs_free_audio() to destroy.
    assert!(host.mutexes);
}

#[test]
fn audio_init_logs_any_other_open_failure() {
    for open in [-2, -3, 1, 7, i32::MIN, i32::MAX] {
        let mut host = Recorder {
            open,
            ..Recorder::default()
        };
        assert!(!init_audio(&mut host), "{open}");
        let mut expected = opened(&[]);
        expected.push(LogError(text(OPEN_FAILED)));
        assert_eq!(host.steps, expected, "{open}");
    }
}

#[test]
fn audio_stop_closes_and_clears_an_output() {
    let mut host = Recorder {
        output: true,
        ..Recorder::default()
    };
    stop_audio(&mut host);
    assert_eq!(host.steps, [HasOutput, CloseOutput, ClearOutput]);
    assert!(!host.output);
}

#[test]
fn audio_stop_without_an_output_does_nothing_else() {
    let mut host = Recorder::default();
    stop_audio(&mut host);
    assert_eq!(host.steps, [HasOutput]);
}

#[test]
fn audio_free_releases_everything_in_order() {
    let mut host = Recorder {
        output: true,
        mutexes: true,
        ..Recorder::default()
    };
    free_audio(&mut host);
    assert_eq!(
        host.steps,
        [
            HasOutput,
            CloseOutput,
            FreeRenderLists,
            FreeMonitoring,
            DestroyMonitoringMix,
            FreeTasks,
            MutexesInitialised,
            DestroyTaskMutex,
            DestroyMonitoringMutex,
            Clear,
        ]
    );
}

#[test]
fn audio_free_of_a_never_opened_core_destroys_no_mutex() {
    let mut host = Recorder::default();
    free_audio(&mut host);
    assert_eq!(
        host.steps,
        [
            HasOutput,
            FreeRenderLists,
            FreeMonitoring,
            DestroyMonitoringMix,
            FreeTasks,
            MutexesInitialised,
            Clear,
        ]
    );
}

#[test]
fn audio_free_after_a_failed_open_destroys_both_mutexes() {
    let mut host = Recorder {
        open: OUTPUT_INVALIDPARAM,
        ..Recorder::default()
    };
    assert!(!init_audio(&mut host));
    host.steps.clear();
    free_audio(&mut host);
    assert_eq!(
        host.steps,
        [
            HasOutput,
            FreeRenderLists,
            FreeMonitoring,
            DestroyMonitoringMix,
            FreeTasks,
            MutexesInitialised,
            DestroyTaskMutex,
            DestroyMonitoringMutex,
            Clear,
        ]
    );
}
