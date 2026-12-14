//! Tier 3: the C `reset_packet_data()`, `preserve_active()` and
//! `begin_delayed_capture()` of `libobs/obs-output-packet-reset.c.h` against
//! the Rust exports, over the same matrix.
//!
//! The C probe (`rust/obs-c-oracle/oracle/output_packet_reset.c`) builds a real
//! `struct obs_output` full of packet bookkeeping, runs the operation once
//! through the original and once through the functions passed in, and compares
//! the final field state, the packet-time ring storage and the log of
//! `free_packets()`, the two signals and the two reads byte for byte. Both
//! sides reach the output through the production adapter
//! (`libobs/obs-output-packet-reset-fields.c.h`), compiled into the oracle
//! once.
//!
//! The matrix is the cartesian product of the three functions, three
//! `delay_flags` states (none, `OBS_OUTPUT_DELAY_PRESERVE`, a decoy flag), the
//! capturing flag, the reconnecting flag, and an empty or loaded interleaved
//! queue. Planted mutants of the originals run through the same comparison.

use obs_output::ffi::packet_reset::{
    obs_output_packet_reset_begin_delayed_capture, obs_output_packet_reset_packet_data,
    obs_output_packet_reset_preserve_active,
};
use std::ffi::c_void;

/// `void (*)(obs_output_t *)`, the Rust export's signature.
type ResetFn = unsafe extern "C" fn(output: *mut c_void);
/// `bool (*)(obs_output_t *)`.
type PreserveFn = unsafe extern "C" fn(output: *mut c_void) -> bool;
/// `bool (*)(obs_output_t *)`.
type BeginFn = unsafe extern "C" fn(output: *mut c_void) -> bool;

/// The three functions the probe runs, `struct pr_fns` in C.
#[repr(C)]
struct PrFns {
    reset: ResetFn,
    preserve: PreserveFn,
    begin: BeginFn,
}

unsafe extern "C" {
    fn oracle_output_packet_reset_probe(fns: *const PrFns) -> u32;
    fn oracle_output_packet_reset_mutant_probe(mutant: u32) -> u32;
    fn oracle_output_packet_reset_mutant_count() -> u32;
    fn oracle_output_packet_reset_case_count() -> u32;
}

/// The Rust side of the probe.
fn rust_fns() -> PrFns {
    PrFns {
        reset: obs_output_packet_reset_packet_data,
        preserve: obs_output_packet_reset_preserve_active,
        begin: obs_output_packet_reset_begin_delayed_capture,
    }
}

#[test]
fn the_rust_matches_the_c_over_the_whole_matrix() {
    let cases = unsafe { oracle_output_packet_reset_case_count() };
    assert_eq!(
        cases, 72,
        "3 functions x 3 flag states x capturing x reconnecting x queue"
    );

    let fns = rust_fns();
    let mismatches = unsafe { oracle_output_packet_reset_probe(&raw const fns) };

    assert_eq!(
        mismatches, 0,
        "{mismatches} of {cases} cases differ from the C"
    );
}

#[test]
fn the_comparison_catches_every_planted_mutant() {
    let mutants = unsafe { oracle_output_packet_reset_mutant_count() };
    assert!(mutants >= 8, "{mutants} mutants");

    for mutant in 1..=mutants {
        let mismatches = unsafe { oracle_output_packet_reset_mutant_probe(mutant) };
        assert_ne!(mismatches, 0, "mutant {mutant} was not caught");
    }
}
