//! The D3D11 shader, shader-parameter, index-buffer and draw exports:
//! `device_vertexshader_create`, `device_pixelshader_create`,
//! `device_load_vertexshader`, `device_load_pixelshader`,
//! `device_get_vertex_shader`, `device_get_pixel_shader`, the nineteen
//! `gs_shader_*` parameter exports, the eight index-buffer exports and
//! `device_draw` (`libobs-d3d11/d3d11-subsystem.cpp.hpp`,
//! `libobs-d3d11/d3d11-shader.cpp.hpp`,
//! `libobs-d3d11/d3d11-indexbuffer.cpp.hpp`,
//! `libobs-d3d11/d3d11-shaderprocessor.cpp.hpp`).
//!
//! Each test runs in a child process (`super::isolated`) because against a
//! `todo!()` stub an `extern "C"` export aborts the process rather than
//! failing the test, which would hide every other case. The NULL-handle
//! cases run everywhere. The device-dependent bodies call `device_create`
//! first and skip when it fails (CI's Wine lane has no DXGI factory or D3D11
//! device), like `swapchain.rs` and `textures.rs`.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::{align_of, offset_of, size_of};
use std::ptr;

use obs_util::ffi::bmem::{bfree, bmalloc};

use super::{dll, dxgi_probe, isolated};

/// `GS_SUCCESS` / `GS_ERROR_NOT_SUPPORTED` (`libobs/graphics/graphics.h:475-478`).
const GS_SUCCESS: c_int = 0;
const GS_ERROR_NOT_SUPPORTED: c_int = -3;
/// `enum gs_index_type` (`libobs/graphics/graphics.h:97-100`).
const GS_UNSIGNED_SHORT: c_int = 0;
const GS_UNSIGNED_LONG: c_int = 1;
/// `enum gs_draw_mode` (`libobs/graphics/graphics.h:48-54`).
const GS_POINTS: c_int = 0;
const GS_TRIS: c_int = 3;
/// `enum gs_shader_param_type` (`libobs/graphics/graphics.h:309-323`).
const GS_SHADER_PARAM_BOOL: c_int = 1;
const GS_SHADER_PARAM_VEC4: c_int = 7;
const GS_SHADER_PARAM_MATRIX4X4: c_int = 11;
/// `enum gs_color_format` (`libobs/graphics/graphics.h:56-80`).
const GS_RGBA: c_int = 3;
/// `GS_DYNAMIC` / `GS_RENDER_TARGET` (`libobs/graphics/graphics.h:462-470`).
const GS_DYNAMIC: u32 = 1 << 1;
const GS_RENDER_TARGET: u32 = 1 << 2;
/// `GS_FILTER_POINT` / `GS_ADDRESS_WRAP` (`libobs/graphics/graphics.h`).
const GS_FILTER_POINT: c_int = 0;
const GS_ADDRESS_WRAP: c_int = 1;
/// `GS_CLEAR_COLOR` (`libobs/graphics/graphics.h:687-689`).
const GS_CLEAR_COLOR: u32 = 1;
/// `GS_NEITHER` (`libobs/graphics/graphics.h:102-106`).
const GS_NEITHER: c_int = 2;

/// `struct vec2` (`libobs/graphics/vec2.h`): two floats.
#[repr(C)]
#[derive(Clone, Copy)]
struct Vec2 {
    x: f32,
    y: f32,
}

/// `struct vec3` (`libobs/graphics/vec3.h:34`): four floats, 16-byte aligned
/// (the union carries `__m128`).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Vec3 {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

/// `struct vec4` (`libobs/graphics/vec4.h:32-40`): four floats.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Vec4 {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

/// `struct matrix3` (`libobs/graphics/matrix3.h:31-36`): four `vec3` rows.
#[repr(C)]
#[derive(Clone, Copy)]
struct Matrix3 {
    x: Vec3,
    y: Vec3,
    z: Vec3,
    t: Vec3,
}

/// `struct matrix4` (`libobs/graphics/matrix4.h`): four `vec4` rows.
#[repr(C)]
#[derive(Clone, Copy)]
struct Matrix4 {
    x: Vec4,
    y: Vec4,
    z: Vec4,
    t: Vec4,
}

/// `struct gs_shader_param_info` (`libobs/graphics/graphics.h:331-334`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct GsShaderParamInfo {
    r#type: c_int,
    name: *const c_char,
}

/// `struct gs_shader_texture` (`libobs/graphics/graphics.h:325-328`).
#[repr(C)]
struct GsShaderTexture {
    tex: *mut c_void,
    srgb: bool,
    /// The trailing padding of the C struct. It is a field so that every byte is
    /// initialized: `gs_shader_set_val()` reads the value as bytes.
    padding: [u8; 7],
}

/// `struct gs_sampler_info` (`libobs/graphics/graphics.h:242-249`).
#[repr(C)]
struct GsSamplerInfo {
    filter: c_int,
    address_u: c_int,
    address_v: c_int,
    address_w: c_int,
    max_anisotropy: c_int,
    border_color: u32,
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
    tvarray: *mut c_void,
}

const _: () = {
    assert!(size_of::<Vec2>() == 8);
    assert!(size_of::<Vec3>() == 16);
    assert!(align_of::<Vec3>() == 16);
    assert!(size_of::<Vec4>() == 16);
    assert!(offset_of!(Vec4, w) == 12);
    assert!(size_of::<Matrix3>() == 64);
    assert!(align_of::<Matrix3>() == 16);
    assert!(size_of::<Matrix4>() == 64);
    assert!(offset_of!(Matrix4, t) == 48);
    assert!(size_of::<GsShaderParamInfo>() == 16);
    assert!(offset_of!(GsShaderParamInfo, name) == 8);
    assert!(size_of::<GsShaderTexture>() == 16);
    assert!(offset_of!(GsShaderTexture, srgb) == 8);
    assert!(size_of::<GsSamplerInfo>() == 24);
    assert!(size_of::<VbData>() == 56);
};

