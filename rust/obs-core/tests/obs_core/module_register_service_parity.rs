//! Tier 3: the Rust `obs_register_service_s` matches the original C
//! (`libobs/obs-module-register-service.c.h`, #6335).
//!
//! `oracle/module_register_service.c` runs the original function and the
//! Rust shim (through the real adapters of
//! `obs-module-register-service-fields.c.h`) on the same fixture: a real
//! core's service type list, a real loading module, `find_service()`,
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

use obs_core::ffi::module_register_service::{Calls, register_service_with};
use proptest::prelude::*;

const ID_MAX: usize = 32;
const TRACE_MAX: usize = 2048;
const INFO_SLACK: u64 = 64;

const GET_NAME: u32 = 1 << 0;
const CREATE: u32 = 1 << 1;
const DESTROY: u32 = 1 << 2;
const GET_PROTOCOL: u32 = 1 << 3;
const ALL: u32 = (1 << 6) - 1;
const SERVICE: u32 = GET_NAME | CREATE | DESTROY | GET_PROTOCOL;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    preregistered: u8,
    duplicate: u8,
    loading: u8,
    has_type_data: u8,
    has_free: u8,
    _pad: [u8; 3],
    callbacks: u32,
    size: u64,
    id: [c_char; ID_MAX],
}

#[repr(C)]
struct Outcome {
    trace: [c_char; TRACE_MAX],
    types: u64,
    module_services: u64,
    freed: u32,
    pushed_same: u32,
}

impl Outcome {
    fn new() -> Box<Self> {
        Box::new(Self {
            trace: [0; TRACE_MAX],
            types: 0,
            module_services: 0,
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
    fn oracle_module_register_service_probe(
        candidate: Candidate,
        case: *const Case,
        original: *mut Outcome,
        candidate_out: *mut Outcome,
    ) -> u32;
    fn oracle_module_register_service_info_size() -> usize;
    fn oracle_module_register_service_blog(level: c_int, format: *const c_char, ...);
}

/// The fixture's `blog()`, as the C side's is.
enum Recorder {}

// SAFETY: each call passes the arguments its format names.
unsafe impl Calls for Recorder {
    fn log(level: c_int, format: &'static CStr) {
        // SAFETY: no conversions.
        unsafe { oracle_module_register_service_blog(level, format.as_ptr()) }
    }

    unsafe fn log_id(level: c_int, format: &'static CStr, id: *const c_char) {
        // SAFETY: one `%s`, given the caller's id.
        unsafe { oracle_module_register_service_blog(level, format.as_ptr(), id) }
    }

    fn log_sizes(level: c_int, format: &'static CStr, size: c_ulonglong, supported: c_ulonglong) {
        // SAFETY: two `%llu`.
        unsafe { oracle_module_register_service_blog(level, format.as_ptr(), size, supported) }
    }
}

unsafe extern "C" fn rust_side(info: *const c_void, size: usize) {
    // SAFETY: the fixture passes a readable structure at least `size` long.
    unsafe { register_service_with::<Recorder>(info, size) }
}

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn info_size() -> u64 {
    // SAFETY: takes nothing.
    unsafe { oracle_module_register_service_info_size() as u64 }
}

fn case(callbacks: u32, size: u64) -> Case {
    let mut id = [0 as c_char; ID_MAX];
    for (dst, src) in id.iter_mut().zip(b"test_service") {
        *dst = *src as c_char;
    }
    Case {
        preregistered: 1,
        duplicate: 0,
        loading: 1,
        has_type_data: 1,
        has_free: 1,
        _pad: [0; 3],
        callbacks,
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
        unsafe { oracle_module_register_service_probe(rust_side, c, &mut *original, &mut *rust) };
    assert_eq!(
        code,
        0,
        "{c:?}\n--- C ---\n{}\n--- Rust ---\n{}\npushed same: {} types {}/{} module {}/{} freed {}/{}",
        original.trace(),
        rust.trace(),
        original.pushed_same,
        original.types,
        rust.types,
        original.module_services,
        rust.module_services,
        original.freed,
        rust.freed
    );
    original.trace()
}

#[test]
fn registration_outcomes_match_the_original() {
    let full = info_size();
    // Accepted: the four required callbacks, and every callback.
    let trace = check(&case(SERVICE, full));
    assert!(trace.ends_with("D\nM=id\n"), "{trace}");
    check(&case(ALL, full));

    // Each refusal in rule order, with and without type data to free.
    for callbacks in [
        0,
        GET_NAME,
        GET_NAME | CREATE,
        GET_NAME | CREATE | DESTROY,
        ALL & !GET_NAME,
        ALL & !GET_PROTOCOL,
    ] {
        for (has_type_data, has_free) in [(1, 1), (1, 0), (0, 1), (0, 0)] {
            let mut c = case(callbacks, full);
            c.has_type_data = has_type_data;
            c.has_free = has_free;
            let trace = check(&c);
            assert!(trace.contains("L100:"), "{trace}");
        }
    }

    // A duplicate id, refused before any rule, whatever the callbacks.
    for callbacks in [0, SERVICE] {
        let mut c = case(callbacks, full);
        c.preregistered = 2;
        c.duplicate = 1;
        let trace = check(&c);
        assert!(
            trace.contains("L200:") && trace.contains("already exists!"),
            "{trace}"
        );
    }

    // No loading module, and an empty type list.
    let mut c = case(SERVICE, full);
    c.loading = 0;
    c.preregistered = 0;
    check(&c);
}

#[test]
fn every_size_matches_the_original() {
    let full = info_size();
    for size in 0..=full + INFO_SLACK {
        for callbacks in [ALL, SERVICE, ALL & !GET_PROTOCOL] {
            check(&case(callbacks, size));
        }
    }
    let trace = check(&case(ALL, full + 8));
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
        let mut c = case(callbacks, size);
        c.preregistered = preregistered;
        c.duplicate = u8::from(duplicate);
        c.loading = u8::from(loading);
        c.has_type_data = u8::from(has_type_data);
        c.has_free = u8::from(has_free);
        check(&c);
    }
}
