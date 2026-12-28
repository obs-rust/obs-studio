//! Pure, device-free helpers of the `gs_create` boot path: the C ABI structs,
//! constants and validation / buffer-description / blend-state logic from
//! `libobs-d3d11/d3d11-vertexbuffer.cpp.hpp`, `libobs-d3d11/d3d11-subsystem.hpp`
//! and `libobs/graphics/graphics.h`.
//!
//! Only `std` is used here: no sibling or crate imports, no `#[no_mangle]` and
//! no `extern` blocks. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib, whose exports CGU would duplicate the
//! `obs-graphics` and `obs-c-oracle` symbols in `obs-tests-graphics`.
#![cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "the Windows-only vertexbuffer and blend modules are its only users"
    )
)]
#![allow(non_camel_case_types, reason = "names mirror the C headers verbatim")]
#![allow(
    unsafe_code,
    reason = "free_vb_data_with walks the C gs_vb_data pointer graph"
)]

use std::ffi::{CStr, c_int, c_void};
use std::mem::size_of;

/// `sizeof(struct vec3)` (`libobs/graphics/vec3.h:34`): x, y, z, w floats.
pub const VEC3_SIZE: usize = 16;
/// `sizeof(uint32_t)`: one vertex color.
pub const COLOR_SIZE: usize = 4;
/// `sizeof(float)`: one texture coordinate component.
pub const FLOAT_SIZE: usize = 4;

/// `enum gs_blend_type` of `libobs/graphics/graphics.h`.
pub type gs_blend_type = c_int;
/// `enum gs_blend_op_type` of `libobs/graphics/graphics.h`.
pub type gs_blend_op_type = c_int;

/// `enum gs_blend_type` values (`libobs/graphics/graphics.h:108-120`).
pub const GS_BLEND_ZERO: c_int = 0;
pub const GS_BLEND_ONE: c_int = 1;
pub const GS_BLEND_SRCCOLOR: c_int = 2;
pub const GS_BLEND_INVSRCCOLOR: c_int = 3;
pub const GS_BLEND_SRCALPHA: c_int = 4;
pub const GS_BLEND_INVSRCALPHA: c_int = 5;
pub const GS_BLEND_DSTCOLOR: c_int = 6;
pub const GS_BLEND_INVDSTCOLOR: c_int = 7;
pub const GS_BLEND_DSTALPHA: c_int = 8;
pub const GS_BLEND_INVDSTALPHA: c_int = 9;
pub const GS_BLEND_SRCALPHASAT: c_int = 10;

/// `enum gs_blend_op_type` values (`libobs/graphics/graphics.h:122-128`).
pub const GS_BLEND_OP_ADD: c_int = 0;
pub const GS_BLEND_OP_SUBTRACT: c_int = 1;
pub const GS_BLEND_OP_REVERSE_SUBTRACT: c_int = 2;
pub const GS_BLEND_OP_MIN: c_int = 3;
pub const GS_BLEND_OP_MAX: c_int = 4;

/// `D3D11_USAGE_DEFAULT` / `D3D11_USAGE_DYNAMIC`, `D3D11_CPU_ACCESS_WRITE` and
/// `D3D11_BIND_VERTEX_BUFFER` (d3d11.h).
const D3D11_USAGE_DEFAULT: u32 = 0;
const D3D11_USAGE_DYNAMIC: u32 = 2;
const D3D11_CPU_ACCESS_WRITE: u32 = 0x1_0000;
const D3D11_BIND_VERTEX_BUFFER: u32 = 1;

/// `struct gs_tvertarray` of `libobs/graphics/graphics.h`.
#[repr(C)]
pub struct gs_tvertarray {
    pub width: usize,
    pub array: *mut c_void,
}

/// `struct gs_vb_data` of `libobs/graphics/graphics.h`.
#[repr(C)]
pub struct gs_vb_data {
    pub num: usize,
    pub points: *mut c_void,
    pub normals: *mut c_void,
    pub tangents: *mut c_void,
    pub colors: *mut c_void,
    pub num_tex: usize,
    pub tvarray: *mut gs_tvertarray,
}

/// `D3D11_BUFFER_DESC` (d3d11.h): 6 `UINT`s, 24 bytes; C zeroes it before
/// filling the fields it uses (`d3d11-vertexbuffer.cpp.hpp:82-88`).
#[repr(C)]
pub struct BufferDesc {
    pub byte_width: u32,
    pub usage: u32,
    pub bind_flags: u32,
    pub cpu_access_flags: u32,
    pub misc_flags: u32,
    pub structure_byte_stride: u32,
}

