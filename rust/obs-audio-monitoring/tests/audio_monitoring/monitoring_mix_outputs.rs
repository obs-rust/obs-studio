//! Tier 1 and Tier 3 tests for the monitoring mix's output registry
//! (`libobs/audio-monitoring/monitoring-mix-outputs`, #7364).
//!
//! The C characterization is `test/cmocka/test_monitoring_mix_outputs_steps.c`;
//! its behavioral cases are ported 1:1, then every operation is compared with
//! the original C compiled as `oracle_monitoring_mix_outputs_*`. Its
//! `steps_create_allocation_failure` stays C-only: Rust allocation aborts
//! instead of returning a null handle.

use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::cell::RefCell;

use obs_audio_monitoring::ffi::monitoring_mix::{
    MonitoringMixOutputFn, MonitoringMixOutputsHandle, obs_monitoring_mix_outputs_connect,
    obs_monitoring_mix_outputs_create, obs_monitoring_mix_outputs_destroy,
    obs_monitoring_mix_outputs_disconnect, obs_monitoring_mix_outputs_dispatch,
};
use obs_c_oracle::monitoring_mix_outputs::{
    oracle_monitoring_mix_outputs_connect, oracle_monitoring_mix_outputs_create,
    oracle_monitoring_mix_outputs_destroy, oracle_monitoring_mix_outputs_disconnect,
    oracle_monitoring_mix_outputs_dispatch,
};
use proptest::prelude::*;

/// One callback invocation: which callback, its param, the audio pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Call {
    callback: u8,
    param: usize,
    audio: usize,
}

thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
}

fn record(callback: u8, param: *mut c_void, audio: *mut c_void) {
    CALLS.with(|calls| {
        calls.borrow_mut().push(Call {
            callback,
            param: param as usize,
            audio: audio as usize,
        });
    });
}

unsafe extern "C" fn output_a(param: *mut c_void, audio: *mut c_void) {
    record(1, param, audio);
}

unsafe extern "C" fn output_b(param: *mut c_void, audio: *mut c_void) {
    record(2, param, audio);
}

const CALLBACKS: [MonitoringMixOutputFn; 2] = [output_a, output_b];

/// Stand-in params: addresses into one static array, as the C test's
/// `params[]`.
static PARAMS: [u8; 300] = [0; 300];

fn param(i: usize) -> *mut c_void {
    ptr::from_ref(&PARAMS[i]).cast_mut().cast()
}

/// Any non-null pointer stands in for `struct audio_data *`; the registry
/// passes it through untouched.
fn audio() -> *mut c_void {
    static AUDIO: u64 = 0;
    ptr::from_ref(&AUDIO).cast_mut().cast()
}

fn take_calls() -> Vec<Call> {
    CALLS.with(|calls| core::mem::take(&mut *calls.borrow_mut()))
}

fn call(callback: u8, i: usize) -> Call {
    Call {
        callback,
        param: param(i) as usize,
        audio: audio() as usize,
    }
}

struct Outputs(*mut MonitoringMixOutputsHandle);

impl Outputs {
    fn new() -> Self {
        let handle = obs_monitoring_mix_outputs_create();
        assert!(!handle.is_null());
        Self(handle)
    }

    fn connect(&self, callback: MonitoringMixOutputFn, param: *mut c_void) -> bool {
        unsafe { obs_monitoring_mix_outputs_connect(self.0, Some(callback), param) }
    }

    fn disconnect(&self, callback: MonitoringMixOutputFn, param: *mut c_void) {
        unsafe { obs_monitoring_mix_outputs_disconnect(self.0, Some(callback), param) };
    }

    fn dispatch(&self) -> Vec<Call> {
        take_calls();
        unsafe { obs_monitoring_mix_outputs_dispatch(self.0, audio()) };
        take_calls()
    }
}

impl Drop for Outputs {
    fn drop(&mut self) {
        unsafe { obs_monitoring_mix_outputs_destroy(self.0) };
    }
}

struct Oracle(*mut c_void);

impl Oracle {
    fn new() -> Self {
        let handle = unsafe { oracle_monitoring_mix_outputs_create() };
        assert!(!handle.is_null());
        Self(handle)
    }

    fn connect(&self, callback: MonitoringMixOutputFn, param: *mut c_void) -> bool {
        unsafe { oracle_monitoring_mix_outputs_connect(self.0, Some(callback), param) }
    }