/// The 34 scoped exports plus the lifecycle, slice-3 texture/surface,
/// viewport/cull/clear and vertex-buffer exports the device bodies need.
struct Exports {
    create: unsafe extern "C" fn(*mut *mut c_void, u32) -> c_int,
    destroy: unsafe extern "C" fn(*mut c_void),
    vertexshader_create: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_char,
        *mut *mut c_char,
    ) -> *mut c_void,
    pixelshader_create: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_char,
        *mut *mut c_char,
    ) -> *mut c_void,
    load_vertexshader: unsafe extern "C" fn(*mut c_void, *mut c_void),
    load_pixelshader: unsafe extern "C" fn(*mut c_void, *mut c_void),
    get_vertex_shader: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    get_pixel_shader: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    shader_destroy: unsafe extern "C" fn(*mut c_void),
    shader_get_num_params: unsafe extern "C" fn(*const c_void) -> c_int,
    shader_get_param_by_idx: unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void,
    shader_get_param_by_name: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    shader_get_viewproj_matrix: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    shader_get_world_matrix: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    shader_get_param_info: unsafe extern "C" fn(*const c_void, *mut GsShaderParamInfo),
    shader_set_bool: unsafe extern "C" fn(*mut c_void, bool),
    shader_set_float: unsafe extern "C" fn(*mut c_void, f32),
    shader_set_int: unsafe extern "C" fn(*mut c_void, c_int),
    shader_set_matrix3: unsafe extern "C" fn(*mut c_void, *const Matrix3),
    shader_set_matrix4: unsafe extern "C" fn(*mut c_void, *const Matrix4),
    shader_set_vec2: unsafe extern "C" fn(*mut c_void, *const Vec2),
    shader_set_vec3: unsafe extern "C" fn(*mut c_void, *const Vec3),
    shader_set_vec4: unsafe extern "C" fn(*mut c_void, *const Vec4),
    shader_set_texture: unsafe extern "C" fn(*mut c_void, *mut c_void),
    shader_set_val: unsafe extern "C" fn(*mut c_void, *const c_void, usize),
    shader_set_default: unsafe extern "C" fn(*mut c_void),
    shader_set_next_sampler: unsafe extern "C" fn(*mut c_void, *mut c_void),
    indexbuffer_create:
        unsafe extern "C" fn(*mut c_void, c_int, *mut c_void, usize, u32) -> *mut c_void,
    load_indexbuffer: unsafe extern "C" fn(*mut c_void, *mut c_void),
    indexbuffer_destroy: unsafe extern "C" fn(*mut c_void),
    indexbuffer_flush: unsafe extern "C" fn(*mut c_void),
    indexbuffer_flush_direct: unsafe extern "C" fn(*mut c_void, *const c_void),
    indexbuffer_get_data: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    indexbuffer_get_num_indices: unsafe extern "C" fn(*const c_void) -> usize,
    indexbuffer_get_type: unsafe extern "C" fn(*const c_void) -> c_int,
    draw: unsafe extern "C" fn(*mut c_void, c_int, u32, u32),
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
    samplerstate_create: unsafe extern "C" fn(*mut c_void, *const GsSamplerInfo) -> *mut c_void,
    samplerstate_destroy: unsafe extern "C" fn(*mut c_void),
    set_render_target: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    set_viewport: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int),
    set_cull_mode: unsafe extern "C" fn(*mut c_void, c_int),
    enable_blending: unsafe extern "C" fn(*mut c_void, bool),
    clear: unsafe extern "C" fn(*mut c_void, u32, *const Vec4, f32, u8),
    stage_texture: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    stage_map: unsafe extern "C" fn(*mut c_void, *mut *mut u8, *mut u32) -> bool,
    stage_unmap: unsafe extern "C" fn(*mut c_void),
    texture_destroy: unsafe extern "C" fn(*mut c_void),
    stage_destroy: unsafe extern "C" fn(*mut c_void),
    vertexbuffer_create: unsafe extern "C" fn(*mut c_void, *mut VbData, u32) -> *mut c_void,
    load_vertexbuffer: unsafe extern "C" fn(*mut c_void, *mut c_void),
    vertexbuffer_destroy: unsafe extern "C" fn(*mut c_void),
}

impl Exports {
    /// Resolves every export from the loaded backend module.
    fn load(module: *mut c_void) -> Self {
        Self {
            create: resolve(module, "device_create"),
            destroy: resolve(module, "device_destroy"),
            vertexshader_create: resolve(module, "device_vertexshader_create"),
            pixelshader_create: resolve(module, "device_pixelshader_create"),
            load_vertexshader: resolve(module, "device_load_vertexshader"),
            load_pixelshader: resolve(module, "device_load_pixelshader"),
            get_vertex_shader: resolve(module, "device_get_vertex_shader"),
            get_pixel_shader: resolve(module, "device_get_pixel_shader"),
            shader_destroy: resolve(module, "gs_shader_destroy"),
            shader_get_num_params: resolve(module, "gs_shader_get_num_params"),
            shader_get_param_by_idx: resolve(module, "gs_shader_get_param_by_idx"),
            shader_get_param_by_name: resolve(module, "gs_shader_get_param_by_name"),
            shader_get_viewproj_matrix: resolve(module, "gs_shader_get_viewproj_matrix"),
            shader_get_world_matrix: resolve(module, "gs_shader_get_world_matrix"),
            shader_get_param_info: resolve(module, "gs_shader_get_param_info"),
            shader_set_bool: resolve(module, "gs_shader_set_bool"),
            shader_set_float: resolve(module, "gs_shader_set_float"),
            shader_set_int: resolve(module, "gs_shader_set_int"),
            shader_set_matrix3: resolve(module, "gs_shader_set_matrix3"),
            shader_set_matrix4: resolve(module, "gs_shader_set_matrix4"),
            shader_set_vec2: resolve(module, "gs_shader_set_vec2"),
            shader_set_vec3: resolve(module, "gs_shader_set_vec3"),
            shader_set_vec4: resolve(module, "gs_shader_set_vec4"),
            shader_set_texture: resolve(module, "gs_shader_set_texture"),
            shader_set_val: resolve(module, "gs_shader_set_val"),
            shader_set_default: resolve(module, "gs_shader_set_default"),
            shader_set_next_sampler: resolve(module, "gs_shader_set_next_sampler"),
            indexbuffer_create: resolve(module, "device_indexbuffer_create"),
            load_indexbuffer: resolve(module, "device_load_indexbuffer"),
            indexbuffer_destroy: resolve(module, "gs_indexbuffer_destroy"),
            indexbuffer_flush: resolve(module, "gs_indexbuffer_flush"),
            indexbuffer_flush_direct: resolve(module, "gs_indexbuffer_flush_direct"),
            indexbuffer_get_data: resolve(module, "gs_indexbuffer_get_data"),
            indexbuffer_get_num_indices: resolve(module, "gs_indexbuffer_get_num_indices"),
            indexbuffer_get_type: resolve(module, "gs_indexbuffer_get_type"),
            draw: resolve(module, "device_draw"),
            texture_create: resolve(module, "device_texture_create"),
            stagesurface_create: resolve(module, "device_stagesurface_create"),
            samplerstate_create: resolve(module, "device_samplerstate_create"),
            samplerstate_destroy: resolve(module, "gs_samplerstate_destroy"),
            set_render_target: resolve(module, "device_set_render_target"),
            set_viewport: resolve(module, "device_set_viewport"),
            set_cull_mode: resolve(module, "device_set_cull_mode"),
            enable_blending: resolve(module, "device_enable_blending"),
            clear: resolve(module, "device_clear"),
            stage_texture: resolve(module, "device_stage_texture"),
            stage_map: resolve(module, "gs_stagesurface_map"),
            stage_unmap: resolve(module, "gs_stagesurface_unmap"),
            texture_destroy: resolve(module, "gs_texture_destroy"),
            stage_destroy: resolve(module, "gs_stagesurface_destroy"),
            vertexbuffer_create: resolve(module, "device_vertexbuffer_create"),
            load_vertexbuffer: resolve(module, "device_load_vertexbuffer"),
            vertexbuffer_destroy: resolve(module, "gs_vertexbuffer_destroy"),
        }
    }
}

