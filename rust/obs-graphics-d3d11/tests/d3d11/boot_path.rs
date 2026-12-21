//! The D3D11 boot-path exports `graphics_init` / `gs_destroy` reach first:
//! context entry, vertex buffers and blend state
//! (`libobs-d3d11/d3d11-subsystem.cpp.hpp:1593-1608, 1871-1887, 1964-1971,
//! 2633-2670, 3095-3148`; `libobs-d3d11/d3d11-vertexbuffer.cpp.hpp:18-145`).
//! Each test runs in a child process (`super::isolated`) because against a
//! `todo!()` stub an `extern "C"` export aborts the process rather than
//! failing the test, which would hide every other case.
//!
//! Whether `device_create` succeeds depends on the machine, so the
//! device-dependent bodies call it first and skip (pinning C's documented
//! failure) when it does not, like `device_lifecycle.rs`. On CI's Wine lane
//! there is no usable DXGI factory or D3D11 device; the NULL and validation
//! cases run everywhere.

use std::ffi::{c_int, c_void};

use obs_util::ffi::bmem::bmalloc;

use super::{dll, dxgi_probe, isolated};

/// `GS_SUCCESS` / `GS_ERROR_NOT_SUPPORTED` (`libobs/graphics/graphics.h:475-478`).
const GS_SUCCESS: c_int = 0;
const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// `GS_DYNAMIC` / `GS_DUP_BUFFER` (`libobs/graphics/graphics.h:463-466`).
const GS_DYNAMIC: u32 = 1 << 1;
const GS_DUP_BUFFER: u32 = 1 << 4;

/// `IMMEDIATE_COUNT` (`libobs/graphics/graphics-context.c.h:31`).
const IMMEDIATE_COUNT: usize = 512;
/// `GS_SPRITE_BUFFER_COUNT` (`libobs/graphics/graphics-sprite.h:118`).
const SPRITE_BUFFER_COUNT: usize = 4;

/// `enum gs_blend_type` values `graphics_init` passes
/// (`libobs/graphics/graphics.h:108-120`).
const GS_BLEND_ONE: c_int = 1;
const GS_BLEND_SRCALPHA: c_int = 4;
const GS_BLEND_INVSRCALPHA: c_int = 5;
/// `GS_BLEND_OP_ADD` (`libobs/graphics/graphics.h:122-128`).
const GS_BLEND_OP_ADD: c_int = 0;

/// `sizeof(struct vec3)` (four floats) and `sizeof(uint32_t)`.
const VEC3_SIZE: usize = 16;
const COLOR_SIZE: usize = 4;

/// `struct gs_tvertarray` (`libobs/graphics/graphics.h:205-208`).
#[repr(C)]
struct TvertArray {
    width: usize,
    array: *mut c_void,
}

/// `struct gs_vb_data` (`libobs/graphics/graphics.h:210-219`).
#[repr(C)]
struct VbData {
    num: usize,
    points: *mut c_void,
    normals: *mut c_void,
    tangents: *mut c_void,
    colors: *mut c_void,
    num_tex: usize,
    tvarray: *mut TvertArray,
}

/// The twelve exports under test (`libobs/graphics/graphics-internal.h`).
struct Exports {
    create: unsafe extern "C" fn(*mut *mut c_void, u32) -> c_int,
    destroy: unsafe extern "C" fn(*mut c_void),
    enter_context: unsafe extern "C" fn(*mut c_void),
    leave_context: unsafe extern "C" fn(*mut c_void),
    get_device_obj: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    vertexbuffer_create: unsafe extern "C" fn(*mut c_void, *mut VbData, u32) -> *mut c_void,
    load_vertexbuffer: unsafe extern "C" fn(*mut c_void, *mut c_void),
    vertexbuffer_destroy: unsafe extern "C" fn(*mut c_void),
    vertexbuffer_flush: unsafe extern "C" fn(*mut c_void),
    vertexbuffer_flush_direct: unsafe extern "C" fn(*mut c_void, *const VbData),
    vertexbuffer_get_data: unsafe extern "C" fn(*const c_void) -> *mut VbData,
    blend_function: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    blend_function_separate: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int),
    blend_op: unsafe extern "C" fn(*mut c_void, c_int),
}

