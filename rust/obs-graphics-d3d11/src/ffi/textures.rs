//! The Windows D3D11 2D textures, sampler states, stage surfaces, copy/
//! stage paths, render-state setters, viewport/scissor and projection
//! behind the #7423 exports: the C backend's `gs_texture_2d`
//! (`libobs-d3d11/d3d11-texture2d.cpp.hpp:20-289`), `gs_stage_surface`
//! (`libobs-d3d11/d3d11-stagesurf.cpp.hpp:20-43`), `gs_sampler_state`
//! (`libobs-d3d11/d3d11-samplerstate.cpp.hpp:64-88`) and the matching
//! `gs_device` methods (`libobs-d3d11/d3d11-subsystem.cpp.hpp`).
//!
//! The device-free bookkeeping (converters, state bags, descriptor builders,
//! copy/stage validation, projection math and log strings) lives in
//! `textures_pure.rs`; this file holds the heap objects, the COM calls and
//! the `pub(crate)` entry points `exports.rs` calls.
//!
//! The vtable slots and IIDs are verified against `d3d11.h` and `dxgi.h`
//! 10.0.26100.0. Render-target and SRV recognition share the scalar
//! [`TargetFields`] shape with the swap chain's embedded target (#7422): the
//! heap `Texture2d` exposes the same fields, and the live handle registry on
//! `DeviceState` validates tokens without dereferencing foreign pointers.
#![allow(
    unsafe_code,
    reason = "the D3D11/DXGI COM vtables and the gs_exports C ABI surface \
              are all unsafe"
)]

use std::ffi::{CStr, c_int, c_void};
use std::ptr;

use super::d3d11::{self, DeviceState};
use super::dxgi;
use super::exports::{
    gs_color_format, gs_cull_mode, gs_depth_test, gs_device_t, gs_rect, gs_sampler_info,
    gs_samplerstate_t, gs_stagesurf_t, gs_stencil_op_type, gs_stencil_side, gs_texture_t,
    gs_texture_type,
};
use super::swapchain::{
    add_ref, com_method, cur_swap_chain_target_fields, log_catch_error, log_plain,
    om_set_render_targets, ps_set_shader_resources, unbind_context_shader_resource_slots,
    unbind_texture_from_device, zstencil_view,
};
use super::swapchain_pure::{GS_MAX_TEXTURES, HRError, TargetFields};
use super::textures_pure::{self as pure, StageExtent, TextureExtent};

/// `IUnknown::QueryInterface`.
const SLOT_QUERY_INTERFACE: usize = 0;
/// `ID3D11Device::CreateTexture2D`.
const SLOT_CREATE_TEXTURE2D: usize = 5;
/// `ID3D11Device::CreateShaderResourceView`.
const SLOT_CREATE_SHADER_RESOURCE_VIEW: usize = 7;
/// `ID3D11Device::CreateRenderTargetView`.
const SLOT_CREATE_RENDER_TARGET_VIEW: usize = 9;
/// `ID3D11Device::CreateSamplerState`.
const SLOT_CREATE_SAMPLER_STATE: usize = 23;
/// `ID3D11Resource::SetEvictionPriority` (`ID3D11DeviceChild` ends at slot 6).
const SLOT_SET_EVICTION_PRIORITY: usize = 8;
/// `IDXGIResource::GetSharedHandle` (`IDXGIDeviceSubObject::GetDevice` is 7).
const SLOT_GET_SHARED_HANDLE: usize = 8;
/// `IDXGIKeyedMutex::AcquireSync` (`IDXGIDeviceSubObject::GetDevice` is 7).
const SLOT_ACQUIRE_SYNC: usize = 8;
/// `ID3D11DeviceContext::PSSetSamplers`.
const SLOT_PS_SET_SAMPLERS: usize = 10;
/// `ID3D11DeviceContext::Map`.
const SLOT_MAP: usize = 14;
/// `ID3D11DeviceContext::Unmap`.
const SLOT_UNMAP: usize = 15;
/// `ID3D11DeviceContext::RSSetViewports`.
const SLOT_RS_SET_VIEWPORTS: usize = 44;
/// `ID3D11DeviceContext::RSSetScissorRects`.
const SLOT_RS_SET_SCISSOR_RECTS: usize = 45;
/// `ID3D11DeviceContext::CopySubresourceRegion`.
const SLOT_COPY_SUBRESOURCE_REGION: usize = 46;
/// `ID3D11DeviceContext::CopyResource`.
const SLOT_COPY_RESOURCE: usize = 47;

/// `E_INVALIDARG`: the failure returned when `levels` or the initial-data
/// pitch/size math is rejected before `CreateTexture2D`.
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;

/// `IID_IDXGIResource`: 035f3ab4-482e-4e50-b41f-8a7f8bd8960b (`dxgi.h`).
const IID_IDXGI_RESOURCE: dxgi::Guid = dxgi::Guid {
    data1: 0x035f_3ab4,
    data2: 0x482e,
    data3: 0x4e50,
    data4: [0xb4, 0x1f, 0x8a, 0x7f, 0x8b, 0xd8, 0x96, 0x0b],
};

/// `IID_IDXGIKeyedMutex`: 9d8e1289-d7b3-465f-8126-250e349af85d (`dxgi.h`).
const IID_IDXGI_KEYED_MUTEX: dxgi::Guid = dxgi::Guid {
    data1: 0x9d8e_1289,
    data2: 0xd7b3,
    data3: 0x465f,
    data4: [0x81, 0x26, 0x25, 0x0e, 0x34, 0x9a, 0xf8, 0x5d],
};

// --- COM wrappers -----------------------------------------------------------

/// `ID3D11Device::CreateTexture2D` (slot 5) with initial data.
///
/// # Safety
/// `device` is a live `ID3D11Device`, `desc` a live descriptor,
/// `initial_data` NULL or valid for the descriptor's subresource count,
/// and `out` a live out pointer.
unsafe fn create_texture_2d(
    device: *mut c_void,
    desc: &pure::D3d11Texture2DDesc,
    initial_data: *const pure::D3d11SubresourceData,
    out: *mut *mut c_void,
) -> i32 {
    type CreateTexture2D = unsafe extern "system" fn(
        *mut c_void,
        *const pure::D3d11Texture2DDesc,
        *const pure::D3d11SubresourceData,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateTexture2D = unsafe { com_method(device, SLOT_CREATE_TEXTURE2D) };
    // SAFETY: the caller's guarantees.
    unsafe { create(device, desc, initial_data, out) }
}

/// `ID3D11Device::CreateShaderResourceView` (slot 7).
///
/// # Safety
/// `device` is a live `ID3D11Device`, `resource` a live
/// `ID3D11Resource`, `desc` a live descriptor and `out` a live out pointer.
unsafe fn create_shader_resource_view(
    device: *mut c_void,
    resource: *mut c_void,
    desc: &pure::D3d11ShaderResourceViewDesc,
    out: *mut *mut c_void,
) -> i32 {
    type CreateShaderResourceView = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const pure::D3d11ShaderResourceViewDesc,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateShaderResourceView =
        unsafe { com_method(device, SLOT_CREATE_SHADER_RESOURCE_VIEW) };
    // SAFETY: the caller's guarantees.
    unsafe { create(device, resource, desc, out) }
}

/// `ID3D11Device::CreateRenderTargetView` (slot 9).
///
/// # Safety
/// `device` is a live `ID3D11Device`, `resource` a live
/// `ID3D11Resource`, `desc` a live descriptor and `out` a live out pointer.
unsafe fn create_render_target_view(
    device: *mut c_void,
    resource: *mut c_void,
    desc: &pure::D3d11RenderTargetViewDesc,
    out: *mut *mut c_void,
) -> i32 {
    type CreateRenderTargetView = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const pure::D3d11RenderTargetViewDesc,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateRenderTargetView =
        unsafe { com_method(device, SLOT_CREATE_RENDER_TARGET_VIEW) };
    // SAFETY: the caller's guarantees.
    unsafe { create(device, resource, desc, out) }
}

/// `ID3D11Device::CreateSamplerState` (slot 23).
///
/// # Safety
/// `device` is a live `ID3D11Device`, `desc` a live descriptor and `out`
/// a live out pointer.
unsafe fn create_sampler_state(
    device: *mut c_void,
    desc: &pure::D3d11SamplerDesc,
    out: *mut *mut c_void,
) -> i32 {
    type CreateSamplerState = unsafe extern "system" fn(
        *mut c_void,
        *const pure::D3d11SamplerDesc,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateSamplerState = unsafe { com_method(device, SLOT_CREATE_SAMPLER_STATE) };
    // SAFETY: the caller's guarantees.
    unsafe { create(device, desc, out) }
}

/// Validates a `Create*` result: a failing HRESULT or a success HRESULT
/// with a NULL out-pointer is an error (the latter would otherwise leak a
/// NULL view into the object or reach `add_ref(NULL)`). Any stray out
/// reference returned alongside a failing HRESULT is released here.
///
/// # Safety
/// `object` is NULL or a live COM reference handed out by the same
/// `Create*` call that returned `hr`.
unsafe fn check_create_hr(
    hr: i32,
    object: *mut c_void,
    message: &'static CStr,
) -> Result<*mut c_void, HRError> {
    if hr < 0 || object.is_null() {
        if !object.is_null() {
            // SAFETY: `object` is a live COM reference from the failed call.
            unsafe { dxgi::release(object) };
        }
        return Err(HRError::new(message, hr));
    }
    Ok(object)
}

/// `ID3D11DeviceContext::PSSetSamplers` (slot 10).
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext`; `samplers` is valid for
/// `count` entries when `count` is non-zero.
pub(crate) unsafe fn ps_set_samplers(
    context: *mut c_void,
    start: u32,
    count: u32,
    samplers: *const *const c_void,
) {
    type PsSetSamplers = unsafe extern "system" fn(*mut c_void, u32, u32, *const *const c_void);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let set: PsSetSamplers = unsafe { com_method(context, SLOT_PS_SET_SAMPLERS) };
    // SAFETY: the caller's guarantees.
    unsafe { set(context, start, count, samplers) };
}

/// `ID3D11DeviceContext::Map` (slot 14).
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext`, `resource` a live
/// `ID3D11Resource` and `mapped` a live out pointer.
unsafe fn map_resource(
    context: *mut c_void,
    resource: *mut c_void,
    subresource: u32,
    map_type: i32,
    map_flags: u32,
    mapped: *mut pure::D3d11MappedSubresource,
) -> i32 {
    type Map = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        u32,
        i32,
        u32,
        *mut pure::D3d11MappedSubresource,
    ) -> i32;
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let map: Map = unsafe { com_method(context, SLOT_MAP) };
    // SAFETY: the caller's guarantees.
    unsafe { map(context, resource, subresource, map_type, map_flags, mapped) }
}

/// `ID3D11DeviceContext::Unmap` (slot 15).
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext` and `resource` a live
/// `ID3D11Resource`.
unsafe fn unmap_resource(context: *mut c_void, resource: *mut c_void, subresource: u32) {
    type Unmap = unsafe extern "system" fn(*mut c_void, *mut c_void, u32);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let unmap: Unmap = unsafe { com_method(context, SLOT_UNMAP) };
    // SAFETY: the caller's guarantees.
    unsafe { unmap(context, resource, subresource) };
}

/// `ID3D11DeviceContext::RSSetViewports` (slot 44), one viewport.
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext` and `viewport` a live
/// descriptor.
unsafe fn rs_set_viewports(context: *mut c_void, viewport: &pure::D3d11Viewport) {
    type RsSetViewports = unsafe extern "system" fn(*mut c_void, u32, *const pure::D3d11Viewport);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let set: RsSetViewports = unsafe { com_method(context, SLOT_RS_SET_VIEWPORTS) };
    // SAFETY: the caller's guarantees.
    unsafe { set(context, 1, viewport) };
}

/// `ID3D11DeviceContext::RSSetScissorRects` (slot 45), one rectangle.
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext` and `rect` a live
/// descriptor.
unsafe fn rs_set_scissor_rects(context: *mut c_void, rect: &pure::D3d11Rect) {
    type RsSetScissorRects = unsafe extern "system" fn(*mut c_void, u32, *const pure::D3d11Rect);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let set: RsSetScissorRects = unsafe { com_method(context, SLOT_RS_SET_SCISSOR_RECTS) };
    // SAFETY: the caller's guarantees.
    unsafe { set(context, 1, rect) };
}

/// `ID3D11DeviceContext::CopySubresourceRegion` (slot 46): subresource 0
/// of both resources at destination depth 0.
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext`, `dst` and `src` are live
/// resources, and `region` is a live source box.
unsafe fn copy_subresource_region(
    context: *mut c_void,
    dst: *mut c_void,
    dst_x: u32,
    dst_y: u32,
    src: *mut c_void,
    region: &pure::D3d11Box,
) {
    type CopySubresourceRegion = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        u32,
        u32,
        u32,
        u32,
        *mut c_void,
        u32,
        *const pure::D3d11Box,
    );
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let copy: CopySubresourceRegion = unsafe { com_method(context, SLOT_COPY_SUBRESOURCE_REGION) };
    // SAFETY: the caller's guarantees.
    unsafe { copy(context, dst, 0, dst_x, dst_y, 0, src, 0, region) };
}