/// Resolves the export `name` of `module` as the function type `F` its field
/// pins (`libobs/graphics/graphics-internal.h`).
fn resolve<F: Copy>(module: *mut c_void, name: &str) -> F {
    let ptr = dll::require(module, name);
    assert_eq!(
        size_of::<F>(),
        size_of_val(&ptr),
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
    let mut device: *mut c_void = ptr::null_mut();
    // SAFETY: `device` is a valid out-param; `create` writes the handle there.
    let code = unsafe { (exports.create)(&mut device, 0) };
    if !dxgi_probe::factory_exists() {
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
        eprintln!("skipping device-dependent shader assertions: device_create returned {code}");
        None
    }
}

/// A trivial vertex shader and pixel shader with one uniform each and one
/// shared boolean uniform: `Transform` (matrix4x4), `Color` (vec4) and
/// `Enabled` (bool).
const VS_SOURCE: &CStr = c"uniform float4x4 Transform;\n\
struct vtx_in { float4 pos : POSITION; };\n\
struct vtx_out { float4 pos : SV_Position; };\n\
vtx_out main(vtx_in v)\n\
{\n\
    vtx_out o;\n\
    o.pos = mul(v.pos, Transform);\n\
    return o;\n\
}\n";

const PS_SOURCE: &CStr = c"uniform float4 Color;\n\
uniform bool Enabled;\n\
float4 main(float4 pos : SV_Position) : SV_Target\n\
{\n\
    return Enabled ? Color : float4(0.0, 0.0, 0.0, 1.0);\n\
}\n";

const BAD_VS_SOURCE: &CStr =
    c"float4 main(float4 pos : POSITION) : SV_Position { return missing_name; }\n";

const BAD_PS_SOURCE: &CStr =
    c"float4 main(float4 pos : SV_Position) : SV_Target { return missing_name; }\n";

fn identity4() -> Matrix4 {
    let zero = Vec4 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    };
    Matrix4 {
        x: Vec4 { x: 1.0, ..zero },
        y: Vec4 { y: 1.0, ..zero },
        z: Vec4 { z: 1.0, ..zero },
        t: Vec4 { w: 1.0, ..zero },
    }
}

/// Allocates a `gs_vb_data` with three position vertices spanning the
/// clip-space triangle `(-1,-1) (1,-1) (0,1)`; ownership passes to
/// `device_vertexbuffer_create`.
fn alloc_triangle_vb() -> *mut VbData {
    const VERTICES: [[f32; 4]; 3] = [
        [-1.0, -1.0, 0.0, 1.0],
        [1.0, -1.0, 0.0, 1.0],
        [0.0, 1.0, 0.0, 1.0],
    ];
    // SAFETY: a plain allocation; `bmalloc` aborts on failure.
    let points = unsafe { bmalloc(3 * 16) }.cast::<f32>();
    for (i, vertex) in VERTICES.iter().enumerate() {
        // SAFETY: `points` holds room for 3 rows of four floats.
        unsafe { ptr::copy_nonoverlapping(vertex.as_ptr(), points.add(i * 4), 4) };
    }
    // SAFETY: a plain allocation; `bmalloc` aborts on failure.
    let data = unsafe { bmalloc(size_of::<VbData>()) }.cast::<VbData>();
    // SAFETY: `data` is a fresh `VbData`-sized block.
    unsafe {
        data.write(VbData {
            num: 3,
            points: points.cast(),
            normals: ptr::null_mut(),
            tangents: ptr::null_mut(),
            colors: ptr::null_mut(),
            num_tex: 0,
            tvarray: ptr::null_mut(),
        });
    }
    data
}

/// Calls the shader create exports with NULL `error_string`, asserts both
/// succeed, and returns the `(vs, ps)` pair.
///
/// # Safety
/// `device` is a live handle from `device_create`.
unsafe fn compile_pair(exports: &Exports, device: *mut c_void) -> (*mut c_void, *mut c_void) {
    // SAFETY: per the contract above; both sources parse and compile.
    unsafe {
        let vs = (exports.vertexshader_create)(
            device,
            VS_SOURCE.as_ptr(),
            c"shaders_test.hlsl".as_ptr(),
            ptr::null_mut(),
        );
        assert!(!vs.is_null(), "the trivial vertex shader must compile");
        let ps = (exports.pixelshader_create)(
            device,
            PS_SOURCE.as_ptr(),
            c"shaders_test.hlsl".as_ptr(),
            ptr::null_mut(),
        );
        assert!(!ps.is_null(), "the trivial pixel shader must compile");
        (vs, ps)
    }
}