impl Exports {
    /// Resolves every export from the loaded backend module.
    fn load(module: *mut c_void) -> Self {
        // SAFETY: each `require`d symbol has the signature its field's type
        // pins (`libobs/graphics/graphics-internal.h`), and a function pointer
        // and an object pointer have the same representation on this target.
        unsafe {
            Self {
                create: std::mem::transmute(dll::require(module, "device_create")),
                destroy: std::mem::transmute(dll::require(module, "device_destroy")),
                enter_context: std::mem::transmute(dll::require(module, "device_enter_context")),
                leave_context: std::mem::transmute(dll::require(module, "device_leave_context")),
                get_device_obj: std::mem::transmute(dll::require(module, "device_get_device_obj")),
                vertexbuffer_create: std::mem::transmute(dll::require(
                    module,
                    "device_vertexbuffer_create",
                )),
                load_vertexbuffer: std::mem::transmute(dll::require(
                    module,
                    "device_load_vertexbuffer",
                )),
                vertexbuffer_destroy: std::mem::transmute(dll::require(
                    module,
                    "gs_vertexbuffer_destroy",
                )),
                vertexbuffer_flush: std::mem::transmute(dll::require(
                    module,
                    "gs_vertexbuffer_flush",
                )),
                vertexbuffer_flush_direct: std::mem::transmute(dll::require(
                    module,
                    "gs_vertexbuffer_flush_direct",
                )),
                vertexbuffer_get_data: std::mem::transmute(dll::require(
                    module,
                    "gs_vertexbuffer_get_data",
                )),
                blend_function: std::mem::transmute(dll::require(module, "device_blend_function")),
                blend_function_separate: std::mem::transmute(dll::require(
                    module,
                    "device_blend_function_separate",
                )),
                blend_op: std::mem::transmute(dll::require(module, "device_blend_op")),
            }
        }
    }
}

/// Allocates `bytes` through libobs's `bmalloc`, the allocator the backend
/// frees its `gs_vb_data` with (`gs_vbdata_create` / `bmemdup`).
fn bmalloc_bytes(bytes: usize) -> *mut c_void {
    // SAFETY: a plain allocation; `bmalloc` aborts on failure.
    unsafe { bmalloc(bytes) }
}

/// Allocates a `gs_vb_data` and every array its shape asks for with
/// `bmalloc`, the way `gs_vbdata_create` + `graphics_init_*` allocate one.
/// Ownership passes to `device_vertexbuffer_create`.
///
/// `num == 0` allocates only the `gs_vb_data` block; `points` stays NULL when
/// `with_points` is false so the "No points specified" path can be built.
fn alloc_vb(
    num: usize,
    with_points: bool,
    with_normals: bool,
    with_tangents: bool,
    with_colors: bool,
    tex_widths: &[usize],
) -> *mut VbData {
    let size = std::mem::size_of::<VbData>();
    let points = if with_points && num > 0 {
        bmalloc_bytes(VEC3_SIZE * num)
    } else {
        std::ptr::null_mut()
    };
    let normals = if with_normals && num > 0 {
        bmalloc_bytes(VEC3_SIZE * num)
    } else {
        std::ptr::null_mut()
    };
    let tangents = if with_tangents && num > 0 {
        bmalloc_bytes(VEC3_SIZE * num)
    } else {
        std::ptr::null_mut()
    };
    let colors = if with_colors && num > 0 {
        bmalloc_bytes(COLOR_SIZE * num)
    } else {
        std::ptr::null_mut()
    };
    let tvarray = if tex_widths.is_empty() {
        std::ptr::null_mut()
    } else {
        let array = bmalloc_bytes(std::mem::size_of::<TvertArray>() * tex_widths.len());
        for (i, &width) in tex_widths.iter().enumerate() {
            let bytes = if num > 0 { width * 4 * num } else { 0 };
            let data = if bytes > 0 {
                bmalloc_bytes(bytes)
            } else {
                std::ptr::null_mut()
            };
            // SAFETY: `array` has room for `tex_widths.len()` entries and each
            // index is written once.
            unsafe {
                array
                    .cast::<TvertArray>()
                    .add(i)
                    .write(TvertArray { width, array: data })
            };
        }
        array.cast::<TvertArray>()
    };
    let data = bmalloc_bytes(size).cast::<VbData>();
    // SAFETY: `data` is a fresh `bmalloc` block of `size_of::<VbData>()` bytes.
    unsafe {
        data.write(VbData {
            num,
            points,
            normals,
            tangents,
            colors,
            num_tex: tex_widths.len(),
            tvarray,
        })
    };
    data
}

