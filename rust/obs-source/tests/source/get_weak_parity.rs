//! Exact original-C acquisition parity, with real C layout and native counters.
//! Counts exclude signed overflow only; allocations and repetitions are bounded.
use core::ffi::{c_long, c_void};
use core::mem::{align_of, size_of};
use obs_source::ffi::source_get_weak::obs_source_get_weak_source;
use obs_util::ffi::base::{base_get_log_handler, base_set_log_handler};
use proptest::prelude::*;

type Entry = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type GetLog = unsafe extern "C" fn(*mut *mut c_void, *mut *mut c_void);
type SetLog = unsafe extern "C" fn(*mut c_void, *mut c_void);
unsafe extern "C" {
    fn oracle_obs_source_get_weak_source(source: *mut c_void) -> *mut c_void;
    fn oracle_source_get_weak_run(
        entry: Entry,
        strong: c_long,
        weak: c_long,
        count: u32,
        present: bool,
        control_present: bool,
        stored_present: bool,
        trace: *mut c_long,
    ) -> bool;
    fn oracle_source_get_weak_long_layout(layout: *mut usize);
    fn oracle_source_get_weak_no_logs(entry: Entry, get: GetLog, set: SetLog) -> bool;
}

fn compare(strong: c_long, weak: c_long, count: u32, present: bool, control: bool, stored: bool) {
    let mut rust = [0; 32];
    let mut original = [0; 32];
    // SAFETY: the C fixture owns live real-layout source/control objects and
    // checks every byte after each call. At most sixteen calls fit both traces;
    // selected counts cannot overflow C long. No handle escapes the fixture.
    unsafe {
        assert!(oracle_source_get_weak_run(
            obs_source_get_weak_source,
            strong,
            weak,
            count,
            present,
            control,
            stored,
            rust.as_mut_ptr(),
        ));
        assert!(oracle_source_get_weak_run(
            oracle_obs_source_get_weak_source,
            strong,
            weak,
            count,
            present,
            control,
            stored,
            original.as_mut_ptr(),
        ));
    }
    assert_eq!(rust, original);
}

#[test]
fn native_long_matches_c_header() {
    let mut layout = [0; 2];
    // SAFETY: two writable size/alignment entries.
    unsafe { oracle_source_get_weak_long_layout(layout.as_mut_ptr()) };
    assert_eq!(layout, [size_of::<c_long>(), align_of::<c_long>()]);
}

#[test]
fn null_control_identity_repetition_and_expired_edges() {
    for strong in [c_long::MIN, -1, 0, 7, c_long::MAX] {
        for weak in [c_long::MIN, -1, 0, 3, c_long::MAX - 16] {
            for present in [false, true] {
                for control in [false, true] {
                    for stored in [false, true] {
                        compare(strong, weak, 3, present, control, stored);
                    }
                }
            }
        }
    }
}

#[test]
fn acquisition_never_logs() {
    if !crate::output::isolated(concat!(module_path!(), "::acquisition_never_logs")) {
        return;
    }
    // SAFETY: this isolated process owns its log callback; the C probe restores
    // it. Setter/getter use the same opaque callback ABI as the base shims.
    unsafe {
        for entry in [
            obs_source_get_weak_source as Entry,
            oracle_obs_source_get_weak_source,
        ] {
            assert!(oracle_source_get_weak_no_logs(
                entry,
                base_get_log_handler,
                base_set_log_handler
            ));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn arbitrary_counts_and_nullable_controls_match_c(
        strong in any::<c_long>(), weak in c_long::MIN..=c_long::MAX-16,
        count in 0u32..=16, present in any::<bool>(), control in any::<bool>(), stored in any::<bool>(),
    ) {
        compare(strong, weak, count, present, control, stored);
    }
}