/// Checks the shader parameter accessors on the compiled pair: counts,
/// lookup by index and name, `gs_shader_param_info`, and the absent
/// ViewProj/World shortcuts.
///
/// # Safety
/// `vs` and `ps` are live shaders from `compile_pair`.
unsafe fn check_params(exports: &Exports, vs: *mut c_void, ps: *mut c_void) {
    // SAFETY: per the contract above; every returned name stays alive for
    // the shader's lifetime.
    unsafe {
        assert_eq!((exports.shader_get_num_params)(vs), 1);
        assert_eq!((exports.shader_get_num_params)(ps), 2);
        let transform = (exports.shader_get_param_by_idx)(vs, 0);
        assert!(!transform.is_null(), "Transform must be parameter 0");
        assert!(
            (exports.shader_get_param_by_idx)(vs, 1).is_null(),
            "out-of-range index must return NULL"
        );
        assert_eq!(
            (exports.shader_get_param_by_name)(vs, c"Transform".as_ptr()),
            transform
        );
        assert!(
            (exports.shader_get_param_by_name)(vs, c"Missing".as_ptr()).is_null(),
            "unknown parameter name must return NULL"
        );

        let mut info = GsShaderParamInfo {
            r#type: -1,
            name: ptr::null(),
        };
        (exports.shader_get_param_info)(transform, &mut info);
        assert_eq!(info.r#type, GS_SHADER_PARAM_MATRIX4X4);
        assert_eq!(
            CStr::from_ptr(info.name).to_str().unwrap(),
            "Transform",
            "gs_shader_param_info reports the parameter name"
        );
        (exports.shader_get_param_info)(transform, ptr::null_mut());

        let color = (exports.shader_get_param_by_name)(ps, c"Color".as_ptr());
        assert!(!color.is_null(), "Color must be a pixel shader parameter");
        (exports.shader_get_param_info)(color, &mut info);
        assert_eq!(info.r#type, GS_SHADER_PARAM_VEC4);
        assert_eq!(CStr::from_ptr(info.name).to_str().unwrap(), "Color");
        let enabled = (exports.shader_get_param_by_name)(ps, c"Enabled".as_ptr());
        assert!(
            !enabled.is_null(),
            "Enabled must be a pixel shader parameter"
        );
        (exports.shader_get_param_info)(enabled, &mut info);
        assert_eq!(info.r#type, GS_SHADER_PARAM_BOOL);
        assert_eq!(CStr::from_ptr(info.name).to_str().unwrap(), "Enabled");

        assert!(
            (exports.shader_get_viewproj_matrix)(vs).is_null(),
            "a shader without a ViewProj uniform returns NULL"
        );
        assert!(
            (exports.shader_get_world_matrix)(vs).is_null(),
            "a shader without a World uniform returns NULL"
        );
        assert!(
            (exports.shader_get_viewproj_matrix)(ps).is_null(),
            "a pixel shader has no ViewProj shortcut"
        );
    }
}

/// Sets the uniforms the compiled pair declares: identity `Transform`, red
/// `Color` and `Enabled = true`.
///
/// # Safety
/// `vs` and `ps` are live shaders from `compile_pair`.
unsafe fn set_all_params(exports: &Exports, vs: *mut c_void, ps: *mut c_void) {
    // SAFETY: per the contract above; the pointers are live stack locals.
    unsafe {
        let transform = (exports.shader_get_param_by_name)(vs, c"Transform".as_ptr());
        (exports.shader_set_matrix4)(transform, &identity4());
        let color = (exports.shader_get_param_by_name)(ps, c"Color".as_ptr());
        let red = Vec4 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        };
        (exports.shader_set_vec4)(color, &red);
        let enabled = (exports.shader_get_param_by_name)(ps, c"Enabled".as_ptr());
        (exports.shader_set_bool)(enabled, true);
        // A parameter without a declared default: the call is a no-op.
        (exports.shader_set_default)(enabled);
    }
}

/// Creates a dynamic and a static 16-bit index buffer holding the indices
/// `[0, 1, 2]`, returns the dynamic one (the static one is destroyed after
/// probing its getters), plus an unknown-type buffer exercises the 4-byte
/// fallback.
///
/// # Safety
/// `device` is a live handle from `device_create`.
unsafe fn create_index_buffers(exports: &Exports, device: *mut c_void) -> *mut c_void {
    // SAFETY: per the contract above; the backend owns each `indices` block.
    unsafe {
        assert!(
            (exports.indexbuffer_create)(device, GS_UNSIGNED_SHORT, ptr::null_mut(), 0, 0)
                .is_null(),
            "zero-length index buffers must fail"
        );
        assert!(
            (exports.indexbuffer_create)(device, GS_UNSIGNED_SHORT, ptr::null_mut(), 3, 0)
                .is_null(),
            "a NULL index array must fail"
        );

        let indices = bmalloc(3 * 2);
        ptr::copy_nonoverlapping([0u16, 1, 2].as_ptr().cast::<u8>(), indices.cast(), 6);
        let dynamic =
            (exports.indexbuffer_create)(device, GS_UNSIGNED_SHORT, indices, 3, GS_DYNAMIC);
        assert!(!dynamic.is_null(), "a dynamic 16-bit index buffer");
        assert_eq!((exports.indexbuffer_get_data)(dynamic), indices);
        assert_eq!((exports.indexbuffer_get_num_indices)(dynamic), 3);
        assert_eq!((exports.indexbuffer_get_type)(dynamic), GS_UNSIGNED_SHORT);
        (exports.indexbuffer_flush)(dynamic);
        (exports.indexbuffer_flush_direct)(dynamic, [0u16, 1, 2].as_ptr().cast());

        let static_indices = bmalloc(3 * 2);
        ptr::copy_nonoverlapping([0u16, 1, 2].as_ptr().cast::<u8>(), static_indices.cast(), 6);
        let static_ib =
            (exports.indexbuffer_create)(device, GS_UNSIGNED_SHORT, static_indices, 3, 0);
        assert!(!static_ib.is_null(), "a static 16-bit index buffer");
        assert_eq!((exports.indexbuffer_get_data)(static_ib), static_indices);
        assert_eq!((exports.indexbuffer_get_num_indices)(static_ib), 3);
        // Flush on a non-dynamic buffer is a no-op.
        (exports.indexbuffer_flush)(static_ib);
        (exports.indexbuffer_flush_direct)(static_ib, ptr::null());
        (exports.indexbuffer_destroy)(static_ib);

        let long_indices = bmalloc(3 * 4);
        ptr::copy_nonoverlapping([0u32, 1, 2].as_ptr().cast::<u8>(), long_indices.cast(), 12);
        let unknown = (exports.indexbuffer_create)(device, 99, long_indices, 3, GS_DYNAMIC);
        assert!(
            !unknown.is_null(),
            "an unrecognized index type falls back to 4-byte indices"
        );
        assert_eq!((exports.indexbuffer_get_data)(unknown), long_indices);
        assert_eq!((exports.indexbuffer_get_num_indices)(unknown), 3);
        assert_eq!((exports.indexbuffer_get_type)(unknown), 99);
        (exports.indexbuffer_flush)(unknown);
        (exports.indexbuffer_destroy)(unknown);

        dynamic
    }
}

/// Draws the clip-space triangle through the dynamic index buffer into a
/// 4x4 RGBA render target, reads the center and corner pixels back through
/// a stage surface, and destroys the bound index buffer before a second
/// non-indexed draw (the safe `cur_index_buffer` clear).
///
/// # Safety
/// `device` is a live handle from `device_create`; `vs`, `ps` and `ib` are
/// live handles on it; the vertex buffer allocated here is destroyed here.
unsafe fn draw_and_read_back(
    exports: &Exports,
    device: *mut c_void,
    vs: *mut c_void,
    ps: *mut c_void,
    ib: *mut c_void,
) {
    // SAFETY: per the contract above; every created object is destroyed
    // before returning.
    unsafe {
        let vb = (exports.vertexbuffer_create)(device, alloc_triangle_vb(), 0);
        assert!(!vb.is_null(), "a 3-vertex static vertex buffer");
        let target =
            (exports.texture_create)(device, 4, 4, GS_RGBA, 1, ptr::null(), GS_RENDER_TARGET);
        assert!(!target.is_null(), "a 4x4 render target");
        let surface = (exports.stagesurface_create)(device, 4, 4, GS_RGBA);
        assert!(!surface.is_null(), "a 4x4 stage surface");

        (exports.set_cull_mode)(device, GS_NEITHER);
        (exports.set_viewport)(device, 0, 0, 4, 4);
        (exports.set_render_target)(device, target, ptr::null_mut());
        (exports.clear)(device, GS_CLEAR_COLOR, &color(0.0, 0.0, 0.0, 0.0), 1.0, 0);

        (exports.load_vertexshader)(device, vs);
        (exports.load_pixelshader)(device, ps);
        (exports.load_vertexbuffer)(device, vb);
        (exports.load_indexbuffer)(device, ib);
        assert_eq!((exports.get_vertex_shader)(device), vs);
        assert_eq!((exports.get_pixel_shader)(device), ps);
        (exports.draw)(device, GS_TRIS, 0, 0);

        (exports.set_render_target)(device, ptr::null_mut(), ptr::null_mut());
        (exports.stage_texture)(device, surface, target);
        let mut data: *mut u8 = ptr::null_mut();
        let mut linesize = 0u32;
        assert!(
            (exports.stage_map)(surface, &mut data, &mut linesize),
            "the stage surface must be mappable"
        );
        assert!(linesize >= 16);
        // SAFETY: the mapped stage surface covers the 4x4 RGBA image.
        let pixel = std::slice::from_raw_parts(data.add(2 * linesize as usize + 2 * 4), 4);
        for (got, want) in pixel.iter().zip([255u8, 0, 0, 255]) {
            assert!(
                got.abs_diff(want) <= 1,
                "the drawn triangle center is {pixel:?}, expected red [255, 0, 0, 255]"
            );
        }
        // SAFETY: the corner pixel is within the mapped image.
        let corner_pixel = std::slice::from_raw_parts(data, 4);
        for (got, want) in corner_pixel.iter().zip([0u8, 0, 0, 0]) {
            assert!(
                got.abs_diff(want) <= 1,
                "the cleared corner is {corner_pixel:?}, expected black"
            );
        }
        (exports.stage_unmap)(surface);

        // Destroy the bound index buffer: the safe implementation clears
        // `cur_index_buffer`, so a non-indexed draw falls back to the
        // vertex buffer's count instead of dereferencing freed memory.
        (exports.set_render_target)(device, target, ptr::null_mut());
        (exports.indexbuffer_destroy)(ib);
        (exports.draw)(device, GS_TRIS, 0, 0);

        (exports.load_indexbuffer)(device, ptr::null_mut());
        (exports.load_vertexbuffer)(device, ptr::null_mut());
        (exports.vertexbuffer_destroy)(vb);
        (exports.load_vertexshader)(device, ptr::null_mut());
        (exports.load_pixelshader)(device, ptr::null_mut());
        (exports.shader_destroy)(vs);
        (exports.shader_destroy)(ps);
        (exports.set_render_target)(device, ptr::null_mut(), ptr::null_mut());
        (exports.stage_destroy)(surface);
        (exports.texture_destroy)(target);
    }
}

/// Samples `image` outside of [0, 1]: the shader's own sampler clamps to the
/// right texel, and one that wraps reads the left texel.
const TEXTURE_PS_SOURCE: &CStr = c"uniform texture2d image;\n\
sampler_state clamped {\n\
    Filter = Point;\n\
    AddressU = Clamp;\n\
    AddressV = Clamp;\n\
};\n\
float4 main(float4 pos : SV_Position) : SV_Target\n\
{\n\
    return image.Sample(clamped, float2(1.25, 0.5));\n\
}\n";

/// A device with the pair of shaders that draws [`TEXTURE_PS_SOURCE`].
struct TextureDraw<'a> {
    exports: &'a Exports,
    device: *mut c_void,
    target: *mut c_void,
    surface: *mut c_void,
}

impl TextureDraw<'_> {
    /// Draws the triangle over magenta and returns the center pixel.
    ///
    /// # Safety
    /// The handles are live, and the shaders and the vertex buffer are loaded.
    unsafe fn center(&self) -> [u8; 4] {
        let (exports, device) = (self.exports, self.device);
        // SAFETY: per the contract above; the mapped surface has 4x4 pixels.
        unsafe {
            (exports.set_render_target)(device, self.target, ptr::null_mut());
            (exports.clear)(device, GS_CLEAR_COLOR, &color(1.0, 0.0, 1.0, 1.0), 1.0, 0);
            (exports.draw)(device, GS_TRIS, 0, 0);
            (exports.set_render_target)(device, ptr::null_mut(), ptr::null_mut());
            (exports.stage_texture)(device, self.surface, self.target);
            let mut data: *mut u8 = ptr::null_mut();
            let mut linesize = 0u32;
            assert!((exports.stage_map)(self.surface, &mut data, &mut linesize));
            let pixel = data
                .add(2 * linesize as usize + 2 * 4)
                .cast::<[u8; 4]>()
                .read();
            (exports.stage_unmap)(self.surface);
            pixel
        }
    }
}

