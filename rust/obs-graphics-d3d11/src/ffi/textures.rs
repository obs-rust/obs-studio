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
use std::sync::{LazyLock, Mutex};

use super::d3d11::{self, DeviceState};
use super::dxgi;
use super::exports::{
    gs_color_format, gs_cull_mode, gs_depth_test, gs_device_t, gs_rect, gs_sampler_info,
    gs_samplerstate_t, gs_stagesurf_t, gs_stencil_op_type, gs_stencil_side, gs_texture_t,
    gs_texture_type,
};
use super::extras_pure as textures_extras;
use super::swapchain::{
    IID_ID3D11_TEXTURE2D, add_ref, com_method, cur_swap_chain_target_fields, log_catch_error,
    log_plain, om_set_render_targets, ps_set_shader_resources,
    unbind_context_shader_resource_slots, unbind_texture_from_device, zstencil_view,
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
/// `ID3D11Device::OpenSharedResource` (after slot 23's sampler state and
/// the four surrounding context/state creation entries).
pub(crate) const SLOT_OPEN_SHARED_RESOURCE: usize = 28;
/// `ID3D11Resource::SetEvictionPriority` (`ID3D11DeviceChild` ends at slot 6).
const SLOT_SET_EVICTION_PRIORITY: usize = 8;
/// `ID3D11Device1::OpenSharedResource1` (`d3d11_1.h`).
pub(crate) const SLOT_OPEN_SHARED_RESOURCE1: usize = 48;
/// `ID3D11Texture2D::GetDesc` (`ID3D11Resource` ends at slot 9).
const SLOT_GET_DESC: usize = 10;
/// `IDXGISurface1::GetDC` (`IDXGISurface` ends at slot 10).
const SLOT_GET_DC: usize = 11;
/// `IDXGISurface1::ReleaseDC`.
const SLOT_RELEASE_DC: usize = 12;
/// `IDXGIKeyedMutex::ReleaseSync`.
const SLOT_RELEASE_SYNC: usize = 9;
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
pub(crate) const IID_IDXGI_RESOURCE: dxgi::Guid = dxgi::Guid {
    data1: 0x035f_3ab4,
    data2: 0x482e,
    data3: 0x4e50,
    data4: [0xb4, 0x1f, 0x8a, 0x7f, 0x8b, 0xd8, 0x96, 0x0b],
};

/// `IID_IDXGIKeyedMutex`: 9d8e1289-d7b3-465f-8126-250e349af85d (`dxgi.h`).
pub(crate) const IID_IDXGI_KEYED_MUTEX: dxgi::Guid = dxgi::Guid {
    data1: 0x9d8e_1289,
    data2: 0xd7b3,
    data3: 0x465f,
    data4: [0x81, 0x26, 0x25, 0x0e, 0x34, 0x9a, 0xf8, 0x5d],
};

/// `IID_IDXGISurface1`: 4ae63092-6327-4c1b-80ae-bfe12ea32b86 (`dxgi.h`).
const IID_IDXGISURFACE1: dxgi::Guid = dxgi::Guid {
    data1: 0x4ae6_3092,
    data2: 0x6327,
    data3: 0x4c1b,
    data4: [0x80, 0xae, 0xbf, 0xe1, 0x2e, 0xa3, 0x2b, 0x86],
};

/// Live `gs_texture_t` tokens for the device-free exports: a foreign or
/// already-destroyed token is rejected before dereferencing it.
static LIVE_TEXTURE_TOKENS: LazyLock<Mutex<Vec<usize>>> = LazyLock::new(|| Mutex::new(Vec::new()));

pub(crate) fn register_live_token(token: *const gs_texture_t) {
    let mut live = LIVE_TEXTURE_TOKENS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    live.push(token as usize);
}

pub(crate) fn unregister_live_token(token: *const gs_texture_t) {
    let mut live = LIVE_TEXTURE_TOKENS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(index) = live.iter().position(|&entry| entry == token as usize) {
        live.swap_remove(index);
    }
}

pub(crate) fn is_live_texture_token(token: *const gs_texture_t) -> bool {
    if token.is_null() {
        return false;
    }
    LIVE_TEXTURE_TOKENS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .contains(&(token as usize))
}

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
pub(crate) unsafe fn create_shader_resource_view(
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

/// `ID3D11Device::OpenSharedResource` (slot 28): opens a shared handle as
/// the interface named by `iid` (`ID3D11Texture2D` / `ID3D11Texture3D`).
///
/// # Safety
/// `device` is a live `ID3D11Device`, `iid` a live GUID and `out` a live
/// out pointer.
pub(crate) unsafe fn open_shared_resource(
    device: *mut c_void,
    handle: u32,
    iid: &dxgi::Guid,
    out: *mut *mut c_void,
) -> i32 {
    type OpenSharedResource = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const dxgi::Guid,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let open: OpenSharedResource = unsafe { com_method(device, SLOT_OPEN_SHARED_RESOURCE) };
    // SAFETY: the caller's guarantees.
    unsafe { open(device, handle as usize as *mut c_void, iid, out) }
}

/// Validates a `Create*` result: a failing HRESULT or a success HRESULT
/// with a NULL out-pointer is an error (the latter would otherwise leak a
/// NULL view into the object or reach `add_ref(NULL)`). Any stray out
/// reference returned alongside a failing HRESULT is released here.
///
/// # Safety
/// `object` is NULL or a live COM reference handed out by the same
/// `Create*` call that returned `hr`.
pub(crate) unsafe fn check_create_hr(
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
pub(crate) unsafe fn set_eviction_priority(resource: *mut c_void, priority: u32) {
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
pub(crate) unsafe fn get_shared_handle(resource: *mut c_void, handle: *mut *mut c_void) -> i32 {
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
pub(crate) unsafe fn acquire_sync(mutex: *mut c_void, key: u64, milliseconds: u32) -> i32 {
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
pub(crate) unsafe fn query_interface_hr(
    object: *mut c_void,
    iid: &dxgi::Guid,
) -> Result<*mut c_void, i32> {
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
pub(crate) fn log_warning_hr(format: &'static CStr, hr: i32) {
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
pub(crate) unsafe fn d3d_device(device: *mut gs_device_t) -> *mut c_void {
    // SAFETY: per the contract above.
    unsafe { d3d11::state(device).device }
}

/// C's `gs_texture` base (`d3d11-subsystem.hpp:366-368, 465-468`): the
/// device back-pointer and the texture type. Every heap texture starts with
/// this layout, so a `gs_texture_t` token's type is readable without
/// knowing whether it names a [`Texture2d`] or a `Texture3d`.
#[repr(C)]
struct TextureHeader {
    device: *mut gs_device_t,
    texture_type: gs_texture_type,
}

/// The `gs_texture` type behind a live `gs_texture_t` token.
///
/// # Safety
/// `tex` is a live handle from `device_texture_create`,
/// `device_cubetexture_create` or `device_voltexture_create`.
pub(crate) unsafe fn texture_type_of(tex: *const gs_texture_t) -> gs_texture_type {
    // SAFETY: per the contract above.
    unsafe { (*tex.cast::<TextureHeader>()).texture_type }
}

/// The type of `tex` when it is registered in `state.live_textures`, else
/// `None`. Callers use this to reject foreign tokens before dereferencing
/// them (C dereferences every handle).
pub(crate) fn live_texture_type(
    state: &DeviceState,
    tex: *const gs_texture_t,
) -> Option<gs_texture_type> {
    if tex.is_null()
        || !state
            .live_textures
            .iter()
            .any(|&live| live.cast::<c_void>() == tex.cast_mut().cast::<c_void>())
    {
        return None;
    }
    // SAFETY: `tex` is registered in `live_textures`, so it is a live
    // `Texture2d`/`Texture3d` whose header `texture_type_of` reads.
    Some(unsafe { texture_type_of(tex) })
}

/// The heap object behind a `gs_texture_t` handle from
/// `device_texture_create` or `device_cubetexture_create`: C's
/// `gs_texture_2d` (`d3d11-subsystem.hpp:465-562`). A cube is the same
/// object with `texture_type == GS_TEXTURE_CUBE`, six faces and
/// `render_target[0..6]`.
#[repr(C)]
pub(crate) struct Texture2d {
    device: *mut gs_device_t,
    /// C's `gs_texture::type`: `GS_TEXTURE_2D` or `GS_TEXTURE_CUBE`.
    texture_type: gs_texture_type,
    width: u32,
    height: u32,
    format: gs_color_format,
    dxgi_format_view: i32,
    dxgi_format_view_linear: i32,
    texture: *mut c_void,
    /// C's `gdiSurface` (`d3d11-subsystem.hpp:502`): the `IDXGISurface1`
    /// queried for a GDI-compatible texture, released with the rest.
    gdi_surface: *mut c_void,
    shader_res: *mut c_void,
    shader_res_linear: *mut c_void,
    /// C's `renderTarget[6]` / `renderTargetLinear[6]`; a 2D texture uses
    /// index 0 only.
    render_target: [*mut c_void; pure::MAX_RENDER_TARGETS],
    render_target_linear: [*mut c_void; pure::MAX_RENDER_TARGETS],
    levels: u32,
    flags: u32,
    dxgi_format_resource: i32,
    is_render_target: bool,
    is_dynamic: bool,
    is_shared: bool,
    /// C's `isGDICompatible` (`d3d11-subsystem.hpp:485`).
    is_gdi_compatible: bool,
    /// C's `twoPlane` (`d3d11-subsystem.hpp:490`): the Y plane of a
    /// NV12/P010 pair.
    two_plane: bool,
    /// C's `chroma` (`d3d11-subsystem.hpp:491`): the UV plane, whose
    /// resource is the Y plane's.
    chroma: bool,
    /// C's `pairedTexture` (`d3d11-subsystem.hpp:492`): the other plane of
    /// a NV12/P010 pair.
    paired_texture: *mut Texture2d,
    gen_mipmaps: bool,
    shared_handle: u32,
    acquired: bool,
    /// C's `td` (`d3d11-subsystem.hpp:493-494`): retained so `Rebuild` can
    /// recreate the resource without the caller.
    td: pure::D3d11Texture2DDesc,
    /// C's `viewDesc` / `viewDescLinear`, retained for `Rebuild`.
    view_desc: pure::D3d11ShaderResourceViewDesc,
    view_desc_linear: pure::D3d11ShaderResourceViewDesc,
    /// C's `data` (`d3d11-subsystem.hpp:521`): one backup plane per level,
    /// face-major for a cube (`face * actual_levels + level`); an empty
    /// plane means C's `BackupTexture` stopped at a NULL caller plane.
    data: Vec<Vec<u8>>,
}

impl Texture2d {
    pub(crate) fn resource(&self) -> *mut c_void {
        self.texture
    }
}
impl Drop for Texture2d {
    fn drop(&mut self) {
        self.release();
    }
}

impl Texture2d {
    /// C's `type == GS_TEXTURE_CUBE` test.
    fn is_cube(&self) -> bool {
        self.texture_type == pure::GS_TEXTURE_CUBE
    }

    /// C's `renderTarget[6]` use: six faces for a cube, one slot otherwise.
    fn render_target_slots(&self) -> usize {
        if self.is_cube() { pure::CUBE_SIDES } else { 1 }
    }

    /// C's `gs_texture_2d` destructor (`d3d11-subsystem.hpp:539-551`):
    /// release every COM child once and NULL the fields so a `Rebuild` can
    /// replace them. Aliased view pairs hold two COM references (one per
    /// field), so this balances exactly.
    pub(crate) fn release(&mut self) {
        for reference in [
            self.gdi_surface,
            self.shader_res_linear,
            self.shader_res,
            self.texture,
        ] {
            if !reference.is_null() {
                // SAFETY: the field owns one COM reference.
                unsafe { dxgi::release(reference) };
            }
        }
        for reference in self
            .render_target_linear
            .iter()
            .chain(self.render_target.iter())
            .copied()
        {
            if !reference.is_null() {
                // SAFETY: the field owns one COM reference.
                unsafe { dxgi::release(reference) };
            }
        }
        self.gdi_surface = ptr::null_mut();
        self.shader_res_linear = ptr::null_mut();
        self.shader_res = ptr::null_mut();
        self.texture = ptr::null_mut();
        self.render_target = [ptr::null_mut(); pure::MAX_RENDER_TARGETS];
        self.render_target_linear = [ptr::null_mut(); pure::MAX_RENDER_TARGETS];
    }

    /// The scalar view shape shared with the swap chain's embedded target
    /// (`swapchain_pure::TargetFields`) for cube side / 2D slot `side`.
    /// `None` for a 2D target on a non-zero side or a cube side past the
    /// sixth, which the caller reports as the not-render-target error.
    fn target_fields_at(&self, side: usize) -> Option<TargetFields> {
        if self.is_cube() {
            if side >= pure::CUBE_SIDES {
                return None;
            }
        } else if side != 0 {
            return None;
        }
        Some(TargetFields {
            texture: self.texture,
            render_target: self.render_target[side],
            render_target_linear: self.render_target_linear[side],
            width: self.width,
            height: self.height,
            format: self.format,
            dxgi_format_view: self.dxgi_format_view,
            dxgi_format_view_linear: self.dxgi_format_view_linear,
        })
    }

    /// C's `InitSRD` + `BackupTexture` (`d3d11-texture2d.cpp.hpp:20-82`):
    /// copies the caller's level planes into owned backup buffers and builds
    /// the `D3D11_SUBRESOURCE_DATA` array for the synchronous
    /// `CreateTexture2D` call. The pitch/size table is computed in `u64` with
    /// checked multiplication; a rejection, a level whose backup cannot cover
    /// `row_pitch * level_height`, or a zero-length level fails/zeroes safely
    /// before any buffer is handed to D3D11. C's `levels == 0` UB (it reads
    /// `actual_levels * faces` planes out of a `levels * faces` vector) is
    /// given the safe result the issue specifies: every face is backed up
    /// with `actual_levels` planes, stopping at the first NULL per face, and
    /// the missing entries pass a NULL `pSysMem`.
    ///
    /// # Safety
    /// `data` points to one readable level plane per selected level and face
    /// (six face-major runs for a cube): `levels` planes, or
    /// `pure::gs_get_total_levels(width, height, 1)` when `levels` is zero.
    unsafe fn build_initial_data(
        texture_type: gs_texture_type,
        width: u32,
        height: u32,
        color_format: gs_color_format,
        levels: u32,
        data: *const *const u8,
    ) -> Result<(Vec<Vec<u8>>, Vec<pure::D3d11SubresourceData>), HRError> {
        let is_cube = texture_type == pure::GS_TEXTURE_CUBE;
        let faces = if is_cube { pure::CUBE_SIDES } else { 1 };
        let actual_levels = if levels == 0 {
            pure::gs_get_total_levels(width, height, 1)
        } else {
            levels
        };
        let Some(sizes) = pure::backup_level_sizes(width, height, color_format, actual_levels)
        else {
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, E_INVALIDARG));
        };
        let pitches: Vec<(u32, u32)> = if is_cube {
            pure::cube_srd_pitches(
                width,
                height,
                pure::gs_get_format_bpp(color_format),
                actual_levels,
            )
            .into_iter()
            .map(|pitch| (pitch.row, pitch.slice))
            .collect()
        } else {
            let Some(pitches) = pure::srd_pitches(width, height, color_format, actual_levels)
            else {
                return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, E_INVALIDARG));
            };
            pitches
        };
        for face in 0..faces {
            let face_pitches = &pitches[face * sizes.len()..(face + 1) * sizes.len()];
            if !pure::pitches_covered_by_backups(face_pitches, &sizes, height) {
                return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, E_INVALIDARG));
            }
        }
        let mut backups: Vec<Vec<u8>> = Vec::with_capacity(faces * sizes.len());
        let mut srds: Vec<pure::D3d11SubresourceData> = Vec::with_capacity(faces * sizes.len());
        for face in 0..faces {
            // C's BackupTexture breaks out of the levels loop at the first
            // NULL plane of a face; the next face starts reading again.
            let mut stopped = false;
            for (level, (&size, &(row_pitch, slice_pitch))) in sizes
                .iter()
                .zip(pitches[face * sizes.len()..(face + 1) * sizes.len()].iter())
                .enumerate()
            {
                let plane = if stopped {
                    ptr::null()
                } else {
                    // SAFETY: the caller guarantees one entry per level and
                    // face.
                    unsafe { *data.add(face * sizes.len() + level) }
                };
                if plane.is_null() {
                    stopped = true;
                    backups.push(Vec::new());
                    srds.push(pure::D3d11SubresourceData {
                        sys_mem: ptr::null(),
                        sys_mem_pitch: row_pitch,
                        sys_mem_slice_pitch: slice_pitch,
                    });
                    continue;
                }
                // The backup length was checked above to cover
                // `row_pitch * level_height`; a zero-length level keeps a
                // NULL `pSysMem` instead of a dangling empty-Vec pointer.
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
        }
        Ok((backups, srds))
    }

    /// C's `InitTexture` (`d3d11-texture2d.cpp.hpp:100-178`): builds the
    /// retained backups and `td`, creates the COM texture and runs the
    /// shared-texture path.
    ///
    /// # Safety
    /// `self.device` is a live `device_create` handle; `data` is NULL or
    /// points to one readable level plane per selected level and face.
    unsafe fn init_texture(&mut self, data: *const *const u8) -> Result<(), HRError> {
        let (backups, srds) = if data.is_null() {
            (Vec::new(), Vec::new())
        } else {
            // SAFETY: per the contract above.
            unsafe {
                Self::build_initial_data(
                    self.texture_type,
                    self.width,
                    self.height,
                    self.format,
                    self.levels,
                    data,
                )?
            }
        };
        // D3D11 rejects a non-NULL `pInitialData` carrying a NULL
        // `pSysMem` entry (E_INVALIDARG), so an all-NULL plane array has
        // nothing to upload: pass NULL initial data and leave the texture
        // uninitialized (C's `levels == 0` + data walk is UB here).
        let initial_data: *const pure::D3d11SubresourceData =
            if srds.is_empty() || srds.iter().all(|srd| srd.sys_mem.is_null()) {
                ptr::null()
            } else {
                srds.as_ptr()
            };
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(self.device) };
        if d3d_device.is_null() {
            // A failed rebuild leaves the device torn down; report the
            // creation failure instead of calling CreateTexture2D on NULL
            // (C's bcrash would have aborted the host).
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, 0));
        }
        let mut com_texture: *mut c_void = ptr::null_mut();
        // SAFETY: the descriptor and subresource array are live for the
        // call and `com_texture` is a valid out pointer.
        let hr = unsafe { create_texture_2d(d3d_device, &self.td, initial_data, &mut com_texture) };
        self.texture = unsafe { check_create_hr(hr, com_texture, pure::ERR_CREATE_2D_TEXTURE)? };
        // The backups outlive the COM call (their buffers are the SRD
        // planes) and are retained for Rebuild; moving the outer Vec does
        // not move the inner buffers.
        self.data = backups;

        // Shared path (`t2d:150-177`).
        if self.is_shared {
            // SAFETY: the texture was just created live.
            unsafe { set_eviction_priority(self.texture, pure::D3D11_RESOURCE_PRIORITY_MAXIMUM) };
            // SAFETY: the texture is a live COM object.
            match unsafe { query_interface_hr(self.texture, &IID_IDXGI_RESOURCE) } {
                Err(hr) => log_warning_hr(pure::LOG_QUERY_INTERFACE_FAILED, hr),
                Ok(dxgi_resource) => {
                    let mut handle: *mut c_void = ptr::null_mut();
                    // SAFETY: dxgi_resource is a live IDXGIResource.
                    let hr = unsafe { get_shared_handle(dxgi_resource, &mut handle) };
                    if hr < 0 {
                        log_warning_hr(pure::LOG_GET_SHARED_HANDLE_FAILED, hr);
                    } else {
                        self.shared_handle = handle as usize as u32;
                    }
                    let result = if self.flags & pure::GS_SHARED_KM_TEX != 0 {
                        // SAFETY: the texture is a live COM object.
                        match unsafe { query_interface_hr(self.texture, &IID_IDXGI_KEYED_MUTEX) } {
                            Err(hr) => Err(HRError::new(pure::ERR_QUERY_KEYED_MUTEX, hr)),
                            Ok(mutex) => {
                                // SAFETY: mutex is a live IDXGIKeyedMutex; the
                                // oracle ignores AcquireSync's result.
                                let _ = unsafe { acquire_sync(mutex, 0, pure::INFINITE) };
                                self.acquired = true;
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
        Ok(())
    }

    /// C's `InitResourceView` (`d3d11-texture2d.cpp.hpp:180-212`).
    ///
    /// # Safety
    /// `d3d_device` is the live `ID3D11Device` that created `self.texture`.
    unsafe fn init_resource_view(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        let mut shader_res: *mut c_void = ptr::null_mut();
        // SAFETY: the texture is live and `shader_res` is a valid out
        // pointer.
        let hr = unsafe {
            create_shader_resource_view(d3d_device, self.texture, &self.view_desc, &mut shader_res)
        };
        let shader_res = unsafe { check_create_hr(hr, shader_res, pure::ERR_CREATE_SRV)? };
        self.shader_res = shader_res;
        if self.view_desc.format == self.view_desc_linear.format {
            // SAFETY: the alias keeps an extra COM reference per field.
            unsafe { add_ref(shader_res) };
            self.shader_res_linear = shader_res;
        } else {
            let mut shader_res_linear: *mut c_void = ptr::null_mut();
            // SAFETY: the texture is live and `shader_res_linear` is a
            // valid out pointer.
            let hr = unsafe {
                create_shader_resource_view(
                    d3d_device,
                    self.texture,
                    &self.view_desc_linear,
                    &mut shader_res_linear,
                )
            };
            self.shader_res_linear =
                unsafe { check_create_hr(hr, shader_res_linear, pure::ERR_CREATE_LINEAR_SRV)? };
        }
        Ok(())
    }

    /// C's `InitRenderTargets` (`d3d11-texture2d.cpp.hpp:214-261`): one RTV
    /// pair per 2D slot or cube face. The cube loop builds a fresh
    /// description per face and format, so the oracle's mutated-`rtv.Format`
    /// bug (faces 1-5 get the linear format) is not reproduced.
    ///
    /// # Safety
    /// `d3d_device` is the live `ID3D11Device` that created `self.texture`.
    unsafe fn init_render_targets(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        let is_cube = self.is_cube();
        for face in 0..self.render_target_slots() {
            let (desc, linear_desc, error, linear_error) = if is_cube {
                (
                    pure::cube_rtv_desc(self.dxgi_format_view, face),
                    pure::cube_rtv_desc(self.dxgi_format_view_linear, face),
                    pure::ERR_CREATE_CUBE_RTV,
                    pure::ERR_CREATE_LINEAR_CUBE_RTV,
                )
            } else {
                (
                    pure::rtv_desc(self.dxgi_format_view),
                    pure::rtv_desc(self.dxgi_format_view_linear),
                    pure::ERR_CREATE_RTV,
                    pure::ERR_CREATE_LINEAR_RTV,
                )
            };
            let mut render_target: *mut c_void = ptr::null_mut();
            // SAFETY: the texture is live and `render_target` is a valid
            // out pointer.
            let hr = unsafe {
                create_render_target_view(d3d_device, self.texture, &desc, &mut render_target)
            };
            let render_target = unsafe { check_create_hr(hr, render_target, error)? };
            self.render_target[face] = render_target;
            if self.dxgi_format_view == self.dxgi_format_view_linear {
                // SAFETY: the alias keeps an extra COM reference per field.
                unsafe { add_ref(render_target) };
                self.render_target_linear[face] = render_target;
            } else {
                let mut render_target_linear: *mut c_void = ptr::null_mut();
                // SAFETY: the texture is live and `render_target_linear`
                // is a valid out pointer.
                let hr = unsafe {
                    create_render_target_view(
                        d3d_device,
                        self.texture,
                        &linear_desc,
                        &mut render_target_linear,
                    )
                };
                self.render_target_linear[face] =
                    unsafe { check_create_hr(hr, render_target_linear, linear_error)? };
            }
        }
        Ok(())
    }

    /// C's `gs_texture_2d` constructor
    /// (`d3d11-texture2d.cpp.hpp:263-289`): fields and flags, `InitTexture`,
    /// `InitResourceView`, `InitRenderTargets`. A `Box<Self>` is built before
    /// any COM call so an early error drops it and [`Drop`] releases
    /// everything already created.
    ///
    /// # Safety
    /// `device` is a live `device_create` handle; `data` is NULL or points
    /// to one readable level plane per level and face. When `levels == 0`
    /// and `data` is non-NULL the caller must supply
    /// `pure::gs_get_total_levels(width, height, 1)` readable level planes
    /// per face; otherwise `levels` planes, which must not exceed that
    /// total.
    #[allow(clippy::too_many_arguments, reason = "mirrors the C constructor")]
    pub(crate) unsafe fn create(
        device: *mut gs_device_t,
        width: u32,
        height: u32,
        color_format: gs_color_format,
        levels: u32,
        data: *const *const u8,
        flags: u32,
        texture_type: gs_texture_type,
        gdi_compatible: bool,
        two_plane: bool,
    ) -> Result<Box<Self>, HRError> {
        // Caller-controlled `levels` must not exceed the mip count C's
        // `gs_get_total_levels` derives; reject before the `Box` allocation
        // or any `data` dereference (the pure helpers enforce the same
        // bound).
        if levels != 0 && levels > pure::gs_get_total_levels(width, height, 1) {
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, E_INVALIDARG));
        }
        let is_cube = texture_type == pure::GS_TEXTURE_CUBE;
        let is_render_target = flags & pure::GS_RENDER_TARGET != 0;
        let is_dynamic = flags & pure::GS_DYNAMIC != 0;
        let is_shared = flags & pure::GS_SHARED_FLAGS != 0;
        let gen_mipmaps = flags & pure::GS_BUILD_MIPMAPS != 0;
        let dxgi_format_resource = pure::convert_gs_texture_format_resource(color_format);
        let dxgi_format_view = pure::convert_gs_texture_format_view(color_format);
        let dxgi_format_view_linear = pure::convert_gs_texture_format_view_linear(color_format);
        let td = if two_plane {
            from_extras_desc(textures_extras::planar_texture2d_desc(
                width,
                height,
                color_format,
                levels,
                flags,
            ))
        } else if gdi_compatible {
            from_extras_desc(textures_extras::gdi_texture2d_desc(width, height))
        } else if is_cube {
            pure::cube_texture2d_desc(width, dxgi_format_resource, levels, flags)
        } else {
            pure::texture2d_desc(width, height, dxgi_format_resource, levels, flags)
        };
        let view_desc = if is_cube {
            pure::cube_srv_desc(dxgi_format_view, levels, gen_mipmaps)
        } else {
            pure::srv_desc(dxgi_format_view, levels, gen_mipmaps)
        };
        let view_desc_linear = if is_cube {
            pure::cube_srv_desc(dxgi_format_view_linear, levels, gen_mipmaps)
        } else {
            pure::srv_desc(dxgi_format_view_linear, levels, gen_mipmaps)
        };

        let mut texture = Box::new(Self {
            device,
            texture_type,
            width,
            height,
            format: color_format,
            dxgi_format_view,
            dxgi_format_view_linear,
            texture: ptr::null_mut(),
            gdi_surface: ptr::null_mut(),
            shader_res: ptr::null_mut(),
            shader_res_linear: ptr::null_mut(),
            render_target: [ptr::null_mut(); pure::MAX_RENDER_TARGETS],
            render_target_linear: [ptr::null_mut(); pure::MAX_RENDER_TARGETS],
            levels,
            flags,
            dxgi_format_resource,
            is_render_target,
            is_dynamic,
            is_shared,
            is_gdi_compatible: gdi_compatible,
            two_plane,
            chroma: false,
            paired_texture: ptr::null_mut(),
            gen_mipmaps,
            shared_handle: pure::GS_INVALID_HANDLE,
            acquired: false,
            td,
            view_desc,
            view_desc_linear,
            data: Vec::new(),
        });

        // SAFETY: device is live and `data` matches the contract above.
        unsafe { (*texture).init_texture(data)? };
        // SAFETY: the texture is live.
        let d3d_device = unsafe { d3d_device(device) };
        // SAFETY: the texture and device are live.
        unsafe { (*texture).init_resource_view(d3d_device)? };
        if is_render_target {
            // SAFETY: as above.
            unsafe { (*texture).init_render_targets(d3d_device)? };
        }
        if gdi_compatible {
            // SAFETY: the texture is live.
            unsafe { (*texture).init_gdi_surface()? };
        }
        Ok(texture)
    }

    /// The `D3D11_SUBRESOURCE_DATA` array for [`Self::rebuild`], regenerated
    /// from the retained backups and the current descriptor. The oracle
    /// reuses its creation-time `srd` vector, whose pointers are stale after
    /// a fallback; regenerating from `data` is the safe equivalent. Empty
    /// (NULL initial data) when nothing was retained or the layout does not
    /// match the current descriptor.
    fn rebuild_srd(&self) -> Vec<pure::D3d11SubresourceData> {
        if self.data.is_empty() {
            return Vec::new();
        }
        let actual_levels = if self.levels == 0 {
            pure::gs_get_total_levels(self.td.width, self.td.height, 1)
        } else {
            self.levels
        };
        let faces = if self.is_cube() { pure::CUBE_SIDES } else { 1 };
        if self.data.len() != faces * actual_levels as usize {
            return Vec::new();
        }
        let pitches: Vec<(u32, u32)> = if self.is_cube() {
            pure::cube_srd_pitches(
                self.td.width,
                self.td.height,
                pure::gs_get_format_bpp(self.format),
                actual_levels,
            )
            .into_iter()
            .map(|pitch| (pitch.row, pitch.slice))
            .collect()
        } else {
            match pure::srd_pitches(self.td.width, self.td.height, self.format, self.levels) {
                Some(pitches) => pitches,
                None => return Vec::new(),
            }
        };
        self.data
            .iter()
            .zip(pitches.iter())
            .map(|(plane, &(row, slice))| pure::D3d11SubresourceData {
                sys_mem: if plane.is_empty() {
                    ptr::null()
                } else {
                    plane.as_ptr().cast::<c_void>()
                },
                sys_mem_pitch: row,
                sys_mem_slice_pitch: slice,
            })
            .collect()
    }

    /// C's `RebuildSharedTextureFallback` (`d3d11-rebuild.cpp.hpp:35-67`)
    /// with the issue's cube fix: `ArraySize = 6`, `MiscFlags = 0x4` and a
    /// `TEXTURECUBE` view, so faces 2-6 keep working render targets (the
    /// oracle leaves a 1-face `TEXTURE2D` resource behind a
    /// `GS_TEXTURE_CUBE` type). The retained planes are sized for the old
    /// descriptor, so the fallback starts blank instead of re-pitching them
    /// (which could read past a small backup).
    fn rebuild_shared_texture_fallback(&mut self) {
        let (td, view_desc, view_desc_linear) = if self.is_cube() {
            (
                pure::cube_fallback_desc(),
                pure::cube_fallback_srv_desc(false),
                pure::cube_fallback_srv_desc(true),
            )
        } else {
            (
                pure::texture2d_fallback_desc(),
                pure::texture2d_fallback_srv_desc(false),
                pure::texture2d_fallback_srv_desc(true),
            )
        };
        self.width = td.width;
        self.height = td.height;
        self.dxgi_format_resource = pure::convert_gs_texture_format_resource(pure::GS_BGRA);
        self.dxgi_format_view = pure::convert_gs_texture_format_view(pure::GS_BGRA);
        self.dxgi_format_view_linear = pure::convert_gs_texture_format_view_linear(pure::GS_BGRA);
        self.levels = 1;
        self.td = td;
        self.view_desc = view_desc;
        self.view_desc_linear = view_desc_linear;
        self.is_shared = false;
        self.data.clear();
    }

    /// C's `gs_texture_2d::Rebuild` (`d3d11-rebuild.cpp.hpp:69-122`): reopen
    /// a shared texture (falling back to a blank one on failure) or recreate
    /// the resource from the retained descriptor and backups, then rebuild
    /// the views, render targets and keyed-mutex state.
    ///
    /// The paired-plane dispatch of C's object walk
    /// (`d3d11-rebuild.cpp.hpp:525-532`) runs first: a live pair's chroma
    /// plane is skipped and its luma plane rebuilds the shared allocation.
    ///
    /// # Safety
    /// `d3d_device` is a live `ID3D11Device` from the rebuilt device.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        match pure::paired_rebuild_action(
            self.chroma,
            self.two_plane,
            !self.paired_texture.is_null(),
        ) {
            // SAFETY: the dispatch proves the partner is the live Y plane.
            pure::PairedRebuildAction::RebuildPairedY => {
                return unsafe { self.rebuild_paired_y(d3d_device) };
            }
            // C's walk skips the chroma plane; `RebuildPaired_Y` rebuilt it.
            pure::PairedRebuildAction::Skip => return Ok(()),
            pure::PairedRebuildAction::Plain => {}
        }
        if self.is_shared {
            let mut shared: *mut c_void = ptr::null_mut();
            // SAFETY: d3d_device is live and `shared` is a valid out
            // pointer.
            let hr = unsafe {
                open_shared_resource(
                    d3d_device,
                    self.shared_handle,
                    &IID_ID3D11_TEXTURE2D,
                    &mut shared,
                )
            };
            if hr < 0 {
                log_warning_hr(pure::LOG_REBUILD_SHARED_TEXTURE_FAILED, hr);
                self.rebuild_shared_texture_fallback();
            } else {
                self.texture = shared;
            }
        }
        if !self.is_shared {
            let srds = self.rebuild_srd();
            let initial_data: *const pure::D3d11SubresourceData = if srds.is_empty() {
                ptr::null()
            } else {
                srds.as_ptr()
            };
            let mut com_texture: *mut c_void = ptr::null_mut();
            // SAFETY: the descriptor and subresource array are live for the
            // call and `com_texture` is a valid out pointer.
            let hr =
                unsafe { create_texture_2d(d3d_device, &self.td, initial_data, &mut com_texture) };
            self.texture =
                unsafe { check_create_hr(hr, com_texture, pure::ERR_CREATE_2D_TEXTURE)? };
        }
        // SAFETY: the texture and the device are live.
        unsafe { self.init_resource_view(d3d_device)? };
        if self.is_render_target {
            // SAFETY: as above.
            unsafe { self.init_render_targets(d3d_device)? };
        }
        if self.is_gdi_compatible {
            // SAFETY: the texture is live.
            unsafe { self.init_gdi_surface()? };
        }
        self.acquired = false;
        if self.td.misc_flags & pure::D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX != 0 {
            // SAFETY: the texture is a live COM object.
            if let Ok(dxgi_res) = unsafe { query_interface_hr(self.texture, &IID_IDXGI_RESOURCE) } {
                let mut handle: *mut c_void = ptr::null_mut();
                // SAFETY: dxgi_res is a live IDXGIResource and `handle` is a
                // valid out pointer.
                let hr = unsafe { get_shared_handle(dxgi_res, &mut handle) };
                // SAFETY: the temporary reference is released.
                unsafe { dxgi::release(dxgi_res) };
                if hr < 0 {
                    log_warning_hr(pure::LOG_GET_SHARED_HANDLE_FAILED, hr);
                } else {
                    self.shared_handle = handle as usize as u32;
                }
            }
            // SAFETY: the texture is a live COM object.
            if let Ok(mutex) = unsafe { query_interface_hr(self.texture, &IID_IDXGI_KEYED_MUTEX) } {
                // SAFETY: mutex is a live IDXGIKeyedMutex.
                let hr = unsafe { acquire_sync(mutex, 0, pure::INFINITE) };
                // SAFETY: the temporary reference is released.
                unsafe { dxgi::release(mutex) };
                // C reaches this through `device_texture_acquire_sync`
                // (`d3d11-subsystem.cpp.hpp:3427-3448`), which marks the
                // texture acquired only on S_OK.
                if textures_extras::sync_result(hr) == 0 {
                    self.acquired = true;
                }
            }
        }
        Ok(())
    }

    /// C's `InitTexture` GDI tail (`d3d11-texture2d.cpp.hpp:176-178`):
    /// queries the `IDXGISurface1` used by the DC exports.
    ///
    /// # Safety
    /// `self.texture` is a live `ID3D11Texture2D`.
    unsafe fn init_gdi_surface(&mut self) -> Result<(), HRError> {
        // SAFETY: the texture is live.
        match unsafe { query_interface_hr(self.texture, &IID_IDXGISURFACE1) } {
            Ok(surface) => {
                self.gdi_surface = surface;
                Ok(())
            }
            Err(hr) => Err(HRError::new(pure::ERR_CREATE_GDI_SURFACE, hr)),
        }
    }

    /// C's `RebuildPaired_Y` (`d3d11-rebuild.cpp.hpp:124-163`): recreate the
    /// shared two-plane resource and the Y SRV/RTs, then rebuild the paired
    /// UV plane against it.
    ///
    /// # Safety
    /// `d3d_device` is a live `ID3D11Device` from the rebuilt device and
    /// `self.paired_texture` is the live UV plane.
    unsafe fn rebuild_paired_y(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        if self.paired_texture.is_null() {
            // The partner was destroyed after the dispatch read it; C
            // would follow a dangling `pairedTexture` here.
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, 0));
        }
        let mut com_texture: *mut c_void = ptr::null_mut();
        // SAFETY: the descriptor is live and `com_texture` is a valid out
        // pointer; no initial data.
        let hr = unsafe { create_texture_2d(d3d_device, &self.td, ptr::null(), &mut com_texture) };
        self.texture = unsafe { check_create_hr(hr, com_texture, pure::ERR_CREATE_2D_TEXTURE)? };
        let mut shader_res: *mut c_void = ptr::null_mut();
        // SAFETY: the texture is live and `shader_res` is a valid out
        // pointer.
        let hr = unsafe {
            create_shader_resource_view(d3d_device, self.texture, &self.view_desc, &mut shader_res)
        };
        self.shader_res = unsafe { check_create_hr(hr, shader_res, pure::ERR_CREATE_Y_SRV)? };
        if self.view_desc.format == self.view_desc_linear.format {
            // SAFETY: the alias keeps an extra COM reference per field.
            unsafe { add_ref(self.shader_res) };
            self.shader_res_linear = self.shader_res;
        } else {
            let mut shader_res_linear: *mut c_void = ptr::null_mut();
            // SAFETY: the texture is live and `shader_res_linear` is a valid
            // out pointer.
            let hr = unsafe {
                create_shader_resource_view(
                    d3d_device,
                    self.texture,
                    &self.view_desc_linear,
                    &mut shader_res_linear,
                )
            };
            self.shader_res_linear =
                unsafe { check_create_hr(hr, shader_res_linear, pure::ERR_CREATE_LINEAR_Y_SRV)? };
        }
        if self.is_render_target {
            // SAFETY: as above.
            unsafe { self.init_render_targets(d3d_device)? };
        }
        // SAFETY: the pair pointer is the live UV plane.
        unsafe { (*self.paired_texture).rebuild_paired_uv(d3d_device)? };
        // C additionally re-reads the shared handle and re-acquires key 0
        // with INFINITE here; the rebuild runs on the render thread while
        // the device is lost, and the port leaves the texture un-acquired
        // (`acquired = false`) instead of blocking on a mutex whose other
        // owner may never release it (brief section 7.5).
        self.acquired = false;
        Ok(())
    }

    /// C's `RebuildPaired_UV` (`d3d11-rebuild.cpp.hpp:165-189`): the UV
    /// plane shares the Y resource and only rebuilds its own SRV/RTs.
    ///
    /// # Safety
    /// `d3d_device` is a live `ID3D11Device` from the rebuilt device and
    /// `self.paired_texture` is the live Y plane whose resource was just
    /// rebuilt.
    unsafe fn rebuild_paired_uv(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        if self.paired_texture.is_null() {
            // The partner was destroyed after the dispatch read it; C
            // would follow a dangling `pairedTexture` here.
            return Err(HRError::new(pure::ERR_CREATE_UV_SRV, 0));
        }
        // SAFETY: the partner is the live Y plane.
        let y_texture = unsafe { (*self.paired_texture).texture };
        if y_texture.is_null() {
            return Err(HRError::new(pure::ERR_CREATE_UV_SRV, 0));
        }
        if !self.texture.is_null() {
            // SAFETY: the field owns one COM reference.
            unsafe { dxgi::release(self.texture) };
        }
        // C's `texture = tex_y->texture` is a `ComPtr` assignment, which
        // AddRefs the shared Y resource (`d3d11-rebuild.cpp.hpp:170`).
        // SAFETY: y_texture is a live ID3D11Texture2D.
        unsafe { add_ref(y_texture) };
        self.texture = y_texture;
        let mut shader_res: *mut c_void = ptr::null_mut();
        // SAFETY: the texture is live and `shader_res` is a valid out
        // pointer.
        let hr = unsafe {
            create_shader_resource_view(d3d_device, self.texture, &self.view_desc, &mut shader_res)
        };
        self.shader_res = unsafe { check_create_hr(hr, shader_res, pure::ERR_CREATE_UV_SRV)? };
        if self.view_desc.format == self.view_desc_linear.format {
            // SAFETY: the alias keeps an extra COM reference per field.
            unsafe { add_ref(self.shader_res) };
            self.shader_res_linear = self.shader_res;
        } else {
            let mut shader_res_linear: *mut c_void = ptr::null_mut();
            // SAFETY: the texture is live and `shader_res_linear` is a valid
            // out pointer.
            let hr = unsafe {
                create_shader_resource_view(
                    d3d_device,
                    self.texture,
                    &self.view_desc_linear,
                    &mut shader_res_linear,
                )
            };
            self.shader_res_linear =
                unsafe { check_create_hr(hr, shader_res_linear, pure::ERR_CREATE_LINEAR_UV_SRV)? };
        }
        if self.is_render_target {
            // SAFETY: as above.
            unsafe { self.init_render_targets(d3d_device)? };
        }
        Ok(())
    }
}

