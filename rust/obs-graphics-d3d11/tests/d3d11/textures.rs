//! The D3D11 2D-texture, sampler, stage-surface, copy/stage, render-state
//! and projection exports (`device_texture_create` ... `device_frustum`,
//! `gs_texture_*`, `gs_stagesurface_*`, `gs_samplerstate_destroy`): the
//! renderer's path from an uploaded texture to a CPU-readable stage
//! surface, plus the raster/depth/stencil and viewport/projection state a
//! later draw slice will commit (`libobs-d3d11/d3d11-subsystem.cpp.hpp`,
//! `libobs-d3d11/d3d11-texture2d.cpp.hpp`,
//! `libobs-d3d11/d3d11-samplerstate.cpp.hpp`,
//! `libobs-d3d11/d3d11-stagesurf.cpp.hpp`).
//!
//! Each test runs in a child process (`super::isolated`): a `todo!()` or
//! panic inside an `extern "C"` export aborts the process rather than
//! failing just that case. The NULL-handle cases run on every host; the
//! device-dependent bodies use `create_device`'s contract and skip when
//! there is no usable DXGI factory or D3D11 device (CI's Wine lane).

use std::ffi::{c_int, c_void};

use obs_util::ffi::bmem::bnum_allocs;

use super::{dll, dxgi_probe, isolated};

/// `GS_SUCCESS` / `GS_ERROR_NOT_SUPPORTED` (`libobs/graphics/graphics.h:475-478`).
const GS_SUCCESS: c_int = 0;
const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// `enum gs_texture_type` (`libobs/graphics/graphics.h:185-189`).
const GS_TEXTURE_2D: c_int = 0;
/// `enum gs_color_format` (`libobs/graphics/graphics.h:56-80`).
const GS_UNKNOWN: c_int = 0;
const GS_RGBA: c_int = 3;
/// `enum gs_cull_mode` (`libobs/graphics/graphics.h:102-106`).
const GS_BACK: c_int = 0;
const GS_FRONT: c_int = 1;
/// `enum gs_depth_test` (`libobs/graphics/graphics.h:130-139`).
const GS_LESS: c_int = 1;
const GS_ALWAYS: c_int = 7;
/// `enum gs_stencil_side` (`libobs/graphics/graphics.h:141-145`).
const GS_STENCIL_FRONT: c_int = 1;
const GS_STENCIL_BACK: c_int = 2;
const GS_STENCIL_BOTH: c_int = 3;
/// `enum gs_stencil_op_type` (`libobs/graphics/graphics.h:147-154`).
const GS_KEEP: c_int = 0;
const GS_REPLACE: c_int = 3;
/// `enum gs_sample_filter` / `enum gs_address_mode`
/// (`libobs/graphics/graphics.h:165-183`).
const GS_FILTER_POINT: c_int = 0;
const GS_FILTER_LINEAR: c_int = 1;
const GS_FILTER_ANISOTROPIC: c_int = 2;
const GS_ADDRESS_CLAMP: c_int = 0;
const GS_ADDRESS_WRAP: c_int = 1;
const GS_ADDRESS_BORDER: c_int = 3;
/// Texture flags (`libobs/graphics/graphics.h:462-470`).
const GS_DYNAMIC: u32 = 1 << 1;
const GS_RENDER_TARGET: u32 = 1 << 2;
const GS_SHARED_TEX: u32 = 1 << 5;
const GS_SHARED_KM_TEX: u32 = 1 << 6;
/// `GS_CLEAR_COLOR` (`libobs/graphics/graphics.h:687-689`).
const GS_CLEAR_COLOR: u32 = 1;

/// `struct gs_rect` (`libobs/graphics/graphics.h:258-263`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GsRect {
    x: c_int,
    y: c_int,
    cx: c_int,
    cy: c_int,
}

const _: () = assert!(std::mem::size_of::<GsRect>() == 16);

/// `struct gs_sampler_info` (`libobs/graphics/graphics.h:242-249`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct SamplerInfo {
    filter: c_int,
    address_u: c_int,
    address_v: c_int,
    address_w: c_int,
    max_anisotropy: c_int,
    border_color: u32,
}

const _: () = assert!(std::mem::size_of::<SamplerInfo>() == 24);

/// `struct vec4` (`libobs/graphics/vec4.h:32-40`): four floats.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Vec4 {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

