//! Tier 3: the six exported context lookups of the original extracted
//! `obs-context-lookup.c.h` (with verbatim `libobs/obs-context-name-lookup.h`)
//! versus the Rust shims, on one recording real-header `obs_core` fixture
//! (`oracle/context_lookup.c`), through the real-named private adapters of
//! `libobs/obs-context-lookup-fields.c.h`.
//!
//! The fixture is the core's real tables: `obs->data.sources` and
//! `obs->data.canvases` as uthash tables keyed on `context.uuid`, the
//! `public_sources` and `named_canvases` name tables, and a real main canvas
//! with its own `sources` list and `sources_mutex`. It holds six sources (a
//! private transition, the main canvas's scene, a public input, a private
//! input in the public list, a dying transition and a second public "scene")
//! and two canvases (main and second); each name table is built as uthash or
//! as a linear list per case, can be left empty, and the public list can be
//! omitted so the main-canvas fallback runs.
//!
//! Compared: the lock/unlock and `obs_*_get_ref` trace with mutex and pool
//! entry, unlocked-read (`X`), unbalanced-unlock (`R`) and wrong-pool (`?`)
//! markers, returned pointer identity (tag), final reference counts,
//! unchanged table heads, and every mutex released.
//!
//! Excluded: uninitialized core, NULL query name on a non-empty name list
//! (original C `strcmp`/`HASH_FIND_STR` UB) and NULL canvas for
//! `obs_canvas_get_source_by_name()` (original C takes the address of a NULL
//! canvas's mutex) — the Rust shims refuse both, which the Tier 1 cases cover.
//! Dead listed contexts and concurrent mutations are also out. No intentional
//! differences.
use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use std::ffi::CString;

use super::source_registry_ops;
use obs_core::ffi::context_lookup::{
    obs_canvas_get_source_by_name, obs_get_canvas_by_name, obs_get_canvas_by_uuid,
    obs_get_source_by_name, obs_get_source_by_uuid, obs_get_transition_by_name,
};
use proptest::prelude::*;

/// The oracle's `struct obs_source` seed order, which fixes every pool tag
/// (source `i` is `1 + i`) and the UUID table's insertion order.
const SOURCES: [&str; 6] = [
    "00000000-0000-0000-0000-00000000000a", // private transition "fade"
    "00000000-0000-0000-0000-00000000000b", // "scene", on the main canvas
    "00000000-0000-0000-0000-00000000000c", // "input", public
    "00000000-0000-0000-0000-00000000000d", // "hidden", private, public list
    "00000000-0000-0000-0000-00000000000e", // dying transition "dying"
    "00000000-0000-0000-0000-00000000000f", // "scene", public
];
const CANVASES: [&str; 2] = [
    "00000000-0000-0000-0000-0000000000c1", // "main", the fixture's main canvas
    "00000000-0000-0000-0000-0000000000c2", // "second"
];

const SOURCE_UUID: u8 = 0;
const CANVAS_UUID: u8 = 1;
const SOURCE_NAME: u8 = 2;
const CANVAS_NAME: u8 = 3;
const CANVAS_SOURCE_NAME: u8 = 4;
const TRANSITION_NAME: u8 = 5;

type Candidate = unsafe extern "C" fn(u32, *mut c_void, *const c_char) -> *mut c_void;

#[repr(C)]
struct Case {
    kind: u8,
    hash_tables: u8,
    omit_public: u8,
    empty: u8,
    query: *const c_char,
    /// Bit 0: the "fade" transition's name is NULL, bit 1: the "dying" one's
    /// (#6964).
    unnamed: u8,
}

unsafe extern "C" {
    fn oracle_context_lookup_probe(candidate: Candidate, case: *const Case) -> u32;
    fn oracle_context_lookup_original(case: *const Case, trace: *mut c_char, size: usize) -> u32;
    fn oracle_context_lookup_adapters() -> u32;
}