    fn disconnect(&self, callback: MonitoringMixOutputFn, param: *mut c_void) {
        unsafe { oracle_monitoring_mix_outputs_disconnect(self.0, Some(callback), param) };
    }

    fn dispatch(&self) -> Vec<Call> {
        take_calls();
        unsafe { oracle_monitoring_mix_outputs_dispatch(self.0, audio()) };
        take_calls()
    }
}

impl Drop for Oracle {
    fn drop(&mut self) {
        unsafe { oracle_monitoring_mix_outputs_destroy(self.0) };
    }
}

#[test]
fn steps_create_destroy_empty() {
    let outputs = Outputs::new();
    assert!(outputs.dispatch().is_empty());
    drop(outputs);
    unsafe { obs_monitoring_mix_outputs_destroy(ptr::null_mut()) };
}

#[test]
fn steps_null_arguments() {
    let outputs = Outputs::new();
    unsafe {
        assert!(!obs_monitoring_mix_outputs_connect(
            ptr::null_mut(),
            Some(output_a),
            param(0)
        ));
        assert!(!obs_monitoring_mix_outputs_connect(
            outputs.0,
            None,
            param(0)
        ));
        obs_monitoring_mix_outputs_disconnect(ptr::null_mut(), Some(output_a), param(0));
        obs_monitoring_mix_outputs_disconnect(outputs.0, None, param(0));
        take_calls();
        obs_monitoring_mix_outputs_dispatch(ptr::null_mut(), audio());
        assert!(take_calls().is_empty());
    }

    assert!(outputs.connect(output_a, ptr::null_mut()));
    unsafe { obs_monitoring_mix_outputs_dispatch(outputs.0, ptr::null_mut()) };
    assert!(take_calls().is_empty());
    assert_eq!(
        outputs.dispatch(),
        [Call {
            callback: 1,
            param: 0,
            audio: audio() as usize,
        }]
    );
}

#[test]
fn steps_connect_dispatches_same_audio() {
    let outputs = Outputs::new();
    assert!(outputs.connect(output_a, param(0)));
    assert!(outputs.connect(output_b, param(1)));
    assert_eq!(outputs.dispatch(), [call(1, 0), call(2, 1)]);
}

#[test]
fn steps_duplicate_connect_keeps_one() {
    let outputs = Outputs::new();
    assert!(outputs.connect(output_a, param(0)));
    assert!(outputs.connect(output_a, param(0)));
    assert!(outputs.connect(output_a, param(1)));
    assert!(outputs.connect(output_b, param(0)));
    assert!(outputs.connect(output_a, param(1)));
    assert_eq!(outputs.dispatch(), [call(1, 0), call(1, 1), call(2, 0)]);
}

#[test]
fn steps_disconnect_removes_only_match() {
    let outputs = Outputs::new();
    outputs.connect(output_a, param(0));
    outputs.connect(output_a, param(1));
    outputs.connect(output_b, param(1));

    // Unknown pairs are no-ops.
    outputs.disconnect(output_b, param(0));
    outputs.disconnect(output_a, param(2));
    assert_eq!(outputs.dispatch().len(), 3);

    // The middle one goes; the others keep their order.
    outputs.disconnect(output_a, param(1));
    assert_eq!(outputs.dispatch(), [call(1, 0), call(2, 1)]);

    // A second disconnect of the same pair is a no-op.
    outputs.disconnect(output_a, param(1));
    assert_eq!(outputs.dispatch().len(), 2);

    // Reconnecting appends at the end.
    outputs.connect(output_a, param(1));
    assert_eq!(outputs.dispatch(), [call(1, 0), call(2, 1), call(1, 1)]);

    outputs.disconnect(output_a, param(0));
    outputs.disconnect(output_b, param(1));
    outputs.disconnect(output_a, param(1));
    assert!(outputs.dispatch().is_empty());
}

#[test]
fn steps_snapshot_caps_at_256() {
    let outputs = Outputs::new();
    for i in 0..300 {
        assert!(outputs.connect(output_a, param(i)));
    }
    let calls = outputs.dispatch();
    assert_eq!(calls.len(), 256);
    assert_eq!(calls[0], call(1, 0));
    assert_eq!(calls[255], call(1, 255));

    // Entries past the cap are still registered and move up.
    outputs.disconnect(output_a, param(0));
    let calls = outputs.dispatch();
    assert_eq!(calls.len(), 256);
    assert_eq!(calls[0], call(1, 1));
    assert_eq!(calls[255], call(1, 256));

    // A duplicate of an entry past the cap is still found.
    assert!(outputs.connect(output_a, param(299)));
    for i in 1..45 {
        outputs.disconnect(output_a, param(i));
    }
    let calls = outputs.dispatch();
    assert_eq!(calls.len(), 255);
    assert_eq!(calls[0], call(1, 45));
    assert_eq!(calls[254], call(1, 299));
}

