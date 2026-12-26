//! Tier 3: the context rename pair against the original C (#6402), on the
//! real `struct obs_context_data`, rename cache, uthash table and adapters of
//! `oracle/context_setname.c`.
//!
//! The same sequence of renames (plain and in the table, each with a chosen
//! name: NULL, empty, a fixed name that may be taken, or the context's own
//! name) and direct table inserts and removals, over public and private
//! contexts and either of two table mutexes, runs once through the original
//! C and once through the Rust shims; the traces (every lock and unlock with
//! the table and rename-cache sizes, every `dup_name`, deduplication and
//! warning, the old and new name each rename hands out, then the table, the stored mutexes, names and rename caches and
//! the lookups after each step) must match.
//!
//! Each sequence runs a second time with the table of the core's sources, which
//! is a registry for the Rust (#7702). The traces must match without the frees
//! of the hash table's own blocks and the calls to the deduplication, which
//! gets the registry and not a head.
//!
//! One intentional difference (#7702): the warning about a taken name comes after
//! both unlocks, because it runs the log handler. [`warned_unlocked`] moves it in
//! the original's trace and changes nothing else.

use core::ffi::{c_char, c_void};

use obs_core::ffi::context_setname::{
    obs_context_data, obs_context_data_setname, obs_context_data_setname_ht, obs_context_names,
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

const SETNAME: u8 = 0;
const SETNAME_HT: u8 = 1;
const INSERT: u8 = 2;
const REMOVE: u8 = 3;
/// Contexts 4 and 5 are private; 5 starts without a name.
const POOL: u8 = 6;
/// Name choices: NULL, "", "A", "A 2", "B", the context's own name.
const NULL: u8 = 0;
const EMPTY: u8 = 1;
const A: u8 = 2;
const A2: u8 = 3;
const B: u8 = 4;
const OWN: u8 = 5;
const CHOICES: u8 = 6;

type SetnameFn = unsafe extern "C" fn(*mut obs_context_data, *const c_char, *mut obs_context_names);
type SetnameHtFn =
    unsafe extern "C" fn(*mut obs_context_data, *const c_char, *mut c_void, *mut obs_context_names);

unsafe extern "C" {
    fn oracle_context_setname_run(
        setname: Option<SetnameFn>,
        setname_ht: Option<SetnameHtFn>,
        ops: *const Op,
        count: usize,
        sources: bool,
        out: *mut u8,
        cap: usize,
    ) -> usize;
    fn oracle_context_names_layout(layout: *mut usize);
}

fn op(kind: u8, context: u8, arg: u8) -> Op {
    Op { kind, context, arg }
}

fn run(ops: &[Op], rust: bool, sources: bool) -> String {
    source_registry_ops::install();
    let mut out = vec![0u8; 65536];
    let (set, set_ht): (Option<SetnameFn>, Option<SetnameHtFn>) = if rust {
        (
            Some(obs_context_data_setname),
            Some(obs_context_data_setname_ht),
        )
    } else {
        (None, None)
    };
    // SAFETY: `ops` and `out` are valid for their lengths; the fixture owns
    // every context, table and mutex the functions are given.
    let len = unsafe {
        oracle_context_setname_run(
            set,
            set_ht,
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

/// The original's trace with each warning after the unlock of the table that
/// follows it ("XY": no lock is held).
fn warned_unlocked(original: &str) -> String {
    let mut out = String::new();
    let mut rest = original;
    while let Some(at) = rest.find('W') {
        out += &rest[..at];
        let (warning, after) = rest[at..].split_at(rest[at..].find(';').unwrap() + 1);
        let unlock = ["U0", "U1"].iter().filter_map(|u| after.find(u)).min();
        // The unlock, its mutex and the table's size.
        let (unlock, after) = after.split_at(unlock.unwrap() + 3);
        out += unlock;
        out += "XY";
        out += warning;
        rest = after;
    }
    out + rest
}

fn assert_parity(ops: &[Op]) -> String {
    let c = run(ops, false, false);
    let rust = run(ops, true, false);
    assert_eq!(rust, warned_unlocked(&c), "ops {ops:?}");
    // The same on the core's own table of sources, which is a registry.
    let registry = run(ops, true, true);
    let sources = run(ops, false, true);
    assert_eq!(registry, warned_unlocked(&sources), "sources, ops {ops:?}");
    // The fixture ends a trace with '!' for a mutex left held.
    assert!(!c.ends_with('!'), "a mutex left held: {c}");
    c
}

#[test]
fn names_layout_matches_the_c() {
    let mut c = [0usize; 4];
    // SAFETY: the probe writes four values.
    unsafe { oracle_context_names_layout(c.as_mut_ptr()) };
    assert_eq!(
        c,
        [
            size_of::<obs_context_names>(),
            align_of::<obs_context_names>(),
            core::mem::offset_of!(obs_context_names, prev_name),
            core::mem::offset_of!(obs_context_names, new_name),
        ]
    );
}

#[test]
fn plain_renames_match_the_c() {
    let trace = assert_parity(&[
        op(SETNAME, 0, B),
        op(SETNAME, 0, A),
        op(SETNAME, 1, NULL),
        op(SETNAME, 1, EMPTY),
        op(SETNAME, 2, OWN),
        // Private: a NULL name stays NULL and is not cached next time.
        op(SETNAME, 4, NULL),
        op(SETNAME, 4, A2),
        op(SETNAME, 5, OWN),
        op(SETNAME, 5, B),
        // Listed: the plain rename leaves the table as it is.
        op(INSERT, 3, 1),
        op(SETNAME, 3, B),
    ]);
    assert!(trace.contains("La"), "{trace}");
    assert!(
        trace.contains("N\"A\"\"B\""),
        "no names handed out: {trace}"
    );
    assert!(!trace.contains("L0") && !trace.contains("L1"), "{trace}");
    assert!(!trace.contains('W'), "{trace}");
    assert!(!trace.contains('Y'), "outside the rename lock: {trace}");
}

#[test]
fn table_renames_match_the_c() {
    // "A" taken by a, then "A 2" taken by the first rename.
    let trace = assert_parity(&[
        op(INSERT, 0, 0),
        op(INSERT, 1, 0),
        op(INSERT, 2, 0),
        op(INSERT, 3, 1),
        op(SETNAME_HT, 2, A),
        op(SETNAME_HT, 3, A),
        op(SETNAME_HT, 0, OWN),
        op(SETNAME_HT, 0, NULL),
        op(SETNAME_HT, 0, EMPTY),
        op(SETNAME_HT, 1, B),
        op(REMOVE, 1, 0),
        op(SETNAME_HT, 4, A),
        op(INSERT, 4, 1),
        op(SETNAME_HT, 4, A),
        op(SETNAME_HT, 4, NULL),
    ]);
    assert!(
        trace.contains(
            "W2Attempted to rename context to duplicate name \"A\"! \
             New name has been changed to \"A 2\";"
        ),
        "{trace}"
    );
    assert!(trace.contains("L1"), "{trace}");
    assert!(!trace.contains('X'), "outside the table lock: {trace}");
    assert!(!trace.contains('Y'), "outside the rename lock: {trace}");
}

#[test]
fn renames_that_break_the_contract_are_skipped_alike() {
    let trace = assert_parity(&[
        op(SETNAME_HT, 0, A),
        op(INSERT, 5, 0),
        op(INSERT, 4, 0),
        op(SETNAME_HT, 4, NULL),
        op(INSERT, 4, 0),
        op(REMOVE, 0, 0),
    ]);
    assert!(trace.contains(">1a2-"), "{trace}");
    assert!(trace.contains(">2f-"), "{trace}");
    assert!(trace.contains(">1e0-"), "{trace}");
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    let one = prop_oneof![
        3 => (0..POOL, 0..CHOICES).prop_map(|(c, n)| op(SETNAME, c, n)),
        5 => (0..POOL, 0..CHOICES).prop_map(|(c, n)| op(SETNAME_HT, c, n)),
        4 => (0..POOL, 0u8..2).prop_map(|(c, m)| op(INSERT, c, m)),
        2 => (0..POOL).prop_map(|c| op(REMOVE, c, 0)),
    ];
    prop::collection::vec(one, 0..32)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn random_sequences_match_the_c(ops in ops()) {
        assert_parity(&ops);
    }
}
