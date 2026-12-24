//! The D3D11 optional extras: the desktop duplicator, NV12/P010 two-plane
//! textures, GDI textures, shared and NT-shared textures, keyed-mutex sync,
//! loss callbacks and the adapter fast-clear query (obs-rust/obs-studio#7437;
//! `libobs/graphics/graphics-exports-windows.h:8-36`,
//! `libobs/graphics/graphics-internal.h:209-215`,
//! `libobs-d3d11/d3d11-duplicator.cpp.hpp`,
//! `libobs-d3d11/d3d11-subsystem.cpp.hpp:3306-3623`).
//!
//! Every export here is `GRAPHICS_IMPORT_OPTIONAL`: libobs NULL-checks the
//! pointer and degrades to a no-op, `false` or `NULL` when the backend does
//! not export it, so the module loads either way. The `Exports` struct
//! resolves all 26 with `dll::require`, which is what makes these tests RED
//! before the backend exports them.
//!
//! Each test runs in a child process (`super::isolated`) because an
//! `extern "C"` export that aborts takes the whole test process down.
//! Whether `device_create` succeeds depends on the machine, so the
//! device-dependent bodies call it first and skip (pinning C's documented
//! failure) when it does not, like `final_slice.rs`. On CI's Wine lane there
//! is no usable DXGI factory or D3D11 device; the NULL and degenerate cases
//! run everywhere.

use std::ffi::{c_int, c_void};

use super::{dll, dxgi_probe, isolated};

/// `GS_SUCCESS` / `GS_ERROR_NOT_SUPPORTED` (`libobs/graphics/graphics.h:475-478`).
const GS_SUCCESS: c_int = 0;
const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// `enum gs_texture_type` (`libobs/graphics/graphics.h:185-189`).
const GS_TEXTURE_2D: c_int = 0;

/// `enum gs_color_format` (`libobs/graphics/graphics.h:56-80`).
const GS_BGRA: c_int = 5;

/// `enum gs_color_space` (`libobs/graphics/graphics.h:82-90`).
const GS_CS_SRGB: c_int = 0;

/// Texture flags (`libobs/graphics/graphics.h:462-470`).
const GS_SHARED_TEX: u32 = 1 << 5;
const GS_SHARED_KM_TEX: u32 = 1 << 6;

/// The sentinel C stores in `sharedHandle` for a non-shared texture
/// (`libobs-d3d11/d3d11-subsystem.hpp`).
const GS_INVALID_HANDLE: u32 = u32::MAX;

/// `struct gs_device_loss` (`libobs/graphics/graphics.h:210-215`). The
/// rebuild callback's first argument is the `ID3D11Device *` that
/// `RebuildDevice` passes, not a `gs_device_t *`.
#[repr(C)]
struct GsDeviceLoss {
    device_loss_release: Option<unsafe extern "C" fn(*mut c_void)>,
    device_loss_rebuild: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    data: *mut c_void,
}

/// `struct gs_monitor_info` (`libobs/graphics/graphics.h:197-203`).
#[repr(C)]
struct GsMonitorInfo {
    rotation_degrees: c_int,
    x: c_int,
    y: c_int,
    cx: c_int,
    cy: c_int,
}

/// No-op loss callbacks: registering them must not force a device loss.
unsafe extern "C" fn noop_loss_release(_: *mut c_void) {}
unsafe extern "C" fn noop_loss_rebuild(_: *mut c_void, _: *mut c_void) {}

