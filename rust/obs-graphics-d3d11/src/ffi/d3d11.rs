//! The Windows D3D11 device behind `device_create` / `device_destroy`: the
//! C backend's `gs_device` constructor and destructor
//! (`libobs-d3d11/d3d11-subsystem.cpp.hpp:900-922`) - `InitFactory`,
//! `InitAdapter` and `InitDevice`, and the `context->ClearState()` +
//! ComPtr-release teardown - called through the DXGI/D3D11 COM vtables and
//! `D3D11CreateDevice`. The vtable slots, the `D3D11CreateDevice` signature
//! and the enum values are verified against d3d11.h, d3dcommon.h and
//! dxgi.h 10.0.26100.0. The DXGI plumbing (`Guid`, `CreateDXGIFactory1`,
//! `blog`, `vtable_slot`, `release`) is shared with `dxgi.rs` rather than
//! duplicated.

use std::ffi::{CStr, c_int, c_void};

use super::blend::BlendState;
use super::dxgi;
use super::extras_pure as extras;
use super::swapchain_pure::{DeviceCore, MonitorColorInfo};
use super::textures_pure::{self as tp, RasterState, ZStencilState};
// SAFETY: Graphics lifecycle constants from exports.rs — fixed C codes for create/destroy results.
use super::exports::{
    GS_ERROR_NOT_SUPPORTED, GS_SUCCESS, gs_device_t, gs_indexbuffer_t, gs_rect, gs_samplerstate_t,
    gs_shader_t, gs_texture_t, gs_vertbuffer_t, gs_zstencil_t,
};

/// `IID_ID3D11Device1`: a04bfb29-08ef-43d6-a49c-a9bdbdcbe686 (`d3d11_1.h`).
pub(crate) const IID_ID3D11_DEVICE1: dxgi::Guid = dxgi::Guid {
    data1: 0xa04b_fb29,
    data2: 0x08ef,
    data3: 0x43d6,
    data4: [0xa4, 0x9c, 0xa9, 0xbd, 0xbd, 0xcb, 0xe6, 0x86],
};

/// `IDXGIAdapter::CheckInterfaceSupport` (slot 9).
const SLOT_CHECK_INTERFACE_SUPPORT: usize = 9;
/// `ID3D11Device::CheckFormatSupport` (slot 29).
const SLOT_CHECK_FORMAT_SUPPORT: usize = 29;
/// `ID3D11Device::CheckFeatureSupport` (slot 33).
const SLOT_CHECK_FEATURE_SUPPORT: usize = 33;

/// C's `featureLevels` array (`d3d11-subsystem.cpp.hpp:280-284`), in the
/// order C lists them; `D3D11CreateDevice` picks the first one the adapter
/// supports. `D3D_FEATURE_LEVEL` is a plain enum with MSVC's default
/// `int` underlying type (d3dcommon.h).
pub(crate) const FEATURE_LEVEL_11_0: c_int = 0xb000;
pub(crate) const FEATURE_LEVEL_10_1: c_int = 0xa100;
pub(crate) const FEATURE_LEVEL_10_0: c_int = 0xa000;

/// `D3D_DRIVER_TYPE_UNKNOWN` (d3dcommon.h): C passes it and lets DXGI pick
/// the adapter's own driver (`d3d11-subsystem.cpp.hpp:619`).
pub(crate) const D3D_DRIVER_TYPE_UNKNOWN: c_int = 0;

/// `D3D11_CREATE_DEVICE_BGRA_SUPPORT` (d3d11.h): C's only create flag
/// (`d3d11-subsystem.cpp.hpp:602`).
pub(crate) const D3D11_CREATE_DEVICE_BGRA_SUPPORT: u32 = 0x20;

/// `D3D11_SDK_VERSION` (d3d11.h): C passes it unchanged.
pub(crate) const D3D11_SDK_VERSION: u32 = 7;

/// `DXGI_ADAPTER_DESC` through `IDXGIAdapter::GetDesc`.
///
/// # Safety
/// `adapter` is a live `IDXGIAdapter` and `desc` a writable out pointer.
unsafe fn adapter_get_desc(adapter: *mut c_void, desc: &mut dxgi::AdapterDesc) -> i32 {
    type GetDesc = unsafe extern "system" fn(*mut c_void, *mut dxgi::AdapterDesc) -> i32;
    // SAFETY: `adapter` is a live COM object with slot 8.
    let get_desc: GetDesc =
        unsafe { std::mem::transmute(dxgi::vtable_slot(adapter, dxgi::SLOT_GET_DESC)) };
    // SAFETY: the caller's guarantees.
    unsafe { get_desc(adapter, desc) }
}

