//! Pure, device-free logic of the D3D11 shader, shader-parameter, index-buffer
//! and draw slices: the C ABI structs and enum values, the shader-parser
//! tables, the HLSL rewrite and input-layout mapping, constant-buffer packing,
//! the parameter setter rules, sampler conversion, the FNV-1a compile-cache
//! helpers, the buffer-list and topology helpers, and the index-buffer
//! descriptor decisions from `libobs-d3d11/d3d11-shader.cpp.hpp`,
//! `libobs-d3d11/d3d11-shaderprocessor.cpp.hpp`,
//! `libobs-d3d11/d3d11-indexbuffer.cpp.hpp`, `libobs-d3d11/d3d11-subsystem.hpp`
//! and `libobs/graphics/{graphics.h,shader-param-names.c.h,
//! shader-sampler-convert.c.h,matrix4.c.h}`.
//!
//! Only `std` is used here: no sibling or crate imports, no `#[no_mangle]` and
//! no `extern` blocks. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib.
#![allow(non_camel_case_types, reason = "names mirror the C headers verbatim")]

use std::ffi::{CStr, CString, c_int};

// --- C ABI types -----------------------------------------------------------

/// `struct vec2` of `libobs/graphics/vec2.h`: two floats.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct vec2 {
    pub x: f32,
    pub y: f32,
}

/// `struct vec3` of `libobs/graphics/vec3.h`: x, y, z, w floats in an
/// SSE-aligned union (`__m128` gives 16-byte alignment).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// `struct vec4` of `libobs/graphics/vec4.h`: x, y, z, w floats in an
/// SSE-aligned union.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// `struct matrix3` of `libobs/graphics/matrix3.h`: four `vec3` rows.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct matrix3 {
    pub x: vec3,
    pub y: vec3,
    pub z: vec3,
    pub t: vec3,
}

/// `struct matrix4` of `libobs/graphics/matrix4.h`: four `vec4` rows.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct matrix4 {
    pub x: vec4,
    pub y: vec4,
    pub z: vec4,
    pub t: vec4,
}

/// `enum gs_shader_param_type` (`libobs/graphics/graphics.h:309-323`).
pub type gs_shader_param_type = c_int;

/// `enum gs_shader_type` (`libobs/graphics/graphics.h:336-339`).
pub type gs_shader_type = c_int;

/// `struct gs_shader_param_info` (`libobs/graphics/graphics.h:331-334`):
/// the parameter type first, then the name pointer.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct gs_shader_param_info {
    pub r#type: gs_shader_param_type,
    pub name: *const std::ffi::c_char,
}

