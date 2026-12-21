//! The final D3D11 slice's exports: cube and volume textures, the texture
//! type accessor, GPU timers, debug markers and the device-loss rebuild
//! trigger (`libobs-d3d11/d3d11-subsystem.cpp.hpp:1725-1760, 1903-1932,
//! 2211-2243, 2475-2498, 2930-2997, 3199-3310`,
//! `libobs-d3d11/d3d11-texture3d.cpp.hpp:20-190`).
//!
//! Each test runs in a child process (`super::isolated`) because against a
//! `todo!()` stub an `extern "C"` export aborts the process rather than
//! failing the test, which would hide every other case.
//!
//! Whether `device_create` succeeds depends on the machine, so the
//! device-dependent bodies call it first and skip (pinning C's documented
//! failure) when it does not, like `boot_path.rs`. On CI's Wine lane there
//! is no usable DXGI factory or D3D11 device; the NULL and degenerate cases
//! run everywhere.

use std::ffi::{c_int, c_void};

use super::{dll, dxgi_probe, isolated};

/// `GS_SUCCESS` / `GS_ERROR_NOT_SUPPORTED` (`libobs/graphics/graphics.h:475-478`).
const GS_SUCCESS: c_int = 0;
const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// `enum gs_texture_type` (`libobs/graphics/graphics.h:185-189`).
const GS_TEXTURE_2D: c_int = 0;
const GS_TEXTURE_3D: c_int = 1;
const GS_TEXTURE_CUBE: c_int = 2;

/// `enum gs_color_format` (`libobs/graphics/graphics.h:56-80`).
const GS_UNKNOWN: c_int = 0;
const GS_RGBA: c_int = 3;
const GS_BGRA: c_int = 5;

/// Texture flags and clear flags (`libobs/graphics/graphics.h:462-470, 484-487`).
const GS_DYNAMIC: u32 = 1 << 1;
const GS_RENDER_TARGET: u32 = 1 << 2;
const GS_CLEAR_COLOR: u32 = 1 << 0;

/// `struct vec4` (`libobs/graphics/vec4.h`).
#[repr(C)]
struct Vec4 {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

/// The 24 slice exports plus the device lifecycle, render-target, clear and
/// swap-chain entries the device bodies need
/// (`libobs/graphics/graphics-internal.h`).
struct Exports {
    create: unsafe extern "C" fn(*mut *mut c_void, u32) -> c_int,
    destroy: unsafe extern "C" fn(*mut c_void),
    cubetexture_create:
        unsafe extern "C" fn(*mut c_void, u32, c_int, u32, *const *const u8, u32) -> *mut c_void,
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
    set_cube_render_target: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void),
    get_texture_type: unsafe extern "C" fn(*const c_void) -> c_int,
    cubetexture_destroy: unsafe extern "C" fn(*mut c_void),
    cubetexture_get_size: unsafe extern "C" fn(*const c_void) -> u32,
    cubetexture_get_color_format: unsafe extern "C" fn(*const c_void) -> c_int,
    voltexture_destroy: unsafe extern "C" fn(*mut c_void),
    voltexture_get_width: unsafe extern "C" fn(*const c_void) -> u32,
    voltexture_get_height: unsafe extern "C" fn(*const c_void) -> u32,
    voltexture_get_depth: unsafe extern "C" fn(*const c_void) -> u32,
    voltexture_get_color_format: unsafe extern "C" fn(*const c_void) -> c_int,
    timer_create: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    timer_range_create: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    timer_destroy: unsafe extern "C" fn(*mut c_void),
    timer_begin: unsafe extern "C" fn(*mut c_void),
    timer_end: unsafe extern "C" fn(*mut c_void),
    timer_get_data: unsafe extern "C" fn(*mut c_void, *mut u64) -> bool,
    timer_range_destroy: unsafe extern "C" fn(*mut c_void),
    timer_range_begin: unsafe extern "C" fn(*mut c_void) -> bool,
    timer_range_end: unsafe extern "C" fn(*mut c_void) -> bool,
    timer_range_get_data: unsafe extern "C" fn(*mut c_void, *mut bool, *mut u64) -> bool,
    debug_marker_begin: unsafe extern "C" fn(*mut c_void, *const i8, *const f32),
    debug_marker_end: unsafe extern "C" fn(*mut c_void),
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
    get_render_target: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    set_render_target: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    clear: unsafe extern "C" fn(*mut c_void, u32, *const Vec4, f32, u8),
    load_swapchain: unsafe extern "C" fn(*mut c_void, *mut c_void),
}

