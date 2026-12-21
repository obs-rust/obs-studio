//! Pure, device-free helpers of the D3D11 optional extras: desktop
//! duplication (capture plan, monitor info, frame classification and color
//! space), the NV12/P010 feature gate and planar/GDI texture descriptors,
//! keyed-mutex result mapping, the loss-callback and duplicator registries,
//! and the verbatim log strings from `libobs-d3d11/d3d11-duplicator.cpp.hpp`,
//! `libobs-d3d11/d3d11-duplicator-offload.hpp`, `libobs-d3d11/d3d11-subsystem.hpp`,
//! `libobs-d3d11/d3d11-subsystem.cpp.hpp` and
//! `libobs-d3d11/d3d11-texture2d.cpp.hpp`.
//!
//! Only `core` is used here: no sibling or crate imports, no `#[no_mangle]`
//! and no `unsafe`. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib, whose exports CGU would duplicate the
//! `obs-graphics` and `obs-c-oracle` symbols in `obs-tests-graphics`.

#![allow(non_camel_case_types, reason = "names mirror the C headers verbatim")]

use core::ffi::{CStr, c_int, c_void};

/// `enum gs_color_format` of `libobs/graphics/graphics.h`.
pub type gs_color_format = c_int;
/// `enum gs_color_space` of `libobs/graphics/graphics.h`.
pub type gs_color_space = c_int;

/// `enum gs_color_format` values (`libobs/graphics/graphics.h:56-80`).
pub const GS_UNKNOWN: gs_color_format = 0;
pub const GS_R8: gs_color_format = 2;
pub const GS_RGBA: gs_color_format = 3;
pub const GS_BGRX: gs_color_format = 4;
pub const GS_BGRA: gs_color_format = 5;
pub const GS_R16: gs_color_format = 8;
pub const GS_R8G8: gs_color_format = 18;
pub const GS_RGBA_UNORM: gs_color_format = 19;
pub const GS_BGRX_UNORM: gs_color_format = 20;
pub const GS_BGRA_UNORM: gs_color_format = 21;
pub const GS_RG16: gs_color_format = 22;

/// `enum gs_color_space` values (`libobs/graphics/graphics.h:82-87`).
pub const GS_CS_SRGB: gs_color_space = 0;
pub const GS_CS_SRGB_16F: gs_color_space = 1;
pub const GS_CS_709_EXTENDED: gs_color_space = 2;
pub const GS_CS_709_SCRGB: gs_color_space = 3;

/// Texture flags (`libobs/graphics/graphics.h:462-470`).
pub const GS_BUILD_MIPMAPS: u32 = 1 << 0;
pub const GS_DYNAMIC: u32 = 1 << 1;
pub const GS_RENDER_TARGET: u32 = 1 << 2;
pub const GS_SHARED_TEX: u32 = 1 << 5;
pub const GS_SHARED_KM_TEX: u32 = 1 << 6;

/// `GS_INVALID_HANDLE` (`libobs/graphics/graphics.h`): the result for a
/// NULL, non-2D or non-shared texture and the missing-export fallback of
/// `gs_texture_get_shared_handle`.
pub const GS_INVALID_HANDLE: u32 = u32::MAX;

/// `DXGI_FORMAT` values (`shared/dxgiformat.h:23-117`) used by the planar
/// Y/UV planes, the GDI texture, the duplicator and the format gate.
pub const DXGI_FORMAT_R16G16B16A16_FLOAT: i32 = 10;
pub const DXGI_FORMAT_R16G16_UNORM: i32 = 35;
pub const DXGI_FORMAT_R8G8_UNORM: i32 = 49;
pub const DXGI_FORMAT_R8_UNORM: i32 = 61;
pub const DXGI_FORMAT_B8G8R8A8_UNORM: i32 = 87;
pub const DXGI_FORMAT_NV12: i32 = 103;
pub const DXGI_FORMAT_P010: i32 = 104;

/// `DXGI_MODE_ROTATION` values (`shared/dxgitype.h:76-80`).
pub const DXGI_MODE_ROTATION_UNSPECIFIED: i32 = 0;
pub const DXGI_MODE_ROTATION_IDENTITY: i32 = 1;
pub const DXGI_MODE_ROTATION_ROTATE90: i32 = 2;
pub const DXGI_MODE_ROTATION_ROTATE180: i32 = 3;
pub const DXGI_MODE_ROTATION_ROTATE270: i32 = 4;

/// `S_OK`, DXGI errors, and the Win32 timeout/errno pair used by the keyed
/// mutex (`shared/winerror.h`, `ucrt/errno.h`).
pub const S_OK: i32 = 0;
pub const DXGI_ERROR_NOT_FOUND: i32 = 0x887a_0002u32 as i32;
pub const DXGI_ERROR_ACCESS_LOST: i32 = 0x887a_0026u32 as i32;
pub const DXGI_ERROR_WAIT_TIMEOUT: i32 = 0x887a_0027u32 as i32;
pub const WAIT_TIMEOUT: i32 = 258;
pub const ETIMEDOUT: i32 = 138;

