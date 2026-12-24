//! The Windows swap chain, render-target and frame-lifecycle exports: the C
//! backend's `gs_swap_chain` / `gs_zstencil_buffer` heap objects and the
//! `gs_device` methods that drive them (`libobs-d3d11/
//! d3d11-subsystem.cpp.hpp:55-270`, `d3d11-zstencilbuffer.cpp.hpp:1-60`),
//! called through the DXGI/D3D11 COM vtables.
//!
//! The device-free bookkeeping (format and color-space decisions, the
//! swap-desc/desc structs, the render-target state machine, resize
//! dimensions, the pipeline-state mask) lives in `swapchain_pure.rs` so the
//! Tier 1 tests can include it with `#[path]`; this file holds only the COM
//! calls, the Win32 monitor queries and the `extern "C"` bodies.
//!
//! The vtable slots, IIDs, struct layouts and Win32 constants are verified
//! against dxgi.h, dxgi1_2.h, dxgi1_3.h, dxgi1_4.h, dxgi1_6.h, d3d11.h,
//! wingdi.h and winuser.h 10.0.26100.0. The DXGI plumbing (`Guid`,
//! `CreateDXGIFactory1`, `blog`, `vtable_slot`, `release`) is shared with
//! `dxgi.rs` rather than duplicated.
#![allow(
    unsafe_code,
    reason = "the COM vtables, Win32 monitor queries and the gs_exports \
              C ABI surface are all unsafe"
)]

use std::ffi::{CStr, c_int, c_void};
use std::ptr;

use super::d3d11::{self, DeviceState};
use super::dxgi;
use super::exports::{
    gs_color_space, gs_device_t, gs_init_data, gs_swapchain_t, gs_texture_t, gs_zstencil_format,
    gs_zstencil_t, vec4,
};
use super::swapchain_pure::{self as pure, DxgiSwapChainDesc, GS_MAX_TEXTURES, MonitorColorInfo};
use super::textures;

/// `IID_IDXGIFactory5`: 7632e1f5-ee65-4dca-87fd-84cd75f8838d. Only the
/// `QueryInterface` probe is used: C reads `isCurrent` from the factory
/// that created it, never from the factory5 pointer.
const IID_IDXGI_FACTORY5: dxgi::Guid = dxgi::Guid {
    data1: 0x7632_e1f5,
    data2: 0xee65,
    data3: 0x4dca,
    data4: [0x87, 0xfd, 0x84, 0xcd, 0x75, 0xf8, 0x83, 0x8d],
};

/// `IID_IDXGISwapChain2`: a8be2ac4-199f-4946-b331-79599fb98de7.
const IID_IDXGI_SWAP_CHAIN2: dxgi::Guid = dxgi::Guid {
    data1: 0xa8be_2ac4,
    data2: 0x199f,
    data3: 0x4946,
    data4: [0xb3, 0x31, 0x79, 0x59, 0x9f, 0xb9, 0x8d, 0xe7],
};

/// `IID_IDXGISwapChain3`: 94d99bdb-f1f8-4ab0-b236-7da0170edab1.
const IID_IDXGI_SWAP_CHAIN3: dxgi::Guid = dxgi::Guid {
    data1: 0x94d9_9bdb,
    data2: 0xf1f8,
    data3: 0x4ab0,
    data4: [0xb2, 0x36, 0x7d, 0xa0, 0x17, 0x0e, 0xda, 0xb1],
};

/// `IID_IDXGIOutput6`: 068346e8-aaec-4b84-add7-137f513f77a1.
const IID_IDXGI_OUTPUT6: dxgi::Guid = dxgi::Guid {
    data1: 0x0683_46e8,
    data2: 0xaaec,
    data3: 0x4b84,
    data4: [0xad, 0xd7, 0x13, 0x7f, 0x51, 0x3f, 0x77, 0xa1],
};

/// `IID_ID3D11Texture2D`: 6f15aaf2-d208-4e89-9ab4-489535d34f9c.
pub(crate) const IID_ID3D11_TEXTURE2D: dxgi::Guid = dxgi::Guid {
    data1: 0x6f15_aaf2,
    data2: 0xd208,
    data3: 0x4e89,
    data4: [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c],
};

// Vtable slots (dxgi.h / dxgi1_2.h / dxgi1_3.h / dxgi1_4.h / dxgi1_6.h /
// d3d11.h 10.0.26100.0): IUnknown 0-2, IDXGIObject 3-6.
const SLOT_QUERY_INTERFACE: usize = 0;
const SLOT_ADD_REF: usize = 1;
/// `IDXGIAdapter::EnumOutputs`.
const SLOT_ENUM_OUTPUTS: usize = 7;
/// `IDXGIFactory1::EnumAdapters`.
const SLOT_ENUM_ADAPTERS: usize = 7;
/// `IDXGIFactory1::MakeWindowAssociation`.
const SLOT_MAKE_WINDOW_ASSOCIATION: usize = 8;
/// `IDXGIFactory1::CreateSwapChain`.
const SLOT_CREATE_SWAP_CHAIN: usize = 10;
/// `IDXGIFactory1::IsCurrent`.
const SLOT_IS_CURRENT: usize = 13;
/// `IDXGIOutput6::GetDesc1`.
const SLOT_GET_DESC1: usize = 27;
/// `IDXGISwapChain::Present`.
const SLOT_PRESENT: usize = 8;
/// `IDXGISwapChain::GetBuffer`.
const SLOT_GET_BUFFER: usize = 9;
/// `IDXGISwapChain::ResizeBuffers`.
const SLOT_RESIZE_BUFFERS: usize = 13;
/// `IDXGISwapChain2::GetFrameLatencyWaitableObject`.
const SLOT_GET_FRAME_LATENCY_WAITABLE_OBJECT: usize = 33;
/// `IDXGISwapChain3::SetColorSpace1`.
const SLOT_SET_COLOR_SPACE1: usize = 38;
/// `ID3D11Device::CreateTexture2D`.
const SLOT_CREATE_TEXTURE2D: usize = 5;
/// `ID3D11Device::CreateRenderTargetView`.
const SLOT_CREATE_RENDER_TARGET_VIEW: usize = 9;
/// `ID3D11Device::CreateDepthStencilView`.
const SLOT_CREATE_DEPTH_STENCIL_VIEW: usize = 10;
/// `ID3D11Device::GetDeviceRemovedReason`.
const SLOT_GET_DEVICE_REMOVED_REASON: usize = 39;
/// `ID3D11DeviceContext::PSSetShaderResources`.
const SLOT_PS_SET_SHADER_RESOURCES: usize = 8;
/// `ID3D11DeviceContext::OMSetRenderTargets`.
const SLOT_OM_SET_RENDER_TARGETS: usize = 33;
/// `ID3D11DeviceContext::ClearRenderTargetView`.
const SLOT_CLEAR_RENDER_TARGET_VIEW: usize = 50;
/// `ID3D11DeviceContext::ClearDepthStencilView`.
const SLOT_CLEAR_DEPTH_STENCIL_VIEW: usize = 53;
/// `ID3D11DeviceContext::Flush`.
const SLOT_FLUSH: usize = 111;

/// `E_OUTOFMEMORY`.
const E_OUTOFMEMORY: i32 = 0x8007_000eu32 as i32;
/// `E_INVALIDARG`.
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
/// `DXGI_MWA_NO_ALT_ENTER`.
const DXGI_MWA_NO_ALT_ENTER: u32 = 2;
/// `MONITOR_DEFAULTTONEAREST`.
const MONITOR_DEFAULTTONEAREST: u32 = 2;
/// `WAIT_OBJECT_0`.
const WAIT_OBJECT_0: u32 = 0;
/// `QDC_ONLY_ACTIVE_PATHS`.
const QDC_ONLY_ACTIVE_PATHS: u32 = 2;
/// `DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME`.
const DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME: u32 = 1;
/// `DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL`.
const DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL: u32 = 11;
/// `ERROR_SUCCESS`.
const ERROR_SUCCESS: u32 = 0;
/// `ERROR_INSUFFICIENT_BUFFER`.
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: c_int,
    top: c_int,
    right: c_int,
    bottom: c_int,
}

/// `LUID` (winnt.h): two 32-bit halves, 8 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Luid {
    low_part: u32,
    high_part: i32,
}

/// `DISPLAYCONFIG_PATH_SOURCE_INFO` (wingdi.h): 20 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PathSourceInfo {
    adapter_id: Luid,
    id: u32,
    mode_info_idx: u32,
    status_flags: u32,
}

/// `DISPLAYCONFIG_PATH_TARGET_INFO` (wingdi.h): 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PathTargetInfo {
    adapter_id: Luid,
    id: u32,
    mode_info_idx: u32,
    output_technology: u32,
    rotation: u32,
    scaling: u32,
    refresh_rate: DxgiRational,
    scan_line_ordering: u32,
    target_available: i32,
    status_flags: u32,
}

/// `DISPLAYCONFIG_RATIONAL` (wingdi.h): 8 bytes, the same layout as
/// `DXGI_RATIONAL`.
type DxgiRational = pure::DxgiRational;

/// `DISPLAYCONFIG_PATH_INFO` (wingdi.h): 72 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PathInfo {
    source_info: PathSourceInfo,
    target_info: PathTargetInfo,
    flags: u32,
}

/// `DISPLAYCONFIG_VIDEO_SIGNAL_INFO` (wingdi.h): 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VideoSignalInfo {
    pixel_rate: u64,
    hsync_freq: DxgiRational,
    vsync_freq: DxgiRational,
    active_size: [u32; 2],
    total_size: [u32; 2],
    video_standard: u32,
    scan_line_ordering: u32,
}

/// `DISPLAYCONFIG_TARGET_MODE` (wingdi.h): 64 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TargetMode {
    video_signal_info: VideoSignalInfo,
}

/// `DISPLAYCONFIG_SOURCE_MODE` (wingdi.h): 20 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SourceMode {
    width: u32,
    height: u32,
    pixel_format: u32,
    position: [i32; 2],
}

/// `DISPLAYCONFIG_DESKTOP_IMAGE_INFO` (wingdi.h): 40 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DesktopImageInfo {
    path_source_size: [u32; 2],
    desktop_image_region: Rect,
    desktop_image_clip: Rect,
}

/// The `DISPLAYCONFIG_MODE_INFO` union: 48 bytes, all three arms covered so
/// the struct has C's size and the union's largest member is named.
#[repr(C)]
#[derive(Clone, Copy)]
union ModeInfoUnion {
    target_mode: TargetMode,
    source_mode: SourceMode,
    desktop_image_info: DesktopImageInfo,
}

impl Default for ModeInfoUnion {
    fn default() -> Self {
        Self {
            target_mode: TargetMode::default(),
        }
    }
}

/// `DISPLAYCONFIG_MODE_INFO` (wingdi.h): 64 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ModeInfo {
    info_type: u32,
    id: u32,
    adapter_id: Luid,
    mode_info: ModeInfoUnion,
}

/// `DISPLAYCONFIG_DEVICE_INFO_HEADER` (wingdi.h): 20 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DeviceInfoHeader {
    info_type: u32,
    size: u32,
    adapter_id: Luid,
    id: u32,
}

/// `DISPLAYCONFIG_SOURCE_DEVICE_NAME` (wingdi.h): 20 + 64 UTF-16 units = 84
/// bytes, `viewGdiDeviceName` the `CCHDEVICENAME` name C compares.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SourceDeviceName {
    header: DeviceInfoHeader,
    view_gdi_device_name: [u16; 32],
}

/// `DISPLAYCONFIG_SDR_WHITE_LEVEL` (wingdi.h): 20 + 4 = 24 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SdrWhiteLevel {
    header: DeviceInfoHeader,
    sdr_white_level: u32,
}

/// `MONITORINFOEXW` (winuser.h): 104 bytes on x64 (40 + 32 UTF-16 units).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MonitorInfoExW {
    cb_size: u32,
    rc_monitor: Rect,
    rc_work: Rect,
    dw_flags: u32,
    sz_device: [u16; 32],
}

const _: () = assert!(std::mem::size_of::<Rect>() == 16);
const _: () = assert!(std::mem::size_of::<Luid>() == 8);
const _: () = assert!(std::mem::size_of::<PathSourceInfo>() == 20);
const _: () = assert!(std::mem::size_of::<PathTargetInfo>() == 48);
const _: () = assert!(std::mem::size_of::<PathInfo>() == 72);
const _: () = assert!(std::mem::size_of::<VideoSignalInfo>() == 48);
const _: () = assert!(std::mem::size_of::<TargetMode>() == 48);
const _: () = assert!(std::mem::size_of::<SourceMode>() == 20);
const _: () = assert!(std::mem::size_of::<DesktopImageInfo>() == 40);
const _: () = assert!(std::mem::size_of::<ModeInfoUnion>() == 48);
const _: () = assert!(std::mem::size_of::<ModeInfo>() == 64);
const _: () = assert!(std::mem::size_of::<DeviceInfoHeader>() == 20);
const _: () = assert!(std::mem::size_of::<SourceDeviceName>() == 84);
const _: () = assert!(std::mem::size_of::<SdrWhiteLevel>() == 24);
const _: () = assert!(std::mem::size_of::<MonitorInfoExW>() == 104);

#[link(name = "user32")]
unsafe extern "system" {
    fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
    fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
    fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfoExW) -> i32;
    fn GetDisplayConfigBufferSizes(flags: u32, num_paths: *mut u32, num_modes: *mut u32) -> u32;
    fn QueryDisplayConfig(
        flags: u32,
        num_paths: *mut u32,
        paths: *mut PathInfo,
        num_modes: *mut u32,
        modes: *mut ModeInfo,
        current_topology_id: *mut u32,
    ) -> u32;
    fn DisplayConfigGetDeviceInfo(info: *mut DeviceInfoHeader) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetLastError() -> u32;
}