const _: () = {
    assert!(std::mem::size_of::<vec2>() == 8);
    assert!(std::mem::size_of::<vec3>() == 16);
    assert!(std::mem::align_of::<vec3>() == 16);
    assert!(std::mem::size_of::<vec4>() == 16);
    assert!(std::mem::align_of::<vec4>() == 16);
    assert!(std::mem::size_of::<matrix3>() == 64);
    assert!(std::mem::align_of::<matrix3>() == 16);
    assert!(std::mem::size_of::<matrix4>() == 64);
    assert!(std::mem::align_of::<matrix4>() == 16);
    assert!(std::mem::offset_of!(matrix4, x) == 0);
    assert!(std::mem::offset_of!(matrix4, y) == 16);
    assert!(std::mem::offset_of!(matrix4, z) == 32);
    assert!(std::mem::offset_of!(matrix4, t) == 48);
    assert!(std::mem::size_of::<gs_shader_param_info>() == 16);
    assert!(std::mem::offset_of!(gs_shader_param_info, r#type) == 0);
    assert!(std::mem::offset_of!(gs_shader_param_info, name) == 8);
};

/// `GS_SHADER_PARAM_*` values (`libobs/graphics/graphics.h:310-322`).
pub mod param {
    pub const UNKNOWN: i32 = 0;
    pub const BOOL: i32 = 1;
    pub const FLOAT: i32 = 2;
    pub const INT: i32 = 3;
    pub const STRING: i32 = 4;
    pub const VEC2: i32 = 5;
    pub const VEC3: i32 = 6;
    pub const VEC4: i32 = 7;
    pub const INT2: i32 = 8;
    pub const INT3: i32 = 9;
    pub const INT4: i32 = 10;
    pub const MATRIX4X4: i32 = 11;
    pub const TEXTURE: i32 = 12;
}

/// `GS_SHADER_VERTEX` / `GS_SHADER_PIXEL` (`graphics.h:337-338`).
pub const GS_SHADER_VERTEX: gs_shader_type = 0;
pub const GS_SHADER_PIXEL: gs_shader_type = 1;

/// `GS_MAX_TEXTURES` (`graphics.h:37`).
pub const GS_MAX_TEXTURES: usize = 8;

/// `GS_POINTS` .. `GS_TRISTRIP` (`graphics.h:48-53`).
pub const GS_POINTS: c_int = 0;
pub const GS_LINES: c_int = 1;
pub const GS_LINESTRIP: c_int = 2;
pub const GS_TRIS: c_int = 3;
pub const GS_TRISTRIP: c_int = 4;

/// `GS_UNSIGNED_SHORT` / `GS_UNSIGNED_LONG` (`graphics.h:98-99`).
pub const GS_UNSIGNED_SHORT: c_int = 0;
pub const GS_UNSIGNED_LONG: c_int = 1;

/// `D3D11_PRIMITIVE_TOPOLOGY` values used by `ConvertGSTopology`
/// (`d3d11-subsystem.hpp:324-343`).
pub const D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED: i32 = 0;
pub const D3D11_PRIMITIVE_TOPOLOGY_POINTLIST: i32 = 1;
pub const D3D11_PRIMITIVE_TOPOLOGY_LINELIST: i32 = 2;
pub const D3D11_PRIMITIVE_TOPOLOGY_LINESTRIP: i32 = 3;
pub const D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST: i32 = 4;
pub const D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP: i32 = 5;

/// `ConvertGSTopology` (`d3d11-subsystem.hpp:324-343`).
pub fn convert_gs_topology(mode: c_int) -> i32 {
    match mode {
        GS_POINTS => D3D11_PRIMITIVE_TOPOLOGY_POINTLIST,
        GS_LINES => D3D11_PRIMITIVE_TOPOLOGY_LINELIST,
        GS_LINESTRIP => D3D11_PRIMITIVE_TOPOLOGY_LINESTRIP,
        GS_TRIS => D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        GS_TRISTRIP => D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        _ => D3D11_PRIMITIVE_TOPOLOGY_POINTLIST,
    }
}

/// `DXGI_FORMAT` values used by the input layout and index buffer.
pub const DXGI_FORMAT_R32G32B32A32_FLOAT: i32 = 2;
pub const DXGI_FORMAT_R32G32_FLOAT: i32 = 16;
pub const DXGI_FORMAT_R8G8B8A8_UNORM: i32 = 28;
pub const DXGI_FORMAT_R32_FLOAT: i32 = 41;
pub const DXGI_FORMAT_R16_UINT: i32 = 57;
pub const DXGI_FORMAT_R32_UINT: i32 = 42;

// --- shader-param-names.c.h ------------------------------------------------

/// `enum gs_sample_filter` (`libobs/graphics/graphics.h`).
pub mod filter {
    pub const POINT: i32 = 0;
    pub const LINEAR: i32 = 1;
    pub const ANISOTROPIC: i32 = 2;
    pub const MIN_MAG_POINT_MIP_LINEAR: i32 = 3;
    pub const MIN_POINT_MAG_LINEAR_MIP_POINT: i32 = 4;
    pub const MIN_POINT_MAG_MIP_LINEAR: i32 = 5;
    pub const MIN_LINEAR_MAG_MIP_POINT: i32 = 6;
    pub const MIN_LINEAR_MAG_POINT_MIP_LINEAR: i32 = 7;
    pub const MIN_MAG_LINEAR_MIP_POINT: i32 = 8;
}

/// `enum gs_address_mode` (`libobs/graphics/graphics.h`).
pub mod address {
    pub const CLAMP: i32 = 0;
    pub const WRAP: i32 = 1;
    pub const MIRROR: i32 = 2;
    pub const BORDER: i32 = 3;
    pub const MIRRORONCE: i32 = 4;
}

/// `get_shader_param_type` (`libobs/graphics/shader-param-names.c.h`), the
/// same table as `obs-graphics/src/shader_param_names.rs`.
pub fn shader_param_type(ty: &[u8]) -> i32 {
    match ty {
        b"float" => param::FLOAT,
        b"float2" => param::VEC2,
        b"float3" => param::VEC3,
        b"float4" => param::VEC4,
        b"int2" => param::INT2,
        b"int3" => param::INT3,
        b"int4" => param::INT4,
        t if t.starts_with(b"texture") => param::TEXTURE,
        b"float4x4" => param::MATRIX4X4,
        b"bool" => param::BOOL,
        b"int" => param::INT,
        b"string" => param::STRING,
        _ => param::UNKNOWN,
    }
}

/// `get_sample_filter`.
pub fn sample_filter(f: &[u8]) -> i32 {
    if f.eq_ignore_ascii_case(b"Anisotropy") {
        return filter::ANISOTROPIC;
    }
    if f.eq_ignore_ascii_case(b"Point") || f == b"MIN_MAG_MIP_POINT" {
        return filter::POINT;
    }
    if f.eq_ignore_ascii_case(b"Linear") || f == b"MIN_MAG_MIP_LINEAR" {
        return filter::LINEAR;
    }
    match f {
        b"MIN_MAG_POINT_MIP_LINEAR" => filter::MIN_MAG_POINT_MIP_LINEAR,
        b"MIN_POINT_MAG_LINEAR_MIP_POINT" => filter::MIN_POINT_MAG_LINEAR_MIP_POINT,
        b"MIN_POINT_MAG_MIP_LINEAR" => filter::MIN_POINT_MAG_MIP_LINEAR,
        b"MIN_LINEAR_MAG_MIP_POINT" => filter::MIN_LINEAR_MAG_MIP_POINT,
        b"MIN_LINEAR_MAG_POINT_MIP_LINEAR" => filter::MIN_LINEAR_MAG_POINT_MIP_LINEAR,
        b"MIN_MAG_LINEAR_MIP_POINT" => filter::MIN_MAG_LINEAR_MIP_POINT,
        _ => filter::LINEAR,
    }
}

/// `get_address_mode`.
pub fn address_mode(m: &[u8]) -> i32 {
    let is = |name: &[u8]| m.eq_ignore_ascii_case(name);
    if is(b"Wrap") || is(b"Repeat") {
        address::WRAP
    } else if is(b"Clamp") || is(b"None") {
        address::CLAMP
    } else if is(b"Mirror") {
        address::MIRROR
    } else if is(b"Border") {
        address::BORDER
    } else if is(b"MirrorOnce") {
        address::MIRRORONCE
    } else {
        address::CLAMP
    }
}

// --- shader-sampler-convert.c.h --------------------------------------------

/// Pure mirror of `struct gs_sampler_info` (`graphics.h:242-249`) with the
/// enum fields widened to `c_int`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SamplerInfo {
    pub filter: c_int,
    pub address_u: c_int,
    pub address_v: c_int,
    pub address_w: c_int,
    pub max_anisotropy: c_int,
    pub border_color: u32,
}

impl Default for SamplerInfo {
    /// `memset(info, 0)` + `max_anisotropy = 1`.
    fn default() -> Self {
        Self {
            filter: 0,
            address_u: 0,
            address_v: 0,
            address_w: 0,
            max_anisotropy: 1,
            border_color: 0,
        }
    }
}

/// C `strtol(str, NULL, radix)` on a byte slice (no NUL required). Leading
/// whitespace, an optional sign and `0x` for base 16 are accepted; overflow
/// saturates at `i64::MAX` (C's `long` is 64-bit on Linux x86-64, 32-bit on
/// Windows).
fn strtol_radix(bytes: &[u8], radix: u32) -> i64 {
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut negative = false;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        negative = bytes[i] == b'-';
        i += 1;
    }
    if radix == 16
        && i + 1 < bytes.len()
        && bytes[i] == b'0'
        && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
    {
        i += 2;
    }
    let mut value: i64 = 0;
    let mut any = false;
    while i < bytes.len() {
        let digit = match bytes[i] {
            b'0'..=b'9' => u32::from(bytes[i] - b'0'),
            b'a'..=b'z' => u32::from(bytes[i] - b'a') + 10,
            b'A'..=b'Z' => u32::from(bytes[i] - b'A') + 10,
            _ => break,
        };
        if digit >= radix {
            break;
        }
        any = true;
        value = value
            .saturating_mul(i64::from(radix))
            .saturating_add(i64::from(digit));
        i += 1;
    }
    if !any {
        return 0;
    }
    if negative {
        value.saturating_neg()
    } else {
        value
    }
}

/// `shader_sampler_convert` (`libobs/graphics/shader-sampler-convert.c.h`):
/// starts from zeroes with `max_anisotropy = 1`, then reads each state/value
/// pair case-insensitively.
pub fn shader_sampler_convert(states: &[&[u8]], values: &[&[u8]], info: &mut SamplerInfo) {
    *info = SamplerInfo::default();
    for (i, state) in states.iter().enumerate() {
        let value = values.get(i).copied().unwrap_or(b"");
        if state.eq_ignore_ascii_case(b"Filter") {
            info.filter = sample_filter(value);
        } else if state.eq_ignore_ascii_case(b"AddressU") {
            info.address_u = address_mode(value);
        } else if state.eq_ignore_ascii_case(b"AddressV") {
            info.address_v = address_mode(value);
        } else if state.eq_ignore_ascii_case(b"AddressW") {
            info.address_w = address_mode(value);
        } else if state.eq_ignore_ascii_case(b"MaxAnisotropy") {
            info.max_anisotropy = strtol_radix(value, 10) as c_int;
        } else if state.eq_ignore_ascii_case(b"BorderColor") {
            // C passes `value + 1` to skip the leading '#'.
            let digits = if value.is_empty() {
                &[][..]
            } else {
                &value[1..]
            };
            info.border_color = strtol_radix(digits, 16) as u32;
        }
    }
}