/// `ID3D11DeviceContext::CopyResource` (slot 47).
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext` and `dst`/`src` are live
/// resources of matching type and dimensions.
unsafe fn copy_resource(context: *mut c_void, dst: *mut c_void, src: *mut c_void) {
    type CopyResource = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let copy: CopyResource = unsafe { com_method(context, SLOT_COPY_RESOURCE) };
    // SAFETY: the caller's guarantees.
    unsafe { copy(context, dst, src) };
}

/// `ID3D11Resource::SetEvictionPriority` (slot 8).
///
/// # Safety
/// `resource` is a live `ID3D11Resource`.
unsafe fn set_eviction_priority(resource: *mut c_void, priority: u32) {
    type SetEvictionPriority = unsafe extern "system" fn(*mut c_void, u32);
    // SAFETY: `resource` is a live ID3D11Resource.
    let set: SetEvictionPriority = unsafe { com_method(resource, SLOT_SET_EVICTION_PRIORITY) };
    // SAFETY: the caller's guarantees.
    unsafe { set(resource, priority) };
}

/// `IDXGIResource::GetSharedHandle` (slot 8).
///
/// # Safety
/// `resource` is a live `IDXGIResource` and `handle` a live out pointer.
unsafe fn get_shared_handle(resource: *mut c_void, handle: *mut *mut c_void) -> i32 {
    type GetSharedHandle = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
    // SAFETY: `resource` is a live IDXGIResource.
    let get: GetSharedHandle = unsafe { com_method(resource, SLOT_GET_SHARED_HANDLE) };
    // SAFETY: the caller's guarantees.
    unsafe { get(resource, handle) }
}

/// `IDXGIKeyedMutex::AcquireSync` (slot 8).
///
/// # Safety
/// `mutex` is a live `IDXGIKeyedMutex`.
unsafe fn acquire_sync(mutex: *mut c_void, key: u64, milliseconds: u32) -> i32 {
    type AcquireSync = unsafe extern "system" fn(*mut c_void, u64, u32) -> i32;
    // SAFETY: `mutex` is a live IDXGIKeyedMutex.
    let acquire: AcquireSync = unsafe { com_method(mutex, SLOT_ACQUIRE_SYNC) };
    // SAFETY: the caller's guarantees.
    unsafe { acquire(mutex, key, milliseconds) }
}

/// `IUnknown::QueryInterface` (slot 0), preserving the HRESULT for the
/// shared-texture warning and `HRError` paths. A success with a NULL out
/// pointer is treated as a failure so callers never dereference NULL.
///
/// # Safety
/// `object` is a live COM interface pointer and `iid` a live GUID.
unsafe fn query_interface_hr(object: *mut c_void, iid: &dxgi::Guid) -> Result<*mut c_void, i32> {
    type QueryInterface =
        unsafe extern "system" fn(*mut c_void, *const dxgi::Guid, *mut *mut c_void) -> i32;
    // SAFETY: slot 0 of every COM vtable is `QueryInterface`.
    let query: QueryInterface = unsafe { com_method(object, SLOT_QUERY_INTERFACE) };
    let mut out: *mut c_void = ptr::null_mut();
    // SAFETY: `object` is live, `iid` is a live GUID and `out` is a live
    // out pointer.
    let hr = unsafe { query(object, iid, &mut out) };
    if hr >= 0 && !out.is_null() {
        Ok(out)
    } else {
        Err(hr)
    }
}

// --- Logging ----------------------------------------------------------------

/// `blog(LOG_WARNING, "<prefix>: %08lX", hr)` for the shared-texture warning
/// paths; skipped standalone in the tests (`dxgi::blog`).
fn log_warning_hr(format: &'static CStr, hr: i32) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: the static format expects one `%08lX`; `hr as u32`
        // matches C's `HRESULT` passed as `%08lX`.
        unsafe { blog(dxgi::LOG_WARNING, format.as_ptr(), hr as u32) };
    }
}

/// The `device_copy_texture (D3D11): %s` catch log shared by
/// `device_copy_texture_region` and `device_stage_texture`
/// (`d3d11-subsystem.cpp.hpp:2350, 2384`).
fn log_copy_error(message: &'static CStr) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: the static format expects one `%s`; `message` is
        // NUL-terminated.
        unsafe {
            blog(
                d3d11::LOG_ERROR,
                pure::LOG_COPY_TEXTURE_FAILED.as_ptr(),
                message.as_ptr(),
            );
        }
    }
}

// --- Heap objects -----------------------------------------------------------

/// `ID3D11Device` behind a live `device_create` handle.
///
/// # Safety
/// `device` is a live `device_create` handle.
unsafe fn d3d_device(device: *mut gs_device_t) -> *mut c_void {
    // SAFETY: per the contract above.
    unsafe { d3d11::state(device).device }
}

/// The heap object behind a `gs_texture_t` handle from
/// `device_texture_create`: C's `gs_texture_2d`
/// (`d3d11-subsystem.hpp:465-562`) for the plain 2D path.
struct Texture2d {
    device: *mut gs_device_t,
    /// C's `gs_texture::type`; always `GS_TEXTURE_2D` here.
    texture_type: gs_texture_type,
    width: u32,
    height: u32,
    format: gs_color_format,
    dxgi_format_view: i32,
    dxgi_format_view_linear: i32,
    texture: *mut c_void,
    shader_res: *mut c_void,
    shader_res_linear: *mut c_void,
    render_target: *mut c_void,
    render_target_linear: *mut c_void,
    #[allow(
        dead_code,
        reason = "C's gs_texture_2d creation state kept for the deferred \
                  shared-texture release and draw slices (issue section 3)"
    )]
    levels: u32,
    #[allow(
        dead_code,
        reason = "C's gs_texture_2d creation state kept for the deferred \
                  shared-texture release and draw slices (issue section 3)"
    )]
    flags: u32,
    #[allow(
        dead_code,
        reason = "C's gs_texture_2d creation state kept for the deferred \
                  draw slice (issue section 3)"
    )]
    dxgi_format_resource: i32,
    #[allow(
        dead_code,
        reason = "C's gs_texture_2d creation state kept for the deferred \
                  draw slice (issue section 3)"
    )]
    is_render_target: bool,
    #[allow(
        dead_code,
        reason = "C's gs_texture_2d creation state kept for the deferred \
                  draw slice (issue section 3)"
    )]
    is_dynamic: bool,
    #[allow(
        dead_code,
        reason = "C's gs_texture_2d creation state kept for the deferred \
                  shared-texture release slice (issue section 3)"
    )]
    is_shared: bool,
    #[allow(
        dead_code,
        reason = "C's gs_texture_2d creation state kept for the deferred \
                  draw slice (issue section 3)"
    )]
    gen_mipmaps: bool,
    #[allow(
        dead_code,
        reason = "written by InitTexture for the deferred \
                  device_shared_texture_release slice (issue section 3)"
    )]
    shared_handle: u32,
    #[allow(
        dead_code,
        reason = "written by InitTexture for the deferred \
                  device_shared_texture_release slice (issue section 3)"
    )]
    acquired: bool,
}

impl Drop for Texture2d {
    fn drop(&mut self) {
        // C's implicit ComPtr teardown order (issue section 3): release
        // each non-NULL field once. Aliased view pairs hold two COM
        // references (one per field), so this balances exactly.
        for reference in [
            self.shader_res_linear,
            self.shader_res,
            self.render_target_linear,
            self.render_target,
            self.texture,
        ] {
            if !reference.is_null() {
                // SAFETY: the field owns one COM reference.
                unsafe { dxgi::release(reference) };
            }
        }
    }
}

impl Texture2d {
    /// The scalar view shape shared with the swap chain's embedded target
    /// (`swapchain_pure::TargetFields`).
    fn target_fields(&self) -> TargetFields {
        TargetFields {
            texture: self.texture,
            render_target: self.render_target,
            render_target_linear: self.render_target_linear,
            width: self.width,
            height: self.height,
            format: self.format,
            dxgi_format_view: self.dxgi_format_view,
            dxgi_format_view_linear: self.dxgi_format_view_linear,
        }
    }

    /// C's `InitTexture` + `BackupTexture` (`d3d11-texture2d.cpp.hpp:20-82`):
    /// copies the caller's level planes into owned backup buffers and builds
    /// the `D3D11_SUBRESOURCE_DATA` array for the synchronous
    /// `CreateTexture2D` call. The pitch/size table is computed in `u64` with
    /// checked multiplication; a rejection, a level whose backup cannot cover
    /// `row_pitch * level_height`, or a zero-length level fails/zeroes safely
    /// before any buffer is handed to D3D11.
    ///
    /// # Safety
    /// `data` points to one readable level plane per selected level: `levels`
    /// planes, or `pure::gs_get_total_levels(width, height, 1)` when `levels`
    /// is zero.
    unsafe fn build_initial_data(
        width: u32,
        height: u32,
        color_format: gs_color_format,
        levels: u32,
        data: *const *const u8,
    ) -> Result<(Vec<Vec<u8>>, Vec<pure::D3d11SubresourceData>), HRError> {
        let Some(sizes) = pure::backup_level_sizes(width, height, color_format, levels) else {
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, E_INVALIDARG));
        };
        let Some(pitches) = pure::srd_pitches(width, height, color_format, levels) else {
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, E_INVALIDARG));
        };
        if !pure::pitches_covered_by_backups(&pitches, &sizes, height) {
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, E_INVALIDARG));
        }
        let mut backups: Vec<Vec<u8>> = Vec::new();
        let mut srds: Vec<pure::D3d11SubresourceData> = Vec::new();
        let mut stopped = false;
        for (index, (&size, &(row_pitch, slice_pitch))) in
            sizes.iter().zip(pitches.iter()).enumerate()
        {
            if stopped {
                // C's BackupTexture breaks on a NULL plane; InitSRD still
                // emits the remaining levels with a NULL pSysMem (an empty
                // vector's data()) and halved pitches.
                srds.push(pure::D3d11SubresourceData {
                    sys_mem: ptr::null(),
                    sys_mem_pitch: row_pitch,
                    sys_mem_slice_pitch: slice_pitch,
                });
                continue;
            }
            // SAFETY: the caller guarantees `data` has one entry per
            // selected level.
            let plane = unsafe { *data.add(index) };
            if plane.is_null() {
                stopped = true;
                srds.push(pure::D3d11SubresourceData {
                    sys_mem: ptr::null(),
                    sys_mem_pitch: row_pitch,
                    sys_mem_slice_pitch: slice_pitch,
                });
                continue;
            }
            // The backup length was checked above to cover
            // `row_pitch * level_height`; a zero-length level keeps a NULL
            // `pSysMem` instead of a dangling empty-Vec pointer.
            let backup = if size == 0 {
                Vec::new()
            } else {
                // SAFETY: a non-NULL plane holds `size` readable bytes
                // (`BackupTexture`).
                unsafe { std::slice::from_raw_parts(plane, size) }.to_vec()
            };
            let sys_mem = if backup.is_empty() {
                ptr::null()
            } else {
                backup.as_ptr().cast::<c_void>()
            };
            backups.push(backup);
            srds.push(pure::D3d11SubresourceData {
                sys_mem,
                sys_mem_pitch: row_pitch,
                sys_mem_slice_pitch: slice_pitch,
            });
        }
        Ok((backups, srds))
    }

    /// C's `gs_texture_2d` constructor for `device_texture_create`
    /// (`d3d11-texture2d.cpp.hpp:100-235`): `InitTexture`,
    /// `InitResourceView`, `InitRenderTargets`. A `Box<Self>` is built
    /// before any COM call so an early error drops it and [`Drop`]
    /// releases everything already created.
    ///
    /// # Safety
    /// `device` is a live `device_create` handle; `data` is NULL or points
    /// to one readable level plane per level. When `levels == 0` and `data`
    /// is non-NULL the caller must supply
    /// `pure::gs_get_total_levels(width, height, 1)` readable level planes;
    /// otherwise `levels` planes, which must not exceed that total.
    #[allow(
        clippy::too_many_lines,
        reason = "mirrors C's single gs_texture_2d constructor sequence"
    )]
    unsafe fn create(
        device: *mut gs_device_t,
        width: u32,
        height: u32,
        color_format: gs_color_format,
        levels: u32,
        data: *const *const u8,
        flags: u32,
    ) -> Result<Box<Self>, HRError> {
        // Caller-controlled `levels` must not exceed the mip count C's
        // `gs_get_total_levels` derives; reject before the `Box` allocation
        // or any `data` dereference (the pure helpers enforce the same
        // bound).
        if levels != 0 && levels > pure::gs_get_total_levels(width, height, 1) {
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, E_INVALIDARG));
        }
        let is_render_target = flags & pure::GS_RENDER_TARGET != 0;
        let is_dynamic = flags & pure::GS_DYNAMIC != 0;
        let is_shared = flags & pure::GS_SHARED_FLAGS != 0;
        let gen_mipmaps = flags & pure::GS_BUILD_MIPMAPS != 0;
        let dxgi_format_resource = pure::convert_gs_texture_format_resource(color_format);
        let dxgi_format_view = pure::convert_gs_texture_format_view(color_format);
        let dxgi_format_view_linear = pure::convert_gs_texture_format_view_linear(color_format);

        let mut texture = Box::new(Self {
            device,
            texture_type: pure::GS_TEXTURE_2D,
            width,
            height,
            format: color_format,
            dxgi_format_view,
            dxgi_format_view_linear,
            texture: ptr::null_mut(),
            shader_res: ptr::null_mut(),
            shader_res_linear: ptr::null_mut(),
            render_target: ptr::null_mut(),
            render_target_linear: ptr::null_mut(),
            levels,
            flags,
            dxgi_format_resource,
            is_render_target,
            is_dynamic,
            is_shared,
            gen_mipmaps,
            shared_handle: pure::GS_INVALID_HANDLE,
            acquired: false,
        });

        // InitTexture (`t2d:20-178`): copy the caller's level planes into
        // owned backup buffers for the synchronous CreateTexture2D call and
        // build the subresource array from them. The checked pure helpers
        // reject wrapped or uncovered sizes before any buffer is handed to
        // D3D11.
        let (backups, srds) = if data.is_null() {
            (Vec::new(), Vec::new())
        } else {
            // SAFETY: per the contract above, `data` is non-NULL and points
            // to one readable level plane per selected level.
            unsafe { Self::build_initial_data(width, height, color_format, levels, data)? }
        };
        let initial_data: *const pure::D3d11SubresourceData = if data.is_null() {
            ptr::null()
        } else {
            srds.as_ptr()
        };

        let desc = pure::texture2d_desc(width, height, dxgi_format_resource, levels, flags);
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(device) };
        let mut com_texture: *mut c_void = ptr::null_mut();
        // SAFETY: the descriptor and subresource array are live for the
        // call and `com_texture` is a valid out pointer.
        let hr = unsafe { create_texture_2d(d3d_device, &desc, initial_data, &mut com_texture) };
        drop(backups);
        drop(srds);
        texture.texture = unsafe { check_create_hr(hr, com_texture, pure::ERR_CREATE_2D_TEXTURE)? };

        // Shared path (`t2d:150-177`).
        if is_shared {
            // SAFETY: the texture was just created live.
            unsafe {
                set_eviction_priority(texture.texture, pure::D3D11_RESOURCE_PRIORITY_MAXIMUM)
            };
            // SAFETY: the texture is a live COM object.
            match unsafe { query_interface_hr(texture.texture, &IID_IDXGI_RESOURCE) } {
                Err(hr) => log_warning_hr(pure::LOG_QUERY_INTERFACE_FAILED, hr),
                Ok(dxgi_resource) => {
                    let mut handle: *mut c_void = ptr::null_mut();
                    // SAFETY: dxgi_resource is a live IDXGIResource.
                    let hr = unsafe { get_shared_handle(dxgi_resource, &mut handle) };
                    if hr < 0 {
                        log_warning_hr(pure::LOG_GET_SHARED_HANDLE_FAILED, hr);
                    } else {
                        texture.shared_handle = handle as usize as u32;
                    }
                    let result = if flags & pure::GS_SHARED_KM_TEX != 0 {
                        // SAFETY: the texture is a live COM object.
                        match unsafe { query_interface_hr(texture.texture, &IID_IDXGI_KEYED_MUTEX) }
                        {
                            Err(hr) => Err(HRError::new(pure::ERR_QUERY_KEYED_MUTEX, hr)),
                            Ok(mutex) => {
                                // SAFETY: mutex is a live IDXGIKeyedMutex; the
                                // oracle ignores AcquireSync's result.
                                let _ = unsafe { acquire_sync(mutex, 0, pure::INFINITE) };
                                texture.acquired = true;
                                // SAFETY: the temporary reference is released.
                                unsafe { dxgi::release(mutex) };
                                Ok(())
                            }
                        }
                    } else {
                        Ok(())
                    };
                    // SAFETY: the QueryInterface reference is released.
                    unsafe { dxgi::release(dxgi_resource) };
                    result?;
                }
            }
        }

        // InitResourceView (`t2d:180-212`).
        let view_desc = pure::srv_desc(dxgi_format_view, levels, gen_mipmaps);
        let mut shader_res: *mut c_void = ptr::null_mut();
        // SAFETY: the texture is live and `shader_res` is a valid out
        // pointer.
        let hr = unsafe {
            create_shader_resource_view(d3d_device, texture.texture, &view_desc, &mut shader_res)
        };
        let shader_res = unsafe { check_create_hr(hr, shader_res, pure::ERR_CREATE_SRV)? };
        texture.shader_res = shader_res;
        if dxgi_format_view == dxgi_format_view_linear {
            // SAFETY: the alias keeps an extra COM reference per field.
            unsafe { add_ref(shader_res) };
            texture.shader_res_linear = shader_res;
        } else {
            let view_desc_linear = pure::srv_desc(dxgi_format_view_linear, levels, gen_mipmaps);
            let mut shader_res_linear: *mut c_void = ptr::null_mut();
            // SAFETY: the texture is live and `shader_res_linear` is a
            // valid out pointer.
            let hr = unsafe {
                create_shader_resource_view(
                    d3d_device,
                    texture.texture,
                    &view_desc_linear,
                    &mut shader_res_linear,
                )
            };
            texture.shader_res_linear =
                unsafe { check_create_hr(hr, shader_res_linear, pure::ERR_CREATE_LINEAR_SRV)? };
        }

        // InitRenderTargets (`t2d:214-235`, 2D branch).
        if is_render_target {
            let rtv_desc = pure::rtv_desc(dxgi_format_view);
            let mut render_target: *mut c_void = ptr::null_mut();
            // SAFETY: the texture is live and `render_target` is a valid
            // out pointer.
            let hr = unsafe {
                create_render_target_view(
                    d3d_device,
                    texture.texture,
                    &rtv_desc,
                    &mut render_target,
                )
            };
            let render_target =
                unsafe { check_create_hr(hr, render_target, pure::ERR_CREATE_RTV)? };
            texture.render_target = render_target;
            if dxgi_format_view == dxgi_format_view_linear {
                // SAFETY: the alias keeps an extra COM reference per field.
                unsafe { add_ref(render_target) };
                texture.render_target_linear = render_target;
            } else {
                let rtv_desc_linear = pure::rtv_desc(dxgi_format_view_linear);
                let mut render_target_linear: *mut c_void = ptr::null_mut();
                // SAFETY: the texture is live and `render_target_linear`
                // is a valid out pointer.
                let hr = unsafe {
                    create_render_target_view(
                        d3d_device,
                        texture.texture,
                        &rtv_desc_linear,
                        &mut render_target_linear,
                    )
                };
                texture.render_target_linear = unsafe {
                    check_create_hr(hr, render_target_linear, pure::ERR_CREATE_LINEAR_RTV)?
                };
            }
        }

        Ok(texture)
    }
}

/// The heap object behind a `gs_stagesurf_t` handle: C's
/// `gs_stage_surface` (`d3d11-subsystem.hpp:635-649`).
struct StageSurface {
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    format: gs_color_format,
    #[allow(
        dead_code,
        reason = "C's gs_stage_surface state kept for the deferred \
                  stage-map slice (issue section 4)"
    )]
    dxgi_format: i32,
    texture: *mut c_void,
}

impl Drop for StageSurface {
    fn drop(&mut self) {
        if !self.texture.is_null() {
            // SAFETY: the field owns one COM reference.
            unsafe { dxgi::release(self.texture) };
        }
    }
}

impl StageSurface {
    /// C's `gs_stage_surface` constructor
    /// (`d3d11-stagesurf.cpp.hpp:20-43`).
    ///
    /// # Safety
    /// `device` is a live `device_create` handle.
    unsafe fn create(
        device: *mut gs_device_t,
        width: u32,
        height: u32,
        color_format: gs_color_format,
    ) -> Result<Box<Self>, HRError> {
        let dxgi_format = pure::convert_gs_texture_format_view(color_format);
        let desc = pure::staging_texture2d_desc(width, height, dxgi_format);
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(device) };
        let mut surface = Box::new(Self {
            device,
            width,
            height,
            format: color_format,
            dxgi_format,
            texture: ptr::null_mut(),
        });
        // SAFETY: the descriptor is live and `texture` is a valid out
        // pointer; no initial data.
        let mut texture: *mut c_void = ptr::null_mut();
        let hr = unsafe { create_texture_2d(d3d_device, &desc, ptr::null(), &mut texture) };
        surface.texture =
            unsafe { check_create_hr(hr, texture, pure::ERR_CREATE_STAGING_SURFACE)? };
        Ok(surface)
    }
}

/// The heap object behind a `gs_samplerstate_t` handle: C's
/// `gs_sampler_state` (`d3d11-subsystem.hpp:651-661`).
pub(crate) struct SamplerState {
    device: *mut gs_device_t,
    #[allow(
        dead_code,
        reason = "C's gs_sampler_state info copy kept for the deferred \
                  draw slice (issue section 5)"
    )]
    info: gs_sampler_info,
    pub(crate) state: *mut c_void,
}

impl Drop for SamplerState {
    fn drop(&mut self) {
        if !self.state.is_null() {
            // SAFETY: the field owns one COM reference.
            unsafe { dxgi::release(self.state) };
        }
    }
}

/// The `ID3D11SamplerState` behind a `gs_samplerstate_t` handle; NULL is
/// NULL.
///
/// # Safety
/// `sampler` is NULL or a live handle from `device_samplerstate_create`.
pub(crate) unsafe fn sampler_state_ptr(sampler: *mut gs_samplerstate_t) -> *mut c_void {
    if sampler.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: per the contract above, non-NULL handles are heap
    // `SamplerState`s.
    unsafe { (*sampler.cast::<SamplerState>()).state }
}

impl SamplerState {
    /// The owned `ID3D11SamplerState`.
    pub(crate) fn d3d_state(&self) -> *mut c_void {
        self.state
    }

    /// C's `gs_sampler_state` constructor
    /// (`d3d11-samplerstate.cpp.hpp:64-88`).
    ///
    /// # Safety
    /// `device` is a live `device_create` handle and `info` points to a
    /// readable `gs_sampler_info`.
    pub(crate) unsafe fn create(
        device: *mut gs_device_t,
        info: *const gs_sampler_info,
    ) -> Result<Box<Self>, HRError> {
        // SAFETY: the caller guarantees `info` points to a readable struct.
        let info = unsafe { *info };
        let desc = pure::sampler_desc(&info);
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(device) };
        let mut sampler = Box::new(Self {
            device,
            info,
            state: ptr::null_mut(),
        });
        // SAFETY: the descriptor is live and `state` is a valid out pointer.
        let mut state: *mut c_void = ptr::null_mut();
        let hr = unsafe { create_sampler_state(d3d_device, &desc, &mut state) };
        sampler.state = unsafe { check_create_hr(hr, state, pure::ERR_CREATE_SAMPLER_STATE)? };
        Ok(sampler)
    }
}

// --- Shared device helpers --------------------------------------------------

/// The render-target/SRV fields behind a bound target token: NULL -> None;
/// the active swap chain's embedded target when `token` is `swap_target`;
/// otherwise a live heap `Texture2d` from `device_texture_create`; any
/// other token -> None.
///
/// # Safety
/// `state` is live device state; `token` is NULL or a token installed by
/// this backend.
pub(crate) unsafe fn target_fields(
    state: &DeviceState,
    token: *mut c_void,
) -> Option<TargetFields> {
    if token.is_null() {
        return None;
    }
    if !state.core.cur_swap_chain.is_null() && token == state.core.swap_target {
        // SAFETY: `cur_swap_chain` is the live boxed GsSwapChain.
        return Some(unsafe { cur_swap_chain_target_fields(state) });
    }
    if state
        .live_textures
        .iter()
        .any(|&live| live.cast::<c_void>() == token)
    {
        // SAFETY: tokens in `live_textures` are live heap `Texture2d`s.
        return Some(unsafe { (*token.cast::<Texture2d>()).target_fields() });
    }
    None
}

/// C's `get_texture_resource` (`d3d11-subsystem.cpp.hpp:885-894`) for the
/// 2D-only slice: NULL -> NULL, otherwise the texture's COM resource. (The
/// oracle's 3D branch is unreachable until the 3D-texture slice lands.)
///
/// # Safety
/// `tex` is NULL or a live `gs_texture_t` handle from
/// `device_texture_create`.
unsafe fn get_texture_resource(tex: *mut gs_texture_t) -> *mut c_void {
    if tex.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: every non-NULL live handle in this slice is a heap
    // `Texture2d`.
    unsafe { (*tex.cast::<Texture2d>()).texture }
}

/// C's `gs_device::UnbindSamplerSlots` (`d3d11-subsystem.cpp.hpp:914-929`):
/// one `PSSetSamplers(start, count, NULLs)` call per contiguous run of the
/// 8-bit slot mask; unlike the SRV variant it does not clear
/// `cur_samplers`.
///
/// # Safety
/// `state` is live device state and `state.context` a live
/// `ID3D11DeviceContext`.
pub(crate) unsafe fn unbind_sampler_slots(state: &DeviceState, slot_mask: u32) {
    let context = state.context;
    if context.is_null() {
        return;
    }
    let null_samplers: [*const c_void; GS_MAX_TEXTURES] = [ptr::null(); GS_MAX_TEXTURES];
    pure::unbind_sampler_slots(slot_mask, |start, count| {
        // SAFETY: context is live and `null_samplers` has GS_MAX_TEXTURES
        // entries; PSSetSamplers reads only `count` entries.
        unsafe { ps_set_samplers(context, start, count, null_samplers.as_ptr()) };
    });
}

/// C's `gs_device::FlushOutputViews` (`d3d11-subsystem.cpp.hpp:1002-1029`):
/// resolves the bound target's RTV through [`target_fields`], unbinds any
/// SRV slots holding its resource, binds the OM render target and depth
/// stencil and clears `cur_framebuffer_invalidate`. A bound target without
/// an RTV logs the not-render-target error and returns without clearing
/// the invalidate flag.
///
/// # Safety
/// `state` is live device state; any bound target/zstencil token was
/// installed by this backend.
pub(crate) unsafe fn flush_output_views(state: &mut DeviceState) {
    if !state.core.cur_framebuffer_invalidate {
        return;
    }
    let mut rtv: *mut c_void = ptr::null_mut();
    let mut rtv_res: *mut c_void = ptr::null_mut();
    let cur_render_target = state.core.cur_render_target;
    if !cur_render_target.is_null() {
        // SAFETY: state is live and the bound token is registered.
        let Some(fields) = (unsafe { target_fields(state, cur_render_target) }) else {
            log_plain(d3d11::LOG_ERROR, pure::LOG_NOT_RENDER_TARGET);
            return;
        };
        // cur_render_side is 0 in this slice: the 2D targets expose one
        // RTV pair.
        rtv = if state.core.cur_framebuffer_srgb {
            fields.render_target_linear
        } else {
            fields.render_target
        };
        if rtv.is_null() {
            log_plain(d3d11::LOG_ERROR, pure::LOG_NOT_RENDER_TARGET);
            return;
        }
        rtv_res = fields.texture;
    }
    let cur_zstencil = state.core.cur_zstencil_buffer;
    // SAFETY: state is live; a non-NULL token is the active swap chain's
    // embedded zs or a live GsZStencil.
    let dsv = unsafe { zstencil_view(state, cur_zstencil) };
    let hazard_mask = state
        .core
        .pipeline_state
        .unbind_hazard_srvs_for_render_target(rtv_res.cast_const());
    if hazard_mask != 0 {
        // SAFETY: state is live and has a live context.
        unsafe { unbind_context_shader_resource_slots(state, hazard_mask) };
    }
    let context = state.context;
    if !context.is_null() {
        let views = [rtv.cast_const()];
        // SAFETY: context is live, `views` has one entry and `dsv` is NULL
        // or a live depth-stencil view.
        unsafe { om_set_render_targets(context, 1, views.as_ptr(), dsv) };
    }
    state
        .core
        .pipeline_state
        .set_bound_render_target(rtv_res.cast_const());
    state.core.cur_framebuffer_invalidate = false;
}

/// C's `device_load_texture_internal`
/// (`d3d11-subsystem.cpp.hpp:2003-2023`): validates the unit, flushes the
/// output views when the texture is the pending render target, records
/// the binding in the pipeline tracker and issues `PSSetShaderResources`.
///
/// # Safety
/// `device` is a live `device_create` handle; `tex` is NULL or a live
/// handle; `view` is NULL or its live SRV.
pub(crate) unsafe fn load_texture_internal(
    device: *mut gs_device_t,
    tex: *mut gs_texture_t,
    unit: c_int,
    view: *const c_void,
) {
    if unit < 0 || unit as usize >= GS_MAX_TEXTURES {
        return;
    }
    // SAFETY: tex is NULL or a live handle.
    let srv_res = unsafe { get_texture_resource(tex) };
    // SAFETY: device is live; scope the state borrow to the reads.
    let needs_flush = unsafe {
        let state = d3d11::state(device);
        !srv_res.is_null()
            && state
                .core
                .pipeline_state
                .is_resource_bound_as_render_target(srv_res.cast_const())
            && state.core.cur_framebuffer_invalidate
    };
    if needs_flush {
        // SAFETY: device is live; state borrow is scoped above.
        unsafe { flush_output_views(d3d11::state(device)) };
    }
    // SAFETY: device is live; scope the state borrow to the tracker call.
    let bound = unsafe {
        d3d11::state(device).core.pipeline_state.bind_texture(
            unit as usize,
            tex.cast::<c_void>(),
            view,
            srv_res.cast_const(),
        )
    };
    if !bound {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    let context = unsafe {
        let state = d3d11::state(device);
        state.core.cur_textures[unit as usize] = tex.cast::<c_void>();
        state.context
    };
    if !context.is_null() {
        // SAFETY: context is live and `view` is NULL or a live SRV.
        unsafe { ps_set_shader_resources(context, unit as u32, 1, &view) };
    }
}

/// The validated-copy plan's source/destination extents for a possibly
/// NULL texture token; NULL -> None so the pure validator reports the
/// oracle's NULL error before anything is dereferenced.
///
/// # Safety
/// `tex` is NULL or a live `Texture2d` handle.
unsafe fn texture_extent(tex: *mut gs_texture_t) -> Option<TextureExtent> {
    if tex.is_null() {
        return None;
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    Some(TextureExtent {
        texture_type: texture.texture_type,
        format: texture.format,
        width: texture.width,
        height: texture.height,
    })
}

/// C's `gs_device::CopyTex` (`d3d11-subsystem.cpp.hpp:2258-2291`): the
/// all-zero region is a whole-resource `CopyResource`, otherwise a
/// `CopySubresourceRegion` with the pure-built box. The oracle's
/// non-2D-source throw is unreachable here: both callers validate the
/// source through `textures_pure` first.
///
/// # Safety
/// `context` is NULL or a live `ID3D11DeviceContext`; `dst` is NULL or a
/// live resource; `src` is a live `gs_texture_t` handle.
#[allow(clippy::too_many_arguments, reason = "mirrors the C CopyTex signature")]
unsafe fn copy_tex(
    context: *mut c_void,
    dst: *mut c_void,
    dst_x: u32,
    dst_y: u32,
    src: *mut gs_texture_t,
    src_x: u32,
    src_y: u32,
    src_w: u32,
    src_h: u32,
) {
    // SAFETY: src is a live handle per the contract above.
    let src_texture = unsafe { &*src.cast::<Texture2d>() };
    let (whole, region) = pure::copy_box(
        dst_x,
        dst_y,
        src_x,
        src_y,
        src_w,
        src_h,
        src_texture.width,
        src_texture.height,
    );
    if whole {
        if !context.is_null() && !dst.is_null() && !src_texture.texture.is_null() {
            // SAFETY: context, dst and src_texture.texture are live.
            unsafe { copy_resource(context, dst, src_texture.texture) };
        }
    } else if !context.is_null() && !dst.is_null() && !src_texture.texture.is_null() {
        // SAFETY: context, dst and src_texture.texture are live; `region`
        // is a live box.
        unsafe {
            copy_subresource_region(context, dst, dst_x, dst_y, src_texture.texture, &region)
        };
    }
}

// --- Device texture and sampler exports -------------------------------------

/// C's `device_texture_create` (`d3d11-subsystem.cpp.hpp:1707-1723`):
/// NULL device returns NULL silently; a creation failure logs the
/// `HRError` catch string (plus `LogD3D11ErrorDetails`) and returns NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `data` is NULL or
/// points to one readable level plane per level. When `levels == 0` and
/// `data` is non-NULL the caller must supply
/// `pure::gs_get_total_levels(width, height, 1)` readable level planes (C
/// substitutes the total mip count); otherwise `levels` planes, which must
/// not exceed that total.
#[allow(clippy::too_many_arguments, reason = "mirrors the C export signature")]
pub(crate) unsafe fn device_texture_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    color_format: gs_color_format,
    levels: u32,
    data: *const *const u8,
    flags: u32,
) -> *mut gs_texture_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: per the contract above.
    let texture = match unsafe {
        Texture2d::create(device, width, height, color_format, levels, data, flags)
    } {
        Ok(texture) => texture,
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(pure::LOG_TEXTURE_CREATE_FAILED, &error, device) };
            return ptr::null_mut();
        }
    };
    let token = Box::into_raw(texture).cast::<gs_texture_t>();
    // SAFETY: device is live; scope the state borrow.
    unsafe { d3d11::state(device).live_textures.push(token) };
    token
}

/// C's `device_stagesurface_create` (`d3d11-subsystem.cpp.hpp:1776-1791`):
/// NULL device returns NULL silently; a creation failure logs the
/// `HRError` catch string (plus details) and returns NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_stagesurface_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    color_format: gs_color_format,
) -> *mut gs_stagesurf_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device is live per the contract above.
    match unsafe { StageSurface::create(device, width, height, color_format) } {
        Ok(surface) => Box::into_raw(surface).cast::<gs_stagesurf_t>(),
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(pure::LOG_STAGESURFACE_CREATE_FAILED, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `device_samplerstate_create` (`d3d11-subsystem.cpp.hpp:1793-1807`):
/// NULL device or NULL info returns NULL silently; a creation failure logs
/// the `HRError` catch string (plus details) and returns NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `info` is NULL or
/// points to a readable `gs_sampler_info`.
pub(crate) unsafe fn device_samplerstate_create(
    device: *mut gs_device_t,
    info: *const gs_sampler_info,
) -> *mut gs_samplerstate_t {
    if device.is_null() || info.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device and info are non-NULL per the checks above.
    match unsafe { SamplerState::create(device, info) } {
        Ok(sampler) => Box::into_raw(sampler).cast::<gs_samplerstate_t>(),
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(pure::LOG_SAMPLERSTATE_CREATE_FAILED, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `device_get_texture_type` (`d3d11-subsystem.cpp.hpp:1929-1932`):
/// NULL returns `GS_TEXTURE_2D` (the safe default; C dereferences).
///
/// # Safety
/// `texture` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn device_get_texture_type(texture: *const gs_texture_t) -> gs_texture_type {
    if texture.is_null() {
        return pure::GS_TEXTURE_2D;
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    unsafe { (*texture.cast::<Texture2d>()).texture_type }
}

/// C's `device_load_texture` (`d3d11-subsystem.cpp.hpp:2025-2036`): NULL
/// device is a no-op; a NULL texture unbinds the unit.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `tex` is NULL or a
/// live handle from `device_texture_create`.
pub(crate) unsafe fn device_load_texture(
    device: *mut gs_device_t,
    tex: *mut gs_texture_t,
    unit: c_int,
) {
    if device.is_null() {
        return;
    }
    let view: *const c_void = if tex.is_null() {
        ptr::null()
    } else {
        // SAFETY: non-NULL live handles are heap `Texture2d`s.
        unsafe { (*tex.cast::<Texture2d>()).shader_res.cast_const() }
    };
    // SAFETY: device is live; `tex` is NULL or live and `view` is NULL or
    // its SRV.
    unsafe { load_texture_internal(device, tex, unit, view) };
}

/// C's `device_load_texture_srgb` (`d3d11-subsystem.cpp.hpp:2034-2043`):
/// the same binding as `device_load_texture` but with the texture's linear
/// (sRGB) shader-resource view. A non-NULL token that is not a live texture
/// registered on `device` is ignored rather than dereferenced (the same
/// registry check the render-target token lookups use).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `tex` is NULL or a
/// live handle from `device_texture_create`.
pub(crate) unsafe fn device_load_texture_srgb(
    device: *mut gs_device_t,
    tex: *mut gs_texture_t,
    unit: c_int,
) {
    if device.is_null() {
        return;
    }
    let view: *const c_void = if tex.is_null() {
        ptr::null()
    } else {
        // SAFETY: device is live; scope the state borrow to the registry
        // check.
        let registered = unsafe { d3d11::state(device).live_textures.contains(&tex) };
        if !registered {
            return;
        }
        // The cast is 2D-only: C's `get_texture_resource` dispatches on
        // `texture_type`, and the 3D/cube texture slice (#7430) must add
        // that dispatch here (and in `device_load_texture`) before casting
        // a handle to `Texture2d`.
        // SAFETY: a registered token from `device_texture_create` is a
        // live heap `Texture2d`.
        unsafe { (*tex.cast::<Texture2d>()).shader_res_linear.cast_const() }
    };
    // SAFETY: device is live; `tex` is NULL or live and `view` is NULL or
    // its SRV.
    unsafe { load_texture_internal(device, tex, unit, view) };
}

/// C's `device_load_samplerstate`
/// (`d3d11-subsystem.cpp.hpp:2040-2059`): NULL device and out-of-range
/// units are no-ops; an unchanged slot returns early; otherwise stores the
/// handle in `cur_samplers` and records the desired hardware state.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `samplerstate` is
/// NULL or a live handle from `device_samplerstate_create`.
pub(crate) unsafe fn device_load_samplerstate(
    device: *mut gs_device_t,
    samplerstate: *mut gs_samplerstate_t,
    unit: c_int,
) {
    if device.is_null() || unit < 0 || unit as usize >= GS_MAX_TEXTURES {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.cur_samplers[unit as usize] == samplerstate {
            return;
        }
        let sampler = if samplerstate.is_null() {
            ptr::null_mut()
        } else {
            // SAFETY: non-NULL live handles are heap `SamplerState`s.
            (*samplerstate.cast::<SamplerState>()).state
        };
        state.cur_samplers[unit as usize] = samplerstate;
        state
            .core
            .pipeline_state
            .set_desired_sampler(unit as usize, sampler.cast_const());
    }
}

/// C's `device_load_default_samplerstate`
/// (`d3d11-subsystem.cpp.hpp:2133-2139`): a TODO no-op in the oracle.
pub(crate) unsafe fn device_load_default_samplerstate(
    device: *mut gs_device_t,
    b_3d: bool,
    unit: c_int,
) {
    let _ = (device, b_3d, unit);
}

/// C's `device_copy_texture` (`d3d11-subsystem.cpp.hpp:2354-2357`):
/// forwards as a whole-resource copy.
///
/// # Safety
/// See [`device_copy_texture_region`].
pub(crate) unsafe fn device_copy_texture(
    device: *mut gs_device_t,
    dst: *mut gs_texture_t,
    src: *mut gs_texture_t,
) {
    // SAFETY: per the caller's contract.
    unsafe { device_copy_texture_region(device, dst, 0, 0, src, 0, 0, 0, 0) };
}

/// C's `device_copy_texture_region` (`d3d11-subsystem.cpp.hpp:2307-2352`):
/// NULL device is a no-op; validation failures log the oracle's
/// `device_copy_texture (D3D11): %s` message and return; success copies
/// through [`copy_tex`]. Where C dereferences a NULL texture before
/// checking it, Rust validates the NULLs through `textures_pure` first.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `dst` and `src` are
/// NULL or live handles from `device_texture_create`.
#[allow(clippy::too_many_arguments, reason = "mirrors the C export signature")]
pub(crate) unsafe fn device_copy_texture_region(
    device: *mut gs_device_t,
    dst: *mut gs_texture_t,
    dst_x: u32,
    dst_y: u32,
    src: *mut gs_texture_t,
    src_x: u32,
    src_y: u32,
    src_w: u32,
    src_h: u32,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: dst/src are NULL or live handles.
    let dst_extent = unsafe { texture_extent(dst) };
    // SAFETY: src is NULL or a live handle.
    let src_extent = unsafe { texture_extent(src) };
    let plan = match pure::validate_copy_region(
        dst_extent, dst_x, dst_y, src_extent, src_x, src_y, src_w, src_h,
    ) {
        Ok(plan) => plan,
        Err(message) => {
            log_copy_error(message);
            return;
        }
    };
    // SAFETY: device is live; scope the reads. Validation passed, so dst
    // and src are non-NULL live handles.
    let (context, dst_texture) = unsafe {
        let state = d3d11::state(device);
        (state.context, (*dst.cast::<Texture2d>()).texture)
    };
    // SAFETY: context is live; dst_texture and src are live; `plan` passed
    // validation.
    unsafe {
        copy_tex(
            context,
            dst_texture,
            plan.dst_x,
            plan.dst_y,
            src,
            plan.src_x,
            plan.src_y,
            plan.copy_width,
            plan.copy_height,
        );
    }
}

/// C's `device_stage_texture` (`d3d11-subsystem.cpp.hpp:2359-2386`): NULL
/// device is a no-op; validation failures log the oracle's
/// `device_copy_texture (D3D11): %s` message and return; success copies
/// the whole texture into the staging surface through [`copy_tex`].
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `dst` is NULL or a
/// live handle from `device_stagesurface_create`; `src` is NULL or a live
/// handle from `device_texture_create`.
pub(crate) unsafe fn device_stage_texture(
    device: *mut gs_device_t,
    dst: *mut gs_stagesurf_t,
    src: *mut gs_texture_t,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: src is NULL or a live handle.
    let src_extent = unsafe { texture_extent(src) };
    let dst_extent = if dst.is_null() {
        None
    } else {
        // SAFETY: non-NULL live handles are heap `StageSurface`s.
        let surface = unsafe { &*dst.cast::<StageSurface>() };
        Some(StageExtent {
            format: surface.format,
            width: surface.width,
            height: surface.height,
        })
    };
    if let Err(message) = pure::stage_texture_validation(src_extent, dst_extent) {
        log_copy_error(message);
        return;
    }
    // SAFETY: device is live; scope the reads. Validation passed, so dst
    // and src are non-NULL live handles.
    let (context, dst_texture) = unsafe {
        let state = d3d11::state(device);
        (state.context, (*dst.cast::<StageSurface>()).texture)
    };
    // SAFETY: context is live; dst_texture and src are live.
    unsafe { copy_tex(context, dst_texture, 0, 0, src, 0, 0, 0, 0) };
}

// --- Device render-state, viewport and projection exports -------------------

/// C's `device_set_cull_mode` (`d3d11-subsystem.cpp.hpp:2564-2572`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_set_cull_mode(device: *mut gs_device_t, mode: gs_cull_mode) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.raster_state.set_cull_mode(mode) {
            state.raster_state_changed = true;
        }
    }
}

/// C's `device_get_cull_mode` (`d3d11-subsystem.cpp.hpp:2574-2577`): NULL
/// device returns `GS_BACK` (the safe default; C dereferences).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_get_cull_mode(device: *const gs_device_t) -> gs_cull_mode {
    if device.is_null() {
        return pure::GS_BACK;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe { d3d11::state(device.cast_mut()).raster_state.cull_mode }
}

/// C's `device_enable_blending` (`d3d11-subsystem.cpp.hpp:2579-2587`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_enable_blending(device: *mut gs_device_t, enable: bool) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.blend_state.set_enabled(enable) {
            state.blend_state_changed = true;
        }
    }
}

/// C's `device_enable_depth_test` (`d3d11-subsystem.cpp.hpp:2589-2597`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_enable_depth_test(device: *mut gs_device_t, enable: bool) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.zstencil_state.set_depth_test(enable) {
            state.zstencil_state_changed = true;
        }
    }
}

/// C's `device_enable_stencil_test` (`d3d11-subsystem.cpp.hpp:2599-2607`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_enable_stencil_test(device: *mut gs_device_t, enable: bool) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.zstencil_state.set_stencil_test(enable) {
            state.zstencil_state_changed = true;
        }
    }
}

/// C's `device_enable_stencil_write` (`d3d11-subsystem.cpp.hpp:2609-2617`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_enable_stencil_write(device: *mut gs_device_t, enable: bool) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.zstencil_state.set_stencil_write(enable) {
            state.zstencil_state_changed = true;
        }
    }
}

/// C's `device_enable_color` (`d3d11-subsystem.cpp.hpp:2619-2631`): a
/// change to any of the four channel enables stores all four and flags the
/// blend state changed.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_enable_color(
    device: *mut gs_device_t,
    red: bool,
    green: bool,
    blue: bool,
    alpha: bool,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.blend_state.set_color_enabled(red, green, blue, alpha) {
            state.blend_state_changed = true;
        }
    }
}

/// C's `device_depth_function` (`d3d11-subsystem.cpp.hpp:2672-2680`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_depth_function(device: *mut gs_device_t, test: gs_depth_test) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.zstencil_state.set_depth_function(test) {
            state.zstencil_state_changed = true;
        }
    }
}

/// C's `device_stencil_function` (`d3d11-subsystem.cpp.hpp:2692-2702`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_stencil_function(
    device: *mut gs_device_t,
    side: gs_stencil_side,
    test: gs_depth_test,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state.zstencil_state.set_stencil_function(side, test) {
            state.zstencil_state_changed = true;
        }
    }
}

/// C's `device_stencil_op` (`d3d11-subsystem.cpp.hpp:2717-2728`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_stencil_op(
    device: *mut gs_device_t,
    side: gs_stencil_side,
    fail: gs_stencil_op_type,
    zfail: gs_stencil_op_type,
    zpass: gs_stencil_op_type,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if state
            .zstencil_state
            .set_stencil_op(side, fail, zfail, zpass)
        {
            state.zstencil_state_changed = true;
        }
    }
}

/// C's `device_set_viewport` (`d3d11-subsystem.cpp.hpp:2730-2750`): issues
/// `RSSetViewports` and stores the rectangle for `device_get_viewport`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_set_viewport(
    device: *mut gs_device_t,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
) {
    if device.is_null() {
        return;
    }
    let viewport = pure::viewport_desc(x, y, width, height);
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if !state.context.is_null() {
            // SAFETY: context is live and `viewport` is a live descriptor.
            rs_set_viewports(state.context, &viewport);
        }
        state.viewport = pure::stored_viewport(x, y, width, height);
    }
}

/// C's `device_get_viewport` (`d3d11-subsystem.cpp.hpp:2752-2755`): NULL
/// device or NULL output leaves the output untouched (C dereferences).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `rect` is NULL or a
/// valid out pointer.
pub(crate) unsafe fn device_get_viewport(device: *const gs_device_t, rect: *mut gs_rect) {
    if device.is_null() || rect.is_null() {
        return;
    }
    // SAFETY: device is live and rect is a valid out pointer.
    unsafe {
        *rect = d3d11::state(device.cast_mut()).viewport;
    }
}

/// C's `device_set_scissor_rect` (`d3d11-subsystem.cpp.hpp:2757-2767`):
/// stores whether scissoring is enabled, issues `RSSetScissorRects` for a
/// non-NULL rect and flags the raster state changed unconditionally.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `rect` is NULL or
/// points to a readable `gs_rect`.
pub(crate) unsafe fn device_set_scissor_rect(device: *mut gs_device_t, rect: *const gs_rect) {
    if device.is_null() {
        return;
    }
    // SAFETY: rect is NULL or a readable struct per the contract above.
    let d3d_rect = unsafe { rect.as_ref() }.map(pure::scissor_rect);
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        state.raster_state.set_scissor(!rect.is_null());
        if let Some(d3d_rect) = d3d_rect
            && !state.context.is_null()
        {
            // SAFETY: context is live and `d3d_rect` is a live
            // descriptor.
            rs_set_scissor_rects(state.context, &d3d_rect);
        }
        // C sets `rasterStateChanged` unconditionally.
        state.raster_state_changed = true;
    }
}

/// C's `device_ortho` (`d3d11-subsystem.cpp.hpp:2769-2792`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[allow(clippy::too_many_arguments, reason = "mirrors the C export signature")]
pub(crate) unsafe fn device_ortho(
    device: *mut gs_device_t,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    znear: f32,
    zfar: f32,
) {
    if device.is_null() {
        return;
    }
    let matrix = pure::ortho(left, right, top, bottom, znear, zfar);
    // SAFETY: device is live; scope the state borrow.
    unsafe { d3d11::state(device).cur_proj_matrix = matrix };
}

/// C's `device_frustum` (`d3d11-subsystem.cpp.hpp:2794-2818`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[allow(clippy::too_many_arguments, reason = "mirrors the C export signature")]
pub(crate) unsafe fn device_frustum(
    device: *mut gs_device_t,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    znear: f32,
    zfar: f32,
) {
    if device.is_null() {
        return;
    }
    let matrix = pure::frustum(left, right, top, bottom, znear, zfar);
    // SAFETY: device is live; scope the state borrow.
    unsafe { d3d11::state(device).cur_proj_matrix = matrix };
}

/// C's `device_projection_push` (`d3d11-subsystem.cpp.hpp:2820-2825`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_projection_push(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        state.proj_stack.push(state.cur_proj_matrix);
    }
}

/// C's `device_projection_pop` (`d3d11-subsystem.cpp.hpp:2827-2836`): an
/// empty stack is a no-op.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_projection_pop(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if let Some(matrix) = state.proj_stack.pop() {
            state.cur_proj_matrix = matrix;
        }
    }
}

// --- Texture, stage-surface and sampler exports -----------------------------

/// C's `gs_texture_destroy` (`d3d11-subsystem.cpp.hpp:2854-2860`): NULL is
/// a no-op; otherwise unbind from the device, remove the live-token
/// registration and free the object (its COM references are released by
/// the heap object's destructor).
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create` that has
/// not been destroyed.
pub(crate) unsafe fn gs_texture_destroy(tex: *mut gs_texture_t) {
    if tex.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    let pointer = tex.cast::<Texture2d>();
    // SAFETY: the handle is live.
    let (device, resource) = unsafe { ((*pointer).device, (*pointer).texture) };
    if !device.is_null() {
        // SAFETY: device is live; `tex` and `resource` are this texture's
        // identity token and COM resource.
        unsafe { unbind_texture_from_device(device, tex.cast::<c_void>(), resource) };
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            let live = &mut d3d11::state(device).live_textures;
            if let Some(index) = live.iter().position(|&token| token == tex) {
                live.swap_remove(index);
            }
        }
    }
    // SAFETY: the boxed Texture2d is unbound and no longer referenced by
    // the device; Drop releases its COM references.
    drop(unsafe { Box::from_raw(pointer) });
}