/// `D3D11_FORMAT_SUPPORT_*` (`um/d3d11.h:6253-6262`): both bits are
/// required by `CheckFormat` (`d3d11-subsystem.cpp.hpp:571-577`).
pub const D3D11_FORMAT_SUPPORT_TEXTURE2D: u32 = 0x20;
pub const D3D11_FORMAT_SUPPORT_RENDER_TARGET: u32 = 0x4000;

/// D3D11 descriptor flags (`um/d3d11.h`) and the feature enum value
/// `D3D11_FEATURE_D3D11_OPTIONS` (`:7524-7529`).
pub const D3D11_BIND_SHADER_RESOURCE: u32 = 0x8;
pub const D3D11_BIND_RENDER_TARGET: u32 = 0x20;
pub const D3D11_USAGE_DEFAULT: u32 = 0;
pub const D3D11_USAGE_DYNAMIC: u32 = 2;
pub const D3D11_CPU_ACCESS_WRITE: u32 = 0x1_0000;
pub const D3D11_RESOURCE_MISC_SHARED: u32 = 0x2;
pub const D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX: u32 = 0x100;
pub const D3D11_RESOURCE_MISC_GDI_COMPATIBLE: u32 = 0x200;
pub const D3D11_RESOURCE_MISC_SHARED_NTHANDLE: u32 = 0x800;
pub const D3D11_FEATURE_D3D11_OPTIONS: i32 = 5;

/// Adapter IDs read by the NV12 gate and `FastClearSupported`:
/// Microsoft's basic render driver (WARP) and NVIDIA.
pub const WARP_VENDOR_ID: u32 = 0x1414;
pub const WARP_DEVICE_ID: u32 = 0x8c;
pub const NVIDIA_VENDOR_ID: u32 = 0x10de;

/// `obs_d3d11::kDuplicatorOffloadRingCapacity`
/// (`d3d11-duplicator-offload.hpp:12`).
pub const K_DUPLICATOR_OFFLOAD_RING_CAPACITY: u32 = 3;

/// `struct gs_device_loss` (`libobs/graphics/graphics.h:191-195`): the
/// callbacks copied into `gs_device::loss_callbacks` by
/// `device_register_loss_callbacks`. The second callback's first argument
/// is the new `ID3D11Device *` that `RebuildDevice` passes
/// (`d3d11-rebuild.cpp.hpp:604-606`), not a `gs_device_t *`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct gs_device_loss {
    pub device_loss_release: Option<unsafe extern "C" fn(*mut c_void)>,
    pub device_loss_rebuild: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    pub data: *mut c_void,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<gs_device_loss>() == 24);
    assert!(core::mem::offset_of!(gs_device_loss, device_loss_release) == 0);
    assert!(core::mem::offset_of!(gs_device_loss, device_loss_rebuild) == 8);
    assert!(core::mem::offset_of!(gs_device_loss, data) == 16);
};
#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(core::mem::size_of::<gs_device_loss>() == 12);
    assert!(core::mem::offset_of!(gs_device_loss, device_loss_release) == 0);
    assert!(core::mem::offset_of!(gs_device_loss, device_loss_rebuild) == 4);
    assert!(core::mem::offset_of!(gs_device_loss, data) == 8);
};

/// `struct gs_monitor_info` (`libobs/graphics/graphics.h:197-203`). C uses
/// `int rotation_degrees; long x, y, cx, cy;`; on Windows `long` is 32-bit,
/// so `i32` (not `c_long`, which is 64-bit on non-Windows targets) keeps
/// the 20-byte Windows ABI everywhere.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct gs_monitor_info {
    pub rotation_degrees: i32,
    pub x: i32,
    pub y: i32,
    pub cx: i32,
    pub cy: i32,
}

const _: () = {
    assert!(core::mem::size_of::<gs_monitor_info>() == 20);
    assert!(core::mem::offset_of!(gs_monitor_info, rotation_degrees) == 0);
    assert!(core::mem::offset_of!(gs_monitor_info, x) == 4);
    assert!(core::mem::offset_of!(gs_monitor_info, y) == 8);
    assert!(core::mem::offset_of!(gs_monitor_info, cx) == 12);
    assert!(core::mem::offset_of!(gs_monitor_info, cy) == 16);
};

/// `RECT` (windef.h): four 32-bit coordinates.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `DXGI_OUTPUT_DESC` (`shared/dxgi.h:226-233`), written by
/// `IDXGIOutput::GetDesc` and read by `device_get_duplicator_monitor_info`
/// and `gs_duplicator::Start`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DxgiOutputDesc {
    pub device_name: [u16; 32],
    pub desktop_coordinates: Rect,
    pub attached_to_desktop: i32,
    pub rotation: i32,
    pub monitor: *mut c_void,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<Rect>() == 16);
    assert!(core::mem::size_of::<DxgiOutputDesc>() == 96);
    assert!(core::mem::offset_of!(DxgiOutputDesc, device_name) == 0);
    assert!(core::mem::offset_of!(DxgiOutputDesc, desktop_coordinates) == 64);
    assert!(core::mem::offset_of!(DxgiOutputDesc, attached_to_desktop) == 80);
    assert!(core::mem::offset_of!(DxgiOutputDesc, rotation) == 84);
    assert!(core::mem::offset_of!(DxgiOutputDesc, monitor) == 88);
};
#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(core::mem::size_of::<Rect>() == 16);
    assert!(core::mem::size_of::<DxgiOutputDesc>() == 92);
    assert!(core::mem::offset_of!(DxgiOutputDesc, desktop_coordinates) == 64);
    assert!(core::mem::offset_of!(DxgiOutputDesc, attached_to_desktop) == 80);
    assert!(core::mem::offset_of!(DxgiOutputDesc, rotation) == 84);
    assert!(core::mem::offset_of!(DxgiOutputDesc, monitor) == 88);
};

