//! Tier 3: the unchanged extracted canvas lifecycle
//! (`obs-canvas-lifecycle.c.h`, `obs-canvas-public-constructors.c.h` and
//! `obs-canvas-save-load.c.h`) against the Rust shim on one recording
//! fixture (`oracle/canvas_lifecycle.c`), through every adapter of
//! `obs-canvas-lifecycle-fields.c.h`.
//!
//! Compared: the call log of both runs, field by field (the context inputs,
//! the signal array, the mutex, the view kind, the control, the mix creation
//! and push, the table inserts and removals, the signals with both routes,
//! the two log lines, the source walk with each scene check and release, the
//! clear, the mutex hand-off, the frees, the video reset and every saved or
//! loaded key), the final canvas fields at its free, and the tables and
//! strong references the destroy walk left.
//!
//! Excluded: a NULL canvas or NULL video info where the C dereferences it
//! (outside the valid domain); those cases stay in Tier 2.
//!
//! One intentional difference (#6439): the C destroy released each scene
//! inside the source walk, before reading the next entry, which read freed
//! memory when a scene's release freed a listed group. The Rust destroy
//! walks the whole list first and releases the collected scenes after it.
//! The scenes released and their order are unchanged. The destroy probe
//! compares through the oracle's `cl_hoist_releases`, which rewrites only
//! the original's log (each run of scene checks and releases with the
//! releases moved after the checks); the candidate's log is compared as
//! recorded, so the probe excludes exactly that reordering and no more.
//!
//! A second one (#7744): the Rust walk holds the canvas's sources mutex and
//! marks each source as unlisted when it is done with it. The C has neither
//! step, so the fixture does not record them; Tier 1 checks their order.
//!
//! A third one (#7707): the C destroy freed the canvas's mix at once
//! (`obs_canvas_clear_mix()`), while outputs and encoders still held its
//! `video_t` and an active texture encoder's GPU encode thread still ran on
//! it. The Rust destroy takes the mix off the canvas's view as
//! `obs_view_remove()` does, which detaches those, and the graphics thread
//! stops the thread and frees the mix. The fixture has no outputs, encoders
//! or graphics thread, so the oracle records `remove_mix` as it records the
//! clear; `test_canvas_release_active_output` (Tier 2) checks the rest.
//!
//! Two more (#7763): the Rust destroy waits for the size reads that take no
//! canvas reference, and one that begins on the graphics or audio thread while
//! the mix list is locked goes to the destruction queue. The C has neither;
//! the probes run on another thread, so there the destroy is never queued.
//!
//! Six mutants over the same adapters show the probes catch a skipped
//! signal, a skipped scene release, a destroy that releases inside the walk
//! again (the C order), a reset that signals first, a save in the wrong key
//! order and a load that reads the high word.
use core::ffi::{c_char, c_void};
use obs_core::ffi::canvas_lifecycle::{
    obs_canvas_create, obs_canvas_create_private, obs_canvas_destroy,
    obs_canvas_reset_video_internal, obs_create_main_canvas, obs_load_canvas, obs_save_canvas,
};

const PROGRAM: u32 = 0b1110;
const MAIN: u32 = 1;
const SCENE_REF: u32 = 1 << 3;
const EPHEMERAL: u32 = 1 << 4;
const REMOVED: u32 = 1 << 31;

/// `struct cl_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    flags: u32,
    private_canvas: bool,
    has_ovi: bool,
    ovi_width: u32,
    context_fails: bool,
    signals_fail: bool,
    mutex_fails: bool,
    mix_works: bool,
    data_fails: bool,
    sources: u32,
    scene_mask: u32,
    all_wait: bool,
    name: *const c_char,
    uuid: *const c_char,
    load_flags: i64,
    load_private: bool,
    load_name: *const c_char,
    load_uuid: *const c_char,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            flags: 0,
            private_canvas: false,
            has_ovi: false,
            ovi_width: 0,
            context_fails: false,
            signals_fail: false,
            mutex_fails: false,
            mix_works: true,
            data_fails: false,
            sources: 0,
            scene_mask: 0,
            all_wait: false,
            name: core::ptr::null(),
            uuid: core::ptr::null(),
            load_flags: 0,
            load_private: false,
            load_name: core::ptr::null(),
            load_uuid: core::ptr::null(),
        }
    }
}

type CreateFn = unsafe extern "C" fn(*const c_char, *mut c_void, u32) -> *mut c_void;
type MainFn = unsafe extern "C" fn() -> *mut c_void;
type DestroyFn = unsafe extern "C" fn(*mut c_void);
type ResetFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;
type SaveFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type LoadFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

