//! Tier 3: the Rust `obs_register_output_s` matches the original C
//! (`libobs/obs-module-register-output.c.h`, #6339).
//!
//! `oracle/module_register_output.c` runs the original function and the
//! Rust shim (through the real adapters of
//! `obs-module-register-output-fields.c.h`) on the same fixture: a real
//! core's output type list and protocol list, a real loading module,
//! `find_output()`, `blog()`, `bstrdup()` and the protocol list match
//! recorded in one trace, and the caller's `free_type_data`. It compares the
//! trace (every log line as formatted, every lookup, duplicate and protocol
//! match, then the loading module's ids and the protocol list in order), the
//! pushed types byte for byte, the list lengths and the frees.
//!
//! The fixture is process-wide, so the probes take one lock.
//!
//! Reminder: the mutation check (break the core, see this file fail) is done
//! once per port, not on every change.

use core::ffi::{CStr, c_char, c_int, c_ulonglong, c_void};
use std::sync::{Mutex, MutexGuard};

use obs_core::ffi::module_register_output::{Calls, register_output_with};
use proptest::prelude::*;

const ID_MAX: usize = 32;
const PROTOCOLS_MAX: usize = 64;
const TRACE_MAX: usize = 4096;
const INFO_SLACK: u64 = 64;

const GET_NAME: u32 = 1 << 0;
const CREATE: u32 = 1 << 1;
const DESTROY: u32 = 1 << 2;
const START: u32 = 1 << 3;
const STOP: u32 = 1 << 4;
const PROTOCOLS: u32 = 1 << 5;
const ENCODED_PACKET: u32 = 1 << 6;
const RAW_VIDEO: u32 = 1 << 7;
const RAW_AUDIO: u32 = 1 << 8;
const RAW_AUDIO2: u32 = 1 << 9;
const ALL: u32 = (1 << 12) - 1;
const BASE: u32 = GET_NAME | CREATE | DESTROY | START | STOP;

const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const SERVICE: u32 = 1 << 3;
const MULTI_TRACK: u32 = 1 << 4;
const CAN_PAUSE: u32 = 1 << 5;
const MULTI_TRACK_VIDEO: u32 = 1 << 6;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    preregistered: u8,
    duplicate: u8,
    loading: u8,
    has_type_data: u8,
    has_free: u8,
    preprotocols: u8,
    _pad: [u8; 2],
    flags: u32,
    callbacks: u32,
    size: u64,
    id: [c_char; ID_MAX],
    protocols: [c_char; PROTOCOLS_MAX],
}

#[repr(C)]
struct Outcome {
    trace: [c_char; TRACE_MAX],
    types: u64,
    module_outputs: u64,
    protocols: u64,
    freed: u32,
    pushed_same: u32,
}