/// The 26 optional exports plus the device lifecycle, texture and volume
/// entries the device-dependent bodies need
/// (`libobs/graphics/graphics-exports-windows.h`,
/// `libobs/graphics/graphics-internal.h:137-153, 209-215`).
struct Exports {
    create: unsafe extern "C" fn(*mut *mut c_void, u32) -> c_int,
    destroy: unsafe extern "C" fn(*mut c_void),
    texture_create: unsafe extern "C" fn(
        *mut c_void,
        u32,
        u32,
        c_int,
        u32,
        *const *const u8,
        u32,
    ) -> *mut c_void,
    texture_destroy: unsafe extern "C" fn(*mut c_void),
    get_texture_type: unsafe extern "C" fn(*const c_void) -> c_int,
    texture_width: unsafe extern "C" fn(*const c_void) -> u32,
    texture_height: unsafe extern "C" fn(*const c_void) -> u32,
    texture_obj: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    voltexture_create: unsafe extern "C" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        c_int,
        u32,
        *const *const u8,
        u32,
    ) -> *mut c_void,
    voltexture_destroy: unsafe extern "C" fn(*mut c_void),
    stage_destroy: unsafe extern "C" fn(*mut c_void),
    get_duplicator_monitor_info:
        unsafe extern "C" fn(*mut c_void, c_int, *mut GsMonitorInfo) -> bool,
    duplicator_get_monitor_index: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    duplicator_create: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void,
    duplicator_destroy: unsafe extern "C" fn(*mut c_void),
    duplicator_update_frame: unsafe extern "C" fn(*mut c_void) -> bool,
    duplicator_get_texture: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    duplicator_get_color_space: unsafe extern "C" fn(*mut c_void) -> c_int,
    duplicator_get_sdr_white_level: unsafe extern "C" fn(*mut c_void) -> f32,
    nv12_available: unsafe extern "C" fn(*mut c_void) -> bool,
    p010_available: unsafe extern "C" fn(*mut c_void) -> bool,
    texture_create_nv12: unsafe extern "C" fn(
        *mut c_void,
        *mut *mut c_void,
        *mut *mut c_void,
        u32,
        u32,
        u32,
    ) -> bool,
    texture_create_p010: unsafe extern "C" fn(
        *mut c_void,
        *mut *mut c_void,
        *mut *mut c_void,
        u32,
        u32,
        u32,
    ) -> bool,
    stagesurface_create_nv12: unsafe extern "C" fn(*mut c_void, u32, u32) -> *mut c_void,
    stagesurface_create_p010: unsafe extern "C" fn(*mut c_void, u32, u32) -> *mut c_void,
    texture_create_gdi: unsafe extern "C" fn(*mut c_void, u32, u32) -> *mut c_void,
    texture_get_dc: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    texture_release_dc: unsafe extern "C" fn(*mut c_void),
    texture_open_shared: unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void,
    texture_open_nt_shared: unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void,
    texture_get_shared_handle: unsafe extern "C" fn(*mut c_void) -> u32,
    texture_wrap_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    texture_acquire_sync: unsafe extern "C" fn(*mut c_void, u64, u32) -> c_int,
    texture_release_sync: unsafe extern "C" fn(*mut c_void, u64) -> c_int,
    register_loss_callbacks: unsafe extern "C" fn(*mut c_void, *const GsDeviceLoss),
    unregister_loss_callbacks: unsafe extern "C" fn(*mut c_void, *mut c_void),
    can_adapter_fast_clear: unsafe extern "C" fn(*mut c_void) -> bool,
}

impl Exports {
    /// Resolves every export from the loaded backend module.
    fn load(module: *mut c_void) -> Self {
        Self {
            create: resolve(module, "device_create"),
            destroy: resolve(module, "device_destroy"),
            texture_create: resolve(module, "device_texture_create"),
            texture_destroy: resolve(module, "gs_texture_destroy"),
            get_texture_type: resolve(module, "device_get_texture_type"),
            texture_width: resolve(module, "gs_texture_get_width"),
            texture_height: resolve(module, "gs_texture_get_height"),
            texture_obj: resolve(module, "gs_texture_get_obj"),
            voltexture_create: resolve(module, "device_voltexture_create"),
            voltexture_destroy: resolve(module, "gs_voltexture_destroy"),
            stage_destroy: resolve(module, "gs_stagesurface_destroy"),
            get_duplicator_monitor_info: resolve(module, "device_get_duplicator_monitor_info"),
            duplicator_get_monitor_index: resolve(module, "device_duplicator_get_monitor_index"),
            duplicator_create: resolve(module, "device_duplicator_create"),
            duplicator_destroy: resolve(module, "gs_duplicator_destroy"),
            duplicator_update_frame: resolve(module, "gs_duplicator_update_frame"),
            duplicator_get_texture: resolve(module, "gs_duplicator_get_texture"),
            duplicator_get_color_space: resolve(module, "gs_duplicator_get_color_space"),
            duplicator_get_sdr_white_level: resolve(module, "gs_duplicator_get_sdr_white_level"),
            nv12_available: resolve(module, "device_nv12_available"),
            p010_available: resolve(module, "device_p010_available"),
            texture_create_nv12: resolve(module, "device_texture_create_nv12"),
            texture_create_p010: resolve(module, "device_texture_create_p010"),
            stagesurface_create_nv12: resolve(module, "device_stagesurface_create_nv12"),
            stagesurface_create_p010: resolve(module, "device_stagesurface_create_p010"),
            texture_create_gdi: resolve(module, "device_texture_create_gdi"),
            texture_get_dc: resolve(module, "gs_texture_get_dc"),
            texture_release_dc: resolve(module, "gs_texture_release_dc"),
            texture_open_shared: resolve(module, "device_texture_open_shared"),
            texture_open_nt_shared: resolve(module, "device_texture_open_nt_shared"),
            texture_get_shared_handle: resolve(module, "device_texture_get_shared_handle"),
            texture_wrap_obj: resolve(module, "device_texture_wrap_obj"),
            texture_acquire_sync: resolve(module, "device_texture_acquire_sync"),
            texture_release_sync: resolve(module, "device_texture_release_sync"),
            register_loss_callbacks: resolve(module, "device_register_loss_callbacks"),
            unregister_loss_callbacks: resolve(module, "device_unregister_loss_callbacks"),
            can_adapter_fast_clear: resolve(module, "device_can_adapter_fast_clear"),
        }
    }
}