/// The vtable entry at `slot` of COM object `object`, as a callable of the
/// caller's signature `F`.
///
/// # Safety
/// `object` is a live COM interface pointer whose vtable has `slot`, and
/// `F` is the exact signature of that entry.
pub(crate) unsafe fn com_method<F: Copy>(object: *mut c_void, slot: usize) -> F {
    debug_assert_eq!(
        std::mem::size_of::<F>(),
        std::mem::size_of::<*const c_void>()
    );
    // SAFETY: the caller guarantees `object` is live and `slot` is in its
    // vtable; `vtable_slot` reads the entry without dereferencing it.
    let entry = unsafe { dxgi::vtable_slot(object, slot) };
    // SAFETY: `F` is the entry's signature, so both are one pointer wide.
    unsafe { std::mem::transmute_copy::<*const c_void, F>(&entry) }
}

/// `IUnknown::QueryInterface`, C's `QueryInterface(IID_PPV_ARGS(x.Assign()))`:
/// the new reference on success, `None` on failure (the out pointer is
/// NULL then, like the ComPtr it fills).
///
/// # Safety
/// `object` is a live COM interface pointer the caller owns one reference
/// to.
unsafe fn query_interface(object: *mut c_void, iid: &dxgi::Guid) -> Option<*mut c_void> {
    type QueryInterface =
        unsafe extern "system" fn(*mut c_void, *const dxgi::Guid, *mut *mut c_void) -> i32;
    // SAFETY: slot 0 of every COM vtable is `QueryInterface`.
    let query: QueryInterface = unsafe { com_method(object, SLOT_QUERY_INTERFACE) };
    let mut out: *mut c_void = ptr::null_mut();
    // SAFETY: `iid` is a live GUID and `out` a live out pointer.
    let hr = unsafe { query(object, iid, &mut out) };
    (hr >= 0 && !out.is_null()).then_some(out)
}

/// `IUnknown::AddRef`.
///
/// # Safety
/// `object` is a live COM interface pointer.
pub(crate) unsafe fn add_ref(object: *mut c_void) {
    type AddRef = unsafe extern "system" fn(*mut c_void) -> u32;
    // SAFETY: slot 1 of every COM vtable is `AddRef`.
    let add_ref: AddRef = unsafe { com_method(object, SLOT_ADD_REF) };
    // SAFETY: `object` is live.
    unsafe { add_ref(object) };
}

/// `IDXGIFactory1::CreateSwapChain`.
///
/// # Safety
/// `factory` is a live `IDXGIFactory`, `device` a live `IUnknown` for the
/// D3D11 device, `desc` a live `DXGI_SWAP_CHAIN_DESC` and `out` a live out
/// pointer.
unsafe fn create_swap_chain(
    factory: *mut c_void,
    device: *mut c_void,
    desc: &DxgiSwapChainDesc,
    out: *mut *mut c_void,
) -> i32 {
    type CreateSwapChain = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const DxgiSwapChainDesc,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `factory` is a live IDXGIFactory.
    let create: CreateSwapChain = unsafe { com_method(factory, SLOT_CREATE_SWAP_CHAIN) };
    // SAFETY: the caller's guarantees.
    unsafe { create(factory, device, desc, out) }
}

/// `IDXGIFactory1::MakeWindowAssociation`: C ignores the result
/// (`d3d11-subsystem.cpp.hpp:98`).
///
/// # Safety
/// `factory` is a live `IDXGIFactory` and `hwnd` a live window handle.
unsafe fn make_window_association(factory: *mut c_void, hwnd: *mut c_void, flags: u32) -> i32 {
    type MakeWindowAssociation = unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> i32;
    // SAFETY: `factory` is a live IDXGIFactory.
    let make: MakeWindowAssociation = unsafe { com_method(factory, SLOT_MAKE_WINDOW_ASSOCIATION) };
    // SAFETY: the caller's guarantees.
    unsafe { make(factory, hwnd, flags) }
}

/// `IDXGIFactory1::IsCurrent`: C's `if (!factory->IsCurrent())`.
///
/// # Safety
/// `factory` is a live `IDXGIFactory1`.
unsafe fn is_current(factory: *mut c_void) -> bool {
    type IsCurrent = unsafe extern "system" fn(*mut c_void) -> i32;
    // SAFETY: `factory` is a live IDXGIFactory1.
    let current: IsCurrent = unsafe { com_method(factory, SLOT_IS_CURRENT) };
    // SAFETY: `factory` is live; `BOOL` is an `int`.
    unsafe { current(factory) != 0 }
}

/// `IDXGIFactory1::EnumAdapters`.
///
/// # Safety
/// `factory` is a live `IDXGIFactory`.
unsafe fn enum_adapters(factory: *mut c_void, index: u32) -> Option<*mut c_void> {
    type EnumAdapters = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    // SAFETY: `factory` is a live IDXGIFactory.
    let enumerate: EnumAdapters = unsafe { com_method(factory, SLOT_ENUM_ADAPTERS) };
    let mut out: *mut c_void = ptr::null_mut();
    // SAFETY: `factory` is live and `out` a live out pointer.
    let hr = unsafe { enumerate(factory, index, &mut out) };
    (hr >= 0 && !out.is_null()).then_some(out)
}

/// `IDXGIAdapter::EnumOutputs`.
///
/// # Safety
/// `adapter` is a live `IDXGIAdapter`.
unsafe fn enum_outputs(adapter: *mut c_void, index: u32) -> Option<*mut c_void> {
    type EnumOutputs = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    // SAFETY: `adapter` is a live IDXGIAdapter.
    let enumerate: EnumOutputs = unsafe { com_method(adapter, SLOT_ENUM_OUTPUTS) };
    let mut out: *mut c_void = ptr::null_mut();
    // SAFETY: `adapter` is live and `out` a live out pointer.
    let hr = unsafe { enumerate(adapter, index, &mut out) };
    (hr >= 0 && !out.is_null()).then_some(out)
}

/// `IDXGIOutput6::GetDesc1`.
///
/// # Safety
/// `output6` is a live `IDXGIOutput6` and `desc` a live out pointer.
unsafe fn get_desc1(output6: *mut c_void, desc: *mut pure::DxgiOutputDesc1) -> i32 {
    type GetDesc1 = unsafe extern "system" fn(*mut c_void, *mut pure::DxgiOutputDesc1) -> i32;
    // SAFETY: `output6` is a live IDXGIOutput6.
    let get: GetDesc1 = unsafe { com_method(output6, SLOT_GET_DESC1) };
    // SAFETY: the caller's guarantees.
    unsafe { get(output6, desc) }
}

/// `IDXGISwapChain::Present`.
///
/// # Safety
/// `swap` is a live `IDXGISwapChain`.
unsafe fn present(swap: *mut c_void, interval: u32, flags: u32) -> i32 {
    type Present = unsafe extern "system" fn(*mut c_void, u32, u32) -> i32;
    // SAFETY: `swap` is a live IDXGISwapChain.
    let present: Present = unsafe { com_method(swap, SLOT_PRESENT) };
    // SAFETY: `swap` is live.
    unsafe { present(swap, interval, flags) }
}

/// `IDXGISwapChain::GetBuffer`.
///
/// # Safety
/// `swap` is a live `IDXGISwapChain` and `out` a live out pointer.
unsafe fn get_buffer(
    swap: *mut c_void,
    index: u32,
    iid: &dxgi::Guid,
    out: *mut *mut c_void,
) -> i32 {
    type GetBuffer =
        unsafe extern "system" fn(*mut c_void, u32, *const dxgi::Guid, *mut *mut c_void) -> i32;
    // SAFETY: `swap` is a live IDXGISwapChain.
    let get: GetBuffer = unsafe { com_method(swap, SLOT_GET_BUFFER) };
    // SAFETY: the caller's guarantees.
    unsafe { get(swap, index, iid, out) }
}

/// `IDXGISwapChain::ResizeBuffers`.
///
/// # Safety
/// `swap` is a live `IDXGISwapChain`.
unsafe fn resize_buffers(
    swap: *mut c_void,
    count: u32,
    width: u32,
    height: u32,
    format: i32,
    flags: u32,
) -> i32 {
    type ResizeBuffers = unsafe extern "system" fn(*mut c_void, u32, u32, u32, i32, u32) -> i32;
    // SAFETY: `swap` is a live IDXGISwapChain.
    let resize: ResizeBuffers = unsafe { com_method(swap, SLOT_RESIZE_BUFFERS) };
    // SAFETY: `swap` is live.
    unsafe { resize(swap, count, width, height, format, flags) }
}

/// `IDXGISwapChain2::GetFrameLatencyWaitableObject`.
///
/// # Safety
/// `swap2` is a live `IDXGISwapChain2`.
unsafe fn get_frame_latency_waitable_object(swap2: *mut c_void) -> *mut c_void {
    type GetWaitable = unsafe extern "system" fn(*mut c_void) -> *mut c_void;
    // SAFETY: `swap2` is a live IDXGISwapChain2.
    let get: GetWaitable = unsafe { com_method(swap2, SLOT_GET_FRAME_LATENCY_WAITABLE_OBJECT) };
    // SAFETY: `swap2` is live.
    unsafe { get(swap2) }
}

/// `IDXGISwapChain3::SetColorSpace1`.
///
/// # Safety
/// `swap3` is a live `IDXGISwapChain3`.
unsafe fn set_color_space1(swap3: *mut c_void, space: i32) -> i32 {
    type SetColorSpace1 = unsafe extern "system" fn(*mut c_void, i32) -> i32;
    // SAFETY: `swap3` is a live IDXGISwapChain3.
    let set: SetColorSpace1 = unsafe { com_method(swap3, SLOT_SET_COLOR_SPACE1) };
    // SAFETY: `swap3` is live.
    unsafe { set(swap3, space) }
}