/// The heap object behind a `gs_stagesurf_t` handle: C's
/// `gs_stage_surface` (`d3d11-subsystem.hpp:635-649`).
pub(crate) struct StageSurface {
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
    /// C's `td` (`d3d11-subsystem.hpp:647`): retained for `Rebuild`.
    td: pure::D3d11Texture2DDesc,
}

impl Drop for StageSurface {
    fn drop(&mut self) {
        self.release();
    }
}

impl StageSurface {
    /// C's `gs_stage_surface` destructor: release the staging texture and
    /// NULL it.
    pub(crate) fn release(&mut self) {
        if !self.texture.is_null() {
            // SAFETY: the field owns one COM reference.
            unsafe { dxgi::release(self.texture) };
            self.texture = ptr::null_mut();
        }
    }

    /// C's `gs_stage_surface::Rebuild` (`d3d11-rebuild.cpp.hpp:205-211`).
    ///
    /// # Safety
    /// `d3d_device` is a live `ID3D11Device` from the rebuilt device.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        let mut texture: *mut c_void = ptr::null_mut();
        // SAFETY: the descriptor is live and `texture` is a valid out
        // pointer; no initial data.
        let hr = unsafe { create_texture_2d(d3d_device, &self.td, ptr::null(), &mut texture) };
        self.texture = unsafe { check_create_hr(hr, texture, pure::ERR_CREATE_STAGING_SURFACE)? };
        Ok(())
    }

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
        let td = pure::staging_texture2d_desc(width, height, dxgi_format);
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(device) };
        if d3d_device.is_null() {
            // A failed rebuild leaves the device torn down; report the
            // creation failure instead of calling CreateTexture2D on NULL.
            return Err(HRError::new(pure::ERR_CREATE_STAGING_SURFACE, 0));
        }
        let mut surface = Box::new(Self {
            device,
            width,
            height,
            format: color_format,
            dxgi_format,
            texture: ptr::null_mut(),
            td,
        });
        // SAFETY: the descriptor is live and `texture` is a valid out
        // pointer; no initial data.
        let mut texture: *mut c_void = ptr::null_mut();
        let hr = unsafe { create_texture_2d(d3d_device, &td, ptr::null(), &mut texture) };
        surface.texture =
            unsafe { check_create_hr(hr, texture, pure::ERR_CREATE_STAGING_SURFACE)? };
        Ok(surface)
    }

    /// C's `gs_stage_surface` planar constructor
    /// (`d3d11-stagesurf.cpp.hpp:20-68`): a staging texture of
    /// `DXGI_FORMAT_NV12` / `DXGI_FORMAT_P010` with `format = GS_UNKNOWN`,
    /// retained for `Rebuild`.
    ///
    /// # Safety
    /// `device` is a live `device_create` handle.
    pub(crate) unsafe fn create_planar(
        device: *mut gs_device_t,
        width: u32,
        height: u32,
        p010: bool,
    ) -> Result<Box<Self>, HRError> {
        let dxgi_format = if p010 {
            textures_extras::DXGI_FORMAT_P010
        } else {
            textures_extras::DXGI_FORMAT_NV12
        };
        let td = pure::staging_texture2d_desc(width, height, dxgi_format);
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(device) };
        if d3d_device.is_null() {
            // A failed rebuild leaves the device torn down; report the
            // creation failure instead of calling CreateTexture2D on NULL.
            return Err(HRError::new(pure::ERR_CREATE_STAGING_SURFACE, 0));
        }
        let mut surface = Box::new(Self {
            device,
            width,
            height,
            format: pure::GS_UNKNOWN,
            dxgi_format,
            texture: ptr::null_mut(),
            td,
        });
        // SAFETY: the descriptor is live and `texture` is a valid out
        // pointer; no initial data.
        let mut texture: *mut c_void = ptr::null_mut();
        let hr = unsafe { create_texture_2d(d3d_device, &td, ptr::null(), &mut texture) };
        surface.texture =
            unsafe { check_create_hr(hr, texture, pure::ERR_CREATE_STAGING_SURFACE)? };
        Ok(surface)
    }
}

