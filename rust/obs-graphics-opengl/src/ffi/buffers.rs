//! Vertex and index buffers: `libobs-opengl/gl-vertexbuffer.c.h` and
//! `gl-indexbuffer.c.h`.

use std::ffi::{c_int, c_uint, c_void};
use std::mem::size_of;
use std::ptr::NonNull;

use super::device::Device;
use super::gl::{self, Buffers, Gl, VertexArray};
use super::host::{self, LOG_ERROR, bfree};

/// `GS_DYNAMIC` of `libobs/graphics/graphics.h`.
const GS_DYNAMIC: u32 = 1 << 1;
/// `GS_UNSIGNED_LONG` of `enum gs_index_type`.
const GS_UNSIGNED_LONG: c_int = 1;

/// `sizeof(struct vec3)`: it is padded to four floats for SIMD.
const VEC3_SIZE: usize = 16;
const COLOR_SIZE: usize = size_of::<u32>();

/// `struct gs_tvertarray` of `libobs/graphics/graphics.h`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct gs_tvertarray {
    /// Floats per vertex.
    pub width: usize,
    pub array: *mut c_void,
}

/// `struct gs_vb_data` of `libobs/graphics/graphics.h`. Every array has `num`
/// elements.
#[repr(C)]
pub struct gs_vb_data {
    pub num: usize,
    pub points: *mut c_void,
    pub normals: *mut c_void,
    pub tangents: *mut c_void,
    pub colors: *mut u32,
    pub num_tex: usize,
    pub tvarray: *mut gs_tvertarray,
}

impl gs_vb_data {
    /// # Safety
    /// `tvarray` has `num_tex` elements, or `num_tex` is 0.
    unsafe fn textures(&self) -> &[gs_tvertarray] {
        todo!()
    }
}

/// Vertex data that came from libobs's allocator, freed with it.
struct VertexData(NonNull<gs_vb_data>);

impl Drop for VertexData {
    /// `gs_vbdata_destroy`.
    fn drop(&mut self) {
        todo!()
    }
}

/// `enum attrib_type` of `libobs-opengl/gl-subsystem.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttribType {
    Position,
    Normal,
    Tangent,
    Color,
    Texcoord,
    Target,
}

/// An input of a vertex shader.
#[derive(Clone, Copy, Debug)]
pub struct Attrib {
    pub ty: AttribType,
    /// The number in `TEXCOORD1`.
    pub index: usize,
    /// Where the linked program reads it, or -1 if it does not.
    pub location: c_int,
}

/// `GL_TRACKED_ATTRIBS`: every GL has at least this many attribute locations.
const TRACKED_ATTRIBS: usize = 16;

/// `struct gs_vertex_buffer`. GL objects are deleted in the order of the
/// fields.
pub struct VertexBuffer {
    points: Buffers,
    normals: Buffers,
    tangents: Buffers,
    colors: Buffers,
    textures: Buffers,
    array: VertexArray,
    gl: Gl,
    texture_widths: Vec<usize>,
    /// The buffer that each attribute location of `array` reads, or 0 if it is
    /// not known. The width and type of a buffer never change, so the same
    /// buffer means the same attribute.
    loaded: [c_uint; TRACKED_ATTRIBS],
    /// Kept only by a dynamic buffer.
    data: Option<VertexData>,
}

impl VertexBuffer {
    /// Takes over `data`, also on failure. `None` if GL reports an error.
    ///
    /// # Safety
    /// `data` and its arrays are owned memory from libobs's allocator, with
    /// the lengths that `num` and `num_tex` say.
    unsafe fn new(gl: Gl, data: NonNull<gs_vb_data>, dynamic: bool) -> Option<Self> {
        todo!()
    }

    /// Makes a GL buffer for every array. False if GL reports an error.
    ///
    /// # Safety
    /// The arrays have the lengths that `num` and `num_tex` say.
    unsafe fn upload(&mut self, data: &gs_vb_data, dynamic: bool) -> bool {
        todo!()
    }

    /// Copies `data`, or the data of the buffer itself if that is `None`, to
    /// GL. Leaves out what the buffer does not have.
    ///
    /// # Safety
    /// The arrays have the lengths that `num` and `num_tex` say.
    unsafe fn flush(&self, data: Option<&gs_vb_data>) {
        todo!()
    }

    /// `get_vb_buffer`: the GL buffer, component count and component type for
    /// a shader input.
    fn source(&self, attrib: Attrib) -> Option<(c_uint, c_int, c_uint)> {
        todo!()
    }

    /// `load_vb_buffer`.
    fn load_attrib(&mut self, attrib: Attrib) -> bool {
        todo!()
    }