/// `ID3D11Device::CreateTexture2D`.
///
/// # Safety
/// `device` is a live `ID3D11Device` and `out` a live out pointer.
unsafe fn create_texture2d(
    device: *mut c_void,
    desc: &pure::D3d11Texture2DDesc,
    out: *mut *mut c_void,
) -> i32 {
    type CreateTexture2D = unsafe extern "system" fn(
        *mut c_void,
        *const pure::D3d11Texture2DDesc,
        *const c_void,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateTexture2D = unsafe { com_method(device, SLOT_CREATE_TEXTURE2D) };
    // SAFETY: the caller's guarantees; C passes NULL `pInitialData`.
    unsafe { create(device, desc, ptr::null(), out) }
}

/// `ID3D11Device::CreateRenderTargetView`.
///
/// # Safety
/// `device` is a live `ID3D11Device`, `resource` a live `ID3D11Resource`
/// and `out` a live out pointer.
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

/// `ID3D11Device::CreateDepthStencilView`.
///
/// # Safety
/// `device` is a live `ID3D11Device`, `resource` a live `ID3D11Resource`
/// and `out` a live out pointer.
unsafe fn create_depth_stencil_view(
    device: *mut c_void,
    resource: *mut c_void,
    desc: &pure::D3d11DepthStencilViewDesc,
    out: *mut *mut c_void,
) -> i32 {
    type CreateDepthStencilView = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const pure::D3d11DepthStencilViewDesc,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateDepthStencilView =
        unsafe { com_method(device, SLOT_CREATE_DEPTH_STENCIL_VIEW) };
    // SAFETY: the caller's guarantees.
    unsafe { create(device, resource, desc, out) }
}

/// `ID3D11Device::GetDeviceRemovedReason`.
///
/// # Safety
/// `device` is a live `ID3D11Device`.
pub(crate) unsafe fn get_device_removed_reason(device: *mut c_void) -> i32 {
    type GetDeviceRemovedReason = unsafe extern "system" fn(*mut c_void) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let get: GetDeviceRemovedReason = unsafe { com_method(device, SLOT_GET_DEVICE_REMOVED_REASON) };
    // SAFETY: `device` is live.
    unsafe { get(device) }
}

/// `ID3D11DeviceContext::PSSetShaderResources`.
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext`; `views` is valid for
/// `count` entries when `count` is non-zero.
pub(crate) unsafe fn ps_set_shader_resources(
    context: *mut c_void,
    start: u32,
    count: u32,
    views: *const *const c_void,
) {
    type PsSetShaderResources =
        unsafe extern "system" fn(*mut c_void, u32, u32, *const *const c_void);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let set: PsSetShaderResources = unsafe { com_method(context, SLOT_PS_SET_SHADER_RESOURCES) };
    // SAFETY: the caller's guarantees.
    unsafe { set(context, start, count, views) };
}

/// `ID3D11DeviceContext::OMSetRenderTargets`.
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext`; `views` is valid for
/// `count` entries when `count` is non-zero; `depth_stencil` is NULL or a
/// live `ID3D11DepthStencilView`.
pub(crate) unsafe fn om_set_render_targets(
    context: *mut c_void,
    count: u32,
    views: *const *const c_void,
    depth_stencil: *mut c_void,
) {
    type OmSetRenderTargets =
        unsafe extern "system" fn(*mut c_void, u32, *const *const c_void, *mut c_void);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let set: OmSetRenderTargets = unsafe { com_method(context, SLOT_OM_SET_RENDER_TARGETS) };
    // SAFETY: the caller's guarantees.
    unsafe { set(context, count, views, depth_stencil) };
}

/// `ID3D11DeviceContext::ClearRenderTargetView`.
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext`, `view` a live
/// `ID3D11RenderTargetView` and `color` a live 4-float array.
unsafe fn clear_render_target_view(context: *mut c_void, view: *mut c_void, color: *const f32) {
    type ClearRenderTargetView = unsafe extern "system" fn(*mut c_void, *mut c_void, *const f32);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let clear: ClearRenderTargetView =
        unsafe { com_method(context, SLOT_CLEAR_RENDER_TARGET_VIEW) };
    // SAFETY: the caller's guarantees.
    unsafe { clear(context, view, color) };
}

/// `ID3D11DeviceContext::ClearDepthStencilView`.
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext` and `view` a live
/// `ID3D11DepthStencilView`.
unsafe fn clear_depth_stencil_view(
    context: *mut c_void,
    view: *mut c_void,
    flags: u32,
    depth: f32,
    stencil: u8,
) {
    type ClearDepthStencilView = unsafe extern "system" fn(*mut c_void, *mut c_void, u32, f32, u8);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let clear: ClearDepthStencilView =
        unsafe { com_method(context, SLOT_CLEAR_DEPTH_STENCIL_VIEW) };
    // SAFETY: the caller's guarantees.
    unsafe { clear(context, view, flags, depth, stencil) };
}

/// `ID3D11DeviceContext::Flush`.
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext`.
unsafe fn flush(context: *mut c_void) {
    type Flush = unsafe extern "system" fn(*mut c_void);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let flush: Flush = unsafe { com_method(context, SLOT_FLUSH) };
    // SAFETY: `context` is live.
    unsafe { flush(context) };
}

// --- Logging ----------------------------------------------------------------

/// `blog(level, message)` with a conversion-free static message; skipped
/// standalone in the tests (`dxgi::blog`).
pub(crate) fn log_plain(level: c_int, message: &'static CStr) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: `message` is a NUL-terminated static format string with no
        // conversions.
        unsafe { blog(level, message.as_ptr()) };
    }
}

/// C's `LogD3D11ErrorDetails` (`d3d11-subsystem.cpp.hpp:29-35`): for
/// `DXGI_ERROR_DEVICE_REMOVED`, logs the device-removed reason at
/// `LOG_ERROR`.
///
/// # Safety
/// `device` is NULL or a live `ID3D11Device`.
unsafe fn log_error_details(error: &pure::HRError, device: *mut c_void) {
    if error.hr != pure::DXGI_ERROR_DEVICE_REMOVED || device.is_null() {
        return;
    }
    // SAFETY: `device` is a live ID3D11Device.
    let reason = unsafe { get_device_removed_reason(device) };
    if let Some(blog) = dxgi::blog() {
        // SAFETY: the static format expects one `%08lX`; `reason as u32`
        // matches C's `HRESULT` passed as `%08lX`.
        unsafe {
            blog(
                d3d11::LOG_ERROR,
                pure::LOG_DEVICE_REMOVED_REASON.as_ptr(),
                reason as u32,
            );
        }
    }
}

/// A C++ catch site: logs `<function> (D3D11): %s (%08lX)` at `LOG_ERROR`
/// followed by `LogD3D11ErrorDetails`.
///
/// # Safety
/// `device` is a live `device_create` handle.
pub(crate) unsafe fn log_catch_error(
    format: &'static CStr,
    error: &pure::HRError,
    device: *mut gs_device_t,
) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: `format` is one of the static catch formats and expects a
        // `%s` message and a `%08lX` HRESULT.
        unsafe {
            blog(
                d3d11::LOG_ERROR,
                format.as_ptr(),
                error.message.as_ptr(),
                error.hr as u32,
            );
        }
    }
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow to the read.
    let d3d_device = unsafe { d3d11::state(device).device };
    // SAFETY: `d3d_device` is the live ID3D11Device behind the device.
    unsafe { log_error_details(error, d3d_device) };
}

/// Copies the C `gs_init_data` into the pure module's layout-identical
/// mirror.
fn init_data_from(data: &gs_init_data) -> pure::InitData {
    pure::InitData {
        window: pure::Window {
            hwnd: data.window.hwnd,
        },
        cx: data.cx,
        cy: data.cy,
        num_backbuffers: data.num_backbuffers,
        format: data.format,
        zsformat: data.zsformat,
        adapter: data.adapter,
    }
}

/// The heap object behind `gs_swapchain_t`: C's `gs_swap_chain`
/// (`d3d11-subsystem.hpp:815-846`). The embedded `target` and `zs` live
/// inside `state`, so their addresses stay stable while the boxed object is
/// alive and serve as the device's identity tokens.
struct GsSwapChain {
    device: *mut gs_device_t,
    hwnd: *mut c_void,
    state: pure::SwapChainState,
    swap: *mut c_void,
    waitable: *mut c_void,
}

/// The heap object behind `gs_zstencil_t`: C's `gs_zstencil_buffer`
/// (`d3d11-subsystem.hpp:609-633`) allocated by `device_zstencil_create`.
struct GsZStencil {
    device: *mut gs_device_t,
    zs: pure::SwapZStencil,
}

impl GsSwapChain {
    /// C's `gs_swap_chain` constructor (`d3d11-subsystem.cpp.hpp:220-255`):
    /// probes `IDXGIFactory5` for the flip/waitable path, picks the
    /// descriptor and color space, creates the swap chain, associates the
    /// window, fetches the frame-latency waitable, then runs `Init`. Any
    /// `HRError` releases every acquired reference/handle before returning.
    ///
    /// # Safety
    /// `device` is a live `device_create` handle and `data` points to a
    /// valid `gs_init_data` whose `window.hwnd` is a valid window handle.
    unsafe fn new(
        device: *mut gs_device_t,
        data: &gs_init_data,
    ) -> Result<Box<Self>, pure::HRError> {
        let hwnd = data.window.hwnd;
        let mut init_data = init_data_from(data);

        // SAFETY: device is live; scope the borrow to the read.
        let factory = unsafe { d3d11::state(device).factory };
        let has_factory5 = if factory.is_null() {
            false
        } else {
            // SAFETY: `factory` is a live IDXGIFactory1; the probe
            // reference is released immediately and only presence matters.
            match unsafe { query_interface(factory, &IID_IDXGI_FACTORY5) } {
                Some(factory5) => {
                    // SAFETY: we own the QI reference.
                    unsafe { dxgi::release(factory5) };
                    true
                }
                None => false,
            }
        };
        let config = pure::swapchain_config(init_data.num_backbuffers, has_factory5);
        init_data.num_backbuffers = config.num_backbuffers;

        let monitor = if config.effect == pure::DXGI_SWAP_EFFECT_FLIP_DISCARD {
            // SAFETY: hwnd is NULL or a valid window handle.
            let hmonitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            if hmonitor.is_null() {
                None
            } else {
                // SAFETY: device is live; InitFactory's HRError propagates.
                Some(unsafe { monitor_color_info(device, hmonitor)? })
            }
        } else {
            None
        };
        let (swap_desc, space) =
            pure::make_swap_desc(&init_data, config.effect, config.flags, monitor);

        // `monitor_color_info` may have re-created the factory; re-read the
        // live device pointers.
        // SAFETY: device is live; scoped reads.
        let factory = unsafe { d3d11::state(device).factory };
        // SAFETY: as above.
        let d3d_device = unsafe { d3d11::state(device).device };
        if factory.is_null() || d3d_device.is_null() {
            // C dereferences `factory` unconditionally; after a failed
            // `InitFactory` it is NULL, so report the create failure
            // instead of dereferencing NULL.
            return Err(pure::HRError::new(pure::ERR_CREATE_SWAP_CHAIN, 0));
        }
        let mut swap: *mut c_void = ptr::null_mut();
        // SAFETY: factory and d3d_device are live; swap_desc is valid;
        // swap is a valid out pointer.
        let hr = unsafe { create_swap_chain(factory, d3d_device, &swap_desc, &mut swap) };
        if hr < 0 || swap.is_null() {
            if !swap.is_null() {
                // SAFETY: release an out reference if the call set one on
                // failure.
                unsafe { dxgi::release(swap) };
            }
            return Err(pure::HRError::new(pure::ERR_CREATE_SWAP_CHAIN, hr));
        }

        // C ignores the association result (`d3d11-subsystem.cpp.hpp:98`).
        // SAFETY: factory is live and hwnd is a valid window handle.
        let _ = unsafe { make_window_association(factory, hwnd, DXGI_MWA_NO_ALT_ENTER) };

        let mut waitable: *mut c_void = ptr::null_mut();
        if config.flags & pure::DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT != 0 {
            // SAFETY: swap is a live IDXGISwapChain; a failed QI yields None.
            if let Some(swap2) = unsafe { query_interface(swap, &IID_IDXGI_SWAP_CHAIN2) } {
                // SAFETY: swap2 is a live IDXGISwapChain2.
                waitable = unsafe { get_frame_latency_waitable_object(swap2) };
                // SAFETY: we own the QI reference.
                unsafe { dxgi::release(swap2) };
            }
            if waitable.is_null() {
                // SAFETY: we own the swap chain reference.
                unsafe { dxgi::release(swap) };
                // C's `hr` is still the stale S_OK from CreateSwapChain
                // here; the thrown message logs that value.
                return Err(pure::HRError::new(
                    pure::ERR_GET_FRAME_LATENCY_WAITABLE_OBJECT,
                    hr,
                ));
            }
        }

        let mut sc = Box::new(GsSwapChain {
            device,
            hwnd,
            state: pure::SwapChainState::new(init_data, swap_desc, space),
            swap,
            waitable,
        });
        // SAFETY: the box's embedded target/zs have stable addresses; the
        // device is live and the swap chain was created above.
        if let Err(error) = unsafe { sc.init() } {
            // SAFETY: releases every reference and handle the box owns.
            unsafe { sc.release_resources() };
            return Err(error);
        }
        Ok(sc)
    }

    /// C's `gs_swap_chain::Init` (`d3d11-subsystem.cpp.hpp:201-218`): picks
    /// the effective format from the current window color space and
    /// initializes the embedded target and depth-stencil. `space` keeps the
    /// value `make_swap_desc` selected in the constructor.
    ///
    /// # Safety
    /// `self.device` is a live device, `self.swap` a live swap chain and
    /// `self.hwnd` a valid window handle.
    unsafe fn init(&mut self) -> Result<(), pure::HRError> {
        let device = self.device;
        let effect = self.state.swap_desc.swap_effect;
        // SAFETY: device and hwnd are valid; InitFactory's HRError
        // propagates.
        let space = unsafe { next_space_for_window(device, self.hwnd, effect)? };
        let format = pure::get_swap_format_from_space(space, self.state.init_data.format);
        self.state.init(device.cast(), format);
        let (cx, cy) = (self.state.init_data.cx, self.state.init_data.cy);
        // SAFETY: the swap chain and device are live.
        unsafe { self.init_target(cx, cy)? };
        // SAFETY: the device is live.
        unsafe { self.init_zstencil_buffer(cx, cy)? };
        Ok(())
    }

    /// C's `gs_swap_chain::InitTarget` (`d3d11-subsystem.cpp.hpp:109-139`).
    ///
    /// # Safety
    /// `self.device` is a live device and `self.swap` a live
    /// `IDXGISwapChain`.
    unsafe fn init_target(&mut self, cx: u32, cy: u32) -> Result<(), pure::HRError> {
        self.state.set_target_size(cx, cy);
        // SAFETY: device is live; scope the read.
        let d3d_device = unsafe { d3d11::state(self.device).device };
        let swap = self.swap;

        let mut texture: *mut c_void = ptr::null_mut();
        // SAFETY: swap is live, the IID and out pointer are valid.
        let hr = unsafe { get_buffer(swap, 0, &IID_ID3D11_TEXTURE2D, &mut texture) };
        if hr < 0 || texture.is_null() {
            if !texture.is_null() {
                // SAFETY: release an out reference if one was set.
                unsafe { dxgi::release(texture) };
            }
            return Err(pure::HRError::new(pure::ERR_GET_SWAP_BUFFER_TEXTURE, hr));
        }
        // Keep the reference on the state so teardown releases it if a
        // later step throws (C++ member ComPtr).
        self.state.target.texture = texture;

        let desc = pure::render_target_view_desc(self.state.target.dxgi_format_view);
        let mut rtv: *mut c_void = ptr::null_mut();
        // SAFETY: d3d_device is live, texture is the back buffer, desc is
        // valid, rtv is a valid out pointer.
        let hr = unsafe { create_render_target_view(d3d_device, texture, &desc, &mut rtv) };
        if hr < 0 || rtv.is_null() {
            if !rtv.is_null() {
                // SAFETY: release an out reference if one was set.
                unsafe { dxgi::release(rtv) };
            }
            return Err(pure::HRError::new(pure::ERR_CREATE_SWAP_RTV, hr));
        }
        if self.state.target.dxgi_format_view == self.state.target.dxgi_format_view_linear {
            // C's `renderTargetLinear[0] = renderTarget[0]` AddRefs the
            // shared view; both fields release one reference.
            // SAFETY: rtv is a live COM interface we own.
            unsafe { add_ref(rtv) };
            self.state.target.rtv = rtv;
            self.state.target.rtv_linear = rtv;
        } else {
            self.state.target.rtv = rtv;
            let linear_desc =
                pure::render_target_view_desc(self.state.target.dxgi_format_view_linear);
            let mut rtv_linear: *mut c_void = ptr::null_mut();
            // SAFETY: same as the first RTV creation.
            let hr = unsafe {
                create_render_target_view(d3d_device, texture, &linear_desc, &mut rtv_linear)
            };
            if hr < 0 || rtv_linear.is_null() {
                if !rtv_linear.is_null() {
                    // SAFETY: release an out reference if one was set.
                    unsafe { dxgi::release(rtv_linear) };
                }
                return Err(pure::HRError::new(pure::ERR_CREATE_LINEAR_SWAP_RTV, hr));
            }
            self.state.target.rtv_linear = rtv_linear;
        }
        Ok(())
    }

    /// C's `gs_swap_chain::InitZStencilBuffer`
    /// (`d3d11-subsystem.cpp.hpp:141-152`) through `InitBuffer`
    /// (`d3d11-zstencilbuffer.cpp.hpp:20-47`). The embedded depth-stencil
    /// is initialized only for a non-NONE format and non-zero dimensions;
    /// otherwise its handles are released and left NULL.
    ///
    /// # Safety
    /// `self.device` is a live device.
    unsafe fn init_zstencil_buffer(&mut self, cx: u32, cy: u32) -> Result<(), pure::HRError> {
        let should_init = self.state.begin_zstencil(cx, cy);
        // On the skip path C releases `zs.texture` then `zs.view`; on the
        // init path any old reference is likewise replaced. `SwapZStencil`
        // returns [texture, view].
        let old = self.state.zs.release();
        for reference in old {
            if !reference.is_null() {
                // SAFETY: we own the member reference.
                unsafe { dxgi::release(reference) };
            }
        }
        if !should_init {
            return Ok(());
        }
        // SAFETY: device is live; scope the read.
        let d3d_device = unsafe { d3d11::state(self.device).device };
        let format = self.state.zs.format;
        let desc = pure::zstencil_texture_desc(cx, cy, format);
        let mut texture: *mut c_void = ptr::null_mut();
        // SAFETY: d3d_device is live, desc is valid, texture is a valid out
        // pointer.
        let hr = unsafe { create_texture2d(d3d_device, &desc, &mut texture) };
        if hr < 0 || texture.is_null() {
            if !texture.is_null() {
                // SAFETY: release an out reference if one was set.
                unsafe { dxgi::release(texture) };
            }
            return Err(pure::HRError::new(
                pure::ERR_CREATE_DEPTH_STENCIL_TEXTURE,
                hr,
            ));
        }
        // Store before the view creation: a view failure leaves the
        // texture for the caller's cleanup, as C++'s member ComPtr does.
        self.state.zs.texture = texture;

        let view_desc = pure::zstencil_view_desc(format);
        let mut view: *mut c_void = ptr::null_mut();
        // SAFETY: d3d_device is live, texture is the created 2D texture,
        // view_desc is valid, view is a valid out pointer.
        let hr = unsafe { create_depth_stencil_view(d3d_device, texture, &view_desc, &mut view) };
        if hr < 0 || view.is_null() {
            if !view.is_null() {
                // SAFETY: release an out reference if one was set.
                unsafe { dxgi::release(view) };
            }
            return Err(pure::HRError::new(pure::ERR_CREATE_DEPTH_STENCIL_VIEW, hr));
        }
        self.state.zs.view = view;
        Ok(())
    }

    /// C's `gs_swap_chain::Resize` (`d3d11-subsystem.cpp.hpp:154-199`).
    ///
    /// # Safety
    /// `self.device` is a live device, `self.swap` a live swap chain and
    /// `self.hwnd` a valid window handle.
    unsafe fn resize(&mut self, cx: u32, cy: u32, format: c_int) -> Result<(), pure::HRError> {
        if self.swap.is_null() {
            // A failed rebuild left the swap chain released; report the
            // resize failure instead of calling `ResizeBuffers` on NULL
            // (C's `bcrash` would have aborted the host).
            return Err(pure::HRError::new(pure::ERR_RESIZE_SWAP_BUFFERS, 0));
        }
        let client_rect = if cx == 0 || cy == 0 {
            let mut rect = Rect::default();
            // SAFETY: hwnd is a valid window handle and rect a valid out
            // pointer; on failure the zeroed rect stays zero.
            if unsafe { GetClientRect(self.hwnd, &mut rect) } != 0 {
                Some((rect.right as u32, rect.bottom as u32))
            } else {
                None
            }
        } else {
            None
        };
        let released = self.state.begin_resize(cx, cy, client_rect);
        // C's release order (`:159-163`): target texture, RTV, linear RTV,
        // zs texture, zs view. Both arrays are in C's declaration order.
        for reference in released.target.into_iter().chain(released.zs) {
            if !reference.is_null() {
                // SAFETY: we own the member reference.
                unsafe { dxgi::release(reference) };
            }
        }

        let dxgi_format = pure::convert_gs_texture_format_view(format);
        let desc = self.state.swap_desc;
        // SAFETY: swap is a live IDXGISwapChain; the descriptor values came
        // from its creation.
        let hr = unsafe {
            resize_buffers(
                self.swap,
                desc.buffer_count,
                released.cx,
                released.cy,
                dxgi_format,
                desc.flags,
            )
        };
        if hr < 0 {
            return Err(pure::HRError::new(pure::ERR_RESIZE_SWAP_BUFFERS, hr));
        }

        // A failed QI to IDXGISwapChain3 is not an error in C.
        // SAFETY: swap is a live IDXGISwapChain.
        if let Some(swap3) = unsafe { query_interface(self.swap, &IID_IDXGI_SWAP_CHAIN3) } {
            let dxgi_space = pure::set_color_space_choice(format);
            // SAFETY: swap3 is a live IDXGISwapChain3.
            let hr = unsafe { set_color_space1(swap3, dxgi_space) };
            // SAFETY: we own the QI reference.
            unsafe { dxgi::release(swap3) };
            if hr < 0 {
                return Err(pure::HRError::new(pure::ERR_SET_COLOR_SPACE, hr));
            }
        }

        self.state.commit_formats(format);
        // SAFETY: device and swap chain are live.
        unsafe { self.init_target(released.cx, released.cy)? };
        // SAFETY: device is live.
        unsafe { self.init_zstencil_buffer(released.cx, released.cy)? };
        Ok(())
    }

    /// Releases every COM reference and handle the swap chain owns, in the
    /// issue's teardown order: linear RTV, RTV, target texture, zs view, zs
    /// texture, swap chain, then `CloseHandle` on the frame-latency
    /// waitable. Nulls the fields so the call is idempotent.
    ///
    /// # Safety
    /// Every non-NULL pointer/handle stored in `self` is a live reference
    /// or handle owned by `self`.
    unsafe fn release_resources(&mut self) {
        let target_refs = self.state.target.release();
        // [texture, rtv, rtv_linear] -> rtv_linear, rtv, texture.
        for reference in [target_refs[2], target_refs[1], target_refs[0]] {
            if !reference.is_null() {
                // SAFETY: we own the stored reference.
                unsafe { dxgi::release(reference) };
            }
        }
        let zs_refs = self.state.zs.release();
        // [texture, view] -> view, texture.
        for reference in [zs_refs[1], zs_refs[0]] {
            if !reference.is_null() {
                // SAFETY: we own the stored reference.
                unsafe { dxgi::release(reference) };
            }
        }
        let swap = std::mem::replace(&mut self.swap, ptr::null_mut());
        if !swap.is_null() {
            // SAFETY: we own the swap chain reference.
            unsafe { dxgi::release(swap) };
        }
        let waitable = std::mem::replace(&mut self.waitable, ptr::null_mut());
        if !waitable.is_null() {
            // SAFETY: we own the waitable handle.
            unsafe { CloseHandle(waitable) };
        }
    }
}

impl GsSwapChain {
    /// C's `gs_swap_chain::Release` (`d3d11-subsystem.hpp:830-834`): the
    /// teardown of [`Self::release_resources`].
    ///
    /// # Safety
    /// As [`Self::release_resources`].
    pub(crate) unsafe fn release(&mut self) {
        // SAFETY: per the contract above.
        unsafe { self.release_resources() };
    }

    /// C's `gs_swap_chain::Rebuild` (`d3d11-rebuild.cpp.hpp:262-286`):
    /// release the old objects, create a fresh swap chain from the retained
    /// descriptor, re-fetch the frame-latency waitable the oracle's rebuild
    /// drops and re-associate the window (contract fixes, issue section
    /// 10.4), then run `Init`; a failed `Init` releases everything.
    ///
    /// # Safety
    /// `self.device` is the live rebuilt device and its factory and D3D11
    /// device are non-NULL.
    pub(crate) unsafe fn rebuild(&mut self) -> Result<(), pure::HRError> {
        // SAFETY: per the contract above.
        unsafe { self.release_resources() };
        let factory = unsafe { d3d11::state(self.device).factory };
        let d3d_device = unsafe { d3d11::state(self.device).device };
        if factory.is_null() || d3d_device.is_null() {
            return Err(pure::HRError::new(pure::ERR_CREATE_SWAP_CHAIN, 0));
        }
        let mut swap: *mut c_void = ptr::null_mut();
        // SAFETY: the factory, device and retained descriptor are live.
        let hr =
            unsafe { create_swap_chain(factory, d3d_device, &self.state.swap_desc, &mut swap) };
        if hr < 0 || swap.is_null() {
            if !swap.is_null() {
                // SAFETY: release an out reference set on failure.
                unsafe { dxgi::release(swap) };
            }
            return Err(pure::HRError::new(pure::ERR_CREATE_SWAP_CHAIN, hr));
        }
        // The oracle's `Rebuild` leaves the waitable closed (its `Release`
        // closed it) and never re-associates the window; the contract fixes
        // both: re-fetch the frame-latency waitable when the descriptor
        // asked for one, then re-apply `MakeWindowAssociation`.
        let mut waitable: *mut c_void = ptr::null_mut();
        if self.state.swap_desc.flags & pure::DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
            != 0
        {
            // SAFETY: swap is a live IDXGISwapChain; a failed QI yields None.
            if let Some(swap2) = unsafe { query_interface(swap, &IID_IDXGI_SWAP_CHAIN2) } {
                // SAFETY: swap2 is a live IDXGISwapChain2.
                waitable = unsafe { get_frame_latency_waitable_object(swap2) };
                // SAFETY: we own the QI reference.
                unsafe { dxgi::release(swap2) };
            }
            if waitable.is_null() {
                // SAFETY: we own the swap chain reference.
                unsafe { dxgi::release(swap) };
                // C's `hr` is the stale S_OK from CreateSwapChain here.
                return Err(pure::HRError::new(
                    pure::ERR_GET_FRAME_LATENCY_WAITABLE_OBJECT,
                    hr,
                ));
            }
        }
        // SAFETY: factory is live and hwnd is a valid window handle.
        let _ = unsafe { make_window_association(factory, self.hwnd, DXGI_MWA_NO_ALT_ENTER) };
        self.swap = swap;
        self.waitable = waitable;
        // SAFETY: the swap chain, device and window are live.
        if let Err(error) = unsafe { self.init() } {
            // SAFETY: release everything created above.
            unsafe { self.release_resources() };
            return Err(error);
        }
        Ok(())
    }
}

impl GsZStencil {
    /// C's `gs_zstencil_buffer::Release` (`d3d11-subsystem.hpp:622-628`):
    /// release the view then the texture.
    pub(crate) fn release(&mut self) {
        let refs = self.zs.release();
        for reference in [refs[1], refs[0]] {
            if !reference.is_null() {
                // SAFETY: the object owns the reference.
                unsafe { dxgi::release(reference) };
            }
        }
    }

    /// C's `gs_zstencil_buffer::Rebuild` (`d3d11-rebuild.cpp.hpp:187-193`):
    /// recreate the texture and view from the retained dimensions/format.
    ///
    /// # Safety
    /// `d3d_device` is the live `ID3D11Device` from the rebuilt device.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), pure::HRError> {
        self.release();
        let desc = pure::zstencil_texture_desc(self.zs.width, self.zs.height, self.zs.format);
        let mut texture: *mut c_void = ptr::null_mut();
        // SAFETY: the device is live and the descriptor valid.
        let hr = unsafe { create_texture2d(d3d_device, &desc, &mut texture) };
        if hr < 0 || texture.is_null() {
            if !texture.is_null() {
                // SAFETY: release an out reference set on failure.
                unsafe { dxgi::release(texture) };
            }
            return Err(pure::HRError::new(
                pure::ERR_CREATE_DEPTH_STENCIL_TEXTURE,
                hr,
            ));
        }
        self.zs.texture = texture;
        let view_desc = pure::zstencil_view_desc(self.zs.format);
        let mut view: *mut c_void = ptr::null_mut();
        // SAFETY: the texture and device are live and the view descriptor
        // valid.
        let hr = unsafe { create_depth_stencil_view(d3d_device, texture, &view_desc, &mut view) };
        if hr < 0 || view.is_null() {
            if !view.is_null() {
                // SAFETY: release an out reference set on failure.
                unsafe { dxgi::release(view) };
            }
            return Err(pure::HRError::new(pure::ERR_CREATE_DEPTH_STENCIL_VIEW, hr));
        }
        self.zs.view = view;
        self.zs.device = d3d_device;
        Ok(())
    }
}

/// C's `gs_device::InitFactory` (`d3d11-subsystem.cpp.hpp:264-270`):
/// releases the existing factory (if any), creates a fresh
/// `IDXGIFactory1`, and stores it on success. On failure the stored factory
/// stays NULL and the `HRError` is `ERR_CREATE_DXGIFACTORY`.
///
/// # Safety
/// `state` is the live state behind a `device_create` handle.
pub(crate) unsafe fn init_factory(state: &mut DeviceState) -> Result<*mut c_void, pure::HRError> {
    let old = std::mem::replace(&mut state.factory, ptr::null_mut());
    if !old.is_null() {
        // SAFETY: we own the stored factory reference.
        unsafe { dxgi::release(old) };
    }
    let mut factory: *mut c_void = ptr::null_mut();
    // SAFETY: a valid IID and out pointer; on success we own `factory`.
    let hr = unsafe { dxgi::CreateDXGIFactory1(&dxgi::IID_IDXGI_FACTORY1, &mut factory) };
    if hr < 0 || factory.is_null() {
        if !factory.is_null() {
            // SAFETY: release an out reference if the API set one.
            unsafe { dxgi::release(factory) };
        }
        return Err(pure::HRError::new(pure::ERR_CREATE_DXGIFACTORY, hr));
    }
    state.factory = factory;
    Ok(factory)
}

/// C's `GetMonitorColorInfo` inner walk (`d3d11-subsystem.cpp.hpp:1331-1349`):
/// every adapter and output is enumerated until an `IDXGIOutput6::GetDesc1`
/// reports `desc.monitor == monitor`; returns `(bits_per_color,
/// color_space)`. Every acquired reference is released.
///
/// # Safety
/// `factory` is a live `IDXGIFactory1` and `monitor` a live `HMONITOR`.
unsafe fn find_monitor_color_desc(
    factory: *mut c_void,
    monitor: *mut c_void,
) -> Option<(u32, i32)> {
    let mut adapter_index = 0u32;
    loop {
        // SAFETY: factory is live; the returned adapter is released below.
        let adapter = unsafe { enum_adapters(factory, adapter_index) }?;
        let mut found = None;
        let mut output_index = 0u32;
        // SAFETY: adapter is live; every returned output is released below.
        while let Some(output) = unsafe { enum_outputs(adapter, output_index) } {
            // SAFETY: output is live; a failed QI is skipped.
            if let Some(output6) = unsafe { query_interface(output, &IID_IDXGI_OUTPUT6) } {
                // SAFETY: an all-zero DXGI_OUTPUT_DESC1 is a valid initial
                // value for the integer, float and pointer fields; GetDesc1
                // fills the structure.
                let mut desc: pure::DxgiOutputDesc1 = unsafe { std::mem::zeroed() };
                // SAFETY: output6 is live and desc is a valid out pointer.
                let hr = unsafe { get_desc1(output6, &mut desc) };
                // SAFETY: we own the QI reference.
                unsafe { dxgi::release(output6) };
                if hr >= 0 && desc.monitor == monitor {
                    found = Some((desc.bits_per_color, desc.color_space));
                }
            }
            // SAFETY: we own the enumerated output reference.
            unsafe { dxgi::release(output) };
            if found.is_some() {
                break;
            }
            output_index += 1;
        }
        // SAFETY: we own the enumerated adapter reference.
        unsafe { dxgi::release(adapter) };
        if let Some(desc) = found {
            return Some(desc);
        }
        adapter_index += 1;
    }
}

/// C's `gs_device::GetMonitorColorInfo`
/// (`d3d11-subsystem.cpp.hpp:1311-1349`): refreshes the factory when it is
/// no longer current (clearing the monitor cache), returns a cache hit, and
/// otherwise walks the adapters/outputs for the first matching desc. On a
/// match it queries the SDR white level, caches and returns the result; on
/// no match it returns the `(false, 8, 80)` fallback uncached. `InitFactory`
/// failures propagate.
///
/// Safe deviation: a NULL factory is treated as "not current" rather than
/// dereferenced (C would call `IsCurrent` on NULL after a failed
/// `InitFactory`).
///
/// # Safety
/// `device` is a live `device_create` handle and `monitor` a live
/// `HMONITOR`.
pub(crate) unsafe fn monitor_color_info(
    device: *mut gs_device_t,
    monitor: *mut c_void,
) -> Result<MonitorColorInfo, pure::HRError> {
    // SAFETY: device is live; scope reads/writes to the state borrows.
    let factory_is_current = unsafe {
        let state = d3d11::state(device);
        !state.factory.is_null() && is_current(state.factory)
    };
    if !factory_is_current {
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            let state = d3d11::state(device);
            init_factory(state)?;
            state.monitor_to_hdr.clear();
        }
    }
    let key = monitor as usize;
    // SAFETY: device is live; scope the read.
    let factory = unsafe { d3d11::state(device).factory };
    if factory.is_null() {
        return Ok(pure::MONITOR_COLOR_INFO_FALLBACK);
    }
    // SAFETY: device is live; scope the cache lookup.
    if let Some(cached) = unsafe {
        d3d11::state(device)
            .monitor_to_hdr
            .iter()
            .find(|(cached, _)| *cached == key)
            .map(|(_, info)| *info)
    } {
        return Ok(cached);
    }
    // SAFETY: factory is live; every reference is released inside.
    let Some((bits_per_color, color_space)) =
        (unsafe { find_monitor_color_desc(factory, monitor) })
    else {
        return Ok(pure::MONITOR_COLOR_INFO_FALLBACK);
    };
    // SAFETY: monitor is a live HMONITOR.
    let sdr_white_nits = unsafe { get_sdr_max_nits(monitor) };
    let info = pure::monitor_color_from_desc(bits_per_color, color_space, sdr_white_nits);
    // SAFETY: device is live; scope the cache insertion.
    unsafe { d3d11::state(device).monitor_to_hdr.push((key, info)) };
    Ok(info)
}

/// C's `wcscmp(a, b) == 0` over two `CCHDEVICENAME` (`WCHAR[32]`) buffers:
/// compares the UTF-16 code units up to the first NUL.
fn wide_eq_cstr(a: &[u16; 32], b: &[u16; 32]) -> bool {
    let end_a = a.iter().position(|&unit| unit == 0).unwrap_or(a.len());
    let end_b = b.iter().position(|&unit| unit == 0).unwrap_or(b.len());
    a[..end_a] == b[..end_b]
}

/// C's `GetPathInfo(PCWSTR pszDeviceName, DISPLAYCONFIG_PATH_INFO*)`
/// (`d3d11-subsystem.cpp.hpp:1187-1265`): asks for the active-path and mode
/// buffer sizes, retries on `ERROR_INSUFFICIENT_BUFFER`, matches each
/// path's source device name, and keeps the first match unless a later
/// path is an internal video output (clone priority). Returns
/// `E_INVALIDARG` when no path matches.
///
/// Safe deviation: `Vec::try_reserve_exact` replaces `new (std::nothrow)`;
/// allocation failure maps to `E_OUTOFMEMORY`.
unsafe fn get_path_info_for_device(device_name: &[u16; 32]) -> Result<PathInfo, i32> {
    let mut num_paths = 0u32;
    let mut num_modes = 0u32;
    let mut paths: Vec<PathInfo> = Vec::new();
    let mut modes: Vec<ModeInfo> = Vec::new();
    let mut hr: i32;
    loop {
        // SAFETY: valid out pointers for the buffer sizes.
        let code = unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes)
        };
        hr = pure::hr_from_win32(code as i32);
        if hr < 0 {
            break;
        }
        paths.clear();
        modes.clear();
        if paths.try_reserve_exact(num_paths as usize).is_err()
            || modes.try_reserve_exact(num_modes as usize).is_err()
        {
            hr = E_OUTOFMEMORY;
            break;
        }
        paths.resize(num_paths as usize, PathInfo::default());
        modes.resize(num_modes as usize, ModeInfo::default());
        // SAFETY: the buffers hold the requested element counts; the
        // topology id out pointer is NULL as in C.
        let code = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut num_paths,
                paths.as_mut_ptr(),
                &mut num_modes,
                modes.as_mut_ptr(),
                ptr::null_mut(),
            )
        };
        hr = pure::hr_from_win32(code as i32);
        if hr != pure::hr_from_win32(ERROR_INSUFFICIENT_BUFFER as i32) {
            break;
        }
    }
    if hr < 0 {
        return Err(hr);
    }

    let mut desired: Option<usize> = None;
    let count = (num_paths as usize).min(paths.len());
    for (index, path) in paths.iter().take(count).enumerate() {
        let mut source = SourceDeviceName::default();
        source.header.info_type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        source.header.size = std::mem::size_of::<SourceDeviceName>() as u32;
        source.header.adapter_id = path.source_info.adapter_id;
        source.header.id = path.source_info.id;
        // SAFETY: `source.header` is a valid DISPLAYCONFIG_DEVICE_INFO_HEADER
        // at the start of the properly sized DISPLAYCONFIG_SOURCE_DEVICE_NAME.
        let code = unsafe { DisplayConfigGetDeviceInfo(&mut source.header) };
        // C reassigns `hr` on every iteration and returns that final value.
        hr = pure::hr_from_win32(code as i32);
        if hr >= 0 && wide_eq_cstr(device_name, &source.view_gdi_device_name) {
            // Paths are in path-priority order: the first matching source
            // wins unless a later one is an internal video output.
            if desired.is_none()
                || pure::is_internal_video_output(path.target_info.output_technology as i32)
            {
                desired = Some(index);
            }
        }
    }
    match desired {
        Some(index) if hr >= 0 => Ok(paths[index]),
        Some(_) => Err(hr),
        None => Err(E_INVALIDARG),
    }
}