const _: () = assert!(std::mem::size_of::<Vec4>() == 16);

/// The 41 scoped exports plus the two lifecycle exports the device bodies
/// need (`libobs/graphics/graphics-internal.h`).
struct Exports {
    create: unsafe extern "C" fn(*mut *mut c_void, u32) -> c_int,
    destroy: unsafe extern "C" fn(*mut c_void),
    clear: unsafe extern "C" fn(*mut c_void, u32, *const Vec4, f32, u8),
    set_render_target: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    texture_create: unsafe extern "C" fn(
        *mut c_void,
        u32,
        u32,
        c_int,
        u32,
        *const *const u8,
        u32,
    ) -> *mut c_void,
    stagesurface_create: unsafe extern "C" fn(*mut c_void, u32, u32, c_int) -> *mut c_void,
    samplerstate_create: unsafe extern "C" fn(*mut c_void, *const SamplerInfo) -> *mut c_void,
    get_texture_type: unsafe extern "C" fn(*const c_void) -> c_int,
    load_texture: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int),
    load_samplerstate: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int),
    load_default_samplerstate: unsafe extern "C" fn(*mut c_void, bool, c_int),
    copy_texture: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    copy_texture_region:
        unsafe extern "C" fn(*mut c_void, *mut c_void, u32, u32, *mut c_void, u32, u32, u32, u32),
    stage_texture: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    set_cull_mode: unsafe extern "C" fn(*mut c_void, c_int),
    get_cull_mode: unsafe extern "C" fn(*const c_void) -> c_int,
    enable_blending: unsafe extern "C" fn(*mut c_void, bool),
    enable_depth_test: unsafe extern "C" fn(*mut c_void, bool),
    enable_stencil_test: unsafe extern "C" fn(*mut c_void, bool),
    enable_stencil_write: unsafe extern "C" fn(*mut c_void, bool),
    enable_color: unsafe extern "C" fn(*mut c_void, bool, bool, bool, bool),
    depth_function: unsafe extern "C" fn(*mut c_void, c_int),
    stencil_function: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    stencil_op: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int),
    set_viewport: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int),
    get_viewport: unsafe extern "C" fn(*const c_void, *mut GsRect),
    set_scissor_rect: unsafe extern "C" fn(*mut c_void, *const GsRect),
    ortho: unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32),
    frustum: unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32),
    projection_push: unsafe extern "C" fn(*mut c_void),
    projection_pop: unsafe extern "C" fn(*mut c_void),
    texture_destroy: unsafe extern "C" fn(*mut c_void),
    texture_width: unsafe extern "C" fn(*const c_void) -> u32,
    texture_height: unsafe extern "C" fn(*const c_void) -> u32,
    texture_format: unsafe extern "C" fn(*const c_void) -> c_int,
    texture_map: unsafe extern "C" fn(*mut c_void, *mut *mut u8, *mut u32) -> bool,
    texture_unmap: unsafe extern "C" fn(*mut c_void),
    texture_obj: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    stage_destroy: unsafe extern "C" fn(*mut c_void),
    stage_width: unsafe extern "C" fn(*const c_void) -> u32,
    stage_height: unsafe extern "C" fn(*const c_void) -> u32,
    stage_format: unsafe extern "C" fn(*const c_void) -> c_int,
    stage_map: unsafe extern "C" fn(*mut c_void, *mut *mut u8, *mut u32) -> bool,
    stage_unmap: unsafe extern "C" fn(*mut c_void),
    sampler_destroy: unsafe extern "C" fn(*mut c_void),
}