/// `IDXGIAdapter::CheckInterfaceSupport` (slot 9), returning the UMD
/// version in `umd` on success.
///
/// # Safety
/// `adapter` is a live `IDXGIAdapter`, `iid` a live GUID and `umd` a
/// writable out pointer.
unsafe fn check_interface_support(adapter: *mut c_void, iid: &dxgi::Guid, umd: &mut i64) -> i32 {
    type CheckInterfaceSupport =
        unsafe extern "system" fn(*mut c_void, *const dxgi::Guid, *mut i64) -> i32;
    // SAFETY: `adapter` is a live IDXGIAdapter with slot 9.
    let check: CheckInterfaceSupport =
        unsafe { std::mem::transmute(dxgi::vtable_slot(adapter, SLOT_CHECK_INTERFACE_SUPPORT)) };
    // SAFETY: the caller's guarantees.
    unsafe { check(adapter, iid, umd) }
}

/// `ID3D11Device::CheckFeatureSupport` (slot 33).
///
/// # Safety
/// `device` is a live `ID3D11Device`, `data` is writable for `size` bytes.
unsafe fn check_feature_support(
    device: *mut c_void,
    feature: i32,
    data: &mut extras::D3d11FeatureDataD3d11Options,
) -> i32 {
    type CheckFeatureSupport = unsafe extern "system" fn(*mut c_void, i32, *mut c_void, u32) -> i32;
    // SAFETY: `device` is a live ID3D11Device with slot 33.
    let check: CheckFeatureSupport =
        unsafe { std::mem::transmute(dxgi::vtable_slot(device, SLOT_CHECK_FEATURE_SUPPORT)) };
    // SAFETY: the caller's guarantees; the options layout is 56 bytes.
    unsafe {
        check(
            device,
            feature,
            (data as *mut extras::D3d11FeatureDataD3d11Options).cast(),
            std::mem::size_of::<extras::D3d11FeatureDataD3d11Options>() as u32,
        )
    }
}

/// C's `CheckFormat` (`d3d11-subsystem.cpp.hpp:571-577`): the device
/// check must succeed and report both `TEXTURE2D` and `RENDER_TARGET`.
///
/// # Safety
/// `device` is a live `ID3D11Device`.
unsafe fn check_format(device: *mut c_void, format: i32) -> bool {
    type CheckFormatSupport = unsafe extern "system" fn(*mut c_void, i32, *mut u32) -> i32;
    // SAFETY: `device` is a live ID3D11Device with slot 29.
    let check: CheckFormatSupport =
        unsafe { std::mem::transmute(dxgi::vtable_slot(device, SLOT_CHECK_FORMAT_SUPPORT)) };
    let mut support = 0u32;
    // SAFETY: `device` is live and `support` is a valid out pointer.
    let hr = unsafe { check(device, format, &mut support) };
    extras::check_format_supported(
        hr,
        support,
        extras::D3D11_FORMAT_SUPPORT_TEXTURE2D | extras::D3D11_FORMAT_SUPPORT_RENDER_TARGET,
    )
}

// `ID3D11DeviceContext::ClearState` is vtable slot 110:
// ID3D11DeviceContextVtbl in d3d11.h has 115 methods and ClearState is the
// 111th (zero-based 110).
pub(crate) const SLOT_CLEAR_STATE: usize = 110;

/// `LOG_ERROR` (`libobs/util/base.h:48`).
pub(crate) const LOG_ERROR: c_int = 100;

#[link(name = "d3d11")]
unsafe extern "system" {
    pub(crate) fn D3D11CreateDevice(
        p_adapter: *mut c_void,
        driver_type: c_int,
        software: *mut c_void,
        flags: u32,
        p_feature_levels: *const c_int,
        feature_levels: u32,
        sdk_version: u32,
        pp_device: *mut *mut c_void,
        p_feature_level: *mut c_int,
        pp_immediate_context: *mut *mut c_void,
    ) -> i32;
}

