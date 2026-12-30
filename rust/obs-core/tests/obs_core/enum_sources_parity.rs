//! Tier 3: the original extracted `obs_enum_sources()`,
//! `obs_enum_all_sources()`, `obs_enum_canvases()` and
//! `obs_canvas_enum_scenes()` versus the shims on one recording fixture core
//! (oracle/enum_sources.c), through the real-named adapters. The fixture
//! links the same real `struct obs_source` entries in the core's uuid table
//! in order and in canvas 1's own table in reverse, leaves the main canvas
//! empty and names a pool of real `struct obs_canvas`, so a walk of the
//! wrong table shows. Compared: the trace of every lock and unlock with its
//! mutex, every get_ref with its answer, every release and every callback
//! with the entry's count at the call (with its checks that each step runs
//! under the walk's lock, or without it for the callback and the release of
//! `obs_enum_sources()`, and that the callback gets the caller's param), and the final
//! entries, links and counts, and every mutex released. Cases: the C test's
//! tables, every flag of one entry, early stops, the callback unlinking the
//! current entry or taking the next one's last reference (which takes a
//! canvas out of the table), and proptest
//! tables.
//!
//! Excluded: an uninitialized core, a dead canvas or listed entry, a NULL
//! callback and a table change from another thread, outside the original's
//! contract. The core's sources are in the registry for the shims (#7702).
//! No intentional differences: both call back without the mutex (#8020), and
//! Tier 2 `test_source_registry_threads` has the other threads. Mutants show the probe catches each broken
//! step.
use super::source_registry_ops;
use core::ffi::{CStr, c_char, c_void};
use obs_core::context_registry::Place;
use obs_core::ffi::enum_sources::{
    EnumProc, obs_canvas_enum_scenes, obs_enum_all_sources, obs_enum_canvases, obs_enum_sources,
};
use proptest::prelude::*;

const POOL: usize = 8;
const NEVER: u8 = 0xff;

const PRIVATE: u8 = 0x01;
const SCENE: u8 = 1 << 1;
const FILTER: u8 = 2 << 1;
const TRANSITION: u8 = 3 << 1;
const GROUP_ID: u8 = 0x08;
const DEAD: u8 = 0x10;
const GROUP: u8 = SCENE | GROUP_ID;

const SOURCES: u8 = 0;
const ALL: u8 = 1;
const CANVASES: u8 = 2;
const SCENES: u8 = 3;

type Enum = unsafe extern "C" fn(EnumProc, *mut c_void);
type CanvasEnum = unsafe extern "C" fn(*mut c_void, EnumProc, *mut c_void);

#[repr(C)]
#[derive(Clone, Copy)]
struct Candidates {
    sources: Enum,
    all: Enum,
    canvases: Enum,
    scenes: CanvasEnum,
}

const SHIMS: Candidates = Candidates {
    sources: obs_enum_sources,
    all: obs_enum_all_sources,
    canvases: obs_enum_canvases,
    scenes: obs_canvas_enum_scenes,
};

#[repr(C)]
struct Case {
    flags: *const u8,
    count: usize,
    walk: u8,
    stop_after: u8,
    unlink_at: u8,
    kill_next_at: u8,
}

unsafe extern "C" {
    fn oracle_enum_sources_probe(candidates: *const Candidates, case: *const Case) -> u32;
    fn oracle_enum_sources_original(case: *const Case, trace: *mut c_char, size: usize) -> bool;
    fn oracle_enum_sources_adapters() -> bool;
}

/// What the callback does, by zero-based visit.
#[derive(Debug, Clone, Copy)]
struct Actions {
    stop_after: u8,
    unlink_at: u8,
    kill_next_at: u8,
}

const NONE: Actions = Actions {
    stop_after: NEVER,
    unlink_at: NEVER,
    kill_next_at: NEVER,
};

fn stop(at: u8) -> Actions {
    Actions {
        stop_after: at,
        ..NONE
    }
}

fn case(flags: &[u8], walk: u8, actions: Actions) -> Case {
    Case {
        flags: flags.as_ptr(),
        count: flags.len(),
        walk,
        stop_after: actions.stop_after,
        unlink_at: actions.unlink_at,
        kill_next_at: actions.kill_next_at,
    }
}

fn probe_with(candidates: &Candidates, flags: &[u8], walk: u8, actions: Actions) -> u32 {
    source_registry_ops::install();
    let case = case(flags, walk, actions);
    // SAFETY: the oracle owns the fixture core every adapter reaches; the
    // flags outlive the call.
    unsafe { oracle_enum_sources_probe(candidates, &case) }
}

fn probe(flags: &[u8], walk: u8, actions: Actions) -> u32 {
    probe_with(&SHIMS, flags, walk, actions)
}

