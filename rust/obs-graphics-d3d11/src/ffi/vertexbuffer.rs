//! Vertex buffers behind `device_vertexbuffer_create`,
//! `device_load_vertexbuffer`, `gs_vertexbuffer_destroy`,
//! `gs_vertexbuffer_flush`, `gs_vertexbuffer_flush_direct` and
//! `gs_vertexbuffer_get_data`: the C backend's `gs_vertex_buffer`
//! (`libobs-d3d11/d3d11-subsystem.hpp:378-410`,
//! `libobs-d3d11/d3d11-vertexbuffer.cpp.hpp:18-145`) and the exports that
//! drive it (`libobs-d3d11/d3d11-subsystem.cpp.hpp:1871-1887, 1964-1971,
//! 3095-3148`), called through the `ID3D11Device` / `ID3D11DeviceContext`
//! COM vtables. The vtable slots, struct layouts and enum values are
//! verified against d3d11.h 10.0.26100.0.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::LazyLock;

use super::d3d11::{self, LOG_ERROR};
use super::dxgi;
use super::exports::{GS_DYNAMIC, gs_device_t, gs_vb_data, gs_vertbuffer_t};
use super::shaders_pure::{self, BufferListLog, BufferListSource};

use super::swapchain_pure::HRError;
pub use crate::boot_path_pure::{
    BufferDesc, ValidationError, buffer_desc, free_vb_data_with, texture_vertex_stride,
};
use crate::boot_path_pure::{
    COLOR_SIZE, FLOAT_SIZE, VEC3_SIZE, validate_header, validate_texture_vertex,
};

// Vtable slots: IUnknown 0-2, then ID3D11Device::CreateBuffer is slot 3
// (d3d11.h `ID3D11DeviceVtbl`); ID3D11DeviceContext::Map is slot 14 and
// `Unmap` slot 15.
pub(crate) const SLOT_CREATE_BUFFER: usize = 3;
pub(crate) const SLOT_MAP: usize = 14;
pub(crate) const SLOT_UNMAP: usize = 15;

/// `D3D11_MAP_WRITE_DISCARD` (d3d11.h).
pub(crate) const D3D11_MAP_WRITE_DISCARD: u32 = 4;

/// `D3D11_SUBRESOURCE_DATA` (d3d11.h); C zeroes it and sets only `pSysMem`.
#[repr(C)]
pub(crate) struct SubresourceData {
    pub(crate) sys_mem: *const c_void,
    pub(crate) sys_mem_pitch: u32,
    pub(crate) sys_mem_slice_pitch: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<SubresourceData>() == 16);
#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<SubresourceData>() == 12);

/// `D3D11_MAPPED_SUBRESOURCE` (d3d11.h): what `ID3D11DeviceContext::Map`
/// fills in.
#[repr(C)]
struct MappedSubresource {
    data: *mut c_void,
    row_pitch: u32,
    depth_pitch: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<MappedSubresource>() == 16);
#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<MappedSubresource>() == 12);

/// libobs's `bfree`, resolved from the loaded core.
pub(crate) type Bfree = unsafe extern "C" fn(*mut c_void);

static BFREE: LazyLock<Option<Bfree>> = LazyLock::new(resolve_bfree);

/// The resolved libobs `bfree`, or `None` when the host does not export it.
/// Other modules free libobs-allocated memory through this so there is one
/// resolver and one warning.
pub(crate) fn bfree_fn() -> Option<Bfree> {
    *BFREE
}

/// `bfree`: `obs.dll`'s export in production; in the standalone test process
/// the test binary's own export (`/EXPORT:bfree` on `obs-tests-graphics`).
/// A missing symbol is reported once and the data is left allocated rather
/// than crashing inside an `extern "C"` export.
fn resolve_bfree() -> Option<Bfree> {
    let Some(proc) = dxgi::core_symbol(c"bfree") else {
        if let Some(blog) = dxgi::blog() {
            // SAFETY: a static format and C's message text.
            unsafe {
                blog(
                    LOG_ERROR,
                    c"device_vertexbuffer_create (D3D11): %s".as_ptr(),
                    c"bfree is not available; leaking the vertex buffer data".as_ptr(),
                );
            }
        }
        return None;
    };
    // SAFETY: `bfree` is `void bfree(void *)` (`libobs/util/bmem.h`), and a
    // function pointer and this raw pointer have the same representation.
    Some(unsafe { std::mem::transmute::<*const c_void, Bfree>(proc) })
}

