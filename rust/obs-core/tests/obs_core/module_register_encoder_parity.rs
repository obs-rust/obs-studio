//! Tier 3: the Rust `obs_register_encoder_s` matches the original C
//! (`libobs/obs-module-register-encoder.c.h`, #6331).
//!
//! `oracle/module_register_encoder.c` runs the original function and the
//! Rust shim (through the real adapters of
//! `obs-module-register-encoder-fields.c.h`) on the same fixture: a real
//! core's encoder type list, a real loading module, `find_encoder()`,
//! `blog()` and `bstrdup()` recorded in one trace, and the caller's
//! `free_type_data`. It compares the trace (every log line as formatted,
//! every lookup and duplicate), the pushed types byte for byte, the loading
//! module's ids and the frees.
//!
//! The fixture is process-wide, so the probes take one lock.
//!
//! Reminder: the mutation check (break the core, see this file fail) is done
//! once per port, not on every change.

use core::ffi::{CStr, c_char, c_int, c_ulonglong, c_void};
use std::sync::{Mutex, MutexGuard};

use obs_core::ffi::module_register_encoder::{Calls, register_encoder_with};
use proptest::prelude::*;

const ID_MAX: usize = 32;
const TRACE_MAX: usize = 2048;
const INFO_SLACK: u64 = 64;

const GET_NAME: u32 = 1 << 0;
const CREATE: u32 = 1 << 1;
const DESTROY: u32 = 1 << 2;
const ENCODE: u32 = 1 << 3;
const ENCODE_TEXTURE: u32 = 1 << 4;
const ENCODE_TEXTURE2: u32 = 1 << 5;
const GET_FRAME_SIZE: u32 = 1 << 6;
const ALL: u32 = (1 << 9) - 1;
const VIDEO: u32 = GET_NAME | CREATE | DESTROY | ENCODE;

const ENCODER_AUDIO: u32 = 0;
const ENCODER_VIDEO: u32 = 1;
const CAP_PASS_TEXTURE: u32 = 1 << 1;
const CAP_SCALING: u32 = 1 << 5;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    preregistered: u8,
    duplicate: u8,
    loading: u8,
    has_type_data: u8,
    has_free: u8,
    _pad: [u8; 3],
    encoder_type: u32,
    caps: u32,
    callbacks: u32,
    _pad2: u32,
    size: u64,
    id: [c_char; ID_MAX],
}

#[repr(C)]
struct Outcome {
    trace: [c_char; TRACE_MAX],
    types: u64,
    module_encoders: u64,
    freed: u32,
    pushed_same: u32,
}