    /// `load_vb_buffers`: binds the vertex array and points it at the buffers
    /// that a program reads.
    pub fn load(&mut self, attribs: &[Attrib], indices: Option<&IndexBuffer>) -> bool {
        todo!()
    }
}

/// Indices that came from libobs's allocator, freed with it.
struct IndexData(*mut c_void);

impl Drop for IndexData {
    fn drop(&mut self) {
        todo!()
    }
}

/// `struct gs_index_buffer`.
pub struct IndexBuffer {
    buffer: Buffers,
    gl: Gl,
    ty: c_int,
    num: usize,
    size: usize,
    /// Kept only by a dynamic buffer.
    data: Option<IndexData>,
}

impl IndexBuffer {
    /// Takes over `indices`, also on failure. `None` if GL reports an error.
    ///
    /// # Safety
    /// `indices` is null or owned memory from libobs's allocator with `num`
    /// indices.
    unsafe fn new(
        gl: Gl,
        ty: c_int,
        indices: *mut c_void,
        num: usize,
        dynamic: bool,
    ) -> Option<Self> {
        todo!()
    }

    fn name(&self) -> c_uint {
        todo!()
    }

    /// Copies `data`, or the data of the buffer itself if that is `None`, to
    /// GL.
    ///
    /// # Safety
    /// `data` is valid for reads of the size of the buffer.
    unsafe fn flush(&self, data: Option<*const c_void>) {
        todo!()
    }
}

fn into_handle<T>(object: Option<T>) -> *mut T {
    todo!()
}

/// The exports that work on these, with the C's contracts: a handle is null or
/// live, no two threads use it at once, and the device's context is current.
///
/// # Safety
/// See above, and [`VertexBuffer::new`] for `data`.
pub unsafe fn vertexbuffer_create(
    device: *mut Device,
    data: *mut gs_vb_data,
    flags: u32,
) -> *mut VertexBuffer {
    todo!()
}

/// # Safety
/// See [`vertexbuffer_create`]. The handle is no longer live after this.
pub unsafe fn vertexbuffer_destroy(buffer: *mut VertexBuffer) {
    todo!()
}

/// `data` is null for the buffer's own data.
///
/// # Safety
/// See [`vertexbuffer_create`]. The arrays have the lengths that `num` and
/// `num_tex` say.
pub unsafe fn vertexbuffer_flush(buffer: *const VertexBuffer, data: *const gs_vb_data) {
    todo!()
}

/// Null for a buffer that is not dynamic.
///
/// # Safety
/// See [`vertexbuffer_create`].
pub unsafe fn vertexbuffer_data(buffer: *const VertexBuffer) -> *mut gs_vb_data {
    todo!()
}

/// # Safety
/// See [`vertexbuffer_create`]. The buffer stays live while it is loaded.
pub unsafe fn load_vertexbuffer(device: *mut Device, buffer: *mut VertexBuffer) {
    todo!()
}

/// # Safety
/// See [`vertexbuffer_create`], and [`IndexBuffer::new`] for `indices`.
pub unsafe fn indexbuffer_create(
    device: *mut Device,
    ty: c_int,
    indices: *mut c_void,
    num: usize,
    flags: u32,
) -> *mut IndexBuffer {
    todo!()
}

/// # Safety
/// See [`vertexbuffer_create`]. The handle is no longer live after this.
pub unsafe fn indexbuffer_destroy(buffer: *mut IndexBuffer) {
    todo!()
}

/// `data` is `None` for the buffer's own data.
///
/// # Safety
/// See [`vertexbuffer_create`]. `data` is valid for reads of the size of the
/// buffer.
pub unsafe fn indexbuffer_flush(buffer: *const IndexBuffer, data: Option<*const c_void>) {
    todo!()
}

/// Null for a buffer that is not dynamic.
///
/// # Safety
/// See [`vertexbuffer_create`].
pub unsafe fn indexbuffer_data(buffer: *const IndexBuffer) -> *mut c_void {
    todo!()
}

/// # Safety
/// See [`vertexbuffer_create`].
pub unsafe fn indexbuffer_len(buffer: *const IndexBuffer) -> usize {
    todo!()
}

/// The `enum gs_index_type` it was made with.
///
/// # Safety
/// See [`vertexbuffer_create`].
pub unsafe fn indexbuffer_type(buffer: *const IndexBuffer) -> c_int {
    todo!()
}

/// # Safety
/// See [`vertexbuffer_create`]. The buffer stays live while it is loaded.
pub unsafe fn load_indexbuffer(device: *mut Device, buffer: *mut IndexBuffer) {
    todo!()
}