/// Resolves the export `name` of `module` as the function type `F` its field
/// pins (`libobs/graphics/graphics-internal.h`).
fn resolve<F: Copy>(module: *mut c_void, name: &str) -> F {
    let ptr = dll::require(module, name);
    assert_eq!(
        std::mem::size_of::<F>(),
        std::mem::size_of_val(&ptr),
        "{name}: a function pointer and an object pointer must have the same size"
    );
    // SAFETY: `ptr` is the loaded export, whose signature is `F` per the
    // caller's field type, and the sizes match (asserted).
    unsafe { std::mem::transmute_copy(&ptr) }
}

/// libobs's live allocation count (`bnum_allocs`), for leak assertions.
fn live_allocs() -> std::ffi::c_long {
    // SAFETY: always safe to call.
    unsafe { obs_util::ffi::bmem::bnum_allocs() }
}

/// Creates the D3D11 device the way `gs_create` does (adapter 0). On a host
/// without a usable DXGI factory or D3D11 device (CI's Wine lane)
/// `device_create` fails with C's documented `GS_ERROR_NOT_SUPPORTED` and a
/// NULL handle; the device-dependent bodies then skip.
fn create_device(exports: &Exports) -> Option<*mut c_void> {
    let mut device: *mut c_void = std::ptr::null_mut();
    // SAFETY: `device` is a valid out-param; `create` writes the handle there.
    let code = unsafe { (exports.create)(&mut device, 0) };
    if !dxgi_probe::factory_exists() {
        // C: InitFactory throws UnsupportedHWError before any adapter is touched.
        assert_eq!(
            code, GS_ERROR_NOT_SUPPORTED,
            "with no DXGI factory C's device_create reports GS_ERROR_NOT_SUPPORTED"
        );
    }
    if code == GS_SUCCESS {
        assert!(!device.is_null(), "GS_SUCCESS but p_device is NULL");
        Some(device)
    } else {
        assert!(device.is_null(), "error {code} but p_device is non-NULL");
        eprintln!("skipping device-dependent body: device_create returned {code}");
        None
    }
}

/// The duplicator exports tolerate NULL handles instead of dereferencing
/// them, and a NULL device leaves the monitor-info out-param untouched.
#[test]
fn null_duplicator_inputs() {
    isolated(module_path!(), "null_duplicator_inputs", || {
        let exports = Exports::load(dll::load());
        let null = std::ptr::null_mut();
        let monitor = std::ptr::without_provenance_mut::<c_void>(0x10);
        let mut info = GsMonitorInfo {
            rotation_degrees: 7,
            x: 11,
            y: 13,
            cx: 17,
            cy: 19,
        };
        // SAFETY: every handle is NULL or an opaque token the safe arms do
        // not dereference; `info` is a valid out-param.
        unsafe {
            assert!(!(exports.get_duplicator_monitor_info)(null, 0, &mut info));
            assert!(!(exports.get_duplicator_monitor_info)(null, -1, &mut info));
            assert!(!(exports.get_duplicator_monitor_info)(
                null,
                0,
                std::ptr::null_mut()
            ));
            assert_eq!((exports.duplicator_get_monitor_index)(null, monitor), -1);
            assert_eq!(
                (exports.duplicator_get_monitor_index)(null, null),
                -1,
                "C reads monitor, so the safe arm must return -1 before it"
            );
            assert!((exports.duplicator_create)(null, 0).is_null());
            assert!((exports.duplicator_create)(null, -1).is_null());
            (exports.duplicator_destroy)(null);
            assert!(
                !(exports.duplicator_update_frame)(null),
                "C crashes on a NULL duplicator; the safe arm returns false"
            );
            assert!((exports.duplicator_get_texture)(null).is_null());
            assert_eq!((exports.duplicator_get_color_space)(null), GS_CS_SRGB);
            assert_eq!((exports.duplicator_get_sdr_white_level)(null), 80.0);
        }
        assert_eq!(
            (info.rotation_degrees, info.x, info.y, info.cx, info.cy),
            (7, 11, 13, 17, 19),
            "a NULL device writes nothing to the monitor info"
        );
    });
}