impl Exports {
    fn load(module: *mut c_void) -> Self {
        Self {
            create: resolve(module, "device_create"),
            destroy: resolve(module, "device_destroy"),
            clear: resolve(module, "device_clear"),
            set_render_target: resolve(module, "device_set_render_target"),
            texture_create: resolve(module, "device_texture_create"),
            stagesurface_create: resolve(module, "device_stagesurface_create"),
            samplerstate_create: resolve(module, "device_samplerstate_create"),
            get_texture_type: resolve(module, "device_get_texture_type"),
            load_texture: resolve(module, "device_load_texture"),
            load_samplerstate: resolve(module, "device_load_samplerstate"),
            load_default_samplerstate: resolve(module, "device_load_default_samplerstate"),
            copy_texture: resolve(module, "device_copy_texture"),
            copy_texture_region: resolve(module, "device_copy_texture_region"),
            stage_texture: resolve(module, "device_stage_texture"),
            set_cull_mode: resolve(module, "device_set_cull_mode"),
            get_cull_mode: resolve(module, "device_get_cull_mode"),
            enable_blending: resolve(module, "device_enable_blending"),
            enable_depth_test: resolve(module, "device_enable_depth_test"),
            enable_stencil_test: resolve(module, "device_enable_stencil_test"),
            enable_stencil_write: resolve(module, "device_enable_stencil_write"),
            enable_color: resolve(module, "device_enable_color"),
            depth_function: resolve(module, "device_depth_function"),
            stencil_function: resolve(module, "device_stencil_function"),
            stencil_op: resolve(module, "device_stencil_op"),
            set_viewport: resolve(module, "device_set_viewport"),
            get_viewport: resolve(module, "device_get_viewport"),
            set_scissor_rect: resolve(module, "device_set_scissor_rect"),
            ortho: resolve(module, "device_ortho"),
            frustum: resolve(module, "device_frustum"),
            projection_push: resolve(module, "device_projection_push"),
            projection_pop: resolve(module, "device_projection_pop"),
            texture_destroy: resolve(module, "gs_texture_destroy"),
            texture_width: resolve(module, "gs_texture_get_width"),
            texture_height: resolve(module, "gs_texture_get_height"),
            texture_format: resolve(module, "gs_texture_get_color_format"),
            texture_map: resolve(module, "gs_texture_map"),
            texture_unmap: resolve(module, "gs_texture_unmap"),
            texture_obj: resolve(module, "gs_texture_get_obj"),
            stage_destroy: resolve(module, "gs_stagesurface_destroy"),
            stage_width: resolve(module, "gs_stagesurface_get_width"),
            stage_height: resolve(module, "gs_stagesurface_get_height"),
            stage_format: resolve(module, "gs_stagesurface_get_color_format"),
            stage_map: resolve(module, "gs_stagesurface_map"),
            stage_unmap: resolve(module, "gs_stagesurface_unmap"),
            sampler_destroy: resolve(module, "gs_samplerstate_destroy"),
        }
    }
}
/// field pins (`libobs/graphics/graphics-internal.h`).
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
    unsafe { bnum_allocs() }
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
        eprintln!("skipping device-dependent texture assertions: device_create returned {code}");
        None
    }
}

/// A sampler descriptor the graphics-side `gs_samplerstate_create` builds.
fn sampler_info(
    filter: c_int,
    address: c_int,
    max_anisotropy: c_int,
    border_color: u32,
) -> SamplerInfo {
    SamplerInfo {
        filter,
        address_u: address,
        address_v: address,
        address_w: address,
        max_anisotropy,
        border_color,
    }
}