/// The state behind a `gs_device_t` handle: the COM references the C
/// `gs_device` holds (its destructor releases them in reverse declaration
/// order), the adapter index C stores as `adpIdx`
/// (`d3d11-subsystem.hpp:963-968`), which the device-loss rebuild path
/// reads (`d3d11-rebuild.cpp.hpp:500`), and the vertex-buffer, blend,
/// sampler-slot, raster/z-stencil, viewport and projection state the
/// boot-path and #7423 exports keep (`d3d11-subsystem.hpp:972-1020`).
pub(crate) struct DeviceState {
    pub(crate) factory: *mut c_void,
    pub(crate) adapter: *mut c_void,
    pub(crate) device: *mut c_void,
    pub(crate) context: *mut c_void,
    // C stores the adapter index as `adpIdx` (`d3d11-subsystem.hpp:963-968`),
    // which `RebuildDevice` reads to re-enumerate the same adapter.
    pub(crate) adapter_idx: u32,
    /// C's `curVertexBuffer`: the buffer `device_load_vertexbuffer` last
    /// stored.
    pub(crate) cur_vertex_buffer: *mut gs_vertbuffer_t,
    /// C's `lastVertexBuffer`: the buffer the last draw bound; only
    /// `gs_vertexbuffer_destroy` clears it in this slice.
    pub(crate) last_vertex_buffer: *mut gs_vertbuffer_t,
    /// C's `curVertexShader` / `lastVertexShader`
    /// (`d3d11-subsystem.hpp:982-983`): the shader `device_load_vertexshader`
    /// last stored and the one the last draw bound.
    pub(crate) cur_vertex_shader: *mut gs_shader_t,
    pub(crate) last_vertex_shader: *mut gs_shader_t,
    /// C's `curPixelShader` (`d3d11-subsystem.hpp:987`).
    pub(crate) cur_pixel_shader: *mut gs_shader_t,
    /// C's `curIndexBuffer` (`d3d11-subsystem.hpp:1010`).
    pub(crate) cur_index_buffer: *mut gs_indexbuffer_t,
    /// C's `curTopology` (`d3d11-subsystem.hpp:1011`): the last topology
    /// `IASetPrimitiveTopology` bound.
    pub(crate) cur_topology: i32,
    /// C's `curViewMatrix`, `curProjMatrix` and `curViewProjMatrix`
    /// (`d3d11-subsystem.hpp:1015-1018`).
    pub(crate) cur_view_matrix: [f32; 16],
    pub(crate) cur_view_proj_matrix: [f32; 16],
    /// C's cached `ID3D11DepthStencilState`, `ID3D11RasterizerState` and
    /// `ID3D11BlendState` COM objects and their cache entries
    /// (`d3d11-subsystem.hpp:1002-1009, 1020-1022`). These do not hold a
    /// separate reference beyond the cache entry.
    pub(crate) cur_depth_stencil_state: *mut c_void,
    pub(crate) cur_raster_state: *mut c_void,
    pub(crate) cur_blend_state: *mut c_void,
    pub(crate) zstencil_states: Vec<(ZStencilState, *mut c_void)>,
    pub(crate) raster_states: Vec<(RasterState, *mut c_void)>,
    pub(crate) blend_states: Vec<(BlendState, *mut c_void)>,
    /// C's `blendState` (`d3d11-subsystem.hpp:848-876`).
    pub(crate) blend_state: BlendState,
    /// C's `blendStateChanged`, set by the blend setters (the writes count
    /// as uses); the draw slice consumes it to rebuild the blend state.
    pub(crate) blend_state_changed: bool,
    /// C's `curSamplers[GS_MAX_TEXTURES]` (`d3d11-subsystem.hpp:989`):
    /// the sampler state `device_load_samplerstate` last stored per unit.
    pub(crate) cur_samplers: [*mut gs_samplerstate_t; tp::GS_MAX_TEXTURES],
    /// C's `rasterState` / `rasterStateChanged`
    /// (`d3d11-subsystem.hpp:935-942, 1001`): set by `device_set_cull_mode`
    /// and `device_set_scissor_rect`; the draw slice consumes the flag.
    pub(crate) raster_state: RasterState,
    pub(crate) raster_state_changed: bool,
    /// C's `zstencilState` / `zstencilStateChanged`
    /// (`d3d11-subsystem.hpp:889-933, 1000`): set by the depth/stencil
    /// setters; the draw slice consumes the flag.
    pub(crate) zstencil_state: ZStencilState,
    pub(crate) zstencil_state_changed: bool,
    /// C's `viewport` (`d3d11-subsystem.hpp:1014`): `device_set_viewport`
    /// stores it, `device_get_viewport` returns it.
    pub(crate) viewport: gs_rect,
    /// C's `projStack` and `curProjMatrix`
    /// (`d3d11-subsystem.hpp:1016-1018`): `device_ortho`/`device_frustum`
    /// write the matrix, `device_projection_push`/`pop` save and restore it.
    pub(crate) proj_stack: Vec<[f32; 16]>,
    pub(crate) cur_proj_matrix: [f32; 16],
    /// The live heap `gs_texture_t` handles from `device_texture_create`.
    /// Render-target, clear and SRV paths use it to recognise a real 2D
    /// texture without dereferencing a foreign token (the C backend's
    /// `gs_texture_2d *curRenderTarget` is only ever assigned validated
    /// handles; issue section 2).
    pub(crate) live_textures: Vec<*mut gs_texture_t>,
    /// The live heap `gs_texture_t` handles from `device_voltexture_create`
    /// (C's `GS_TEXTURE_3D`). `device_load_texture`, `get_texture_resource`
    /// and the SRV unbind path use it to recognise a volume texture without
    /// dereferencing a foreign token.
    pub(crate) live_textures3d: Vec<*mut gs_texture_t>,
    /// The live heap `gs_zstencil_t` handles from `device_zstencil_create`.
    /// `zstencil_view` and `set_render_target_internal` use it to recognise
    /// a standalone depth-stencil without dereferencing a foreign or stale
    /// token (the swap chain's embedded `swap_zs` is validated separately).
    pub(crate) live_zstencils: Vec<*mut gs_zstencil_t>,
    /// C's render-target, sRGB, swap-chain and SRV-slot subset of
    /// `gs_device` (`d3d11-subsystem.hpp:972-998`).
    pub(crate) core: DeviceCore,
    /// C's `monitor_to_hdr` cache (`d3d11-subsystem.cpp.hpp:1025`): keyed
    /// by `HMONITOR` address.
    pub(crate) monitor_to_hdr: Vec<(usize, MonitorColorInfo)>,
    /// C's `gs_obj` list (`d3d11-subsystem.hpp:350-376`): every live object
    /// registered in creation order, walked newest-first by `RebuildDevice`.
    pub(crate) objects: super::rebuild_pure::ObjRegistry,
    /// Set when a `RebuildDevice` pass failed and logged its `bcrash` line:
    /// later rebuild attempts return immediately (the C backend would have
    /// aborted the host).
    pub(crate) rebuild_failed: bool,
    /// C's `InitDevice` NV12/P010 feature gate
    /// (`d3d11-subsystem.cpp.hpp:655-681`); published after the
    /// `HasBadNV12Output` draw/readback probe when the device qualifies.
    pub(crate) nv12_supported: bool,
    pub(crate) p010_supported: bool,
    /// C's `fastClearSupported`: set only after the WARP, `ID3D11Device1`
    /// and extended-resource-sharing gates pass.
    pub(crate) fast_clear_supported: bool,
    /// C's `loss_callbacks` vector (`d3d11-subsystem.hpp:1022`).
    pub(crate) loss_callbacks: extras::LossCallbackRegistry,
    /// Per-device replacement for C's file-static duplicator map.
    pub(crate) duplicators: extras::DuplicatorRegistry<*mut super::exports::gs_duplicator_t>,
}