/// The planar, stage-surface and GDI exports reject a NULL device before
/// touching an out-param or a handle.
#[test]
fn null_planar_and_gdi_inputs() {
    isolated(module_path!(), "null_planar_and_gdi_inputs", || {
        let exports = Exports::load(dll::load());
        let null = std::ptr::null_mut();
        let mut y: *mut c_void = std::ptr::without_provenance_mut(0xaa);
        let mut uv: *mut c_void = std::ptr::without_provenance_mut(0xbb);
        // SAFETY: every handle is NULL; the out-params are valid and the
        // safe arms must not write them without a device.
        unsafe {
            assert!(!(exports.nv12_available)(null));
            assert!(!(exports.p010_available)(null));
            assert!(!(exports.texture_create_nv12)(
                null, &mut y, &mut uv, 2, 2, 0
            ));
            assert!(!(exports.texture_create_p010)(
                null, &mut y, &mut uv, 2, 2, 0
            ));
            assert!(
                !(exports.texture_create_nv12)(
                    null,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    2,
                    2,
                    0
                ),
                "the NULL device check runs before the out-params are read"
            );
            assert!(!(exports.texture_create_p010)(
                null,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                2,
                2,
                0
            ));
            assert!((exports.stagesurface_create_nv12)(null, 4, 4).is_null());
            assert!((exports.stagesurface_create_p010)(null, 4, 4).is_null());
            assert!((exports.stagesurface_create_nv12)(null, 0, 0).is_null());
            assert!((exports.stagesurface_create_p010)(null, 0, 0).is_null());
            assert!((exports.texture_create_gdi)(null, 4, 4).is_null());
            assert!((exports.texture_create_gdi)(null, 0, 0).is_null());
            assert!((exports.texture_get_dc)(null).is_null());
            (exports.texture_release_dc)(null);
        }
        assert_eq!(y as usize, 0xaa, "a NULL device leaves tex_y alone");
        assert_eq!(uv as usize, 0xbb, "a NULL device leaves tex_uv alone");
    });
}

/// Shared-texture, sync, loss-callback and fast-clear exports tolerate NULL
/// handles and unknown texture tokens.
#[test]
fn null_shared_sync_and_loss_inputs() {
    isolated(module_path!(), "null_shared_sync_and_loss_inputs", || {
        let exports = Exports::load(dll::load());
        let null = std::ptr::null_mut();
        // An unknown token stands in for a non-2D texture: the safe arm must
        // reject it without dereferencing anything.
        let fake = std::ptr::without_provenance_mut::<c_void>(0x20);
        let callbacks = GsDeviceLoss {
            device_loss_release: None,
            device_loss_rebuild: None,
            data: null,
        };
        // SAFETY: every handle is NULL or an opaque token the safe arms do
        // not dereference; `callbacks` is a valid `gs_device_loss`.
        unsafe {
            assert!((exports.texture_open_shared)(null, 0).is_null());
            assert!((exports.texture_open_shared)(null, GS_INVALID_HANDLE).is_null());
            assert!((exports.texture_open_nt_shared)(null, 0).is_null());
            assert!((exports.texture_open_nt_shared)(null, GS_INVALID_HANDLE).is_null());
            assert_eq!((exports.texture_get_shared_handle)(null), GS_INVALID_HANDLE);
            assert!((exports.texture_wrap_obj)(null, null).is_null());
            assert!((exports.texture_wrap_obj)(null, fake).is_null());
            assert_eq!((exports.texture_acquire_sync)(null, 0, 0), -1);
            assert_eq!((exports.texture_acquire_sync)(fake, 0, 0), -1);
            assert_eq!((exports.texture_release_sync)(null, 0), -1);
            assert_eq!((exports.texture_release_sync)(fake, 0), -1);
            assert!(!(exports.can_adapter_fast_clear)(null));
            (exports.register_loss_callbacks)(null, &callbacks);
            (exports.register_loss_callbacks)(null, std::ptr::null());
            (exports.unregister_loss_callbacks)(null, null);
            (exports.unregister_loss_callbacks)(null, fake);
        }
    });
}

