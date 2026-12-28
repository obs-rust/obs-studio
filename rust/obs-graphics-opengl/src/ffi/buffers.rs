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
        if self.num_tex == 0 || self.tvarray.is_null() {
            return &[];
        }
        // SAFETY: as the caller promises.
        unsafe { std::slice::from_raw_parts(self.tvarray, self.num_tex) }
    }
}

/// Vertex data that came from libobs's allocator, freed with it.
struct VertexData(NonNull<gs_vb_data>);

impl Drop for VertexData {
    /// `gs_vbdata_destroy`.
    fn drop(&mut self) {
        // SAFETY: `VertexBuffer::new` took over the block and its arrays.
        unsafe {
            let data = self.0.as_ref();
            bfree(data.points);
            bfree(data.normals);
            bfree(data.tangents);
            bfree(data.colors.cast());
            for texture in data.textures() {
                bfree(texture.array);
            }
            bfree(data.tvarray.cast());
            bfree(self.0.as_ptr().cast());
        }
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
        let mut buffer = Self {
            points: Buffers::new(gl),
            normals: Buffers::new(gl),
            tangents: Buffers::new(gl),
            colors: Buffers::new(gl),
            textures: Buffers::new(gl),
            array: VertexArray::new(gl),
            gl,
            texture_widths: Vec::new(),
            loaded: [0; TRACKED_ATTRIBS],
            data: Some(VertexData(data)),
        };
        // SAFETY: as the caller promises.
        let mut created = unsafe { buffer.upload(data.as_ref(), dynamic) };
        if created {
            if !dynamic {
                buffer.data = None;
            }
            created = buffer.array.generate();
        }
        if !created {
            host::log(LOG_ERROR, "device_vertexbuffer_create (GL) failed");
            return None;
        }
        Some(buffer)
    }

    /// Makes a GL buffer for every array. False if GL reports an error.
    ///
    /// # Safety
    /// The arrays have the lengths that `num` and `num_tex` say.
    unsafe fn upload(&mut self, data: &gs_vb_data, dynamic: bool) -> bool {
        let usage = if dynamic {
            gl::GL_STREAM_DRAW
        } else {
            gl::GL_STATIC_DRAW
        };
        let create = |buffers: &mut Buffers, array: *const c_void, width: usize| {
            // SAFETY: as the caller promises.
            unsafe { buffers.create(gl::GL_ARRAY_BUFFER, array, data.num * width, usage) }
        };
        // The positions are not optional: a null array makes a buffer with
        // undefined content.
        if !create(&mut self.points, data.points, VEC3_SIZE) {
            return false;
        }
        for (buffers, array, width) in [
            (&mut self.normals, data.normals.cast_const(), VEC3_SIZE),
            (&mut self.tangents, data.tangents.cast_const(), VEC3_SIZE),
            (
                &mut self.colors,
                data.colors.cast_const().cast(),
                COLOR_SIZE,
            ),
        ] {
            if !array.is_null() && !create(buffers, array, width) {
                return false;
            }
        }
        // SAFETY: as the caller promises.
        for texture in unsafe { data.textures() } {
            let width = size_of::<f32>() * texture.width;
            if !create(&mut self.textures, texture.array, width) {
                return false;
            }
            self.texture_widths.push(texture.width);
        }
        true
    }

    /// Copies `data`, or the data of the buffer itself if that is `None`, to
    /// GL. Leaves out what the buffer does not have.
    ///
    /// # Safety
    /// The arrays have the lengths that `num` and `num_tex` say.
    unsafe fn flush(&self, data: Option<&gs_vb_data>) {
        let gl = self.gl;
        let Some(own) = &self.data else {
            host::log(LOG_ERROR, "vertex buffer is not dynamic");
            host::log(LOG_ERROR, "gs_vertexbuffer_flush (GL) failed");
            return;
        };
        // SAFETY: owned, and nothing else borrows it during the call.
        let own = unsafe { own.0.as_ref() };
        let data = data.unwrap_or(own);
        let update = |buffers: &Buffers, index: usize, array: *const c_void, size: usize| {
            match buffers.get(index) {
                Some(name) if !array.is_null() => {
                    // SAFETY: as the caller promises.
                    unsafe { gl::update_buffer(gl, gl::GL_ARRAY_BUFFER, name, array, size) }
                }
                _ => true,
            }
        };
        let vectors = data.num * VEC3_SIZE;
        let colors = data.num * COLOR_SIZE;
        // SAFETY: as the caller promises.
        let textures = unsafe { data.textures() };
        let success = update(&self.points, 0, data.points, vectors)
            && update(&self.normals, 0, data.normals, vectors)
            && update(&self.tangents, 0, data.tangents, vectors)
            && update(&self.colors, 0, data.colors.cast(), colors)
            && textures
                .iter()
                .take(own.num_tex)
                .enumerate()
                .all(|(index, texture)| {
                    let size = data.num * texture.width * size_of::<f32>();
                    update(&self.textures, index, texture.array, size)
                });
        if !success {
            host::log(LOG_ERROR, "gs_vertexbuffer_flush (GL) failed");
        }
    }