/// Frees a `gs_vb_data` with libobs's `bfree` in `gs_vbdata_destroy`'s order.
///
/// # Safety
/// `data` is NULL or a `gs_vb_data` allocated with libobs's `bmalloc` that
/// this call takes ownership of.
unsafe fn free_vb_data(data: *mut gs_vb_data) {
    let bfree = *BFREE;
    // SAFETY: per the contract above. When `bfree` could not be resolved the
    // block is leaked; `resolve_bfree` logged that once.
    unsafe {
        free_vb_data_with(data, |ptr| {
            if let Some(bfree) = bfree {
                bfree(ptr);
            }
        })
    };
}

/// The `HRError` / `const char *` outcomes C's `device_vertexbuffer_create`
/// catches (`d3d11-subsystem.cpp.hpp:1876-1884`).
pub(crate) enum Failure {
    /// A C-string throw: `blog(LOG_ERROR, "device_vertexbuffer_create (D3D11): %s", msg)`.
    Message(&'static std::ffi::CStr),
    /// An `HRError`: `blog(LOG_ERROR, "device_vertexbuffer_create (D3D11): %s (%08lX)", msg, hr)`.
    Hr(&'static std::ffi::CStr, i32),
}

impl Failure {
    /// Logs the failure with the format C's catch clause uses.
    fn log(self) {
        let Some(blog) = dxgi::blog() else {
            return;
        };
        // SAFETY: static formats and C strings plus, for `Hr`, the HRESULT.
        unsafe {
            match self {
                Self::Message(message) => blog(
                    LOG_ERROR,
                    c"device_vertexbuffer_create (D3D11): %s".as_ptr(),
                    message.as_ptr(),
                ),
                Self::Hr(message, hr) => blog(
                    LOG_ERROR,
                    c"device_vertexbuffer_create (D3D11): %s (%08lX)".as_ptr(),
                    message.as_ptr(),
                    hr as u32,
                ),
            }
        }
    }
}

/// `E_INVALIDARG`, reported if the retained data fails validation again
/// during `Rebuild` (it cannot change after creation).
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
/// C's `HRError("Failed to create buffer", hr)`.
const FAILED_CREATE_BUFFER: &std::ffi::CStr = c"Failed to create buffer";
/// C's `HRError("Failed to map buffer", hr)`.
const FAILED_MAP_BUFFER: &std::ffi::CStr = c"Failed to map buffer";

/// A `gs_vertbuffer_t` handle: C's `gs_vertex_buffer`
/// (`d3d11-subsystem.hpp:378-410`) - the D3D11 buffers, the owned
/// `gs_vb_data`, and the per-UV byte sizes.
struct VertexBuffer {
    device: *mut gs_device_t,
    vertex_buffer: *mut c_void,
    normal_buffer: *mut c_void,
    color_buffer: *mut c_void,
    tangent_buffer: *mut c_void,
    uv_buffers: Vec<*mut c_void>,
    dynamic: bool,
    data: *mut gs_vb_data,
    num_verts: usize,
    // C's `uvSizes`, pushed by `BuildBuffers` as buffers are created (a
    // write counts as a use); `MakeBufferList` reads the strides in the
    // draw slice.
    uv_sizes: Vec<usize>,
}

impl VertexBuffer {
    /// C's `gs_vertex_buffer::Release` (`d3d11-subsystem.hpp:398-405`):
    /// release the vertex, normal, color and tangent buffers, then clear
    /// the UV buffers. The slots are NULLed so `release` is idempotent.
    fn release(&mut self) {
        for slot in [
            &mut self.vertex_buffer,
            &mut self.normal_buffer,
            &mut self.color_buffer,
            &mut self.tangent_buffer,
        ] {
            if !(*slot).is_null() {
                // SAFETY: the field owns one COM reference.
                unsafe { dxgi::release(*slot) };
                *slot = std::ptr::null_mut();
            }
        }
        for buffer in self.uv_buffers.drain(..) {
            if !buffer.is_null() {
                // SAFETY: the UV vector owns one COM reference.
                unsafe { dxgi::release(buffer) };
            }
        }
    }

    /// C's `gs_vertex_buffer::Rebuild` (`d3d11-rebuild.cpp.hpp:19-24`):
    /// clear the UV buffers and sizes, then rebuild every buffer from the
    /// retained data. `d3d_device` is the rebuilt device, which
    /// `device_device` already reads after the device swap.
    ///
    /// # Safety
    /// `d3d_device` is the live `ID3D11Device` from the rebuilt device.
    pub(crate) unsafe fn rebuild(&mut self, _d3d_device: *mut c_void) -> Result<(), HRError> {
        self.uv_buffers.clear();
        self.uv_sizes.clear();
        self.build_buffers().map_err(Failure::into_hr_error)
    }
    /// `InitBuffer` (`d3d11-vertexbuffer.cpp.hpp:76-95`): creates one
    /// `ID3D11Buffer` with the dynamic/static description and the initial
    /// data array.
    fn init_buffer(
        &mut self,
        element_size: usize,
        array: *const c_void,
    ) -> Result<*mut c_void, Failure> {
        let desc = buffer_desc(element_size, self.num_verts, self.dynamic);
        let srd = SubresourceData {
            sys_mem: array,
            sys_mem_pitch: 0,
            sys_mem_slice_pitch: 0,
        };
        let mut buffer: *mut c_void = std::ptr::null_mut();
        let d3d_device = self.device_device();
        if d3d_device.is_null() {
            // A failed rebuild leaves the device torn down; report the
            // creation failure instead of calling a COM method on NULL.
            return Err(Failure::Hr(FAILED_CREATE_BUFFER, 0));
        }
        // SAFETY: `d3d_device` is a live ID3D11Device and has slot 3
        // (CreateBuffer).
        let create_buffer: unsafe extern "system" fn(
            *mut c_void,
            *const BufferDesc,
            *const SubresourceData,
            *mut *mut c_void,
        ) -> i32 =
            unsafe { std::mem::transmute(dxgi::vtable_slot(d3d_device, SLOT_CREATE_BUFFER)) };
        // SAFETY: as above; `desc`, `srd` and the out-param are valid for
        // the call.
        let hr = unsafe { create_buffer(d3d_device, &desc, &srd, &mut buffer) };
        if hr < 0 || buffer.is_null() {
            return Err(Failure::Hr(FAILED_CREATE_BUFFER, hr));
        }
        Ok(buffer)
    }

    /// The `ID3D11Device` of this buffer's device.
    fn device_device(&self) -> *mut c_void {
        // SAFETY: `self.device` is a live handle for as long as this buffer
        // is (C's `gs_obj` holds the same back-pointer).
        unsafe { d3d11::state(self.device).device }
    }

    /// `BuildBuffers` (`d3d11-vertexbuffer.cpp.hpp:97-129`): points, then
    /// normals, tangents and colors when present, then each texture vertex
    /// array, each in C's order. Buffers created before a failure stay in
    /// `self`; `Drop` releases them.
    fn build_buffers(&mut self) -> Result<(), Failure> {
        // SAFETY: `self.data` is owned by this buffer, non-NULL, and its
        // header was validated before this call.
        let d = unsafe { &*self.data };
        self.vertex_buffer = self.init_buffer(VEC3_SIZE, d.points)?;
        if !d.normals.is_null() {
            self.normal_buffer = self.init_buffer(VEC3_SIZE, d.normals)?;
        }
        if !d.tangents.is_null() {
            self.tangent_buffer = self.init_buffer(VEC3_SIZE, d.tangents)?;
        }
        if !d.colors.is_null() {
            self.color_buffer = self.init_buffer(COLOR_SIZE, d.colors)?;
        }
        for i in 0..d.num_tex {
            if d.tvarray.is_null() {
                // C dereferences `tvarray + i` unchecked; the safe arm treats
                // a missing entry as C's missing-array throw.
                return Err(Failure::Message(
                    ValidationError::NoTextureVertices.message(),
                ));
            }
            // SAFETY: `tvarray` has `num_tex` entries and `i < num_tex`.
            let tverts = unsafe { &*d.tvarray.add(i) };
            validate_texture_vertex(tverts.width, tverts.array)
                .map_err(|error| Failure::Message(error.message()))?;
            let stride = texture_vertex_stride(tverts.width);
            let buffer = self.init_buffer(stride, tverts.array)?;
            self.uv_buffers.push(buffer);
            self.uv_sizes.push(stride);
        }
        Ok(())
    }

    /// `FlushBuffer` (`d3d11-vertexbuffer.cpp.hpp:33-44`): maps `buffer`
    /// with `D3D11_MAP_WRITE_DISCARD`, copies `element_size *
    /// vbd.data->num` bytes from `array`, unmaps. A map failure is returned
    /// to the caller instead of unwinding across `extern "C"`.
    fn flush_buffer(
        &self,
        buffer: *mut c_void,
        array: *const c_void,
        element_size: usize,
    ) -> Result<(), Failure> {
        // SAFETY: `self.device` is a live handle; scope the context read.
        let context = unsafe { d3d11::state(self.device).context };
        if context.is_null() {
            // A failed rebuild leaves the device torn down; report the map
            // failure instead of calling a COM method on NULL.
            return Err(Failure::Hr(FAILED_MAP_BUFFER, 0));
        }
        let mut mapped = MappedSubresource {
            data: std::ptr::null_mut(),
            row_pitch: 0,
            depth_pitch: 0,
        };
        // SAFETY: the context is live and has slots 14 (Map) and 15
        // (Unmap); `buffer` is a live ID3D11Buffer and `mapped` is writable.
        let hr = unsafe {
            let map: unsafe extern "system" fn(
                *mut c_void,
                *mut c_void,
                u32,
                u32,
                u32,
                *mut MappedSubresource,
            ) -> i32 = std::mem::transmute(dxgi::vtable_slot(context, SLOT_MAP));
            map(context, buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, &mut mapped)
        };
        if hr < 0 || mapped.data.is_null() {
            return Err(Failure::Hr(FAILED_MAP_BUFFER, hr));
        }
        // SAFETY: `mapped.data` holds the buffer's `element_size *
        // num_verts` bytes, `self.data` is the owned `gs_vb_data` and
        // `array` holds its `num` elements, matching C's `vbd.data->num`.
        unsafe {
            let bytes = element_size * (*self.data).num;
            std::ptr::copy_nonoverlapping(array.cast::<u8>(), mapped.data.cast::<u8>(), bytes);
            let unmap: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) =
                std::mem::transmute(dxgi::vtable_slot(context, SLOT_UNMAP));
            unmap(context, buffer, 0);
        }
        Ok(())
    }

    /// `gs_vertexbuffer_flush_internal`
    /// (`d3d11-subsystem.cpp.hpp:3103-3133`): the dynamic check, then
    /// points, normals, tangents, colors and the `min(num_tex, uv count)`
    /// UV buffers in C's order. A map failure logs C's `HRError` text and
    /// ends the flush.
    fn flush_internal(&self, data: &gs_vb_data) {
        if !self.dynamic {
            if let Some(blog) = dxgi::blog() {
                // SAFETY: a static format string.
                unsafe {
                    blog(
                        LOG_ERROR,
                        c"gs_vertexbuffer_flush: vertex buffer is not dynamic".as_ptr(),
                    );
                }
            }
            return;
        }
        let num_tex = data.num_tex.min(self.uv_buffers.len());
        let ops = [
            (!data.points.is_null()).then_some((self.vertex_buffer, data.points, VEC3_SIZE)),
            (!self.normal_buffer.is_null() && !data.normals.is_null()).then_some((
                self.normal_buffer,
                data.normals,
                VEC3_SIZE,
            )),
            (!self.tangent_buffer.is_null() && !data.tangents.is_null()).then_some((
                self.tangent_buffer,
                data.tangents,
                VEC3_SIZE,
            )),
            (!self.color_buffer.is_null() && !data.colors.is_null()).then_some((
                self.color_buffer,
                data.colors,
                COLOR_SIZE,
            )),
        ];
        for (buffer, array, element_size) in ops.into_iter().flatten() {
            if let Err(failure) = self.flush_buffer(buffer, array.cast(), element_size) {
                failure.log_flush();
                return;
            }
        }
        if data.tvarray.is_null() {
            return;
        }
        for i in 0..num_tex {
            // SAFETY: bounded by `num_tex`, which is at most `data.num_tex`
            // entries and the number of owned UV buffers.
            let tv = unsafe { &*data.tvarray.add(i) };
            if tv.array.is_null() {
                continue;
            }
            if let Err(failure) =
                self.flush_buffer(self.uv_buffers[i], tv.array, tv.width * FLOAT_SIZE)
            {
                failure.log_flush();
                return;
            }
        }
    }
}

impl Failure {
    /// Converts a create-path failure into the `HRError` a rebuild throws.
    fn into_hr_error(self) -> HRError {
        match self {
            Self::Message(message) => HRError::new(message, E_INVALIDARG),
            Self::Hr(message, hr) => HRError::new(message, hr),
        }
    }
}
impl Failure {
    /// Logs a `Map` failure as C's `HRError` would; the flush exports have
    /// no catch block in C (they throw out of `extern "C"`), so the safe arm
    /// logs and ends the flush instead.
    fn log_flush(self) {
        let Self::Hr(message, hr) = self else {
            return;
        };
        if let Some(blog) = dxgi::blog() {
            // SAFETY: a static format, C's message text and the HRESULT.
            unsafe {
                blog(
                    LOG_ERROR,
                    c"gs_vertexbuffer_flush (D3D11): %s (%08lX)".as_ptr(),
                    message.as_ptr(),
                    hr as u32,
                );
            }
        }
    }
}

impl Drop for VertexBuffer {
    /// C's `Release()` (`d3d11-subsystem.hpp:398-405`) then `VBDataPtr`'s
    /// free of the `gs_vb_data`: release the D3D11 buffers in C's order,
    /// then free the data exactly once.
    fn drop(&mut self) {
        self.release();
        // SAFETY: `self.data` is the owned `gs_vb_data`, freed exactly once
        // here.
        unsafe { free_vb_data(self.data) };
    }
}

/// `device_vertexbuffer_create`'s body
/// (`d3d11-subsystem.cpp.hpp:1871-1887`): takes ownership of `data` and
/// returns the buffer handle, or NULL after logging C's message (and
/// releasing everything created so far) on failure.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `data` is NULL
/// or a `gs_vb_data` allocated with libobs's `bmalloc` (with `bmalloc`-ed
/// arrays) whose ownership this call takes whether or not it succeeds.
pub(crate) unsafe fn create_checked(
    device: *mut gs_device_t,
    data: *mut gs_vb_data,
    flags: u32,
) -> Result<*mut gs_vertbuffer_t, Failure> {
    // SAFETY: per the contract above.
    let Some(data_ref) = (unsafe { data.as_ref() }) else {
        return Err(Failure::Message(c"No vertex buffer data specified"));
    };
    if let Err(error) = validate_header(data_ref) {
        // SAFETY: `data` is non-NULL and ownership passed to this call.
        unsafe { free_vb_data(data) };
        return Err(Failure::Message(error.message()));
    }
    if device.is_null() {
        // SAFETY: `data` is non-NULL and ownership passed to this call.
        unsafe { free_vb_data(data) };
        return Err(Failure::Message(c"No device specified"));
    }
    let mut buffer = Box::new(VertexBuffer {
        device,
        vertex_buffer: std::ptr::null_mut(),
        normal_buffer: std::ptr::null_mut(),
        color_buffer: std::ptr::null_mut(),
        tangent_buffer: std::ptr::null_mut(),
        uv_buffers: Vec::new(),
        dynamic: flags & GS_DYNAMIC != 0,
        data,
        num_verts: data_ref.num,
        uv_sizes: Vec::new(),
    });
    // On error `buffer` drops here: releases the buffers created so far, then
    // frees `data` exactly once.
    buffer.build_buffers()?;
    let token: *mut gs_vertbuffer_t = Box::into_raw(buffer).cast();
    // SAFETY: `device` is live and `token` is the newly created box.
    unsafe {
        d3d11::state(device)
            .objects
            .register(super::rebuild_pure::ObjKind::VertexBuffer, token.cast());
    }
    Ok(token)
}

/// `device_vertexbuffer_create`'s body
/// (`d3d11-subsystem.cpp.hpp:1871-1887`): takes ownership of `data` and
/// returns the buffer handle, or NULL after logging C's message (and
/// releasing everything created so far) on failure.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `data` is NULL
/// or a `gs_vb_data` allocated with libobs's `bmalloc` (with `bmalloc`-ed
/// arrays) whose ownership this call takes whether or not it succeeds.
pub(crate) unsafe fn create(
    device: *mut gs_device_t,
    data: *mut gs_vb_data,
    flags: u32,
) -> *mut gs_vertbuffer_t {
    // SAFETY: per the contract above.
    match unsafe { create_checked(device, data, flags) } {
        Ok(token) => token,
        Err(failure) => {
            failure.log();
            std::ptr::null_mut()
        }
    }
}

/// `device_load_vertexbuffer` (`d3d11-subsystem.cpp.hpp:1964-1971`): store
/// the current vertex buffer, returning early when it already is the same
/// pointer. No D3D call in this export.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `vertbuffer` is
/// NULL or a live buffer handle.
pub(crate) unsafe fn load(device: *mut gs_device_t, vertbuffer: *mut gs_vertbuffer_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: per the contract above.
    let state = unsafe { d3d11::state(device) };
    if state.cur_vertex_buffer != vertbuffer {
        state.cur_vertex_buffer = vertbuffer;
    }
}

/// `gs_vertexbuffer_destroy` (`d3d11-subsystem.cpp.hpp:3095-3101`): clear
/// `last_vertex_buffer` when it points at this buffer, then drop the
/// object, releasing its D3D11 buffers and freeing the owned data. NULL is
/// a no-op (`delete nullptr`). Like C, this does not touch
/// `cur_vertex_buffer`; callers unload with `device_load_vertexbuffer`
/// first.
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `create` not yet destroyed.
pub(crate) unsafe fn destroy(vertbuffer: *mut gs_vertbuffer_t) {
    if vertbuffer.is_null() {
        return;
    }
    // SAFETY: the caller guarantees `vertbuffer` came from `create`'s
    // `Box::into_raw` and is not freed yet.
    let buffer: Box<VertexBuffer> = unsafe { Box::from_raw(vertbuffer.cast()) };
    // SAFETY: `buffer.device` is the live device the buffer was created on.
    let state = unsafe { d3d11::state(buffer.device) };
    state.objects.unregister(vertbuffer.cast::<c_void>());
    if state.last_vertex_buffer == vertbuffer {
        state.last_vertex_buffer = std::ptr::null_mut();
    }
    // `buffer` drops here: releases its buffers and frees its data.
}

/// `gs_vertexbuffer_flush` (`d3d11-subsystem.cpp.hpp:3135-3138`): flush the
/// buffer's own `gs_vb_data`. NULL is a no-op (C dereferences).
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `create`.
pub(crate) unsafe fn flush(vertbuffer: *mut gs_vertbuffer_t) {
    // SAFETY: per the contract above.
    let Some(buffer) = (unsafe { vertbuffer.cast::<VertexBuffer>().as_ref() }) else {
        return;
    };
    // SAFETY: `buffer.data` is the owned `gs_vb_data`, valid for the
    // buffer's lifetime.
    let data = unsafe { &*buffer.data };
    buffer.flush_internal(data);
}

/// `gs_vertexbuffer_flush_direct` (`d3d11-subsystem.cpp.hpp:3140-3143`):
/// flush the given `gs_vb_data`. NULL `vertbuffer` or `data` is a no-op (C
/// dereferences both).
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `create`; `data` is NULL or
/// a `gs_vb_data` whose arrays hold `num` vertices for this buffer.
pub(crate) unsafe fn flush_direct(vertbuffer: *mut gs_vertbuffer_t, data: *const gs_vb_data) {
    // SAFETY: per the contract above.
    let (Some(buffer), Some(data)) = (
        unsafe { vertbuffer.cast::<VertexBuffer>().as_ref() },
        unsafe { data.as_ref() },
    ) else {
        return;
    };
    buffer.flush_internal(data);
}

/// `gs_vertexbuffer_get_data` (`d3d11-subsystem.cpp.hpp:3145-3148`):
/// return the owned `gs_vb_data`, or NULL for a NULL handle (C dereferences
/// it).
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `create`.
pub(crate) unsafe fn get_data(vertbuffer: *const gs_vertbuffer_t) -> *mut gs_vb_data {
    // SAFETY: per the contract above.
    match unsafe { vertbuffer.cast::<VertexBuffer>().as_ref() } {
        Some(buffer) => buffer.data,
        None => std::ptr::null_mut(),
    }
}

/// C's `gs_vertex_buffer::numVerts` (`d3d11-subsystem.hpp:389`): the vertex
/// count `device_draw` uses when no index buffer is loaded. NULL is 0.
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `create`.
pub(crate) unsafe fn num_verts(vertbuffer: *const gs_vertbuffer_t) -> usize {
    // SAFETY: per the contract above.
    match unsafe { vertbuffer.cast::<VertexBuffer>().as_ref() } {
        Some(buffer) => buffer.num_verts,
        None => 0,
    }
}

/// C's `gs_vertex_buffer::MakeBufferList` (`d3d11-vertexbuffer.cpp.hpp:46-74`):
/// fills the per-slot buffers and strides in C's order and logs each missing
/// required buffer at `LOG_ERROR`. The caller supplies the 32-slot arrays
/// `IASetVertexBuffers` takes; a list longer than 32 entries is truncated
/// (C's array is fixed at 32 as well).
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `create`; `buffers` and
/// `strides` each have 32 writable entries.
pub(crate) unsafe fn make_buffer_list(
    vertbuffer: *const gs_vertbuffer_t,
    has_normals: bool,
    has_colors: bool,
    has_tangents: bool,
    n_tex_units: u32,
    buffers: &mut [*mut c_void; 32],
    strides: &mut [u32; 32],
) -> usize {
    // SAFETY: per the contract above.
    let Some(buffer) = (unsafe { vertbuffer.cast::<VertexBuffer>().as_ref() }) else {
        return 0;
    };
    let source = BufferListSource {
        vertex_buffer: buffer.vertex_buffer as usize,
        normal_buffer: buffer.normal_buffer as usize,
        color_buffer: buffer.color_buffer as usize,
        tangent_buffer: buffer.tangent_buffer as usize,
        uv_buffers: buffer.uv_buffers.iter().map(|&ptr| ptr as usize).collect(),
        uv_sizes: buffer.uv_sizes.clone(),
    };
    let (entries, logs) =
        shaders_pure::make_buffer_list(&source, has_normals, has_colors, has_tangents, n_tex_units);
    if let Some(blog) = dxgi::blog() {
        for log in logs {
            // SAFETY: static format strings with one C string or one
            // unsigned conversion, matching C's `blog` calls.
            unsafe {
                match log {
                    BufferListLog::MissingBuffer(name) => blog(
                        LOG_ERROR,
                        shaders_pure::LOG_REQUIRES_BUFFER.as_ptr(),
                        name.as_ptr(),
                    ),
                    BufferListLog::MissingTextureBuffers(count) => blog(
                        LOG_ERROR,
                        shaders_pure::LOG_REQUIRES_TEXTURE_BUFFERS.as_ptr(),
                        count,
                    ),
                }
            }
        }
    }
    let count = entries.len().min(buffers.len());
    for (slot, entry) in entries.iter().take(count).enumerate() {
        buffers[slot] = entry.buffer as *mut c_void;
        strides[slot] = entry.stride;
    }
    count
}

/// Releases the `VertexBuffer` behind a registered
/// `ObjKind::VertexBuffer` token, leaving the heap object allocated.
pub(crate) fn release_token(vertbuffer: *mut gs_vertbuffer_t) {
    if vertbuffer.is_null() {
        return;
    }
    // SAFETY: registry entries are live `VertexBuffer` handles.
    unsafe { (*vertbuffer.cast::<VertexBuffer>()).release() };
}

/// C's `gs_vertex_buffer::Rebuild` for a registered token.
///
/// # Safety
/// `vertbuffer` is NULL or a live `VertexBuffer` handle; `d3d_device` is
/// the live device from the rebuild.
pub(crate) unsafe fn rebuild_token(
    vertbuffer: *mut gs_vertbuffer_t,
    d3d_device: *mut c_void,
) -> Result<(), HRError> {
    if vertbuffer.is_null() {
        return Ok(());
    }
    // SAFETY: per the contract above; the registry keeps the handle alive
    // across the rebuild.
    unsafe { (*vertbuffer.cast::<VertexBuffer>()).rebuild(d3d_device) }
}