impl Exports {
    /// Resolves every export from the loaded backend module.
    fn load(module: *mut c_void) -> Self {
        Self {
            create: resolve(module, "device_create"),
            destroy: resolve(module, "device_destroy"),
            cubetexture_create: resolve(module, "device_cubetexture_create"),
            voltexture_create: resolve(module, "device_voltexture_create"),
            set_cube_render_target: resolve(module, "device_set_cube_render_target"),
            get_texture_type: resolve(module, "device_get_texture_type"),
            cubetexture_destroy: resolve(module, "gs_cubetexture_destroy"),
            cubetexture_get_size: resolve(module, "gs_cubetexture_get_size"),
            cubetexture_get_color_format: resolve(module, "gs_cubetexture_get_color_format"),
            voltexture_destroy: resolve(module, "gs_voltexture_destroy"),
            voltexture_get_width: resolve(module, "gs_voltexture_get_width"),
            voltexture_get_height: resolve(module, "gs_voltexture_get_height"),
            voltexture_get_depth: resolve(module, "gs_voltexture_get_depth"),
            voltexture_get_color_format: resolve(module, "gs_voltexture_get_color_format"),
            timer_create: resolve(module, "device_timer_create"),
            timer_range_create: resolve(module, "device_timer_range_create"),
            timer_destroy: resolve(module, "gs_timer_destroy"),
            timer_begin: resolve(module, "gs_timer_begin"),
            timer_end: resolve(module, "gs_timer_end"),
            timer_get_data: resolve(module, "gs_timer_get_data"),
            timer_range_destroy: resolve(module, "gs_timer_range_destroy"),
            timer_range_begin: resolve(module, "gs_timer_range_begin"),
            timer_range_end: resolve(module, "gs_timer_range_end"),
            timer_range_get_data: resolve(module, "gs_timer_range_get_data"),
            debug_marker_begin: resolve(module, "device_debug_marker_begin"),
            debug_marker_end: resolve(module, "device_debug_marker_end"),
            texture_create: resolve(module, "device_texture_create"),
            texture_destroy: resolve(module, "gs_texture_destroy"),
            get_render_target: resolve(module, "device_get_render_target"),
            set_render_target: resolve(module, "device_set_render_target"),
            clear: resolve(module, "device_clear"),
            load_swapchain: resolve(module, "device_load_swapchain"),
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

#[test]
fn null_and_degenerate_inputs() {
    isolated(module_path!(), "null_and_degenerate_inputs", || {
        let exports = Exports::load(dll::load());
        let null = std::ptr::null_mut();
        let mut ticks = 0u64;
        let mut disjoint = false;
        let mut frequency = 0u64;
        // SAFETY: every argument is NULL or a valid out pointer, which the
        // safe arms tolerate (issue section 13); C dereferences them.
        unsafe {
            assert!(
                (exports.cubetexture_create)(null, 4, GS_BGRA, 1, std::ptr::null(), 0).is_null()
            );
            assert!(
                (exports.voltexture_create)(null, 4, 4, 2, GS_RGBA, 1, std::ptr::null(), 0)
                    .is_null()
            );
            assert!((exports.timer_create)(null).is_null());
            assert!((exports.timer_range_create)(null).is_null());
            (exports.set_cube_render_target)(null, null, 0, null);
            assert_eq!(
                (exports.get_texture_type)(null),
                GS_TEXTURE_2D,
                "NULL maps to GS_TEXTURE_2D"
            );
            assert_eq!((exports.cubetexture_get_size)(null), 0);
            assert_eq!((exports.cubetexture_get_color_format)(null), GS_UNKNOWN);
            assert_eq!((exports.voltexture_get_width)(null), 0);
            assert_eq!((exports.voltexture_get_height)(null), 0);
            assert_eq!((exports.voltexture_get_depth)(null), 0);
            assert_eq!((exports.voltexture_get_color_format)(null), GS_UNKNOWN);
            (exports.cubetexture_destroy)(null);
            (exports.voltexture_destroy)(null);
            (exports.timer_destroy)(null);
            (exports.timer_range_destroy)(null);
            (exports.timer_begin)(null);
            (exports.timer_end)(null);
            assert!(!(exports.timer_get_data)(null, &mut ticks));
            assert!(!(exports.timer_range_begin)(null));
            assert!(!(exports.timer_range_end)(null));
            assert!(!(exports.timer_range_get_data)(
                null,
                &mut disjoint,
                &mut frequency
            ));
        }
        assert_eq!(ticks, 0, "a NULL timer writes nothing");
        assert!(!disjoint, "a NULL range writes nothing");
        assert_eq!(frequency, 0, "a NULL range writes nothing");
        // Markers ignore the device entirely: NULL still emits.
        let color = [1.0f32, 0.0, 0.0, 1.0];
        // SAFETY: a NULL device is ignored; `name` is a NUL-terminated
        // string and `color` a four-float array.
        unsafe {
            (exports.debug_marker_begin)(null, c"null-device".as_ptr(), color.as_ptr());
            (exports.debug_marker_end)(null);
        }
    });
}

#[test]
fn cube_and_volume_texture_round_trip() {
    isolated(module_path!(), "cube_and_volume_texture_round_trip", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let allocs_before = live_allocs();
        // SAFETY: `device` is a live handle; NULL data asks for an
        // uninitialized texture.
        unsafe {
            let cube = (exports.cubetexture_create)(device, 4, GS_BGRA, 1, std::ptr::null(), 0);
            assert!(!cube.is_null(), "cube create failed");
            assert_eq!((exports.get_texture_type)(cube), GS_TEXTURE_CUBE);
            assert_eq!((exports.cubetexture_get_size)(cube), 4);
            assert_eq!((exports.cubetexture_get_color_format)(cube), GS_BGRA);
            // A cube is not a volume and a volume is not a cube.
            assert_eq!((exports.voltexture_get_width)(cube), 0);
            assert_eq!((exports.voltexture_get_color_format)(cube), GS_UNKNOWN);

            let volume =
                (exports.voltexture_create)(device, 4, 4, 2, GS_RGBA, 1, std::ptr::null(), 0);
            assert!(!volume.is_null(), "volume create failed");
            assert_eq!((exports.get_texture_type)(volume), GS_TEXTURE_3D);
            assert_eq!((exports.voltexture_get_width)(volume), 4);
            assert_eq!((exports.voltexture_get_height)(volume), 4);
            assert_eq!((exports.voltexture_get_depth)(volume), 2);
            assert_eq!((exports.voltexture_get_color_format)(volume), GS_RGBA);
            assert_eq!((exports.cubetexture_get_size)(volume), 0);
            assert_eq!((exports.cubetexture_get_color_format)(volume), GS_UNKNOWN);

            (exports.voltexture_destroy)(volume);
            (exports.cubetexture_destroy)(cube);
        }
        assert_eq!(
            live_allocs(),
            allocs_before,
            "texture create/destroy leaked"
        );
        // SAFETY: the device is still live.
        unsafe { (exports.destroy)(device) };
    });
}

#[test]
fn cube_render_target_transitions() {
    isolated(module_path!(), "cube_render_target_transitions", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let allocs_before = live_allocs();
        // SAFETY: `device` is a live handle; every texture is live until its
        // destroy below.
        unsafe {
            let cube = (exports.cubetexture_create)(
                device,
                4,
                GS_BGRA,
                1,
                std::ptr::null(),
                GS_RENDER_TARGET,
            );
            assert!(!cube.is_null(), "cube render target create failed");
            (exports.set_cube_render_target)(device, cube, 2, std::ptr::null_mut());
            assert_eq!(
                (exports.get_render_target)(device),
                cube,
                "device_set_cube_render_target must bind the cube"
            );
            let color = Vec4 {
                x: 0.25,
                y: 0.5,
                z: 0.75,
                w: 1.0,
            };
            (exports.clear)(device, GS_CLEAR_COLOR, &color, 1.0, 0);
            (exports.load_swapchain)(device, std::ptr::null_mut());
            assert_eq!(
                (exports.get_render_target)(device),
                cube,
                "device_load_swapchain(NULL) must keep the cube bound"
            );

            let tex = (exports.texture_create)(
                device,
                4,
                4,
                GS_RGBA,
                1,
                std::ptr::null(),
                GS_RENDER_TARGET,
            );
            assert!(!tex.is_null(), "2D render target create failed");
            (exports.set_cube_render_target)(device, tex, 0, std::ptr::null_mut());
            assert_eq!(
                (exports.get_render_target)(device),
                cube,
                "a non-cube texture must leave the cube bound"
            );
            (exports.set_render_target)(device, tex, std::ptr::null_mut());
            assert_eq!((exports.get_render_target)(device), tex);

            (exports.set_cube_render_target)(device, cube, 6, std::ptr::null_mut());
            assert_eq!(
                (exports.get_render_target)(device),
                cube,
                "an out-of-range side is stored, not clamped"
            );
            (exports.set_render_target)(device, std::ptr::null_mut(), std::ptr::null_mut());
            (exports.set_cube_render_target)(device, std::ptr::null_mut(), 0, std::ptr::null_mut());
            assert!(
                (exports.get_render_target)(device).is_null(),
                "without a swap chain a NULL cube unbinds"
            );
            (exports.texture_destroy)(tex);
            (exports.cubetexture_destroy)(cube);
        }
        assert_eq!(live_allocs(), allocs_before, "render targets leaked");
        // SAFETY: the device is still live.
        unsafe { (exports.destroy)(device) };
    });
}

#[test]
fn timers_round_trip() {
    isolated(module_path!(), "timers_round_trip", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        let allocs_before = live_allocs();
        // SAFETY: `device` is a live handle; the timer handles are live
        // until their destroys below.
        unsafe {
            let timer = (exports.timer_create)(device);
            assert!(!timer.is_null(), "timer create failed");
            (exports.timer_begin)(timer);
            (exports.timer_end)(timer);
            let mut ticks = 0u64;
            // The first read may legitimately report "not ready"; it must
            // never block (D3D11_ASYNC_GETDATA_DONOTFLUSH).
            let got = (exports.timer_get_data)(timer, &mut ticks);
            eprintln!("timer first read: {got} ({ticks} ticks)");
            (exports.timer_begin)(timer);
            (exports.timer_end)(timer);
            let got = (exports.timer_get_data)(timer, &mut ticks);
            eprintln!("timer second read: {got} ({ticks} ticks)");
            assert!(
                !(exports.timer_get_data)(timer, std::ptr::null_mut()),
                "a NULL ticks pointer must report failure"
            );
            (exports.timer_destroy)(timer);

            let range = (exports.timer_range_create)(device);
            assert!(!range.is_null(), "timer range create failed");
            assert!(
                (exports.timer_range_begin)(range),
                "range begin returns true"
            );
            assert!((exports.timer_range_end)(range), "range end returns true");
            let mut disjoint = false;
            let mut frequency = 0u64;
            let got = (exports.timer_range_get_data)(range, &mut disjoint, &mut frequency);
            eprintln!("range read: {got} (disjoint {disjoint}, frequency {frequency})");
            if got {
                assert!(frequency > 0, "a ready range reports its frequency");
            }
            assert!(
                !(exports.timer_range_get_data)(range, std::ptr::null_mut(), std::ptr::null_mut()),
                "NULL out pointers must report failure"
            );
            (exports.timer_range_destroy)(range);
        }
        assert_eq!(live_allocs(), allocs_before, "timers leaked");
        // SAFETY: the device is still live.
        unsafe { (exports.destroy)(device) };
    });
}