/// Overwrites every array `data` owns with fresh values, as immediate-mode
/// drawing does before flushing a dynamic buffer.
///
/// # Safety
/// `data` is a live `gs_vb_data` whose non-NULL arrays hold `num` elements.
unsafe fn touch_arrays(data: *mut VbData) {
    // SAFETY: per the contract above.
    let d = unsafe { &*data };
    let floats = d.num * (VEC3_SIZE / 4);
    for array in [d.points, d.normals, d.tangents] {
        if !array.is_null() {
            for i in 0..floats {
                // SAFETY: each non-NULL vec3 array has `num * 4` floats.
                unsafe { *array.cast::<f32>().add(i) = (i % 7) as f32 * 0.25 };
            }
        }
    }
    if !d.colors.is_null() {
        for i in 0..d.num {
            // SAFETY: a non-NULL colors array has `num` `u32`s.
            unsafe { *d.colors.cast::<u32>().add(i) = 0xff00_0000 | i as u32 };
        }
    }
    if !d.tvarray.is_null() {
        for i in 0..d.num_tex {
            // SAFETY: `tvarray` has `num_tex` entries, each with its width.
            let entry = unsafe { &*d.tvarray.add(i) };
            if !entry.array.is_null() {
                for j in 0..d.num * entry.width {
                    // SAFETY: the entry's array has `num * width` floats.
                    unsafe { *entry.array.cast::<f32>().add(j) = (j % 5) as f32 * 0.125 };
                }
            }
        }
    }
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
fn context_exports_tolerate_null() {
    isolated(module_path!(), "context_exports_tolerate_null", || {
        let exports = Exports::load(dll::load());
        // C's `device_enter_context` / `device_leave_context` do nothing
        // (`d3d11-subsystem.cpp.hpp:1593-1603`) and `device_get_device_obj`
        // returns NULL for a NULL handle instead of dereferencing it.
        // SAFETY: NULL is the only argument, and C ignores the handle.
        unsafe {
            (exports.enter_context)(std::ptr::null_mut());
            (exports.leave_context)(std::ptr::null_mut());
            assert!(
                (exports.get_device_obj)(std::ptr::null_mut()).is_null(),
                "device_get_device_obj(NULL) must be NULL"
            );
        }
    });
}

#[test]
fn vertexbuffer_exports_tolerate_null() {
    isolated(module_path!(), "vertexbuffer_exports_tolerate_null", || {
        let exports = Exports::load(dll::load());
        let null = std::ptr::null_mut();
        // SAFETY: every argument is NULL, which the safe arms tolerate: C's
        // `delete nullptr` is a no-op, and NULL data/arrays are guarded
        // rather than dereferenced.
        unsafe {
            (exports.load_vertexbuffer)(null, null);
            (exports.vertexbuffer_destroy)(null);
            (exports.vertexbuffer_flush)(null);
            (exports.vertexbuffer_flush_direct)(null, std::ptr::null());
            assert!(
                (exports.vertexbuffer_get_data)(null).is_null(),
                "gs_vertexbuffer_get_data(NULL) must be NULL"
            );
        }
    });
}

#[test]
fn vertexbuffer_create_rejects_null_and_invalid_data() {
    isolated(
        module_path!(),
        "vertexbuffer_create_rejects_null_and_invalid_data",
        || {
            let exports = Exports::load(dll::load());
            let null: *mut c_void = std::ptr::null_mut();
            let null_data: *mut VbData = std::ptr::null_mut();
            // SAFETY: each `data` is a fresh `bmalloc` block owned by the call
            // (`device_vertexbuffer_create` consumes it whether or not it
            // succeeds), and a NULL device never reaches a D3D call.
            unsafe {
                // NULL data: return NULL without dereferencing.
                assert!(
                    (exports.vertexbuffer_create)(null, null_data, 0).is_null(),
                    "NULL data must return NULL"
                );
                // Zero vertices: "Cannot initialize vertex buffer with 0 vertices".
                let empty = alloc_vb(0, false, false, false, false, &[]);
                assert!(
                    (exports.vertexbuffer_create)(null, empty, 0).is_null(),
                    "zero vertices must return NULL"
                );
                // No points: "No points specified for vertex buffer".
                let no_points = alloc_vb(4, false, false, false, false, &[2]);
                assert!(
                    (exports.vertexbuffer_create)(null, no_points, 0).is_null(),
                    "no points must return NULL"
                );
                // Invalid texture vertex width: "Invalid texture vertex size specified".
                let bad_width = alloc_vb(4, true, false, false, false, &[3]);
                assert!(
                    (exports.vertexbuffer_create)(null, bad_width, 0).is_null(),
                    "an invalid texture vertex width must return NULL"
                );
                // Missing texture vertex array: "No texture vertices specified".
                let no_tex = alloc_vb(4, true, false, false, false, &[2]);
                // Free the array the test allocated: the call owns the
                // `tvarray` block and everything still reachable from it.
                let tex_array = (*(*no_tex).tvarray).array;
                obs_util::ffi::bmem::bfree(tex_array);
                (*(*no_tex).tvarray).array = std::ptr::null_mut();
                assert!(
                    (exports.vertexbuffer_create)(null, no_tex, 0).is_null(),
                    "a NULL texture vertex array must return NULL"
                );
                // Valid data without a device: NULL, and the owned data is released.
                let valid = alloc_vb(4, true, false, false, false, &[2]);
                assert!(
                    (exports.vertexbuffer_create)(null, valid, 0).is_null(),
                    "a NULL device must return NULL"
                );
            }
        },
    );
}

#[test]
fn vertexbuffer_create_destroy_and_flush_on_device() {
    isolated(
        module_path!(),
        "vertexbuffer_create_destroy_and_flush_on_device",
        || {
            let exports = Exports::load(dll::load());
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` came from `device_create` as GS_SUCCESS and is
            // destroyed at the end; every `data` is a fresh `bmalloc` block
            // whose ownership passes to `device_vertexbuffer_create`; every
            // created buffer is destroyed before the device.
            unsafe {
                (exports.enter_context)(device);
                assert!(
                    !(exports.get_device_obj)(device).is_null(),
                    "device_get_device_obj must return the ID3D11Device"
                );
                (exports.leave_context)(device);

                // Immediate-style dynamic VB: num = 5, normals, colors, one
                // width-2 UV, GS_DYNAMIC.
                let immediate_data = alloc_vb(5, true, true, false, true, &[2]);
                let immediate = (exports.vertexbuffer_create)(device, immediate_data, GS_DYNAMIC);
                assert!(
                    !immediate.is_null(),
                    "immediate-style dynamic vertex buffer"
                );
                assert_eq!(
                    (exports.vertexbuffer_get_data)(immediate),
                    immediate_data,
                    "gs_vertexbuffer_get_data returns the owned gs_vb_data"
                );

                // Sprite-style non-dynamic VB: num = 4, one width-2 UV.
                let sprite_data = alloc_vb(4, true, false, false, false, &[2]);
                let sprite = (exports.vertexbuffer_create)(device, sprite_data, 0);
                assert!(!sprite.is_null(), "sprite-style vertex buffer");
                assert_eq!((exports.vertexbuffer_get_data)(sprite), sprite_data);

                // Full VB: normals, tangents, colors and a width-4 UV.
                let full_data = alloc_vb(3, true, true, true, true, &[4]);
                let full = (exports.vertexbuffer_create)(device, full_data, GS_DYNAMIC);
                assert!(!full.is_null(), "full vertex buffer");
                assert_eq!((exports.vertexbuffer_get_data)(full), full_data);

                // Loading the same buffer twice returns early the second time.
                (exports.load_vertexbuffer)(device, immediate);
                (exports.load_vertexbuffer)(device, immediate);
                (exports.load_vertexbuffer)(device, sprite);
                (exports.load_vertexbuffer)(device, full);

                // Dynamic flush, then flush_direct after changing the source arrays.
                touch_arrays(immediate_data);
                (exports.vertexbuffer_flush)(immediate);
                touch_arrays(immediate_data);
                (exports.vertexbuffer_flush_direct)(immediate, immediate_data);
                touch_arrays(full_data);
                (exports.vertexbuffer_flush)(full);
                touch_arrays(full_data);
                (exports.vertexbuffer_flush_direct)(full, full_data);
                assert_eq!((exports.vertexbuffer_get_data)(immediate), immediate_data);
                assert_eq!((exports.vertexbuffer_get_data)(full), full_data);

                // Non-dynamic flush logs "gs_vertexbuffer_flush: vertex buffer
                // is not dynamic" and returns without touching the buffers.
                (exports.vertexbuffer_flush)(sprite);
                (exports.vertexbuffer_flush_direct)(sprite, sprite_data);
                assert_eq!((exports.vertexbuffer_get_data)(sprite), sprite_data);

                // Blend setters on a created device: the defaults are no-change
                // calls, then a changed pair and op are stored.
                (exports.blend_function)(device, GS_BLEND_SRCALPHA, GS_BLEND_INVSRCALPHA);
                (exports.blend_function)(device, GS_BLEND_ONE, GS_BLEND_ONE);
                (exports.blend_function_separate)(
                    device,
                    GS_BLEND_SRCALPHA,
                    GS_BLEND_INVSRCALPHA,
                    GS_BLEND_ONE,
                    GS_BLEND_INVSRCALPHA,
                );
                (exports.blend_op)(device, GS_BLEND_OP_ADD);
                (exports.blend_op)(device, GS_BLEND_OP_ADD + 1);

                // Destroy each buffer, then the device.
                (exports.load_vertexbuffer)(device, std::ptr::null_mut());
                (exports.vertexbuffer_destroy)(full);
                (exports.vertexbuffer_destroy)(sprite);
                (exports.vertexbuffer_destroy)(immediate);
                (exports.destroy)(device);
            }
        },
    );
}

#[test]
fn boot_sequence_matches_graphics_init_and_destroy() {
    isolated(
        module_path!(),
        "boot_sequence_matches_graphics_init_and_destroy",
        || {
            let exports = Exports::load(dll::load());
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` came from `device_create` as GS_SUCCESS and is
            // destroyed at the end; every `data` is a fresh `bmalloc` block
            // (the copy `gs_vertexbuffer_create` makes for GS_DUP_BUFFER, or
            // the original for the last sprite buffer) whose ownership passes
            // to `device_vertexbuffer_create`; every created buffer is
            // destroyed before the device.
            unsafe {
                // graphics_init (`libobs/graphics/graphics-context.c.h:100-136`).
                (exports.enter_context)(device);

                // graphics_init_immediate_vb (lines 39-59): IMMEDIATE_COUNT
                // points, normals, colors, one width-2 UV, GS_DYNAMIC.
                let immediate = (exports.vertexbuffer_create)(
                    device,
                    alloc_vb(IMMEDIATE_COUNT, true, true, false, true, &[2]),
                    GS_DYNAMIC,
                );
                assert!(!immediate.is_null(), "immediate vertex buffer");

                // graphics_init_sprite_vbs (lines 61-98): sprite_buffers[0]
                // and subregion_buffer are duplicated (GS_DUP_BUFFER, each
                // with its own copy of vbd), then flips 1..4 where the last
                // one is not duplicated and takes vbd itself.
                let mut sprites = [std::ptr::null_mut(); SPRITE_BUFFER_COUNT];
                sprites[0] = (exports.vertexbuffer_create)(
                    device,
                    alloc_vb(4, true, false, false, false, &[2]),
                    GS_DUP_BUFFER,
                );
                assert!(!sprites[0].is_null(), "sprite buffer 0");
                let subregion = (exports.vertexbuffer_create)(
                    device,
                    alloc_vb(4, true, false, false, false, &[2]),
                    GS_DUP_BUFFER | GS_DYNAMIC,
                );
                assert!(!subregion.is_null(), "subregion buffer");
                for flip in 1..SPRITE_BUFFER_COUNT {
                    let last = flip == SPRITE_BUFFER_COUNT - 1;
                    sprites[flip] = (exports.vertexbuffer_create)(
                        device,
                        alloc_vb(4, true, false, false, false, &[2]),
                        if last { 0 } else { GS_DUP_BUFFER },
                    );
                    assert!(!sprites[flip].is_null(), "sprite buffer {flip}");
                }

                // Blend calls (lines 120-129): the C++ BlendState defaults, so
                // both are no-change calls.
                (exports.blend_function_separate)(
                    device,
                    GS_BLEND_SRCALPHA,
                    GS_BLEND_INVSRCALPHA,
                    GS_BLEND_ONE,
                    GS_BLEND_INVSRCALPHA,
                );
                (exports.blend_op)(device, GS_BLEND_OP_ADD);

                (exports.leave_context)(device);

                // gs_destroy (lines 187-207): enter the context, destroy the
                // subregion buffer, the sprite buffers in reverse, the
                // immediate buffer, then the device.
                (exports.enter_context)(device);
                (exports.vertexbuffer_destroy)(subregion);
                for flip in (0..SPRITE_BUFFER_COUNT).rev() {
                    (exports.vertexbuffer_destroy)(sprites[flip]);
                }
                (exports.vertexbuffer_destroy)(immediate);
                (exports.destroy)(device);
            }
        },
    );
}