/// C's `gs_texture_get_width` (`d3d11-subsystem.cpp.hpp:2862-2869`): 0 for
/// NULL or a non-2D texture.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn gs_texture_get_width(tex: *const gs_texture_t) -> u32 {
    if tex.is_null() {
        return 0;
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.texture_type != pure::GS_TEXTURE_2D {
        return 0;
    }
    texture.width
}

/// C's `gs_texture_get_height` (`d3d11-subsystem.cpp.hpp:2871-2878`): 0
/// for NULL or a non-2D texture.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn gs_texture_get_height(tex: *const gs_texture_t) -> u32 {
    if tex.is_null() {
        return 0;
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.texture_type != pure::GS_TEXTURE_2D {
        return 0;
    }
    texture.height
}

/// C's `gs_texture_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:2880-2887`): `GS_UNKNOWN` for NULL or a
/// non-2D texture.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn gs_texture_get_color_format(tex: *const gs_texture_t) -> gs_color_format {
    if tex.is_null() {
        return pure::GS_UNKNOWN;
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.texture_type != pure::GS_TEXTURE_2D {
        return pure::GS_UNKNOWN;
    }
    texture.format
}

/// C's `gs_texture_map` (`d3d11-subsystem.cpp.hpp:2889-2906`): maps
/// subresource 0 with `D3D11_MAP_WRITE_DISCARD` and writes the data
/// pointer and row pitch only on success. NULL handles/out-pointers
/// return false and leave the out-parameters untouched.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`; `ptr` and
/// `linesize` are NULL or valid out pointers.
pub(crate) unsafe fn gs_texture_map(
    tex: *mut gs_texture_t,
    ptr_out: *mut *mut u8,
    linesize: *mut u32,
) -> bool {
    if tex.is_null() || ptr_out.is_null() || linesize.is_null() {
        return false;
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.texture_type != pure::GS_TEXTURE_2D
        || texture.device.is_null()
        || texture.texture.is_null()
    {
        return false;
    }
    // SAFETY: texture.device is the live device that created this texture.
    let context = unsafe { d3d11::state(texture.device).context };
    if context.is_null() {
        return false;
    }
    let mut mapped = pure::D3d11MappedSubresource {
        data: ptr::null_mut(),
        row_pitch: 0,
        depth_pitch: 0,
    };
    // SAFETY: context and the texture resource are live; subresource 0
    // exists.
    let hr = unsafe {
        map_resource(
            context,
            texture.texture,
            0,
            pure::D3D11_MAP_WRITE_DISCARD,
            0,
            &mut mapped,
        )
    };
    if hr < 0 {
        return false;
    }
    // SAFETY: the out pointers are non-NULL per the checks above.
    unsafe {
        *ptr_out = mapped.data.cast::<u8>();
        *linesize = mapped.row_pitch;
    }
    true
}

/// C's `gs_texture_unmap` (`d3d11-subsystem.cpp.hpp:2908-2914`): NULL or
/// non-2D handles are no-ops.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn gs_texture_unmap(tex: *mut gs_texture_t) {
    if tex.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.texture_type != pure::GS_TEXTURE_2D
        || texture.device.is_null()
        || texture.texture.is_null()
    {
        return;
    }
    // SAFETY: texture.device is the live device that created this texture.
    let context = unsafe { d3d11::state(texture.device).context };
    if context.is_null() {
        return;
    }
    // SAFETY: context and the texture resource are live.
    unsafe { unmap_resource(context, texture.texture, 0) };
}