/// The state behind a live `gs_device_t` handle.
///
/// # Safety
/// `device` is a live handle from `create` that `destroy` has not freed.
pub(crate) unsafe fn state<'a>(device: *mut gs_device_t) -> &'a mut DeviceState {
    // SAFETY: per the caller's contract the handle came from `create`'s
    // `Box::into_raw` and is not freed yet.
    unsafe { &mut *device.cast::<DeviceState>() }
}

/// `device_create`'s body: C's `gs_device` constructor
/// (`d3d11-subsystem.cpp.hpp:900-917`) minus the deferred parts - the
/// identity matrices, viewport, texture/sampler arrays and
/// `device_set_render_target(this, NULL, NULL)` are no-ops or defaults on
/// a fresh device, and `LogD3DAdapters` / `CreateShaderCacheDirectory` land
/// with a later slice. `InitFactory`, `InitAdapter` and `InitDevice` run in
/// C's order; every failure releases what was acquired, logs C's
/// `blog(LOG_ERROR, "device_create (D3D11): %s (%08lX)", ...)`, leaves
/// `*p_device` NULL and returns `GS_ERROR_NOT_SUPPORTED`, so a failed
/// create allocates nothing (`d3d11-subsystem.cpp.hpp:1431-1455`).
///
/// # Safety
/// `p_device` is a valid out-param; C writes the handle there unchecked.
#[allow(clippy::too_many_lines, reason = "mirrors the long C InitDevice body")]
pub(crate) unsafe fn create(p_device: *mut *mut gs_device_t, adapter: u32) -> c_int {
    // C runs CreateShaderCacheDirectory() in `device_create` before
    // constructing `gs_device` (`d3d11-subsystem.cpp.hpp:1566-1571`).
    super::shaders::create_shader_cache_directory();

    // InitFactory (C lines 264-270): C's FAILED(hr) is hr < 0.
    let mut factory: *mut c_void = std::ptr::null_mut();
    // SAFETY: a valid IID and an out-pointer; on success we own `factory`.
    let hr = unsafe { dxgi::CreateDXGIFactory1(&dxgi::IID_IDXGI_FACTORY1, &mut factory) };
    if hr < 0 || factory.is_null() {
        // SAFETY: p_device is valid (per # Safety above), unsupported() writes NULL here matching C parity.
        return unsafe { unsupported(c"Failed to create DXGIFactory", hr, p_device) };
    }

    // InitAdapter (C lines 272-278).
    // SAFETY: `factory` is a live IDXGIFactory1; its vtable has slot 12.
    let enum_adapters1: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(dxgi::vtable_slot(factory, dxgi::SLOT_ENUM_ADAPTERS1)) };
    let mut adapter_ptr: *mut c_void = std::ptr::null_mut();
    // SAFETY: a live factory and an out-pointer; on success we own
    // `adapter_ptr`.
    let hr = unsafe { enum_adapters1(factory, adapter, &mut adapter_ptr) };
    if hr < 0 || adapter_ptr.is_null() {
        // SAFETY: we own one reference each to `factory`, which will be released before returning error.
        unsafe { dxgi::release(factory) };
        // SAFETY: p_device is valid per # Safety block above; unsupported logs HRESULT and writes NULL matching C's UnsupportedHWError catch at d3d11-subsystem.cpp.hpp:1444-1446.
        return unsafe { unsupported(c"Failed to enumerate DXGIAdapter", hr, p_device) };
    }

    // InitDevice (C lines 591-678): C passes its `featureLevels` array and
    // `device.Assign()` / `context.Assign()` out-params, and initializes
    // `levelUsed` to `D3D_FEATURE_LEVEL_10_0` (line 595). C logs the
    // feature level used; that log lands with the later slices that read
    // it. D3D11CreateDevice hands back the device and the immediate
    // context directly, so no QueryInterface and no IID is needed here.
    let feature_levels = [FEATURE_LEVEL_11_0, FEATURE_LEVEL_10_1, FEATURE_LEVEL_10_0];
    let mut device: *mut c_void = std::ptr::null_mut();
    let mut context: *mut c_void = std::ptr::null_mut();
    let mut level_used: c_int = FEATURE_LEVEL_10_0;
    // SAFETY: a live adapter (or NULL, which DXGI accepts for
    // D3D_DRIVER_TYPE_UNKNOWN), a static feature-level array, and valid
    // out-params; on success we own `device` and `context`.
    let hr = unsafe {
        D3D11CreateDevice(
            adapter_ptr,
            D3D_DRIVER_TYPE_UNKNOWN,
            std::ptr::null_mut(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            feature_levels.as_ptr(),
            feature_levels.len() as u32,
            D3D11_SDK_VERSION,
            &mut device,
            &mut level_used,
            &mut context,
        )
    };
    if hr < 0 || device.is_null() || context.is_null() {
        // SAFETY: we own one reference each to `adapter_ptr` and `factory`, both must be released before returning error.
        unsafe {
            dxgi::release(adapter_ptr);
            dxgi::release(factory);
        }
        // SAFETY: p_device is valid per # Safety block above; unsupported logs HRESULT and writes NULL matching C's UnsupportedHWError catch at d3d11-subsystem.cpp.hpp:1444-1446.
        return unsafe { unsupported(c"Failed to create device", hr, p_device) };
    }

    // Raw `InitDevice` capabilities first (WARP, ID3D11Device1 +
    // ExtendedResourceSharing, CheckFormat, fast-clear). The bad-output
    // probe needs a published `DeviceState` (live registries, pipeline
    // state), so it runs after the box exists and before `*p_device`.
    // SAFETY: `device` and `adapter_ptr` are live.
    let (raw, fast_clear_supported) = unsafe { probe_optional_features_raw(device, adapter_ptr) };
    // SAFETY: `p_device` is a valid out-param; the box owns the state and
    // `device_destroy` frees exactly what this allocates. `gs_device_t` is
    // C's opaque handle type, so the allocation crosses as a plain object
    // pointer.
    let device_handle: *mut gs_device_t = Box::into_raw(Box::new(DeviceState {
        factory,
        adapter: adapter_ptr,
        device,
        context,
        adapter_idx: adapter,
        cur_vertex_buffer: std::ptr::null_mut(),
        last_vertex_buffer: std::ptr::null_mut(),
        cur_vertex_shader: std::ptr::null_mut(),
        last_vertex_shader: std::ptr::null_mut(),
        cur_pixel_shader: std::ptr::null_mut(),
        cur_index_buffer: std::ptr::null_mut(),
        cur_topology: 0,
        cur_view_matrix: tp::identity_matrix(),
        cur_view_proj_matrix: tp::identity_matrix(),
        cur_depth_stencil_state: std::ptr::null_mut(),
        cur_raster_state: std::ptr::null_mut(),
        cur_blend_state: std::ptr::null_mut(),
        zstencil_states: Vec::new(),
        raster_states: Vec::new(),
        blend_states: Vec::new(),
        blend_state: BlendState::default(),
        blend_state_changed: true,
        core: DeviceCore::default(),
        cur_samplers: [std::ptr::null_mut(); tp::GS_MAX_TEXTURES],
        raster_state: RasterState::default(),
        raster_state_changed: true,
        zstencil_state: ZStencilState::default(),
        zstencil_state_changed: true,
        viewport: gs_rect::default(),
        proj_stack: Vec::new(),
        cur_proj_matrix: tp::identity_matrix(),
        live_textures: Vec::new(),
        live_textures3d: Vec::new(),
        live_zstencils: Vec::new(),
        monitor_to_hdr: Vec::new(),
        objects: super::rebuild_pure::ObjRegistry::new(),
        rebuild_failed: false,
        nv12_supported: false,
        p010_supported: false,
        fast_clear_supported,
        loss_callbacks: extras::LossCallbackRegistry::new(),
        duplicators: extras::DuplicatorRegistry::new(),
    }))
    .cast();
    if raw.qualifies && raw.nv12_format_ok {
        // SAFETY: `device_handle` is the freshly boxed live state.
        let bad = unsafe { super::probe::has_bad_nv12_output(device_handle) };
        let (nv12, p010) = extras::nv12_feature_gate(
            raw.vendor_id,
            raw.device_id,
            raw.has_device1,
            raw.check_feature_ok,
            raw.extended_sharing,
            raw.nv12_format_ok,
            bad,
            raw.p010_format_ok,
        );
        let state_ptr = unsafe { state(device_handle) };
        state_ptr.nv12_supported = nv12;
        state_ptr.p010_supported = p010;
    }
    // SAFETY: `p_device` is a valid out-param.
    unsafe {
        *p_device = device_handle;
    }
    GS_SUCCESS
}