/// The Rust shims behind the oracle's candidate signature.
unsafe extern "C" fn shim(kind: u32, canvas: *mut c_void, query: *const c_char) -> *mut c_void {
    match kind {
        id if id == u32::from(SOURCE_UUID) => {
            // SAFETY: forwards the oracle's caller contract.
            unsafe { obs_get_source_by_uuid(query) }
        }
        id if id == u32::from(CANVAS_UUID) => {
            // SAFETY: as above.
            unsafe { obs_get_canvas_by_uuid(query) }
        }
        id if id == u32::from(SOURCE_NAME) => {
            // SAFETY: as above.
            unsafe { obs_get_source_by_name(query) }
        }
        id if id == u32::from(CANVAS_NAME) => {
            // SAFETY: as above.
            unsafe { obs_get_canvas_by_name(query) }
        }
        id if id == u32::from(CANVAS_SOURCE_NAME) => {
            // SAFETY: as above; the oracle lends the fixture's main canvas.
            unsafe { obs_canvas_get_source_by_name(canvas, query) }
        }
        id if id == u32::from(TRANSITION_NAME) => {
            // SAFETY: as above.
            unsafe { obs_get_transition_by_name(query) }
        }
        _ => ptr::null_mut(),
    }
}

/// `case` with a `query`, keeping the C string alive for the call.
fn with_case<R>(
    kind: u8,
    hash_tables: u8,
    omit_public: bool,
    empty: bool,
    query: Option<&str>,
    f: impl FnOnce(&Case) -> R,
) -> R {
    let query = query.map(|text| CString::new(text).unwrap());
    let case = Case {
        kind,
        hash_tables,
        omit_public: u8::from(omit_public),
        empty: u8::from(empty),
        query: query.as_ref().map_or(ptr::null(), |text| text.as_ptr()),
        unnamed: 0,
    };
    f(&case)
}

/// A transition lookup for `query` with the transitions `unnamed` names
/// (bit 0 "fade", bit 1 "dying") stored as NULL: the C original's result tag
/// and the probe's difference from the Rust shim.
fn unnamed_transition(unnamed: u8, query: &str) -> (u32, u32) {
    source_registry_ops::install();
    let query = CString::new(query).unwrap();
    let case = Case {
        kind: TRANSITION_NAME,
        hash_tables: 0,
        omit_public: 0,
        empty: 0,
        query: query.as_ptr(),
        unnamed,
    };
    let mut trace = [0 as c_char; 256];
    // SAFETY: the query outlives both calls, the trace buffer is writable for
    // its length, and the oracle owns its fixture.
    unsafe {
        (
            oracle_context_lookup_original(&case, trace.as_mut_ptr(), trace.len()),
            oracle_context_lookup_probe(shim, &case),
        )
    }
}

/// A private transition created without a name keeps a NULL name (#6964):
/// the walk never matches it and goes on past it, in the C original and the
/// Rust shim alike.
#[test]
fn an_unnamed_transition_never_matches() {
    for unnamed in 1u8..=3 {
        for query in ["fade", "dying", "scene", "absent", ""] {
            let (tag, diff) = unnamed_transition(unnamed, query);
            assert_eq!(diff, 0, "unnamed {unnamed:b} query {query:?}");
            // Only a named, live "fade" is found (pool tag 1).
            let found = u32::from(query == "fade" && unnamed & 1 == 0);
            assert_eq!(tag, found, "unnamed {unnamed:b} query {query:?}");
        }
    }
}

fn probe_with(
    candidate: Candidate,
    kind: u8,
    hash_tables: u8,
    omit_public: bool,
    empty: bool,
    query: Option<&str>,
) -> u32 {
    source_registry_ops::install();
    // The public sources, the named canvases and a canvas's sources are never a
    // linear list in a real core, and their registries (#7702) answer as a hash table does.
    let hash_tables = match kind {
        SOURCE_NAME => hash_tables | 0b011,
        CANVAS_SOURCE_NAME => hash_tables | 0b010,
        CANVAS_NAME => hash_tables | 0b100,
        _ => hash_tables,
    };
    with_case(kind, hash_tables, omit_public, empty, query, |case| {
        // SAFETY: the query outlives the call and the oracle owns its fixture.
        unsafe { oracle_context_lookup_probe(candidate, case) }
    })
}