/// C's `gs_texture_get_obj` (`d3d11-subsystem.cpp.hpp:2916-2927`): the
/// underlying `ID3D11Texture2D*`, or NULL for NULL / non-2D handles.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn gs_texture_get_obj(tex: *const gs_texture_t) -> *mut c_void {
    if tex.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: non-NULL live handles are heap `Texture2d`s.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.texture_type != pure::GS_TEXTURE_2D {
        return ptr::null_mut();
    }
    texture.texture
}

/// C's `gs_stagesurface_destroy` (`d3d11-subsystem.cpp.hpp:2994-2997`):
/// NULL is a no-op; otherwise release the staging texture and free the
/// object.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`
/// that has not been destroyed.
pub(crate) unsafe fn gs_stagesurface_destroy(stagesurf: *mut gs_stagesurf_t) {
    if stagesurf.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `StageSurface`s; Drop
    // releases the staging texture.
    drop(unsafe { Box::from_raw(stagesurf.cast::<StageSurface>()) });
}

/// C's `gs_stagesurface_get_width`
/// (`d3d11-subsystem.cpp.hpp:2999-3002`): 0 for NULL.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`.
pub(crate) unsafe fn gs_stagesurface_get_width(stagesurf: *const gs_stagesurf_t) -> u32 {
    if stagesurf.is_null() {
        return 0;
    }
    // SAFETY: non-NULL live handles are heap `StageSurface`s.
    unsafe { (*stagesurf.cast::<StageSurface>()).width }
}