/// C's `GetPathInfo(HMONITOR, DISPLAYCONFIG_PATH_INFO*)`
/// (`d3d11-subsystem.cpp.hpp:1268-1285`): reads the monitor's GDI device
/// name with `GetMonitorInfoW`, then resolves its path.
///
/// # Safety
/// `monitor` is a live `HMONITOR`.
unsafe fn get_path_info_for_monitor(monitor: *mut c_void) -> Result<PathInfo, i32> {
    let mut info = MonitorInfoExW {
        cb_size: std::mem::size_of::<MonitorInfoExW>() as u32,
        ..MonitorInfoExW::default()
    };
    // SAFETY: `monitor` is a live HMONITOR and info is a valid out pointer
    // with `cb_size` set.
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        // SAFETY: GetLastError has no preconditions.
        let code = unsafe { GetLastError() };
        return Err(pure::hr_from_win32(code as i32));
    }
    // SAFETY: device name is a NUL-padded `[u16; 32]`.
    unsafe { get_path_info_for_device(&info.sz_device) }
}

/// C's `GetSdrMaxNits` (`d3d11-subsystem.cpp.hpp:1287-1309`): 80 nits
/// unless the monitor's path target reports
/// `DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL`, in which case
/// `(SDRWhiteLevel * 80) / 1000`. A monitor with no matching path stays at
/// the 80-nit default.
///
/// # Safety
/// `monitor` is a live `HMONITOR`.
unsafe fn get_sdr_max_nits(monitor: *mut c_void) -> u32 {
    let Ok(path) = (unsafe { get_path_info_for_monitor(monitor) }) else {
        return pure::SDR_MAX_NITS_DEFAULT;
    };
    let target = path.target_info;
    let mut level = SdrWhiteLevel::default();
    level.header.info_type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
    level.header.size = std::mem::size_of::<SdrWhiteLevel>() as u32;
    level.header.adapter_id = target.adapter_id;
    level.header.id = target.id;
    // SAFETY: `level.header` starts a properly sized
    // DISPLAYCONFIG_SDR_WHITE_LEVEL with header fields filled.
    let code = unsafe { DisplayConfigGetDeviceInfo(&mut level.header) };
    if code == ERROR_SUCCESS {
        pure::sdr_white_level_to_nits(level.sdr_white_level)
    } else {
        pure::SDR_MAX_NITS_DEFAULT
    }
}

