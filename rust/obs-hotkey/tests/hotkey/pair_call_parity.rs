//! Tier 2 layout and Tier 3 parity: the Rust call wrapper
//! (`obs_hotkey_pair_call_func()` in `ffi/pair.rs`) against the original
//! `libobs/obs-hotkey-pair-call.c.h` (oracle/hotkey_pair_call.c).
//!
//! Both sides run on the same real C-allocated `struct obs_hotkey_pair`,
//! built by the oracle helpers and driven through thread-local fakes for the
//! two hidden seams:
//! - `obs_hotkey_pair_call_fields()` (defined in `pair_parity.rs` and
//!   dispatched here while a case is active) copies the pair out with the
//!   oracle helper, as libobs's C accessor does;
//! - `obs_hotkey_seam_find_pair()` (routed in `save_load_parity.rs`) logs the
//!   queried id and reports the pair live or gone.
//!
//! The funcs stored in the pair log their call and follow a script: return a
//! result, and unregister the pair (gone from the lookup, memory live), free
//! it (oracle free; memory gone), or corrupt it (id changed to
//! `pair_id ^ 1`, funcs and data nulled) so reading the pair after the func
//! is caught. Every combination of half, pressed, func result, initial
//! liveness, script action and data pointer (including null) must give the
//! same forwarding and outcome on both sides.
//!
//! Rust only, as documented at the FFI: a null pair returns false without
//! touching the accessor; a half past 1 returns false after taking the
//! snapshot and before calling a func or asking liveness; a null func
//! returns false without asking liveness. A null data pointer is forwarded
//! to the func like C does.

use core::ffi::c_void;
use std::cell::{Cell, RefCell};
use std::ptr;

use obs_c_oracle::hotkey_pair_call::{
    ActiveFunc as OracleActiveFunc, LAYOUT_NAMES, oracle_hotkey_pair_call_corrupt,
    oracle_hotkey_pair_call_free, oracle_hotkey_pair_call_layout, oracle_hotkey_pair_call_new,
    oracle_hotkey_pair_call_snapshot, oracle_obs_hotkey_pair_call_func,
};
use obs_hotkey::ffi::pair::{
    ActiveFunc, obs_hotkey_pair, obs_hotkey_pair_call_fields as CallSnapshot,
    obs_hotkey_pair_call_func, obs_hotkey_t,
};
use proptest::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    C,
    Rust,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Action {
    #[default]
    None,
    Unregister,
    Free,
    Corrupt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Script {
    result: bool,
    action: Action,
}

/// One call to the wrapper with a freshly allocated C pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Run {
    pair_id: usize,
    half: usize,
    hotkey: usize,
    pressed: bool,
    result: bool,
    live: bool,
    action: Action,
    data: [usize; 2],
}

/// One half's func call as the func saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FuncCall {
    half: usize,
    data: usize,
    pair_id: usize,
    hotkey: usize,
    pressed: bool,
}

/// What the wrapper returned and the calls it made, for one side.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Outcome {
    result: bool,
    calls: Vec<FuncCall>,
    asked: Vec<usize>,
}

struct State {
    pair: *mut c_void,
    pair_id: usize,
    live: bool,
    script: Script,
    calls: Vec<FuncCall>,
    asked: Vec<usize>,
    accessor: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            pair: ptr::null_mut(),
            pair_id: 0,
            live: false,
            script: Script::default(),
            calls: Vec::new(),
            asked: Vec::new(),
            accessor: 0,
        }
    }
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn to_active(func: OracleActiveFunc) -> ActiveFunc {
    // SAFETY: both are `Option<unsafe extern "C" fn(..., bool) -> bool>` with
    // the same ABI; only the opaque hotkey pointer type differs.
    unsafe { std::mem::transmute::<OracleActiveFunc, ActiveFunc>(func) }
}