unsafe extern "C" {
    fn oracle_cl_probe_public(candidate: usize, case: *const Case) -> bool;
    fn oracle_cl_probe_private(candidate: usize, case: *const Case) -> bool;
    fn oracle_cl_probe_main(candidate: usize, case: *const Case) -> bool;
    fn oracle_cl_probe_destroy(candidate: usize, case: *const Case) -> bool;
    fn oracle_cl_probe_reset(candidate: usize, case: *const Case) -> bool;
    fn oracle_cl_probe_save(candidate: usize, case: *const Case) -> bool;
    fn oracle_cl_probe_load(candidate: usize, case: *const Case) -> bool;

    fn oracle_cl_mutant_create_no_signal(
        name: *const c_char,
        ovi: *mut c_void,
        flags: u32,
    ) -> *mut c_void;
    fn oracle_cl_mutant_destroy_no_scene_release(canvas: *mut c_void);
    fn oracle_cl_mutant_destroy_release_in_walk(canvas: *mut c_void);
    fn oracle_cl_mutant_reset_signal_first(canvas: *mut c_void, ovi: *mut c_void) -> bool;
    fn oracle_cl_mutant_save_key_order(canvas: *mut c_void) -> *mut c_void;
    fn oracle_cl_mutant_load_no_truncation(data: *mut c_void) -> *mut c_void;
}

fn public(case: &Case) -> bool {
    // SAFETY: the oracle owns the fixture; `case` is a plain C-layout value.
    unsafe { oracle_cl_probe_public(obs_canvas_create as CreateFn as usize, case) }
}

fn private(case: &Case) -> bool {
    // SAFETY: as in `public`.
    unsafe { oracle_cl_probe_private(obs_canvas_create_private as CreateFn as usize, case) }
}

fn main_canvas(case: &Case) -> bool {
    // SAFETY: as in `public`.
    unsafe { oracle_cl_probe_main(obs_create_main_canvas as MainFn as usize, case) }
}

fn destroy(case: &Case) -> bool {
    // SAFETY: as in `public`.
    unsafe { oracle_cl_probe_destroy(obs_canvas_destroy as DestroyFn as usize, case) }
}

fn reset(case: &Case) -> bool {
    // SAFETY: as in `public`.
    unsafe { oracle_cl_probe_reset(obs_canvas_reset_video_internal as ResetFn as usize, case) }
}

fn save(case: &Case) -> bool {
    // SAFETY: as in `public`.
    unsafe { oracle_cl_probe_save(obs_save_canvas as SaveFn as usize, case) }
}

fn load(case: &Case) -> bool {
    // SAFETY: as in `public`.
    unsafe { oracle_cl_probe_load(obs_load_canvas as LoadFn as usize, case) }
}

fn null_uuid() -> &'static core::ffi::CStr {
    c"00000000-0000-4000-8000-000000000001"
}

#[test]
fn construction_matches_c() {
    for flags in [0, PROGRAM, MAIN | PROGRAM, EPHEMERAL, 0xffff_ffff] {
        for has_ovi in [false, true] {
            for mix_works in [false, true] {
                for name in [core::ptr::null(), c"parity".as_ptr(), c"".as_ptr()] {
                    let case = Case {
                        flags,
                        has_ovi,
                        ovi_width: 0,
                        mix_works,
                        name,
                        ..Case::default()
                    };
                    assert!(public(&case), "public {flags:x} {has_ovi} {mix_works}");
                    assert!(private(&case), "private {flags:x} {has_ovi} {mix_works}");
                }
            }
        }
    }
    // The context, signal and mutex failure paths free exactly what C freed.
    for context_fails in [false, true] {
        for signals_fail in [false, true] {
            for mutex_fails in [false, true] {
                for mix_works in [false, true] {
                    let case = Case {
                        flags: PROGRAM,
                        context_fails,
                        signals_fail,
                        mutex_fails,
                        mix_works,
                        has_ovi: mix_works,
                        ..Case::default()
                    };
                    assert!(
                        public(&case),
                        "{context_fails} {signals_fail} {mutex_fails}"
                    );
                }
            }
        }
    }
    // No video info, the main name and uuid and MAIN | PROGRAM.
    assert!(main_canvas(&Case::default()));
    assert!(main_canvas(&Case {
        flags: SCENE_REF,
        private_canvas: true,
        ..Case::default()
    }));
}