struct RawCapabilities {
    vendor_id: u32,
    device_id: u32,
    has_device1: bool,
    check_feature_ok: bool,
    extended_sharing: bool,
    nv12_format_ok: bool,
    p010_format_ok: bool,
    qualifies: bool,
}

/// Raw `InitDevice` capabilities (`d3d11-subsystem.cpp.hpp:600-678`,
/// `:702-725`): WARP short-circuit, `ID3D11Device1` + extended resource
/// sharing, `CheckFormat(NV12)` / `CheckFormat(P010)`, fast-clear. C's
/// early `return`s keep the device when `ID3D11Device1` is missing or
/// extended sharing is unavailable, leaving the planar formats and
/// fast-clear off; this mirrors that and never fails `create`.
///
/// # Safety
/// `device` is the live `ID3D11Device` just created and `adapter` the live
/// `IDXGIAdapter` it was created on.
unsafe fn probe_optional_features_raw(
    device: *mut c_void,
    adapter: *mut c_void,
) -> (RawCapabilities, bool) {
    let mut adapter_desc: dxgi::AdapterDesc = unsafe { std::mem::zeroed() };
    // SAFETY: `adapter` is a live IDXGIAdapter and `adapter_desc` is a
    // writable out pointer; a failed GetDesc leaves the zeroed desc.
    let _ = unsafe { adapter_get_desc(adapter, &mut adapter_desc) };
    let mut umd = 0i64;
    // SAFETY: `adapter` is live, the IID is static and `umd` is a
    // writable out pointer.
    let interface_hr =
        unsafe { check_interface_support(adapter, &dxgi::IID_IDXGI_DEVICE, &mut umd) };
    let driver_version = if interface_hr >= 0 { umd as u64 } else { 0 };
    let all_off = |vendor_id: u32, device_id: u32| RawCapabilities {
        vendor_id,
        device_id,
        has_device1: false,
        check_feature_ok: false,
        extended_sharing: false,
        nv12_format_ok: false,
        p010_format_ok: false,
        qualifies: false,
    };
    let is_warp = adapter_desc.vendor_id == extras::WARP_VENDOR_ID
        && adapter_desc.device_id == extras::WARP_DEVICE_ID;
    if is_warp {
        return (
            all_off(adapter_desc.vendor_id, adapter_desc.device_id),
            false,
        );
    }
    // C's `ComQIPtr<ID3D11Device1>` failing returns from InitDevice without
    // failing device creation (`d3d11-subsystem.cpp.hpp:710-713`).
    // SAFETY: `device` is the live ID3D11Device just created.
    let Ok(device1) = (unsafe { super::textures::query_interface_hr(device, &IID_ID3D11_DEVICE1) })
    else {
        return (
            all_off(adapter_desc.vendor_id, adapter_desc.device_id),
            false,
        );
    };
    let mut options = extras::D3d11FeatureDataD3d11Options::default();
    let feature_hr = unsafe {
        check_feature_support(device1, extras::D3D11_FEATURE_D3D11_OPTIONS, &mut options)
    };
    let check_feature_ok = feature_hr >= 0;
    let extended_sharing = check_feature_ok && options.extended_resource_sharing != 0;
    let mut nv12_format_ok = false;
    let mut p010_format_ok = false;
    if extended_sharing {
        // SAFETY: `device` is live and the format values are
        // DXGI_FORMAT constants.
        nv12_format_ok = unsafe { check_format(device, extras::DXGI_FORMAT_NV12) };
        p010_format_ok =
            nv12_format_ok && unsafe { check_format(device, extras::DXGI_FORMAT_P010) };
    }
    let qualifies = extended_sharing;
    let fast_clear_supported = if qualifies {
        extras::fast_clear_supported(adapter_desc.vendor_id, driver_version)
    } else {
        false
    };
    // SAFETY: the QueryInterface reference is released.
    unsafe { dxgi::release(device1) };
    (
        RawCapabilities {
            vendor_id: adapter_desc.vendor_id,
            device_id: adapter_desc.device_id,
            has_device1: true,
            check_feature_ok,
            extended_sharing,
            nv12_format_ok,
            p010_format_ok,
            qualifies,
        },
        fast_clear_supported,
    )
}