// --- ShaderProcessor: parsed shader records and BuildString ----------------

/// `enum shader_var_type` (`libobs/graphics/shader-parser.h:39-46`).
pub const SHADER_VAR_NONE: c_int = 0;
pub const SHADER_VAR_IN: c_int = 0;
pub const SHADER_VAR_INOUT: c_int = 1;
pub const SHADER_VAR_OUT: c_int = 2;
pub const SHADER_VAR_UNIFORM: c_int = 3;
pub const SHADER_VAR_CONST: c_int = 4;

/// One parsed `shader_var` (`shader-parser.h:48-57`), copied out of the C
/// parser so the pure helpers and shader objects own plain byte vectors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedVar {
    pub type_name: Vec<u8>,
    pub name: Vec<u8>,
    pub mapping: Option<Vec<u8>>,
    pub var_type: c_int,
    pub array_count: c_int,
    pub default_value: Vec<u8>,
}

/// One parsed `shader_struct` (`shader-parser.h:119-123`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedStruct {
    pub name: Vec<u8>,
    pub vars: Vec<ParsedVar>,
}

/// `cf_preprocessor_get_tokens`'s token text after the rewrite
/// (`ShaderProcessor::BuildString`, `d3d11-shaderprocessor.cpp.hpp:207-241`).
/// The caller stops at the `CFTOKEN_NONE` terminator and passes each token's
/// `str` bytes in order.
pub fn build_string(tokens: &[&[u8]]) -> Result<Vec<u8>, &'static CStr> {
    let mut out = b"static const bool obs_glsl_compile = false;\n\n".to_vec();
    for token in tokens {
        match *token {
            b"POSITION" => out.extend_from_slice(b"SV_Position"),
            b"TARGET" => out.extend_from_slice(b"SV_Target"),
            b"texture2d" => out.extend_from_slice(b"Texture2D"),
            b"texture3d" => out.extend_from_slice(b"Texture3D"),
            b"texture_cube" => out.extend_from_slice(b"TextureCube"),
            b"texture_rect" => return Err(c"texture_rect is not supported in D3D"),
            b"sampler_state" => out.extend_from_slice(b"SamplerState"),
            b"VERTEXID" => out.extend_from_slice(b"SV_VertexID"),
            other => out.extend_from_slice(other),
        }
    }
    Ok(out)
}

/// Error strings of `ShaderProcessor::Process` and the shader constructors,
/// verbatim from the oracle.
pub const ERR_FAILED_TO_PARSE_SHADER: &CStr = c"Failed to parse shader";
pub const ERR_NO_SHADER_STRING: &CStr = c"No shader string specified";
pub const ERR_FAILED_TO_COMPILE_SHADER: &CStr = c"Failed to compile shader";
pub const ERR_FAILED_TO_FIND_MAIN: &CStr = c"Failed to find 'main' shader function";
pub const ERR_UNKNOWN_SEMANTIC_NAME: &CStr = c"Unknown Semantic Name";
pub const ERR_FAILED_CREATE_CONSTANT_BUFFER: &CStr = c"Failed to create constant buffer";
pub const ERR_FAILED_CREATE_VERTEX_SHADER: &CStr = c"Failed to create vertex shader";
pub const ERR_FAILED_CREATE_PIXEL_SHADER: &CStr = c"Failed to create pixel shader";
pub const ERR_FAILED_CREATE_INPUT_LAYOUT: &CStr = c"Failed to create input layout";
pub const ERR_NOT_ALL_PARAMS_SET: &CStr = c"Not all shader parameters were set";
pub const ERR_INVALID_CONSTANT_DATA_SIZE: &CStr = c"Invalid constant data size given to shader";
pub const ERR_COULD_NOT_LOCK_CONSTANT_BUFFER: &CStr = c"Could not lock constant buffer";

/// Log strings of the shader slice, verbatim from the oracle.
pub const LOG_SHADER_PARSER_WARNINGS: &CStr = c"Shader parser errors/warnings:\n%s\n";
pub const LOG_VERTEXSHADER_COMPILE_DETAILS: &CStr =
    c"device_vertexshader_create (D3D11): Compile warnings/errors for %s:\n%s";
pub const LOG_PIXELSHADER_COMPILE_DETAILS: &CStr =
    c"device_pixelshader_create (D3D11): Compiler warnings/errors for %s:\n%s";
pub const LOG_DEVICE_VERTEXSHADER_CREATE_CONST: &CStr = c"device_vertexshader_create (D3D11): %s";
pub const LOG_DEVICE_PIXELSHADER_CREATE_CONST: &CStr = c"device_pixelshader_create (D3D11): %s";
pub const LOG_DEVICE_VERTEXSHADER_CREATE_HR: &CStr =
    c"device_vertexshader_create (D3D11): %s (%08lX)";
pub const LOG_DEVICE_PIXELSHADER_CREATE_HR: &CStr =
    c"device_pixelshader_create (D3D11): %s (%08lX)";
pub const LOG_SPECIFIED_NOT_VERTEX_SHADER: &CStr =
    c"device_load_vertexshader (D3D11): Specified shader is not a vertex shader";
pub const LOG_SPECIFIED_NOT_PIXEL_SHADER: &CStr =
    c"device_load_pixelshader (D3D11): Specified shader is not a pixel shader";
pub const LOG_DEVICE_DRAW_CONST: &CStr = c"device_draw (D3D11): %s";
pub const LOG_DEVICE_DRAW_HR: &CStr = c"device_draw (D3D11): %s (%08lX)";
pub const LOG_DEVICE_INDEXBUFFER_CREATE_HR: &CStr =
    c"device_indexbuffer_create (D3D11): %s (%08lX)";
pub const LOG_REQUIRES_BUFFER: &CStr = c"This vertex shader requires a %s buffer";
pub const LOG_REQUIRES_TEXTURE_BUFFERS: &CStr =
    c"This vertex shader requires at least %u texture buffers.";
pub const LOG_CREATE_SHADER_CACHE_DIR_FAILED: &CStr =
    c"Failed to create shader cache directory, cache may not be available.";
pub const LOG_DISCARD_CACHE_FILE: &CStr = c"Discarding shader cache file %s: %s";

/// `gs_device::AddZStencilState` / `AddRasterState` / `AddBlendState` /
/// `FlushOutputViews` / `UploadParams` `HRError` messages.
pub const ERR_CREATE_DEPTH_STENCIL_STATE: &CStr = c"Failed to create depth stencil state";
pub const ERR_CREATE_RASTER_STATE: &CStr = c"Failed to create rasterizer state";
pub const ERR_CREATE_BLEND_STATE: &CStr = c"Failed to create blend state";
pub const ERR_CREATE_BUFFER: &CStr = c"Failed to create buffer";