/// Releases the `Texture2d` behind a registered `ObjKind::Texture2d`
/// token, leaving the heap object allocated for `rebuild_texture_token`.
pub(crate) fn release_texture_token(tex: *mut gs_texture_t) {
    if tex.is_null() {
        return;
    }
    // SAFETY: registry entries are live `Texture2d` handles.
    unsafe { (*tex.cast::<Texture2d>()).release() };
}

/// C's `gs_texture_2d::Rebuild` for a registered `Texture2d` token.
///
/// # Safety
/// `tex` is NULL or a live `Texture2d` handle; `d3d_device` is the live
/// device from the rebuild.
pub(crate) unsafe fn rebuild_texture_token(
    tex: *mut gs_texture_t,
    d3d_device: *mut c_void,
) -> Result<(), HRError> {
    if tex.is_null() {
        return Ok(());
    }
    // SAFETY: per the contract above; the registry keeps the handle alive
    // across the rebuild.
    unsafe { (*tex.cast::<Texture2d>()).rebuild(d3d_device) }
}

/// Releases the `StageSurface` behind a registered
/// `ObjKind::StageSurface` token.
pub(crate) fn release_stage_surface_token(stagesurf: *mut gs_stagesurf_t) {
    if stagesurf.is_null() {
        return;
    }
    // SAFETY: registry entries are live `StageSurface` handles.
    unsafe { (*stagesurf.cast::<StageSurface>()).release() };
}