/// `device_destroy`'s body: C's `delete device`
/// (`d3d11-subsystem.cpp.hpp:1457-1460`) - the destructor calls
/// `context->ClearState()` and the ComPtr members release in reverse
/// declaration order (context, device, adapter, factory). C's `delete
/// nullptr` is a no-op, so a NULL handle is too.
///
/// # Safety
/// `device` is NULL or a pointer this module's `create` handed out through
/// `Box::into_raw` and not yet freed.
pub(crate) unsafe fn destroy(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: `device` is live; duplicators own textures that must be
    // unbound and destroyed before the context and device go away.
    unsafe { super::duplicator::destroy_all(device) };
    // SAFETY: the caller guarantees `device` came from `create`'s
    // Box::into_raw and is not freed yet, so this Box takes ownership of
    // the allocation and its members.
    let state: Box<DeviceState> = unsafe { Box::from_raw(device.cast()) };
    // C's destructor: context->ClearState() first, then the ComPtrs
    // release.
    // SAFETY: `state.context` is NULL or a live ID3D11DeviceContext; its
    // vtable has slot 110.
    if !state.context.is_null() {
        let clear_state: unsafe extern "system" fn(*mut c_void) =
            unsafe { std::mem::transmute(dxgi::vtable_slot(state.context, SLOT_CLEAR_STATE)) };
        // SAFETY: as above; ClearState takes only `this`.
        unsafe { clear_state(state.context) };
    }
    // SAFETY: we own one reference to each COM object.
    unsafe {
        // C's ComPtr cache entries release their COM objects when the vectors
        // are destroyed, after ClearState and before context/device/adapter.
        let cached_states = state
            .zstencil_states
            .iter()
            .map(|(_, ptr)| *ptr)
            .chain(state.raster_states.iter().map(|(_, ptr)| *ptr))
            .chain(state.blend_states.iter().map(|(_, ptr)| *ptr));
        for ptr in cached_states {
            if !ptr.is_null() {
                // SAFETY: each cache entry owns one COM reference.
                dxgi::release(ptr);
            }
        }
        for object in [state.context, state.device, state.adapter] {
            if !object.is_null() {
                // SAFETY: each non-NULL field owns one COM reference.
                dxgi::release(object);
            }
        }
        if !state.factory.is_null() {
            dxgi::release(state.factory);
        }
    }
    // `state` drops here, freeing the allocation the Box took ownership
    // of.
}

