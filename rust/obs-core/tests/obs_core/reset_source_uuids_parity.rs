//! Tier 3: the original extracted `obs_reset_source_uuids()` versus the shim
//! on one recording fixture core (oracle/reset_source_uuids.c), through the
//! real-named adapters. The fixture lists real `struct obs_source` entries
//! in the core's real uthash uuid table in the case's order, and records
//! every lock and unlock, every uuid freed (with its source), every uuid
//! generated (numbered the same on both sides), every other free (the
//! tables' own), each with a mark when the sources mutex is not held; then
//! the final table in next-link order with each entry's new uuid, its
//! count and tail, and the lookups by each new uuid (the same source) and
//! old uuid (none). Cases: the C test's five sources, every table size up to
//! the pool, reordered tables, one and two resets, and proptest tables.
//!
//! The shim finds the sources in the registry (#7702), and its final table is
//! the registry; the probe leaves out the frees of the hash tables' own blocks.
//! Excluded: an uninitialized core and another thread's table change,
//! outside the original's contract. One intentional difference (#8020): the shim
//! keeps an old uuid until its source is freed, where the original frees it. The
//! two are recorded as the same step, and the oracle checks the kept strings.
//! Mutants show the probe catches each broken step.
use super::source_registry_ops;
use core::ffi::{CStr, c_char, c_void};
use obs_core::context_registry::Place;
use obs_core::ffi::reset_source_uuids::obs_reset_source_uuids;
use proptest::prelude::*;

const POOL: usize = 8;

type Reset = unsafe extern "C" fn();

#[repr(C)]
struct Case {
    order: *const u8,
    count: usize,
    resets: u8,
}

unsafe extern "C" {
    fn oracle_reset_source_uuids_probe(candidate: Reset, case: *const Case) -> u32;
    fn oracle_reset_source_uuids_original(
        case: *const Case,
        trace: *mut c_char,
        size: usize,
    ) -> bool;
    fn oracle_reset_source_uuids_adapters() -> bool;
}

fn case(order: &[u8], resets: u8) -> Case {
    Case {
        order: order.as_ptr(),
        count: order.len(),
        resets,
    }
}

fn probe_with(candidate: Reset, order: &[u8], resets: u8) -> u32 {
    source_registry_ops::install();
    let case = case(order, resets);
    // SAFETY: the oracle owns the fixture core every adapter reaches; the
    // order outlives the call.
    unsafe { oracle_reset_source_uuids_probe(candidate, &case) }
}

fn probe(order: &[u8], resets: u8) -> u32 {
    probe_with(obs_reset_source_uuids, order, resets)
}

/// The original's trace.
fn original(order: &[u8], resets: u8) -> String {
    let case = case(order, resets);
    let mut trace = [0 as c_char; 2048];
    // SAFETY: the buffer is writable for its size; the oracle writes
    // NUL-terminated text.
    let released =
        unsafe { oracle_reset_source_uuids_original(&case, trace.as_mut_ptr(), trace.len()) };
    assert!(released, "the original left the mutex held");
    // SAFETY: NUL-terminated by the oracle.
    unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned()
}

/// The C test's populate(): five sources in creation order.
const POPULATED: [u8; 5] = [0, 1, 2, 3, 4];

#[test]
fn real_adapters_read_and_write_the_real_fields() {
    // SAFETY: the oracle arms and frees its own fixture.
    assert!(unsafe { oracle_reset_source_uuids_adapters() });
}

#[test]
fn original_c_is_the_characterized_walk() {
    // Each old uuid freed, then a new one generated, in table order, under
    // the lock; the old table's own blocks freed with its last entry; the
    // order kept and every lookup by the new uuid.
    assert_eq!(
        original(&[2, 0, 1], 1),
        "Lfcg1fag2TTfbg3U|c000001a000002b000003#3=yoyoyo"
    );
    // An empty table: the lock and nothing else.
    assert_eq!(original(&[], 1), "LU|#0");
    // A second reset frees the uuids the first one generated.
    assert_eq!(original(&[1], 2), "LTTfbg1U/LTTfbg2U|b000002#1=yo");
}

#[test]
fn characterized_edges() {
    let mut tables: Vec<Vec<u8>> = vec![
        vec![],
        POPULATED.to_vec(),
        vec![7],
        vec![7, 0],
        vec![3, 1, 4, 0, 6, 2, 5, 7],
    ];
    for count in 1..=POOL {
        let order: Vec<u8> = (0..count).map(|i| i as u8).collect();
        tables.push(order.iter().rev().copied().collect());
        tables.push(order);
    }
    for table in &tables {
        for resets in [1, 2] {
            assert_eq!(probe(table, resets), 0, "{table:?} x{resets}");
        }
    }
}

// Mutants: a walk that breaks one step must be caught.

unsafe extern "C" {
    fn obs_reset_source_uuids_lock();
    fn obs_reset_source_uuids_unlock();
    fn obs_reset_source_uuids_retire_uuid(ctx: *mut c_void);
    fn obs_reset_source_uuids_new_uuid(ctx: *mut c_void) -> *const c_char;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// Only the oldest source reset.
    OnlyFirst,
    /// The mutex released and taken again around each entry.
    LockPerEntry,
    /// The registry still finds the source by its old uuid.
    OldUuidListed,
    /// No lock at all.
    Unlocked,
}

/// The walk, broken as `mutant` says.
///
/// # Safety
/// The fixture's adapters, on this thread's fixture.
unsafe fn walk(mutant: Mutant) {
    // SAFETY: as the shim, on the fixture core.
    unsafe {
        let locked = mutant != Mutant::Unlocked;
        if locked {
            obs_reset_source_uuids_lock();
        }
        let mut entry = source_registry_ops::at(Place::default());
        while let Some((place, ctx)) = entry {
            obs_reset_source_uuids_retire_uuid(ctx);
            let uuid = obs_reset_source_uuids_new_uuid(ctx);
            if mutant != Mutant::OldUuidListed {
                source_registry_ops::list_uuid(ctx, uuid);
            }
            if mutant == Mutant::LockPerEntry {
                obs_reset_source_uuids_unlock();
                obs_reset_source_uuids_lock();
            }
            if mutant == Mutant::OnlyFirst {
                break;
            }
            entry = source_registry_ops::at(place.past());
        }
        if locked {
            obs_reset_source_uuids_unlock();
        }
    }
}

unsafe extern "C" fn only_first() {
    // SAFETY: on the fixture.
    unsafe { walk(Mutant::OnlyFirst) }
}

unsafe extern "C" fn lock_per_entry() {
    // SAFETY: on the fixture.
    unsafe { walk(Mutant::LockPerEntry) }
}

unsafe extern "C" fn old_uuid_listed() {
    // SAFETY: on the fixture.
    unsafe { walk(Mutant::OldUuidListed) }
}

unsafe extern "C" fn unlocked() {
    // SAFETY: on the fixture.
    unsafe { walk(Mutant::Unlocked) }
}

#[test]
fn mutants_are_caught() {
    for mutant in [only_first, lock_per_entry, old_uuid_listed, unlocked] {
        assert_ne!(probe_with(mutant, &POPULATED, 1), 0);
    }
    // The shim itself matches on the same case.
    assert_eq!(probe(&POPULATED, 1), 0);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_table_matches_original_c(
        order in Just((0..POOL as u8).collect::<Vec<u8>>()).prop_shuffle(),
        count in 0..=POOL,
        resets in 1..=2_u8,
    ) {
        prop_assert_eq!(probe(&order[..count], resets), 0);
    }
}