/// C's `get_next_space(device, hwnd, effect)`
/// (`d3d11-subsystem.cpp.hpp:57-73`): only the flip-discard effect consults
/// the window's monitor color info; an `InitFactory` throw propagates.
///
/// # Safety
/// `device` is a live device and `hwnd` is NULL or a valid window handle.
unsafe fn next_space_for_window(
    device: *mut gs_device_t,
    hwnd: *mut c_void,
    effect: i32,
) -> Result<gs_color_space, pure::HRError> {
    let mut monitor = None;
    if effect == pure::DXGI_SWAP_EFFECT_FLIP_DISCARD {
        // SAFETY: MonitorFromWindow accepts NULL and a live hwnd.
        let hmonitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        if !hmonitor.is_null() {
            // SAFETY: device is live and hmonitor is a live HMONITOR.
            monitor = Some(unsafe { monitor_color_info(device, hmonitor)? });
        }
    }
    Ok(pure::get_next_space(effect, monitor))
}

/// C's `gs_device::UnbindShaderResourceSlots`
/// (`d3d11-subsystem.cpp.hpp:896-912`): walks the slot mask in contiguous
/// runs, clearing `cur_textures[slot]` for each set bit and issuing one
/// `PSSetShaderResources` call per run with an all-NULL view array.
///
/// # Safety
/// `state` is live device state and `state.context` a live
/// `ID3D11DeviceContext`.
pub(crate) unsafe fn unbind_context_shader_resource_slots(state: &mut DeviceState, slot_mask: u32) {
    let context = state.context;
    if context.is_null() {
        return;
    }
    let null_views: [*const c_void; GS_MAX_TEXTURES] = [ptr::null(); GS_MAX_TEXTURES];
    pure::unbind_shader_resource_slots(
        slot_mask,
        |slot| {
            if (slot as usize) < GS_MAX_TEXTURES {
                state.core.cur_textures[slot as usize] = ptr::null_mut();
            }
        },
        |start, count| {
            // SAFETY: context is live and `null_views` has GS_MAX_TEXTURES
            // entries; `count` is at most GS_MAX_TEXTURES and the API
            // reads only `count` entries from the pointer.
            unsafe { ps_set_shader_resources(context, start, count, null_views.as_ptr()) };
        },
    );
}