/// `LUID` (winnt.h): the low and high halves packed by `pack_dxgi_luid`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Luid {
    pub low_part: u32,
    pub high_part: i32,
}

/// `DXGI_ADAPTER_DESC1` (`shared/dxgi.h:2516-2528`), read by
/// `IDXGIAdapter1::GetDesc1` on the candidate monitor-owner adapter.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DxgiAdapterDesc1 {
    pub description: [u16; 128],
    pub vendor_id: u32,
    pub device_id: u32,
    pub subsys_id: u32,
    pub revision: u32,
    pub dedicated_video_memory: usize,
    pub dedicated_system_memory: usize,
    pub shared_system_memory: usize,
    pub adapter_luid: Luid,
    pub flags: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<Luid>() == 8);
    assert!(core::mem::size_of::<DxgiAdapterDesc1>() == 312);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, vendor_id) == 256);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, device_id) == 260);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, dedicated_video_memory) == 272);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, dedicated_system_memory) == 280);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, shared_system_memory) == 288);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, adapter_luid) == 296);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, flags) == 304);
};
#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(core::mem::size_of::<Luid>() == 8);
    assert!(core::mem::size_of::<DxgiAdapterDesc1>() == 296);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, vendor_id) == 256);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, device_id) == 260);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, dedicated_video_memory) == 272);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, dedicated_system_memory) == 276);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, shared_system_memory) == 280);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, adapter_luid) == 284);
    assert!(core::mem::offset_of!(DxgiAdapterDesc1, flags) == 292);
};

/// `DXGI_OUTDUPL_POINTER_POSITION` (`shared/dxgi1_2.h:241-245`): `POINT`
/// plus a `BOOL Visible`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DxgiOutduplPointerPosition {
    pub x: i32,
    pub y: i32,
    pub visible: i32,
}

/// `DXGI_OUTDUPL_FRAME_INFO` (`shared/dxgi1_2.h:264-274`), written by
/// `AcquireNextFrame`. `LARGE_INTEGER` is stored as its signed 64-bit
/// `QuadPart`, which is what the cursor-only test reads.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DxgiOutduplFrameInfo {
    pub last_present_time: i64,
    pub last_mouse_update_time: i64,
    pub accumulated_frames: u32,
    pub rects_coalesced: i32,
    pub protected_content_masked_out: i32,
    pub pointer_position: DxgiOutduplPointerPosition,
    pub total_metadata_buffer_size: u32,
    pub pointer_shape_buffer_size: u32,
}

const _: () = {
    assert!(core::mem::size_of::<DxgiOutduplPointerPosition>() == 12);
    assert!(core::mem::offset_of!(DxgiOutduplPointerPosition, x) == 0);
    assert!(core::mem::offset_of!(DxgiOutduplPointerPosition, y) == 4);
    assert!(core::mem::offset_of!(DxgiOutduplPointerPosition, visible) == 8);
    assert!(core::mem::size_of::<DxgiOutduplFrameInfo>() == 48);
    assert!(core::mem::offset_of!(DxgiOutduplFrameInfo, last_present_time) == 0);
    assert!(core::mem::offset_of!(DxgiOutduplFrameInfo, last_mouse_update_time) == 8);
    assert!(core::mem::offset_of!(DxgiOutduplFrameInfo, accumulated_frames) == 16);
    assert!(core::mem::offset_of!(DxgiOutduplFrameInfo, rects_coalesced) == 20);
    assert!(core::mem::offset_of!(DxgiOutduplFrameInfo, protected_content_masked_out) == 24);
    assert!(core::mem::offset_of!(DxgiOutduplFrameInfo, pointer_position) == 28);
    assert!(core::mem::offset_of!(DxgiOutduplFrameInfo, total_metadata_buffer_size) == 40);
    assert!(core::mem::offset_of!(DxgiOutduplFrameInfo, pointer_shape_buffer_size) == 44);
};

/// `D3D11_FEATURE_DATA_D3D11_OPTIONS` (`um/d3d11.h:7589-7605`): fourteen
/// 32-bit `BOOL`s. `CheckFeatureSupport` gates NV12/P010 and fast clear on
/// the last field, `ExtendedResourceSharing` (offset 52).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11FeatureDataD3d11Options {
    pub output_merger_logic_op: i32,
    pub uav_only_rendering_forced_sample_count: i32,
    pub discard_apis_seen_by_driver: i32,
    pub flags_for_update_and_copy_seen_by_driver: i32,
    pub clear_view: i32,
    pub copy_with_overlap: i32,
    pub constant_buffer_partial_update: i32,
    pub constant_buffer_offsetting: i32,
    pub map_no_overwrite_on_dynamic_constant_buffer: i32,
    pub map_no_overwrite_on_dynamic_buffer_srv: i32,
    pub multisample_rtv_with_forced_sample_count_one: i32,
    pub sad4_shader_instructions: i32,
    pub extended_doubles_shader_instructions: i32,
    pub extended_resource_sharing: i32,
}