    /// `get_vb_buffer`: the GL buffer, component count and component type for
    /// a shader input.
    fn source(&self, attrib: Attrib) -> Option<(c_uint, c_int, c_uint)> {
        let (buffers, index, width, ty) = match attrib.ty {
            AttribType::Position => (&self.points, 0, 4, gl::GL_FLOAT),
            AttribType::Normal => (&self.normals, 0, 4, gl::GL_FLOAT),
            AttribType::Tangent => (&self.tangents, 0, 4, gl::GL_FLOAT),
            AttribType::Color => (&self.colors, 0, 4, gl::GL_UNSIGNED_BYTE),
            AttribType::Texcoord => {
                let width = *self.texture_widths.get(attrib.index)?;
                (&self.textures, attrib.index, width as c_int, gl::GL_FLOAT)
            }
            AttribType::Target => return None,
        };
        Some((buffers.get(index)?, width, ty))
    }

    /// `load_vb_buffer`.
    fn load_attrib(&mut self, attrib: Attrib) -> bool {
        let gl = self.gl;
        let Some((name, width, ty)) = self.source(attrib) else {
            host::log(
                LOG_ERROR,
                "Vertex buffer does not have the required inputs for vertex shader",
            );
            return false;
        };
        let mut untracked = 0;
        let loaded = usize::try_from(attrib.location)
            .ok()
            .and_then(|location| self.loaded.get_mut(location))
            .unwrap_or(&mut untracked);
        // The vertex array keeps its attributes between draws.
        if *loaded == name {
            return true;
        }
        *loaded = 0;
        if !gl.bind_buffer(gl::GL_ARRAY_BUFFER, name) {
            return false;
        }
        // -1 stays an invalid location, as in C.
        let location = attrib.location as c_uint;
        let mut success = gl.vertex_attrib_pointer(location, width, ty);
        success &= gl.enable_vertex_attrib_array(location);
        success &= gl.bind_buffer(gl::GL_ARRAY_BUFFER, 0);
        if success {
            *loaded = name;
        }
        success
    }

    /// `load_vb_buffers`: binds the vertex array and points it at the buffers
    /// that a program reads.
    pub fn load(&mut self, attribs: &[Attrib], indices: Option<&IndexBuffer>) -> bool {
        self.array.bind()
            && attribs.iter().all(|&attrib| self.load_attrib(attrib))
            && indices.is_none_or(|indices| {
                self.gl
                    .bind_buffer(gl::GL_ELEMENT_ARRAY_BUFFER, indices.name())
            })
    }
}

/// Indices that came from libobs's allocator, freed with it.
struct IndexData(*mut c_void);

impl Drop for IndexData {
    fn drop(&mut self) {
        // SAFETY: `IndexBuffer::new` took over the block.
        unsafe { bfree(self.0) };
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
        let width = if ty == GS_UNSIGNED_LONG { 4 } else { 2 };
        let mut buffer = Self {
            buffer: Buffers::new(gl),
            gl,
            ty,
            num,
            size: width * num,
            data: Some(IndexData(indices)),
        };
        let usage = if dynamic {
            gl::GL_DYNAMIC_DRAW
        } else {
            gl::GL_STATIC_DRAW
        };
        // SAFETY: as the caller promises.
        let created = unsafe {
            buffer
                .buffer
                .create(gl::GL_ELEMENT_ARRAY_BUFFER, indices, buffer.size, usage)
        };
        if !dynamic {
            buffer.data = None;
        }
        if !created {
            host::log(LOG_ERROR, "device_indexbuffer_create (GL) failed");
            return None;
        }
        Some(buffer)
    }

    fn name(&self) -> c_uint {
        self.buffer.get(0).unwrap_or(0)
    }

    /// Copies `data`, or the data of the buffer itself if that is `None`, to
    /// GL.
    ///
    /// # Safety
    /// `data` is valid for reads of the size of the buffer.
    unsafe fn flush(&self, data: Option<*const c_void>) {
        let updated = if let Some(own) = &self.data {
            let data = data.unwrap_or(own.0);
            // SAFETY: as the caller promises.
            unsafe {
                gl::update_buffer(
                    self.gl,
                    gl::GL_ELEMENT_ARRAY_BUFFER,
                    self.name(),
                    data,
                    self.size,
                )
            }
        } else {
            host::log(LOG_ERROR, "Index buffer is not dynamic");
            false
        };
        if !updated {
            host::log(LOG_ERROR, "gs_indexbuffer_flush (GL) failed");
        }
    }
}