/// C's `gs_device::UnbindTextureFromDevice` (`d3d11-subsystem.cpp.hpp:931-953`):
/// clears SRV slots bound to the texture/resource, drops a matching
/// `cur_render_target`, and clears the OM render targets when the resource
/// was the bound render target.
///
/// # Safety
/// `device` is a live `device_create` handle and `tex`/`resource` are the
/// identity tokens stored in the pipeline tracker.
pub(crate) unsafe fn unbind_texture_from_device(
    device: *mut gs_device_t,
    tex: *mut c_void,
    resource: *mut c_void,
) {
    // SAFETY: device is live; scope the state borrow to the tracker call.
    let (srv_mask, bound_rt) = unsafe {
        d3d11::state(device)
            .core
            .unbind_texture_from_device(tex, resource)
    };
    if srv_mask != 0 {
        // SAFETY: device is live; scope the mutable borrow.
        unsafe {
            let state = d3d11::state(device);
            unbind_context_shader_resource_slots(state, srv_mask);
        }
    }
    if bound_rt {
        // SAFETY: device is live; scope the context read.
        let context = unsafe { d3d11::state(device).context };
        if !context.is_null() {
            // SAFETY: context is live; count 0 ignores the NULL array.
            unsafe { om_set_render_targets(context, 0, ptr::null(), ptr::null_mut()) };
        }
    }
}

/// The `TargetFields` of the active swap chain's embedded target
/// (`gs_swapchain::target`), for the shared borrow-safe field builders.
///
/// # Safety
/// `state` is live device state and `state.core.cur_swap_chain` is the
/// live boxed `GsSwapChain`.
pub(crate) unsafe fn cur_swap_chain_target_fields(state: &DeviceState) -> pure::TargetFields {
    // SAFETY: the caller guarantees `cur_swap_chain` is a live boxed
    // GsSwapChain.
    unsafe {
        (*state.core.cur_swap_chain.cast::<GsSwapChain>())
            .state
            .target
            .fields()
    }
}

/// The depth-stencil view behind `token`: NULL for NULL, the active swap
/// chain's embedded view when `token` is the active `swap_zs`, a standalone
/// `GsZStencil`'s view when `token` is a live handle from
/// `device_zstencil_create`, and NULL for any other (foreign or stale)
/// token without dereferencing it.
///
/// # Safety
/// `state` is live device state.
pub(crate) unsafe fn zstencil_view(state: &DeviceState, token: *mut c_void) -> *mut c_void {
    if token.is_null() {
        return ptr::null_mut();
    }
    if !state.core.cur_swap_chain.is_null() && token == state.core.swap_zs {
        // SAFETY: `cur_swap_chain` is the live boxed GsSwapChain.
        return unsafe {
            (*state.core.cur_swap_chain.cast::<GsSwapChain>())
                .state
                .zs
                .view
        };
    }
    if !state
        .live_zstencils
        .iter()
        .any(|&live| live.cast::<c_void>() == token)
    {
        return ptr::null_mut();
    }
    // SAFETY: `token` is registered in `live_zstencils`, so it is a live
    // GsZStencil that `gs_zstencil_destroy` has not freed yet.
    unsafe { (*token.cast::<GsZStencil>()).zs.view }
}

/// C's `device_resize_internal` (`d3d11-subsystem.cpp.hpp:1625-1642`):
/// maps `space` to the effective swap format, unbinds SRV slots holding
/// the swap chain target and the OM render targets, resizes the swap
/// chain (an `HRError` is logged and swallowed as C's catch does), then
/// stores the new space and invalidates the framebuffer.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
unsafe fn resize_internal(device: *mut gs_device_t, cx: u32, cy: u32, space: gs_color_space) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the read.
    let cur_swap = unsafe { d3d11::state(device).core.cur_swap_chain };
    if cur_swap.is_null() {
        return;
    }
    // SAFETY: `cur_swap` is the live boxed GsSwapChain recorded by
    // `device_load_swapchain`.
    let sc = unsafe { &mut *cur_swap.cast::<GsSwapChain>() };
    let format = pure::get_swap_format_from_space(space, sc.state.init_data.format);
    // SAFETY: the embedded target's address is the identity token C
    // compares against the bound render target.
    let target_addr = ptr::addr_of!(sc.state.target).cast::<c_void>().cast_mut();
    let target_texture = sc.state.target.texture;

    // SAFETY: device is live; scope the mutable state borrow.
    unsafe {
        let state = d3d11::state(device);
        let srv_mask = state
            .core
            .pipeline_state
            .unbind_texture(target_addr, target_texture);
        if srv_mask != 0 {
            unbind_context_shader_resource_slots(state, srv_mask);
        }
        let context = state.context;
        if !context.is_null() {
            // SAFETY: context is live; count 0 ignores the NULL array.
            om_set_render_targets(context, 0, ptr::null(), ptr::null_mut());
        }
        state.core.pipeline_state.clear_bound_render_target();
    }

    // SAFETY: `sc` is the live boxed swap chain; its device/swap/hwnd are
    // live.
    match unsafe { sc.resize(cx, cy, format) } {
        Ok(()) => {
            sc.state.space = space;
            // SAFETY: device is live; scope the write.
            unsafe { d3d11::state(device).core.cur_framebuffer_invalidate = true };
        }
        Err(error) => {
            // SAFETY: device is live; the catch log reads the device's
            // ID3D11Device only for device-removed details.
            unsafe { log_catch_error(pure::LOG_RESIZE_INTERNAL_FAILED, &error, device) };
        }
    }
}

/// C's `device_swapchain_create` (`d3d11-subsystem.cpp.hpp:1610-1622`):
/// constructs a `gs_swap_chain`; a thrown `HRError` logs the catch message
/// plus `LogD3D11ErrorDetails` and returns NULL. NULL device or data are
/// safe NULL returns with no log.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `data` is NULL or
/// points to a valid `gs_init_data` whose `window.hwnd` is a valid window.
pub(crate) unsafe fn device_swapchain_create(
    device: *mut gs_device_t,
    data: *const gs_init_data,
) -> *mut gs_swapchain_t {
    if device.is_null() || data.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: data is a valid pointer per the contract.
    let init_data = unsafe { &*data };
    // SAFETY: device and init_data are live/valid.
    match unsafe { GsSwapChain::new(device, init_data) } {
        Ok(sc) => {
            let token = Box::into_raw(sc).cast::<gs_swapchain_t>();
            // SAFETY: `device` is live and `token` is the new swap chain.
            unsafe {
                d3d11::state(device).objects.register(
                    super::rebuild_pure::ObjKind::SwapChain,
                    token.cast::<c_void>(),
                );
            }
            token
        }
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(pure::LOG_SWAPCHAIN_CREATE_FAILED, &error, device) };
            ptr::null_mut()
        }
    }
}

/// C's `device_resize` (`d3d11-subsystem.cpp.hpp:1644-1655`): a NULL
/// device or no active swap chain logs the warning and returns; otherwise
/// resolves the next color space and resizes. An `HRError` from the
/// monitor query (`InitFactory`) escapes C's export before
/// `device_resize_internal` runs; Rust logs it at the export boundary
/// (`device_resize (D3D11): %s (%08lX)` plus details) and returns without
/// resizing.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_resize(device: *mut gs_device_t, cx: u32, cy: u32) {
    if device.is_null() {
        log_plain(dxgi::LOG_WARNING, pure::LOG_RESIZE_NO_ACTIVE_SWAP);
        return;
    }
    // SAFETY: device is live; scope the reads.
    let (cur_swap, hwnd, effect) = unsafe {
        let state = d3d11::state(device);
        let cur_swap = state.core.cur_swap_chain;
        if cur_swap.is_null() {
            (cur_swap, ptr::null_mut(), 0)
        } else {
            // SAFETY: the token is the live boxed GsSwapChain.
            let sc = &*cur_swap.cast::<GsSwapChain>();
            (cur_swap, sc.hwnd, sc.state.swap_desc.swap_effect)
        }
    };
    if cur_swap.is_null() {
        log_plain(dxgi::LOG_WARNING, pure::LOG_RESIZE_NO_ACTIVE_SWAP);
        return;
    }
    // SAFETY: device is live and hwnd is the active swap chain's window.
    let space = match unsafe { next_space_for_window(device, hwnd, effect) } {
        Ok(space) => space,
        Err(error) => {
            // SAFETY: device is live; the catch log reads the device's
            // ID3D11Device only for device-removed details.
            unsafe { log_catch_error(pure::LOG_RESIZE_FAILED, &error, device) };
            return;
        }
    };
    // SAFETY: device and the active swap chain are live.
    unsafe { resize_internal(device, cx, cy, space) };
}

/// C's `device_update_color_space` (`d3d11-subsystem.cpp.hpp:1657-1673`):
/// a NULL device or no active swap chain logs the warning and returns;
/// otherwise resizes with zero dimensions when the window's next color
/// space differs from the swap chain's stored space. An `HRError` from the
/// monitor query escapes C's export before any resize; Rust logs it at the
/// export boundary (`device_update_color_space (D3D11): %s (%08lX)` plus
/// details) and returns.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_update_color_space(device: *mut gs_device_t) {
    if device.is_null() {
        log_plain(
            dxgi::LOG_WARNING,
            pure::LOG_UPDATE_COLOR_SPACE_NO_ACTIVE_SWAP,
        );
        return;
    }
    // SAFETY: device is live; scope the reads.
    let (cur_swap, hwnd, effect, current_space) = unsafe {
        let state = d3d11::state(device);
        let cur_swap = state.core.cur_swap_chain;
        if cur_swap.is_null() {
            (cur_swap, ptr::null_mut(), 0, pure::GS_CS_SRGB)
        } else {
            // SAFETY: the token is the live boxed GsSwapChain.
            let sc = &*cur_swap.cast::<GsSwapChain>();
            (
                cur_swap,
                sc.hwnd,
                sc.state.swap_desc.swap_effect,
                sc.state.space,
            )
        }
    };
    if cur_swap.is_null() {
        log_plain(
            dxgi::LOG_WARNING,
            pure::LOG_UPDATE_COLOR_SPACE_NO_ACTIVE_SWAP,
        );
        return;
    }
    // SAFETY: device is live and hwnd is the active swap chain's window.
    let next_space = match unsafe { next_space_for_window(device, hwnd, effect) } {
        Ok(space) => space,
        Err(error) => {
            // SAFETY: device is live; the catch log reads the device's
            // ID3D11Device only for device-removed details.
            unsafe { log_catch_error(pure::LOG_UPDATE_COLOR_SPACE_FAILED, &error, device) };
            return;
        }
    };
    if current_space != next_space {
        // SAFETY: device and the active swap chain are live.
        unsafe { resize_internal(device, 0, 0, next_space) };
    }
}

/// C's `device_zstencil_create` (`d3d11-subsystem.cpp.hpp:1762-1774`):
/// creates the depth-stencil texture then its view; a failure logs
/// `device_zstencil_create (D3D11): %s (%08lX)` plus
/// `LogD3D11ErrorDetails`, releases what was created and returns NULL.
/// Like C, `InitBuffer` runs unconditionally, so `GS_ZS_NONE` or zero
/// dimensions fail in `CreateTexture2D`. A NULL device returns NULL with
/// no log. On success the handle is registered in
/// `DeviceState::live_zstencils` so `zstencil_view` and
/// `set_render_target_internal` only accept live depth-stencils.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_zstencil_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    format: gs_zstencil_format,
) -> *mut gs_zstencil_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device is live; scope the read.
    let d3d_device = unsafe { d3d11::state(device).device };
    if d3d_device.is_null() {
        // A failed rebuild leaves the device torn down; log the catch line
        // and return NULL instead of calling CreateTexture2D on NULL.
        let error = pure::HRError::new(pure::ERR_CREATE_DEPTH_STENCIL_TEXTURE, 0);
        // SAFETY: device is live; a NULL ID3D11Device only skips the
        // device-removed details.
        unsafe { log_catch_error(pure::LOG_ZSTENCIL_CREATE_FAILED, &error, device) };
        return ptr::null_mut();
    }
    let desc = pure::zstencil_texture_desc(width, height, format);
    let mut texture: *mut c_void = ptr::null_mut();
    // SAFETY: d3d_device is live, desc is valid and texture a valid out
    // pointer.
    let hr = unsafe { create_texture2d(d3d_device, &desc, &mut texture) };
    if hr < 0 || texture.is_null() {
        if !texture.is_null() {
            // SAFETY: release an out reference if one was set.
            unsafe { dxgi::release(texture) };
        }
        let error = pure::HRError::new(pure::ERR_CREATE_DEPTH_STENCIL_TEXTURE, hr);
        // SAFETY: device is live.
        unsafe { log_catch_error(pure::LOG_ZSTENCIL_CREATE_FAILED, &error, device) };
        return ptr::null_mut();
    }
    let view_desc = pure::zstencil_view_desc(format);
    let mut view: *mut c_void = ptr::null_mut();
    // SAFETY: d3d_device is live, texture is the created 2D texture,
    // view_desc is valid and view a valid out pointer.
    let hr = unsafe { create_depth_stencil_view(d3d_device, texture, &view_desc, &mut view) };
    if hr < 0 || view.is_null() {
        if !view.is_null() {
            // SAFETY: release an out reference if one was set.
            unsafe { dxgi::release(view) };
        }
        // SAFETY: we own the texture reference and are aborting.
        unsafe { dxgi::release(texture) };
        let error = pure::HRError::new(pure::ERR_CREATE_DEPTH_STENCIL_VIEW, hr);
        // SAFETY: device is live.
        unsafe { log_catch_error(pure::LOG_ZSTENCIL_CREATE_FAILED, &error, device) };
        return ptr::null_mut();
    }
    let token = Box::into_raw(Box::new(GsZStencil {
        device,
        zs: pure::SwapZStencil {
            device: device.cast(),
            format,
            dxgi_format: pure::convert_gs_zstencil_format(format),
            width,
            height,
            texture,
            view,
        },
    }))
    .cast::<gs_zstencil_t>();
    // SAFETY: device is live; register the token so zstencil_view and
    // set_render_target_internal accept it.
    unsafe { d3d11::state(device).live_zstencils.push(token) };
    // SAFETY: device is live; register the token for the rebuild pass.
    unsafe {
        d3d11::state(device).objects.register(
            super::rebuild_pure::ObjKind::ZStencil,
            token.cast::<c_void>(),
        );
    }
    token
}