const _: () = {
    assert!(core::mem::size_of::<D3d11FeatureDataD3d11Options>() == 56);
    assert!(core::mem::offset_of!(D3d11FeatureDataD3d11Options, output_merger_logic_op) == 0);
    assert!(core::mem::offset_of!(D3d11FeatureDataD3d11Options, extended_resource_sharing) == 52);
};

/// `DXGI_SAMPLE_DESC` (dxgi.h), the `SampleDesc` member of
/// `D3D11_TEXTURE2D_DESC`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DxgiSampleDesc {
    pub count: u32,
    pub quality: u32,
}

/// `D3D11_TEXTURE2D_DESC` (d3d11.h), the descriptor `gs_texture_2d::
/// InitTexture` builds for the planar Y and GDI textures. Layout-identical
/// to `textures_pure::D3d11Texture2DDesc`; each pure module is included
/// standalone, so the layout is restated here rather than imported.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11Texture2DDesc {
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub array_size: u32,
    pub format: i32,
    pub sample_desc: DxgiSampleDesc,
    pub usage: u32,
    pub bind_flags: u32,
    pub cpu_access_flags: u32,
    pub misc_flags: u32,
}

const _: () = {
    assert!(core::mem::size_of::<DxgiSampleDesc>() == 8);
    assert!(core::mem::size_of::<D3d11Texture2DDesc>() == 44);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, format) == 16);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, sample_desc) == 20);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, usage) == 28);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, bind_flags) == 32);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, cpu_access_flags) == 36);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, misc_flags) == 40);
};

/// `obs_d3d11::DuplicatorCaptureMode`
/// (`d3d11-duplicator-offload.hpp:14-18`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuplicatorCaptureMode {
    Unavailable = 0,
    DirectSameAdapter = 1,
    CoLocatedCrossAdapterRing = 2,
}

/// `obs_d3d11::DuplicatorCapturePlan`
/// (`d3d11-duplicator-offload.hpp:20-26`). The x86 layout is not used by
/// any export, so only the x64 layout is asserted here.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuplicatorCapturePlan {
    pub mode: DuplicatorCaptureMode,
    pub owner_adapter_index: u32,
    pub owner_adapter_luid: u64,
    pub ring_capacity: u32,
    pub requires_cross_adapter_ring: bool,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<DuplicatorCaptureMode>() == 4);
    assert!(core::mem::size_of::<DuplicatorCapturePlan>() == 24);
    assert!(core::mem::offset_of!(DuplicatorCapturePlan, mode) == 0);
    assert!(core::mem::offset_of!(DuplicatorCapturePlan, owner_adapter_index) == 4);
    assert!(core::mem::offset_of!(DuplicatorCapturePlan, owner_adapter_luid) == 8);
    assert!(core::mem::offset_of!(DuplicatorCapturePlan, ring_capacity) == 16);
    assert!(core::mem::offset_of!(DuplicatorCapturePlan, requires_cross_adapter_ring) == 20);
};

/// Outcome of `IDXGIOutputDuplication::AcquireNextFrame`'s HRESULT in
/// `gs_duplicator_update_frame` (`d3d11-duplicator.cpp.hpp:349-362`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquireOutcome {
    Frame,
    AccessLost,
    WaitTimeout,
    Failed,
}

/// `pack_dxgi_luid` (`d3d11-duplicator.cpp.hpp:20-24`): `HighPart` cast to
/// `u32` in the upper half, `LowPart` in the lower.
pub fn pack_dxgi_luid(low: u32, high: i32) -> u64 {
    (u64::from(high as u32) << 32) | u64::from(low)
}

/// `SelectDuplicatorCapturePlan` (`d3d11-duplicator-offload.hpp:28-46`):
/// a zero owner LUID is always unavailable, an unknown or matching OBS LUID
/// uses the OBS adapter directly, and a different owner needs the
/// co-located cross-adapter ring when the host supports it. Every field of
/// each returned struct mirrors the C aggregate initialization.
pub fn select_duplicator_capture_plan(
    obs_adapter_luid: u64,
    monitor_owner_index: u32,
    monitor_owner_luid: u64,
    cross_adapter_supported: bool,
) -> DuplicatorCapturePlan {
    if monitor_owner_luid == 0 {
        return DuplicatorCapturePlan {
            mode: DuplicatorCaptureMode::Unavailable,
            owner_adapter_index: 0,
            owner_adapter_luid: 0,
            ring_capacity: 0,
            requires_cross_adapter_ring: false,
        };
    }
    if obs_adapter_luid == 0 || obs_adapter_luid == monitor_owner_luid {
        return DuplicatorCapturePlan {
            mode: DuplicatorCaptureMode::DirectSameAdapter,
            owner_adapter_index: monitor_owner_index,
            owner_adapter_luid: monitor_owner_luid,
            ring_capacity: 0,
            requires_cross_adapter_ring: false,
        };
    }
    if cross_adapter_supported {
        return DuplicatorCapturePlan {
            mode: DuplicatorCaptureMode::CoLocatedCrossAdapterRing,
            owner_adapter_index: monitor_owner_index,
            owner_adapter_luid: monitor_owner_luid,
            ring_capacity: K_DUPLICATOR_OFFLOAD_RING_CAPACITY,
            requires_cross_adapter_ring: true,
        };
    }
    DuplicatorCapturePlan {
        mode: DuplicatorCaptureMode::Unavailable,
        owner_adapter_index: monitor_owner_index,
        owner_adapter_luid: monitor_owner_luid,
        ring_capacity: 0,
        requires_cross_adapter_ring: false,
    }
}