/// The original's trace.
fn original(flags: &[u8], walk: u8, actions: Actions) -> String {
    let case = case(flags, walk, actions);
    let mut trace = [0 as c_char; 1024];
    // SAFETY: the buffer is writable for its size; the oracle writes
    // NUL-terminated text.
    let released = unsafe { oracle_enum_sources_original(&case, trace.as_mut_ptr(), trace.len()) };
    assert!(released, "the original left a mutex held");
    // SAFETY: NUL-terminated by the oracle.
    unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned()
}

/// The C test's populate(): IN_A, PRIV_IN, SCENE, FILTER, GROUP, IN_B,
/// PRIV_GROUP, PRIV_SCENE.
const POPULATED: [u8; 8] = [
    0,
    PRIVATE,
    SCENE,
    FILTER,
    GROUP,
    0,
    GROUP | PRIVATE,
    SCENE | PRIVATE,
];

#[test]
fn real_adapters_read_the_real_fields() {
    // SAFETY: the oracle arms and frees its own fixture.
    assert!(unsafe { oracle_enum_sources_adapters() });
}

#[test]
fn original_c_is_the_characterized_walk() {
    // Public inputs and groups only, each referenced for its call, which runs
    // without the mutex, and released once the next one is found.
    assert_eq!(
        original(&POPULATED, SOURCES, NONE),
        "Lsga+Usca2Lsgb+UsraLsgc+UsrbLsgd+UsrcLsge+Usrdce2Lsgf+Usrecf2Lsgg+UsrfLsgh+UsrgLsUsrh"
    );
    // Every source, no reference.
    assert_eq!(
        original(&[0, PRIVATE | DEAD, TRANSITION], ALL, NONE),
        "Lsca1cb0cc1Us"
    );
    // The canvases under their lock, without a reference.
    assert_eq!(original(&[0, 0, 0], CANVASES, NONE), "LncAcBcCUn");
    // One that is destroyed before its turn is not visited.
    let kill = Actions {
        kill_next_at: 0,
        ..NONE
    };
    assert_eq!(original(&[0, 0, 0], CANVASES, kill), "LncADcCUn");
    // Canvas 1's own table, reversed; a non-scene skipped, a stop releases.
    assert_eq!(
        original(&[SCENE, 0, GROUP], SCENES, stop(0)),
        "L1gc+U1cc2rc"
    );
}

/// Each walk's shim against the original over the named edges.
#[test]
fn characterized_edges() {
    let mut tables: Vec<Vec<u8>> = vec![
        vec![],
        POPULATED.to_vec(),
        vec![0, TRANSITION, 0],
        vec![DEAD, 0, GROUP, 0],
        vec![GROUP_ID, 0],
        vec![SCENE; 3],
        vec![SCENE, DEAD | SCENE, FILTER, GROUP, PRIVATE | SCENE],
    ];
    // Every flag combination of one entry.
    for flags in 0..0x20_u8 {
        tables.push(vec![flags]);
        tables.push(vec![flags, flags, 0]);
    }
    let mut actions = vec![NONE];
    for at in [0, 1, 2, 7] {
        actions.push(stop(at));
        actions.push(Actions {
            unlink_at: at,
            ..NONE
        });
        actions.push(Actions {
            kill_next_at: at,
            ..NONE
        });
    }
    actions.push(Actions {
        stop_after: 2,
        unlink_at: 0,
        kill_next_at: 1,
    });
    for walk in [SOURCES, ALL, CANVASES, SCENES] {
        for table in &tables {
            for &a in &actions {
                assert_eq!(probe(table, walk, a), 0, "{walk} {table:?} {a:?}");
            }
        }
    }
}

// Mutants: a walk that breaks one step must be caught.

unsafe extern "C" {
    fn obs_enum_sources_lock();
    fn obs_enum_sources_unlock();
    fn obs_enum_sources_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_enum_sources_release(source: *mut c_void);
    fn obs_enum_sources_canvases_lock();
    fn obs_enum_sources_canvases_unlock();
}

/// obs_enum_sources calling back under the mutex, as it did before #8020.
unsafe extern "C" fn calls_under_the_lock(enum_proc: EnumProc, param: *mut c_void) {
    // SAFETY: the fixture's adapters, on this thread's fixture.
    unsafe {
        obs_enum_sources_lock();
        obs_enum_sources(enum_proc, param);
        obs_enum_sources_unlock();
    }
}

/// obs_enum_sources calling back every referenced source, private and
/// non-input ones included.
unsafe extern "C" fn every_source(enum_proc: EnumProc, param: *mut c_void) {
    let enum_proc = enum_proc.unwrap();
    // SAFETY: as above.
    unsafe {
        let next = |mut place: Place| {
            obs_enum_sources_lock();
            let mut found = None;
            while let Some((at, source)) = source_registry_ops::at(place) {
                place = at.past();
                if !obs_enum_sources_get_ref(source).is_null() {
                    found = Some((place, source));
                    break;
                }
            }
            obs_enum_sources_unlock();
            found
        };
        let mut entry = next(Place::default());
        while let Some((past, source)) = entry {
            let more = enum_proc(param, source);
            entry = if more { next(past) } else { None };
            obs_enum_sources_release(source);
        }
    }
}