/// C's `gs_zstencil_destroy` (`d3d11-subsystem.cpp.hpp:3068-3071`): NULL
/// is a no-op; otherwise remove the live-token registration, release the
/// view then the texture and free the object. Safe deviation: when the
/// object's device still has it bound as `cur_zstencil_buffer`, clear that
/// token and invalidate the framebuffer (C leaves a dangling pointer).
///
/// # Safety
/// `zstencil` is NULL or a live handle from `device_zstencil_create` that
/// has not yet been destroyed.
pub(crate) unsafe fn gs_zstencil_destroy(zstencil: *mut gs_zstencil_t) {
    if zstencil.is_null() {
        return;
    }
    // SAFETY: the handle came from device_zstencil_create's Box::into_raw
    // and is freed exactly once.
    let mut obj = unsafe { Box::from_raw(zstencil.cast::<GsZStencil>()) };
    let device = obj.device;
    if !device.is_null() {
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            let state = d3d11::state(device);
            state.live_zstencils.retain(|&live| live != zstencil);
            state.objects.unregister(zstencil.cast::<c_void>());
            if state.core.cur_zstencil_buffer == zstencil.cast::<c_void>() {
                state.core.cur_zstencil_buffer = ptr::null_mut();
                state.core.cur_framebuffer_invalidate = true;
            }
        }
    }
    let refs = obj.zs.release();
    // [texture, view]: C++ member destruction releases view then texture.
    for reference in [refs[1], refs[0]] {
        if !reference.is_null() {
            // SAFETY: we own the stored COM reference.
            unsafe { dxgi::release(reference) };
        }
    }
    drop(obj);
}

/// C's `device_set_render_target_internal`
/// (`d3d11-subsystem.cpp.hpp:2169-2198`): substitutes the active swap
/// chain's embedded target/zs for NULLs (inside `DeviceCore`), applies the
/// state transition and logs the not-2D-texture error when a non-NULL
/// texture is neither the active swap chain's embedded target nor a live
/// 2D texture created by `device_texture_create`. A non-NULL `zstencil`
/// that is neither the active swap chain's embedded zs nor a live handle
/// from `device_zstencil_create` is treated as NULL instead of being
/// stored as a wild token.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `tex` and `zstencil`
/// are NULL or opaque tokens (foreign tokens are rejected without
/// dereferencing them).
unsafe fn set_render_target_internal(
    device: *mut gs_device_t,
    tex: *mut gs_texture_t,
    zstencil: *mut gs_zstencil_t,
    space: gs_color_space,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the mutable state borrow.
    let accepted = unsafe {
        let state = d3d11::state(device);
        let tex_token = tex.cast::<c_void>();
        let tex_is_2d = tex.is_null()
            || (!state.core.cur_swap_chain.is_null() && tex_token == state.core.swap_target)
            || textures::live_texture_type(state, tex) == Some(super::textures_pure::GS_TEXTURE_2D);
        let zs_token = zstencil.cast::<c_void>();
        let zs_is_live = zstencil.is_null()
            || (!state.core.cur_swap_chain.is_null() && zs_token == state.core.swap_zs)
            || state
                .live_zstencils
                .iter()
                .any(|&live| live.cast::<c_void>() == zs_token);
        let zs_token = if zs_is_live {
            zs_token
        } else {
            ptr::null_mut()
        };
        state
            .core
            .set_render_target_with_type(tex_token, zs_token, space, tex_is_2d)
    };
    if !accepted {
        log_plain(d3d11::LOG_ERROR, pure::LOG_RENDER_TARGET_NOT_2D);
    }
}

/// C's `device_set_render_target` (`d3d11-subsystem.cpp.hpp:2200-2203`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; see
/// `set_render_target_internal`.
pub(crate) unsafe fn device_set_render_target(
    device: *mut gs_device_t,
    tex: *mut gs_texture_t,
    zstencil: *mut gs_zstencil_t,
) {
    // SAFETY: per the contract above.
    unsafe { set_render_target_internal(device, tex, zstencil, pure::GS_CS_SRGB) };
}

/// C's `device_set_render_target_with_color_space`
/// (`d3d11-subsystem.cpp.hpp:2205-2209`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; see
/// `set_render_target_internal`.
pub(crate) unsafe fn device_set_render_target_with_color_space(
    device: *mut gs_device_t,
    tex: *mut gs_texture_t,
    zstencil: *mut gs_zstencil_t,
    space: gs_color_space,
) {
    // SAFETY: per the contract above.
    unsafe { set_render_target_internal(device, tex, zstencil, space) };
}

/// C's `device_set_cube_render_target` (`d3d11-subsystem.cpp.hpp:2213-2243`):
/// validates the cube token and applies the cube target transition, logging
/// the not-cube error when rejected.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `cubetex` and
/// `zstencil` are NULL or opaque tokens (foreign tokens are rejected
/// without dereferencing them).
pub(crate) unsafe fn device_set_cube_render_target(
    device: *mut gs_device_t,
    cubetex: *mut gs_texture_t,
    side: c_int,
    zstencil: *mut gs_zstencil_t,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the mutable state borrow.
    let accepted = unsafe {
        let state = d3d11::state(device);
        let tex_token = cubetex.cast::<c_void>();
        let tex_type = textures::live_texture_type(state, cubetex)
            .unwrap_or(super::textures_pure::GS_TEXTURE_2D);
        let zs_token = zstencil.cast::<c_void>();
        let zs_is_live = zstencil.is_null()
            || (!state.core.cur_swap_chain.is_null() && zs_token == state.core.swap_zs)
            || state
                .live_zstencils
                .iter()
                .any(|&live| live.cast::<c_void>() == zs_token);
        let zs_token = if zs_is_live {
            zs_token
        } else {
            ptr::null_mut()
        };
        match super::textures_pure::cube_target_update(
            state.core.cur_render_target,
            state.core.cur_render_side,
            state.core.cur_zstencil_buffer,
            tex_token,
            tex_type,
            side,
            zs_token,
            state.core.swap_target,
            state.core.swap_zs,
            !state.core.cur_swap_chain.is_null(),
        ) {
            super::textures_pure::CubeTargetUpdate::Unchanged => true,
            super::textures_pure::CubeTargetUpdate::NotCube => false,
            super::textures_pure::CubeTargetUpdate::Unbind { zs } => {
                state.core.cur_render_target = ptr::null_mut();
                state.core.cur_zstencil_buffer = zs;
                state.core.cur_render_side = 0;
                state.core.cur_color_space = pure::GS_CS_SRGB;
                state.core.cur_framebuffer_invalidate = true;
                true
            }
            super::textures_pure::CubeTargetUpdate::Applied { side, zs } => {
                state.core.cur_render_target = tex_token;
                state.core.cur_zstencil_buffer = zs;
                state.core.cur_render_side = side;
                state.core.cur_color_space = pure::GS_CS_SRGB;
                state.core.cur_framebuffer_invalidate = true;
                true
            }
        }
    };
    if !accepted {
        log_plain(
            d3d11::LOG_ERROR,
            super::textures_pure::LOG_SET_CUBE_NOT_CUBE,
        );
    }
}

/// C's `device_get_render_target` (`d3d11-subsystem.cpp.hpp:2151-2158`):
/// hides the active swap chain's embedded target; NULL device returns
/// NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_get_render_target(device: *const gs_device_t) -> *mut gs_texture_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device is live; scope the read.
    unsafe {
        d3d11::state(device.cast_mut())
            .core
            .visible_render_target()
            .cast()
    }
}

/// C's `device_get_zstencil_target` (`d3d11-subsystem.cpp.hpp:2160-2167`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_get_zstencil_target(device: *const gs_device_t) -> *mut gs_zstencil_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device is live; scope the read.
    unsafe {
        d3d11::state(device.cast_mut())
            .core
            .visible_zstencil_target()
            .cast()
    }
}

/// C's `device_get_color_space` (`d3d11-subsystem.cpp.hpp:1657-1660`):
/// returns the stored color space; NULL device returns `GS_CS_SRGB`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_get_color_space(device: *const gs_device_t) -> gs_color_space {
    if device.is_null() {
        return pure::GS_CS_SRGB;
    }
    // SAFETY: device is live; scope the read.
    unsafe { d3d11::state(device.cast_mut()).core.cur_color_space }
}

/// C's `device_get_size` (`d3d11-subsystem.cpp.hpp:1675-1685`): with an
/// active swap chain writes its target width/height; otherwise logs
/// `device_get_size (D3D11): no active swap` at `LOG_ERROR` and writes 0.
/// A NULL device takes the no-active-swap arm; each NULL out pointer is
/// skipped independently.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; each non-NULL out
/// pointer is valid for a `u32` write.
pub(crate) unsafe fn device_get_size(device: *const gs_device_t, cx: *mut u32, cy: *mut u32) {
    let (width, height) = if device.is_null() {
        (None, None)
    } else {
        // SAFETY: device is live; scope the read.
        let cur_swap = unsafe { d3d11::state(device.cast_mut()).core.cur_swap_chain };
        if cur_swap.is_null() {
            (None, None)
        } else {
            // SAFETY: `cur_swap` is the live boxed GsSwapChain.
            let target = unsafe { (*cur_swap.cast::<GsSwapChain>()).state.target };
            (Some(target.width), Some(target.height))
        }
    };
    match (width, height) {
        (Some(width), Some(height)) => {
            if !cx.is_null() {
                // SAFETY: cx is a valid out pointer per the contract.
                unsafe { *cx = width };
            }
            if !cy.is_null() {
                // SAFETY: cy is a valid out pointer per the contract.
                unsafe { *cy = height };
            }
        }
        _ => {
            log_plain(d3d11::LOG_ERROR, pure::LOG_GET_SIZE_NO_ACTIVE_SWAP);
            if !cx.is_null() {
                // SAFETY: cx is a valid out pointer per the contract.
                unsafe { *cx = 0 };
            }
            if !cy.is_null() {
                // SAFETY: cy is a valid out pointer per the contract.
                unsafe { *cy = 0 };
            }
        }
    }
}

/// C's `device_get_width` (`d3d11-subsystem.cpp.hpp:1687-1695`): active
/// swap chain target width, else the shared no-active-swap error and 0.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_get_width(device: *const gs_device_t) -> u32 {
    if device.is_null() {
        log_plain(d3d11::LOG_ERROR, pure::LOG_GET_SIZE_NO_ACTIVE_SWAP);
        return 0;
    }
    // SAFETY: device is live; scope the read.
    let cur_swap = unsafe { d3d11::state(device.cast_mut()).core.cur_swap_chain };
    if cur_swap.is_null() {
        log_plain(d3d11::LOG_ERROR, pure::LOG_GET_SIZE_NO_ACTIVE_SWAP);
        return 0;
    }
    // SAFETY: `cur_swap` is the live boxed GsSwapChain.
    unsafe { (*cur_swap.cast::<GsSwapChain>()).state.target.width }
}

/// C's `device_get_height` (`d3d11-subsystem.cpp.hpp:1697-1705`): active
/// swap chain target height, else the shared no-active-swap error and 0.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_get_height(device: *const gs_device_t) -> u32 {
    if device.is_null() {
        log_plain(d3d11::LOG_ERROR, pure::LOG_GET_SIZE_NO_ACTIVE_SWAP);
        return 0;
    }
    // SAFETY: device is live; scope the read.
    let cur_swap = unsafe { d3d11::state(device.cast_mut()).core.cur_swap_chain };
    if cur_swap.is_null() {
        log_plain(d3d11::LOG_ERROR, pure::LOG_GET_SIZE_NO_ACTIVE_SWAP);
        return 0;
    }
    // SAFETY: `cur_swap` is the live boxed GsSwapChain.
    unsafe { (*cur_swap.cast::<GsSwapChain>()).state.target.height }
}

/// C's `device_enable_framebuffer_srgb`
/// (`d3d11-subsystem.cpp.hpp:2245-2251`): stores a changed value and
/// invalidates the framebuffer; NULL device is a no-op.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_enable_framebuffer_srgb(device: *mut gs_device_t, enable: bool) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the state borrow.
    unsafe { d3d11::state(device).core.enable_framebuffer_srgb(enable) };
}

/// C's `device_framebuffer_srgb_enabled`
/// (`d3d11-subsystem.cpp.hpp:2253-2256`); NULL device returns false.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_framebuffer_srgb_enabled(device: *const gs_device_t) -> bool {
    if device.is_null() {
        return false;
    }
    // SAFETY: device is live; scope the read.
    unsafe { d3d11::state(device.cast_mut()).core.cur_framebuffer_srgb }
}

/// C's `device_begin_frame` (`d3d11-subsystem.cpp.hpp:2390-2396`): calls
/// `reset_duplicators()` so the next frame is acquired anew. A NULL device
/// is a no-op.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_begin_frame(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live per the contract above.
    super::duplicator::reset_duplicators(device);
}

/// C's `device_end_scene` (`d3d11-subsystem.cpp.hpp:2469-2473`): does
/// nothing. Tolerates a NULL device.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_end_scene(_device: *mut gs_device_t) {}