/// The rotation switch in `device_get_duplicator_monitor_info`
/// (`d3d11-duplicator.cpp.hpp:200-217`). C leaves `rotation_degrees`
/// uninitialized for an unknown rotation; Rust's safe default is 0.
pub fn rotation_degrees(rotation: i32) -> i32 {
    match rotation {
        DXGI_MODE_ROTATION_ROTATE90 => 90,
        DXGI_MODE_ROTATION_ROTATE180 => 180,
        DXGI_MODE_ROTATION_ROTATE270 => 270,
        _ => 0,
    }
}

/// Fills `struct gs_monitor_info` from `DXGI_OUTPUT_DESC`
/// (`d3d11-duplicator.cpp.hpp:219-222`): `x`/`y` are the RECT's top-left
/// corner and `cx`/`cy` are its extents. Wrapping subtraction matches the
/// C integer subtraction rather than panicking on extreme coordinates.
pub fn monitor_info_from_output_desc(desc: &DxgiOutputDesc) -> gs_monitor_info {
    let rect = desc.desktop_coordinates;
    gs_monitor_info {
        rotation_degrees: rotation_degrees(desc.rotation),
        x: rect.left,
        y: rect.top,
        cx: rect.right.wrapping_sub(rect.left),
        cy: rect.bottom.wrapping_sub(rect.top),
    }
}

/// Classifies `AcquireNextFrame`'s HRESULT (`d3d11-duplicator.cpp.hpp:
/// 349-362`): the two named DXGI errors are matched before the generic
/// `FAILED(hr)` branch, and any non-negative HRESULT is a frame.
pub fn classify_acquire_result(hr: i32) -> AcquireOutcome {
    if hr == DXGI_ERROR_ACCESS_LOST {
        AcquireOutcome::AccessLost
    } else if hr == DXGI_ERROR_WAIT_TIMEOUT {
        AcquireOutcome::WaitTimeout
    } else if hr < 0 {
        AcquireOutcome::Failed
    } else {
        AcquireOutcome::Frame
    }
}

/// The cursor-only frame gate (`d3d11-duplicator.cpp.hpp:364`): with a
/// texture already copied, a frame with no present time and no accumulated
/// frames only updates cursor metadata.
pub fn is_cursor_only_frame(info: &DxgiOutduplFrameInfo, has_texture: bool) -> bool {
    has_texture && info.last_present_time == 0 && info.accumulated_frames == 0
}

/// `copy_texture`'s color-space choice (`d3d11-duplicator.cpp.hpp:325-327`):
/// HDR overrides the source format; a 16-bit float source reports
/// high-precision SDR; everything else is SDR sRGB.
pub fn duplicator_color_space(hdr: bool, dxgi_format: i32) -> gs_color_space {
    if hdr {
        GS_CS_709_SCRGB
    } else if dxgi_format == DXGI_FORMAT_R16G16B16A16_FLOAT {
        GS_CS_SRGB_16F
    } else {
        GS_CS_SRGB
    }
}

/// `gs_generalize_format` (`libobs/graphics/graphics.h:981-993`): the
/// duplicator copies a generalized format into the texture it creates.
pub fn generalize_format(format: gs_color_format) -> gs_color_format {
    match format {
        GS_RGBA_UNORM => GS_RGBA,
        GS_BGRX_UNORM => GS_BGRX,
        GS_BGRA_UNORM => GS_BGRA,
        _ => format,
    }
}

/// `FastClearSupported` (`d3d11-subsystem.cpp.hpp:579-593`): non-NVIDIA
/// adapters always qualify; NVIDIA's `aa.bb.ccccc.ddddd` driver version is
/// packed as four 16-bit fields and must reach `31.0.15.2737`. C's
/// `bb >= 0` term is a no-op for an unsigned field; keeping it visible as
/// a signed comparison preserves the line-by-line parity.
pub fn fast_clear_supported(vendor_id: u32, version: u64) -> bool {
    if vendor_id != NVIDIA_VENDOR_ID {
        return true;
    }
    let aa = ((version >> 48) & 0xffff) as u16;
    let bb = ((version >> 32) & 0xffff) as u16;
    let ccccc = ((version >> 16) & 0xffff) as u16;
    let ddddd = (version & 0xffff) as u16;
    aa >= 31 && i32::from(bb) >= 0 && ccccc >= 15 && ddddd >= 2737
}