/// Exercises the NULL-handle factories, loads, copy/stage calls, state
/// setters and viewport/projection exports.
///
/// # Safety
/// `null` is NULL; every NULL-handle export returns the documented zero
/// value (or does nothing) without dereferencing it, and the viewport
/// out-param is a live stack local.
unsafe fn null_handles_factories_and_state(
    exports: &Exports,
    null: *mut c_void,
    info: &SamplerInfo,
) {
    // SAFETY: per the contract above.
    unsafe {
        assert!(
            (exports.texture_create)(null, 64, 64, GS_RGBA, 1, std::ptr::null(), 0).is_null(),
            "device_texture_create(NULL, ...) must return NULL"
        );
        assert!(
            (exports.stagesurface_create)(null, 64, 64, GS_RGBA).is_null(),
            "device_stagesurface_create(NULL, ...) must return NULL"
        );
        assert!(
            (exports.samplerstate_create)(null, info).is_null(),
            "device_samplerstate_create(NULL, ...) must return NULL"
        );
        assert!(
            (exports.samplerstate_create)(null, std::ptr::null()).is_null(),
            "device_samplerstate_create(NULL, NULL) must return NULL"
        );
        assert_eq!(
            (exports.get_texture_type)(std::ptr::null()),
            GS_TEXTURE_2D,
            "device_get_texture_type(NULL) must be GS_TEXTURE_2D"
        );
        (exports.load_texture)(null, null, 0);
        (exports.load_texture)(null, null, -1);
        (exports.load_texture)(null, null, 8);
        (exports.load_samplerstate)(null, null, 0);
        (exports.load_default_samplerstate)(null, false, 0);

        (exports.copy_texture)(null, null, null);
        (exports.copy_texture_region)(null, null, 0, 0, null, 0, 0, 0, 0);
        (exports.stage_texture)(null, null, null);

        (exports.set_cull_mode)(null, GS_FRONT);
        assert_eq!(
            (exports.get_cull_mode)(null),
            GS_BACK,
            "device_get_cull_mode(NULL) must be GS_BACK"
        );
        (exports.enable_blending)(null, true);
        (exports.enable_depth_test)(null, true);
        (exports.enable_stencil_test)(null, true);
        (exports.enable_stencil_write)(null, true);
        (exports.enable_color)(null, true, true, true, true);
        (exports.depth_function)(null, GS_LESS);
        (exports.stencil_function)(null, GS_STENCIL_BOTH, GS_ALWAYS);
        (exports.stencil_op)(null, GS_STENCIL_FRONT, GS_KEEP, GS_KEEP, GS_REPLACE);

        (exports.set_viewport)(null, 0, 0, 64, 64);
        let mut rect = GsRect {
            x: 7,
            y: 9,
            cx: 11,
            cy: 13,
        };
        (exports.get_viewport)(null, &mut rect);
        assert_eq!(
            rect,
            GsRect {
                x: 7,
                y: 9,
                cx: 11,
                cy: 13,
            },
            "device_get_viewport(NULL, ...) must not write"
        );
        (exports.get_viewport)(null, std::ptr::null_mut());
        (exports.set_scissor_rect)(null, std::ptr::null());
        (exports.ortho)(null, -1.0, 1.0, -1.0, 1.0, 0.1, 100.0);
        (exports.frustum)(null, -1.0, 1.0, -1.0, 1.0, 0.1, 100.0);
        (exports.projection_push)(null);
        (exports.projection_pop)(null);
    }
}

/// Exercises the NULL-handle texture/stage-surface accessors, map/unmap
/// and destroy exports.
///
/// # Safety
/// `null` is NULL; accessors return zero/false without writing, the map
/// calls take valid stack out-params and must leave them untouched, and
/// destroy is a no-op.
unsafe fn null_handles_accessors_and_destroy(exports: &Exports, null: *mut c_void) {
    // SAFETY: per the contract above.
    unsafe {
        assert_eq!((exports.texture_width)(std::ptr::null()), 0);
        assert_eq!((exports.texture_height)(std::ptr::null()), 0);
        assert_eq!((exports.texture_format)(std::ptr::null()), GS_UNKNOWN);
        assert!((exports.texture_obj)(std::ptr::null()).is_null());
        let mut ptr: *mut u8 = std::ptr::without_provenance_mut(0x1234);
        let mut linesize = 0x5678u32;
        assert!(
            !(exports.texture_map)(null, &mut ptr, &mut linesize),
            "gs_texture_map(NULL, ...) must be false"
        );
        assert_eq!((ptr as usize, linesize), (0x1234, 0x5678));
        let ptr2: *mut u8 = std::ptr::without_provenance_mut(0x1234);
        let mut linesize2 = 0x5678u32;
        assert!(
            !(exports.texture_map)(null, std::ptr::null_mut(), &mut linesize2),
            "gs_texture_map with a NULL out-pointer must be false"
        );
        assert_eq!((ptr2 as usize, linesize2), (0x1234, 0x5678));
        (exports.texture_unmap)(null);

        assert_eq!((exports.stage_width)(std::ptr::null()), 0);
        assert_eq!((exports.stage_height)(std::ptr::null()), 0);
        assert_eq!((exports.stage_format)(std::ptr::null()), GS_UNKNOWN);
        let mut data: *mut u8 = std::ptr::without_provenance_mut(0x1234);
        let mut stride = 0x5678u32;
        assert!(
            !(exports.stage_map)(null, &mut data, &mut stride),
            "gs_stagesurface_map(NULL, ...) must be false"
        );
        assert_eq!((data as usize, stride), (0x1234, 0x5678));
        assert!(
            !(exports.stage_map)(null, &mut data, std::ptr::null_mut()),
            "gs_stagesurface_map with a NULL out-pointer must be false"
        );
        assert_eq!((data as usize, stride), (0x1234, 0x5678));
        (exports.stage_unmap)(null);

        (exports.texture_destroy)(null);
        (exports.stage_destroy)(null);
        (exports.sampler_destroy)(null);
    }
}

