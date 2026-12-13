//! Tier 1: the safe core of `libobs/obs-source-profiler-procs.c.h` (#6460).
//!
//! The handlers are the calldata seam of the four procs `obs_init_handlers()`
//! registers; the routines behind them are already Rust (#5939), so this pins
//! what the seam does with the calldata and in what order: the `seconds`
//! clamp, `started` from the routine's answer, and the copy-then-release both
//! JSON handlers do.
//!
//! [`Model`] poses as the calldata and the routines, and records every call,
//! so the order of the copy and the release is checked rather than assumed.

use std::cell::RefCell;
use std::ffi::{CStr, CString};

use obs_core::source_profiler_procs::{self, GPU, Host, JSON, SECONDS, STARTED, clamp_seconds};

/// One call the seam made, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    RunStart(bool, u32),
    RunStop,
    StatusJson,
    ResultsJson,
    SetString(String),
    Free,
}

/// The calldata the handlers read and write.
#[derive(Debug, Default)]
struct Data {
    gpu: Option<bool>,
    seconds: Option<i64>,
    started: Option<bool>,
    json: Option<String>,
}

/// The routines' answer and the call log.
#[derive(Debug, Default)]
struct Model {
    started: bool,
    status: String,
    results: String,
    calls: RefCell<Vec<Call>>,
}

impl Model {
    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    fn with_started(started: bool) -> Self {
        Self {
            started,
            ..Self::default()
        }
    }
}

impl Host for Model {
    type Data = Data;
    type Json = CString;

    fn bool_in(&self, data: &Data, name: &'static CStr) -> bool {
        assert_eq!(name, GPU);
        data.gpu.unwrap_or(false)
    }

    fn int_in(&self, data: &Data, name: &'static CStr) -> i64 {
        assert_eq!(name, SECONDS);
        data.seconds.unwrap_or(0)
    }

    fn set_bool(&self, data: &mut Data, name: &'static CStr, value: bool) {
        assert_eq!(name, STARTED);
        data.started = Some(value);
    }

    fn set_string(&self, data: &mut Data, name: &'static CStr, value: &CStr) {
        assert_eq!(name, JSON);
        let text = value.to_string_lossy().into_owned();
        self.calls.borrow_mut().push(Call::SetString(text.clone()));
        data.json = Some(text);
    }

    fn run_start(&self, gpu: bool, seconds: u32) -> bool {
        self.calls.borrow_mut().push(Call::RunStart(gpu, seconds));
        self.started
    }

    fn run_stop(&self) {
        self.calls.borrow_mut().push(Call::RunStop);
    }

    fn run_status_json(&self) -> CString {
        self.calls.borrow_mut().push(Call::StatusJson);
        CString::new(self.status.clone()).expect("test fixture is NUL-free")
    }

    fn run_results_json(&self) -> CString {
        self.calls.borrow_mut().push(Call::ResultsJson);
        CString::new(self.results.clone()).expect("test fixture is NUL-free")
    }

    fn json<'a>(&self, json: &'a CString) -> &'a CStr {
        json.as_c_str()
    }

    fn free_json(&self, json: CString) {
        // The seam must release the block the routine returned.
        let text = json.to_string_lossy().into_owned();
        assert!(
            text == self.status || text == self.results,
            "released a block the routines did not return: {text:?}"
        );
        self.calls.borrow_mut().push(Call::Free);
    }
}

#[test]
fn clamp_keeps_a_negative_seconds_at_zero() {
    assert_eq!(clamp_seconds(-1), 0);
    assert_eq!(clamp_seconds(-4_294_967_296), 0);
    assert_eq!(clamp_seconds(i64::MIN), 0);
}

#[test]
fn clamp_keeps_zero_and_one() {
    assert_eq!(clamp_seconds(0), 0);
    assert_eq!(clamp_seconds(1), 1);
}

#[test]
fn clamp_keeps_u32_max_itself() {
    assert_eq!(clamp_seconds(i64::from(u32::MAX)), u32::MAX);
}

#[test]
fn clamp_caps_above_u32_max() {
    assert_eq!(clamp_seconds(i64::from(u32::MAX) + 1), u32::MAX);
    assert_eq!(clamp_seconds(i64::MAX), u32::MAX);
}

#[test]
fn run_start_reports_the_routine_started() {
    let model = Model::with_started(true);
    let mut data = Data {
        gpu: Some(true),
        seconds: Some(30),
        ..Data::default()
    };

    source_profiler_procs::run_start(&model, &mut data);

    assert_eq!(data.started, Some(true));
    assert_eq!(model.calls(), [Call::RunStart(true, 30)]);
}