fn into_handle<T>(object: Option<T>) -> *mut T {
    object.map_or(std::ptr::null_mut(), |object| {
        Box::into_raw(Box::new(object))
    })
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
    // SAFETY: as the caller promises.
    let buffer = unsafe {
        let (Some(device), Some(data)) = (device.as_ref(), NonNull::new(data)) else {
            return std::ptr::null_mut();
        };
        VertexBuffer::new(device.gl, data, flags & GS_DYNAMIC != 0)
    };
    into_handle(buffer)
}

/// # Safety
/// See [`vertexbuffer_create`]. The handle is no longer live after this.
pub unsafe fn vertexbuffer_destroy(buffer: *mut VertexBuffer) {
    if !buffer.is_null() {
        // SAFETY: made by `vertexbuffer_create`.
        drop(unsafe { Box::from_raw(buffer) });
    }
}

/// `data` is null for the buffer's own data.
///
/// # Safety
/// See [`vertexbuffer_create`]. The arrays have the lengths that `num` and
/// `num_tex` say.
pub unsafe fn vertexbuffer_flush(buffer: *const VertexBuffer, data: *const gs_vb_data) {
    // SAFETY: as the caller promises.
    unsafe {
        if let Some(buffer) = buffer.as_ref() {
            buffer.flush(data.as_ref());
        }
    }
}

/// Null for a buffer that is not dynamic.
///
/// # Safety
/// See [`vertexbuffer_create`].
pub unsafe fn vertexbuffer_data(buffer: *const VertexBuffer) -> *mut gs_vb_data {
    // SAFETY: as the caller promises.
    unsafe { buffer.as_ref() }
        .and_then(|buffer| buffer.data.as_ref())
        .map_or(std::ptr::null_mut(), |data| data.0.as_ptr())
}

/// # Safety
/// See [`vertexbuffer_create`]. The buffer stays live while it is loaded.
pub unsafe fn load_vertexbuffer(device: *mut Device, buffer: *mut VertexBuffer) {
    // SAFETY: as the caller promises.
    if let Some(device) = unsafe { device.as_mut() } {
        device.vertex_buffer = buffer;
    }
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
    // SAFETY: as the caller promises.
    let buffer = unsafe {
        let Some(device) = device.as_ref() else {
            return std::ptr::null_mut();
        };
        IndexBuffer::new(device.gl, ty, indices, num, flags & GS_DYNAMIC != 0)
    };
    into_handle(buffer)
}

/// # Safety
/// See [`vertexbuffer_create`]. The handle is no longer live after this.
pub unsafe fn indexbuffer_destroy(buffer: *mut IndexBuffer) {
    if !buffer.is_null() {
        // SAFETY: made by `indexbuffer_create`.
        drop(unsafe { Box::from_raw(buffer) });
    }
}

/// `data` is `None` for the buffer's own data.
///
/// # Safety
/// See [`vertexbuffer_create`]. `data` is valid for reads of the size of the
/// buffer.
pub unsafe fn indexbuffer_flush(buffer: *const IndexBuffer, data: Option<*const c_void>) {
    // SAFETY: as the caller promises.
    unsafe {
        if let Some(buffer) = buffer.as_ref() {
            buffer.flush(data);
        }
    }
}

/// Null for a buffer that is not dynamic.
///
/// # Safety
/// See [`vertexbuffer_create`].
pub unsafe fn indexbuffer_data(buffer: *const IndexBuffer) -> *mut c_void {
    // SAFETY: as the caller promises.
    unsafe { buffer.as_ref() }
        .and_then(|buffer| buffer.data.as_ref())
        .map_or(std::ptr::null_mut(), |data| data.0)
}

/// # Safety
/// See [`vertexbuffer_create`].
pub unsafe fn indexbuffer_len(buffer: *const IndexBuffer) -> usize {
    // SAFETY: as the caller promises.
    unsafe { buffer.as_ref() }.map_or(0, |buffer| buffer.num)
}

/// The `enum gs_index_type` it was made with.
///
/// # Safety
/// See [`vertexbuffer_create`].
pub unsafe fn indexbuffer_type(buffer: *const IndexBuffer) -> c_int {
    // SAFETY: as the caller promises.
    unsafe { buffer.as_ref() }.map_or(0, |buffer| buffer.ty)
}

/// # Safety
/// See [`vertexbuffer_create`]. The buffer stays live while it is loaded.
pub unsafe fn load_indexbuffer(device: *mut Device, buffer: *mut IndexBuffer) {
    // SAFETY: as the caller promises.
    if let Some(device) = unsafe { device.as_mut() } {
        device.index_buffer = buffer;
    }
}