/// Sets `image` in each way a caller can and checks what the draw samples.
///
/// # Safety
/// `device` is a live handle from `device_create`.
unsafe fn set_texture_and_read_back(exports: &Exports, device: *mut c_void) {
    const LEFT: [u8; 4] = [128, 0, 0, 255];
    const RIGHT: [u8; 4] = [0, 128, 0, 255];
    // SAFETY: per the contract above; every created object is destroyed
    // before returning.
    unsafe {
        let (vs, unused_ps) = compile_pair(exports, device);
        (exports.shader_destroy)(unused_ps);
        let ps = (exports.pixelshader_create)(
            device,
            TEXTURE_PS_SOURCE.as_ptr(),
            c"texture_test.hlsl".as_ptr(),
            ptr::null_mut(),
        );
        assert!(!ps.is_null(), "the texture pixel shader must compile");
        let transform = (exports.shader_get_param_by_name)(vs, c"Transform".as_ptr());
        (exports.shader_set_matrix4)(transform, &identity4());
        let image = (exports.shader_get_param_by_name)(ps, c"image".as_ptr());
        assert!(!image.is_null());

        let texels = [LEFT, RIGHT];
        let level = texels.as_ptr().cast::<u8>();
        let texture = (exports.texture_create)(device, 2, 1, GS_RGBA, 1, &level, 0);
        assert!(!texture.is_null());
        let wrap = (exports.samplerstate_create)(
            device,
            &GsSamplerInfo {
                filter: GS_FILTER_POINT,
                address_u: GS_ADDRESS_WRAP,
                address_v: GS_ADDRESS_WRAP,
                address_w: GS_ADDRESS_WRAP,
                max_anisotropy: 1,
                border_color: 0,
            },
        );
        assert!(!wrap.is_null());

        let vb = (exports.vertexbuffer_create)(device, alloc_triangle_vb(), 0);
        let draw = TextureDraw {
            exports,
            device,
            target: (exports.texture_create)(
                device,
                4,
                4,
                GS_RGBA,
                1,
                ptr::null(),
                GS_RENDER_TARGET,
            ),
            surface: (exports.stagesurface_create)(device, 4, 4, GS_RGBA),
        };
        assert!(!vb.is_null() && !draw.target.is_null() && !draw.surface.is_null());
        (exports.set_cull_mode)(device, GS_NEITHER);
        // The default blend (SRCALPHA, INVSRCALPHA) would turn the transparent
        // black that an unloaded texture samples into the magenta clear color.
        (exports.enable_blending)(device, false);
        (exports.set_viewport)(device, 0, 0, 4, 4);
        (exports.load_vertexshader)(device, vs);
        (exports.load_pixelshader)(device, ps);
        (exports.load_vertexbuffer)(device, vb);

        (exports.shader_set_texture)(image, texture);
        assert_eq!(draw.center(), RIGHT, "gs_shader_set_texture");

        (exports.shader_set_texture)(image, ptr::null_mut());
        assert_eq!(draw.center(), [0; 4], "NULL unloads the texture");

        (exports.shader_set_texture)(image, texture);
        (exports.shader_set_next_sampler)(image, wrap);
        assert_eq!(draw.center(), LEFT, "the next sampler is applied too");

        // The control: the same texture as sRGB, with gs_shader_set_val().
        let mut value = GsShaderTexture {
            tex: texture,
            srgb: true,
            padding: [0; 7],
        };
        let size = size_of::<GsShaderTexture>();
        (exports.shader_set_val)(image, (&raw const value).cast(), size);
        let srgb = draw.center();
        assert!(
            srgb[0].abs_diff(55) <= 1 && srgb[1..] == LEFT[1..],
            "128 as sRGB is 55 in linear light: {srgb:?}"
        );
        (exports.shader_set_texture)(image, texture);
        assert_eq!(draw.center(), LEFT, "gs_shader_set_texture is not sRGB");

        value.srgb = false;
        (exports.shader_set_val)(image, (&raw const value).cast(), size);
        assert_eq!(draw.center(), LEFT, "gs_shader_set_val without sRGB");
        (exports.shader_set_texture)(image, ptr::null_mut());
        assert_eq!(draw.center(), [0; 4], "NULL after gs_shader_set_val");

        (exports.load_vertexbuffer)(device, ptr::null_mut());
        (exports.load_vertexshader)(device, ptr::null_mut());
        (exports.load_pixelshader)(device, ptr::null_mut());
        (exports.vertexbuffer_destroy)(vb);
        (exports.shader_destroy)(vs);
        (exports.shader_destroy)(ps);
        (exports.samplerstate_destroy)(wrap);
        (exports.texture_destroy)(texture);
        (exports.stage_destroy)(draw.surface);
        (exports.texture_destroy)(draw.target);
    }
}

