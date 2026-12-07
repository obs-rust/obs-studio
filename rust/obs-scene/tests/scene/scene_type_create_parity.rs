//! Tier 3: the verbatim C `scene_create`, `scene_getname` and
//! `group_getname` against the Rust exports, on the same real-layout source
//! (of the group type or not) and stand-in core, through the production
//! adapter and the same recording stand-ins for the allocation, the signal
//! handler and array, the recursive mutex initializations (each succeeding
//! or failing), the log lines, the private data read and the free. The call
//! logs (each stand-in call with its arguments and answer, then the answer
//! and the record's fields) are compared over every combination. No
//! intentional differences.
use obs_scene::ffi::scene_type_create::{group_getname, scene_create, scene_getname};

type CreateFn =
    unsafe extern "C" fn(*mut core::ffi::c_void, *mut core::ffi::c_void) -> *mut core::ffi::c_void;
type NameFn = extern "C" fn(*mut core::ffi::c_void) -> *const core::ffi::c_char;

/// `struct stc_script` of `oracle/scene_type_create.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    group: bool,
    audio_fails: bool,
    video_fails: bool,
    absolute: bool,
}

unsafe extern "C" {
    fn oracle_scene_type_create_probe(create: CreateFn, script: *const Script) -> u32;
    fn oracle_scene_type_names_probe(scene_name: NameFn, group_name: NameFn) -> u32;
    fn oracle_scene_type_create_mutants() -> u32;
    fn oracle_scene_type_create_mutant_probe(index: u32, script: *const Script) -> u32;
}

/// Every source type, mutex outcome and private value.
fn grid() -> impl Iterator<Item = Script> {
    (0..16u8).map(|bits| Script {
        group: bits & 1 != 0,
        audio_fails: bits & 2 != 0,
        video_fails: bits & 4 != 0,
        absolute: bits & 8 != 0,
    })
}

#[test]
fn every_create_matches_c() {
    for script in grid() {
        // SAFETY: the oracle owns the real-layout source, core and records
        // it passes, on this thread only; the stand-ins never touch a real
        // signal handler, mutex or private data.
        let result = unsafe { oracle_scene_type_create_probe(scene_create, &script) };
        assert_eq!(result, 0, "{script:?}");
    }
}

#[test]
fn the_names_match_c() {
    // SAFETY: the names take no state; the oracle compares the strings.
    assert_eq!(
        unsafe { oracle_scene_type_names_probe(scene_getname, group_getname) },
        0
    );
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_type_create_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `every_create_matches_c`; the index is in
                // range.
                unsafe { oracle_scene_type_create_mutant_probe(index, &script) != 0 }
            }),
            "mutant {index} survived"
        );
    }
}