/// C's `gs_stagesurface_get_height`
/// (`d3d11-subsystem.cpp.hpp:3004-3007`): 0 for NULL.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`.
pub(crate) unsafe fn gs_stagesurface_get_height(stagesurf: *const gs_stagesurf_t) -> u32 {
    if stagesurf.is_null() {
        return 0;
    }
    // SAFETY: non-NULL live handles are heap `StageSurface`s.
    unsafe { (*stagesurf.cast::<StageSurface>()).height }
}

/// C's `gs_stagesurface_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:3009-3012`): `GS_UNKNOWN` for NULL.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`.
pub(crate) unsafe fn gs_stagesurface_get_color_format(
    stagesurf: *const gs_stagesurf_t,
) -> gs_color_format {
    if stagesurf.is_null() {
        return pure::GS_UNKNOWN;
    }
    // SAFETY: non-NULL live handles are heap `StageSurface`s.
    unsafe { (*stagesurf.cast::<StageSurface>()).format }
}

/// C's `gs_stagesurface_map` (`d3d11-subsystem.cpp.hpp:3014-3025`): maps
/// subresource 0 with `D3D11_MAP_READ` and writes the data pointer and row
/// pitch only on success. NULL handles/out-pointers return false and
/// leave the out-parameters untouched.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`;
/// `data` and `linesize` are NULL or valid out pointers.
pub(crate) unsafe fn gs_stagesurface_map(
    stagesurf: *mut gs_stagesurf_t,
    data: *mut *mut u8,
    linesize: *mut u32,
) -> bool {
    if stagesurf.is_null() || data.is_null() || linesize.is_null() {
        return false;
    }
    // SAFETY: non-NULL live handles are heap `StageSurface`s.
    let surface = unsafe { &*stagesurf.cast::<StageSurface>() };
    if surface.device.is_null() || surface.texture.is_null() {
        return false;
    }
    // SAFETY: surface.device is the live device that created this surface.
    let context = unsafe { d3d11::state(surface.device).context };
    if context.is_null() {
        return false;
    }
    let mut mapped = pure::D3d11MappedSubresource {
        data: ptr::null_mut(),
        row_pitch: 0,
        depth_pitch: 0,
    };
    // SAFETY: context and the staging texture resource are live;
    // subresource 0 exists.
    let hr = unsafe {
        map_resource(
            context,
            surface.texture,
            0,
            pure::D3D11_MAP_READ,
            0,
            &mut mapped,
        )
    };
    if hr < 0 {
        return false;
    }
    // SAFETY: the out pointers are non-NULL per the checks above.
    unsafe {
        *data = mapped.data.cast::<u8>();
        *linesize = mapped.row_pitch;
    }
    true
}