fn color(r: f32, g: f32, b: f32, a: f32) -> Vec4 {
    Vec4 {
        x: r,
        y: g,
        z: b,
        w: a,
    }
}

/// Asserts a failed shader create returned NULL with a `bmalloc`-owned
/// `error_string` naming the compile failure, then frees that string.
///
/// # Safety
/// `error` is NULL or a `bmalloc` pointer owned by this call.
unsafe fn finish_error_string(error: *mut c_char) {
    // SAFETY: per the contract above.
    unsafe {
        assert!(!error.is_null(), "a compile failure fills error_string");
        let text = CStr::from_ptr(error).to_string_lossy();
        assert!(
            text.to_ascii_lowercase().contains("error"),
            "the compile error text mentions an error: {text}"
        );
        bfree(error.cast());
    }
}

/// Exercises the NULL-handle create/load/get shader exports.
///
/// # Safety
/// Every handle passed is NULL; `sentinel` is a live stack local.
unsafe fn null_shader_create_and_get_paths(
    exports: &Exports,
    null: *mut c_void,
    null_const: *const c_char,
    sentinel: &mut *mut c_char,
) {
    // SAFETY: every handle is NULL; the out-params are live stack locals
    // the NULL-handle paths must leave untouched.
    unsafe {
        assert!(
            (exports.vertexshader_create)(null, VS_SOURCE.as_ptr(), c"f".as_ptr(), sentinel)
                .is_null(),
            "device_vertexshader_create(NULL, ...) must return NULL"
        );
        assert_eq!(*sentinel, ptr::without_provenance_mut(0x1234));
        assert!(
            (exports.vertexshader_create)(null, null_const, null_const, ptr::null_mut()).is_null()
        );
        assert!(
            (exports.pixelshader_create)(null, PS_SOURCE.as_ptr(), c"f".as_ptr(), sentinel)
                .is_null(),
            "device_pixelshader_create(NULL, ...) must return NULL"
        );
        assert!(
            (exports.pixelshader_create)(null, null_const, null_const, ptr::null_mut()).is_null()
        );
        (exports.load_vertexshader)(null, null);
        (exports.load_pixelshader)(null, null);
        assert!((exports.get_vertex_shader)(null).is_null());
        assert!((exports.get_pixel_shader)(null).is_null());

        assert_eq!((exports.shader_get_num_params)(null), 0);
        assert!((exports.shader_get_param_by_idx)(null, 0).is_null());
        assert!((exports.shader_get_param_by_name)(null, c"Transform".as_ptr()).is_null());
        assert!((exports.shader_get_param_by_name)(null, null_const).is_null());
        assert!((exports.shader_get_viewproj_matrix)(null).is_null());
        assert!((exports.shader_get_world_matrix)(null).is_null());
        let mut param_info = GsShaderParamInfo {
            r#type: 77,
            name: ptr::without_provenance(0x1234usize),
        };
        (exports.shader_get_param_info)(null, &mut param_info);
        assert_eq!(
            (param_info.r#type, param_info.name as usize),
            (77, 0x1234),
            "gs_shader_get_param_info(NULL, ...) must not write"
        );
        (exports.shader_get_param_info)(null, ptr::null_mut());
    }
}

/// Exercises the NULL-handle shader setters and destroy export.
///
/// # Safety
/// Every handle passed is NULL; the value pointers are live stack locals.
unsafe fn null_shader_setter_paths(exports: &Exports, null: *mut c_void) {
    let info = Vec4 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    };
    let m3 = Matrix3 {
        x: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
        y: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
        z: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
        t: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
    };
    let v2 = Vec2 { x: 1.0, y: 2.0 };
    let v3 = Vec3 {
        x: 1.0,
        y: 2.0,
        z: 3.0,
        w: 0.0,
    };
    // SAFETY: per the contract above.
    unsafe {
        (exports.shader_set_bool)(null, true);
        (exports.shader_set_float)(null, 1.5);
        (exports.shader_set_int)(null, -7);
        (exports.shader_set_matrix3)(null, &m3);
        (exports.shader_set_matrix4)(null, &identity4());
        (exports.shader_set_vec2)(null, &v2);
        (exports.shader_set_vec3)(null, &v3);
        (exports.shader_set_vec4)(null, &info);
        (exports.shader_set_texture)(null, null);
        (exports.shader_set_val)(null, ptr::null(), 0);
        (exports.shader_set_val)(null, (&info as *const Vec4).cast(), 4);
        (exports.shader_set_default)(null);
        (exports.shader_set_next_sampler)(null, null);
        (exports.shader_destroy)(null);
    }
}