static RACE_CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn output_count(_param: *mut c_void, _audio: *mut c_void) {
    RACE_CALLS.fetch_add(1, Ordering::Relaxed);
}

/// Dispatch from one thread while another connects and disconnects: every
/// dispatch walks one whole snapshot (never more than the registered count)
/// and the final state is the last one published.
#[test]
fn concurrent_dispatch_sees_whole_snapshots() {
    let outputs = Outputs::new();
    let stop = AtomicBool::new(false);
    // The registry is Sync; the address crosses the thread as an integer.
    let handle = outputs.0 as usize;

    std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let mut max = 0;
            while !stop.load(Ordering::Relaxed) {
                let before = RACE_CALLS.load(Ordering::Relaxed);
                unsafe {
                    obs_monitoring_mix_outputs_dispatch(
                        handle as *mut MonitoringMixOutputsHandle,
                        audio(),
                    );
                };
                max = max.max(RACE_CALLS.load(Ordering::Relaxed) - before);
            }
            max
        });

        for round in 0..2000 {
            let i = round % 8;
            outputs.connect(output_count, param(i));
            if round % 3 == 0 {
                outputs.disconnect(output_count, param((i + 4) % 8));
            }
        }
        stop.store(true, Ordering::Relaxed);
        let max = reader.join().unwrap();
        assert!(
            max <= 8,
            "one dispatch made {max} calls, more than 8 entries"
        );
    });

    for i in 0..8 {
        outputs.disconnect(output_count, param(i));
    }
    let before = RACE_CALLS.load(Ordering::Relaxed);
    unsafe { obs_monitoring_mix_outputs_dispatch(outputs.0, audio()) };
    assert_eq!(RACE_CALLS.load(Ordering::Relaxed), before);
}

#[derive(Clone, Debug)]
enum Op {
    Connect { callback: usize, param: usize },
    Disconnect { callback: usize, param: usize },
    Dispatch,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0..2usize, 0..6usize).prop_map(|(callback, param)| Op::Connect { callback, param }),
        2 => (0..2usize, 0..6usize).prop_map(|(callback, param)| Op::Disconnect { callback, param }),
        2 => Just(Op::Dispatch),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Every connect result and every dispatch's call list matches the
    /// original C over random operation sequences.
    #[test]
    fn oracle_agrees_with_the_rust_handle(ops in prop::collection::vec(op(), 1..64)) {
        let outputs = Outputs::new();
        let oracle = Oracle::new();
        for op in ops {
            match op {
                Op::Connect { callback, param: p } => {
                    prop_assert_eq!(
                        outputs.connect(CALLBACKS[callback], param(p)),
                        oracle.connect(CALLBACKS[callback], param(p))
                    );
                }
                Op::Disconnect { callback, param: p } => {
                    outputs.disconnect(CALLBACKS[callback], param(p));
                    oracle.disconnect(CALLBACKS[callback], param(p));
                }
                Op::Dispatch => {}
            }
            prop_assert_eq!(outputs.dispatch(), oracle.dispatch());
        }
    }
}

/// The snapshot cap and the dedup scan past it match the original C.
#[test]
fn oracle_agrees_past_the_snapshot_cap() {
    let outputs = Outputs::new();
    let oracle = Oracle::new();
    for i in 0..300 {
        assert_eq!(
            outputs.connect(output_b, param(i)),
            oracle.connect(output_b, param(i))
        );
    }
    assert_eq!(outputs.dispatch(), oracle.dispatch());
    for i in (0..300).step_by(7) {
        outputs.disconnect(output_b, param(i));
        oracle.disconnect(output_b, param(i));
        assert_eq!(outputs.dispatch(), oracle.dispatch());
    }
    for i in 0..300 {
        assert_eq!(
            outputs.connect(output_b, param(i)),
            oracle.connect(output_b, param(i))
        );
    }
    assert_eq!(outputs.dispatch(), oracle.dispatch());
}