fn probe(kind: u8, hash_tables: u8, omit_public: bool, empty: bool, query: Option<&str>) -> u32 {
    probe_with(shim, kind, hash_tables, omit_public, empty, query)
}

fn original(
    kind: u8,
    hash_tables: u8,
    omit_public: bool,
    empty: bool,
    query: Option<&str>,
) -> (u32, String) {
    with_case(kind, hash_tables, omit_public, empty, query, |case| {
        let mut trace = [0 as c_char; 256];
        // SAFETY: the trace buffer is writable for its length and the oracle
        // NUL-terminates it; the query outlives the call.
        let tag = unsafe { oracle_context_lookup_original(case, trace.as_mut_ptr(), trace.len()) };
        // SAFETY: NUL-terminated by the oracle.
        let text = unsafe { CStr::from_ptr(trace.as_ptr()) }
            .to_str()
            .unwrap()
            .to_owned();
        (tag, text)
    })
}

#[test]
fn real_adapters_read_the_real_fields() {
    // SAFETY: the oracle owns and disarms its own fixture.
    let failed_step = unsafe { oracle_context_lookup_adapters() };
    assert_eq!(
        failed_step, 0,
        "adapter check {failed_step} read the wrong field"
    );
}

#[test]
fn original_c_is_the_characterized_lookup() {
    // A UUID hit: sources_mutex, one live reference, the context returned.
    assert_eq!(
        original(SOURCE_UUID, 0, false, false, Some(SOURCES[0])),
        (1, "L0gsa+U0".to_owned())
    );

    // A 36-byte UUID that is not in the table: locked, looked up, missed.
    let miss = "00000000-0000-0000-0000-0000000000ff";
    assert_eq!(
        original(SOURCE_UUID, 0, false, false, Some(miss)),
        (0, "L0U0".to_owned())
    );

    // The length rule refuses anything but UUID_STR_LENGTH before the table.
    for length in [0usize, 31, 32, 33, 35, 37] {
        let query = &SOURCES[0][..length.min(SOURCES[0].len())];
        let query = format!("{query:0<length$}");
        assert_eq!(
            original(SOURCE_UUID, 0, false, false, Some(&query)),
            (0, String::new()),
            "a {length}-byte UUID reaches no table"
        );
    }

    // A transition whose last reference is going away still matches, but the
    // addref refuses it and the UUID path returns that NULL (#6486), where it
    // used to hand the dying source out without a reference.
    assert_eq!(
        original(SOURCE_UUID, 0, false, false, Some(SOURCES[4])),
        (0, "L0gse-U0".to_owned())
    );
    assert_eq!(
        probe(SOURCE_UUID, 0, false, false, Some(SOURCES[4])),
        0,
        "the Rust UUID lookup of a dying source diverged from the C"
    );

    // The transition walk assigns the addref result back, so a dying match is
    // NULL while the trace still shows the promotion attempt.
    assert_eq!(
        original(TRANSITION_NAME, 0, false, false, Some("dying")),
        (0, "L0gse-U0".to_owned())
    );

    // The linear name walk skips the private entry of a public list, then the
    // public miss falls back to the main canvas's own list.
    assert_eq!(
        original(SOURCE_NAME, 0, false, false, Some("hidden")),
        (0, "L0U0L2U2".to_owned())
    );

    // The hash path of the same list ignores the privacy flag.
    assert_eq!(
        original(SOURCE_NAME, 1, false, false, Some("hidden")),
        (4, "L0gsd+U0".to_owned())
    );
}