// --- Input layout mapping (d3d11-shaderprocessor.cpp.hpp) -----------------

/// `D3D11_INPUT_ELEMENT_DESC`'s fields the builder decides; the COM call
/// fills `AlignedByteOffset = 0`, `InputSlotClass = 0` and
/// `InstanceDataStepRate = 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputElement {
    pub semantic_name: &'static CStr,
    pub semantic_index: u32,
    pub format: i32,
    pub input_slot: u32,
}

const SEMANTIC_INPUT_NAMES: [&[u8]; 6] = [
    b"POSITION",
    b"NORMAL",
    b"COLOR",
    b"TANGENT",
    b"TEXCOORD",
    b"VERTEXID",
];
const SEMANTIC_OUTPUT_NAMES: [&CStr; 6] = [
    c"SV_Position",
    c"NORMAL",
    c"COLOR",
    c"TANGENT",
    c"TEXCOORD",
    c"VERTEXID",
];

/// `ConvertSemanticName` (`d3d11-shaderprocessor.cpp.hpp:30-39`).
fn convert_semantic_name(name: &[u8]) -> Result<&'static CStr, &'static CStr> {
    for (input, output) in SEMANTIC_INPUT_NAMES
        .iter()
        .zip(SEMANTIC_OUTPUT_NAMES.iter())
    {
        if name == *input {
            return Ok(output);
        }
    }
    Err(ERR_UNKNOWN_SEMANTIC_NAME)
}

/// `GetSemanticInfo`: the first ASCII digit of `mapping` starts the decimal
/// index; the substring before it must be one of the table names.
fn get_semantic_info(mapping: &[u8]) -> Result<(&'static CStr, u32), &'static CStr> {
    let index_at = mapping.iter().position(u8::is_ascii_digit);
    let (name_bytes, index) = match index_at {
        Some(pos) => {
            let digits = &mapping[pos..];
            let mut value: i64 = 0;
            for &b in digits {
                if !b.is_ascii_digit() {
                    break;
                }
                value = value.saturating_mul(10).saturating_add(i64::from(b - b'0'));
            }
            (&mapping[..pos], value as u32)
        }
        None => (mapping, 0),
    };
    Ok((convert_semantic_name(name_bytes)?, index))
}

/// `AddInputLayoutVar` (`d3d11-shaderprocessor.cpp.hpp:56-89`).
fn add_input_layout_var(
    var: &ParsedVar,
    layout: &mut Vec<InputElement>,
) -> Result<(), &'static CStr> {
    let mapping = var.mapping.as_deref().unwrap_or(b"");
    let (semantic_name, semantic_index) = get_semantic_info(mapping)?;
    let mut format = 0i32;
    if mapping == b"COLOR" {
        format = DXGI_FORMAT_R8G8B8A8_UNORM;
    } else if mapping == b"POSITION" || mapping == b"NORMAL" || mapping == b"TANGENT" {
        format = DXGI_FORMAT_R32G32B32A32_FLOAT;
    } else if mapping.len() >= 8 && mapping[..8].eq_ignore_ascii_case(b"TEXCOORD") {
        match var.type_name.get(5).copied().unwrap_or(0) {
            0 => format = DXGI_FORMAT_R32_FLOAT,
            b'2' => format = DXGI_FORMAT_R32G32_FLOAT,
            b'3' | b'4' => format = DXGI_FORMAT_R32G32B32A32_FLOAT,
            _ => {}
        }
    }
    layout.push(InputElement {
        semantic_name,
        semantic_index,
        format,
        input_slot: 0,
    });
    Ok(())
}

/// `SetSlot` (`d3d11-shaderprocessor.cpp.hpp:91-103`): assigns the next slot
/// to the first element whose semantic index matches and whose name compares
/// equal case-insensitively.
fn set_slot(layout: &mut [InputElement], name: &CStr, index: u32, slot: &mut u32) -> bool {
    let name_bytes = name.to_bytes();
    for element in layout.iter_mut() {
        if element.semantic_index == index
            && element
                .semantic_name
                .to_bytes()
                .eq_ignore_ascii_case(name_bytes)
        {
            element.input_slot = *slot;
            *slot += 1;
            return true;
        }
    }
    false
}

/// The deepest struct nesting `build_input_layout_from_vars` expands before
/// rejecting the shader. A cycle is caught by the active-struct check below;
/// this caps acyclic chains.
const MAX_STRUCT_NESTING: usize = 64;

fn build_input_layout_from_vars<'a>(
    vars: &[ParsedVar],
    structs: &'a [ParsedStruct],
    layout: &mut Vec<InputElement>,
    active: &mut Vec<&'a [u8]>,
) -> Result<(), &'static CStr> {
    if active.len() >= MAX_STRUCT_NESTING {
        return Err(ERR_FAILED_CREATE_INPUT_LAYOUT);
    }
    for var in vars {
        match var.mapping.as_deref() {
            Some(mapping) => {
                if mapping != b"VERTEXID" {
                    add_input_layout_var(var, layout)?;
                }
            }
            None => {
                if let Some(st) = structs.iter().find(|st| st.name == var.type_name) {
                    // C recurses without a visited set, so a self-referential
                    // `struct S { S x; }` overflows the stack; a struct that
                    // is already being expanded is rejected through the
                    // input-layout error path instead.
                    if active.contains(&st.name.as_slice()) {
                        return Err(ERR_FAILED_CREATE_INPUT_LAYOUT);
                    }
                    active.push(&st.name);
                    let result = build_input_layout_from_vars(&st.vars, structs, layout, active);
                    active.pop();
                    result?;
                }
            }
        }
    }

    // The slot pass runs at the end of every recursive call, exactly as C's
    // `BuildInputLayoutFromVars` does (d3d11-shaderprocessor.cpp.hpp:120-135);
    // for a flat shader this is the same as running it once at the top.
    let mut slot = 0u32;
    set_slot(layout, c"SV_Position", 0, &mut slot);
    set_slot(layout, c"NORMAL", 0, &mut slot);
    set_slot(layout, c"COLOR", 0, &mut slot);
    set_slot(layout, c"TANGENT", 0, &mut slot);
    let mut index = 0u32;
    while set_slot(layout, c"TEXCOORD", index, &mut slot) {
        index += 1;
    }
    Ok(())
}

/// `ShaderProcessor::BuildInputLayout` (`d3d11-shaderprocessor.cpp.hpp:137-148`):
/// the `main` function's params drive the layout and struct-typed params
/// recurse through `structs`.
pub fn build_input_layout(
    main_params: Option<&[ParsedVar]>,
    structs: &[ParsedStruct],
) -> Result<Vec<InputElement>, &'static CStr> {
    let Some(params) = main_params else {
        return Err(ERR_FAILED_TO_FIND_MAIN);
    };
    let mut layout = Vec::new();
    let mut active = Vec::new();
    build_input_layout_from_vars(params, structs, &mut layout, &mut active)?;
    Ok(layout)
}

