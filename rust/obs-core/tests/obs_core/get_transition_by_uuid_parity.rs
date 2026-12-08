//! Tier 3: original C `obs_get_transition_by_uuid()` and the Rust ABI shim
//! over real `obs_source` and `obs_weak_source` layouts through shared
//! recording adapters. No intentional differences.
use core::ffi::{c_char, c_long, c_void};
use core::ptr;
use obs_core::ffi::get_transition_by_uuid::obs_get_transition_by_uuid;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use std::ffi::CString;

type LookupFn = unsafe extern "C" fn(*const c_char) -> *mut c_void;

unsafe extern "C" {
    fn oracle_get_transition_by_uuid_probe(
        entry_uuid: *const c_char,
        query_uuid: *const c_char,
        primary_type: i32,
        primary_in_table: bool,
        primary_private: bool,
        init_refs: c_long,
        repeats: u32,
        candidate: LookupFn,
    ) -> bool;

    fn obs_get_transition_by_uuid_source(uuid: *const c_char) -> *mut c_void;
    fn obs_get_transition_by_uuid_is_transition(source: *const c_void) -> bool;
    fn obs_get_transition_by_uuid_release_source(source: *mut c_void);
}

#[allow(clippy::too_many_arguments)]
fn run_probe(
    entry_uuid: &CString,
    query_uuid: Option<&CString>,
    primary_type: i32,
    primary_in_table: bool,
    primary_private: bool,
    init_refs: c_long,
    repeats: u32,
    candidate: LookupFn,
) -> bool {
    let query_ptr = query_uuid.map_or(ptr::null(), |s| s.as_ptr());
    // SAFETY: `entry_uuid` and optional `query_uuid` are live NUL-terminated C
    // strings for the duration of the synchronous probe; C owns all fixture
    // objects and compares original vs candidate traces and final state.
    unsafe {
        oracle_get_transition_by_uuid_probe(
            entry_uuid.as_ptr(),
            query_ptr,
            primary_type,
            primary_in_table,
            primary_private,
            init_refs,
            repeats,
            candidate,
        )
    }
}

#[test]
fn characterized_edges_and_proptest_match_c() {
    let primary_uuid = CString::new("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee").unwrap();
    let queries = [
        None,
        Some(CString::new("").unwrap()),
        Some(CString::new("00000000-0000-0000-0000-000000000000").unwrap()),
        Some(primary_uuid.clone()),
        Some(CString::new("AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE").unwrap()),
        Some(CString::new("11111111-1111-1111-1111-111111111111").unwrap()),
        Some(CString::new("22222222-2222-2222-2222-222222222222").unwrap()),
        Some(CString::new("33333333-3333-3333-3333-333333333333").unwrap()),
    ];

    for query in &queries {
        for primary_type in [-1i32, 0, 1, 2, 3, 4, 99] {
            for primary_in_table in [false, true] {
                for primary_private in [false, true] {
                    for repeats in [1u32, 2, 3] {
                        assert!(
                            run_probe(
                                &primary_uuid,
                                query.as_ref(),
                                primary_type,
                                primary_in_table,
                                primary_private,
                                1,
                                repeats,
                                obs_get_transition_by_uuid,
                            ),
                            "query={query:?} type={primary_type} in_table={primary_in_table} private={primary_private} repeats={repeats}"
                        );
                    }
                }
            }
        }
    }

    let bytes = prop::collection::vec(1u8..=255, 0..64);
    let strategy = (
        bytes.clone(),
        prop::option::of(prop_oneof![Just(true), Just(false)]),
        bytes,
        -2i32..=8,
        any::<bool>(),
        any::<bool>(),
        0 as c_long..=8,
        1u32..=4,
    );
    let mut runner = TestRunner::new(Config {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..Config::default()
    });
    runner
        .run(
            &strategy,
            |(
                entry_bytes,
                query_mode,
                other_bytes,
                primary_type,
                primary_in_table,
                primary_private,
                init_refs,
                repeats,
            )| {
                let entry = CString::new(entry_bytes).unwrap();
                let query = match query_mode {
                    None => None,
                    Some(true) => Some(entry.clone()),
                    Some(false) => Some(CString::new(other_bytes).unwrap()),
                };
                prop_assert!(run_probe(
                    &entry,
                    query.as_ref(),
                    primary_type,
                    primary_in_table,
                    primary_private,
                    init_refs,
                    repeats,
                    obs_get_transition_by_uuid,
                ));
                Ok(())
            },
        )
        .unwrap();
}