#[test]
fn uuid_lookup_matches_original_c_for_every_length() {
    // The whole length rule, including the 32-byte prefix of a stored key, a
    // 36-byte key and every longer string, which must not match on its prefix.
    for length in 0..=64 {
        let query: String = SOURCES[0]
            .chars()
            .chain("0123456789abcdefghijklmnopqrstuvwxyz".chars())
            .take(length)
            .collect();
        let diff = probe(SOURCE_UUID, 0, false, false, Some(&query));
        assert_eq!(diff, 0, "a {length}-byte UUID diverged: {query:?}");
    }

    // The stored key itself still hits at its own length.
    assert_eq!(probe(SOURCE_UUID, 0, false, false, Some(SOURCES[0])), 0);

    // Every one of the 36 bytes is significant: a query that differs in any
    // single byte is a miss on both sides.
    let key = SOURCES[0].as_bytes();
    for index in 0..key.len() {
        let mut query = key.to_vec();
        query[index] = if query[index] == b'0' { b'1' } else { b'0' };
        let query = CString::new(query).unwrap();
        let query = query.to_str().unwrap();
        assert_eq!(
            probe(SOURCE_UUID, 0, false, false, Some(query)),
            0,
            "byte {index} is not significant"
        );
        let (tag, trace) = original(SOURCE_UUID, 0, false, false, Some(query));
        assert_eq!(
            (tag, trace.as_str()),
            (0, "L0U0"),
            "byte {index} matches in C"
        );
    }

    // A 32-byte prefix of the key is not a key: the C refuses it before any
    // table read (empty trace), and the Rust does the same.
    assert_eq!(
        original(SOURCE_UUID, 0, false, false, Some(&SOURCES[0][..32])),
        (0, String::new())
    );
    assert_eq!(
        probe(SOURCE_UUID, 0, false, false, Some(&SOURCES[0][..32])),
        0
    );

    // NULL, the canvas table and an empty fixture.
    assert_eq!(probe(SOURCE_UUID, 0, false, false, None), 0);
    assert_eq!(probe(CANVAS_UUID, 0, false, false, Some(CANVASES[1])), 0);
    assert_eq!(probe(CANVAS_UUID, 0, false, false, Some(SOURCES[0])), 0);
    assert_eq!(probe(SOURCE_UUID, 0, false, true, Some(SOURCES[0])), 0);
    assert_eq!(probe(CANVAS_UUID, 0, false, true, Some(CANVASES[0])), 0);
}

#[test]
fn name_lookups_match_original_c() {
    let cases = [
        // Public hit, uthash and linear.
        (SOURCE_NAME, 0, false, "scene"),
        (SOURCE_NAME, 1, false, "scene"),
        (SOURCE_NAME, 0, false, "input"),
        (SOURCE_NAME, 1, false, "input"),
        // The private entry is visible to the hash path only.
        (SOURCE_NAME, 0, false, "hidden"),
        (SOURCE_NAME, 1, false, "hidden"),
        // The main-canvas fallback when the public list has nothing.
        (SOURCE_NAME, 0b010, true, "scene"),
        (SOURCE_NAME, 0, true, "scene"),
        (SOURCE_NAME, 0, true, "input"),
        // Misses and case sensitivity.
        (SOURCE_NAME, 0, false, "absent"),
        (SOURCE_NAME, 1, false, "absent"),
        (SOURCE_NAME, 0, false, "Scene"),
        (SOURCE_NAME, 1, false, "SCENE"),
        (SOURCE_NAME, 0, false, ""),
        // Canvases, uthash and linear.
        (CANVAS_NAME, 0b100, false, "main"),
        (CANVAS_NAME, 0, false, "main"),
        (CANVAS_NAME, 0b100, false, "second"),
        (CANVAS_NAME, 0, false, "second"),
        (CANVAS_NAME, 0b100, false, "absent"),
        (CANVAS_NAME, 0, false, "input"),
        // The main canvas's own source list.
        (CANVAS_SOURCE_NAME, 0b010, false, "scene"),
        (CANVAS_SOURCE_NAME, 0, false, "scene"),
        (CANVAS_SOURCE_NAME, 0b010, false, "input"),
        (CANVAS_SOURCE_NAME, 0, false, "absent"),
        // Transitions live only in the UUID table.
        (TRANSITION_NAME, 0, false, "fade"),
        (TRANSITION_NAME, 0, false, "dying"),
        (TRANSITION_NAME, 0, false, "scene"),
        (TRANSITION_NAME, 0, false, "absent"),
        (TRANSITION_NAME, 0, false, ""),
    ];

    for (kind, hash_tables, omit_public, query) in cases {
        assert_eq!(
            probe(kind, hash_tables, omit_public, false, Some(query)),
            0,
            "kind {kind} hash {hash_tables:b} omit {omit_public} query {query:?}"
        );
    }

    // Every name lookup on an empty fixture: only its own table's lock, the
    // miss, the unlock; the source lookup also makes its main-canvas fallback.
    let empty = [
        (SOURCE_NAME, "L0U0L2U2"),
        (CANVAS_NAME, "L1U1"),
        (CANVAS_SOURCE_NAME, "L2U2"),
        (TRANSITION_NAME, "L0U0"),
    ];
    for (kind, trace) in empty {
        assert_eq!(
            original(kind, 0, true, true, Some("scene")),
            (0, trace.to_owned())
        );
        assert_eq!(probe(kind, 0, true, true, Some("scene")), 0);
    }

    // The transition walk skips every source that is not a transition.
    assert_eq!(
        original(TRANSITION_NAME, 0, false, false, Some("input")),
        (0, "L0U0".to_owned())
    );
}