#[test]
fn null_handles_return_documented_values() {
    isolated(
        module_path!(),
        "null_handles_return_documented_values",
        || {
            let exports = Exports::load(dll::load());
            let allocs_before = live_allocs();
            let null: *mut c_void = std::ptr::null_mut();
            let info = sampler_info(GS_FILTER_POINT, GS_ADDRESS_WRAP, 1, 0);
            // SAFETY: every call passes NULL handles, whose documented safe arms
            // return the zero value or do nothing; the local out-params are
            // valid stack values and must be left untouched by the map calls.
            unsafe {
                null_handles_factories_and_state(&exports, null, &info);
                null_handles_accessors_and_destroy(&exports, null);
            }
            assert_eq!(
                live_allocs(),
                allocs_before,
                "NULL-handle exports must not allocate"
            );
        },
    );
}

/// Exercises the device's NULL-handle loads, viewport/scissor/projection
/// calls and raster/depth/stencil state setters.
///
/// # Safety
/// `device` is a live handle from `device_create`.
unsafe fn device_null_and_state_paths(exports: &Exports, device: *mut c_void) {
    // SAFETY: per the contract above; every handle passed to an export is
    // either NULL or one this backend created.
    unsafe {
        (exports.load_texture)(device, std::ptr::null_mut(), 0);
        (exports.load_texture)(device, std::ptr::null_mut(), 8);
        (exports.load_texture)(device, std::ptr::null_mut(), -1);
        (exports.load_samplerstate)(device, std::ptr::null_mut(), 0);
        (exports.load_samplerstate)(device, std::ptr::null_mut(), 0);
        (exports.load_default_samplerstate)(device, false, 0);

        (exports.set_viewport)(device, 0, 0, 64, 64);
        let mut rect = GsRect {
            x: 7,
            y: 9,
            cx: 11,
            cy: 13,
        };
        (exports.get_viewport)(device, &mut rect);
        assert_eq!(
            rect,
            GsRect {
                x: 0,
                y: 0,
                cx: 64,
                cy: 64,
            },
            "device_get_viewport returns the viewport just stored"
        );
        (exports.get_viewport)(device, std::ptr::null_mut());
        (exports.set_scissor_rect)(device, std::ptr::null());
        (exports.set_scissor_rect)(
            device,
            &GsRect {
                x: 1,
                y: 2,
                cx: 8,
                cy: 16,
            },
        );
        (exports.set_scissor_rect)(device, std::ptr::null());
        (exports.ortho)(device, -3.0, 5.0, -2.0, 4.0, 0.5, 100.0);
        (exports.frustum)(device, -3.0, 5.0, -2.0, 4.0, 0.5, 100.0);
        (exports.projection_push)(device);
        (exports.projection_push)(device);
        (exports.projection_pop)(device);
        (exports.projection_pop)(device);
        (exports.projection_pop)(device);

        (exports.set_cull_mode)(device, GS_FRONT);
        assert_eq!((exports.get_cull_mode)(device), GS_FRONT);
        (exports.set_cull_mode)(device, GS_FRONT);
        assert_eq!((exports.get_cull_mode)(device), GS_FRONT);
        (exports.set_cull_mode)(device, GS_BACK);
        assert_eq!((exports.get_cull_mode)(device), GS_BACK);
        (exports.enable_blending)(device, false);
        (exports.enable_blending)(device, true);
        (exports.enable_depth_test)(device, false);
        (exports.enable_depth_test)(device, true);
        (exports.enable_stencil_test)(device, true);
        (exports.enable_stencil_test)(device, false);
        (exports.enable_stencil_write)(device, false);
        (exports.enable_stencil_write)(device, true);
        (exports.enable_color)(device, true, true, true, true);
        (exports.enable_color)(device, false, true, false, true);
        (exports.depth_function)(device, GS_ALWAYS);
        (exports.depth_function)(device, GS_LESS);
        (exports.stencil_function)(device, GS_STENCIL_FRONT, GS_ALWAYS);
        (exports.stencil_function)(device, GS_STENCIL_BACK, GS_LESS);
        (exports.stencil_function)(device, 0, GS_ALWAYS);
        (exports.stencil_op)(device, GS_STENCIL_BOTH, GS_KEEP, GS_KEEP, GS_REPLACE);
        (exports.stencil_op)(device, 0, GS_KEEP, GS_KEEP, GS_KEEP);
    }
}