/// C's `gs_stage_surface::Rebuild` for a registered `StageSurface` token.
///
/// # Safety
/// `stagesurf` is NULL or a live `StageSurface` handle; `d3d_device` is
/// the live device from the rebuild.
pub(crate) unsafe fn rebuild_stage_surface_token(
    stagesurf: *mut gs_stagesurf_t,
    d3d_device: *mut c_void,
) -> Result<(), HRError> {
    if stagesurf.is_null() {
        return Ok(());
    }
    // SAFETY: per the contract above; the registry keeps the handle alive
    // across the rebuild.
    unsafe { (*stagesurf.cast::<StageSurface>()).rebuild(d3d_device) }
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
    /// C's `sd` (`d3d11-subsystem.hpp:654`): retained for `Rebuild`.
    sd: pure::D3d11SamplerDesc,
}

impl Drop for SamplerState {
    fn drop(&mut self) {
        self.release();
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

    /// C's `gs_sampler_state` destructor: release the sampler state and
    /// NULL it.
    pub(crate) fn release(&mut self) {
        if !self.state.is_null() {
            // SAFETY: the field owns one COM reference.
            unsafe { dxgi::release(self.state) };
            self.state = ptr::null_mut();
        }
    }

    /// C's `gs_sampler_state::Rebuild` (`d3d11-rebuild.cpp.hpp:213-219`):
    /// create the new state, then release the old one. C assigns through
    /// its `ComPtr`, which releases the previous interface; these states are
    /// not registry entries, so the release pass never touches them and
    /// releasing after a successful creation is the only teardown the old
    /// sampler gets (and keeps the old handle valid when creation fails).
    ///
    /// # Safety
    /// `d3d_device` is a live `ID3D11Device` from the rebuilt device.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        let mut state: *mut c_void = ptr::null_mut();
        // SAFETY: the descriptor is live and `state` is a valid out pointer.
        let hr = unsafe { create_sampler_state(d3d_device, &self.sd, &mut state) };
        let created = unsafe { check_create_hr(hr, state, pure::ERR_CREATE_SAMPLER_STATE)? };
        self.release();
        self.state = created;
        Ok(())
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
        let sd = pure::sampler_desc(&info);
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(device) };
        if d3d_device.is_null() {
            // A failed rebuild leaves the device torn down; report the
            // creation failure instead of calling CreateSamplerState on
            // NULL.
            return Err(HRError::new(pure::ERR_CREATE_SAMPLER_STATE, 0));
        }
        let mut sampler = Box::new(Self {
            device,
            info,
            state: ptr::null_mut(),
            sd,
        });
        // SAFETY: the descriptor is live and `state` is a valid out pointer.
        let mut state: *mut c_void = ptr::null_mut();
        let hr = unsafe { create_sampler_state(d3d_device, &sd, &mut state) };
        sampler.state = unsafe { check_create_hr(hr, state, pure::ERR_CREATE_SAMPLER_STATE)? };
        Ok(sampler)
    }
}