#[test]
fn parity_probe_rejects_shim_mutants() {
    // A UUID hit the mutants must break.
    let hit = Some(SOURCES[0]);
    assert_eq!(probe_with(shim, SOURCE_UUID, 0, false, false, hit), 0);
    // Taking a mutant's address is safe; the oracle calls it.
    assert_ne!(
        probe_with(mutant_no_lock, SOURCE_UUID, 0, false, false, hit),
        0,
        "a lookup outside the table lock"
    );
    assert_ne!(
        probe_with(mutant_no_addref, SOURCE_UUID, 0, false, false, hit),
        0,
        "a hit without the reference"
    );
    assert_ne!(
        probe_with(mutant_wrong_table, SOURCE_UUID, 0, false, false, hit),
        0,
        "the canvas mutex instead of the source mutex"
    );
    assert_ne!(
        probe_with(mutant_always_null, SOURCE_UUID, 0, false, false, hit),
        0,
        "a hit dropped to NULL"
    );
    assert_ne!(
        probe_with(
            mutant_case_insensitive,
            SOURCE_NAME,
            0,
            false,
            false,
            Some("scene")
        ),
        0,
        "a name compared case-insensitively"
    );
}

/// Any kind other than the source UUID lookup is the real shim.
unsafe extern "C" fn mutant_no_lock(
    kind: u32,
    canvas: *mut c_void,
    query: *const c_char,
) -> *mut c_void {
    if kind != u32::from(SOURCE_UUID) {
        // SAFETY: forwards the oracle's caller contract.
        return unsafe { shim(kind, canvas, query) };
    }
    let found = source_registry_ops::by_uuid(query);
    if found.is_null() {
        return found;
    }
    // SAFETY: a listed context of the source table.
    unsafe { obs_context_lookup_addref_safe(0, found) }
}

/// Locks and looks up, but never takes the reference.
unsafe extern "C" fn mutant_no_addref(
    kind: u32,
    canvas: *mut c_void,
    query: *const c_char,
) -> *mut c_void {
    if kind != u32::from(SOURCE_UUID) {
        // SAFETY: forwards the oracle's caller contract.
        return unsafe { shim(kind, canvas, query) };
    }
    // SAFETY: the fixture is armed and the adapters take the same pointers.
    unsafe {
        obs_context_lookup_lock(0, ptr::null_mut());
        let found = source_registry_ops::by_uuid(query);
        obs_context_lookup_unlock(0, ptr::null_mut());
        found
    }
}

/// The source table under the canvas mutex.
unsafe extern "C" fn mutant_wrong_table(
    kind: u32,
    canvas: *mut c_void,
    query: *const c_char,
) -> *mut c_void {
    if kind != u32::from(SOURCE_UUID) {
        // SAFETY: forwards the oracle's caller contract.
        return unsafe { shim(kind, canvas, query) };
    }
    // SAFETY: the fixture is armed and the adapters take the same pointers.
    unsafe {
        obs_context_lookup_lock(1, ptr::null_mut());
        let mut found = source_registry_ops::by_uuid(query);
        if !found.is_null() {
            found = obs_context_lookup_addref_safe(0, found);
        }
        obs_context_lookup_unlock(1, ptr::null_mut());
        found
    }
}