/// `gs_vertex_shader`'s `hasNormals` / `hasColors` / `hasTangents` /
/// `nTexUnits` (`d3d11-shader.cpp.hpp:37-54, d3d11-subsystem.hpp:767-776`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuffersExpected {
    pub has_normals: bool,
    pub has_colors: bool,
    pub has_tangents: bool,
    pub n_tex_units: u32,
}

/// `gs_vertex_shader::GetBuffersExpected` (`d3d11-shader.cpp.hpp:37-54`).
pub fn get_buffers_expected(layout: &[InputElement]) -> BuffersExpected {
    let mut expected = BuffersExpected::default();
    for input in layout {
        let name = input.semantic_name.to_bytes();
        if name == b"NORMAL" {
            expected.has_normals = true;
        } else if name == b"TANGENT" {
            expected.has_tangents = true;
        } else if name == b"COLOR" {
            expected.has_colors = true;
        } else if name == b"TEXCOORD" {
            expected.n_tex_units += 1;
        }
    }
    expected
}

/// `gs_vertex_shader::NumBuffersExpected` (`d3d11-subsystem.hpp:767-777`).
pub fn num_buffers_expected(expected: &BuffersExpected) -> u32 {
    let mut count = expected.n_tex_units + 1;
    if expected.has_normals {
        count += 1;
    }
    if expected.has_colors {
        count += 1;
    }
    if expected.has_tangents {
        count += 1;
    }
    count
}

// --- Shader parameters and constant-buffer packing -------------------------

/// The construction inputs of a `gs_shader_param`
/// (`gs_shader_param::gs_shader_param`, `d3d11-shaderprocessor.cpp.hpp:139-156`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamInit {
    pub name: Vec<u8>,
    pub param_type: c_int,
    pub texture_id: u32,
    pub array_count: c_int,
    pub pos: usize,
    pub default_value: Vec<u8>,
}

/// `ShaderProcessor::BuildParams` + `AddParam`
/// (`d3d11-shaderprocessor.cpp.hpp:158-178`): uniform variables except
/// `sampler` become parameters; texture types get sequential texture ids,
/// every other type id 0.
pub fn build_params(vars: &[ParsedVar]) -> Vec<ParamInit> {
    let mut params = Vec::new();
    let mut tex_counter = 0u32;
    for var in vars {
        if var.var_type != SHADER_VAR_UNIFORM || var.type_name == b"sampler" {
            continue;
        }
        let param_type = shader_param_type(&var.type_name);
        let texture_id = if param_type == param::TEXTURE {
            let id = tex_counter;
            tex_counter += 1;
            id
        } else {
            0
        };
        params.push(ParamInit {
            name: var.name.clone(),
            param_type,
            texture_id,
            array_count: var.array_count,
            pos: 0,
            default_value: var.default_value.clone(),
        });
    }
    params
}

/// The largest `D3D11_BUFFER_DESC::ByteWidth` a D3D11 constant buffer may
/// have: `D3D11_REQ_CONSTANT_BUFFER_ELEMENT_COUNT (4096) * 16` bytes.
pub const MAX_CONSTANT_BUFFER_BYTE_WIDTH: usize = 65536;

/// `gs_shader::BuildConstantBuffer`'s layout pass
/// (`d3d11-shader.cpp.hpp:140-170`): assigns each parameter's `pos` and
/// returns `constantSize`. A parameter is aligned to a new 16-byte register
/// only when its size does not fit in the remainder of the current one.
///
/// The oracle computes the size with wrapping `size_t` arithmetic and lets
/// `ByteWidth` truncate; this port rejects a size overflow
/// (`checked_mul`/`checked_add`) and any layout above
/// [`MAX_CONSTANT_BUFFER_BYTE_WIDTH`] with
/// [`ERR_FAILED_CREATE_CONSTANT_BUFFER`], the error the oracle throws when
/// `CreateBuffer` refuses the constant buffer.
pub fn build_constant_buffer_layout(params: &mut [ParamInit]) -> Result<usize, &'static CStr> {
    let mut constant_size: usize = 0;
    for param in params.iter_mut() {
        let mut size: usize = match param.param_type {
            param::BOOL | param::INT | param::FLOAT => 4,
            param::INT2 | param::VEC2 => 8,
            param::INT3 | param::VEC3 => 12,
            param::INT4 | param::VEC4 => 16,
            param::MATRIX4X4 => 64,
            param::TEXTURE | param::STRING | param::UNKNOWN => continue,
            _ => continue,
        };
        if param.array_count != 0 {
            // C converts the `int` count to `size_t`, so a negative count is
            // a huge value; `checked_mul` rejects it instead of wrapping.
            let count = param.array_count as isize as usize;
            size = size
                .checked_mul(count)
                .ok_or(ERR_FAILED_CREATE_CONSTANT_BUFFER)?;
        }
        if size != 0 && (constant_size & 15) != 0 {
            let align_max = constant_size
                .checked_add(15)
                .ok_or(ERR_FAILED_CREATE_CONSTANT_BUFFER)?
                & !15usize;
            let end = size
                .checked_add(constant_size)
                .ok_or(ERR_FAILED_CREATE_CONSTANT_BUFFER)?;
            if end > align_max {
                constant_size = align_max;
            }
        }
        param.pos = constant_size;
        constant_size = constant_size
            .checked_add(size)
            .ok_or(ERR_FAILED_CREATE_CONSTANT_BUFFER)?;
        if constant_size > MAX_CONSTANT_BUFFER_BYTE_WIDTH {
            return Err(ERR_FAILED_CREATE_CONSTANT_BUFFER);
        }
    }
    Ok(constant_size)
}

/// `bd.ByteWidth = (constantSize + 15) & 0xFFFFFFF0`
/// (`d3d11-shader.cpp.hpp:172`): rounds up to a 16-byte register and rejects
/// sizes whose width is not a valid D3D11 constant buffer (over
/// [`MAX_CONSTANT_BUFFER_BYTE_WIDTH`] or not representable in a `u32`).
pub fn constant_buffer_byte_width(constant_size: usize) -> Option<u32> {
    let rounded = constant_size.checked_add(15)? & !15usize;
    if rounded > MAX_CONSTANT_BUFFER_BYTE_WIDTH {
        return None;
    }
    u32::try_from(rounded).ok()
}

/// `ShaderConstantPack` (`libobs-d3d11/d3d11-constant-pack.hpp`): the
/// packing, dirty/uploaded tracking and upload-avoidance rules of a shader's
/// constant buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderConstantPack {
    pub data: Vec<u8>,
    pub last_uploaded: Vec<u8>,
    pub dirty: bool,
    pub uploaded: bool,
}

impl Default for ShaderConstantPack {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            last_uploaded: Vec::new(),
            dirty: true,
            uploaded: false,
        }
    }
}

impl ShaderConstantPack {
    /// `Reserve`.
    pub fn reserve(&mut self, size: usize) {
        self.data.reserve(size);
        self.last_uploaded.reserve(size);
    }