impl Outcome {
    fn new() -> Box<Self> {
        Box::new(Self {
            trace: [0; TRACE_MAX],
            types: 0,
            module_outputs: 0,
            protocols: 0,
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
}

type Candidate = unsafe extern "C" fn(info: *const c_void, size: usize);

unsafe extern "C" {
    fn oracle_module_register_output_probe(
        candidate: Candidate,
        case: *const Case,
        original: *mut Outcome,
        candidate_out: *mut Outcome,
    ) -> u32;
    fn oracle_module_register_output_info_size() -> usize;
    fn oracle_module_register_output_blog(level: c_int, format: *const c_char, ...);
}

/// The fixture's `blog()`, as the C side's is.
enum Recorder {}

// SAFETY: each call passes the arguments its format names.
unsafe impl Calls for Recorder {
    fn log(level: c_int, format: &'static CStr) {
        // SAFETY: no conversions.
        unsafe { oracle_module_register_output_blog(level, format.as_ptr()) }
    }

    unsafe fn log_id(level: c_int, format: &'static CStr, id: *const c_char) {
        // SAFETY: one `%s`, given the caller's id.
        unsafe { oracle_module_register_output_blog(level, format.as_ptr(), id) }
    }

    fn log_sizes(level: c_int, format: &'static CStr, size: c_ulonglong, supported: c_ulonglong) {
        // SAFETY: two `%llu`.
        unsafe { oracle_module_register_output_blog(level, format.as_ptr(), size, supported) }
    }
}

unsafe extern "C" fn rust_side(info: *const c_void, size: usize) {
    // SAFETY: the fixture passes a readable structure at least `size` long.
    unsafe { register_output_with::<Recorder>(info, size) }
}

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn info_size() -> u64 {
    // SAFETY: takes nothing.
    unsafe { oracle_module_register_output_info_size() as u64 }
}

fn text<const N: usize>(s: &[u8]) -> [c_char; N] {
    let mut out = [0 as c_char; N];
    for (dst, src) in out.iter_mut().take(N - 1).zip(s) {
        *dst = *src as c_char;
    }
    out
}

fn case(flags: u32, callbacks: u32, size: u64) -> Case {
    Case {
        preregistered: 1,
        duplicate: 0,
        loading: 1,
        has_type_data: 1,
        has_free: 1,
        preprotocols: 1,
        _pad: [0; 2],
        flags,
        callbacks,
        size,
        id: text(b"test_output"),
        protocols: text(b"RTMP;RTMPS;;SRT;RTMPS;"),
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
        unsafe { oracle_module_register_output_probe(rust_side, c, &mut *original, &mut *rust) };
    assert_eq!(
        code,
        0,
        "{c:?}\n--- C ---\n{}\n--- Rust ---\n{}\npushed same: {} types {}/{} module {}/{} protocols {}/{} freed {}/{}",
        original.trace(),
        rust.trace(),
        original.pushed_same,
        original.types,
        rust.types,
        original.module_outputs,
        rust.module_outputs,
        original.protocols,
        rust.protocols,
        original.freed,
        rust.freed
    );
    original.trace()
}

/// Flag sets that need each callback the rules read, and some that need
/// none past the base.
const FLAG_SETS: [u32; 10] = [
    0,
    VIDEO,
    AUDIO,
    VIDEO | AUDIO,
    AUDIO | MULTI_TRACK,
    VIDEO | MULTI_TRACK,
    VIDEO | AUDIO | ENCODED,
    VIDEO | AUDIO | ENCODED | SERVICE,
    VIDEO | AUDIO | ENCODED | SERVICE | MULTI_TRACK | CAN_PAUSE | MULTI_TRACK_VIDEO,
    SERVICE,
];

#[test]
fn registration_outcomes_match_the_original() {
    let full = info_size();
    // Accepted: raw video, raw audio, multi-track, encoded, service.
    let trace = check(&case(VIDEO, BASE | RAW_VIDEO, full));
    assert!(trace.contains("D:test_output\nM=id\n"), "{trace}");
    check(&case(AUDIO, BASE | RAW_AUDIO, full));
    check(&case(AUDIO | MULTI_TRACK, BASE | RAW_AUDIO2, full));
    check(&case(VIDEO | AUDIO | ENCODED, BASE | ENCODED_PACKET, full));
    let trace = check(&case(
        VIDEO | AUDIO | ENCODED | SERVICE,
        BASE | ENCODED_PACKET | PROTOCOLS,
        full,
    ));
    assert!(
        trace.ends_with("P=RTMP\nP=RTMPS\nP=SRT\n"),
        "a service output adds its new protocols: {trace}"
    );
    check(&case(SERVICE, BASE | PROTOCOLS, full));

    // Every flag set against every callback set the rules distinguish, at
    // the full size, so each refusal and acceptance is reached.
    for flags in FLAG_SETS {
        for callbacks in 0..=(1u32 << 10) - 1 {
            if callbacks & BASE != BASE && callbacks.count_ones() > 2 {
                continue;
            }
            check(&case(flags, callbacks, full));
        }
    }

    // Each refusal, with and without type data to free.
    for (flags, callbacks) in [
        (VIDEO, 0),
        (VIDEO, GET_NAME),
        (VIDEO, GET_NAME | CREATE),
        (VIDEO, GET_NAME | CREATE | DESTROY),
        (VIDEO, GET_NAME | CREATE | DESTROY | START),
        (SERVICE | ENCODED, BASE | ENCODED_PACKET),
        (VIDEO | ENCODED, BASE | RAW_VIDEO),
        (VIDEO, BASE | RAW_AUDIO),
        (AUDIO, BASE | RAW_AUDIO2),
        (AUDIO | MULTI_TRACK, BASE | RAW_AUDIO),
    ] {
        for (has_type_data, has_free) in [(1, 1), (1, 0), (0, 1), (0, 0)] {
            let mut c = case(flags, callbacks, full);
            c.has_type_data = has_type_data;
            c.has_free = has_free;
            let trace = check(&c);
            assert!(trace.contains("L100:"), "{trace}");
        }
    }

    // A duplicate id, refused before any rule, whatever the callbacks.
    for callbacks in [0, BASE | RAW_VIDEO] {
        let mut c = case(VIDEO, callbacks, full);
        c.preregistered = 2;
        c.duplicate = 1;
        let trace = check(&c);
        assert!(trace.contains("already exists!"), "{trace}");
    }

    // Protocol lists: empty, only separators, already registered, repeated.
    for protocols in [
        &b""[..],
        b";",
        b";;;",
        b"RTMP",
        b"SRT;WHIP;RTMP",
        b"a;a;a",
        b"x;;y;",
    ] {
        for preprotocols in 0..=3 {
            let mut c = case(SERVICE, BASE | PROTOCOLS, full);
            c.protocols = text(protocols);
            c.preprotocols = preprotocols;
            check(&c);
        }
    }

    // No loading module, and empty lists.
    let mut c = case(VIDEO, BASE | RAW_VIDEO, full);
    c.loading = 0;
    c.preregistered = 0;
    c.preprotocols = 0;
    check(&c);
}

#[test]
fn every_size_matches_the_original() {
    let full = info_size();
    for size in 0..=full + INFO_SLACK {
        for (flags, callbacks) in [
            (VIDEO, ALL),
            (AUDIO | MULTI_TRACK, ALL),
            (VIDEO | AUDIO | ENCODED, ALL),
            (VIDEO | AUDIO | ENCODED | SERVICE, ALL),
            (0, ALL),
        ] {
            check(&case(flags, callbacks, size));
        }
    }
    let trace = check(&case(VIDEO, ALL, full + 8));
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
        preprotocols in 0u8..4,
        flags in prop_oneof![0u32..(1 << 7), any::<u32>()],
        callbacks in prop_oneof![0u32..=ALL, (0u32..=ALL).prop_map(|c| c | BASE | PROTOCOLS)],
        protocols in proptest::collection::vec(
            prop_oneof![Just(b';'), Just(b'R'), Just(b'T'), Just(b'S')], 0..PROTOCOLS_MAX - 1),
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
        let mut c = case(flags, callbacks, size);
        c.preregistered = preregistered;
        c.duplicate = u8::from(duplicate);
        c.loading = u8::from(loading);
        c.has_type_data = u8::from(has_type_data);
        c.has_free = u8::from(has_free);
        c.preprotocols = preprotocols;
        c.protocols = text(&protocols);
        check(&c);
    }
}
