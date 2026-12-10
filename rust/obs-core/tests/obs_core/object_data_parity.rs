//! Read-only object data parity against the original C. No exclusions.
use core::ffi::c_void;
use obs_core::ffi::object_data::obs_obj_get_data;
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_object_data_new(
        kind: u32,
        privacy: bool,
        populated: bool,
        payload: u64,
    ) -> *mut c_void;
    fn oracle_object_data_payload(obj: *mut c_void) -> *mut c_void;
    fn oracle_object_data_unchanged(obj: *const c_void) -> bool;
    fn oracle_object_data_free(obj: *mut c_void);
    fn oracle_obs_obj_get_data(obj: *mut c_void) -> *mut c_void;
}

fn check(kind: u32, privacy: bool, populated: bool, payload: u64) {
    // SAFETY: C allocates a real context as its first member. Both queries read
    // it without mutation; the fixture remains live until its final free.
    unsafe {
        let obj = oracle_object_data_new(kind, privacy, populated, payload);
        assert!(!obj.is_null());
        let expected = if populated {
            oracle_object_data_payload(obj)
        } else {
            core::ptr::null_mut()
        };
        assert_eq!(obs_obj_get_data(obj), oracle_obs_obj_get_data(obj));
        assert_eq!(obs_obj_get_data(obj), expected);
        assert!(oracle_object_data_unchanged(obj));
        oracle_object_data_free(obj);
    }
}

#[test]
fn characterized_edges() {
    // SAFETY: NULL is explicitly accepted by the original query contract.
    unsafe {
        assert_eq!(
            obs_obj_get_data(core::ptr::null_mut()),
            oracle_obs_obj_get_data(core::ptr::null_mut())
        );
        assert!(obs_obj_get_data(core::ptr::null_mut()).is_null());
    }
    for kind in [0, 1, 2, 3, 4, 5, 6, i32::MAX as u32, 1 << 31, u32::MAX] {
        for privacy in [false, true] {
            for populated in [false, true] {
                for payload in [0, 42, u64::MAX] {
                    check(kind, privacy, populated, payload);
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(512), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn query_matches_c(kind in any::<u32>(), privacy in any::<bool>(), populated in any::<bool>(), payload in any::<u64>()) {
        check(kind, privacy, populated, payload);
    }
}
