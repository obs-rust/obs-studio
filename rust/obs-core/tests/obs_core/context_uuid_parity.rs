//! Tier 3: the context UUID pair against the original C (#6394), on the real
//! `struct obs_context_data`, uthash table and adapters of
//! `oracle/context_uuid.c`.
//!
//! The same sequence of inserts (each with a chosen UUID, so some are taken
//! and get replaced) and removals (of listed contexts, NULL contexts,
//! contexts without a UUID and with no table), under either of two mutexes,
//! runs once through the original C and once through the Rust shims; the
//! traces (every lock and unlock, uuid free, uuid generated and warning,
//! then the table, the stored mutexes and the lookups after each step) must
//! match.
//!
//! Each sequence runs a second time with the table of the core's sources, which
//! is a registry for the Rust (#7702). The traces must match without the frees
//! of the hash table's own blocks and the calls to the deduplication, which
//! gets the registry and not a head.

use core::ffi::c_void;

use obs_core::ffi::context_uuid::{
    obs_context_data, obs_context_data_insert_uuid, obs_context_data_remove_uuid, pthread_mutex_t,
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
const REMOVE_NULL_TABLE: u8 = 3;
const REMOVE_NO_UUID: u8 = 4;
const POOL: u8 = 6;
/// The insert argument that keeps the context's own uuid.
const KEEP: u8 = 3;

type UuidFn = unsafe extern "C" fn(*mut obs_context_data, *mut pthread_mutex_t, *mut c_void);

unsafe extern "C" {
    fn oracle_context_uuid_run(
        insert: Option<UuidFn>,
        remove: Option<UuidFn>,
        ops: *const Op,
        count: usize,
        sources: bool,
        out: *mut u8,
        cap: usize,
    ) -> usize;
}

fn insert(context: u8, mutex: u8, uuid: u8) -> Op {
    Op {
        kind: INSERT,
        context,
        arg: (uuid << 1) | mutex,
    }
}

fn op(kind: u8, context: u8, mutex: u8) -> Op {
    Op {
        kind,
        context,
        arg: mutex,
    }
}

fn run(ops: &[Op], rust: bool, sources: bool) -> String {
    source_registry_ops::install();
    let mut out = vec![0u8; 16384];
    let (ins, rem): (Option<UuidFn>, Option<UuidFn>) = if rust {
        (
            Some(obs_context_data_insert_uuid),
            Some(obs_context_data_remove_uuid),
        )
    } else {
        (None, None)
    };
    // SAFETY: `ops` and `out` are valid for their lengths; the fixture owns
    // every context, table and mutex the functions are given.
    let len = unsafe {
        oracle_context_uuid_run(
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
        insert(1, 0, 1),
        insert(2, 1, 2),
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
fn a_taken_uuid_is_warned_and_replaced_like_the_c() {
    // Contexts 0 and 3 start with the same uuid; 4 takes 1's.
    let trace = assert_parity(&[
        insert(0, 0, KEEP),
        insert(3, 0, KEEP),
        insert(1, 0, 1),
        insert(4, 0, 1),
        insert(5, 0, 1),
        op(REMOVE, 3, 0),
        op(REMOVE, 0, 0),
        insert(0, 0, KEEP),
    ]);
    assert_eq!(
        trace
            .matches("W2Attempted to insert context with duplicate UUID")
            .count(),
        3,
        "{trace}"
    );
    assert_eq!(trace.matches('g').count(), 3, "{trace}");
    assert!(!trace.contains('X'), "outside the lock: {trace}");
}

#[test]
fn removals_that_do_nothing_match_the_c() {
    let trace = assert_parity(&[
        insert(0, 0, 0),
        op(REMOVE_NULL_CONTEXT, 0, 0),
        op(REMOVE_NULL_TABLE, 0, 0),
        op(REMOVE_NO_UUID, 1, 0),
        op(REMOVE_NO_UUID, 0, 0),
        insert(1, 1, KEEP),
        op(REMOVE, 0, 0),
        op(REMOVE, 1, 1),
    ]);
    assert!(trace.contains(">2A|"), "{trace}");
    assert!(trace.contains(">4B|"), "{trace}");
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    let one = prop_oneof![
        6 => (0..POOL, 0u8..2, 0u8..4).prop_map(|(c, m, u)| insert(c, m, u)),
        4 => (0..POOL, 0u8..2).prop_map(|(c, m)| op(REMOVE, c, m)),
        1 => (0..POOL, 0u8..2).prop_map(|(c, m)| op(REMOVE_NULL_CONTEXT, c, m)),
        1 => (0..POOL, 0u8..2).prop_map(|(c, m)| op(REMOVE_NULL_TABLE, c, m)),
        1 => (0..POOL, 0u8..2).prop_map(|(c, m)| op(REMOVE_NO_UUID, c, m)),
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