/// C's `device_begin_scene` (`d3d11-subsystem.cpp.hpp:2084-2096,2398-2401`):
/// clears every tracked SRV slot, zeroes `cur_textures` across the cleared
/// span and calls `PSSetShaderResources` with an all-NULL array. NULL
/// device is a no-op.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_begin_scene(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    let mut range = pure::SlotRange::default();
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        if !pure::clear_textures(&mut state.core.pipeline_state, &mut range) {
            return;
        }
        for i in 0..range.count as usize {
            let slot = range.start as usize + i;
            if slot < GS_MAX_TEXTURES {
                state.core.cur_textures[slot] = ptr::null_mut();
            }
        }
        if !state.context.is_null() {
            let views: [*const c_void; GS_MAX_TEXTURES] = [ptr::null(); GS_MAX_TEXTURES];
            // SAFETY: context is live and `views` is an all-NULL array of
            // GS_MAX_TEXTURES entries; range.count is at most that.
            ps_set_shader_resources(state.context, range.start, range.count, views.as_ptr());
        }
    }
}

/// C's `device_load_swapchain` (`d3d11-subsystem.cpp.hpp:2475-2498`):
/// translates the old swap chain's embedded target/zs tokens to NULL,
/// activates `swapchain` (or deactivates for NULL) and rebinds through
/// `device_set_render_target_internal`. NULL device is a no-op.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `swapchain` is NULL
/// or a live handle from `device_swapchain_create`.
pub(crate) unsafe fn device_load_swapchain(
    device: *mut gs_device_t,
    swapchain: *mut gs_swapchain_t,
) {
    if device.is_null() {
        return;
    }
    let token = if swapchain.is_null() {
        None
    } else {
        // SAFETY: non-NULL swapchain is a live boxed GsSwapChain.
        let sc = unsafe { &*swapchain.cast::<GsSwapChain>() };
        Some(pure::SwapChainToken {
            handle: swapchain.cast(),
            target: ptr::addr_of!(sc.state.target).cast::<c_void>().cast_mut(),
            zs: ptr::addr_of!(sc.state.zs).cast::<c_void>().cast_mut(),
            space: sc.state.space,
        })
    };
    // SAFETY: device is live; scope the state borrow.
    let is_cube = unsafe {
        let state = d3d11::state(device);
        !state.core.cur_render_target.is_null()
            && textures::live_texture_type(
                state,
                state.core.cur_render_target.cast::<gs_texture_t>(),
            ) == Some(super::textures_pure::GS_TEXTURE_CUBE)
    };
    // SAFETY: device is live; scope the state borrow. The non-cube branch
    // always passes `tex_is_2d = true`, so `load_swapchain_with_cube` cannot
    // reject the update and the oracle's failure arm (`set_cube_render_target`
    // not-cube error, `d3d11-subsystem.cpp.hpp:2480-2482`) is unreachable.
    unsafe {
        d3d11::state(device)
            .core
            .load_swapchain_with_cube(token, is_cube);
    }
}

/// C's `device_clear` (`d3d11-subsystem.cpp.hpp:2500-2525`): clears the
/// bound target's RTV (linear when sRGB is enabled) and/or the bound
/// depth-stencil view according to `clear_flags`. NULL device, NULL
/// color, NULL RTV and NULL view skip their respective calls; the Rust
/// arm skips the color clear independently of depth/stencil.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `color` is NULL or
/// points to a valid 4-float `vec4`; any bound token is one installed by
/// this slice.
pub(crate) unsafe fn device_clear(
    device: *mut gs_device_t,
    clear_flags: u32,
    color: *const vec4,
    depth: f32,
    stencil: u8,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the reads.
    let (context, cur_rt, cur_zs, srgb) = unsafe {
        let state = d3d11::state(device);
        (
            state.context,
            state.core.cur_render_target,
            state.core.cur_zstencil_buffer,
            state.core.cur_framebuffer_srgb,
        )
    };
    if clear_flags & pure::GS_CLEAR_COLOR != 0
        && !color.is_null()
        && !cur_rt.is_null()
        && !context.is_null()
    {
        // SAFETY: device is live; a non-NULL `cur_rt` is either the active
        // swap chain's embedded target or a live heap `Texture2d`/cube.
        let fields = unsafe {
            let state = d3d11::state(device);
            super::textures::target_fields(state, cur_rt, state.core.cur_render_side as usize)
        };
        if let Some(fields) = fields {
            let rtv = pure::select_target_view(&fields, srgb);
            if !rtv.is_null() {
                // SAFETY: context and rtv are live; vec4 is 4 f32s.
                unsafe { clear_render_target_view(context, rtv, color.cast::<f32>()) };
            }
        }
    }
    if !cur_zs.is_null() && !context.is_null() {
        let ds_flags = pure::depth_stencil_clear_flags(clear_flags);
        if ds_flags != 0 {
            // SAFETY: device is live; a non-NULL `cur_zs` is either the
            // active swap chain's embedded zs or a live `GsZStencil`.
            let view = unsafe { zstencil_view(d3d11::state(device), cur_zs) };
            if !view.is_null() {
                // SAFETY: context and view are live.
                unsafe { clear_depth_stencil_view(context, view, ds_flags, depth, stencil) };
            }
        }
    }
}

/// C's `device_is_present_ready` (`d3d11-subsystem.cpp.hpp:2527-2539`):
/// no swap chain logs the warning and returns false; a swap chain without
/// a waitable handle is ready; otherwise readiness is a zero-timeout wait
/// on the frame-latency waitable. NULL device returns false silently.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_is_present_ready(device: *mut gs_device_t) -> bool {
    if device.is_null() {
        return false;
    }
    // SAFETY: device is live; scope the read.
    let cur_swap = unsafe { d3d11::state(device).core.cur_swap_chain };
    if cur_swap.is_null() {
        log_plain(dxgi::LOG_WARNING, pure::LOG_IS_PRESENT_READY_NO_ACTIVE_SWAP);
        return false;
    }
    // SAFETY: `cur_swap` is the live boxed GsSwapChain.
    let waitable = unsafe { (*cur_swap.cast::<GsSwapChain>()).waitable };
    if waitable.is_null() {
        return true;
    }
    // SAFETY: waitable is the handle owned by the swap chain.
    let wait_result = unsafe { WaitForSingleObject(waitable, 0) };
    wait_result == WAIT_OBJECT_0
}

/// C's `device_present` (`d3d11-subsystem.cpp.hpp:2541-2557`): no swap
/// chain logs the warning and returns; otherwise unbinds all OM render
/// targets, clears the tracker's bound render target, invalidates the
/// framebuffer, and presents with interval 1 when a waitable exists, else
/// 0. A removed or reset device triggers `RebuildDevice`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_present(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the reads.
    let (cur_swap, context) = unsafe {
        let state = d3d11::state(device);
        (state.core.cur_swap_chain, state.context)
    };
    if cur_swap.is_null() {
        log_plain(dxgi::LOG_WARNING, pure::LOG_PRESENT_NO_ACTIVE_SWAP);
        return;
    }
    // SAFETY: `cur_swap` is the live boxed GsSwapChain.
    let (swap, waitable) = unsafe {
        let sc = &*cur_swap.cast::<GsSwapChain>();
        (sc.swap, sc.waitable)
    };
    // SAFETY: device is live; context is NULL or live.
    unsafe {
        if !context.is_null() {
            om_set_render_targets(context, 0, ptr::null(), ptr::null_mut());
        }
        let state = d3d11::state(device);
        state.core.pipeline_state.clear_bound_render_target();
        state.core.cur_framebuffer_invalidate = true;
    }
    let interval = if waitable.is_null() { 0 } else { 1 };
    if swap.is_null() {
        // A failed rebuild released the swap chain's `IDXGISwapChain`; log
        // the oracle's no-active-swap warning instead of presenting NULL.
        log_plain(dxgi::LOG_WARNING, pure::LOG_PRESENT_NO_ACTIVE_SWAP);
        return;
    }
    // SAFETY: swap is the live IDXGISwapChain created with GsSwapChain.
    let hr = unsafe { present(swap, interval, 0) };
    if super::rebuild_pure::is_device_lost(hr) {
        // SAFETY: the device is live and present reported a lost device.
        unsafe { super::rebuild::rebuild_device(device) };
    }
}

/// C's `device_flush` (`d3d11-subsystem.cpp.hpp:2559-2562`):
/// `context->Flush()`. NULL device is a no-op.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_flush(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; scope the read.
    let context = unsafe { d3d11::state(device).context };
    if !context.is_null() {
        // SAFETY: context is a live device context.
        unsafe { flush(context) };
    }
}

/// C's `gs_swapchain_destroy` (`d3d11-subsystem.cpp.hpp:2838-2852`): NULL
/// is a no-op. Otherwise unbind the embedded target texture from the
/// device (clearing SRV slots, the bound target and OM render targets as
/// needed), deactivate it if it is the active swap chain through
/// `device_load_swapchain(NULL)`, then release its references/handle and
/// free the object.
///
/// # Safety
/// `swapchain` is NULL or a live handle from `device_swapchain_create`
/// not yet destroyed.
pub(crate) unsafe fn gs_swapchain_destroy(swapchain: *mut gs_swapchain_t) {
    if swapchain.is_null() {
        return;
    }
    // SAFETY: the handle came from device_swapchain_create's Box::into_raw
    // and is read before being freed once below.
    let sc_ptr = swapchain.cast::<GsSwapChain>();
    let (device, target_addr, target_texture) = unsafe {
        let sc = &*sc_ptr;
        (
            sc.device,
            ptr::addr_of!(sc.state.target).cast::<c_void>().cast_mut(),
            sc.state.target.texture,
        )
    };
    if !device.is_null() {
        // SAFETY: device is live; the target token/texture are those of
        // this live swap chain.
        unsafe { unbind_texture_from_device(device, target_addr, target_texture) };
        // SAFETY: device is live; scope the active-handle read.
        let active = unsafe { d3d11::state(device).core.cur_swap_chain };
        if active == swapchain.cast::<c_void>() {
            // SAFETY: device is live and the handle is the active swap
            // chain.
            unsafe { device_load_swapchain(device, ptr::null_mut()) };
        }
        // SAFETY: device is live; remove the token from the rebuild registry.
        unsafe {
            d3d11::state(device)
                .objects
                .unregister(swapchain.cast::<c_void>());
        }
    }
    // SAFETY: reclaims the boxed object; releases every stored COM
    // reference and the waitable handle before dropping it.
    let mut sc = unsafe { Box::from_raw(sc_ptr) };
    // SAFETY: `sc` still owns all its references/handle.
    unsafe { sc.release_resources() };
    drop(sc);
}

/// C's `device_is_monitor_hdr` (`d3d11-subsystem.cpp.hpp:3284-3288`):
/// returns `GetMonitorColorInfo(monitor).hdr`. NULL device or NULL monitor
/// returns false. Safe deviation: an `InitFactory` failure inside
/// `GetMonitorColorInfo` (a C++ throw that terminates) returns false.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `monitor` is NULL
/// or a live `HMONITOR`.
pub(crate) unsafe fn device_is_monitor_hdr(device: *mut gs_device_t, monitor: *mut c_void) -> bool {
    if device.is_null() || monitor.is_null() {
        return false;
    }
    // SAFETY: device and monitor are live; InitFactory failure maps to
    // the false fallback.
    match unsafe { monitor_color_info(device, monitor) } {
        Ok(info) => info.hdr,
        Err(_) => false,
    }
}

/// Releases the `GsSwapChain` behind a registered `ObjKind::SwapChain`
/// token, leaving the heap object allocated for `rebuild_swapchain_token`.
pub(crate) fn release_swapchain_token(swapchain: *mut gs_swapchain_t) {
    if swapchain.is_null() {
        return;
    }
    // SAFETY: registry entries are live `GsSwapChain` handles.
    unsafe { (*swapchain.cast::<GsSwapChain>()).release() };
}

/// C's `gs_swap_chain::Rebuild` for a registered swap chain token.
///
/// # Safety
/// `swapchain` is NULL or a live `GsSwapChain` handle whose device was
/// rebuilt.
pub(crate) unsafe fn rebuild_swapchain_token(
    swapchain: *mut gs_swapchain_t,
) -> Result<(), pure::HRError> {
    if swapchain.is_null() {
        return Ok(());
    }
    // SAFETY: per the contract above; the registry keeps the handle alive
    // across the rebuild.
    unsafe { (*swapchain.cast::<GsSwapChain>()).rebuild() }
}

/// Releases the `GsZStencil` behind a registered `ObjKind::ZStencil`
/// token, leaving the heap object allocated for `rebuild_zstencil_token`.
pub(crate) fn release_zstencil_token(zstencil: *mut gs_zstencil_t) {
    if zstencil.is_null() {
        return;
    }
    // SAFETY: registry entries are live `GsZStencil` handles.
    unsafe { (*zstencil.cast::<GsZStencil>()).release() };
}

/// C's `gs_zstencil_buffer::Rebuild` for a registered depth-stencil token.
///
/// # Safety
/// `zstencil` is NULL or a live `GsZStencil` handle; `d3d_device` is the
/// live device from the rebuild.
pub(crate) unsafe fn rebuild_zstencil_token(
    zstencil: *mut gs_zstencil_t,
    d3d_device: *mut c_void,
) -> Result<(), pure::HRError> {
    if zstencil.is_null() {
        return Ok(());
    }
    // SAFETY: per the contract above; the registry keeps the handle alive
    // across the rebuild.
    unsafe { (*zstencil.cast::<GsZStencil>()).rebuild(d3d_device) }
}