    /// `Reset`: clears `data` keeping capacity.
    pub fn reset(&mut self, size: usize) {
        self.data.clear();
        self.data.reserve(size);
    }

    /// `Put`: appends `value` at byte offset `pos`, zero-padding any gap.
    pub fn put(&mut self, pos: usize, value: &[u8]) {
        if pos > self.data.len() {
            self.data.resize(pos, 0);
        }
        self.data.extend_from_slice(value);
    }

    /// `MarkDirty`.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// `Invalidate`.
    pub fn invalidate(&mut self) {
        self.dirty = true;
        self.uploaded = false;
        self.last_uploaded.clear();
    }

    /// `CanSkipPack`.
    pub fn can_skip_pack(&self, expected_size: usize) -> bool {
        self.uploaded && !self.dirty && self.last_uploaded.len() == expected_size
    }

    /// `NeedsUpload`.
    pub fn needs_upload(&self) -> bool {
        if self.data.is_empty() {
            return false;
        }
        if !self.uploaded || self.last_uploaded.len() != self.data.len() {
            return true;
        }
        self.last_uploaded.as_slice() != self.data.as_slice()
    }

    /// `MarkUploaded`.
    pub fn mark_uploaded(&mut self) {
        if self.data.is_empty() {
            self.last_uploaded.clear();
        } else {
            self.last_uploaded.clear();
            self.last_uploaded.extend_from_slice(&self.data);
        }
        self.uploaded = true;
        self.dirty = false;
    }
}

/// The heap representation of a `gs_shader_param`
/// (`d3d11-subsystem.hpp:664-681`) the shader slice keeps. Because the C ABI
/// exposes a parameter pointer, every parameter lives behind a stable heap
/// allocation in `shaders.rs`; this record carries its fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamValue {
    pub name: CString,
    pub param_type: c_int,
    pub texture_id: u32,
    pub next_sampler: usize,
    pub array_count: c_int,
    pub pos: usize,
    pub cur_value: Vec<u8>,
    pub default_value: Vec<u8>,
    pub changed: bool,
    pub has_shader: bool,
    /// The owning `Shader`'s address (`gs_shader_param::shader`); 0 until
    /// the shader binds its parameters and marks `has_shader`.
    pub shader: usize,
}

impl ParamValue {
    /// `gs_shader_param::gs_shader_param`: empty value, unchanged, no
    /// shader yet.
    pub fn from_init(init: &ParamInit) -> Self {
        Self {
            name: CString::new(init.name.clone()).unwrap_or_default(),
            param_type: init.param_type,
            texture_id: init.texture_id,
            next_sampler: 0,
            array_count: init.array_count,
            pos: init.pos,
            cur_value: Vec::new(),
            default_value: init.default_value.clone(),
            changed: false,
            has_shader: false,
            shader: 0,
        }
    }
}

/// `shader_setval_inline` (`d3d11-shader.cpp.hpp:510-528`): resizes, compares
/// and copies, marking `changed` and the constant pack dirty only when the
/// size or content differs. `data == None` with `size > 0` would be a NULL
/// dereference in C and is treated as a no-op here; `None` with `size == 0`
/// is an empty slice.
pub fn set_val_inline(
    param: &mut ParamValue,
    data: Option<&[u8]>,
    size: usize,
    pack: &mut ShaderConstantPack,
) {
    let Some(slice) = data else {
        if size != 0 {
            return;
        }
        if param.cur_value.is_empty() {
            return;
        }
        param.cur_value.clear();
        param.changed = true;
        if param.has_shader && param.param_type != param::TEXTURE {
            pack.mark_dirty();
        }
        return;
    };
    if slice.len() < size {
        return;
    }
    let size_changed = param.cur_value.len() != size;
    if size_changed {
        param.cur_value.resize(size, 0);
    }
    if size_changed || param.cur_value[..size] != slice[..size] {
        param.cur_value[..size].copy_from_slice(&slice[..size]);
        param.changed = true;
        if param.has_shader && param.param_type != param::TEXTURE {
            pack.mark_dirty();
        }
    }
}

/// `gs_shader_set_default`: copies the default value through
/// `shader_setval_inline` when one was parsed.
pub fn set_default(param: &mut ParamValue, pack: &mut ShaderConstantPack) {
    if !param.default_value.is_empty() {
        let default = param.default_value.clone();
        let len = default.len();
        set_val_inline(param, Some(&default), len, pack);
    }
}

/// The tail of `gs_shader::BuildConstantBuffer`
/// (`d3d11-shader.cpp.hpp:184-192`): marks every parameter as owned by the
/// shader, records the texture-parameter indices and applies the defaults.
pub fn bind_params_to_shader(params: &mut [ParamValue], pack: &mut ShaderConstantPack) {
    pack.invalidate();
    for param in params.iter_mut() {
        param.has_shader = true;
    }
    for param in params.iter_mut() {
        set_default(param, pack);
    }
}

/// The texture-parameter indices in parameter order
/// (`texParamIndices`, `d3d11-shader.cpp.hpp:186-191`).
pub fn texture_param_indices(params: &[ParamValue]) -> Vec<usize> {
    params
        .iter()
        .enumerate()
        .filter(|(_, param)| param.param_type == param::TEXTURE)
        .map(|(index, _)| index)
        .collect()
}

/// One `UploadParams` pass (`d3d11-shader.cpp.hpp:364-397`). `full` is false
/// for the skip path (only texture parameters are visited); otherwise
/// `data` is the complete packed constant buffer and `needs_upload` says
/// whether it must be mapped and copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadPlan {
    pub texture_indices: Vec<usize>,
    pub full: bool,
    pub data: Vec<u8>,
    pub needs_upload: bool,
}

/// Plans `gs_shader::UploadParams`: the skip path visits only the texture
/// parameters; the full path requires every non-texture parameter to have a
/// value, packs it into a zero-padded buffer of `constant_size` bytes (the
/// same error strings as the oracle) and decides whether the buffer must be
/// uploaded.
pub fn upload_plan(
    params: &[ParamValue],
    tex_param_indices: &[usize],
    constant_size: usize,
    pack: &ShaderConstantPack,
) -> Result<UploadPlan, &'static CStr> {
    if pack.can_skip_pack(constant_size) {
        return Ok(UploadPlan {
            texture_indices: tex_param_indices.to_vec(),
            full: false,
            data: Vec::new(),
            needs_upload: false,
        });
    }
    let mut const_data = pack.clone();
    const_data.reset(constant_size);
    let mut texture_indices = Vec::new();
    for (index, param) in params.iter().enumerate() {
        if param.param_type != param::TEXTURE {
            if param.cur_value.is_empty() {
                return Err(ERR_NOT_ALL_PARAMS_SET);
            }
            const_data.put(param.pos, &param.cur_value);
        } else {
            texture_indices.push(index);
        }
    }
    if const_data.data.len() != constant_size {
        return Err(ERR_INVALID_CONSTANT_DATA_SIZE);
    }
    Ok(UploadPlan {
        texture_indices,
        full: true,
        needs_upload: const_data.needs_upload(),
        data: const_data.data,
    })
}