/// The snapshot accessor as this world sees it: the real C pair's fields
/// through the oracle helper, while a case is active.
pub(super) fn call_fields(pair: *mut obs_hotkey_pair) -> Option<CallSnapshot> {
    if !ACTIVE.with(Cell::get) {
        return None;
    }
    STATE.with(|state| state.borrow_mut().accessor += 1);
    if pair.is_null() {
        // The wrapper must reject a null pair before asking for its fields.
        // Return a harmless empty snapshot so a bug does not dereference it.
        return Some(CallSnapshot {
            pair_id: 0,
            func: [None, None],
            data: [ptr::null_mut(); 2],
        });
    }
    let mut pair_id = 0usize;
    let mut func0: OracleActiveFunc = None;
    let mut func1: OracleActiveFunc = None;
    let mut data0 = ptr::null_mut::<c_void>();
    let mut data1 = ptr::null_mut::<c_void>();
    // SAFETY: the active case owns a live C-allocated pair; the outputs are
    // valid for the call.
    unsafe {
        oracle_hotkey_pair_call_snapshot(
            pair.cast(),
            &mut pair_id,
            &mut func0,
            &mut func1,
            &mut data0,
            &mut data1,
        );
    }
    Some(CallSnapshot {
        pair_id,
        func: [to_active(func0), to_active(func1)],
        data: [data0, data1],
    })
}

/// The pair hash as the wrapper's liveness lookup sees it: records the id and
/// returns the pair only while it is live, registered under that id and not
/// freed.
pub(super) fn find_pair(id: usize) -> Option<*mut obs_hotkey_pair> {
    if !ACTIVE.with(Cell::get) {
        return None;
    }
    let found = STATE.with(|state| {
        let mut st = state.borrow_mut();
        st.asked.push(id);
        if st.live && id == st.pair_id && !st.pair.is_null() {
            st.pair.cast()
        } else {
            ptr::null_mut()
        }
    });
    Some(found)
}

/// One half's func: logs the call, runs the script's action and returns its
/// result.
fn fake_func(
    half: usize,
    data: *mut c_void,
    pair_id: usize,
    hotkey: *mut c_void,
    pressed: bool,
) -> bool {
    STATE.with(|state| {
        let mut st = state.borrow_mut();
        st.calls.push(FuncCall {
            half,
            data: data as usize,
            pair_id,
            hotkey: hotkey as usize,
            pressed,
        });
        let script = st.script;
        match script.action {
            Action::None => {}
            Action::Unregister => st.live = false,
            Action::Free => {
                let pair = st.pair;
                if !pair.is_null() {
                    // SAFETY: allocated by `oracle_hotkey_pair_call_new` for
                    // this case and freed only here.
                    unsafe { oracle_hotkey_pair_call_free(pair) };
                    st.pair = ptr::null_mut();
                }
                st.live = false;
            }
            Action::Corrupt => {
                let pair = st.pair;
                if !pair.is_null() {
                    // SAFETY: a live C-allocated pair of this case.
                    unsafe { oracle_hotkey_pair_call_corrupt(pair, pair_id ^ 1) };
                }
            }
        }
        script.result
    })
}

/// # Safety
///
/// The caller passes the data and hotkey pointers the wrapper received.
unsafe extern "C" fn fake_func_first(
    data: *mut c_void,
    pair_id: usize,
    hotkey: *mut c_void,
    pressed: bool,
) -> bool {
    fake_func(0, data, pair_id, hotkey, pressed)
}

/// # Safety
///
/// As [`fake_func_first`].
unsafe extern "C" fn fake_func_second(
    data: *mut c_void,
    pair_id: usize,
    hotkey: *mut c_void,
    pressed: bool,
) -> bool {
    fake_func(1, data, pair_id, hotkey, pressed)
}