#[test]
fn run_start_reports_the_routine_did_not_start() {
    let model = Model::with_started(false);
    let mut data = Data {
        gpu: Some(false),
        seconds: Some(5),
        ..Data::default()
    };

    source_profiler_procs::run_start(&model, &mut data);

    assert_eq!(data.started, Some(false));
    assert_eq!(model.calls(), [Call::RunStart(false, 5)]);
}

#[test]
fn run_start_clamps_before_the_routine_sees_the_seconds() {
    for (requested, expected) in [
        (-1, 0),
        (i64::MIN, 0),
        (0, 0),
        (i64::from(u32::MAX), u32::MAX),
        (i64::from(u32::MAX) + 1, u32::MAX),
        (i64::MAX, u32::MAX),
    ] {
        let model = Model::with_started(true);
        let mut data = Data {
            gpu: Some(true),
            seconds: Some(requested),
            ..Data::default()
        };

        source_profiler_procs::run_start(&model, &mut data);

        assert_eq!(
            model.calls(),
            [Call::RunStart(true, expected)],
            "{requested}"
        );
    }
}

#[test]
fn run_start_defaults_a_missing_gpu_and_seconds() {
    let model = Model::with_started(true);
    let mut data = Data::default();

    source_profiler_procs::run_start(&model, &mut data);

    assert_eq!(data.started, Some(true));
    assert_eq!(model.calls(), [Call::RunStart(false, 0)]);
}

#[test]
fn run_start_writes_only_started() {
    let model = Model::with_started(true);
    let mut data = Data {
        gpu: Some(true),
        seconds: Some(7),
        json: Some("untouched".to_owned()),
        ..Data::default()
    };

    source_profiler_procs::run_start(&model, &mut data);

    assert_eq!(data.gpu, Some(true));
    assert_eq!(data.seconds, Some(7));
    assert_eq!(data.json.as_deref(), Some("untouched"));
    assert_eq!(data.started, Some(true));
}

#[test]
fn run_stop_ignores_the_calldata() {
    let model = Model::with_started(true);
    let data = Data {
        gpu: Some(true),
        seconds: Some(9),
        started: Some(false),
        json: Some("untouched".to_owned()),
    };

    source_profiler_procs::run_stop(&model);

    assert_eq!(model.calls(), [Call::RunStop]);
    assert_eq!(data.gpu, Some(true));
    assert_eq!(data.seconds, Some(9));
    assert_eq!(data.started, Some(false));
    assert_eq!(data.json.as_deref(), Some("untouched"));
}

#[test]
fn run_status_copies_then_releases() {
    let model = Model {
        status: r#"{"running":true}"#.to_owned(),
        ..Model::default()
    };
    let mut data = Data::default();

    source_profiler_procs::run_status(&model, &mut data);

    assert_eq!(data.json.as_deref(), Some(r#"{"running":true}"#));
    assert_eq!(
        model.calls(),
        [
            Call::StatusJson,
            Call::SetString(r#"{"running":true}"#.to_owned()),
            Call::Free,
        ]
    );
}

#[test]
fn run_results_copies_then_releases() {
    let model = Model {
        results: r#"{"sources":[]}"#.to_owned(),
        ..Model::default()
    };
    let mut data = Data::default();

    source_profiler_procs::run_results(&model, &mut data);

    assert_eq!(data.json.as_deref(), Some(r#"{"sources":[]}"#));
    assert_eq!(
        model.calls(),
        [
            Call::ResultsJson,
            Call::SetString(r#"{"sources":[]}"#.to_owned()),
            Call::Free,
        ]
    );
}

#[test]
fn json_handlers_copy_the_body_whole() {
    let body = r#"{"a":"b\"c","n":-1,"empty":""}"#;
    let model = Model {
        status: body.to_owned(),
        results: body.to_owned(),
        ..Model::default()
    };

    let mut status = Data::default();
    source_profiler_procs::run_status(&model, &mut status);
    let mut results = Data::default();
    source_profiler_procs::run_results(&model, &mut results);

    assert_eq!(status.json.as_deref(), Some(body));
    assert_eq!(results.json.as_deref(), Some(body));
}

#[test]
fn json_handlers_copy_an_empty_body() {
    let model = Model::default();
    let mut data = Data::default();

    source_profiler_procs::run_status(&model, &mut data);

    assert_eq!(data.json.as_deref(), Some(""));
    assert_eq!(
        model.calls(),
        [Call::StatusJson, Call::SetString(String::new()), Call::Free]
    );
}