impl Outcome {
    fn new() -> Box<Self> {
        Box::new(Self {
            trace: [0; TRACE_MAX],
            types: 0,
            module_encoders: 0,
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
    fn oracle_module_register_encoder_probe(
        candidate: Candidate,
        case: *const Case,
        original: *mut Outcome,
        candidate_out: *mut Outcome,
    ) -> u32;
    fn oracle_module_register_encoder_info_size() -> usize;
    fn oracle_module_register_encoder_blog(level: c_int, format: *const c_char, ...);
}

/// The fixture's `blog()`, as the C side's is.
enum Recorder {}

// SAFETY: each call passes the arguments its format names.
unsafe impl Calls for Recorder {
    fn log(level: c_int, format: &'static CStr) {
        // SAFETY: no conversions.
        unsafe { oracle_module_register_encoder_blog(level, format.as_ptr()) }
    }

    unsafe fn log_id(level: c_int, format: &'static CStr, id: *const c_char) {
        // SAFETY: one `%s`, given the caller's id.
        unsafe { oracle_module_register_encoder_blog(level, format.as_ptr(), id) }
    }

    fn log_sizes(level: c_int, format: &'static CStr, size: c_ulonglong, supported: c_ulonglong) {
        // SAFETY: two `%llu`.
        unsafe { oracle_module_register_encoder_blog(level, format.as_ptr(), size, supported) }
    }
}

unsafe extern "C" fn rust_side(info: *const c_void, size: usize) {
    // SAFETY: the fixture passes a readable structure at least `size` long.
    unsafe { register_encoder_with::<Recorder>(info, size) }
}

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn info_size() -> u64 {
    // SAFETY: takes nothing.
    unsafe { oracle_module_register_encoder_info_size() as u64 }
}

fn case(encoder_type: u32, caps: u32, callbacks: u32, size: u64) -> Case {
    let mut id = [0 as c_char; ID_MAX];
    for (dst, src) in id.iter_mut().zip(b"test_encoder") {
        *dst = *src as c_char;
    }
    Case {
        preregistered: 1,
        duplicate: 0,
        loading: 1,
        has_type_data: 1,
        has_free: 1,
        _pad: [0; 3],
        encoder_type,
        caps,
        callbacks,
        _pad2: 0,
        size,
        id,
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
        unsafe { oracle_module_register_encoder_probe(rust_side, c, &mut *original, &mut *rust) };
    assert_eq!(
        code,
        0,
        "{c:?}\n--- C ---\n{}\n--- Rust ---\n{}\npushed same: {} types {}/{} module {}/{} freed {}/{}",
        original.trace(),
        rust.trace(),
        original.pushed_same,
        original.types,
        rust.types,
        original.module_encoders,
        rust.module_encoders,
        original.freed,
        rust.freed
    );
    original.trace()
}

#[test]
fn registration_outcomes_match_the_original() {
    let full = info_size();
    // Accepted: video, audio, texture through either callback.
    let trace = check(&case(ENCODER_VIDEO, 0, VIDEO, full));
    assert!(trace.ends_with("D\nM=id\n"), "{trace}");
    check(&case(ENCODER_AUDIO, 0, VIDEO | GET_FRAME_SIZE, full));
    check(&case(
        ENCODER_VIDEO,
        CAP_PASS_TEXTURE,
        VIDEO & !ENCODE | ENCODE_TEXTURE,
        full,
    ));
    check(&case(
        ENCODER_VIDEO,
        CAP_PASS_TEXTURE,
        VIDEO & !ENCODE | ENCODE_TEXTURE2,
        full,
    ));
    check(&case(ENCODER_VIDEO, 0, ALL, full));

    // Each refusal, with and without type data to free.
    for (encoder_type, caps, callbacks) in [
        (ENCODER_VIDEO, 0, 0),
        (ENCODER_VIDEO, 0, GET_NAME),
        (ENCODER_VIDEO, 0, GET_NAME | CREATE),
        (ENCODER_VIDEO, 0, GET_NAME | CREATE | DESTROY),
        (ENCODER_AUDIO, 0, VIDEO),
        (ENCODER_VIDEO, CAP_PASS_TEXTURE, VIDEO),
        (ENCODER_VIDEO, CAP_PASS_TEXTURE | CAP_SCALING, ALL),
    ] {
        for (has_type_data, has_free) in [(1, 1), (1, 0), (0, 1), (0, 0)] {
            let mut c = case(encoder_type, caps, callbacks, full);
            c.has_type_data = has_type_data;
            c.has_free = has_free;
            let trace = check(&c);
            assert!(
                trace.contains("L100:") || trace.contains("L200:"),
                "{trace}"
            );
        }
    }

    // A duplicate id, refused before any rule, whatever the callbacks.
    for callbacks in [0, VIDEO] {
        let mut c = case(ENCODER_VIDEO, 0, callbacks, full);
        c.preregistered = 2;
        c.duplicate = 1;
        let trace = check(&c);
        assert!(trace.contains("already exists!"), "{trace}");
    }

    // No loading module, and an empty type list.
    let mut c = case(ENCODER_VIDEO, 0, VIDEO, full);
    c.loading = 0;
    c.preregistered = 0;
    check(&c);
}

#[test]
fn every_size_matches_the_original() {
    let full = info_size();
    for size in 0..=full + INFO_SLACK {
        for (encoder_type, caps, callbacks) in [
            (ENCODER_VIDEO, 0, ALL),
            (ENCODER_AUDIO, 0, ALL),
            (ENCODER_VIDEO, CAP_PASS_TEXTURE, ALL & !ENCODE),
            (ENCODER_VIDEO, CAP_PASS_TEXTURE | CAP_SCALING, ALL),
        ] {
            check(&case(encoder_type, caps, callbacks, size));
        }
    }
    let trace = check(&case(ENCODER_VIDEO, 0, ALL, full + 8));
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
        encoder_type in 0u32..3,
        caps in prop_oneof![Just(0u32), Just(CAP_PASS_TEXTURE), Just(CAP_PASS_TEXTURE | CAP_SCALING), Just(CAP_SCALING), any::<u32>()],
        callbacks in 0u32..=ALL,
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
        let mut c = case(encoder_type, caps, callbacks, size);
        c.preregistered = preregistered;
        c.duplicate = u8::from(duplicate);
        c.loading = u8::from(loading);
        c.has_type_data = u8::from(has_type_data);
        c.has_free = u8::from(has_free);
        check(&c);
    }
}