/// A GDI texture hands out a DC that is released before the texture dies,
/// and the whole round trip returns the live allocation count to its start.
#[test]
fn gdi_texture_round_trip() {
    isolated(module_path!(), "gdi_texture_round_trip", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let allocs_before = live_allocs();
        // SAFETY: `device` is live; the DC is released and the texture
        // destroyed before the device.
        unsafe {
            let texture = (exports.texture_create_gdi)(device, 4, 4);
            assert!(
                !texture.is_null(),
                "device_texture_create_gdi returned NULL"
            );
            assert_eq!((exports.get_texture_type)(texture), GS_TEXTURE_2D);
            assert_eq!((exports.texture_width)(texture), 4);
            assert_eq!((exports.texture_height)(texture), 4);
            let dc = (exports.texture_get_dc)(texture);
            assert!(!dc.is_null(), "a GDI-compatible texture must hand out a DC");
            (exports.texture_release_dc)(texture);
            (exports.texture_destroy)(texture);
        }
        assert_eq!(live_allocs(), allocs_before, "the GDI round trip leaked");
        // SAFETY: the device is still live and every texture is destroyed.
        unsafe { (exports.destroy)(device) };
    });
}

/// One two-plane format's create contract: an available format fills both
/// planes with 2D textures (the chroma plane at half size) that destroy
/// cleanly; an unavailable one leaves both out-params untouched, because C
/// checks support before zeroing them.
///
/// # Safety
/// `device` must be a live D3D11 device.
unsafe fn check_planar_create(
    exports: &Exports,
    device: *mut c_void,
    available: bool,
    create: unsafe extern "C" fn(
        *mut c_void,
        *mut *mut c_void,
        *mut *mut c_void,
        u32,
        u32,
        u32,
    ) -> bool,
    sentinel_y: usize,
    sentinel_uv: usize,
    label: &str,
) {
    let mut y: *mut c_void = std::ptr::without_provenance_mut(sentinel_y);
    let mut uv: *mut c_void = std::ptr::without_provenance_mut(sentinel_uv);
    // SAFETY: the caller guarantees a live device; the out-params are valid.
    let created = unsafe { create(device, &mut y, &mut uv, 4, 4, 0) };
    if !available {
        assert!(!created, "{label} is unavailable but create succeeded");
        assert_eq!(y as usize, sentinel_y, "an unsupported create leaves tex_y");
        assert_eq!(
            uv as usize, sentinel_uv,
            "an unsupported create leaves tex_uv"
        );
        return;
    }
    assert!(created, "{label} is available but create failed");
    assert!(!y.is_null(), "{label} create left tex_y NULL");
    assert!(!uv.is_null(), "{label} create left tex_uv NULL");
    // SAFETY: both planes are the textures the export just created.
    unsafe {
        assert_eq!((exports.get_texture_type)(y), GS_TEXTURE_2D);
        assert_eq!((exports.texture_width)(y), 4);
        assert_eq!((exports.texture_height)(y), 4);
        assert_eq!((exports.texture_width)(uv), 2, "the UV plane is half width");
        assert_eq!(
            (exports.texture_height)(uv),
            2,
            "the UV plane is half height"
        );
        (exports.texture_destroy)(uv);
        (exports.texture_destroy)(y);
    }
}

