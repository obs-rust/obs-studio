//! The `device_enum_adapters` export: the DXGI adapter walk of the C
//! backend's `EnumD3DAdapters` (`libobs-d3d11/d3d11-subsystem.cpp.hpp`).
//! Each test runs in a child process (`super::isolated`) because against
//! the slice-1 stub the export aborts the process rather than failing the
//! test, which would hide every other case.
//!
//! The walk's contents depend on the machine: a runner whose only adapter
//! is Microsoft's basic renderer - which C skips - reports no adapters at
//! all, so these tests pin the contract (a true result, valid UTF-8 names,
//! strictly increasing raw indices) and tolerate zero callbacks.
//!
//! A host that cannot create a DXGI factory at all (Wine without a display
//! or Vulkan driver, as in CI's `Rust Tests (windows, wine)` lane) takes C's
//! other branch: `CreateDXGIFactory1` fails, `EnumD3DAdapters` throws
//! `HRError("Failed to create DXGIFactory")` before touching the callback,
//! and `device_enum_adapters` catches it and returns false. The tests probe
//! `CreateDXGIFactory1` themselves (`super::dxgi_probe`) and pin that
//! branch there; wherever the probe succeeds - every real Windows host -
//! the walk assertions run unchanged.

use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{dll, dxgi_probe, isolated};

/// The export's signature: `device_enum_adapters` in
/// `libobs/graphics/graphics-internal.h`.
type EnumAdapters = unsafe extern "C" fn(
    *mut c_void,
    Option<unsafe extern "C" fn(*mut c_void, *const c_char, u32) -> bool>,
    *mut c_void,
) -> bool;

/// One callback invocation.
#[derive(Debug)]
struct Call {
    /// The name as text (lossy, so a failure shows the bytes it became).
    name: String,
    /// Whether the export's bytes were valid UTF-8, as `os_wcs_to_utf8`
    /// produces.
    valid_utf8: bool,
    /// The raw DXGI index, as C passes `i`.
    id: u32,
}

/// What the callback collected; each test runs in a fresh child process,
/// so it starts empty.
static CALLS: Mutex<Vec<Call>> = Mutex::new(Vec::new());
/// Set by the stop test: the callback returns false at once.
static STOP_AT_ONCE: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn collect(_param: *mut c_void, name: *const c_char, id: u32) -> bool {
    // SAFETY: the export hands over a NUL-terminated name it keeps alive
    // for the call.
    let name = unsafe { CStr::from_ptr(name) };
    let (name, valid_utf8) = match name.to_str() {
        Ok(text) => (text.to_owned(), true),
        Err(_) => (name.to_string_lossy().into_owned(), false),
    };
    CALLS.lock().unwrap().push(Call {
        name,
        valid_utf8,
        id,
    });
    !STOP_AT_ONCE.load(Ordering::Relaxed)
}

#[test]
fn device_enum_adapters_walks_the_adapters() {
    isolated(
        module_path!(),
        "device_enum_adapters_walks_the_adapters",
        || {
            let module = dll::load();
            // SAFETY: the module exports `device_enum_adapters` with the
            // signature above, and a function pointer and an object pointer
            // have the same representation on this target.
            let enum_adapters: EnumAdapters =
                unsafe { std::mem::transmute(dll::require(module, "device_enum_adapters")) };
            // SAFETY: the loader checks the callback before calling and passes
            // its own param through; C ignores `device`, and the param here is
            // forwarded to the callback, which does not read it. Zero
            // callbacks is fine: a machine whose only adapter is Microsoft's
            // basic renderer (which C skips) reports nothing.
            let result =
                unsafe { enum_adapters(std::ptr::null_mut(), Some(collect), std::ptr::null_mut()) };
            let calls = CALLS.lock().unwrap();
            if !dxgi_probe::factory_exists() {
                // C: CreateDXGIFactory1 fails, EnumD3DAdapters throws before
                // the loop, and device_enum_adapters returns false.
                assert!(
                    !result,
                    "with no DXGI factory C's walk throws and the export returns false"
                );
                assert!(
                    calls.is_empty(),
                    "with no DXGI factory C never calls the callback: {calls:?}"
                );
                return;
            }
            assert!(
                result,
                "the DXGI factory exists on this host; the walk only fails \
                 when it cannot be created"
            );
            for call in &*calls {
                assert!(
                    call.valid_utf8,
                    "the names must be valid UTF-8, as os_wcs_to_utf8 produces: {:?}",
                    call.name
                );
            }
            let ids: Vec<u32> = calls.iter().map(|call| call.id).collect();
            assert!(
                ids.windows(2).all(|pair| pair[0] < pair[1]),
                "the ids are the raw DXGI indices, strictly increasing: {ids:?}"
            );
        },
    );
}

#[test]
fn device_enum_adapters_stops_when_the_callback_stops() {
    isolated(
        module_path!(),
        "device_enum_adapters_stops_when_the_callback_stops",
        || {
            STOP_AT_ONCE.store(true, Ordering::Relaxed);
            let module = dll::load();
            // SAFETY: as above.
            let enum_adapters: EnumAdapters =
                unsafe { std::mem::transmute(dll::require(module, "device_enum_adapters")) };
            // SAFETY: as above, with the callback returning false at once.
            let result =
                unsafe { enum_adapters(std::ptr::null_mut(), Some(collect), std::ptr::null_mut()) };
            let calls = CALLS.lock().unwrap();
            if !dxgi_probe::factory_exists() {
                // C: no factory, so the walk throws before the callback runs
                // and the export returns false.
                assert!(
                    !result,
                    "with no DXGI factory C's walk throws and the export returns false"
                );
                assert!(
                    calls.is_empty(),
                    "with no DXGI factory C never calls the callback: {calls:?}"
                );
                return;
            }
            // C returns true even when the callback stops the walk: the
            // dispatcher only falls back to "Default" on a false result.
            assert!(result);
            assert!(
                calls.len() <= 1,
                "the walk must stop at the first false: {calls:?}"
            );
        },
    );
}

#[test]
fn device_enum_adapters_without_a_callback_fails() {
    isolated(
        module_path!(),
        "device_enum_adapters_without_a_callback_fails",
        || {
            let module = dll::load();
            // SAFETY: as above.
            let enum_adapters: EnumAdapters =
                unsafe { std::mem::transmute(dll::require(module, "device_enum_adapters")) };
            // SAFETY: as above, with no callback. The loader never reaches
            // the export with none (it checks first), but C would call
            // through NULL; the export reports failure instead, which is
            // what drives the dispatcher's "Default" fallback.
            let result = unsafe { enum_adapters(std::ptr::null_mut(), None, std::ptr::null_mut()) };
            assert!(!result);
        },
    );
}
