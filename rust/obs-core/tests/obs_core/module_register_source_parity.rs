//! Tier 3: the Rust `obs_register_source_s` matches the original C
//! (`libobs/obs-module-register-source.c.h`, #6343).
//!
//! `oracle/module_register_source.c` runs the original function and the
//! Rust shim (through the real adapters of
//! `obs-module-register-source-fields.c.h`) on the same fixture: a real
//! core's input, filter, transition and source type lists, a real loading
//! module, `get_source_info2()`, `blog()` and `bstrdup()` recorded in one
//! trace, and the caller's `free_type_data`. It compares the trace (every
//! lookup with its id and version, every log line as formatted, every
//! duplication, then the loading module's ids and each list's ids and
//! unversioned ids in order), the pushed types byte for byte (their ids as
//! strings), the list lengths and the frees.
//!
//! The fixture is process-wide, so the probes take one lock.
//!
//! Reminder: the mutation check (break the core, see this file fail) is done
//! once per port, not on every change.

use core::ffi::{CStr, c_char, c_int, c_uint, c_ulonglong, c_void};
use std::sync::{Mutex, MutexGuard};

use obs_core::ffi::module_register_source::{Calls, register_source_with};
use proptest::prelude::*;

const ID_MAX: usize = 32;
const TRACE_MAX: usize = 4096;
const INFO_SLACK: u64 = 64;

const GET_NAME: u32 = 1 << 0;
const GET_WIDTH: u32 = 1 << 1;
const GET_HEIGHT: u32 = 1 << 2;
const AUDIO_RENDER: u32 = 1 << 3;
const ALL: u32 = (1 << 8) - 1;
const SIZED: u32 = GET_NAME | GET_WIDTH | GET_HEIGHT;

const INPUT: u32 = 0;
const FILTER: u32 = 1;
const TRANSITION: u32 = 2;
const SCENE: u32 = 3;

const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ASYNC: u32 = 1 << 2;
const CUSTOM_DRAW: u32 = 1 << 3;
const INTERACTION: u32 = 1 << 5;
const COMPOSITE: u32 = 1 << 6;
const DO_NOT_DUPLICATE: u32 = 1 << 7;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    preregistered: u8,
    duplicate: u8,
    loading: u8,
    has_type_data: u8,
    has_free: u8,
    _pad: [u8; 3],
    source_type: u32,
    flags: u32,
    callbacks: u32,
    version: u32,
    pre_version: u32,
    _pad2: u32,
    size: u64,
    id: [c_char; ID_MAX],
}

#[repr(C)]
struct Outcome {
    trace: [c_char; TRACE_MAX],
    inputs: u64,
    filters: u64,
    transitions: u64,
    sources: u64,
    module_sources: u64,
    freed: u32,
    pushed_same: u32,
}

impl Outcome {
    fn new() -> Box<Self> {
        Box::new(Self {
            trace: [0; TRACE_MAX],
            inputs: 0,
            filters: 0,
            transitions: 0,
            sources: 0,
            module_sources: 0,
            freed: 0,
            pushed_same: 0,
        })
    }