/// A lookup that never returns a match.
unsafe extern "C" fn mutant_always_null(
    _kind: u32,
    _canvas: *mut c_void,
    _query: *const c_char,
) -> *mut c_void {
    ptr::null_mut()
}

/// The source name lookup with the query uppercased.
unsafe extern "C" fn mutant_case_insensitive(
    kind: u32,
    canvas: *mut c_void,
    query: *const c_char,
) -> *mut c_void {
    if kind != u32::from(SOURCE_NAME) {
        // SAFETY: forwards the oracle's caller contract.
        return unsafe { shim(kind, canvas, query) };
    }
    // SAFETY: the oracle passes a NUL-terminated query.
    let text = unsafe { CStr::from_ptr(query) }
        .to_bytes()
        .to_ascii_uppercase();
    let text = CString::new(text).unwrap();
    // SAFETY: `text` outlives the call.
    unsafe { obs_get_source_by_name(text.as_ptr()) }
}

#[repr(C)]
struct Shared {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn oracle_context_lookup_shared_new(registry: bool) -> *mut Shared;
    fn oracle_context_lookup_shared_select(shared: *mut Shared);
    fn oracle_context_lookup_shared_release(shared: *mut Shared) -> bool;
    fn oracle_context_lookup_shared_remove(shared: *mut Shared);
    fn oracle_context_lookup_shared_free(shared: *mut Shared);
    fn oracle_context_lookup_shared_find(by_name: bool, reverted: bool) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Library {
    C,
    /// The C with the fix of #6486 reverted.
    Reverted,
    Rust,
}

/// Look the shared source up on this thread; whether one came back.
fn shared_find(library: Library, by_name: bool) -> bool {
    // SAFETY: this thread selected a live fixture.
    unsafe {
        match library {
            Library::Rust if by_name => !obs_get_source_by_name(c"shared".as_ptr()).is_null(),
            Library::Rust => {
                !obs_get_source_by_uuid(c"00000000-0000-0000-0000-0000000000aa".as_ptr()).is_null()
            }
            _ => oracle_context_lookup_shared_find(by_name, library == Library::Reverted),
        }
    }
}

/// One thread gives the last reference back and waits in the destroy, before
/// the source leaves its tables. What the other thread's lookup finds then.
fn found_while_dying(library: Library, by_name: bool) -> bool {
    use std::sync::Barrier;
    source_registry_ops::install();
    // SAFETY: freed below, after the threads.
    let shared = unsafe { oracle_context_lookup_shared_new(library == Library::Rust) } as usize;
    let as_shared = |shared: usize| shared as *mut Shared;
    let dying = Barrier::new(2);
    let looked_up = Barrier::new(2);
    // SAFETY: the fixture outlives the scope, and its mutex guards its tables.
    let found = std::thread::scope(|scope| unsafe {
        scope.spawn(|| {
            oracle_context_lookup_shared_select(as_shared(shared));
            assert!(oracle_context_lookup_shared_release(as_shared(shared)));
            dying.wait();
            looked_up.wait();
            oracle_context_lookup_shared_remove(as_shared(shared));
        });
        let lookup = scope.spawn(|| {
            oracle_context_lookup_shared_select(as_shared(shared));
            dying.wait();
            let found = shared_find(library, by_name);
            looked_up.wait();
            found
        });
        lookup.join().unwrap()
    });
    // SAFETY: the last use.
    unsafe { oracle_context_lookup_shared_free(as_shared(shared)) };
    found
}

/// #6486: a lookup between the last release and the removal finds nothing.
#[test]
fn a_dying_source_is_not_found_by_another_thread() {
    for by_name in [false, true] {
        assert!(!found_while_dying(Library::C, by_name), "name {by_name}");
        assert!(!found_while_dying(Library::Rust, by_name), "name {by_name}");
        // The test sees the bug in the C without the fix.
        assert!(found_while_dying(Library::Reverted, by_name));
    }
}

/// The registry is freed with its last source. A walk that a callback emptied
/// goes on to a source that the callback then created.
#[test]
fn a_place_outlives_an_emptied_registry() {
    use obs_core::context_registry::Place;
    source_registry_ops::install();
    // SAFETY: this thread selects the fixture and frees it last.
    unsafe {
        let shared = oracle_context_lookup_shared_new(true);
        for _ in 0..3 {
            let (place, source) = source_registry_ops::at(Place::default()).unwrap();
            source_registry_ops::take(source);
            assert!(source_registry_ops::at(Place::default()).is_none());
            source_registry_ops::add(source, c"new");
            let (new, found) = source_registry_ops::at(place.past()).unwrap();
            assert_eq!(found, source);
            assert!(source_registry_ops::at(new.past()).is_none());
        }
        assert!(oracle_context_lookup_shared_release(shared));
        oracle_context_lookup_shared_remove(shared);
        oracle_context_lookup_shared_free(shared);
    }
}

/// Lookups against the last release and the removal, at any time. Every
/// reference a lookup gives is real, so the source is destroyed once: by the
/// thread that gives the last one back.
#[test]
fn lookups_race_with_the_last_release() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    source_registry_ops::install();
    for round in 0..200 {
        for library in [Library::C, Library::Rust] {
            // SAFETY: freed below, after the threads.
            let shared =
                unsafe { oracle_context_lookup_shared_new(library == Library::Rust) } as usize;
            let destroyed = AtomicUsize::new(0);
            let release = || {
                let shared = shared as *mut Shared;
                // SAFETY: the caller has a reference; the last one removes.
                unsafe {
                    if oracle_context_lookup_shared_release(shared) {
                        destroyed.fetch_add(1, Ordering::Relaxed);
                        oracle_context_lookup_shared_remove(shared);
                    }
                }
            };
            std::thread::scope(|scope| {
                for by_name in [false, true] {
                    let release = &release;
                    scope.spawn(move || {
                        // SAFETY: the fixture outlives the scope.
                        unsafe {
                            oracle_context_lookup_shared_select(shared as *mut Shared);
                        }
                        for _ in 0..20 {
                            if shared_find(library, by_name) {
                                release();
                            }
                        }
                    });
                }
                scope.spawn(|| {
                    // SAFETY: as above.
                    unsafe { oracle_context_lookup_shared_select(shared as *mut Shared) };
                    if round % 2 == 0 {
                        std::thread::yield_now();
                    }
                    release();
                });
            });
            assert_eq!(destroyed.into_inner(), 1, "{library:?}");
            // SAFETY: the last use.
            unsafe { oracle_context_lookup_shared_free(shared as *mut Shared) };
        }
    }
}