#[test]
fn texture_creation_failures() {
    isolated(module_path!(), "texture_creation_failures", || {
        let exports = Exports::load(dll::load());
        let Some(device) = create_device(&exports) else {
            return;
        };
        // SAFETY: `device` is a live handle; `data` points to the plane
        // pointers the degenerate levels == 0 case reads.
        unsafe {
            assert!(
                (exports.cubetexture_create)(device, 0, GS_BGRA, 1, std::ptr::null(), 0).is_null(),
                "a zero-size cube must fail"
            );
            assert!(
                (exports.cubetexture_create)(device, 4, GS_UNKNOWN, 1, std::ptr::null(), 0)
                    .is_null(),
                "an unknown cube format must fail"
            );
            assert!(
                (exports.cubetexture_create)(
                    device,
                    4,
                    GS_BGRA,
                    1,
                    std::ptr::null(),
                    GS_DYNAMIC | GS_RENDER_TARGET
                )
                .is_null(),
                "D3D11 rejects a dynamic render target"
            );
            assert!(
                (exports.voltexture_create)(device, 0, 4, 2, GS_RGBA, 1, std::ptr::null(), 0)
                    .is_null(),
                "a zero-width volume must fail"
            );
            assert!(
                (exports.voltexture_create)(device, 4, 4, 0, GS_RGBA, 1, std::ptr::null(), 0)
                    .is_null(),
                "a zero-depth volume must fail"
            );
            assert!(
                (exports.voltexture_create)(device, 4, 4, 2, GS_UNKNOWN, 1, std::ptr::null(), 0)
                    .is_null(),
                "an unknown volume format must fail"
            );

            // levels == 0 with non-NULL data: C uses the total mip count for
            // the SRDs and backs up the planes it is handed. Absent planes
            // (NULL entries) leave the matching SRD pSysMem NULL.
            let planes: Vec<*const u8> = vec![std::ptr::null(); 18];
            let cube = (exports.cubetexture_create)(device, 4, GS_BGRA, 0, planes.as_ptr(), 0);
            assert!(
                !cube.is_null(),
                "levels == 0 with data uses the total mip count"
            );
            (exports.cubetexture_destroy)(cube);
        }
        // SAFETY: the device is still live.
        unsafe { (exports.destroy)(device) };
    });
}

#[test]
fn debug_markers_emit() {
    isolated(module_path!(), "debug_markers_emit", || {
        let exports = Exports::load(dll::load());
        let color = [0.0f32, 1.0, 0.0, 0.5];
        let null_color: *const f32 = std::ptr::null();
        // SAFETY: the device is ignored; `name` is NUL-terminated (or NULL)
        // and `color` is NULL or four floats.
        unsafe {
            (exports.debug_marker_begin)(
                std::ptr::null_mut(),
                c"no-device".as_ptr(),
                color.as_ptr(),
            );
            (exports.debug_marker_end)(std::ptr::null_mut());
            (exports.debug_marker_begin)(std::ptr::null_mut(), std::ptr::null(), null_color);
            (exports.debug_marker_end)(std::ptr::null_mut());
        }
        let Some(device) = create_device(&exports) else {
            return;
        };
        // SAFETY: `device` is live; the marker arguments follow the contract
        // above.
        unsafe {
            (exports.debug_marker_begin)(device, c"frame".as_ptr(), color.as_ptr());
            (exports.debug_marker_end)(device);
            (exports.debug_marker_begin)(device, std::ptr::null(), null_color);
            (exports.debug_marker_end)(device);
            (exports.destroy)(device);
        }
    });
}