/// Runs one case on one side over a fresh real C pair and cleans up.
fn run_side(side: Side, run: Run) -> (Outcome, usize) {
    // SAFETY: allocates a real pair of the oracle's struct with the fake
    // callbacks; data pointers are only forwarded and logged.
    let pair = unsafe {
        oracle_hotkey_pair_call_new(
            run.pair_id,
            Some(fake_func_first),
            Some(fake_func_second),
            run.data[0] as *mut c_void,
            run.data[1] as *mut c_void,
        )
    };
    assert!(!pair.is_null(), "oracle pair allocation failed");
    STATE.with(|state| {
        *state.borrow_mut() = State {
            pair,
            pair_id: run.pair_id,
            live: run.live,
            script: Script {
                result: run.result,
                action: run.action,
            },
            calls: Vec::new(),
            asked: Vec::new(),
            accessor: 0,
        };
    });
    ACTIVE.with(|active| active.set(true));
    let hotkey = run.hotkey as *mut obs_hotkey_t;
    let result = match side {
        Side::C => {
            // SAFETY: a live pair and the original C wrapper's inputs.
            unsafe { oracle_obs_hotkey_pair_call_func(pair, run.half, hotkey.cast(), run.pressed) }
        }
        Side::Rust => {
            // SAFETY: a live pair and the Rust shim's inputs.
            unsafe { obs_hotkey_pair_call_func(pair.cast(), run.half, hotkey, run.pressed) }
        }
    };
    ACTIVE.with(|active| active.set(false));
    let (outcome, accessor, cleanup) = STATE.with(|state| {
        let mut st = state.borrow_mut();
        let cleanup = st.pair;
        st.pair = ptr::null_mut();
        (
            Outcome {
                result,
                calls: std::mem::take(&mut st.calls),
                asked: std::mem::take(&mut st.asked),
            },
            st.accessor,
            cleanup,
        )
    });
    if !cleanup.is_null() {
        // SAFETY: allocated above and not freed by the func.
        unsafe { oracle_hotkey_pair_call_free(cleanup) };
    }
    (outcome, accessor)
}

fn expected(run: Run) -> Outcome {
    let live_after = match run.action {
        Action::None | Action::Corrupt => run.live,
        Action::Unregister | Action::Free => false,
    };
    let result = run.result && live_after;
    let calls = vec![FuncCall {
        half: run.half,
        data: run.data[run.half],
        pair_id: run.pair_id,
        hotkey: run.hotkey,
        pressed: run.pressed,
    }];
    let asked = if run.result {
        vec![run.pair_id]
    } else {
        Vec::new()
    };
    Outcome {
        result,
        calls,
        asked,
    }
}

fn check(run: Run) {
    let (c, c_accessor) = run_side(Side::C, run);
    let (rust, rust_accessor) = run_side(Side::Rust, run);
    assert_eq!(c, rust, "C and Rust differ for {run:?}");
    assert_eq!(c_accessor, 0, "C does not use the Rust snapshot accessor");
    assert_eq!(rust_accessor, 1, "Rust snapshots once before the func");
    let expected = expected(run);
    assert_eq!(rust, expected, "unexpected trace for {run:?}");
}

#[test]
fn layout_matches_c() {
    let values = [
        std::mem::size_of::<CallSnapshot>(),
        std::mem::align_of::<CallSnapshot>(),
        std::mem::offset_of!(CallSnapshot, pair_id),
        std::mem::offset_of!(CallSnapshot, func),
        std::mem::offset_of!(CallSnapshot, data),
        std::mem::size_of::<ActiveFunc>(),
        std::mem::align_of::<ActiveFunc>(),
        std::mem::size_of::<usize>(),
    ];
    assert_eq!(LAYOUT_NAMES.len(), values.len());
    for (which, (&expected, name)) in values.iter().zip(LAYOUT_NAMES).enumerate() {
        // SAFETY: pure layout getter with an in-range index.
        let c = unsafe { oracle_hotkey_pair_call_layout(which) };
        assert_eq!(c, expected, "{name}");
    }
    // SAFETY: out-of-range probes are documented to return 0.
    assert_eq!(unsafe { oracle_hotkey_pair_call_layout(values.len()) }, 0);
}

#[test]
fn all_cases_match_c() {
    let data_cases = [[0x1111, 0], [0, 0x2222]];
    for half in [0usize, 1] {
        for pressed in [false, true] {
            for result in [false, true] {
                for live in [false, true] {
                    for action in [
                        Action::None,
                        Action::Unregister,
                        Action::Free,
                        Action::Corrupt,
                    ] {
                        for data in data_cases {
                            check(Run {
                                pair_id: 0x40,
                                half,
                                hotkey: 0x1234,
                                pressed,
                                result,
                                live,
                                action,
                                data,
                            });
                        }
                    }
                }
            }
        }
    }
}

/// A null data pointer is forwarded to the func unchanged, as C does.
#[test]
fn null_data_is_forwarded() {
    for half in [0usize, 1] {
        let data = match half {
            0 => [0, 0xAA],
            _ => [0xAA, 0],
        };
        check(Run {
            pair_id: 0x80,
            half,
            hotkey: 0x99,
            pressed: false,
            result: true,
            live: true,
            action: Action::None,
            data,
        });
    }
}