/// NV12/P010 availability matches the create exports: both planes are
/// created and destroyed when available, and an unsupported device leaves
/// the out-params untouched (C checks support before zeroing them).
#[test]
fn nv12_and_p010_textures() {
    isolated(module_path!(), "nv12_and_p010_textures", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let allocs_before = live_allocs();
        // SAFETY: `device` is live; the helpers destroy every texture they
        // create before the device, and the out-params are valid.
        unsafe {
            let nv12 = (exports.nv12_available)(device);
            assert_eq!(
                nv12,
                (exports.nv12_available)(device),
                "nv12 flag is stable"
            );
            let p010 = (exports.p010_available)(device);
            assert_eq!(
                p010,
                (exports.p010_available)(device),
                "p010 flag is stable"
            );

            check_planar_create(
                &exports,
                device,
                nv12,
                exports.texture_create_nv12,
                0x1,
                0x2,
                "nv12",
            );
            check_planar_create(
                &exports,
                device,
                p010,
                exports.texture_create_p010,
                0x3,
                0x4,
                "p010",
            );

            // Stage surfaces have no support gate of their own, so only ask
            // for one when the matching two-plane format exists.
            if nv12 {
                let stage = (exports.stagesurface_create_nv12)(device, 4, 4);
                assert!(!stage.is_null(), "device_stagesurface_create_nv12 failed");
                (exports.stage_destroy)(stage);
            }
            if p010 {
                let stage = (exports.stagesurface_create_p010)(device, 4, 4);
                assert!(!stage.is_null(), "device_stagesurface_create_p010 failed");
                (exports.stage_destroy)(stage);
            }
        }
        assert_eq!(
            live_allocs(),
            allocs_before,
            "the planar texture round trip leaked"
        );
        // SAFETY: the device is still live and every texture is destroyed.
        unsafe { (exports.destroy)(device) };
    });
}

/// A `GS_SHARED_TEX` texture reports a legacy shared handle that the same
/// device can open again.
#[test]
fn shared_texture_round_trip() {
    isolated(module_path!(), "shared_texture_round_trip", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let allocs_before = live_allocs();
        // SAFETY: `device` is live; both textures are destroyed before it.
        unsafe {
            let texture =
                (exports.texture_create)(device, 4, 4, GS_BGRA, 1, std::ptr::null(), GS_SHARED_TEX);
            assert!(!texture.is_null(), "GS_SHARED_TEX create failed");
            let handle = (exports.texture_get_shared_handle)(texture);
            assert_ne!(
                handle, GS_INVALID_HANDLE,
                "a shared texture must report a handle"
            );
            let opened = (exports.texture_open_shared)(device, handle);
            assert!(!opened.is_null(), "device_texture_open_shared failed");
            assert_eq!((exports.get_texture_type)(opened), GS_TEXTURE_2D);
            assert_eq!((exports.texture_width)(opened), 4);
            assert_eq!((exports.texture_height)(opened), 4);
            assert_eq!(
                (exports.texture_get_shared_handle)(opened),
                handle,
                "the opened texture keeps the handle it was opened from"
            );
            (exports.texture_destroy)(opened);
            (exports.texture_destroy)(texture);
        }
        assert_eq!(
            live_allocs(),
            allocs_before,
            "the shared texture round trip leaked"
        );
        // SAFETY: the device is still live and every texture is destroyed.
        unsafe { (exports.destroy)(device) };
    });
}

/// A `GS_SHARED_KM_TEX` texture starts acquired on key 0; the sync exports
/// release and re-acquire it, and reject a non-2D texture.
#[test]
fn keyed_mutex_sync_round_trip() {
    isolated(module_path!(), "keyed_mutex_sync_round_trip", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        // SAFETY: `device` is live; every texture is destroyed before it and
        // the sync calls use key 0 with a zero timeout (never INFINITE).
        unsafe {
            let texture = (exports.texture_create)(
                device,
                4,
                4,
                GS_BGRA,
                1,
                std::ptr::null(),
                GS_SHARED_KM_TEX,
            );
            assert!(!texture.is_null(), "GS_SHARED_KM_TEX create failed");
            assert_ne!(
                (exports.texture_get_shared_handle)(texture),
                GS_INVALID_HANDLE,
                "a keyed-mutex texture must report a handle"
            );
            assert_eq!(
                (exports.texture_acquire_sync)(texture, 0, 0),
                0,
                "the constructor already holds key 0"
            );
            assert_eq!((exports.texture_release_sync)(texture, 0), 0);
            (exports.texture_destroy)(texture);

            let volume =
                (exports.voltexture_create)(device, 4, 4, 2, GS_BGRA, 1, std::ptr::null(), 0);
            assert!(!volume.is_null(), "volume create failed");
            assert_eq!(
                (exports.texture_acquire_sync)(volume, 0, 0),
                -1,
                "sync only applies to 2D textures"
            );
            assert_eq!((exports.texture_release_sync)(volume, 0), -1);
            (exports.voltexture_destroy)(volume);
        }
        // SAFETY: the device is still live and every texture is destroyed.
        unsafe { (exports.destroy)(device) };
    });
}

