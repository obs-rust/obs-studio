//! Tier 3: the context name pair against the original C (#6398), on the real
//! `struct obs_context_data`, uthash table and adapters of
//! `oracle/context_table_names.c`.
//!
//! The same sequence of inserts (each with a chosen name, so some are taken
//! and get renamed) and removals (of listed contexts, NULL contexts and
//! contexts never added, with or without a table and a mutex), under either
//! of two mutexes, runs once through the original C and once through the
//! Rust shims; the traces (every lock and unlock, deduplication, name free
//! and warning, then the table, the stored mutexes and names and the lookups
//! after each step) must match.
//!
//! Each sequence runs a second time with the table of the core's sources, which
//! is a registry for the Rust (#7702). The traces must match without the frees
//! of the hash table's own blocks and the calls to the deduplication, which
//! gets the registry and not a head.

use core::ffi::c_void;

use obs_core::ffi::context_table_names::{
    obs_context_data, obs_context_data_insert_name, obs_context_data_remove_name, pthread_mutex_t,
};
use proptest::prelude::*;

use super::source_registry_ops;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Op {
    kind: u8,
    context: u8,
    arg: u8,
}

const INSERT: u8 = 0;
const REMOVE: u8 = 1;
const REMOVE_NULL_CONTEXT: u8 = 2;
const REMOVE_NEVER_ADDED: u8 = 3;
const POOL: u8 = 6;
/// The insert argument that keeps the context's own name.
const KEEP: u8 = 3;
/// `REMOVE_NEVER_ADDED` argument bits.
const NULL_TABLE: u8 = 2;
const NULL_MUTEX: u8 = 4;

type NameFn = unsafe extern "C" fn(*mut obs_context_data, *mut pthread_mutex_t, *mut c_void);

unsafe extern "C" {
    fn oracle_context_table_names_run(
        insert: Option<NameFn>,
        remove: Option<NameFn>,
        ops: *const Op,
        count: usize,
        sources: bool,
        out: *mut u8,
        cap: usize,
    ) -> usize;
}

/// Names: 0 "A", 1 "A 2", 2 "B", [`KEEP`] the context's own.
fn insert(context: u8, mutex: u8, name: u8) -> Op {
    Op {
        kind: INSERT,
        context,
        arg: (name << 1) | mutex,
    }
}

fn op(kind: u8, context: u8, arg: u8) -> Op {
    Op { kind, context, arg }
}

fn run(ops: &[Op], rust: bool, sources: bool) -> String {
    source_registry_ops::install();
    let mut out = vec![0u8; 32768];
    let (ins, rem): (Option<NameFn>, Option<NameFn>) = if rust {
        (
            Some(obs_context_data_insert_name),
            Some(obs_context_data_remove_name),
        )
    } else {
        (None, None)
    };
    // SAFETY: `ops` and `out` are valid for their lengths; the fixture owns
    // every context, table and mutex the functions are given.
    let len = unsafe {
        oracle_context_table_names_run(
            ins,
            rem,
            ops.as_ptr(),
            ops.len(),
            sources,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    assert_ne!(len, usize::MAX, "fixture out of memory");
    out.truncate(len);
    String::from_utf8(out).expect("ascii trace")
}

fn assert_parity(ops: &[Op]) -> String {
    let c = run(ops, false, false);
    let rust = run(ops, true, false);
    assert_eq!(rust, c, "ops {ops:?}");
    // The same on the core's own table of sources, which is a registry.
    let registry = run(ops, true, true);
    assert_eq!(registry, run(ops, false, true), "sources, ops {ops:?}");
    // The fixture ends a trace with '!' for a mutex left held.
    assert!(!c.ends_with('!'), "a mutex left held: {c}");
    c
}

#[test]
fn insert_and_remove_match_the_c() {
    let trace = assert_parity(&[
        insert(0, 0, 0),
        insert(1, 0, 2),
        insert(2, 1, 1),
        op(REMOVE, 1, 0),
        op(REMOVE, 0, 0),
        insert(1, 1, KEEP),
        op(REMOVE, 2, 1),
        op(REMOVE, 1, 1),
    ]);
    assert!(trace.contains("L0"), "{trace}");
    assert!(trace.contains("L1"), "{trace}");
    assert!(!trace.contains('W'), "no duplicate here: {trace}");
}

#[test]
fn a_taken_name_is_warned_and_renamed_like_the_c() {
    // "A" three times, then "A 2" taken by the first rename.
    let trace = assert_parity(&[
        insert(0, 0, 0),
        insert(1, 0, 0),
        insert(2, 0, 0),
        insert(3, 0, 1),
        op(REMOVE, 1, 0),
        insert(4, 0, 0),
        op(REMOVE, 0, 0),
        insert(5, 0, 0),
    ]);
    assert_eq!(
        trace
            .matches("W2Attempted to insert context with duplicate name \"A\"!")
            .count(),
        3,
        "{trace}"
    );
    assert!(
        trace.contains("Name has been changed to \"A 2 2\""),
        "{trace}"
    );
    assert!(!trace.contains('X'), "outside the lock: {trace}");
}

#[test]
fn removals_that_do_nothing_match_the_c() {
    let trace = assert_parity(&[
        insert(0, 0, 0),
        op(REMOVE_NULL_CONTEXT, 0, 0),
        op(REMOVE_NEVER_ADDED, 1, 0),
        op(REMOVE_NEVER_ADDED, 2, NULL_TABLE),
        op(REMOVE_NEVER_ADDED, 3, NULL_MUTEX),
        op(REMOVE_NEVER_ADDED, 4, NULL_TABLE | NULL_MUTEX | 1),
        op(REMOVE, 0, 0),
    ]);
    assert!(trace.contains(">2a|"), "{trace}");
    assert!(trace.contains(">3b|"), "{trace}");
    assert!(trace.contains(">3e|"), "{trace}");
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    let one = prop_oneof![
        6 => (0..POOL, 0u8..2, 0u8..4).prop_map(|(c, m, n)| insert(c, m, n)),
        4 => (0..POOL, 0u8..2).prop_map(|(c, m)| op(REMOVE, c, m)),
        1 => (0..POOL, 0u8..2).prop_map(|(c, m)| op(REMOVE_NULL_CONTEXT, c, m)),
        1 => (0..POOL, 0u8..8).prop_map(|(c, a)| op(REMOVE_NEVER_ADDED, c, a)),
    ];
    prop::collection::vec(one, 0..32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_sequences_match_the_c(ops in ops()) {
        assert_parity(&ops);
    }
}