/// C's `gs_stagesurface_unmap` (`d3d11-subsystem.cpp.hpp:3046-3049`): NULL
/// is a no-op.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`.
pub(crate) unsafe fn gs_stagesurface_unmap(stagesurf: *mut gs_stagesurf_t) {
    if stagesurf.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `StageSurface`s.
    let surface = unsafe { &*stagesurf.cast::<StageSurface>() };
    if surface.device.is_null() || surface.texture.is_null() {
        return;
    }
    // SAFETY: surface.device is the live device that created this surface.
    let context = unsafe { d3d11::state(surface.device).context };
    if context.is_null() {
        return;
    }
    // SAFETY: context and the staging texture resource are live.
    unsafe { unmap_resource(context, surface.texture, 0) };
}

/// C's `gs_samplerstate_destroy` (`d3d11-subsystem.cpp.hpp:3073-3093`):
/// NULL is a no-op; clears matching `cur_samplers` slots, invalidates the
/// sampler in the pipeline tracker (unbinding any bound slots) and frees
/// the object.
///
/// # Safety
/// `samplerstate` is NULL or a live handle from
/// `device_samplerstate_create` that has not been destroyed.
pub(crate) unsafe fn gs_samplerstate_destroy(samplerstate: *mut gs_samplerstate_t) {
    if samplerstate.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `SamplerState`s.
    let pointer = samplerstate.cast::<SamplerState>();
    // SAFETY: the handle is live.
    let (device, sampler_state) = unsafe { ((*pointer).device, (*pointer).state) };
    if !device.is_null() {
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            let state = d3d11::state(device);
            for slot in &mut state.cur_samplers {
                if *slot == samplerstate {
                    *slot = ptr::null_mut();
                }
            }
            let unbound_mask = state
                .core
                .pipeline_state
                .invalidate_sampler(sampler_state.cast_const());
            if unbound_mask != 0 {
                unbind_sampler_slots(state, unbound_mask);
            }
        }
    }
    // SAFETY: the boxed sampler state is no longer referenced by the
    // device; Drop releases its COM reference.
    drop(unsafe { Box::from_raw(pointer) });
}