const _: () = assert!(size_of::<BufferDesc>() == 24);

/// The buffer description `InitBuffer` builds
/// (`d3d11-vertexbuffer.cpp.hpp:76-89`): dynamic buffers take
/// `D3D11_USAGE_DYNAMIC` + `D3D11_CPU_ACCESS_WRITE`, static buffers
/// `D3D11_USAGE_DEFAULT` with no CPU access; both bind as vertex buffers and
/// size `element_size * num_verts` bytes (saturating at `u32::MAX`, where
/// D3D11 rejects oversized buffers anyway).
pub fn buffer_desc(element_size: usize, num_verts: usize, dynamic: bool) -> BufferDesc {
    BufferDesc {
        byte_width: u32::try_from(element_size.saturating_mul(num_verts)).unwrap_or(u32::MAX),
        usage: if dynamic {
            D3D11_USAGE_DYNAMIC
        } else {
            D3D11_USAGE_DEFAULT
        },
        bind_flags: D3D11_BIND_VERTEX_BUFFER,
        cpu_access_flags: if dynamic { D3D11_CPU_ACCESS_WRITE } else { 0 },
        misc_flags: 0,
        structure_byte_stride: 0,
    }
}

/// The per-vertex stride `BuildBuffers` gives a texture vertex array:
/// `tverts->width * sizeof(float)` where width is 2 or 4
/// (`d3d11-vertexbuffer.cpp.hpp:124, 127`).
pub fn texture_vertex_stride(width: usize) -> usize {
    width * FLOAT_SIZE
}

/// The validation failures `gs_vertex_buffer`'s constructor and
/// `BuildBuffers` throw as C strings
/// (`d3d11-vertexbuffer.cpp.hpp:116-121, 137-142`), each with the message
/// `device_vertexbuffer_create` logs for it
/// (`d3d11-subsystem.cpp.hpp:1882-1883`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationError {
    /// `!data->num` (line 137).
    ZeroVertices,
    /// `!data->points` (line 140).
    NoPoints,
    /// `tverts->width != 2 && tverts->width != 4` (line 116).
    InvalidTextureVertexSize,
    /// `!tverts->array` (line 119).
    NoTextureVertices,
}

impl ValidationError {
    /// The C string the constructor threw for this failure, verbatim.
    pub fn message(self) -> &'static CStr {
        match self {
            Self::ZeroVertices => c"Cannot initialize vertex buffer with 0 vertices",
            Self::NoPoints => c"No points specified for vertex buffer",
            Self::InvalidTextureVertexSize => c"Invalid texture vertex size specified",
            Self::NoTextureVertices => c"No texture vertices specified",
        }
    }
}

/// The constructor's validation in C's order: `data->num == 0` first, then a
/// NULL `points` (`d3d11-vertexbuffer.cpp.hpp:137-142`). C reaches `points`
/// only after `num`, so a `gs_vb_data` with both wrong reports the vertex
/// count.
pub fn validate_header(data: &gs_vb_data) -> Result<(), ValidationError> {
    if data.num == 0 {
        return Err(ValidationError::ZeroVertices);
    }
    if data.points.is_null() {
        return Err(ValidationError::NoPoints);
    }
    Ok(())
}

/// One texture vertex entry's validation in C's order: the width (2 or 4)
/// first, then a non-NULL array (`d3d11-vertexbuffer.cpp.hpp:116-121`).
pub fn validate_texture_vertex(width: usize, array: *const c_void) -> Result<(), ValidationError> {
    if width != 2 && width != 4 {
        return Err(ValidationError::InvalidTextureVertexSize);
    }
    if array.is_null() {
        return Err(ValidationError::NoTextureVertices);
    }
    Ok(())
}

/// `gs_vbdata_destroy` (`libobs/graphics/graphics.h:221-236`) over a
/// caller-supplied `free`, factored so the order is testable without a
/// device: a NULL `data` returns; otherwise frees `points`, `normals`,
/// `tangents`, `colors`, each `tvarray[i].array` for `i < num_tex`, then
/// `tvarray`, then `data` itself.
///
/// The calls are unconditional, as in C - libobs's `bfree(NULL)` is a no-op,
/// and a recording callback sees each NULL slot too.
///
/// # Safety
/// `data` is NULL or a `gs_vb_data` whose arrays (and `tvarray` when
/// non-NULL) are live allocations the caller hands to `free`; every array
/// is handed over once.
pub unsafe fn free_vb_data_with(data: *mut gs_vb_data, mut free: impl FnMut(*mut c_void)) {
    if data.is_null() {
        return;
    }
    // SAFETY: per the contract above.
    let d = unsafe { &*data };
    free(d.points);
    free(d.normals);
    free(d.tangents);
    free(d.colors);
    if !d.tvarray.is_null() {
        for i in 0..d.num_tex {
            // SAFETY: `tvarray` has `num_tex` entries.
            let entry = unsafe { &*d.tvarray.add(i) };
            free(entry.array);
        }
    }
    free(d.tvarray.cast());
    free(data.cast());
}