// --- Shared device helpers --------------------------------------------------

/// The render-target/SRV fields behind a bound target token: NULL -> None;
/// the active swap chain's embedded target when `token` is `swap_target`
/// (side 0 only); otherwise a live heap `Texture2d` from
/// `device_texture_create` / `device_cubetexture_create` at cube side or
/// 2D slot `side`; any other token or out-of-range side -> None.
///
/// # Safety
/// `state` is live device state; `token` is NULL or a token installed by
/// this backend.
pub(crate) unsafe fn target_fields(
    state: &DeviceState,
    token: *mut c_void,
    side: usize,
) -> Option<TargetFields> {
    if token.is_null() {
        return None;
    }
    if !state.core.cur_swap_chain.is_null() && token == state.core.swap_target {
        if side != 0 {
            return None;
        }
        // SAFETY: `cur_swap_chain` is the live boxed GsSwapChain.
        return Some(unsafe { cur_swap_chain_target_fields(state) });
    }
    if state
        .live_textures
        .iter()
        .any(|&live| live.cast::<c_void>() == token)
    {
        // SAFETY: tokens in `live_textures` are live heap `Texture2d`s.
        return unsafe { (*token.cast::<Texture2d>()).target_fields_at(side) };
    }
    None
}

/// C's `get_texture_resource` (`d3d11-subsystem.cpp.hpp:885-894`): NULL ->
/// NULL, otherwise the texture's COM resource, dispatching on the header's
/// type (`GS_TEXTURE_3D` -> the heap `Texture3d`, any other -> `Texture2d`).
///
/// # Safety
/// `tex` is NULL or a live `gs_texture_t` handle from one of the texture
/// creates.
pub(crate) unsafe fn get_texture_resource(tex: *mut gs_texture_t) -> *mut c_void {
    if tex.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } == pure::GS_TEXTURE_3D {
        // SAFETY: a GS_TEXTURE_3D token is a live heap Texture3d.
        return unsafe { super::voltexture::texture_resource(tex) };
    }
    // SAFETY: every other live handle is a heap `Texture2d`.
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
        let Some(fields) = (unsafe {
            target_fields(
                state,
                cur_render_target,
                state.core.cur_render_side as usize,
            )
        }) else {
            log_plain(d3d11::LOG_ERROR, pure::LOG_NOT_RENDER_TARGET);
            return;
        };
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

/// C's `device_load_texture_internal` (`d3d11-subsystem.cpp.hpp:2047-2065`):
/// validates the unit, detaches a bound output render target whose resource
/// is being sampled, records the binding in the pipeline tracker and issues
/// `PSSetShaderResources`.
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
    let bound_as_render_target = unsafe {
        let state = d3d11::state(device);
        !srv_res.is_null()
            && state
                .core
                .pipeline_state
                .is_resource_bound_as_render_target(srv_res.cast_const())
    };
    if bound_as_render_target {
        // SAFETY: device is live; detach the hazard RTV before binding its SRV.
        unsafe {
            let state = d3d11::state(device);
            let context = state.context;
            if !context.is_null() {
                om_set_render_targets(context, 0, ptr::null(), ptr::null_mut());
            }
            state.core.pipeline_state.clear_bound_render_target();
            state.core.cur_framebuffer_invalidate = true;
        }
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
/// `tex` is NULL or a live texture handle from one of the texture creates.
unsafe fn texture_extent(tex: *mut gs_texture_t) -> Option<TextureExtent> {
    if tex.is_null() {
        return None;
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } == pure::GS_TEXTURE_3D {
        // SAFETY: a GS_TEXTURE_3D token is a live heap Texture3d.
        return Some(unsafe { super::voltexture::extent(tex) });
    }
    // SAFETY: every other live handle is a heap `Texture2d`.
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
    let (src_resource, src_width, src_height) =
        if unsafe { texture_type_of(src) } == pure::GS_TEXTURE_3D {
            // SAFETY: a GS_TEXTURE_3D token is a live heap Texture3d.
            unsafe {
                (
                    super::voltexture::texture_resource(src),
                    super::voltexture::extent(src).width,
                    super::voltexture::extent(src).height,
                )
            }
        } else {
            // SAFETY: every other live handle is a heap Texture2d.
            let texture = unsafe { &*src.cast::<Texture2d>() };
            (texture.texture, texture.width, texture.height)
        };
    let (whole, region) = pure::copy_box(
        dst_x, dst_y, src_x, src_y, src_w, src_h, src_width, src_height,
    );
    if whole {
        if !context.is_null() && !dst.is_null() && !src_resource.is_null() {
            // SAFETY: context, dst and src_resource are live.
            unsafe { copy_resource(context, dst, src_resource) };
        }
    } else if !context.is_null() && !dst.is_null() && !src_resource.is_null() {
        // SAFETY: context, dst and src_resource are live; `region` is a
        // live box.
        unsafe { copy_subresource_region(context, dst, dst_x, dst_y, src_resource, &region) };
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
        Texture2d::create(
            device,
            width,
            height,
            color_format,
            levels,
            data,
            flags,
            pure::GS_TEXTURE_2D,
            false,
            false,
        )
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
    unsafe {
        let state = d3d11::state(device);
        state.live_textures.push(token);
        register_live_token(token);
        state
            .objects
            .register(super::rebuild_pure::ObjKind::Texture2d, token.cast());
    }
    token
}

/// C's `device_cubetexture_create` (`d3d11-subsystem.cpp.hpp:1725-1743`):
/// NULL device returns NULL silently; a creation failure logs the `HRError`
/// catch string (plus `LogD3D11ErrorDetails`) and returns NULL. A cube is
/// the `Texture2d` object with `type == GS_TEXTURE_CUBE`, six faces and
/// `size x size` extents.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `data` is NULL or
/// points to one readable level plane per level and face.
#[allow(clippy::too_many_arguments, reason = "mirrors the C export signature")]
pub(crate) unsafe fn device_cubetexture_create(
    device: *mut gs_device_t,
    size: u32,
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
        Texture2d::create(
            device,
            size,
            size,
            color_format,
            levels,
            data,
            flags,
            pure::GS_TEXTURE_CUBE,
            false,
            false,
        )
    } {
        Ok(texture) => texture,
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(pure::LOG_CUBETEXTURE_CREATE_FAILED, &error, device) };
            return ptr::null_mut();
        }
    };
    let token = Box::into_raw(texture).cast::<gs_texture_t>();
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        state.live_textures.push(token);
        register_live_token(token);
        state
            .objects
            .register(super::rebuild_pure::ObjKind::Texture2d, token.cast());
    }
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
        Ok(surface) => {
            let token = Box::into_raw(surface).cast::<gs_stagesurf_t>();
            // SAFETY: device is live; scope the state borrow.
            unsafe {
                d3d11::state(device)
                    .objects
                    .register(super::rebuild_pure::ObjKind::StageSurface, token.cast())
            };
            token
        }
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
        Ok(sampler) => {
            let token = Box::into_raw(sampler).cast::<gs_samplerstate_t>();
            // SAFETY: device is live; scope the state borrow.
            unsafe {
                d3d11::state(device)
                    .objects
                    .register(super::rebuild_pure::ObjKind::SamplerState, token.cast())
            };
            token
        }
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(pure::LOG_SAMPLERSTATE_CREATE_FAILED, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `device_get_texture_type` (`d3d11-subsystem.cpp.hpp:1929-1932`):
/// NULL returns `GS_TEXTURE_2D` (the safe default; C dereferences), else
/// the header's type (`0`/`2` for the `Texture2d` object, `1` for
/// `Texture3d`).
///
/// # Safety
/// `texture` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn device_get_texture_type(texture: *const gs_texture_t) -> gs_texture_type {
    if texture.is_null() {
        return pure::GS_TEXTURE_2D;
    }
    // SAFETY: a live token's header records its type.
    unsafe { texture_type_of(texture) }
}