/// Exercises the failing creates and NULL-handle calls on a live device,
/// then destroys the device.
///
/// # Safety
/// `device` is a live handle from `device_create`; it is destroyed here
/// and must not be used again.
unsafe fn device_failure_paths_and_destroy(exports: &Exports, device: *mut c_void) {
    // SAFETY: per the contract above; every handle passed to an export is
    // either NULL or one this backend created.
    unsafe {
        assert!(
            (exports.texture_create)(device, 0, 0, GS_RGBA, 1, std::ptr::null(), 0).is_null(),
            "a zero-sized texture fails CreateTexture2D"
        );
        assert!(
            (exports.stagesurface_create)(device, 0, 0, GS_RGBA).is_null(),
            "a zero-sized stage surface fails CreateTexture2D"
        );
        assert!(
            (exports.samplerstate_create)(device, std::ptr::null()).is_null(),
            "a NULL sampler info returns NULL"
        );

        (exports.copy_texture)(device, std::ptr::null_mut(), std::ptr::null_mut());
        (exports.stage_texture)(device, std::ptr::null_mut(), std::ptr::null_mut());
        (exports.texture_destroy)(std::ptr::null_mut());
        (exports.stage_destroy)(std::ptr::null_mut());
        (exports.sampler_destroy)(std::ptr::null_mut());
        (exports.texture_unmap)(std::ptr::null_mut());
        (exports.stage_unmap)(std::ptr::null_mut());
        (exports.destroy)(device);
    }
}

#[test]
fn device_paths_tolerate_null_and_failure_cases() {
    isolated(
        module_path!(),
        "device_paths_tolerate_null_and_failure_cases",
        || {
            let exports = Exports::load(dll::load());
            let allocs_before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` came from `device_create` as GS_SUCCESS and is
            // destroyed at the end; every handle passed to an export is either
            // NULL or one this backend created.
            unsafe {
                device_null_and_state_paths(&exports, device);
                device_failure_paths_and_destroy(&exports, device);
            }
            assert_eq!(
                live_allocs(),
                allocs_before,
                "creating and destroying the device balances libobs allocations"
            );
        },
    );
}

#[test]
fn hardware_texture_clear_stage_and_map() {
    isolated(
        module_path!(),
        "hardware_texture_clear_stage_and_map",
        || {
            let exports = Exports::load(dll::load());
            let allocs_before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` is live; every created texture and surface is
            // destroyed before the device below.
            unsafe {
                let tex = (exports.texture_create)(
                    device,
                    8,
                    8,
                    GS_RGBA,
                    1,
                    std::ptr::null(),
                    GS_RENDER_TARGET,
                );
                assert!(!tex.is_null(), "a render-target texture must be created");
                assert_eq!((exports.get_texture_type)(tex), GS_TEXTURE_2D);
                assert_eq!((exports.texture_width)(tex), 8);
                assert_eq!((exports.texture_height)(tex), 8);
                assert_eq!((exports.texture_format)(tex), GS_RGBA);

                let color = Vec4 {
                    x: 0.25,
                    y: 0.5,
                    z: 0.75,
                    w: 1.0,
                };
                (exports.set_render_target)(device, tex, std::ptr::null_mut());
                (exports.clear)(device, GS_CLEAR_COLOR, &color, 1.0, 0);
                (exports.set_render_target)(device, std::ptr::null_mut(), std::ptr::null_mut());
                (exports.set_cull_mode)(device, GS_FRONT);
                (exports.set_cull_mode)(device, GS_BACK);
                (exports.load_texture)(device, tex, 1);
                assert_eq!(
                    (exports.get_texture_type)(tex),
                    GS_TEXTURE_2D,
                    "binding a texture does not change its type"
                );
                (exports.load_texture)(device, std::ptr::null_mut(), 1);
                (exports.set_viewport)(device, 1, 2, 64, 32);
                let mut rect = GsRect {
                    x: 7,
                    y: 9,
                    cx: 11,
                    cy: 13,
                };
                (exports.get_viewport)(device, &mut rect);
                assert_eq!(
                    rect,
                    GsRect {
                        x: 1,
                        y: 2,
                        cx: 64,
                        cy: 32,
                    }
                );
                (exports.set_viewport)(device, 0, 0, 8, 8);

                let surface = (exports.stagesurface_create)(device, 8, 8, GS_RGBA);
                assert!(!surface.is_null(), "an 8x8 stage surface must be created");
                assert_eq!((exports.stage_width)(surface), 8);
                assert_eq!((exports.stage_height)(surface), 8);
                assert_eq!((exports.stage_format)(surface), GS_RGBA);

                (exports.stage_texture)(device, surface, tex);
                let mut data: *mut u8 = std::ptr::null_mut();
                let mut linesize = 0u32;
                assert!(
                    (exports.stage_map)(surface, &mut data, &mut linesize),
                    "the stage surface is CPU-readable"
                );
                assert!(linesize >= 32, "each RGBA8 row is at least 32 bytes");
                for row in 0..8usize {
                    for col in 0..8usize {
                        let pixel = std::slice::from_raw_parts(
                            data.add(row * linesize as usize + col * 4),
                            4,
                        );
                        for (value, expected) in pixel.iter().zip([63u8, 127, 191, 255]) {
                            assert!(
                                value.abs_diff(expected) <= 1,
                                "the cleared RGBA value is {value}, expected about {expected}"
                            );
                        }
                    }
                }
                (exports.stage_unmap)(surface);
                assert!(!(exports.texture_obj)(tex).is_null());
                (exports.stage_destroy)(surface);
                (exports.texture_destroy)(tex);
                (exports.destroy)(device);
            }
            assert_eq!(
                live_allocs(),
                allocs_before,
                "texture and stage-surface destruction balances allocations"
            );
        },
    );
}