/// `CheckFormat` (`d3d11-subsystem.cpp.hpp:571-577`): the format-support
/// call must succeed and report every required bit.
pub fn check_format_supported(hr: i32, support: u32, required: u32) -> bool {
    hr >= 0 && (support & required) == required
}

/// `gs_device::InitDevice`'s NV12/P010 gate
/// (`d3d11-subsystem.cpp.hpp:658-679`): WARP is disabled outright, an
/// `ID3D11Device1` and extended resource sharing are required, NV12 then
/// needs format support and a negative bad-output probe, and P010 needs
/// NV12 plus its own format support. The probe itself is deliberately not
/// ported (see #7424), so `bad_nv12_output` is an input here.
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors the C InitDevice feature-gate inputs"
)]
pub fn nv12_feature_gate(
    vendor_id: u32,
    device_id: u32,
    has_device1: bool,
    check_feature_ok: bool,
    extended_sharing: bool,
    nv12_format_ok: bool,
    bad_nv12_output: bool,
    p010_format_ok: bool,
) -> (bool, bool) {
    if vendor_id == WARP_VENDOR_ID && device_id == WARP_DEVICE_ID {
        return (false, false);
    }
    if !has_device1 || !check_feature_ok || !extended_sharing {
        return (false, false);
    }
    let nv12 = nv12_format_ok && !bad_nv12_output;
    let p010 = nv12 && p010_format_ok;
    (nv12, p010)
}

/// The `InitTexture` descriptor shared by the planar Y and GDI branches
/// (`d3d11-texture2d.cpp.hpp:100-131`): SRV bind, one sample, and the
/// render-target / GDI / shared misc bits in the C precedence order.
fn texture2d_desc_from_parts(
    width: u32,
    height: u32,
    dxgi_format: i32,
    levels: u32,
    flags: u32,
    gdi_compatible: bool,
) -> D3d11Texture2DDesc {
    let is_dynamic = flags & GS_DYNAMIC != 0;
    let gen_mipmaps = flags & GS_BUILD_MIPMAPS != 0;
    let mut bind_flags = D3D11_BIND_SHADER_RESOURCE;
    if flags & GS_RENDER_TARGET != 0 || gdi_compatible {
        bind_flags |= D3D11_BIND_RENDER_TARGET;
    }
    let mut misc_flags = 0;
    if flags & GS_SHARED_KM_TEX != 0 {
        misc_flags |= D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX;
    } else if flags & GS_SHARED_TEX != 0 {
        misc_flags |= D3D11_RESOURCE_MISC_SHARED;
    }
    if gdi_compatible {
        misc_flags |= D3D11_RESOURCE_MISC_GDI_COMPATIBLE;
    }
    D3d11Texture2DDesc {
        width,
        height,
        mip_levels: if gen_mipmaps { 0 } else { levels },
        array_size: 1,
        format: dxgi_format,
        sample_desc: DxgiSampleDesc {
            count: 1,
            quality: 0,
        },
        usage: if is_dynamic {
            D3D11_USAGE_DYNAMIC
        } else {
            D3D11_USAGE_DEFAULT
        },
        bind_flags,
        cpu_access_flags: if is_dynamic {
            D3D11_CPU_ACCESS_WRITE
        } else {
            0
        },
        misc_flags,
    }
}

/// The Y-plane descriptor of `device_texture_create_nv12` / `_p010`
/// (`d3d11-subsystem.cpp.hpp:3495,3530`): `twoPlane` makes `InitTexture`
/// format the single allocation `DXGI_FORMAT_NV12` for `GS_R8` and
/// `DXGI_FORMAT_P010` for `GS_R16`, with no initial data and no GDI bit.
pub fn planar_texture2d_desc(
    width: u32,
    height: u32,
    color_format: gs_color_format,
    levels: u32,
    flags: u32,
) -> D3d11Texture2DDesc {
    let dxgi_format = if color_format == GS_R16 {
        DXGI_FORMAT_P010
    } else {
        DXGI_FORMAT_NV12
    };
    texture2d_desc_from_parts(width, height, dxgi_format, levels, flags, false)
}

/// The descriptor of `device_texture_create_gdi`
/// (`d3d11-subsystem.cpp.hpp:3310-3311`): `GS_BGRA_UNORM`, one level,
/// `GS_RENDER_TARGET` and `gdiCompatible=true` add both the render-target
/// bind and the GDI-compatible misc bit.
pub fn gdi_texture2d_desc(width: u32, height: u32) -> D3d11Texture2DDesc {
    texture2d_desc_from_parts(
        width,
        height,
        DXGI_FORMAT_B8G8R8A8_UNORM,
        1,
        GS_RENDER_TARGET,
        true,
    )
}

/// The UV-plane fields of the `gs_texture_2d(device, ID3D11Texture2D *,
/// flags_)` constructor (`d3d11-texture2d.cpp.hpp:291-321`): the format
/// and views follow the Y descriptor's DXGI format; dimensions are half
/// the Y dimensions; `chroma` is always true. `flags` is kept for
/// signature parity with the C constructor (it drives that object's
/// render-target/dynamic/shared flags but not these five fields).
pub fn uv_texture_fields(
    y_desc: &D3d11Texture2DDesc,
    _flags: u32,
) -> (gs_color_format, i32, u32, u32, bool) {
    let p010 = y_desc.format == DXGI_FORMAT_P010;
    let format = if p010 { GS_RG16 } else { GS_R8G8 };
    let dxgi_format = if p010 {
        DXGI_FORMAT_R16G16_UNORM
    } else {
        DXGI_FORMAT_R8G8_UNORM
    };
    (
        format,
        dxgi_format,
        y_desc.width / 2,
        y_desc.height / 2,
        true,
    )
}