unsafe extern "C" fn mutant_skip_release_on_non_transition(uuid: *const c_char) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_get_transition_by_uuid_source(uuid) };
    if source.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: test-only mutant.
    if unsafe { obs_get_transition_by_uuid_is_transition(source) } {
        source
    } else {
        ptr::null_mut()
    }
}

unsafe extern "C" fn mutant_release_on_transition(uuid: *const c_char) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_get_transition_by_uuid_source(uuid) };
    if source.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: test-only mutant.
    let is_transition = unsafe { obs_get_transition_by_uuid_is_transition(source) };
    // SAFETY: test-only mutant.
    unsafe { obs_get_transition_by_uuid_release_source(source) };
    if is_transition {
        source
    } else {
        ptr::null_mut()
    }
}

unsafe extern "C" fn mutant_release_when_null(uuid: *const c_char) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_get_transition_by_uuid_source(uuid) };
    // SAFETY: test-only mutant.
    if !source.is_null() && unsafe { obs_get_transition_by_uuid_is_transition(source) } {
        return source;
    }
    // SAFETY: test-only mutant (releases even when source is NULL).
    unsafe { obs_get_transition_by_uuid_release_source(source) };
    ptr::null_mut()
}

unsafe extern "C" fn mutant_ignore_type_check(uuid: *const c_char) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    unsafe { obs_get_transition_by_uuid_source(uuid) }
}

unsafe extern "C" fn mutant_always_null(uuid: *const c_char) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_get_transition_by_uuid_source(uuid) };
    if !source.is_null() {
        // SAFETY: test-only mutant.
        let _ = unsafe { obs_get_transition_by_uuid_is_transition(source) };
        // SAFETY: test-only mutant.
        unsafe { obs_get_transition_by_uuid_release_source(source) };
    }
    ptr::null_mut()
}

unsafe extern "C" fn mutant_swap_uuid_to_null(_uuid: *const c_char) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_get_transition_by_uuid_source(ptr::null()) };
    if source.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: test-only mutant.
    if unsafe { obs_get_transition_by_uuid_is_transition(source) } {
        source
    } else {
        // SAFETY: test-only mutant.
        unsafe { obs_get_transition_by_uuid_release_source(source) };
        ptr::null_mut()
    }
}

unsafe extern "C" fn mutant_check_type_when_null(uuid: *const c_char) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_get_transition_by_uuid_source(uuid) };
    // SAFETY: test-only mutant (calls is_transition even on NULL source).
    if unsafe { obs_get_transition_by_uuid_is_transition(source) } {
        source
    } else {
        if !source.is_null() {
            // SAFETY: test-only mutant.
            unsafe { obs_get_transition_by_uuid_release_source(source) };
        }
        ptr::null_mut()
    }
}

#[test]
fn parity_probe_rejects_shim_mutants() {
    let transition_uuid = CString::new("11111111-1111-1111-1111-111111111111").unwrap();
    let input_uuid = CString::new("33333333-3333-3333-3333-333333333333").unwrap();
    let missing_uuid = CString::new("00000000-0000-0000-0000-000000000000").unwrap();

    // Missing release leaks input reference.
    assert!(!run_probe(
        &transition_uuid,
        Some(&input_uuid),
        2,
        false,
        false,
        1,
        1,
        mutant_skip_release_on_non_transition,
    ));
    // Releasing on hit breaks retained transition ownership.
    assert!(!run_probe(
        &transition_uuid,
        Some(&transition_uuid),
        2,
        false,
        false,
        1,
        1,
        mutant_release_on_transition,
    ));
    // Calling obs_source_release(NULL) on miss diverges from C's `else if (source)`.
    assert!(!run_probe(
        &transition_uuid,
        Some(&missing_uuid),
        2,
        false,
        false,
        1,
        1,
        mutant_release_when_null,
    ));
    // Skipping type check returns non-transition input without releasing it.
    assert!(!run_probe(
        &transition_uuid,
        Some(&input_uuid),
        2,
        false,
        false,
        1,
        1,
        mutant_ignore_type_check,
    ));
    // Returning NULL on valid transition breaks lookup result and refcount.
    assert!(!run_probe(
        &transition_uuid,
        Some(&transition_uuid),
        2,
        false,
        false,
        1,
        1,
        mutant_always_null,
    ));
    // Passing NULL UUID instead of caller's UUID breaks lookup.
    assert!(!run_probe(
        &transition_uuid,
        Some(&transition_uuid),
        2,
        false,
        false,
        1,
        1,
        mutant_swap_uuid_to_null,
    ));
    // Checking type on NULL source would dereference NULL in production.
    assert!(!run_probe(
        &transition_uuid,
        Some(&missing_uuid),
        2,
        false,
        false,
        1,
        1,
        mutant_check_type_when_null,
    ));
}