/// Creates, binds and destroys sampler states on a live device.
///
/// # Safety
/// `device` is a live handle from `device_create`.
unsafe fn samplers_on_device(exports: &Exports, device: *mut c_void) {
    // SAFETY: per the contract above; every created sampler is destroyed
    // before returning.
    unsafe {
        let info = sampler_info(GS_FILTER_LINEAR, GS_ADDRESS_CLAMP, 1, 0xff00_00ff);
        let sampler = (exports.samplerstate_create)(device, &info);
        assert!(!sampler.is_null(), "a linear CLAMP sampler must be created");
        (exports.load_samplerstate)(device, sampler, 0);
        (exports.load_samplerstate)(device, sampler, 0);
        (exports.load_samplerstate)(device, std::ptr::null_mut(), 0);
        (exports.load_samplerstate)(device, sampler, 1);
        (exports.sampler_destroy)(sampler);

        let aniso = sampler_info(GS_FILTER_ANISOTROPIC, GS_ADDRESS_BORDER, 8, 0);
        let sampler2 = (exports.samplerstate_create)(device, &aniso);
        if !sampler2.is_null() {
            (exports.sampler_destroy)(sampler2);
        }
    }
}

/// Creates a dynamic texture, fills it with the `[10, 20, 30, 40]` pixel
/// pattern through `gs_texture_map`, and returns the unmapped texture.
///
/// # Safety
/// `device` is a live handle from `device_create`; the returned texture
/// must be destroyed before the device.
unsafe fn upload_dynamic_texture(exports: &Exports, device: *mut c_void) -> *mut c_void {
    // SAFETY: per the contract above; the map writes stay inside the
    // mapped row pitch.
    unsafe {
        let dynamic =
            (exports.texture_create)(device, 4, 4, GS_RGBA, 1, std::ptr::null(), GS_DYNAMIC);
        assert!(!dynamic.is_null(), "a dynamic texture must be created");
        let mut data: *mut u8 = std::ptr::null_mut();
        let mut linesize = 0u32;
        assert!(
            (exports.texture_map)(dynamic, &mut data, &mut linesize),
            "a dynamic texture can be mapped for upload"
        );
        assert!(linesize >= 16);
        for row in 0..4usize {
            for col in 0..4usize {
                let pixel = data.add(row * linesize as usize + col * 4);
                std::ptr::copy_nonoverlapping([10u8, 20, 30, 40].as_ptr(), pixel, 4);
            }
        }
        (exports.texture_unmap)(dynamic);
        dynamic
    }
}