/// obs_enum_all_sources passing over a source without a reference left.
unsafe extern "C" fn skips_dying(enum_proc: EnumProc, param: *mut c_void) {
    let enum_proc = enum_proc.unwrap();
    // SAFETY: as above.
    unsafe {
        obs_enum_sources_lock();
        let mut entry = source_registry_ops::at(Place::default());
        while let Some((place, source)) = entry {
            let s = obs_enum_sources_get_ref(source);
            if !s.is_null() {
                obs_enum_sources_release(s);
                if !enum_proc(param, source) {
                    break;
                }
            }
            entry = source_registry_ops::at(place.past());
        }
        obs_enum_sources_unlock();
    }
}

/// Every named canvas, read before any callback.
fn canvas_list() -> Vec<*mut c_void> {
    let mut place = Place::default();
    core::iter::from_fn(|| {
        let (at, canvas) = source_registry_ops::canvas_at(place)?;
        place = at.past();
        Some(canvas)
    })
    .collect()
}

/// obs_enum_canvases calling back without the mutex.
unsafe extern "C" fn canvases_without_the_lock(enum_proc: EnumProc, param: *mut c_void) {
    let enum_proc = enum_proc.unwrap();
    // SAFETY: as above.
    unsafe {
        obs_enum_sources_canvases_lock();
        let canvases = canvas_list();
        obs_enum_sources_canvases_unlock();
        let _ = canvases.into_iter().all(|canvas| enum_proc(param, canvas));
    }
}

/// obs_enum_canvases going on to a canvas that left the table.
unsafe extern "C" fn reads_every_canvas_first(enum_proc: EnumProc, param: *mut c_void) {
    let enum_proc = enum_proc.unwrap();
    // SAFETY: as above.
    unsafe {
        obs_enum_sources_canvases_lock();
        let _ = canvas_list()
            .into_iter()
            .all(|canvas| enum_proc(param, canvas));
        obs_enum_sources_canvases_unlock();
    }
}

/// obs_canvas_enum_scenes on the core's uuid table.
unsafe extern "C" fn wrong_table(_canvas: *mut c_void, enum_proc: EnumProc, param: *mut c_void) {
    // SAFETY: as the shim.
    unsafe { obs_enum_all_sources(enum_proc, param) }
}

#[test]
fn mutants_are_caught() {
    let mutant = |f: fn(&mut Candidates)| {
        let mut c = SHIMS;
        f(&mut c);
        c
    };
    let every = mutant(|c| c.sources = every_source);
    assert_ne!(probe_with(&every, &POPULATED, SOURCES, NONE), 0);
    // Alone, that walk is right: a table of inputs has nothing to skip.
    assert_eq!(probe_with(&every, &[0, DEAD, 0], SOURCES, NONE), 0);
    let locked = mutant(|c| c.sources = calls_under_the_lock);
    assert_ne!(probe_with(&locked, &[0], SOURCES, NONE), 0);
    let alive = mutant(|c| c.all = skips_dying);
    assert_ne!(probe_with(&alive, &[0, DEAD, 0], ALL, NONE), 0);
    let unlocked = mutant(|c| c.canvases = canvases_without_the_lock);
    assert_ne!(probe_with(&unlocked, &[0, 0], CANVASES, NONE), 0);
    let ahead = mutant(|c| c.canvases = reads_every_canvas_first);
    assert_eq!(probe_with(&ahead, &[0, 0, 0], CANVASES, NONE), 0);
    let kill = Actions {
        kill_next_at: 0,
        ..NONE
    };
    assert_ne!(probe_with(&ahead, &[0, 0, 0], CANVASES, kill), 0);
    let wrong = mutant(|c| c.scenes = wrong_table);
    assert_ne!(probe_with(&wrong, &[SCENE, SCENE], SCENES, NONE), 0);
    // The shims themselves match on the same cases.
    assert_eq!(probe(&POPULATED, SOURCES, NONE), 0);
    assert_eq!(
        probe(
            &[0, 0, 0],
            ALL,
            Actions {
                unlink_at: 1,
                ..NONE
            }
        ),
        0
    );
    assert_eq!(probe(&[0, 0], CANVASES, NONE), 0);
    assert_eq!(probe(&[SCENE, SCENE], SCENES, NONE), 0);
}

fn actions() -> impl Strategy<Value = Actions> {
    let at = || prop_oneof![1 => Just(NEVER), 3 => 0..POOL as u8];
    (at(), at(), at()).prop_map(|(stop_after, unlink_at, kill_next_at)| Actions {
        stop_after,
        unlink_at,
        kill_next_at,
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_walk_matches_original_c(
        flags in proptest::collection::vec(0..0x20_u8, 0..=POOL),
        walk in 0..4_u8,
        actions in actions(),
    ) {
        prop_assert_eq!(probe(&flags, walk, actions), 0);
    }
}