/// `IDXGIKeyedMutex::AcquireSync`'s result in `device_texture_acquire_sync`
/// (`d3d11-subsystem.cpp.hpp:3438-3446`): `S_OK` is an acquired texture,
/// the Win32 `WAIT_TIMEOUT` (258) maps to `ETIMEDOUT` (138), and every
/// other HRESULT is -1.
pub fn sync_result(hr: i32) -> i32 {
    if hr == S_OK {
        0
    } else if hr == WAIT_TIMEOUT {
        ETIMEDOUT
    } else {
        -1
    }
}

/// `IDXGIKeyedMutex::ReleaseSync`'s result in
/// `device_texture_release_sync` (`d3d11-subsystem.cpp.hpp:3472-3478`):
/// only `S_OK` clears `acquired`; every other HRESULT is -1.
pub fn release_result(hr: i32) -> i32 {
    if hr == S_OK { 0 } else { -1 }
}

/// C's ordered `gs_device::loss_callbacks` vector
/// (`d3d11-subsystem.hpp:1022`): `device_register_loss_callbacks` appends
/// a copy and `device_unregister_loss_callbacks` erases the first entry
/// with the same `data` pointer (`d3d11-subsystem.cpp.hpp:3583-3596`).
/// NULL callbacks and a NULL `data` key are representable, and repeated
/// `data` pointers remain distinct entries.
#[derive(Debug, Default)]
pub struct LossCallbackRegistry {
    entries: Vec<gs_device_loss>,
}

impl LossCallbackRegistry {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Appends the struct by value, as C's `emplace_back(*callbacks)`.
    pub fn register(&mut self, callback: gs_device_loss) {
        self.entries.push(callback);
    }

    /// Erases the first entry whose `data` matches; `false` when there is
    /// no match. A NULL `data` is a valid key in C.
    pub fn unregister(&mut self, data: *mut c_void) -> bool {
        if let Some(index) = self
            .entries
            .iter()
            .position(|entry| std::ptr::eq(entry.data, data))
        {
            self.entries.remove(index);
            true
        } else {
            false
        }
    }

    /// The registered callbacks in registration order.
    pub fn entries(&self) -> &[gs_device_loss] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// A snapshot for `RebuildDevice` to iterate: a release callback may
    /// unregister itself, which would invalidate a live C++ vector
    /// iterator.
    pub fn snapshot(&self) -> Vec<gs_device_loss> {
        self.entries.clone()
    }
}

/// One cached duplicator: C's file-static `instances` map entry
/// (`d3d11-duplicator.cpp.hpp:269`) plus the `idx`, `refs` and `updated`
/// fields of `gs_duplicator` (`:158-166`). The handle is generic so the
/// Tier 1 model can use plain integers where the Windows module uses a
/// `*mut gs_duplicator_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuplicatorEntry<T> {
    pub monitor_idx: i32,
    pub duplicator: T,
    pub refs: i32,
    pub updated: bool,
}

/// The per-device duplicator registry, flattened from C's global
/// `std::unordered_map<int, gs_duplicator *>`. `acquire` is
/// `device_duplicator_create`'s cache-hit path, `insert` registers a
/// freshly created object, `release` is `gs_duplicator_destroy`'s
/// decrement/erase, and `reset_updated` is `reset_duplicators`
/// (`d3d11-duplicator.cpp.hpp:271-276`).
#[derive(Debug)]
pub struct DuplicatorRegistry<T> {
    entries: Vec<DuplicatorEntry<T>>,
}

impl<T> Default for DuplicatorRegistry<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> DuplicatorRegistry<T> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<T: Copy> DuplicatorRegistry<T> {
    /// The cached entries in creation order.
    pub fn entries(&self) -> &[DuplicatorEntry<T>] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// A cache hit: increments `refs` and returns the existing handle,
    /// even if the caller passed a different device (C has no device
    /// check on this path).
    pub fn acquire(&mut self, monitor_idx: i32) -> Option<T> {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.monitor_idx == monitor_idx)?;
        entry.refs += 1;
        Some(entry.duplicator)
    }

    /// Registers a freshly constructed duplicator with `refs = 1` and
    /// `updated = false`. C's `instances[monitor_idx] = duplicator`
    /// overwrites an existing slot; in the normal export flow `acquire`
    /// has already found any such slot.
    pub fn insert(&mut self, monitor_idx: i32, duplicator: T) {
        let entry = DuplicatorEntry {
            monitor_idx,
            duplicator,
            refs: 1,
            updated: false,
        };
        if let Some(existing) = self.entry_mut(monitor_idx) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }

    /// Mutable access to one entry, for the `updated = true` stores in
    /// `gs_duplicator_update_frame` and for the Tier 1 assertions.
    pub fn entry_mut(&mut self, monitor_idx: i32) -> Option<&mut DuplicatorEntry<T>> {
        self.entries
            .iter_mut()
            .find(|entry| entry.monitor_idx == monitor_idx)
    }

    /// `gs_duplicator_destroy`: decrements `refs`, erasing the entry and
    /// returning its handle only at zero. `None` means a reference still
    /// exists (or the index was never registered).
    pub fn release(&mut self, monitor_idx: i32) -> Option<T> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.monitor_idx == monitor_idx)?;
        let entry = &mut self.entries[index];
        entry.refs -= 1;
        if entry.refs == 0 {
            Some(self.entries.remove(index).duplicator)
        } else {
            None
        }
    }

    /// `reset_duplicators` from `device_begin_frame`: clears `updated` on
    /// every registered duplicator so the next frame is acquired anew.
    pub fn reset_updated(&mut self) {
        for entry in &mut self.entries {
            entry.updated = false;
        }
    }
}