/// Copies `dynamic` into a render-target texture and a 4x4 stage surface,
/// reads the pattern back through `CopyResource` and `CopySubresourceRegion`,
/// and exercises the wrapped-coordinate and NULL-source copy paths. Returns
/// the created `(target, surface)` pair for the caller to destroy.
///
/// # Safety
/// `device` is a live handle from `device_create` and `dynamic` a texture
/// created on it; the returned handles must be destroyed before the device.
unsafe fn copy_stage_and_read_back(
    exports: &Exports,
    device: *mut c_void,
    dynamic: *mut c_void,
) -> (*mut c_void, *mut c_void) {
    // SAFETY: per the contract above; the readbacks read the first mapped
    // pixel of a live mapped stage surface.
    unsafe {
        let target =
            (exports.texture_create)(device, 4, 4, GS_RGBA, 1, std::ptr::null(), GS_RENDER_TARGET);
        assert!(!target.is_null(), "a render-target copy destination");
        (exports.copy_texture)(device, target, dynamic);
        let surface = (exports.stagesurface_create)(device, 4, 4, GS_RGBA);
        assert!(!surface.is_null());
        (exports.stage_texture)(device, surface, target);
        let mut readback: *mut u8 = std::ptr::null_mut();
        let mut stride = 0u32;
        assert!((exports.stage_map)(surface, &mut readback, &mut stride));
        let pixel = std::slice::from_raw_parts(readback, 4);
        assert_eq!(
            pixel,
            &[10, 20, 30, 40],
            "the uploaded pattern survives a copy"
        );
        (exports.stage_unmap)(surface);

        (exports.copy_texture_region)(device, target, 0, 0, dynamic, 0, 0, 4, 4);
        (exports.stage_texture)(device, surface, target);
        let mut readback2: *mut u8 = std::ptr::null_mut();
        let mut stride2 = 0u32;
        assert!((exports.stage_map)(surface, &mut readback2, &mut stride2));
        let pixel2 = std::slice::from_raw_parts(readback2, 4);
        assert_eq!(
            pixel2,
            &[10, 20, 30, 40],
            "the region copy transfers the pixels"
        );
        (exports.stage_unmap)(surface);

        // Wrapped source coordinate: src_x > width with src_w == 0 computes
        // copyWidth = width - src_x (wrapping) and rejects the too-large region.
        (exports.copy_texture_region)(device, target, 0, 0, dynamic, 9, 0, 0, 0);
        (exports.copy_texture_region)(device, target, 0, 0, std::ptr::null_mut(), 0, 0, 0, 0);
        (target, surface)
    }
}

/// Creates and immediately destroys the shared and shared-keyed-mutex
/// textures when the host's D3D11 device can create them.
///
/// # Safety
/// `device` is a live handle from `device_create`.
unsafe fn shared_textures_on_device(exports: &Exports, device: *mut c_void) {
    // SAFETY: per the contract above; every created texture is destroyed
    // before returning.
    unsafe {
        let shared =
            (exports.texture_create)(device, 4, 4, GS_RGBA, 1, std::ptr::null(), GS_SHARED_TEX);
        if !shared.is_null() {
            (exports.texture_destroy)(shared);
        }
        let shared_km = (exports.texture_create)(
            device,
            4,
            4,
            GS_RGBA,
            1,
            std::ptr::null(),
            GS_SHARED_TEX | GS_SHARED_KM_TEX,
        );
        if !shared_km.is_null() {
            (exports.texture_destroy)(shared_km);
        }
    }
}

#[test]
fn hardware_texture_upload_copy_and_sampler() {
    isolated(
        module_path!(),
        "hardware_texture_upload_copy_and_sampler",
        || {
            let exports = Exports::load(dll::load());
            let allocs_before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` is live; every created object is destroyed
            // before the device below.
            unsafe {
                samplers_on_device(&exports, device);
                let dynamic = upload_dynamic_texture(&exports, device);
                let (target, surface) = copy_stage_and_read_back(&exports, device, dynamic);
                shared_textures_on_device(&exports, device);
                (exports.stage_destroy)(surface);
                (exports.texture_destroy)(target);
                (exports.texture_destroy)(dynamic);
                (exports.destroy)(device);
            }
            assert_eq!(
                live_allocs(),
                allocs_before,
                "textures, samplers and stage surfaces balance allocations"
            );
        },
    );
}