/// The decoded 16-byte `gs_shader_texture` (`graphics.h:325-328`) stored in a
/// texture parameter's `curValue`: `tex` pointer then `bool srgb`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureParamValue {
    pub tex: usize,
    pub srgb: bool,
}

/// `gs_shader::UpdateTextureParam`'s decode (`d3d11-shader.cpp.hpp:321-336`):
/// only a 16-byte value is read; anything else is ignored.
pub fn decode_texture_param(cur_value: &[u8]) -> Option<TextureParamValue> {
    if cur_value.len() != 16 {
        return None;
    }
    let mut ptr_bytes = [0u8; 8];
    ptr_bytes.copy_from_slice(&cur_value[..8]);
    Some(TextureParamValue {
        tex: usize::from_ne_bytes(ptr_bytes),
        srgb: cur_value[8] != 0,
    })
}

/// The `gs_shader_texture` that `gs_shader_set_texture` stores: `tex`, then
/// `srgb` and its padding as zeros.
pub fn encode_texture_param(tex: usize) -> [u8; 16] {
    let mut value = [0u8; 16];
    value[..8].copy_from_slice(&tex.to_ne_bytes());
    value
}

// --- Compile cache helpers (d3d11-shader.cpp.hpp:19-27, 194-318) -----------

/// `fnv1a_hash` with C's signed `char` sign-extended to `uint64_t`.
pub fn fnv1a_hash(bytes: &[u8]) -> u64 {
    const FNV_OFFSET: u64 = 14695981039346656037;
    const FNV_PRIME: u64 = 1099511628211;
    let mut hash = FNV_OFFSET;
    for &b in bytes {
        hash ^= (b as i8 as i64) as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// `snprintf(hashstr, sizeof(hashstr), "%02llx", hash)` followed by `.v2`.
pub fn cache_file_name(hash: u64) -> String {
    format!("{hash:02x}.v2")
}

/// `std::filesystem::u8path(program_data) / hashstr + ".v2"`: a separator is
/// inserted unless the base is empty or already ends with `/` or `\`.
pub fn cache_path(program_data: &[u8], hash: u64) -> Vec<u8> {
    let mut path = program_data.to_vec();
    if !path.is_empty() && !matches!(path.last(), Some(b'\\' | b'/')) {
        path.push(b'\\');
    }
    path.extend_from_slice(cache_file_name(hash).as_bytes());
    path
}

/// The reasons `removeCacheFile` logs.
pub const CACHE_TRUNCATED: &CStr = c"truncated or unreadable";
pub const CACHE_READ_ERROR: &CStr = c"read error";
pub const CACHE_CHECKSUM_MISMATCH: &CStr = c"checksum mismatch";
pub const CACHE_BLOB_ALLOC_FAILED: &CStr = c"cache blob allocation failed";
pub const CACHE_WRITE_ERROR: &CStr = c"write error";

/// Validates an on-disk cache file's contents: at least one checksum byte
/// plus a trailing native-endian `u64` FNV-1a checksum of the leading blob
/// bytes. Returns the blob slice or the `removeCacheFile` reason.
pub fn check_cache_file(contents: &[u8]) -> Result<&[u8], &'static CStr> {
    if contents.len() <= std::mem::size_of::<u64>() {
        return Err(CACHE_TRUNCATED);
    }
    let blob_len = contents.len() - std::mem::size_of::<u64>();
    let (blob, checksum_bytes) = contents.split_at(blob_len);
    let mut checksum_array = [0u8; 8];
    checksum_array.copy_from_slice(checksum_bytes);
    let checksum = u64::from_ne_bytes(checksum_array);
    if fnv1a_hash(blob) == checksum {
        Ok(blob)
    } else {
        Err(CACHE_CHECKSUM_MISMATCH)
    }
}

/// The bytes written to a cache file: the shader blob followed by its
/// native-endian FNV-1a checksum.
pub fn cache_file_contents(blob: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(blob.len() + std::mem::size_of::<u64>());
    out.extend_from_slice(blob);
    out.extend_from_slice(&fnv1a_hash(blob).to_ne_bytes());
    out
}

// --- Matrix helpers (libobs/graphics/matrix4.c.h) --------------------------

/// `matrix4_from_matrix3` (`matrix4.c.h:20-27`): copies the four `vec3`
/// rows into the upper 3x4 and sets `t.w = 1.0`.
pub fn matrix4_from_matrix3(m: &[f32; 16]) -> [f32; 16] {
    let mut out = *m;
    out[15] = 1.0;
    out
}

/// Copies a row-major `[f32; 16]` into the 16-byte-aligned `matrix4` layout
/// (`libobs/graphics/matrix4.h`: four `vec4` rows, 64 bytes) used by the
/// host `gs_matrix_get`.
pub fn matrix4_from_floats(m: &[f32; 16]) -> matrix4 {
    matrix4 {
        x: vec4 {
            x: m[0],
            y: m[1],
            z: m[2],
            w: m[3],
        },
        y: vec4 {
            x: m[4],
            y: m[5],
            z: m[6],
            w: m[7],
        },
        z: vec4 {
            x: m[8],
            y: m[9],
            z: m[10],
            w: m[11],
        },
        t: vec4 {
            x: m[12],
            y: m[13],
            z: m[14],
            w: m[15],
        },
    }
}

/// Copies a `matrix4` back to its row-major `[f32; 16]` form.
pub fn matrix4_to_floats(m: &matrix4) -> [f32; 16] {
    [
        m.x.x, m.x.y, m.x.z, m.x.w, m.y.x, m.y.y, m.y.z, m.y.w, m.z.x, m.z.y, m.z.z, m.z.w, m.t.x,
        m.t.y, m.t.z, m.t.w,
    ]
}

/// `matrix4_transpose`.
pub fn matrix4_transpose(m: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for row in 0..4 {
        for col in 0..4 {
            out[col * 4 + row] = m[row * 4 + col];
        }
    }
    out
}

/// `matrix4_mul` (`matrix4.c.h:57-82`): `dst = m1 * m2` (row-major).
pub fn matrix4_mul(m1: &[f32; 16], m2: &[f32; 16]) -> [f32; 16] {
    let t = matrix4_transpose(m2);
    let mut out = [0.0f32; 16];
    for row in 0..4 {
        for col in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += m1[row * 4 + k] * t[col * 4 + k];
            }
            out[row * 4 + col] = sum;
        }
    }
    out
}

/// `gs_device::UpdateViewProjMatrix`'s right-handed Z fix-up
/// (`d3d11-subsystem.cpp.hpp:864-881`): negates `.z` of the four rows.
pub fn negate_view_matrix_z(m: &mut [f32; 16]) {
    m[2] = -m[2];
    m[6] = -m[6];
    m[10] = -m[10];
    m[14] = -m[14];
}

// --- Vertex buffer list (d3d11-vertexbuffer.cpp.hpp) -----------------------