#[test]
fn null_shader_create_and_parameter_exports() {
    isolated(
        module_path!(),
        "null_shader_create_and_parameter_exports",
        || {
            let exports = Exports::load(dll::load());
            let before = live_allocs();
            let null = ptr::null_mut::<c_void>();
            let null_const = ptr::null::<c_char>();
            let mut sentinel = ptr::without_provenance_mut::<c_char>(0x1234);
            // SAFETY: every handle is NULL; the value pointers are stack locals.
            unsafe {
                null_shader_create_and_get_paths(&exports, null, null_const, &mut sentinel);
                null_shader_setter_paths(&exports, null);
            }
            assert_eq!(
                live_allocs(),
                before,
                "NULL-handle shader and parameter exports must not allocate"
            );
        },
    );
}

#[test]
fn null_indexbuffer_and_draw_exports() {
    isolated(module_path!(), "null_indexbuffer_and_draw_exports", || {
        let exports = Exports::load(dll::load());
        let before = live_allocs();
        let null = ptr::null_mut::<c_void>();
        // SAFETY: every handle is NULL; the NULL-handle exports return the
        // documented zero/NULL results without allocating.
        unsafe {
            assert!(
                (exports.indexbuffer_create)(null, GS_UNSIGNED_SHORT, ptr::null_mut(), 0, 0)
                    .is_null(),
                "device_indexbuffer_create(NULL, ...) must return NULL"
            );
            assert!(
                (exports.indexbuffer_create)(null, GS_UNSIGNED_SHORT, null, 3, GS_DYNAMIC)
                    .is_null()
            );
            assert!((exports.indexbuffer_create)(null, GS_UNSIGNED_LONG, null, 3, 0).is_null());
            (exports.load_indexbuffer)(null, null);
            (exports.indexbuffer_destroy)(null);
            (exports.indexbuffer_flush)(null);
            (exports.indexbuffer_flush_direct)(null, null);
            assert!((exports.indexbuffer_get_data)(null).is_null());
            assert_eq!((exports.indexbuffer_get_num_indices)(null), 0);
            assert_eq!(
                (exports.indexbuffer_get_type)(null),
                GS_UNSIGNED_SHORT,
                "gs_indexbuffer_get_type(NULL) must be GS_UNSIGNED_SHORT"
            );
            (exports.draw)(null, GS_POINTS, 0, 0);
            (exports.draw)(null, GS_TRIS, 1, 3);
        }
        assert_eq!(
            live_allocs(),
            before,
            "NULL-handle index-buffer and draw exports must not allocate"
        );
    });
}