#[test]
fn destruction_matches_c() {
    for flags in [0, SCENE_REF, PROGRAM, REMOVED] {
        for private_canvas in [false, true] {
            for mix_works in [false, true] {
                for sources in 0..=4 {
                    for scene_mask in [0, 0b1111, 0b0101] {
                        for all_wait in [false, true] {
                            let case = Case {
                                flags,
                                private_canvas,
                                mix_works,
                                sources,
                                scene_mask,
                                all_wait,
                                name: c"parity".as_ptr(),
                                uuid: null_uuid().as_ptr(),
                                ..Case::default()
                            };
                            assert!(
                                destroy(&case),
                                "{flags:x} {private_canvas} {mix_works} {sources} {scene_mask:b} {all_wait}",
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn reset_matches_c() {
    for flags in [0, SCENE_REF, MAIN] {
        for mix_works in [false, true] {
            for width in [0, 1, 1920, u32::MAX] {
                let case = Case {
                    flags,
                    mix_works,
                    ovi_width: width,
                    ..Case::default()
                };
                assert!(reset(&case), "{flags:x} {mix_works} {width}");
            }
        }
    }
}

#[test]
fn save_matches_c() {
    for flags in [0, PROGRAM, EPHEMERAL, REMOVED | PROGRAM, u32::MAX] {
        for private_canvas in [false, true] {
            let case = Case {
                flags,
                private_canvas,
                name: c"parity".as_ptr(),
                uuid: null_uuid().as_ptr(),
                ..Case::default()
            };
            assert!(save(&case), "{flags:x} {private_canvas}");
        }
    }
}

#[test]
fn load_matches_c() {
    let names = [core::ptr::null(), c"parity".as_ptr(), c"".as_ptr()];
    let uuids = [core::ptr::null(), null_uuid().as_ptr(), c"short".as_ptr()];
    for load_flags in [
        0,
        i64::from(EPHEMERAL),
        (1_i64 << 32) | i64::from(EPHEMERAL),
        i64::from(MAIN | PROGRAM),
        -1,
        i64::MIN,
        (0xffff_ffff_0000_0000_u64) as i64 | i64::from(SCENE_REF),
    ] {
        for name in names {
            for uuid in uuids {
                for load_private in [false, true] {
                    let case = Case {
                        load_flags,
                        load_private,
                        load_name: name,
                        load_uuid: uuid,
                        ..Case::default()
                    };
                    assert!(load(&case), "{load_flags} {load_private}");
                }
            }
        }
    }
}

/// The probes catch each planted break.
#[test]
fn mutants_are_caught() {
    let create_case = Case {
        flags: PROGRAM,
        name: c"mutant".as_ptr(),
        ..Case::default()
    };
    // SAFETY: the oracle owns the fixture; each mutant uses the same adapters.
    assert!(!unsafe {
        oracle_cl_probe_public(
            oracle_cl_mutant_create_no_signal as CreateFn as usize,
            &create_case,
        )
    });

    let destroy_case = Case {
        flags: SCENE_REF,
        sources: 2,
        scene_mask: 0b11,
        all_wait: true,
        ..Case::default()
    };
    // SAFETY: as above.
    assert!(!unsafe {
        oracle_cl_probe_destroy(
            oracle_cl_mutant_destroy_no_scene_release as DestroyFn as usize,
            &destroy_case,
        )
    });
    // SAFETY: as above.
    assert!(!unsafe {
        oracle_cl_probe_destroy(
            oracle_cl_mutant_destroy_release_in_walk as DestroyFn as usize,
            &destroy_case,
        )
    });

    let reset_case = Case {
        mix_works: true,
        ovi_width: 32,
        ..Case::default()
    };
    // SAFETY: as above.
    assert!(!unsafe {
        oracle_cl_probe_reset(
            oracle_cl_mutant_reset_signal_first as ResetFn as usize,
            &reset_case,
        )
    });

    let save_case = Case {
        flags: PROGRAM,
        name: c"mutant".as_ptr(),
        uuid: null_uuid().as_ptr(),
        ..Case::default()
    };
    // SAFETY: as above.
    assert!(!unsafe {
        oracle_cl_probe_save(
            oracle_cl_mutant_save_key_order as SaveFn as usize,
            &save_case,
        )
    });

    let load_case = Case {
        load_flags: (1_i64 << 32) | i64::from(EPHEMERAL),
        ..Case::default()
    };
    // SAFETY: as above.
    assert!(!unsafe {
        oracle_cl_probe_load(
            oracle_cl_mutant_load_no_truncation as LoadFn as usize,
            &load_case,
        )
    });
}