    fn trace(&self) -> String {
        // SAFETY: the fixture NUL-terminates the trace within its buffer.
        unsafe { CStr::from_ptr(self.trace.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }

    fn counts(&self) -> [u64; 6] {
        [
            self.inputs,
            self.filters,
            self.transitions,
            self.sources,
            self.module_sources,
            u64::from(self.freed),
        ]
    }
}

type Candidate = unsafe extern "C" fn(info: *const c_void, size: usize);

unsafe extern "C" {
    fn oracle_module_register_source_probe(
        candidate: Candidate,
        case: *const Case,
        original: *mut Outcome,
        candidate_out: *mut Outcome,
    ) -> u32;
    fn oracle_module_register_source_info_size() -> usize;
    fn oracle_module_register_source_blog(level: c_int, format: *const c_char, ...);
}

/// The fixture's `blog()`, as the C side's is.
enum Recorder {}

// SAFETY: each call passes the arguments its format names.
unsafe impl Calls for Recorder {
    unsafe fn log_id(level: c_int, format: &'static CStr, id: *const c_char) {
        // SAFETY: one `%s`, given the id.
        unsafe { oracle_module_register_source_blog(level, format.as_ptr(), id) }
    }

    fn log_uint(level: c_int, format: &'static CStr, value: c_uint) {
        // SAFETY: one `%u`.
        unsafe { oracle_module_register_source_blog(level, format.as_ptr(), value) }
    }

    fn log_sizes(level: c_int, format: &'static CStr, size: c_ulonglong, supported: c_ulonglong) {
        // SAFETY: two `%llu`.
        unsafe { oracle_module_register_source_blog(level, format.as_ptr(), size, supported) }
    }
}

unsafe extern "C" fn rust_side(info: *const c_void, size: usize) {
    // SAFETY: the fixture passes a readable structure at least `size` long.
    unsafe { register_source_with::<Recorder>(info, size) }
}

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn info_size() -> u64 {
    // SAFETY: takes nothing.
    unsafe { oracle_module_register_source_info_size() as u64 }
}

fn text<const N: usize>(s: &[u8]) -> [c_char; N] {
    let mut out = [0 as c_char; N];
    for (dst, src) in out.iter_mut().take(N - 1).zip(s) {
        *dst = *src as c_char;
    }
    out
}

fn case(source_type: u32, flags: u32, callbacks: u32, size: u64) -> Case {
    Case {
        preregistered: 1,
        duplicate: 0,
        loading: 1,
        has_type_data: 1,
        has_free: 1,
        _pad: [0; 3],
        source_type,
        flags,
        callbacks,
        version: 0,
        pre_version: 0,
        _pad2: 0,
        size,
        id: text(b"test_source"),
    }
}

/// Probe one case; returns the original's trace.
fn check(c: &Case) -> String {
    let _guard = lock();
    let mut original = Outcome::new();
    let mut rust = Outcome::new();
    // SAFETY: the case and outcomes are live; the candidate has the C's
    // signature.
    let code =
        unsafe { oracle_module_register_source_probe(rust_side, c, &mut *original, &mut *rust) };
    assert_eq!(
        code,
        0,
        "{c:?}\n--- C ---\n{}\n--- Rust ---\n{}\npushed same: {} counts {:?}/{:?}",
        original.trace(),
        rust.trace(),
        original.pushed_same,
        original.counts(),
        rust.counts(),
    );
    original.trace()
}

/// Flag sets that reach each rule for each type.
const FLAG_SETS: [u32; 10] = [
    0,
    VIDEO,
    AUDIO,
    VIDEO | AUDIO,
    VIDEO | ASYNC,
    VIDEO | AUDIO | ASYNC | CUSTOM_DRAW,
    COMPOSITE,
    COMPOSITE | AUDIO,
    COMPOSITE | ASYNC | VIDEO,
    VIDEO | INTERACTION | DO_NOT_DUPLICATE | (1 << 10) | (1 << 20),
];

#[test]
fn registration_outcomes_match_the_original() {
    let full = info_size();
    // Accepted: each type on its own list.
    let trace = check(&case(INPUT, VIDEO, SIZED, full));
    assert!(
        trace.contains("D:test_source\nM=id\nI:test_source|test_source\n"),
        "{trace}"
    );
    let trace = check(&case(FILTER, AUDIO, GET_NAME, full));
    assert!(trace.contains("F:test_source|"), "{trace}");
    let trace = check(&case(TRANSITION, 0, ALL, full));
    assert!(trace.contains("get_width ignored"), "{trace}");
    assert!(trace.contains("T:test_source|"), "{trace}");
    let trace = check(&case(SCENE, COMPOSITE, GET_NAME | AUDIO_RENDER, full));
    assert!(trace.contains("S:test_source|"), "{trace}");

    // Every type and flag set against every callback set the rules read.
    for source_type in [INPUT, FILTER, TRANSITION, SCENE, 4, 0x8000_0000, u32::MAX] {
        for flags in FLAG_SETS {
            for callbacks in 0..16 {
                check(&case(source_type, flags, callbacks, full));
            }
        }
    }

    // Each refusal, with and without type data to free.
    for (source_type, flags, callbacks) in [
        (7, VIDEO, SIZED),
        (INPUT, VIDEO | COMPOSITE | AUDIO, ALL),
        (INPUT, VIDEO | COMPOSITE | ASYNC, ALL),
        (INPUT, VIDEO, 0),
        (INPUT, VIDEO, GET_NAME),
        (INPUT, VIDEO, GET_NAME | GET_WIDTH),
        (SCENE, COMPOSITE, GET_NAME),
    ] {
        for (has_type_data, has_free) in [(1, 1), (1, 0), (0, 1), (0, 0)] {
            let mut c = case(source_type, flags, callbacks, full);
            c.has_type_data = has_type_data;
            c.has_free = has_free;
            let trace = check(&c);
            assert!(
                trace.contains("L100:") || trace.contains("L200:"),
                "{trace}"
            );
        }
    }

    // Duplicates: the same (id, version) is refused; another version is not.
    for (version, pre_version) in [(0, 0), (2, 2), (2, 0), (0, 2), (u32::MAX, u32::MAX)] {
        let mut c = case(INPUT, VIDEO, SIZED, full);
        c.preregistered = 2;
        c.duplicate = 1;
        c.version = version;
        c.pre_version = pre_version;
        let trace = check(&c);
        assert_eq!(
            trace.contains("already exists!"),
            version == pre_version,
            "{trace}"
        );
    }

    // Versions name the pushed type, printed as an int.
    for version in [1, 2, 0x7fff_ffff, 0x8000_0000, u32::MAX] {
        let mut c = case(FILTER, VIDEO, GET_NAME, full);
        c.version = version;
        check(&c);
    }

    // No loading module, and empty lists.
    let mut c = case(INPUT, VIDEO, SIZED, full);
    c.loading = 0;
    c.preregistered = 0;
    check(&c);
}

#[test]
fn every_size_matches_the_original() {
    let full = info_size();
    for size in 0..=full + INFO_SLACK {
        for (source_type, flags, version) in [
            (INPUT, VIDEO, 0),
            (INPUT, VIDEO | ASYNC | AUDIO, 3),
            (FILTER, AUDIO, 1),
            (TRANSITION, 0, 2),
            (SCENE, VIDEO | COMPOSITE, 0),
        ] {
            let mut c = case(source_type, flags, ALL, size);
            c.version = version;
            c.pre_version = version;
            check(&c);
            c.duplicate = 1;
            check(&c);
        }
    }
    let trace = check(&case(INPUT, VIDEO, ALL, full + 8));
    assert!(
        trace.contains("which is more than libobs currently supports"),
        "{trace}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[test]
    fn random_registrations_match_the_original(
        preregistered in 0u8..4,
        duplicate in any::<bool>(),
        loading in any::<bool>(),
        has_type_data in any::<bool>(),
        has_free in any::<bool>(),
        source_type in prop_oneof![0u32..4, any::<u32>()],
        flags in prop_oneof![0u32..(1 << 11), any::<u32>()],
        callbacks in prop_oneof![0u32..=ALL, (0u32..=ALL).prop_map(|c| c | SIZED | AUDIO_RENDER)],
        version in prop_oneof![Just(0u32), 0u32..4, any::<u32>()],
        pre_version in 0u32..4,
        size_pick in 0u8..4,
        size_any in 0u64..1024,
    ) {
        let full = info_size();
        let size = match size_pick {
            0 => full,
            1 => size_any % (full + 1),
            2 => full + 1 + size_any % INFO_SLACK,
            _ => size_any % (full + INFO_SLACK + 1),
        };
        let mut c = case(source_type, flags, callbacks, size);
        c.preregistered = preregistered;
        c.duplicate = u8::from(duplicate);
        c.loading = u8::from(loading);
        c.has_type_data = u8::from(has_type_data);
        c.has_free = u8::from(has_free);
        c.version = version;
        c.pre_version = pre_version;
        check(&c);
    }
}