/// C's `UnsupportedHWError` catch in `device_create`: log the message and
/// HRESULT at `LOG_ERROR` and report `GS_ERROR_NOT_SUPPORTED`, leaving
/// `*p_device` NULL so there is nothing for `device_destroy` to free
/// (`d3d11-subsystem.cpp.hpp:1444-1446, 1453`).
///
/// # Safety
/// `p_device` is a valid out-param; C writes the handle there unchecked.
unsafe fn unsupported(message: &'static CStr, hr: i32, p_device: *mut *mut gs_device_t) -> c_int {
    // C logs through obs.dll's `blog`; standalone in the tests the warning
    // is skipped (see `dxgi::blog`).
    if let Some(blog) = dxgi::blog() {
        // SAFETY: a static format, the error's message and the HRESULT;
        // `blog` is `void blog(int, const char *, ...)`.
        unsafe {
            blog(
                LOG_ERROR,
                c"device_create (D3D11): %s (%08lX)".as_ptr(),
                message.as_ptr(),
                hr as u32,
            );
        }
    }
    // SAFETY: `p_device` is a valid out-param; C parity: a failed create
    // leaves *p_device NULL.
    unsafe { *p_device = std::ptr::null_mut() };
    GS_ERROR_NOT_SUPPORTED
}

/// C's `device_nv12_available` (`d3d11-subsystem.cpp.hpp:3274-3277`):
/// NULL returns false instead of dereferencing.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_nv12_available(device: *mut gs_device_t) -> bool {
    if device.is_null() {
        return false;
    }
    // SAFETY: device is live per the contract above.
    unsafe { state(device) }.nv12_supported
}