/// The shader-resource view behind a live texture token (C's
/// `gs_texture_2d::shaderRes`/`shaderResLinear` and the `gs_texture_3d`
/// equivalents).
///
/// # Safety
/// `tex` is a live handle from one of the texture creates.
pub(crate) unsafe fn shader_resource_view(tex: *const gs_texture_t, srgb: bool) -> *const c_void {
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } == pure::GS_TEXTURE_3D {
        // SAFETY: a GS_TEXTURE_3D token is a live heap Texture3d.
        return unsafe { super::voltexture::srv_view(tex, srgb) };
    }
    // SAFETY: every other live handle is a heap Texture2d.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if srgb {
        texture.shader_res_linear.cast_const()
    } else {
        texture.shader_res.cast_const()
    }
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
        // SAFETY: device is live; scope the state borrow to the registry
        // check. A foreign token is ignored rather than dereferenced.
        let registered = unsafe {
            let state = d3d11::state(device);
            state.live_textures.contains(&tex) || state.live_textures3d.contains(&tex)
        };
        if !registered {
            return;
        }
        // SAFETY: a registered token is a live heap texture of either kind.
        unsafe { shader_resource_view(tex, false) }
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
        let registered = unsafe {
            let state = d3d11::state(device);
            state.live_textures.contains(&tex) || state.live_textures3d.contains(&tex)
        };
        if !registered {
            return;
        }
        // SAFETY: a registered token is a live heap texture of either kind.
        unsafe { shader_resource_view(tex, true) }
    };
    // SAFETY: device is live; `tex` is NULL or live and `view` is NULL or
    // its linear SRV.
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
/// a no-op; otherwise unbind from the device, remove the live-token and
/// registry registrations and free the object (its COM references are
/// released by the heap object's destructor). C casts the token to
/// `gs_texture_2d` unconditionally, which is UB for a volume texture; the
/// header's type dispatches to the `Texture3d` destructor instead.
///
/// # Safety
/// `tex` is NULL or a live handle from one of the texture creates that has
/// not been destroyed.
pub(crate) unsafe fn gs_texture_destroy(tex: *mut gs_texture_t) {
    if tex.is_null() {
        return;
    }
    // SAFETY: the device-free token gate may hold this token; the entry is
    // removed before the box is freed.
    unregister_live_token(tex);
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } == pure::GS_TEXTURE_3D {
        // SAFETY: a GS_TEXTURE_3D token is a live heap Texture3d.
        unsafe { super::voltexture::destroy(tex) };
        return;
    }
    // SAFETY: every other live handle is a heap `Texture2d`.
    let pointer = tex.cast::<Texture2d>();
    // SAFETY: the handle is live; a paired NV12/P010 partner keeps a raw
    // back pointer to this box.
    unsafe {
        let partner = (*pointer).paired_texture;
        if !partner.is_null() {
            (*partner).paired_texture = ptr::null_mut();
        }
    }
    // SAFETY: the handle is live.
    let (device, resource) = unsafe { ((*pointer).device, (*pointer).texture) };
    if !device.is_null() {
        // SAFETY: device is live; `tex` and `resource` are this texture's
        // identity token and COM resource.
        unsafe { unbind_texture_from_device(device, tex.cast::<c_void>(), resource) };
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            let state = d3d11::state(device);
            let live = &mut state.live_textures;
            if let Some(index) = live.iter().position(|&token| token == tex) {
                live.swap_remove(index);
            }
            state.objects.unregister(tex.cast::<c_void>());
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
/// `tex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_texture_get_width(tex: *const gs_texture_t) -> u32 {
    if tex.is_null() {
        return 0;
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return 0;
    }
    // SAFETY: a GS_TEXTURE_2D token is a live heap Texture2d.
    unsafe { (*tex.cast::<Texture2d>()).width }
}

/// C's `gs_texture_get_height` (`d3d11-subsystem.cpp.hpp:2871-2878`): 0
/// for NULL or a non-2D texture.
///
/// # Safety
/// `tex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_texture_get_height(tex: *const gs_texture_t) -> u32 {
    if tex.is_null() {
        return 0;
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return 0;
    }
    // SAFETY: a GS_TEXTURE_2D token is a live heap Texture2d.
    unsafe { (*tex.cast::<Texture2d>()).height }
}

/// C's `gs_texture_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:2880-2887`): `GS_UNKNOWN` for NULL or a
/// non-2D texture.
///
/// # Safety
/// `tex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_texture_get_color_format(tex: *const gs_texture_t) -> gs_color_format {
    if tex.is_null() {
        return pure::GS_UNKNOWN;
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return pure::GS_UNKNOWN;
    }
    // SAFETY: a GS_TEXTURE_2D token is a live heap Texture2d.
    unsafe { (*tex.cast::<Texture2d>()).format }
}

/// C's `gs_texture_map` (`d3d11-subsystem.cpp.hpp:2889-2906`): maps
/// subresource 0 with `D3D11_MAP_WRITE_DISCARD` and writes the data
/// pointer and row pitch only on success. NULL handles/out-pointers
/// return false and leave the out-parameters untouched.
///
/// # Safety
/// `tex` is NULL or a live handle from one of the texture creates; `ptr`
/// and `linesize` are NULL or valid out pointers.
pub(crate) unsafe fn gs_texture_map(
    tex: *mut gs_texture_t,
    ptr_out: *mut *mut u8,
    linesize: *mut u32,
) -> bool {
    if tex.is_null() || ptr_out.is_null() || linesize.is_null() {
        return false;
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return false;
    }
    // SAFETY: a GS_TEXTURE_2D token is a live heap Texture2d.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.device.is_null() || texture.texture.is_null() {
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
/// `tex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_texture_unmap(tex: *mut gs_texture_t) {
    if tex.is_null() {
        return;
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return;
    }
    // SAFETY: a GS_TEXTURE_2D token is a live heap Texture2d.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.device.is_null() || texture.texture.is_null() {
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
/// `tex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_texture_get_obj(tex: *const gs_texture_t) -> *mut c_void {
    if tex.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return ptr::null_mut();
    }
    // SAFETY: a GS_TEXTURE_2D token is a live heap Texture2d.
    unsafe { (*tex.cast::<Texture2d>()).texture }
}

/// C's `gs_cubetexture_destroy` (`d3d11-subsystem.cpp.hpp:2930-2936`): NULL
/// is a no-op; otherwise unbind from the device, remove the live-token and
/// registry registrations and free the object.
///
/// # Safety
/// `cubetex` is NULL or a live cube handle from `device_cubetexture_create`
/// that has not been destroyed.
pub(crate) unsafe fn gs_cubetexture_destroy(cubetex: *mut gs_texture_t) {
    if cubetex.is_null() {
        return;
    }
    // SAFETY: a cube token is a live heap Texture2d, so the same unbind,
    // unregister and free path applies.
    unsafe { gs_texture_destroy(cubetex) };
}

/// C's `gs_cubetexture_get_size` (`d3d11-subsystem.cpp.hpp:2938-2946`): the
/// face width, or 0 for NULL / a non-cube handle (C dereferences NULL).
///
/// # Safety
/// `cubetex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_cubetexture_get_size(cubetex: *const gs_texture_t) -> u32 {
    if cubetex.is_null() {
        return 0;
    }
    // SAFETY: a live token's header records its type.
    let texture_type = unsafe { texture_type_of(cubetex) };
    if texture_type != pure::GS_TEXTURE_CUBE {
        return pure::cube_size(texture_type, 0);
    }
    // SAFETY: a GS_TEXTURE_CUBE token is a live heap Texture2d.
    unsafe { (*cubetex.cast::<Texture2d>()).width }
}

/// C's `gs_cubetexture_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:2948-2956`): the face format, or `GS_UNKNOWN`
/// for NULL / a non-cube handle (C dereferences NULL).
///
/// # Safety
/// `cubetex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_cubetexture_get_color_format(
    cubetex: *const gs_texture_t,
) -> gs_color_format {
    if cubetex.is_null() {
        return pure::GS_UNKNOWN;
    }
    // SAFETY: a live token's header records its type.
    let texture_type = unsafe { texture_type_of(cubetex) };
    if texture_type != pure::GS_TEXTURE_CUBE {
        return pure::cube_format(texture_type, pure::GS_UNKNOWN);
    }
    // SAFETY: a GS_TEXTURE_CUBE token is a live heap Texture2d.
    unsafe { (*cubetex.cast::<Texture2d>()).format }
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
    // SAFETY: non-NULL live handles are heap `StageSurface`s.
    let pointer = stagesurf.cast::<StageSurface>();
    // SAFETY: the handle is live.
    let device = unsafe { (*pointer).device };
    if !device.is_null() {
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            d3d11::state(device)
                .objects
                .unregister(stagesurf.cast::<c_void>());
        }
    }
    // SAFETY: the boxed StageSurface is no longer registered; Drop releases
    // the staging texture.
    drop(unsafe { Box::from_raw(pointer) });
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
            state.objects.unregister(samplerstate.cast::<c_void>());
            if unbound_mask != 0 {
                unbind_sampler_slots(state, unbound_mask);
            }
        }
    }
    // SAFETY: the boxed sampler state is no longer referenced by the
    // device; Drop releases its COM reference.
    drop(unsafe { Box::from_raw(pointer) });
}

// --- Optional extras: planar, GDI, shared and sync exports (#7437) -------

/// Layout conversion from the standalone `extras_pure` descriptor mirror
/// to the `textures_pure` one (both are layout-identical
/// `D3D11_TEXTURE2D_DESC`s).
fn from_extras_desc(td: textures_extras::D3d11Texture2DDesc) -> pure::D3d11Texture2DDesc {
    pure::D3d11Texture2DDesc {
        width: td.width,
        height: td.height,
        mip_levels: td.mip_levels,
        array_size: td.array_size,
        format: td.format,
        sample_desc: pure::DxgiSampleDesc {
            count: td.sample_desc.count,
            quality: td.sample_desc.quality,
        },
        usage: td.usage,
        bind_flags: td.bind_flags,
        cpu_access_flags: td.cpu_access_flags,
        misc_flags: td.misc_flags,
    }
}

/// The inverse of [`from_extras_desc`], for the `extras_pure` UV-plane
/// helper.
fn to_extras_desc(td: &pure::D3d11Texture2DDesc) -> textures_extras::D3d11Texture2DDesc {
    textures_extras::D3d11Texture2DDesc {
        width: td.width,
        height: td.height,
        mip_levels: td.mip_levels,
        array_size: td.array_size,
        format: td.format,
        sample_desc: textures_extras::DxgiSampleDesc {
            count: td.sample_desc.count,
            quality: td.sample_desc.quality,
        },
        usage: td.usage,
        bind_flags: td.bind_flags,
        cpu_access_flags: td.cpu_access_flags,
        misc_flags: td.misc_flags,
    }
}

/// `ID3D11Texture2D::GetDesc` (slot 10); the Win32 method returns void.
///
/// # Safety
/// `texture` is a live `ID3D11Texture2D` and `desc` a writable out pointer.
unsafe fn texture2d_desc(texture: *mut c_void, desc: &mut pure::D3d11Texture2DDesc) {
    type GetDesc = unsafe extern "system" fn(*mut c_void, *mut pure::D3d11Texture2DDesc);
    // SAFETY: `texture` is a live ID3D11Texture2D whose slot 10 is GetDesc.
    let get_desc: GetDesc = unsafe { com_method(texture, SLOT_GET_DESC) };
    // SAFETY: the caller's guarantees.
    unsafe { get_desc(texture, desc) };
}