// Duplicator log formats and thrown strings, verbatim from
// `d3d11-duplicator.cpp.hpp`.
pub const LOG_GET_DUPLICATOR_MONITOR_INFO: &CStr =
    c"device_get_duplicator_monitor_info: %s (%08lX)";
pub const ERR_GET_DESC: &CStr = c"GetDesc failed";
pub const ERR_FAILED_GET_OUTPUT: &CStr = c"Failed to get output";
pub const LOG_DUPLICATOR_GET_MONITOR_INDEX_DESC: &CStr =
    c"device_duplicator_get_monitor_index: Failed to get desc (%08lX)";
pub const LOG_DUPLICATOR_CREATE: &CStr = c"device_duplicator_create: %s";
pub const LOG_DUPLICATOR_CREATE_HR: &CStr = c"device_duplicator_create: %s (%08lX)";
pub const LOG_DUPLICATOR_UPDATE_FRAME: &CStr =
    c"gs_duplicator_update_frame: Failed to update frame (%08lX)";
pub const LOG_DUPLICATOR_UPDATE_FRAME_QI: &CStr =
    c"gs_duplicator_update_frame: Failed to query ID3D11Texture2D (%08lX)";
pub const ERR_INVALID_MONITOR_INDEX: &CStr = c"Invalid monitor index";
pub const ERR_FAILED_DUPLICATE_OUTPUT1: &CStr = c"Failed to DuplicateOutput1";
pub const ERR_FAILED_DUPLICATE_OUTPUT: &CStr = c"Failed to DuplicateOutput";
pub const ERR_QUERY_OUTPUT1: &CStr = c"Failed to query IDXGIOutput1";
pub const LOG_DUPLICATOR_INFO: &CStr = c"d3d11-duplicator: monitor %d owned by adapter %u (LUID 0x%llx != OBS LUID 0x%llx); starting co-located cross-adapter capture helper (ring=%u)";

// Texture, GDI and shared-texture log formats and thrown strings, verbatim
// from `d3d11-subsystem.cpp.hpp`. The staging-surface, GDI-surface and
// shared-handle strings already live in `textures_pure.rs`.
pub const LOG_NV12_CREATE_HR: &CStr = c"gs_texture_create_nv12 (D3D11): %s (%08lX)";
pub const LOG_NV12_CREATE_STR: &CStr = c"gs_texture_create_nv12 (D3D11): %s";
pub const LOG_P010_CREATE_HR: &CStr = c"gs_texture_create_p010 (D3D11): %s (%08lX)";
pub const LOG_P010_CREATE_STR: &CStr = c"gs_texture_create_p010 (D3D11): %s";
pub const LOG_GDI_CREATE_HR: &CStr = c"device_texture_create_gdi (D3D11): %s (%08lX)";
pub const LOG_GDI_CREATE_STR: &CStr = c"device_texture_create_gdi (D3D11): %s";
pub const LOG_TEXTURE_NOT_GDI_COMPATIBLE: &CStr = c"%s (D3D11): Texture is not GDI compatible";
pub const FUNC_GET_DC: &CStr = c"gs_texture_get_dc";
pub const FUNC_RELEASE_DC: &CStr = c"gs_texture_release_dc";
pub const LOG_OPEN_SHARED_HR: &CStr = c"gs_texture_open_shared (D3D11): %s (%08lX)";
pub const LOG_OPEN_SHARED_STR: &CStr = c"gs_texture_open_shared (D3D11): %s";
pub const LOG_OPEN_NT_SHARED_HR: &CStr = c"gs_texture_open_nt_shared (D3D11): %s (%08lX)";
pub const LOG_OPEN_NT_SHARED_STR: &CStr = c"gs_texture_open_nt_shared (D3D11): %s";
pub const LOG_WRAP_OBJ_HR: &CStr = c"gs_texture_wrap_obj (D3D11): %s (%08lX)";
pub const LOG_WRAP_OBJ_STR: &CStr = c"gs_texture_wrap_obj (D3D11): %s";
pub const ERR_OPEN_SHARED_2D: &CStr = c"Failed to open shared 2D texture";
pub const LOG_BAD_NV12: &CStr =
    c"Bad NV12 texture handling detected!  Disabling NV12 texture support.";
