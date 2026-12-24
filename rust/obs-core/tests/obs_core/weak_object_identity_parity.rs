//! Exact differential parity; no input exclusions.
use core::ffi::c_void;
use obs_core::ffi::weak_object_identity::obs_weak_object_references_object as query;
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_weak_object_identity_new(stored: u32) -> *mut c_void;
    fn oracle_weak_object_identity_target(handle: *mut c_void, target: u32) -> *mut c_void;
    fn oracle_weak_object_identity_free(handle: *mut c_void);
    fn oracle_weak_object_identity_unchanged(handle: *const c_void) -> bool;
    fn oracle_obs_weak_object_references_object(weak: *mut c_void, object: *mut c_void) -> bool;
}

struct Fixture(*mut c_void);
impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: owns the C allocation.
        unsafe { oracle_weak_object_identity_free(self.0) }
    }
}

fn check(stored: u32, target: u32, null_weak: bool) {
    // SAFETY: bounded stored index initializes a real C weak handle and objects.
    let fixture = Fixture(unsafe { oracle_weak_object_identity_new(stored) });
    assert!(!fixture.0.is_null());
    // SAFETY: fixture remains live; only the public queries receive NULL.
    unsafe {
        let weak = if null_weak {
            core::ptr::null_mut()
        } else {
            fixture.0
        };
        let object = oracle_weak_object_identity_target(fixture.0, target);
        assert_eq!(
            query(weak, object),
            oracle_obs_weak_object_references_object(weak, object)
        );
        assert_eq!(
            query(weak, object),
            !null_weak && target != 0 && stored == target
        );
        assert!(oracle_weak_object_identity_unchanged(fixture.0));
    }
}

#[test]
fn characterized_edges() {
    for stored in 0..3 {
        for target in 0..3 {
            for null_weak in [false, true] {
                check(stored, target, null_weak);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn identities_match_c(stored in 0u32..3, target in 0u32..3, null_weak in any::<bool>()) {
        check(stored, target, null_weak);
    }
}