#[test]
fn hardware_shader_params_index_buffer_and_draw() {
    isolated(
        module_path!(),
        "hardware_shader_params_index_buffer_and_draw",
        || {
            let exports = Exports::load(dll::load());
            let before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` is live; every created object is destroyed
            // before the device below.
            unsafe {
                let (vs, ps) = compile_pair(&exports, device);
                check_params(&exports, vs, ps);
                set_all_params(&exports, vs, ps);
                let ib = create_index_buffers(&exports, device);
                draw_and_read_back(&exports, device, vs, ps, ib);
                (exports.destroy)(device);
            }
            assert_eq!(
                live_allocs(),
                before,
                "shader, index-buffer and draw teardown balances allocations"
            );
        },
    );
}

/// `gs_shader_set_texture()` stored a value that the draw ignored (#8023).
#[test]
fn hardware_set_texture_is_loaded_by_a_draw() {
    isolated(
        module_path!(),
        "hardware_set_texture_is_loaded_by_a_draw",
        || {
            let exports = Exports::load(dll::load());
            let before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` is live, and destroyed after its objects.
            unsafe {
                set_texture_and_read_back(&exports, device);
                (exports.destroy)(device);
            }
            assert_eq!(live_allocs(), before, "the teardown balances allocations");
        },
    );
}

#[test]
fn hardware_compile_errors_and_malformed_shaders() {
    isolated(
        module_path!(),
        "hardware_compile_errors_and_malformed_shaders",
        || {
            let exports = Exports::load(dll::load());
            let before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` is live; the error strings are freed below.
            unsafe {
                let mut error: *mut c_char = ptr::null_mut();
                let bad_vs = (exports.vertexshader_create)(
                    device,
                    BAD_VS_SOURCE.as_ptr(),
                    c"bad_vs.hlsl".as_ptr(),
                    &mut error,
                );
                assert!(
                    bad_vs.is_null(),
                    "an uncompilable vertex shader returns NULL"
                );
                finish_error_string(error);

                error = ptr::null_mut();
                let bad_ps = (exports.pixelshader_create)(
                    device,
                    BAD_PS_SOURCE.as_ptr(),
                    c"bad_ps.hlsl".as_ptr(),
                    &mut error,
                );
                assert!(
                    bad_ps.is_null(),
                    "an uncompilable pixel shader returns NULL"
                );
                finish_error_string(error);

                error = ptr::null_mut();
                let malformed = (exports.vertexshader_create)(
                    device,
                    c"@@@ not a shader".as_ptr(),
                    c"malformed.hlsl".as_ptr(),
                    &mut error,
                );
                assert!(malformed.is_null(), "a malformed shader returns NULL");
                assert!(
                    error.is_null(),
                    "a parser failure does not produce a compile error string"
                );
                (exports.destroy)(device);
            }
            assert_eq!(
                live_allocs(),
                before,
                "failed shader creation frees its parser data and error strings"
            );
        },
    );
}

#[test]
fn hardware_load_get_roundtrip_and_draw_guards() {
    isolated(
        module_path!(),
        "hardware_load_get_roundtrip_and_draw_guards",
        || {
            let exports = Exports::load(dll::load());
            let before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` is live; every created object is destroyed
            // before the device below.
            unsafe {
                let (vs, ps) = compile_pair(&exports, device);
                let vb = (exports.vertexbuffer_create)(device, alloc_triangle_vb(), 0);
                assert!(!vb.is_null());

                // Guard rows: no vertex shader, no pixel shader, no vertex
                // buffer (num_verts 0) and no render target.
                (exports.draw)(device, GS_POINTS, 0, 0);
                (exports.load_vertexshader)(device, vs);
                assert_eq!((exports.get_vertex_shader)(device), vs);
                (exports.draw)(device, GS_TRIS, 0, 0);
                (exports.load_pixelshader)(device, ps);
                assert_eq!((exports.get_pixel_shader)(device), ps);
                (exports.draw)(device, GS_TRIS, 0, 0);
                (exports.load_vertexbuffer)(device, vb);
                (exports.draw)(device, GS_TRIS, 0, 0);

                // Wrong-kind shader loads are refused and leave the bound
                // shader unchanged.
                (exports.load_vertexshader)(device, ps);
                assert_eq!((exports.get_vertex_shader)(device), vs);
                (exports.load_pixelshader)(device, vs);
                assert_eq!((exports.get_pixel_shader)(device), ps);

                // NULL loads record "no shader"; destroy while bound clears
                // the device's current pointers.
                (exports.load_vertexshader)(device, ptr::null_mut());
                assert!((exports.get_vertex_shader)(device).is_null());
                (exports.load_pixelshader)(device, ptr::null_mut());
                assert!((exports.get_pixel_shader)(device).is_null());

                (exports.load_vertexshader)(device, vs);
                (exports.shader_destroy)(vs);
                assert!(
                    (exports.get_vertex_shader)(device).is_null(),
                    "destroying the bound vertex shader clears it"
                );
                (exports.load_pixelshader)(device, ps);
                (exports.shader_destroy)(ps);
                assert!(
                    (exports.get_pixel_shader)(device).is_null(),
                    "destroying the bound pixel shader clears it"
                );
                (exports.load_vertexbuffer)(device, ptr::null_mut());
                (exports.vertexbuffer_destroy)(vb);
                (exports.destroy)(device);
            }
            assert_eq!(
                live_allocs(),
                before,
                "the load/get round-trip and guard paths balance allocations"
            );
        },
    );
}