/// C's `device_p010_available` (`d3d11-subsystem.cpp.hpp:3279-3282`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_p010_available(device: *mut gs_device_t) -> bool {
    if device.is_null() {
        return false;
    }
    // SAFETY: device is live per the contract above.
    unsafe { state(device) }.p010_supported
}

/// C's `device_can_adapter_fast_clear` (`d3d11-subsystem.cpp.hpp:3620-3623`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_can_adapter_fast_clear(device: *mut gs_device_t) -> bool {
    if device.is_null() {
        return false;
    }
    // SAFETY: device is live per the contract above.
    unsafe { state(device) }.fast_clear_supported
}

/// C's `device_register_loss_callbacks`
/// (`d3d11-subsystem.cpp.hpp:3583-3586`): appends a copy of `*callbacks`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `callbacks` is NULL
/// or a readable `gs_device_loss`.
pub(crate) unsafe fn device_register_loss_callbacks(
    device: *mut gs_device_t,
    callbacks: *const extras::gs_device_loss,
) {
    if device.is_null() || callbacks.is_null() {
        return;
    }
    // SAFETY: callbacks is readable per the contract above.
    let callback = unsafe { *callbacks };
    // SAFETY: device is live per the contract above.
    unsafe { state(device) }.loss_callbacks.register(callback);
}

/// C's `device_unregister_loss_callbacks`
/// (`d3d11-subsystem.cpp.hpp:3588-3596`): erases the first callback whose
/// `data` matches; a NULL `data` is a valid key and an unmatched key is a
/// no-op.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `data` is opaque.
pub(crate) unsafe fn device_unregister_loss_callbacks(device: *mut gs_device_t, data: *mut c_void) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live per the contract above.
    unsafe { state(device) }.loss_callbacks.unregister(data);
}
