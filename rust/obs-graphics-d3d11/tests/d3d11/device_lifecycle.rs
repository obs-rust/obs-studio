//! The `device_create` / `device_destroy` exports: the D3D11 device the C
//! backend allocates and frees (`libobs-d3d11/d3d11-subsystem.cpp.hpp`). Each
//! test runs in a child process (`super::isolated`) because against the
//! `todo!()` stub the export aborts the process rather than failing the test,
//! which would hide every other case.
//!
//! Whether `device_create` succeeds depends on the machine (a headless runner
//! may have no D3D11-capable adapter), so the success test pins the contract
//! every environment must honor - a valid error code, the success/handle
//! pairing, and a destroy that frees what create allocated - and tolerates
//! both outcomes. The failure test is machine-independent: an adapter index no
//! machine has always fails.
//!
//! On a host that cannot create a DXGI factory at all (Wine without a display
//! or Vulkan driver, as in CI's `Rust Tests (windows, wine)` lane) the outcome
//! is fixed: C's `gs_device::InitFactory` throws `UnsupportedHWError`, so
//! `device_create` returns `GS_ERROR_NOT_SUPPORTED` with `*p_device` NULL. The
//! success test probes for a factory (`super::dxgi_probe`) and pins that.

use std::ffi::{c_int, c_void};

use super::{dll, dxgi_probe, isolated};

/// The `GS_*` error codes of `libobs/graphics/graphics.h:475-478`.
const GS_SUCCESS: c_int = 0;
const GS_ERROR_FAIL: c_int = -1;
const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// `device_create(gs_device_t **p_device, uint32_t adapter) -> int`, the C
/// signature in `libobs/graphics/graphics-internal.h`. `gs_device_t` is an
/// opaque handle (`typedef struct gs_device gs_device_t`), so it crosses the
/// boundary as a plain object pointer.
type DeviceCreate = unsafe extern "C" fn(*mut *mut c_void, u32) -> c_int;

/// `device_destroy(gs_device_t *device)`.
type DeviceDestroy = unsafe extern "C" fn(*mut c_void);

#[test]
fn device_create_and_destroy_are_safe() {
    isolated(module_path!(), "device_create_and_destroy_are_safe", || {
        let module = dll::load();
        // SAFETY: the module exports both symbols (the surface test pins them),
        // and a function pointer and an object pointer have the same
        // representation on this target.
        let create: DeviceCreate =
            unsafe { std::mem::transmute(dll::require(module, "device_create")) };
        let destroy: DeviceDestroy =
            unsafe { std::mem::transmute(dll::require(module, "device_destroy")) };

        let mut device: *mut c_void = std::ptr::null_mut();
        // SAFETY: `device` is a valid out-param; `create` writes the handle
        // there and returns the C error code.
        let code = unsafe { create(&mut device, 0) };

        // C parity: these are the only codes `device_create` returns.
        assert!(
            matches!(code, GS_SUCCESS | GS_ERROR_FAIL | GS_ERROR_NOT_SUPPORTED),
            "device_create returned unexpected code {code}"
        );
        if !dxgi_probe::factory_exists() {
            // C: InitFactory throws UnsupportedHWError before any adapter
            // is touched.
            assert_eq!(
                code, GS_ERROR_NOT_SUPPORTED,
                "with no DXGI factory C's device_create reports GS_ERROR_NOT_SUPPORTED"
            );
        }

        if code == GS_SUCCESS {
            // A success must hand back a device the destroy path can free.
            assert!(!device.is_null(), "GS_SUCCESS but p_device is NULL");
            // Free what create allocated, the way OBS's destroy path does, so
            // the asan job stays leak-free (docs/knowledge/test-leaks.md).
            // SAFETY: `device` came from `create` as GS_SUCCESS; `destroy`
            // frees exactly what `create` allocated.
            unsafe { destroy(device) };
        } else {
            // C parity: on failure `*p_device` stays NULL, so there is nothing
            // for destroy to free and no leak to report.
            assert!(device.is_null(), "error {code} but p_device is non-NULL");
        }
    });
}

#[test]
fn device_create_rejects_an_unknown_adapter() {
    isolated(
        module_path!(),
        "device_create_rejects_an_unknown_adapter",
        || {
            let module = dll::load();
            // SAFETY: the module exports `device_create` with the signature above,
            // and a function pointer and an object pointer have the same
            // representation on this target.
            let create: DeviceCreate =
                unsafe { std::mem::transmute(dll::require(module, "device_create")) };

            let mut device: *mut c_void = std::ptr::null_mut();
            // No machine has this many adapters, so DXGI's EnumAdapters1 fails, C
            // throws UnsupportedHWError and device_create returns
            // GS_ERROR_NOT_SUPPORTED. The failed create allocates nothing, so
            // there is nothing for destroy to free.
            // SAFETY: `device` is a valid out-param; `create` writes the handle.
            let code = unsafe { create(&mut device, u32::MAX) };

            assert_eq!(
                code, GS_ERROR_NOT_SUPPORTED,
                "an unknown adapter must report GS_ERROR_NOT_SUPPORTED"
            );
            assert!(device.is_null(), "a failed create must leave p_device NULL");
        },
    );
}
