//! Tier 3: original C `obs_canvas_get_scene_by_name()` and the Rust ABI shim
//! over real `obs_canvas`, `obs_source`, `obs_weak_source` and `obs_scene`
//! layouts through shared recording adapters. No intentional differences.
use core::ffi::{c_char, c_long, c_void};
use core::ptr;
use obs_core::ffi::canvas_get_scene_by_name::obs_canvas_get_scene_by_name;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use std::ffi::CString;

type LookupFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;

unsafe extern "C" {
    fn oracle_canvas_get_scene_by_name_probe(
        canvas_selector: u32,
        entry_name: *const c_char,
        query_name: *const c_char,
        primary_kind: u32,
        primary_in_table: bool,
        duplicate_on_other_canvas: bool,
        init_refs: c_long,
        repeats: u32,
        candidate: LookupFn,
    ) -> bool;

    fn obs_canvas_get_scene_by_name_source(canvas: *mut c_void, name: *const c_char)
    -> *mut c_void;
    fn obs_canvas_get_scene_by_name_from_source(source: *const c_void) -> *mut c_void;
    fn obs_canvas_get_scene_by_name_release_source(source: *mut c_void);
}

#[allow(clippy::too_many_arguments)]
fn run_probe(
    canvas_selector: u32,
    entry_name: &CString,
    query_name: Option<&CString>,
    primary_kind: u32,
    primary_in_table: bool,
    duplicate_on_other_canvas: bool,
    init_refs: c_long,
    repeats: u32,
    candidate: LookupFn,
) -> bool {
    let query_ptr = query_name.map_or(ptr::null(), |s| s.as_ptr());
    // SAFETY: `entry_name` and optional `query_name` are live NUL-terminated C
    // strings for the duration of the synchronous probe; C owns all fixture
    // objects and compares original vs candidate traces and final state.
    unsafe {
        oracle_canvas_get_scene_by_name_probe(
            canvas_selector,
            entry_name.as_ptr(),
            query_ptr,
            primary_kind,
            primary_in_table,
            duplicate_on_other_canvas,
            init_refs,
            repeats,
            candidate,
        )
    }
}

#[test]
fn characterized_edges_and_proptest_match_c() {
    let primary_name = CString::new("lookup scene").unwrap();
    let queries = [
        None,
        Some(CString::new("").unwrap()),
        Some(CString::new("absent").unwrap()),
        Some(CString::new("Lookup scene").unwrap()),
        Some(CString::new("lookup scene").unwrap()),
        Some(CString::new("lookup group").unwrap()),
        Some(CString::new("right scene").unwrap()),
    ];

    for canvas_selector in 0u32..=2 {
        for query in &queries {
            for primary_kind in 0u32..=3 {
                for primary_in_table in [false, true] {
                    for duplicate_on_other_canvas in [false, true] {
                        for repeats in [1u32, 3] {
                            assert!(
                                run_probe(
                                    canvas_selector,
                                    &primary_name,
                                    query.as_ref(),
                                    primary_kind,
                                    primary_in_table,
                                    duplicate_on_other_canvas,
                                    1,
                                    repeats,
                                    obs_canvas_get_scene_by_name,
                                ),
                                "canvas={canvas_selector} query={query:?} kind={primary_kind} in_table={primary_in_table} dup={duplicate_on_other_canvas} repeats={repeats}"
                            );
                        }
                    }
                }
            }
        }
    }

    let bytes = prop::collection::vec(1u8..=255, 0..64);
    let strategy = (
        0u32..=2,
        bytes.clone(),
        prop::option::of(prop_oneof![Just(true), Just(false)]),
        bytes,
        0u32..=3,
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
                canvas_selector,
                entry_bytes,
                query_mode,
                other_bytes,
                primary_kind,
                primary_in_table,
                duplicate_on_other_canvas,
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
                    canvas_selector,
                    &entry,
                    query.as_ref(),
                    primary_kind,
                    primary_in_table,
                    duplicate_on_other_canvas,
                    init_refs,
                    repeats,
                    obs_canvas_get_scene_by_name,
                ));
                Ok(())
            },
        )
        .unwrap();
}

unsafe extern "C" fn mutant_skip_release_on_failure(
    canvas: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_canvas_get_scene_by_name_source(canvas, name) };
    // SAFETY: test-only mutant.
    unsafe { obs_canvas_get_scene_by_name_from_source(source) }
}

unsafe extern "C" fn mutant_release_on_success(
    canvas: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_canvas_get_scene_by_name_source(canvas, name) };
    // SAFETY: test-only mutant.
    let scene = unsafe { obs_canvas_get_scene_by_name_from_source(source) };
    // SAFETY: test-only mutant.
    unsafe { obs_canvas_get_scene_by_name_release_source(source) };
    scene
}

unsafe extern "C" fn mutant_skip_from_source_when_null(
    canvas: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_canvas_get_scene_by_name_source(canvas, name) };
    if source.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: test-only mutant.
    let scene = unsafe { obs_canvas_get_scene_by_name_from_source(source) };
    if scene.is_null() {
        // SAFETY: test-only mutant.
        unsafe { obs_canvas_get_scene_by_name_release_source(source) };
        return ptr::null_mut();
    }
    scene
}

unsafe extern "C" fn mutant_always_null(canvas: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_canvas_get_scene_by_name_source(canvas, name) };
    // SAFETY: test-only mutant.
    let _scene = unsafe { obs_canvas_get_scene_by_name_from_source(source) };
    // SAFETY: test-only mutant.
    unsafe { obs_canvas_get_scene_by_name_release_source(source) };
    ptr::null_mut()
}

unsafe extern "C" fn mutant_swap_canvas_to_null(
    _canvas: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    // SAFETY: test-only mutant exercising the same recording C adapters.
    let source = unsafe { obs_canvas_get_scene_by_name_source(ptr::null_mut(), name) };
    // SAFETY: test-only mutant.
    let scene = unsafe { obs_canvas_get_scene_by_name_from_source(source) };
    if scene.is_null() {
        // SAFETY: test-only mutant.
        unsafe { obs_canvas_get_scene_by_name_release_source(source) };
        return ptr::null_mut();
    }
    scene
}

#[test]
fn parity_probe_rejects_shim_mutants() {
    let scene_name = CString::new("lookup scene").unwrap();
    let group_name = CString::new("lookup group").unwrap();
    let missing_name = CString::new("absent").unwrap();

    // Missing release leaks group reference.
    assert!(!run_probe(
        0,
        &scene_name,
        Some(&group_name),
        0,
        true,
        false,
        1,
        1,
        mutant_skip_release_on_failure,
    ));
    // Releasing on hit breaks retained scene ownership.
    assert!(!run_probe(
        0,
        &scene_name,
        Some(&scene_name),
        0,
        true,
        false,
        1,
        1,
        mutant_release_on_success,
    ));
    // Short-circuiting NULL source skips obs_scene_from_source(NULL) + obs_source_release(NULL).
    assert!(!run_probe(
        0,
        &scene_name,
        Some(&missing_name),
        0,
        true,
        false,
        1,
        1,
        mutant_skip_from_source_when_null,
    ));
    // Returning NULL on valid scene breaks lookup result and refcount.
    assert!(!run_probe(
        0,
        &scene_name,
        Some(&scene_name),
        0,
        true,
        false,
        1,
        1,
        mutant_always_null,
    ));
    // Passing NULL canvas instead of the caller's canvas breaks lookup.
    assert!(!run_probe(
        0,
        &scene_name,
        Some(&scene_name),
        0,
        true,
        false,
        1,
        1,
        mutant_swap_canvas_to_null,
    ));
}