/// The strides `MakeBufferList` assigns: `sizeof(vec3)`, `uint32_t`, the UV
/// element sizes from the vertex data.
pub const VEC3_STRIDE: u32 = 16;
pub const COLOR_STRIDE: u32 = 4;

/// The buffers a `gs_vertex_buffer` owns, as addresses, and their element
/// sizes: the pure input of `MakeBufferList`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BufferListSource {
    pub vertex_buffer: usize,
    pub normal_buffer: usize,
    pub color_buffer: usize,
    pub tangent_buffer: usize,
    pub uv_buffers: Vec<usize>,
    pub uv_sizes: Vec<usize>,
}

/// One slot of `MakeBufferList`'s output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferListEntry {
    pub buffer: usize,
    pub stride: u32,
}

/// The log messages `MakeBufferList` emits: a missing required buffer per
/// semantic name, or the UV shortfall (in buffers, i.e. `n_tex_units`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferListLog {
    MissingBuffer(&'static CStr),
    MissingTextureBuffers(u32),
}

/// `gs_vertex_buffer::MakeBufferList` (`d3d11-vertexbuffer.cpp.hpp:28-76`):
/// the position buffer, then the optional normal/color/tangent buffers in
/// that order, then up to `n_tex_units` UV buffers when the vertex buffer
/// has enough of them. Each missing required buffer logs and is skipped; too
/// few UV buffers logs once and contributes none. The caller clamps the
/// result to the 32 input slots.
pub fn make_buffer_list(
    src: &BufferListSource,
    has_normals: bool,
    has_colors: bool,
    has_tangents: bool,
    n_tex_units: u32,
) -> (Vec<BufferListEntry>, Vec<BufferListLog>) {
    let mut entries = Vec::new();
    let mut logs = Vec::new();
    let mut push = |buffer: usize, stride: u32, name: Option<&'static CStr>| {
        if buffer != 0 {
            entries.push(BufferListEntry { buffer, stride });
        } else if let Some(name) = name {
            logs.push(BufferListLog::MissingBuffer(name));
        }
    };
    push(src.vertex_buffer, VEC3_STRIDE, Some(c"point"));
    if has_normals {
        push(src.normal_buffer, VEC3_STRIDE, Some(c"normal"));
    }
    if has_colors {
        push(src.color_buffer, COLOR_STRIDE, Some(c"color"));
    }
    if has_tangents {
        push(src.tangent_buffer, VEC3_STRIDE, Some(c"tangent"));
    }
    if n_tex_units as usize <= src.uv_buffers.len() {
        for i in 0..n_tex_units as usize {
            let stride = src.uv_sizes.get(i).copied().unwrap_or(0) as u32;
            entries.push(BufferListEntry {
                buffer: src.uv_buffers[i],
                stride,
            });
        }
    } else {
        logs.push(BufferListLog::MissingTextureBuffers(n_tex_units));
    }
    (entries, logs)
}

// --- Index buffer decisions (d3d11-indexbuffer.cpp.hpp) --------------------

/// `gs_index_buffer`'s `indexSize` (`d3d11-indexbuffer.cpp.hpp:29-45`):
/// `GS_UNSIGNED_SHORT` -> 2, `GS_UNSIGNED_LONG` -> 4. The oracle leaves
/// `indexSize` uninitialised for any other type; this port uses 4 bytes
/// (`GS_UNSIGNED_LONG`'s size, R32_UINT), a documented deviation.
pub fn index_size(ty: c_int) -> usize {
    match ty {
        GS_UNSIGNED_SHORT => 2,
        GS_UNSIGNED_LONG => 4,
        _ => 4,
    }
}

/// `D3D11_BUFFER_DESC.ByteWidth = indexSize * num`; `None` when the product
/// overflows `usize` or does not fit in the `UINT` field (the oracle
/// truncates, which would make the buffer smaller than the flush copy).
pub fn index_buffer_byte_width(size: usize, num: usize) -> Option<u32> {
    size.checked_mul(num)
        .and_then(|bytes| u32::try_from(bytes).ok())
}

/// `gs_index_buffer::InitBuffer` (`d3d11-indexbuffer.cpp.hpp:50-64`): the
/// buffer description fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexBufferDesc {
    pub byte_width: u32,
    pub usage: u32,
    pub bind_flags: u32,
    pub cpu_access_flags: u32,
}

pub const D3D11_USAGE_DEFAULT: u32 = 0;
pub const D3D11_USAGE_DYNAMIC: u32 = 2;
pub const D3D11_BIND_INDEX_BUFFER: u32 = 2;
pub const D3D11_CPU_ACCESS_WRITE: u32 = 0x0001_0000;

/// `InitBuffer`'s descriptor: dynamic buffers are `D3D11_USAGE_DYNAMIC` with
/// `CPU_ACCESS_WRITE`, static ones `D3D11_USAGE_DEFAULT`; both bind as an
/// index buffer. `None` when the byte width does not fit in a `UINT`.
pub fn index_buffer_desc(size: usize, num: usize, dynamic: bool) -> Option<IndexBufferDesc> {
    Some(IndexBufferDesc {
        byte_width: index_buffer_byte_width(size, num)?,
        usage: if dynamic {
            D3D11_USAGE_DYNAMIC
        } else {
            D3D11_USAGE_DEFAULT
        },
        bind_flags: D3D11_BIND_INDEX_BUFFER,
        cpu_access_flags: if dynamic { D3D11_CPU_ACCESS_WRITE } else { 0 },
    })
}

/// `device_load_indexbuffer`'s `DXGI_FORMAT` choice
/// (`d3d11-subsystem.cpp.hpp:1973-1998`): 2-byte indices are `R16_UINT`;
/// everything else (and a NULL buffer) is `R32_UINT`.
pub fn index_format(size: usize) -> i32 {
    if size == 2 {
        DXGI_FORMAT_R16_UINT
    } else {
        DXGI_FORMAT_R32_UINT
    }
}

/// `gs_index_buffer`'s constructor: a negative count is a huge `size_t` in C
/// (`DataPtr` of `bmalloc`ed indices); `num` is stored as `size_t`. The port
/// keeps the oracle's `size_t` conversion (`num as usize`) and rejects a
/// NULL index array or zero count before building a buffer.
pub fn index_buffer_has_data(indices: *const std::ffi::c_void, num: usize) -> bool {
    !indices.is_null() && num != 0
}

// --- Draw count selection (d3d11-subsystem.cpp.hpp:2450-2466) --------------

/// The vertex count passed to `Draw`/`DrawIndexed`: when the caller passes
/// zero, an index buffer supplies its index count, otherwise the vertex
/// buffer supplies its vertex count.
pub fn draw_count(
    has_index_buffer: bool,
    num_verts: u32,
    index_count: usize,
    vertex_count: usize,
) -> u32 {
    if num_verts != 0 {
        return num_verts;
    }
    if has_index_buffer {
        index_count as u32
    } else {
        vertex_count as u32
    }
}