/// Rust only: a null pair returns false without taking the snapshot, calling
/// a func or asking liveness (C dereferences it).
#[test]
fn null_pair_returns_false_without_snapshot() {
    STATE.with(|state| {
        *state.borrow_mut() = State {
            live: true,
            script: Script {
                result: true,
                action: Action::None,
            },
            ..State::default()
        };
    });
    ACTIVE.with(|active| active.set(true));
    let mut all_false = true;
    for half in [0usize, 1] {
        for pressed in [false, true] {
            // SAFETY: a null pair is the case under test.
            let result = unsafe {
                obs_hotkey_pair_call_func(ptr::null_mut(), half, ptr::null_mut(), pressed)
            };
            all_false &= !result;
        }
    }
    ACTIVE.with(|active| active.set(false));
    assert!(all_false);
    STATE.with(|state| {
        let st = state.borrow();
        assert_eq!(st.accessor, 0);
        assert!(st.calls.is_empty());
        assert!(st.asked.is_empty());
    });
}

/// Rust only: a half past 1 returns false after taking the snapshot and
/// before calling a func or asking liveness (C indexes `func` out of range).
#[test]
fn invalid_half_returns_false_after_snapshot() {
    for half in [2usize, usize::MAX] {
        let run = Run {
            pair_id: 0x60,
            half,
            hotkey: 0x123,
            pressed: true,
            result: true,
            live: true,
            action: Action::None,
            data: [0x11, 0x22],
        };
        let (outcome, accessor) = run_side(Side::Rust, run);
        assert!(!outcome.result, "half {half}");
        assert!(outcome.calls.is_empty(), "half {half}");
        assert!(outcome.asked.is_empty(), "half {half}");
        assert_eq!(accessor, 1, "half {half}");
    }
}

/// Rust only: a null func returns false without calling a func or asking
/// liveness (C calls the null function pointer).
#[test]
fn null_func_returns_false_without_liveness() {
    for half in [0usize, 1] {
        // SAFETY: allocates a real pair with no callbacks; data is unused.
        let pair = unsafe {
            oracle_hotkey_pair_call_new(0x70, None, None, 0x11 as *mut c_void, ptr::null_mut())
        };
        assert!(!pair.is_null());
        STATE.with(|state| {
            *state.borrow_mut() = State {
                pair,
                pair_id: 0x70,
                live: true,
                script: Script {
                    result: true,
                    action: Action::None,
                },
                ..State::default()
            };
        });
        ACTIVE.with(|active| active.set(true));
        // SAFETY: a live pair and the null-func half under test.
        let result = unsafe {
            obs_hotkey_pair_call_func(pair.cast(), half, 0x123 as *mut obs_hotkey_t, true)
        };
        ACTIVE.with(|active| active.set(false));
        let (accessor, calls, asked) = STATE.with(|state| {
            let mut st = state.borrow_mut();
            st.pair = ptr::null_mut();
            (
                st.accessor,
                std::mem::take(&mut st.calls),
                std::mem::take(&mut st.asked),
            )
        });
        // SAFETY: allocated above; the wrapper did not free it.
        unsafe { oracle_hotkey_pair_call_free(pair) };
        assert!(!result, "half {half}");
        assert_eq!(accessor, 1, "half {half}");
        assert!(calls.is_empty(), "half {half}");
        assert!(asked.is_empty(), "half {half}");
    }
}

fn action_strategy() -> impl Strategy<Value = Action> {
    prop_oneof![
        Just(Action::None),
        Just(Action::Unregister),
        Just(Action::Free),
        Just(Action::Corrupt),
    ]
}

proptest! {
    #[test]
    fn arbitrary_inputs_match_c(
        pair_id: usize,
        half in 0usize..2,
        hotkey: usize,
        pressed: bool,
        result: bool,
        live: bool,
        action in action_strategy(),
        data0: usize,
        data1: usize,
    ) {
        check(Run {
            pair_id,
            half,
            hotkey,
            pressed,
            result,
            live,
            action,
            data: [data0, data1],
        });
    }
}