/// `ID3D11Device1::OpenSharedResource1` (slot 48).
///
/// # Safety
/// `device1` is a live `ID3D11Device1`, `iid` a live GUID and `out` a live
/// out pointer.
unsafe fn open_shared_resource1(
    device1: *mut c_void,
    handle: u32,
    iid: &dxgi::Guid,
    out: *mut *mut c_void,
) -> i32 {
    type OpenSharedResource1 = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const dxgi::Guid,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device1` is a live ID3D11Device1.
    let open: OpenSharedResource1 = unsafe { com_method(device1, SLOT_OPEN_SHARED_RESOURCE1) };
    // SAFETY: the caller's guarantees.
    unsafe { open(device1, handle as usize as *mut c_void, iid, out) }
}

/// `IDXGIKeyedMutex::ReleaseSync` (slot 9).
///
/// # Safety
/// `mutex` is a live `IDXGIKeyedMutex`.
unsafe fn release_sync(mutex: *mut c_void, key: u64) -> i32 {
    type ReleaseSync = unsafe extern "system" fn(*mut c_void, u64) -> i32;
    // SAFETY: `mutex` is a live IDXGIKeyedMutex whose slot 9 is ReleaseSync.
    let release: ReleaseSync = unsafe { com_method(mutex, SLOT_RELEASE_SYNC) };
    // SAFETY: the caller's guarantees.
    unsafe { release(mutex, key) }
}

/// `blog(LOG_ERROR, "%s (D3D11): Texture is not GDI compatible", func)` for
/// the GDI DC exports (`d3d11-subsystem.cpp.hpp:3327-3335`).
fn log_not_gdi_compatible(func: &'static CStr) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: the static format expects one `%s`; `func` is
        // NUL-terminated.
        unsafe {
            blog(
                d3d11::LOG_ERROR,
                textures_extras::LOG_TEXTURE_NOT_GDI_COMPATIBLE.as_ptr(),
                func.as_ptr(),
            );
        }
    }
}

/// Registers a freshly built `Texture2d` with the device's live list, the
/// rebuild registry and the device-free token gate, returning its handle.
///
/// # Safety
/// `device` is a live `device_create` handle.
unsafe fn finish_texture(device: *mut gs_device_t, texture: Box<Texture2d>) -> *mut gs_texture_t {
    let token = Box::into_raw(texture).cast::<gs_texture_t>();
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        state.live_textures.push(token);
        register_live_token(token);
        state
            .objects
            .register(super::rebuild_pure::ObjKind::Texture2d, token.cast());
    }
    token
}

impl Texture2d {
    /// C's opened-shared and wrapped `gs_texture_2d` constructors
    /// (`d3d11-texture2d.cpp.hpp:323-387`): adopts the owned COM reference
    /// `com_texture`, reads its descriptor and builds the shader-resource
    /// views.
    ///
    /// # Safety
    /// `device` is a live `device_create` handle and `com_texture` is a
    /// live `ID3D11Texture2D` COM reference owned by the caller.
    unsafe fn from_com(
        device: *mut gs_device_t,
        com_texture: *mut c_void,
        shared_handle: u32,
        is_shared: bool,
    ) -> Result<Box<Self>, HRError> {
        let mut td = pure::D3d11Texture2DDesc::default();
        // SAFETY: com_texture is a live ID3D11Texture2D.
        unsafe { texture2d_desc(com_texture, &mut td) };
        let format = pure::convert_dxgi_texture_format(td.format);
        let dxgi_format_resource = pure::convert_gs_texture_format_resource(format);
        let dxgi_format_view = pure::convert_gs_texture_format_view(format);
        let dxgi_format_view_linear = pure::convert_gs_texture_format_view_linear(format);
        let mut texture = Box::new(Self {
            device,
            texture_type: pure::GS_TEXTURE_2D,
            width: td.width,
            height: td.height,
            format,
            dxgi_format_view,
            dxgi_format_view_linear,
            texture: com_texture,
            gdi_surface: ptr::null_mut(),
            shader_res: ptr::null_mut(),
            shader_res_linear: ptr::null_mut(),
            render_target: [ptr::null_mut(); pure::MAX_RENDER_TARGETS],
            render_target_linear: [ptr::null_mut(); pure::MAX_RENDER_TARGETS],
            levels: 1,
            flags: 0,
            dxgi_format_resource,
            is_render_target: false,
            is_dynamic: false,
            is_shared,
            is_gdi_compatible: false,
            two_plane: false,
            chroma: false,
            paired_texture: ptr::null_mut(),
            gen_mipmaps: false,
            shared_handle,
            acquired: false,
            td,
            view_desc: pure::srv_desc(dxgi_format_view, 1, false),
            view_desc_linear: pure::srv_desc(dxgi_format_view_linear, 1, false),
            data: Vec::new(),
        });
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(device) };
        if d3d_device.is_null() {
            // The adopted `com_texture` is released by the Box drop.
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, 0));
        }
        // SAFETY: the texture and the device are live.
        unsafe { (*texture).init_resource_view(d3d_device)? };
        Ok(texture)
    }

    /// C's UV-plane constructor (`d3d11-texture2d.cpp.hpp:291-321`):
    /// AddRefs the Y plane's resource, reads its descriptor, and builds
    /// the chroma SRVs and render targets over the shared allocation.
    ///
    /// # Safety
    /// `device` is a live `device_create` handle and `com_texture` is the
    /// live `ID3D11Texture2D` of a NV12/P010 Y plane.
    pub(crate) unsafe fn from_chroma(
        device: *mut gs_device_t,
        com_texture: *mut c_void,
        flags: u32,
    ) -> Result<Box<Self>, HRError> {
        // SAFETY: per the contract above; C's ComPtr assignment AddRefs.
        unsafe { add_ref(com_texture) };
        let mut td = pure::D3d11Texture2DDesc::default();
        // SAFETY: com_texture is a live ID3D11Texture2D.
        unsafe { texture2d_desc(com_texture, &mut td) };
        let (format, dxgi_format, width, height, chroma) =
            textures_extras::uv_texture_fields(&to_extras_desc(&td), flags);
        let is_render_target = flags & pure::GS_RENDER_TARGET != 0;
        let mut texture = Box::new(Self {
            device,
            texture_type: pure::GS_TEXTURE_2D,
            width,
            height,
            format,
            dxgi_format_view: dxgi_format,
            dxgi_format_view_linear: dxgi_format,
            texture: com_texture,
            gdi_surface: ptr::null_mut(),
            shader_res: ptr::null_mut(),
            shader_res_linear: ptr::null_mut(),
            render_target: [ptr::null_mut(); pure::MAX_RENDER_TARGETS],
            render_target_linear: [ptr::null_mut(); pure::MAX_RENDER_TARGETS],
            levels: 1,
            flags,
            dxgi_format_resource: dxgi_format,
            is_render_target,
            is_dynamic: flags & pure::GS_DYNAMIC != 0,
            is_shared: flags & pure::GS_SHARED_FLAGS != 0,
            is_gdi_compatible: false,
            two_plane: true,
            chroma,
            paired_texture: ptr::null_mut(),
            gen_mipmaps: flags & pure::GS_BUILD_MIPMAPS != 0,
            shared_handle: pure::GS_INVALID_HANDLE,
            acquired: false,
            td,
            view_desc: pure::srv_desc(dxgi_format, 1, flags & pure::GS_BUILD_MIPMAPS != 0),
            view_desc_linear: pure::srv_desc(dxgi_format, 1, flags & pure::GS_BUILD_MIPMAPS != 0),
            data: Vec::new(),
        });
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(device) };
        if d3d_device.is_null() {
            return Err(HRError::new(pure::ERR_CREATE_2D_TEXTURE, 0));
        }
        // SAFETY: the texture and the device are live.
        unsafe { (*texture).init_resource_view(d3d_device)? };
        if is_render_target {
            // SAFETY: as above.
            unsafe { (*texture).init_render_targets(d3d_device)? };
        }
        Ok(texture)
    }
}

/// C's `device_texture_create_nv12` (`d3d11-subsystem.cpp.hpp:3481-3514`)
/// and `device_texture_create_p010` (`3516-3549`): the support gate runs
/// before the out-parameters are zeroed; the Y plane creates the single
/// NV12/P010 allocation and the UV plane AddRefs it.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `tex_y` and `tex_uv`
/// are NULL or valid out pointers.
unsafe fn create_planar_textures(
    device: *mut gs_device_t,
    tex_y: *mut *mut gs_texture_t,
    tex_uv: *mut *mut gs_texture_t,
    width: u32,
    height: u32,
    flags: u32,
    p010: bool,
) -> bool {
    if device.is_null() || tex_y.is_null() || tex_uv.is_null() {
        return false;
    }
    // SAFETY: device is live; scope the state borrow to the flag read.
    let supported = {
        let state = unsafe { d3d11::state(device) };
        if p010 {
            state.p010_supported
        } else {
            state.nv12_supported
        }
    };
    if !supported {
        return false;
    }
    let log_format = if p010 {
        textures_extras::LOG_P010_CREATE_HR
    } else {
        textures_extras::LOG_NV12_CREATE_HR
    };
    // SAFETY: the out pointers are non-NULL per the checks above.
    unsafe {
        *tex_y = ptr::null_mut();
        *tex_uv = ptr::null_mut();
    }
    let color_format = if p010 { pure::GS_R16 } else { pure::GS_R8 };
    let plane_y = match unsafe {
        Texture2d::create(
            device,
            width,
            height,
            color_format,
            1,
            ptr::null(),
            flags,
            pure::GS_TEXTURE_2D,
            false,
            true,
        )
    } {
        Ok(texture) => texture,
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(log_format, &error, device) };
            return false;
        }
    };
    // SAFETY: device is live and plane_y.texture is the live Y resource.
    let uv = match unsafe { Texture2d::from_chroma(device, plane_y.texture, flags) } {
        Ok(texture) => texture,
        Err(error) => {
            // `plane_y` drops here and releases the Y resource; the UV
            // constructor's AddRef is released by its own unwind.
            // SAFETY: device is live.
            unsafe { log_catch_error(log_format, &error, device) };
            return false;
        }
    };
    let y_ptr = Box::into_raw(plane_y);
    let uv_ptr = Box::into_raw(uv);
    // SAFETY: both boxes are live and uniquely owned here.
    unsafe {
        (*y_ptr).paired_texture = uv_ptr;
        (*uv_ptr).paired_texture = y_ptr;
    }
    let y_token = y_ptr.cast::<gs_texture_t>();
    let uv_token = uv_ptr.cast::<gs_texture_t>();
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        for token in [y_token, uv_token] {
            state.live_textures.push(token);
            register_live_token(token);
            state
                .objects
                .register(super::rebuild_pure::ObjKind::Texture2d, token.cast());
        }
        *tex_y = y_token;
        *tex_uv = uv_token;
    }
    true
}

/// C's `device_texture_create_nv12` (`d3d11-subsystem.cpp.hpp:3481-3514`):
/// NULL device, NULL out-parameter or unsupported format returns `false`;
/// an unsupported format leaves the out-parameters untouched.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `tex_y` and `tex_uv`
/// are NULL or valid out pointers.
pub(crate) unsafe fn device_texture_create_nv12(
    device: *mut gs_device_t,
    tex_y: *mut *mut gs_texture_t,
    tex_uv: *mut *mut gs_texture_t,
    width: u32,
    height: u32,
    flags: u32,
) -> bool {
    // SAFETY: per the contract above.
    unsafe { create_planar_textures(device, tex_y, tex_uv, width, height, flags, false) }
}

/// C's `device_texture_create_p010` (`d3d11-subsystem.cpp.hpp:3516-3549`):
/// the P010 twin of [`device_texture_create_nv12`].
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `tex_y` and `tex_uv`
/// are NULL or valid out pointers.
pub(crate) unsafe fn device_texture_create_p010(
    device: *mut gs_device_t,
    tex_y: *mut *mut gs_texture_t,
    tex_uv: *mut *mut gs_texture_t,
    width: u32,
    height: u32,
    flags: u32,
) -> bool {
    // SAFETY: per the contract above.
    unsafe { create_planar_textures(device, tex_y, tex_uv, width, height, flags, true) }
}

/// C's `device_stagesurface_create_nv12` / `_p010`
/// (`d3d11-subsystem.cpp.hpp:3551-3581`): no support gate; a NULL device
/// returns NULL silently and a creation failure logs the catch string.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
unsafe fn stagesurface_create_planar(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    p010: bool,
) -> *mut gs_stagesurf_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device is live per the contract above.
    match unsafe { StageSurface::create_planar(device, width, height, p010) } {
        Ok(surface) => {
            let token = Box::into_raw(surface).cast::<gs_stagesurf_t>();
            // SAFETY: device is live; scope the state borrow.
            unsafe {
                d3d11::state(device)
                    .objects
                    .register(super::rebuild_pure::ObjKind::StageSurface, token.cast());
            }
            token
        }
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(pure::LOG_STAGESURFACE_CREATE_FAILED, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `device_stagesurface_create_nv12`
/// (`d3d11-subsystem.cpp.hpp:3551-3565`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_stagesurface_create_nv12(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
) -> *mut gs_stagesurf_t {
    // SAFETY: per the contract above.
    unsafe { stagesurface_create_planar(device, width, height, false) }
}

/// C's `device_stagesurface_create_p010`
/// (`d3d11-subsystem.cpp.hpp:3567-3581`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_stagesurface_create_p010(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
) -> *mut gs_stagesurf_t {
    // SAFETY: per the contract above.
    unsafe { stagesurface_create_planar(device, width, height, true) }
}

/// C's `device_texture_create_gdi` (`d3d11-subsystem.cpp.hpp:3306-3323`):
/// NULL device returns NULL; a creation failure logs `LOG_GDI_CREATE_HR`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_texture_create_gdi(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
) -> *mut gs_texture_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device is live per the contract above.
    match unsafe {
        Texture2d::create(
            device,
            width,
            height,
            pure::GS_BGRA_UNORM,
            1,
            ptr::null(),
            pure::GS_RENDER_TARGET,
            pure::GS_TEXTURE_2D,
            true,
            false,
        )
    } {
        Ok(texture) => {
            // SAFETY: device is live.
            unsafe { finish_texture(device, texture) }
        }
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(textures_extras::LOG_GDI_CREATE_HR, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `gs_texture_get_dc` (`d3d11-subsystem.cpp.hpp:3337-3358`): NULL,
/// non-2D and non-GDI-compatible textures return NULL; a failed `GetDC`
/// also returns NULL instead of C's uninitialized handle.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn gs_texture_get_dc(tex: *mut gs_texture_t) -> *mut c_void {
    if !is_live_texture_token(tex) {
        return ptr::null_mut();
    }
    // SAFETY: the live-token gate above proves `tex` is a registered
    // Texture2d.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return ptr::null_mut();
    }
    // SAFETY: a registered 2D token is a live Texture2d.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if !texture.is_gdi_compatible {
        log_not_gdi_compatible(textures_extras::FUNC_GET_DC);
        return ptr::null_mut();
    }
    if texture.gdi_surface.is_null() {
        return ptr::null_mut();
    }
    type GetDc = unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> i32;
    // SAFETY: gdi_surface is a live IDXGISurface1 whose slot 11 is GetDC.
    let get_dc: GetDc = unsafe { com_method(texture.gdi_surface, SLOT_GET_DC) };
    let mut hdc: *mut c_void = ptr::null_mut();
    // SAFETY: gdi_surface is live and `hdc` is a valid out pointer; `1`
    // matches C's `GetDC(true, &hDC)`.
    let hr = unsafe { get_dc(texture.gdi_surface, 1, &mut hdc) };
    if hr < 0 {
        return ptr::null_mut();
    }
    hdc
}

/// C's `gs_texture_release_dc` (`d3d11-subsystem.cpp.hpp:3360-3368`): NULL,
/// non-2D and non-GDI-compatible textures are no-ops (the latter logs).
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn gs_texture_release_dc(tex: *mut gs_texture_t) {
    if !is_live_texture_token(tex) {
        return;
    }
    // SAFETY: the live-token gate above proves `tex` is a registered
    // Texture2d.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return;
    }
    // SAFETY: a registered 2D token is a live Texture2d.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if !texture.is_gdi_compatible {
        log_not_gdi_compatible(textures_extras::FUNC_RELEASE_DC);
        return;
    }
    if texture.gdi_surface.is_null() {
        return;
    }
    type ReleaseDc = unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32;
    // SAFETY: gdi_surface is a live IDXGISurface1 whose slot 12 is
    // ReleaseDC; C passes a NULL HDC.
    let release: ReleaseDc = unsafe { com_method(texture.gdi_surface, SLOT_RELEASE_DC) };
    // SAFETY: gdi_surface is live and the HRESULT is ignored as in C.
    let _ = unsafe { release(texture.gdi_surface, ptr::null_mut()) };
}

/// C's `device_texture_open_shared`
/// (`d3d11-subsystem.cpp.hpp:3370-3383`): NULL device or `GS_INVALID_HANDLE`
/// returns NULL; a failed open logs `LOG_OPEN_SHARED_HR`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_texture_open_shared(
    device: *mut gs_device_t,
    handle: u32,
) -> *mut gs_texture_t {
    if device.is_null() || handle == pure::GS_INVALID_HANDLE {
        return ptr::null_mut();
    }
    // SAFETY: device is live.
    let d3d_device = unsafe { d3d_device(device) };
    if d3d_device.is_null() {
        return ptr::null_mut();
    }
    let mut com_texture: *mut c_void = ptr::null_mut();
    // SAFETY: d3d_device is live and com_texture is a valid out pointer.
    let hr = unsafe {
        open_shared_resource(d3d_device, handle, &IID_ID3D11_TEXTURE2D, &mut com_texture)
    };
    let com_texture =
        match unsafe { check_create_hr(hr, com_texture, textures_extras::ERR_OPEN_SHARED_2D) } {
            Ok(com_texture) => com_texture,
            Err(error) => {
                // SAFETY: device is live.
                unsafe { log_catch_error(textures_extras::LOG_OPEN_SHARED_HR, &error, device) };
                return ptr::null_mut();
            }
        };
    // SAFETY: device is live and com_texture is the opened reference.
    match unsafe { Texture2d::from_com(device, com_texture, handle, true) } {
        Ok(texture) => {
            // SAFETY: device is live.
            unsafe { finish_texture(device, texture) }
        }
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(textures_extras::LOG_OPEN_SHARED_HR, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `device_texture_open_nt_shared`
/// (`d3d11-subsystem.cpp.hpp:3385-3398`): opens the NT handle through
/// `ID3D11Device1::OpenSharedResource1`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_texture_open_nt_shared(
    device: *mut gs_device_t,
    handle: u32,
) -> *mut gs_texture_t {
    if device.is_null() || handle == pure::GS_INVALID_HANDLE {
        return ptr::null_mut();
    }
    // SAFETY: device is live.
    let d3d_device = unsafe { d3d_device(device) };
    if d3d_device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: d3d_device is a live ID3D11Device.
    let device1 = match unsafe { query_interface_hr(d3d_device, &d3d11::IID_ID3D11_DEVICE1) } {
        Ok(device1) => device1,
        Err(hr) => {
            let error = HRError::new(textures_extras::ERR_OPEN_SHARED_2D, hr);
            // SAFETY: device is live.
            unsafe { log_catch_error(textures_extras::LOG_OPEN_NT_SHARED_HR, &error, device) };
            return ptr::null_mut();
        }
    };
    let mut com_texture: *mut c_void = ptr::null_mut();
    // SAFETY: device1 is a live ID3D11Device1 and com_texture is a valid
    // out pointer.
    let hr =
        unsafe { open_shared_resource1(device1, handle, &IID_ID3D11_TEXTURE2D, &mut com_texture) };
    // SAFETY: the QueryInterface reference is ours.
    unsafe { dxgi::release(device1) };
    let com_texture =
        match unsafe { check_create_hr(hr, com_texture, textures_extras::ERR_OPEN_SHARED_2D) } {
            Ok(com_texture) => com_texture,
            Err(error) => {
                // SAFETY: device is live.
                unsafe { log_catch_error(textures_extras::LOG_OPEN_NT_SHARED_HR, &error, device) };
                return ptr::null_mut();
            }
        };
    // SAFETY: device is live and com_texture is the opened reference.
    match unsafe { Texture2d::from_com(device, com_texture, handle, true) } {
        Ok(texture) => {
            // SAFETY: device is live.
            unsafe { finish_texture(device, texture) }
        }
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(textures_extras::LOG_OPEN_NT_SHARED_HR, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `device_texture_get_shared_handle`
/// (`d3d11-subsystem.cpp.hpp:3400-3409`): NULL, foreign and non-2D handles
/// return `GS_INVALID_HANDLE`; a non-shared texture does too.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn device_texture_get_shared_handle(tex: *mut gs_texture_t) -> u32 {
    if !is_live_texture_token(tex) {
        return pure::GS_INVALID_HANDLE;
    }
    // SAFETY: the live-token gate above proves `tex` is a registered
    // Texture2d.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return pure::GS_INVALID_HANDLE;
    }
    // SAFETY: a registered 2D token is a live Texture2d.
    let texture = unsafe { &*tex.cast::<Texture2d>() };
    if texture.is_shared {
        texture.shared_handle
    } else {
        pure::GS_INVALID_HANDLE
    }
}

/// C's `device_texture_wrap_obj` (`d3d11-subsystem.cpp.hpp:3411-3425`):
/// NULL device or object returns NULL; the wrapper AddRefs `obj` and
/// builds its shader-resource views.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `obj` is NULL or a
/// live `ID3D11Texture2D` COM object.
pub(crate) unsafe fn device_texture_wrap_obj(
    device: *mut gs_device_t,
    obj: *mut c_void,
) -> *mut gs_texture_t {
    if device.is_null() || obj.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: obj is a live COM object per the contract above; C's ComPtr
    // assignment AddRefs it.
    unsafe { add_ref(obj) };
    // SAFETY: device is live and `obj` carries the reference added above.
    match unsafe { Texture2d::from_com(device, obj, pure::GS_INVALID_HANDLE, false) } {
        Ok(texture) => {
            // SAFETY: device is live.
            unsafe { finish_texture(device, texture) }
        }
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(textures_extras::LOG_WRAP_OBJ_HR, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `device_texture_acquire_sync` (`d3d11-subsystem.cpp.hpp:3427-3448`):
/// NULL, foreign and non-2D handles return -1; an already-acquired texture
/// returns 0; a missing keyed-mutex interface returns -1; otherwise the
/// `AcquireSync` HRESULT maps through `extras::sync_result`.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn device_texture_acquire_sync(
    tex: *mut gs_texture_t,
    key: u64,
    milliseconds: u32,
) -> c_int {
    if !is_live_texture_token(tex) {
        return -1;
    }
    // SAFETY: the live-token gate above proves `tex` is a registered
    // Texture2d.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return -1;
    }
    // SAFETY: a registered 2D token is a live Texture2d.
    let texture = unsafe { &mut *tex.cast::<Texture2d>() };
    if texture.acquired {
        return 0;
    }
    if texture.texture.is_null() {
        // A released resource (e.g. after a failed rebuild) has no keyed
        // mutex to query.
        return -1;
    }
    // SAFETY: the texture resource is live.
    let mutex = match unsafe { query_interface_hr(texture.texture, &IID_IDXGI_KEYED_MUTEX) } {
        Ok(mutex) => mutex,
        Err(_) => return -1,
    };
    // SAFETY: mutex is a live IDXGIKeyedMutex.
    let hr = unsafe { acquire_sync(mutex, key, milliseconds) };
    // SAFETY: the QueryInterface reference is ours.
    unsafe { dxgi::release(mutex) };
    let result = textures_extras::sync_result(hr);
    if result == 0 {
        texture.acquired = true;
    }
    result
}

/// C's `device_texture_release_sync` (`d3d11-subsystem.cpp.hpp:3450-3475`):
/// NULL, foreign and non-2D handles return -1; a not-acquired texture
/// returns 0; a missing keyed-mutex interface returns -1; the texture is
/// unbound from the pipeline and `ReleaseSync`'s S_OK clears `acquired`.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
pub(crate) unsafe fn device_texture_release_sync(tex: *mut gs_texture_t, key: u64) -> c_int {
    if !is_live_texture_token(tex) {
        return -1;
    }
    // SAFETY: the live-token gate above proves `tex` is a registered
    // Texture2d.
    if unsafe { texture_type_of(tex) } != pure::GS_TEXTURE_2D {
        return -1;
    }
    // SAFETY: a registered 2D token is a live Texture2d.
    let texture = unsafe { &mut *tex.cast::<Texture2d>() };
    if !texture.acquired {
        return 0;
    }
    if texture.texture.is_null() {
        // A released resource (e.g. after a failed rebuild) has no keyed
        // mutex to query.
        return -1;
    }
    // SAFETY: the texture resource is live.
    let mutex = match unsafe { query_interface_hr(texture.texture, &IID_IDXGI_KEYED_MUTEX) } {
        Ok(mutex) => mutex,
        Err(_) => return -1,
    };
    if !texture.device.is_null() {
        // C's `device_texture_release_sync` unbinds the texture from the
        // pipeline state and clears the SRV slots it occupied
        // (`d3d11-subsystem.cpp.hpp:3465-3470`); unlike
        // `unbind_texture_from_device` it leaves render targets alone.
        // SAFETY: device is live and the texture resource is live.
        let srv_mask = unsafe {
            d3d11::state(texture.device)
                .core
                .pipeline_state
                .unbind_texture(tex.cast::<c_void>(), texture.texture)
        };
        if srv_mask != 0 {
            // SAFETY: device is live; scope the mutable borrow.
            unsafe { unbind_context_shader_resource_slots(d3d11::state(texture.device), srv_mask) };
        }
    }
    // SAFETY: mutex is a live IDXGIKeyedMutex.
    let hr = unsafe { release_sync(mutex, key) };
    // SAFETY: the QueryInterface reference is ours.
    unsafe { dxgi::release(mutex) };
    let result = textures_extras::release_result(hr);
    if result == 0 {
        texture.acquired = false;
    }
    result
}