/// `device_texture_wrap_obj` wraps a texture COM object obtained from the
/// same live texture, and the wrapper reports the wrapped dimensions.
#[test]
fn wrapped_texture_round_trip() {
    isolated(module_path!(), "wrapped_texture_round_trip", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let allocs_before = live_allocs();
        // SAFETY: `device` is live; the object comes from a live texture on
        // the same device, and both textures are destroyed before the device.
        unsafe {
            let texture = (exports.texture_create)(device, 4, 4, GS_BGRA, 1, std::ptr::null(), 0);
            assert!(!texture.is_null(), "texture create failed");
            let obj = (exports.texture_obj)(texture);
            assert!(!obj.is_null(), "gs_texture_get_obj returned NULL");
            let wrapped = (exports.texture_wrap_obj)(device, obj);
            assert!(!wrapped.is_null(), "device_texture_wrap_obj returned NULL");
            assert_eq!((exports.get_texture_type)(wrapped), GS_TEXTURE_2D);
            assert_eq!((exports.texture_width)(wrapped), 4);
            assert_eq!((exports.texture_height)(wrapped), 4);
            (exports.texture_destroy)(wrapped);
            (exports.texture_destroy)(texture);
        }
        assert_eq!(
            live_allocs(),
            allocs_before,
            "the wrapped texture round trip leaked"
        );
        // SAFETY: the device is still live and every texture is destroyed.
        unsafe { (exports.destroy)(device) };
    });
}

/// A plain 2D texture is neither GDI-compatible nor shared.
#[test]
fn non_gdi_texture_queries() {
    isolated(module_path!(), "non_gdi_texture_queries", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        // SAFETY: `device` is live; the texture is destroyed before it.
        unsafe {
            let texture = (exports.texture_create)(device, 4, 4, GS_BGRA, 1, std::ptr::null(), 0);
            assert!(!texture.is_null(), "texture create failed");
            assert!(
                (exports.texture_get_dc)(texture).is_null(),
                "a plain texture has no DC"
            );
            (exports.texture_release_dc)(texture);
            assert_eq!(
                (exports.texture_get_shared_handle)(texture),
                GS_INVALID_HANDLE,
                "a plain texture has no shared handle"
            );
            (exports.texture_destroy)(texture);
        }
        // SAFETY: the device is still live and the texture is destroyed.
        unsafe { (exports.destroy)(device) };
    });
}

/// Loss callbacks register and unregister with a sentinel `data`, including
/// NULL data and a NULL callback struct; no device loss is forced.
#[test]
fn loss_callbacks_on_live_device() {
    isolated(module_path!(), "loss_callbacks_on_live_device", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let sentinel = std::ptr::without_provenance_mut::<c_void>(0x5a5a);
        let callbacks = GsDeviceLoss {
            device_loss_release: Some(noop_loss_release),
            device_loss_rebuild: Some(noop_loss_rebuild),
            data: sentinel,
        };
        let null_callbacks = GsDeviceLoss {
            device_loss_release: None,
            device_loss_rebuild: None,
            data: std::ptr::null_mut(),
        };
        // SAFETY: `device` is live and both callback structs are valid for
        // the duration of the calls; registering does not invoke them.
        unsafe {
            (exports.register_loss_callbacks)(device, &callbacks);
            (exports.unregister_loss_callbacks)(device, sentinel);
            (exports.register_loss_callbacks)(device, &null_callbacks);
            (exports.unregister_loss_callbacks)(device, std::ptr::null_mut());
            (exports.unregister_loss_callbacks)(device, sentinel);
            (exports.register_loss_callbacks)(device, std::ptr::null());
        }
        // SAFETY: the device is still live.
        unsafe { (exports.destroy)(device) };
    });
}

/// The fast-clear query is vendor dependent; it must return a stable bool
/// without crashing.
#[test]
fn adapter_fast_clear_query() {
    isolated(module_path!(), "adapter_fast_clear_query", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        // SAFETY: `device` is live.
        let fast_clear = unsafe { (exports.can_adapter_fast_clear)(device) };
        // SAFETY: the device is still live.
        unsafe {
            assert_eq!(
                (exports.can_adapter_fast_clear)(device),
                fast_clear,
                "the fast-clear query is stable for one device"
            );
            (exports.destroy)(device);
        }
        eprintln!("adapter fast clear: {fast_clear}");
    });
}