/// C's `BlendState` (`d3d11-subsystem.hpp:848-876`) with its constructor
/// defaults: blending on, source alpha / inverse source alpha for color,
/// one / inverse source alpha for alpha, `GS_BLEND_OP_ADD`, and all four
/// RGBA writes enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendState {
    pub blend_enabled: bool,
    pub src_factor_c: gs_blend_type,
    pub dest_factor_c: gs_blend_type,
    pub src_factor_a: gs_blend_type,
    pub dest_factor_a: gs_blend_type,
    pub op: gs_blend_op_type,
    pub red_enabled: bool,
    pub green_enabled: bool,
    pub blue_enabled: bool,
    pub alpha_enabled: bool,
}

impl Default for BlendState {
    fn default() -> Self {
        Self {
            blend_enabled: true,
            src_factor_c: GS_BLEND_SRCALPHA,
            dest_factor_c: GS_BLEND_INVSRCALPHA,
            src_factor_a: GS_BLEND_ONE,
            dest_factor_a: GS_BLEND_INVSRCALPHA,
            op: GS_BLEND_OP_ADD,
            red_enabled: true,
            green_enabled: true,
            blue_enabled: true,
            alpha_enabled: true,
        }
    }
}

impl BlendState {
    /// `device_blend_function`'s body (`d3d11-subsystem.cpp.hpp:2633-2645`):
    /// returns `false` without touching anything when all four factors
    /// already match, otherwise stores both pairs and returns `true` (the
    /// caller then sets `blendStateChanged`).
    pub fn set_function(&mut self, src: gs_blend_type, dest: gs_blend_type) -> bool {
        self.set_function_separate(src, dest, src, dest)
    }

    /// `device_blend_function_separate`'s body
    /// (`d3d11-subsystem.cpp.hpp:2647-2660`): returns `false` when all four
    /// factors already match, otherwise stores them and returns `true`.
    pub fn set_function_separate(
        &mut self,
        src_c: gs_blend_type,
        dest_c: gs_blend_type,
        src_a: gs_blend_type,
        dest_a: gs_blend_type,
    ) -> bool {
        if self.src_factor_c == src_c
            && self.dest_factor_c == dest_c
            && self.src_factor_a == src_a
            && self.dest_factor_a == dest_a
        {
            return false;
        }
        self.src_factor_c = src_c;
        self.dest_factor_c = dest_c;
        self.src_factor_a = src_a;
        self.dest_factor_a = dest_a;
        true
    }

    /// `device_blend_op`'s body (`d3d11-subsystem.cpp.hpp:2662-2670`):
    /// returns `false` when the op already matches, otherwise stores it and
    /// returns `true`.
    pub fn set_op(&mut self, op: gs_blend_op_type) -> bool {
        if self.op == op {
            return false;
        }
        self.op = op;
        true
    }

    /// `device_enable_blending`'s body (`d3d11-subsystem.cpp.hpp:2579-2587`):
    /// returns `false` when blending is already in that state, otherwise
    /// stores it and returns `true`.
    pub fn set_enabled(&mut self, enable: bool) -> bool {
        if self.blend_enabled == enable {
            return false;
        }
        self.blend_enabled = enable;
        true
    }

    /// `device_enable_color`'s body (`d3d11-subsystem.cpp.hpp:2619-2631`):
    /// returns `false` only when all four channel enables already match,
    /// otherwise stores all four and returns `true`.
    pub fn set_color_enabled(&mut self, red: bool, green: bool, blue: bool, alpha: bool) -> bool {
        if self.red_enabled == red
            && self.green_enabled == green
            && self.blue_enabled == blue
            && self.alpha_enabled == alpha
        {
            return false;
        }
        self.red_enabled = red;
        self.green_enabled = green;
        self.blue_enabled = blue;
        self.alpha_enabled = alpha;
        true
    }
}