unsafe extern "C" {
    fn obs_context_lookup_lock(kind: u32, canvas: *mut c_void);
    fn obs_context_lookup_unlock(kind: u32, canvas: *mut c_void);
    fn obs_context_lookup_addref_safe(kind: u32, context: *mut c_void) -> *mut c_void;
}

proptest! {
    /// Any query, kind and table shape reaches the same trace, pointer and
    /// reference counts as the original C.
    #[test]
    fn any_query_matches_original_c(
        kind in 0u8..6,
        hash_tables in 0u8..8,
        omit_public in any::<bool>(),
        empty in any::<bool>(),
        query in any_query(),
    ) {
        let diff = probe(kind, hash_tables, omit_public, empty, Some(&query));
        prop_assert_eq!(
            diff, 0,
            "kind {} hash {} omit {} empty {} query {:?}",
            kind, hash_tables, omit_public, empty, query
        );
    }
}

fn any_query() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(SOURCES[0].to_owned()),
        Just(SOURCES[3].to_owned()),
        Just(SOURCES[4].to_owned()),
        Just(CANVASES[0].to_owned()),
        Just(CANVASES[1].to_owned()),
        Just("scene".to_owned()),
        Just("input".to_owned()),
        Just("hidden".to_owned()),
        Just("dying".to_owned()),
        Just("main".to_owned()),
        Just(String::new()),
        "[a-z0-9-]{0,40}",
        "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
    ]
}