/// The duplicator is created only when monitor 0 has a desktop output; a
/// NULL duplicator (headless/RDP/Wine) is a skip, and every getter is
/// called at most once on a live duplicator.
#[test]
fn duplicator_live_device_basics() {
    isolated(module_path!(), "duplicator_live_device_basics", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let mut info = GsMonitorInfo {
            rotation_degrees: -1,
            x: 0,
            y: 0,
            cx: 0,
            cy: 0,
        };
        // SAFETY: `device` is live and `info` is a valid out-param.
        let has_output = unsafe { (exports.get_duplicator_monitor_info)(device, 0, &mut info) };
        if !has_output {
            eprintln!("skipping duplicator body: no monitor 0 desktop output");
            // SAFETY: the device is still live.
            unsafe { (exports.destroy)(device) };
            return;
        }
        assert!(
            [0, 90, 180, 270].contains(&info.rotation_degrees),
            "unexpected rotation {}",
            info.rotation_degrees
        );
        assert!(
            info.cx > 0 && info.cy > 0,
            "monitor 0 has an empty rectangle"
        );
        // SAFETY: `device` is live; the monitor token is never dereferenced
        // and only compared against the enumerated outputs.
        unsafe {
            assert_eq!(
                (exports.duplicator_get_monitor_index)(device, std::ptr::null_mut()),
                -1,
                "a NULL monitor is not an output"
            );
            let unknown = std::ptr::without_provenance_mut::<c_void>(0x1234);
            assert_eq!(
                (exports.duplicator_get_monitor_index)(device, unknown),
                -1,
                "an HMONITOR that is not an output has index -1"
            );
            let duplicator = (exports.duplicator_create)(device, 0);
            if duplicator.is_null() {
                eprintln!("skipping duplicator body: device_duplicator_create returned NULL");
            } else {
                // One non-blocking AcquireNextFrame(0); either result is fine.
                let _ = (exports.duplicator_update_frame)(duplicator);
                let texture = (exports.duplicator_get_texture)(duplicator);
                if !texture.is_null() {
                    assert_eq!((exports.get_texture_type)(texture), GS_TEXTURE_2D);
                }
                let color_space = (exports.duplicator_get_color_space)(duplicator);
                assert!(
                    (0..=3).contains(&color_space),
                    "unexpected color space {color_space}"
                );
                let white = (exports.duplicator_get_sdr_white_level)(duplicator);
                assert!(
                    white.is_finite() && white > 0.0,
                    "unexpected SDR white level {white}"
                );
                (exports.duplicator_destroy)(duplicator);
            }
            (exports.destroy)(device);
        }
    });
}

/// The real `device_create` runs `HasBadNV12Output` on a qualifying adapter
/// before the NV12/P010 gate is published. On this hardware host (AMD RX
/// 6600) the probe draws both planes, reads the staged UV start byte, returns
/// false and keeps both formats enabled; the flags stay stable and device
/// destruction completes without hanging. Hosts that take the WARP, missing
/// `ID3D11Device1` or no-extended-sharing early return report both false.
/// The bad-driver `true` branch is covered by the Tier 1 state-machine tests.
#[test]
fn nv12_probe_keeps_formats_on_healthy_device() {
    isolated(
        module_path!(),
        "nv12_probe_keeps_formats_on_healthy_device",
        || {
            let exports = Exports::load(dll::load());
            let allocs_before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` is live until destroyed below; the accessors and
            // destroy return plain scalars and tolerate the handle.
            unsafe {
                let nv12 = (exports.nv12_available)(device);
                let p010 = (exports.p010_available)(device);
                assert!(
                    !p010 || nv12,
                    "P010 availability requires NV12 availability"
                );
                assert_eq!(
                    (exports.nv12_available)(device),
                    nv12,
                    "nv12 flag is stable"
                );
                assert_eq!(
                    (exports.p010_available)(device),
                    p010,
                    "p010 flag is stable"
                );
                (exports.destroy)(device);
            }
            assert_eq!(
                live_allocs(),
                allocs_before,
                "device create/destroy with the NV12 probe leaked libobs allocations"
            );
        },
    );
}
