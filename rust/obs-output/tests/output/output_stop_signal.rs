//! Tier 1 (#6825): `stop_params_init()`, `signal_stop_params()` and
//! `signal_stop()` on a recording model of their steps and of the calldata.
//! The last error is copied first and the copy freed once, right after it is
//! set; `last_error` (the copy's text, NULL included), `code` (`stop_code`)
//! and `output` are set in that order on a fresh calldata; "stop" is sent
//! once and the calldata freed after it. A proptest runs any error and code
//! over a model of the C.
use obs_output::output_stop_signal::{
    StopSignalFields, signal_stop, signal_stop_params, stop_params_init,
};
use proptest::prelude::*;

/// A value set on the calldata.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Val {
    /// `calldata_set_string()`, the text copied in (NULL is `None`).
    Str(Option<String>),
    Int(i64),
    /// `calldata_set_ptr(..., output)`: the output itself.
    Output,
}

/// One step, with the calldata it acted on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Op {
    Dup,
    Init(u32),
    SetLastError(u32, u32),
    FreeLastError(u32),
    StopCode,
    SetCode(u32, i64),
    SetOutput(u32),
    Send(u32),
    Free(u32),
}

/// The calldata: an id, whether it was initialized, its values in set order,
/// whether it was freed.
#[derive(Debug, Default)]
struct Params {
    id: u32,
    inited: bool,
    freed: bool,
    values: Vec<(&'static str, Val)>,
}

/// The copy `dup_last_error()` returned: its id and text. Not `Clone`, so
/// the core can free it only once.
#[derive(Debug)]
struct Copy {
    id: u32,
    text: Option<String>,
}

#[derive(Debug, Default)]
struct Model {
    last_error: Option<String>,
    stop_code: i32,
    next_copy: u32,
    live_copies: Vec<u32>,
    ops: Vec<Op>,
    /// What each "stop" handler received.
    received: Vec<Vec<(&'static str, Val)>>,
}

impl StopSignalFields for Model {
    type Params = Params;
    type LastError = Copy;
    fn dup_last_error(&mut self) -> Copy {
        self.ops.push(Op::Dup);
        self.next_copy += 1;
        self.live_copies.push(self.next_copy);
        Copy {
            id: self.next_copy,
            text: self.last_error.clone(),
        }
    }
    fn init(&mut self, params: &mut Params) {
        self.ops.push(Op::Init(params.id));
        params.inited = true;
        params.freed = false;
        params.values.clear();
    }
    fn set_last_error(&mut self, params: &mut Params, last_error: &Copy) {
        assert!(params.inited, "set before init");
        assert!(
            self.live_copies.contains(&last_error.id),
            "copy {} used after its free",
            last_error.id
        );
        self.ops.push(Op::SetLastError(params.id, last_error.id));
        params
            .values
            .push(("last_error", Val::Str(last_error.text.clone())));
    }
    fn free_last_error(&mut self, last_error: Copy) {
        self.ops.push(Op::FreeLastError(last_error.id));
        let before = self.live_copies.len();
        self.live_copies.retain(|&id| id != last_error.id);
        assert_eq!(self.live_copies.len() + 1, before, "copy freed twice");
    }
    fn stop_code(&mut self) -> i32 {
        self.ops.push(Op::StopCode);
        self.stop_code
    }
    fn set_code(&mut self, params: &mut Params, code: i64) {
        assert!(params.inited, "set before init");
        self.ops.push(Op::SetCode(params.id, code));
        params.values.push(("code", Val::Int(code)));
    }
    fn set_output(&mut self, params: &mut Params) {
        assert!(params.inited, "set before init");
        self.ops.push(Op::SetOutput(params.id));
        params.values.push(("output", Val::Output));
    }
    fn send(&mut self, params: &mut Params) {
        assert!(!params.freed, "sent after free");
        self.ops.push(Op::Send(params.id));
        self.received.push(params.values.clone());
    }
    fn free(&mut self, params: &mut Params) {
        assert!(!params.freed, "freed twice");
        self.ops.push(Op::Free(params.id));
        params.freed = true;
    }
}

fn model(last_error: Option<&str>, stop_code: i32) -> Model {
    Model {
        last_error: last_error.map(str::to_owned),
        stop_code,
        ..Model::default()
    }
}

fn params(id: u32) -> Params {
    Params {
        id,
        ..Params::default()
    }
}

/// The C's `stop_params_init()` steps for calldata `id`, copy `copy`.
fn init_steps(id: u32, copy: u32, code: i32) -> Vec<Op> {
    vec![
        Op::Dup,
        Op::Init(id),
        Op::SetLastError(id, copy),
        Op::FreeLastError(copy),
        Op::StopCode,
        Op::SetCode(id, i64::from(code)),
        Op::SetOutput(id),
    ]
}

/// What a "stop" handler receives, in the calldata's order.
fn values(last_error: Option<&str>, code: i32) -> Vec<(&'static str, Val)> {
    vec![
        ("last_error", Val::Str(last_error.map(str::to_owned))),
        ("code", Val::Int(i64::from(code))),
        ("output", Val::Output),
    ]
}

const LONG: &str = "the stream connection was closed by the server after the \
    handshake: the key may be wrong, or another encoder already streams to it; \
    check the service settings and try again (this text is longer than any \
    fixed calldata, so the copy has to grow it)";

const ERRORS: [Option<&str>; 4] = [None, Some(""), Some("Unable to connect"), Some(LONG)];
const CODES: [i32; 7] = [0, -1, -2, -3, 1, i32::MIN, i32::MAX];

#[test]
fn init_copies_then_sets_in_the_c_order() {
    for error in ERRORS {
        for code in CODES {
            let mut m = model(error, code);
            let mut p = params(7);
            stop_params_init(&mut m, &mut p);
            assert_eq!(m.ops, init_steps(7, 1, code), "{error:?} {code}");
            assert_eq!(p.values, values(error, code), "{error:?} {code}");
            assert!(p.inited && !p.freed);
            assert!(m.live_copies.is_empty(), "copy leaked");
            assert!(m.received.is_empty(), "init sends nothing");
        }
    }
}

#[test]
fn the_error_is_the_copy_not_the_output_s() {
    let mut m = model(Some("first"), 0);
    let mut p = params(1);
    stop_params_init(&mut m, &mut p);
    // The output's error changes (or is freed) after the copy: the calldata
    // keeps the copy's text.
    m.last_error = Some("second".into());
    assert_eq!(p.values[0], ("last_error", Val::Str(Some("first".into()))));
}

#[test]
fn code_is_stop_code_widened() {
    for code in [0, -5, i32::MIN, i32::MAX] {
        let mut m = model(None, code);
        let mut p = params(1);
        stop_params_init(&mut m, &mut p);
        assert_eq!(p.values[1], ("code", Val::Int(i64::from(code))));
    }
}

#[test]
fn signal_params_sends_stop_once_then_frees() {
    let mut m = model(Some("x"), 3);
    let mut p = params(4);
    stop_params_init(&mut m, &mut p);
    m.ops.clear();
    signal_stop_params(&mut m, &mut p);
    assert_eq!(m.ops, [Op::Send(4), Op::Free(4)]);
    assert_eq!(m.received, [values(Some("x"), 3)]);
    assert!(p.freed);
}

#[test]
fn signal_stop_does_both_in_order() {
    for error in ERRORS {
        for code in CODES {
            let mut m = model(error, code);
            let mut p = params(9);
            signal_stop(&mut m, &mut p);
            let mut want = init_steps(9, 1, code);
            want.extend([Op::Send(9), Op::Free(9)]);
            assert_eq!(m.ops, want, "{error:?} {code}");
            assert_eq!(m.received, [values(error, code)], "{error:?} {code}");
            assert!(p.freed && m.live_copies.is_empty());
        }
    }
}

#[test]
fn each_stop_takes_a_fresh_copy() {
    let mut m = model(Some("e"), 1);
    let mut p = params(1);
    signal_stop(&mut m, &mut p);
    signal_stop(&mut m, &mut p);
    let dups = m.ops.iter().filter(|op| **op == Op::Dup).count();
    assert_eq!(dups, 2);
    assert!(m.ops.contains(&Op::FreeLastError(1)));
    assert!(m.ops.contains(&Op::FreeLastError(2)));
    assert_eq!(m.received.len(), 2);
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        error in proptest::option::of("[^\u{0}]{0,80}"),
        code in any::<i32>(),
        whole in any::<bool>(),
    ) {
        let mut m = model(error.as_deref(), code);
        let mut p = params(2);
        if whole {
            signal_stop(&mut m, &mut p);
        } else {
            stop_params_init(&mut m, &mut p);
            signal_stop_params(&mut m, &mut p);
        }
        let mut want = init_steps(2, 1, code);
        want.extend([Op::Send(2), Op::Free(2)]);
        prop_assert_eq!(&m.ops, &want);
        prop_assert_eq!(&m.received, &vec![values(error.as_deref(), code)]);
    }
}
