//! Tier 3: the original C pair remover and context release
//! (rust/obs-c-oracle/oracle/hotkey_context_release.c) against the Rust
//! ports, on the same stand-in core through the production field adapter.
//! No intentional differences.
use std::ffi::c_void;

use obs_hotkey::ffi::context_release as ffi;
use proptest::prelude::*;

const MAX: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct ScriptPair {
    pair_id: usize,
    id0: usize,
    id1: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct Script {
    present: bool,
    next_pair_id: usize,
    pair_count: usize,
    pairs: [ScriptPair; MAX],
    hotkey_count: usize,
    hotkeys: [usize; MAX],
    context_pair_count: usize,
    context_pairs: [usize; MAX],
    data: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outcome {
    trace_len: usize,
    trace: [usize; 128],
    remaining_len: usize,
    remaining: [usize; MAX],
    hotkey_num: usize,
    hotkey_array: bool,
    pair_num: usize,
    pair_array: bool,
}

impl Default for Outcome {
    fn default() -> Self {
        Self {
            trace_len: 0,
            trace: [0; 128],
            remaining_len: 0,
            remaining: [0; MAX],
            hotkey_num: 0,
            hotkey_array: false,
            pair_num: 0,
            pair_array: false,
        }
    }
}

unsafe extern "C" {
    fn oracle_hotkey_context_release_begin(script: *const Script, out: *mut Outcome)
    -> *mut c_void;
    fn oracle_hotkey_context_release_end();
    fn oracle_obs_hotkeys_context_release(context: *mut c_void);
    fn oracle_obs_hotkey_unregister_pair_call(id: usize);
}

#[derive(Clone, Copy)]
enum Call {
    Release,
    Pair(usize),
}

fn run(script: &Script, call: Call, original: bool) -> Outcome {
    let mut out = Outcome::default();
    // SAFETY: begin builds a thread-local world from a bounded script and
    // returns its live context; every call below runs on this thread before
    // end frees it.
    unsafe {
        let context = oracle_hotkey_context_release_begin(script, &mut out);
        match (call, original) {
            (Call::Release, true) => oracle_obs_hotkeys_context_release(context),
            (Call::Release, false) => ffi::context_release(context),
            (Call::Pair(id), true) => oracle_obs_hotkey_unregister_pair_call(id),
            (Call::Pair(id), false) => ffi::unregister_pair_call(id),
        }
        oracle_hotkey_context_release_end();
    }
    out
}

fn compare(script: &Script, call: Call) {
    let expected = run(script, call, true);
    assert_eq!(run(script, call, false), expected, "{script:?}");
}

fn script(
    present: bool,
    next_pair_id: usize,
    pairs: &[(usize, usize, usize)],
    hotkeys: &[usize],
    context_pairs: &[usize],
    data: bool,
) -> Script {
    let mut s = Script {
        present,
        next_pair_id,
        pair_count: pairs.len(),
        hotkey_count: hotkeys.len(),
        context_pair_count: context_pairs.len(),
        data,
        ..Script::default()
    };
    for (slot, &(pair_id, id0, id1)) in s.pairs.iter_mut().zip(pairs) {
        *slot = ScriptPair { pair_id, id0, id1 };
    }
    s.hotkeys[..hotkeys.len()].copy_from_slice(hotkeys);
    s.context_pairs[..context_pairs.len()].copy_from_slice(context_pairs);
    s
}

#[test]
fn context_release_matches_c_on_the_characterized_contexts() {
    let cases = [
        script(true, 1, &[(0, 11, 12)], &[10, 13], &[0], true),
        script(true, 1, &[], &[10, 13], &[0], true),
        script(true, 0, &[(0, 1, 2)], &[], &[0], false),
        script(true, 3, &[(0, 1, 2), (2, 5, 6)], &[], &[2, 1, 0, 9], false),
        script(true, 0, &[], &[], &[], false),
        script(false, 1, &[(0, 11, 12)], &[10, 13], &[0], true),
    ];
    for case in &cases {
        compare(case, Call::Release);
        for id in 0..4 {
            compare(case, Call::Pair(id));
        }
    }
}

#[test]
fn context_release_reports_what_c_does() {
    let out = run(
        &script(true, 1, &[(0, 11, 12)], &[10, 13], &[0], true),
        Call::Release,
        false,
    );
    // lock, both hotkeys, the pair's halves while it is still registered,
    // the data release, unlock.
    assert_eq!(
        &out.trace[..out.trace_len],
        &[1, 1, 3, 10, 1, 3, 13, 1, 3, 11, 1, 3, 12, 1, 4, 1, 2]
    );
    assert_eq!(out.remaining_len, 0);
    assert_eq!((out.hotkey_num, out.hotkey_array), (0, false));
    assert_eq!((out.pair_num, out.pair_array), (0, false));
}

fn arb_script() -> impl Strategy<Value = Script> {
    (
        any::<bool>(),
        0usize..10,
        prop::collection::vec((0usize..10, 0usize..20, 0usize..20), 0..MAX),
        prop::collection::vec(0usize..20, 0..MAX),
        prop::collection::vec(0usize..12, 0..MAX),
        any::<bool>(),
    )
        .prop_map(|(present, next, pairs, hotkeys, context_pairs, data)| {
            script(present, next, &pairs, &hotkeys, &context_pairs, data)
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn context_release_matches_c(script in arb_script()) {
        compare(&script, Call::Release);
    }

    #[test]
    fn pair_call_matches_c(script in arb_script(), id in 0usize..12) {
        compare(&script, Call::Pair(id));
    }
}
