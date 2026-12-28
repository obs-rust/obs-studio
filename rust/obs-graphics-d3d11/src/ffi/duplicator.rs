//! The Windows desktop-duplication exports of the D3D11 backend: the C
//! backend's `gs_duplicator` (`libobs-d3d11/d3d11-duplicator.cpp.hpp:20-402`),
//! its `gs_obj` registration and the per-device monitor registry.
//!
//! The oracle keeps one file-static `unordered_map<int, gs_duplicator *>`;
//! this port keeps a per-`DeviceState` `DuplicatorRegistry` instead, so two
//! devices with the same monitor index cannot share a duplicator with the
//! wrong device back-pointer (brief section 7.3). `device_begin_frame(NULL)`
//! is therefore a no-op rather than a global reset.
//!
//! The vtable slots and IIDs are verified against dxgi.h, dxgi1_2.h,
//! dxgi1_5.h and d3d11.h 10.0.26100.0 (brief section 3).

#![allow(
    unsafe_code,
    reason = "the D3D11/DXGI COM vtables and the gs_exports C ABI surface \
              are all unsafe"
)]

use std::ffi::{CStr, c_int, c_void};

use super::d3d11::{
    self, D3D_DRIVER_TYPE_UNKNOWN, D3D11_SDK_VERSION, D3D11CreateDevice, FEATURE_LEVEL_11_0,
};
use super::dxgi;
use super::exports::{GS_CS_SRGB, gs_color_space, gs_device_t, gs_duplicator_t, gs_texture_t};
use super::extras_pure as extras;
use super::rebuild_pure::ObjKind;
use super::swapchain::{self, IID_ID3D11_TEXTURE2D};
use super::swapchain_pure::HRError;
use super::textures as tp;
use super::textures_pure as pure;

/// `LOG_ERROR` / `LOG_DEBUG` / `LOG_INFO` (`libobs/util/base.h:48-67`).
const LOG_ERROR: c_int = 100;
const LOG_DEBUG: c_int = 400;
const LOG_INFO: c_int = 300;

/// `IDXGIOutput5`: 80a07424-ab52-42eb-833c-0c42fd282d98 (`dxgi1_5.h:1651`).
const IID_IDXGI_OUTPUT5: dxgi::Guid = dxgi::Guid {
    data1: 0x80a0_7424,
    data2: 0xab52,
    data3: 0x42eb,
    data4: [0x83, 0x3c, 0x0c, 0x42, 0xfd, 0x28, 0x2d, 0x98],
};

/// `IDXGIOutput1`: 00cddea8-939b-4b83-a340-a685226666cc (`dxgi1_2.h:2621`).
const IID_IDXGI_OUTPUT1: dxgi::Guid = dxgi::Guid {
    data1: 0x00cd_dea8,
    data2: 0x939b,
    data3: 0x4b83,
    data4: [0xa3, 0x40, 0xa6, 0x85, 0x22, 0x66, 0x66, 0xcc],
};

// Vtable slots verified against the SDK: IDXGIAdapter::EnumOutputs 7,
// IDXGIAdapter1::GetDesc1 10, IDXGIFactory1::EnumAdapters1 12,
// IDXGIOutput::GetDesc 7, IDXGIOutput1::DuplicateOutput 22,
// IDXGIOutput5::DuplicateOutput1 26, IDXGIOutputDuplication::
// AcquireNextFrame 8 and ReleaseFrame 14, ID3D11Texture2D::GetDesc 10.
const SLOT_ENUM_OUTPUTS: usize = 7;
const SLOT_GET_DESC1: usize = 10;
const SLOT_ENUM_ADAPTERS1: usize = 12;
const SLOT_GET_DESC: usize = 7;
const SLOT_DUPLICATE_OUTPUT: usize = 22;
const SLOT_DUPLICATE_OUTPUT1: usize = 26;
const SLOT_ACQUIRE_NEXT_FRAME: usize = 8;
const SLOT_RELEASE_FRAME: usize = 14;
const SLOT_TEXTURE_GET_DESC: usize = 10;

/// An exception from `Start()`/`get_monitor()` in C: either a `const char *`
/// throw or an `HRError`. The catch sites log the two different formats.
#[derive(Clone, Copy, Debug)]
pub(crate) enum DuplicatorError {
    Message(&'static CStr),
    Hr(HRError),
}

/// The heap object behind a `gs_duplicator_t` handle: C's `gs_duplicator`
/// (`d3d11-subsystem.hpp:771-788`). The co-located cross-adapter capture
/// device is a local `ComPtr` in `Start()` (as in C), released before it
/// returns.
pub(crate) struct GsDuplicator {
    device: *mut gs_device_t,
    duplicator: *mut c_void,
    texture: *mut gs_texture_t,
    hdr: bool,
    color_space: gs_color_space,
    sdr_white_nits: f32,
    idx: i32,
    updated: bool,
}

impl Drop for GsDuplicator {
    fn drop(&mut self) {
        self.release();
    }
}

/// Logs a C catch site: the message-only and message+HRESULT formats are
/// both verbatim (`d3d11-duplicator.cpp.hpp:294,298`).
fn log_error(level: c_int, format: &'static CStr, error: DuplicatorError) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: `format` is a static log format and the arguments match
        // its conversions; the message pointers are NUL-terminated C strings.
        unsafe {
            match error {
                DuplicatorError::Message(message) => {
                    blog(level, format.as_ptr(), message.as_ptr());
                }
                DuplicatorError::Hr(error) => {
                    blog(
                        level,
                        format.as_ptr(),
                        error.message.as_ptr(),
                        error.hr as u32,
                    );
                }
            }
        }
    }
}

/// `IDXGIOutputDuplication::GetDesc`-free output description read.
///
/// # Safety
/// `output` is a live `IDXGIOutput` and `desc` a writable out pointer.
unsafe fn output_desc(output: *mut c_void, desc: &mut extras::DxgiOutputDesc) -> i32 {
    type GetDesc = unsafe extern "system" fn(*mut c_void, *mut extras::DxgiOutputDesc) -> i32;
    // SAFETY: `output` is a live IDXGIOutput with slot 7.
    let get_desc: GetDesc = unsafe { swapchain::com_method(output, SLOT_GET_DESC) };
    // SAFETY: the caller's guarantees.
    unsafe { get_desc(output, desc) }
}

/// `IDXGIAdapter::EnumOutputs` (slot 7).
///
/// # Safety
/// `adapter` is a live `IDXGIAdapter` and `out` a writable out pointer.
unsafe fn enum_outputs(adapter: *mut c_void, index: u32, out: *mut *mut c_void) -> i32 {
    type EnumOutputs = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    // SAFETY: `adapter` is a live IDXGIAdapter with slot 7.
    let enumerate: EnumOutputs = unsafe { swapchain::com_method(adapter, SLOT_ENUM_OUTPUTS) };
    // SAFETY: the caller's guarantees.
    unsafe { enumerate(adapter, index, out) }
}

/// `IDXGIAdapter1::GetDesc1` (slot 10).
///
/// # Safety
/// `adapter` is a live `IDXGIAdapter1` and `desc` a writable out pointer.
unsafe fn adapter_desc1(adapter: *mut c_void, desc: &mut extras::DxgiAdapterDesc1) -> i32 {
    type GetDesc1 = unsafe extern "system" fn(*mut c_void, *mut extras::DxgiAdapterDesc1) -> i32;
    // SAFETY: an adapter returned by `EnumAdapters1` is an IDXGIAdapter1.
    let get_desc: GetDesc1 = unsafe { swapchain::com_method(adapter, SLOT_GET_DESC1) };
    // SAFETY: the caller's guarantees.
    unsafe { get_desc(adapter, desc) }
}

/// `IDXGIOutput1::DuplicateOutput` (slot 22).
///
/// # Safety
/// `output` is a live `IDXGIOutput1`, `device` a live `ID3D11Device` and
/// `out` a writable out pointer.
unsafe fn duplicate_output(output: *mut c_void, device: *mut c_void, out: *mut *mut c_void) -> i32 {
    type DuplicateOutput =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32;
    // SAFETY: `output` is a live IDXGIOutput1 with slot 22.
    let duplicate: DuplicateOutput =
        unsafe { swapchain::com_method(output, SLOT_DUPLICATE_OUTPUT) };
    // SAFETY: the caller's guarantees.
    unsafe { duplicate(output, device, out) }
}

/// `IDXGIOutput5::DuplicateOutput1` (slot 26).
///
/// # Safety
/// `output` is a live `IDXGIOutput5`, `device` a live `ID3D11Device`,
/// `formats` valid for `count` entries and `out` a writable out pointer.
unsafe fn duplicate_output1(
    output: *mut c_void,
    device: *mut c_void,
    formats: *const i32,
    count: u32,
    out: *mut *mut c_void,
) -> i32 {
    type DuplicateOutput1 = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        u32,
        u32,
        *const i32,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `output` is a live IDXGIOutput5 with slot 26.
    let duplicate: DuplicateOutput1 =
        unsafe { swapchain::com_method(output, SLOT_DUPLICATE_OUTPUT1) };
    // SAFETY: the caller's guarantees.
    unsafe { duplicate(output, device, 0, count, formats, out) }
}

/// `IDXGIOutputDuplication::AcquireNextFrame` and `ReleaseFrame` (slots 8/14).
///
/// # Safety
/// `duplication` is a live `IDXGIOutputDuplication`, `info` and `resource`
/// writable out pointers.
unsafe fn acquire_next_frame(
    duplication: *mut c_void,
    info: &mut extras::DxgiOutduplFrameInfo,
    resource: *mut *mut c_void,
) -> i32 {
    type AcquireNextFrame = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *mut extras::DxgiOutduplFrameInfo,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `duplication` is a live IDXGIOutputDuplication with slot 8.
    let acquire: AcquireNextFrame =
        unsafe { swapchain::com_method(duplication, SLOT_ACQUIRE_NEXT_FRAME) };
    // SAFETY: the caller's guarantees; a zero timeout never blocks.
    unsafe { acquire(duplication, 0, info, resource) }
}

/// # Safety
/// `duplication` is a live `IDXGIOutputDuplication` with an acquired frame.
unsafe fn release_frame(duplication: *mut c_void) {
    type ReleaseFrame = unsafe extern "system" fn(*mut c_void) -> i32;
    // SAFETY: slot 14 of IDXGIOutputDuplication is ReleaseFrame.
    let release: ReleaseFrame = unsafe { swapchain::com_method(duplication, SLOT_RELEASE_FRAME) };
    // SAFETY: as above; C ignores the return value.
    let _ = unsafe { release(duplication) };
}

/// `ID3D11Texture2D::GetDesc` (slot 10).
///
/// # Safety
/// `texture` is a live `ID3D11Texture2D` and `desc` a writable out pointer.
unsafe fn texture2d_desc(texture: *mut c_void, desc: &mut pure::D3d11Texture2DDesc) -> i32 {
    type GetDesc = unsafe extern "system" fn(*mut c_void, *mut pure::D3d11Texture2DDesc) -> i32;
    // SAFETY: `texture` is a live ID3D11Texture2D with slot 10.
    let get_desc: GetDesc = unsafe { swapchain::com_method(texture, SLOT_TEXTURE_GET_DESC) };
    // SAFETY: the caller's guarantees.
    unsafe { get_desc(texture, desc) }
}

/// `ID3D11DeviceContext::CopyResource` (slot 47).
///
/// # Safety
/// `context` is a live immediate context and both resources are live and
/// compatible.
unsafe fn copy_resource(context: *mut c_void, dst: *mut c_void, src: *mut c_void) {
    type CopyResource = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void);
    // SAFETY: `context` is a live ID3D11DeviceContext with slot 47.
    let copy: CopyResource = unsafe { swapchain::com_method(context, 47) };
    // SAFETY: the caller's guarantees.
    unsafe { copy(context, dst, src) };
}

/// `get_monitor` (`d3d11-duplicator.cpp.hpp:93-107`): a negative index and
/// a NULL device/adapter are rejected before the COM call (the oracle casts
/// the index to `UINT` and dereferences both).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle and `out` writable.
unsafe fn get_monitor(
    device: *mut gs_device_t,
    monitor_idx: i32,
    out: *mut *mut c_void,
) -> Result<bool, DuplicatorError> {
    if device.is_null() || monitor_idx < 0 {
        return Ok(false);
    }
    // SAFETY: `device` is live; scope the adapter read.
    let adapter = unsafe { d3d11::state(device) }.adapter;
    if adapter.is_null() {
        return Ok(false);
    }
    let mut output = std::ptr::null_mut();
    // SAFETY: `adapter` is live and `output` is a valid out pointer.
    let hr = unsafe { enum_outputs(adapter, monitor_idx as u32, &mut output) };
    if hr < 0 {
        if hr == extras::DXGI_ERROR_NOT_FOUND {
            return Ok(false);
        }
        return Err(DuplicatorError::Hr(HRError::new(
            extras::ERR_FAILED_GET_OUTPUT,
            hr,
        )));
    }
    if output.is_null() {
        return Ok(false);
    }
    // SAFETY: `out` is a valid out pointer and the new reference is moved
    // to the caller.
    unsafe { *out = output };
    Ok(true)
}

/// `find_monitor_on_adapter` (`:26-38`) with the safe divergence that a
/// failing `EnumOutputs` ends the walk instead of dereferencing a NULL
/// output. `seen` counts the outputs walked so far across all adapters.
///
/// # Safety
/// `adapter` is a live `IDXGIAdapter1`; `seen` and `out` are writable.
unsafe fn find_monitor_on_adapter(
    adapter: *mut c_void,
    target_idx: i32,
    seen: &mut i32,
    out: &mut *mut c_void,
) -> bool {
    for output_idx in 0u32.. {
        let mut candidate = std::ptr::null_mut();
        // SAFETY: `adapter` is live and `candidate` is a valid out pointer.
        let hr = unsafe { enum_outputs(adapter, output_idx, &mut candidate) };
        if hr < 0 || candidate.is_null() {
            return false;
        }
        if *seen == target_idx {
            *out = candidate;
            return true;
        }
        *seen += 1;
        // SAFETY: we own the reference returned by EnumOutputs.
        unsafe { dxgi::release(candidate) };
    }
    false
}

/// `get_monitor_on_any_adapter` (`:40-91`): the co-located cross-adapter
/// helper path. The returned references are the output and the helper
/// device/context the caller releases after creating the duplication.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle and `out` writable.
unsafe fn get_monitor_on_any_adapter(
    device: *mut gs_device_t,
    monitor_idx: i32,
    out: &mut *mut c_void,
) -> Result<Option<(*mut c_void, *mut c_void)>, DuplicatorError> {
    if device.is_null() || monitor_idx < 0 {
        return Ok(None);
    }
    // SAFETY: `device` is live; scope the factory/adapter reads.
    let (factory, adapter) = unsafe {
        let state = d3d11::state(device);
        (state.factory, state.adapter)
    };
    if factory.is_null() || adapter.is_null() {
        return Ok(None);
    }
    let mut obs_desc: dxgi::AdapterDesc = unsafe { std::mem::zeroed() };
    // SAFETY: `adapter` is a live IDXGIAdapter and `obs_desc` is writable.
    let hr = unsafe {
        let get_desc: unsafe extern "system" fn(*mut c_void, *mut dxgi::AdapterDesc) -> i32 =
            swapchain::com_method(adapter, dxgi::SLOT_GET_DESC);
        get_desc(adapter, &mut obs_desc)
    };
    let obs_luid = if hr >= 0 {
        extras::pack_dxgi_luid(obs_desc.adapter_luid_low, obs_desc.adapter_luid_high)
    } else {
        0
    };

    let mut seen = 0i32;
    for adapter_idx in 0u32.. {
        let mut candidate_adapter = std::ptr::null_mut();
        // SAFETY: `factory` is a live IDXGIFactory1 and the out pointer is
        // valid.
        let hr = unsafe {
            let enumerate: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
                swapchain::com_method(factory, SLOT_ENUM_ADAPTERS1);
            enumerate(factory, adapter_idx, &mut candidate_adapter)
        };
        if hr == extras::DXGI_ERROR_NOT_FOUND {
            break;
        }
        if hr < 0 || candidate_adapter.is_null() {
            break;
        }
        let mut candidate_output = std::ptr::null_mut();
        // SAFETY: `candidate_adapter` came from EnumAdapters1.
        if unsafe {
            find_monitor_on_adapter(
                candidate_adapter,
                monitor_idx,
                &mut seen,
                &mut candidate_output,
            )
        } {
            let mut candidate_desc: extras::DxgiAdapterDesc1 = unsafe { std::mem::zeroed() };
            // SAFETY: `candidate_adapter` is live and the descriptor is
            // writable.
            let hr = unsafe { adapter_desc1(candidate_adapter, &mut candidate_desc) };
            if hr < 0 {
                // SAFETY: both references came from this iteration.
                unsafe {
                    dxgi::release(candidate_output);
                    dxgi::release(candidate_adapter);
                }
                return Ok(None);
            }
            let plan = extras::select_duplicator_capture_plan(
                obs_luid,
                adapter_idx,
                extras::pack_dxgi_luid(
                    candidate_desc.adapter_luid.low_part,
                    candidate_desc.adapter_luid.high_part,
                ),
                true,
            );
            if plan.mode != extras::DuplicatorCaptureMode::CoLocatedCrossAdapterRing {
                // SAFETY: both references came from this iteration.
                unsafe {
                    dxgi::release(candidate_output);
                    dxgi::release(candidate_adapter);
                }
                return Ok(None);
            }
            let (helper_device, helper_context) = match unsafe {
                create_helper_device(
                    candidate_adapter,
                    candidate_output,
                    monitor_idx,
                    &plan,
                    obs_luid,
                )
            } {
                Some(pair) => pair,
                None => return Ok(None),
            };
            *out = candidate_output;
            return Ok(Some((helper_device, helper_context)));
        }
        // SAFETY: we own the adapter reference from this iteration.
        unsafe { dxgi::release(candidate_adapter) };
    }
    Ok(None)
}

/// The helper-device tail of `get_monitor_on_any_adapter`
/// (`d3d11-duplicator.cpp.hpp:68-88`): create the single-feature-level
/// D3D11 device on the capture adapter, log the capture plan and hand the
/// owned references back to the caller.
///
/// # Safety
/// `candidate_adapter` is a live `IDXGIAdapter`; `candidate_output` is the
/// live output of this iteration, owned by the caller.
unsafe fn create_helper_device(
    candidate_adapter: *mut c_void,
    candidate_output: *mut c_void,
    monitor_idx: i32,
    plan: &extras::DuplicatorCapturePlan,
    obs_luid: u64,
) -> Option<(*mut c_void, *mut c_void)> {
    let levels = [FEATURE_LEVEL_11_0];
    let mut helper_device = std::ptr::null_mut();
    let mut helper_context = std::ptr::null_mut();
    // SAFETY: a live candidate adapter, a static feature-level array and
    // valid out pointers; on success we own both COM references.
    let hr = unsafe {
        D3D11CreateDevice(
            candidate_adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            std::ptr::null_mut(),
            0,
            levels.as_ptr(),
            1,
            D3D11_SDK_VERSION,
            &mut helper_device,
            std::ptr::null_mut(),
            &mut helper_context,
        )
    };
    // SAFETY: we own the output/adapter references from this iteration; the
    // helper references are released here or moved to the caller.
    unsafe {
        dxgi::release(candidate_adapter);
        if hr < 0 || helper_device.is_null() || helper_context.is_null() {
            if !helper_device.is_null() {
                dxgi::release(helper_device);
            }
            if !helper_context.is_null() {
                dxgi::release(helper_context);
            }
            dxgi::release(candidate_output);
            return None;
        }
    }
    if let Some(blog) = dxgi::blog() {
        // SAFETY: the format's four conversions match the arguments; the
        // LUIDs and ring capacity are plain integers.
        unsafe {
            blog(
                LOG_INFO,
                extras::LOG_DUPLICATOR_INFO.as_ptr(),
                monitor_idx,
                plan.owner_adapter_index,
                plan.owner_adapter_luid,
                obs_luid,
                plan.ring_capacity,
            );
        }
    }
    Some((helper_device, helper_context))
}

impl GsDuplicator {
    fn new(device: *mut gs_device_t, monitor_idx: i32) -> Self {
        Self {
            device,
            duplicator: std::ptr::null_mut(),
            texture: std::ptr::null_mut(),
            hdr: false,
            color_space: GS_CS_SRGB,
            sdr_white_nits: 80.0,
            idx: monitor_idx,
            updated: false,
        }
    }

    /// Releases only the COM references the duplicate owns; the texture is
    /// a separate registered `gs_texture_t` whose own rebuild entry handles
    /// it until [`Self::rebuild`] replaces it.
    fn release_com(&mut self) {
        if !self.duplicator.is_null() {
            // SAFETY: the field owns one IDXGIOutputDuplication reference.
            unsafe { dxgi::release(self.duplicator) };
            self.duplicator = std::ptr::null_mut();
        }
    }

    /// The object destructor and `gs_duplicator_destroy`: release the COM
    /// duplication and destroy the owned texture while the device is live.
    fn release(&mut self) {
        self.release_com();
        if !self.texture.is_null() {
            // SAFETY: `texture` is a live handle this object created via
            // `textures::device_texture_create` and has not destroyed.
            unsafe { tp::gs_texture_destroy(self.texture) };
            self.texture = std::ptr::null_mut();
        }
    }

    /// C's `gs_duplicator::Start()` (`:109-156`), including the co-located
    /// cross-adapter helper path and the `IDXGIOutput5`/`IDXGIOutput1`
    /// branches.
    ///
    /// # Safety
    /// `self.device` is a live `device_create` handle.
    unsafe fn start(&mut self) -> Result<(), DuplicatorError> {
        let mut output = std::ptr::null_mut();
        let found = unsafe { get_monitor(self.device, self.idx, &mut output) }?;
        let helper = if found {
            None
        } else {
            // SAFETY: `self.device` is live and `output` is writable.
            match unsafe { get_monitor_on_any_adapter(self.device, self.idx, &mut output) }? {
                Some(helper) => Some(helper),
                None => return Err(DuplicatorError::Message(extras::ERR_INVALID_MONITOR_INDEX)),
            }
        };
        self.hdr = false;
        self.sdr_white_nits = 80.0;

        // SAFETY: `self.device` is live; scope the device read.
        let obs_device = unsafe { d3d11::state(self.device) }.device;
        let dup_device = helper.map_or(obs_device, |(device, _)| device);
        let result = unsafe { self.duplicate(output, dup_device) };

        // SAFETY: `output` is the reference returned by the monitor walk and
        // the helper references are owned by this call; DXGI keeps its own
        // reference to `dup_device` inside the duplication.
        unsafe {
            dxgi::release(output);
            if let Some((device, context)) = helper {
                dxgi::release(context);
                dxgi::release(device);
            }
        }
        result
    }

    /// Creates the duplication from `output`, keeping the created COM
    /// reference in `self.duplicator`.
    ///
    /// # Safety
    /// `output` is a live `IDXGIOutput` and `dup_device` a live
    /// `ID3D11Device`.
    unsafe fn duplicate(
        &mut self,
        output: *mut c_void,
        dup_device: *mut c_void,
    ) -> Result<(), DuplicatorError> {
        // SAFETY: `output` is a live COM object and the IID is static.
        if let Ok(output5) = unsafe { tp::query_interface_hr(output, &IID_IDXGI_OUTPUT5) } {
            let formats = [
                extras::DXGI_FORMAT_R16G16B16A16_FLOAT,
                extras::DXGI_FORMAT_B8G8R8A8_UNORM,
            ];
            // SAFETY: `output5` is a live IDXGIOutput5, `dup_device` is
            // live, `formats` has two entries and the out pointer is a
            // field of this live object.
            let hr = unsafe {
                duplicate_output1(
                    output5,
                    dup_device,
                    formats.as_ptr(),
                    2,
                    &mut self.duplicator,
                )
            };
            if hr < 0 {
                // SAFETY: the QueryInterface reference is released.
                unsafe { dxgi::release(output5) };
                return Err(DuplicatorError::Hr(HRError::new(
                    extras::ERR_FAILED_DUPLICATE_OUTPUT1,
                    hr,
                )));
            }
            let mut desc: extras::DxgiOutputDesc = unsafe { std::mem::zeroed() };
            // SAFETY: `output` is live and `desc` is writable.
            if unsafe { output_desc(output, &mut desc) } >= 0 {
                // SAFETY: `self.device` is the live device that owns the
                // monitor cache and `desc.monitor` is the output's monitor.
                let info = match unsafe { swapchain::monitor_color_info(self.device, desc.monitor) }
                {
                    Ok(info) => info,
                    Err(error) => {
                        // SAFETY: the QueryInterface reference is released.
                        unsafe { dxgi::release(output5) };
                        return Err(DuplicatorError::Hr(error));
                    }
                };
                self.hdr = info.hdr;
                self.sdr_white_nits = info.sdr_white_nits as f32;
            }
            // SAFETY: the QueryInterface reference is released.
            unsafe { dxgi::release(output5) };
            return Ok(());
        }
        // SAFETY: `output` is a live COM object and the IID is static.
        let output1 = unsafe { tp::query_interface_hr(output, &IID_IDXGI_OUTPUT1) }
            .map_err(|hr| DuplicatorError::Hr(HRError::new(extras::ERR_QUERY_OUTPUT1, hr)))?;
        // SAFETY: `output1` is a live IDXGIOutput1, `dup_device` is live and
        // the out pointer is a field of this live object.
        let hr = unsafe { duplicate_output(output1, dup_device, &mut self.duplicator) };
        // SAFETY: the QueryInterface reference is released.
        unsafe { dxgi::release(output1) };
        if hr < 0 {
            return Err(DuplicatorError::Hr(HRError::new(
                extras::ERR_FAILED_DUPLICATE_OUTPUT,
                hr,
            )));
        }
        Ok(())
    }

    /// C's `copy_texture` (`:313-333`): create/replace the owned texture
    /// when the format or extent changes, set the color space in that branch
    /// only, then copy the desktop resource.
    ///
    /// # Safety
    /// `texture` is a live `ID3D11Texture2D` from `AcquireNextFrame` and
    /// `self.device` is live.
    unsafe fn copy_texture(&mut self, texture: *mut c_void) {
        let mut desc: pure::D3d11Texture2DDesc = unsafe { std::mem::zeroed() };
        // SAFETY: `texture` is live and `desc` is writable.
        if unsafe { texture2d_desc(texture, &mut desc) } < 0 {
            return;
        }
        let format = pure::convert_dxgi_texture_format(desc.format);
        let general_format = extras::generalize_format(format);
        // SAFETY: a non-NULL `self.texture` is a live registered handle.
        let recreate = if self.texture.is_null() {
            true
        } else {
            unsafe {
                tp::gs_texture_get_width(self.texture) != desc.width
                    || tp::gs_texture_get_height(self.texture) != desc.height
                    || tp::gs_texture_get_color_format(self.texture) != general_format
            }
        };
        if recreate {
            if !self.texture.is_null() {
                // SAFETY: a live texture handle owned by this duplicator.
                unsafe { tp::gs_texture_destroy(self.texture) };
                self.texture = std::ptr::null_mut();
            }
            // SAFETY: `self.device` is live and no initial data is passed.
            self.texture = unsafe {
                tp::device_texture_create(
                    self.device,
                    desc.width,
                    desc.height,
                    general_format,
                    1,
                    std::ptr::null(),
                    0,
                )
            };
            self.color_space = extras::duplicator_color_space(self.hdr, desc.format);
        }
        if !self.texture.is_null() {
            // SAFETY: `self.texture` is a live handle from device_texture_create.
            let dst = unsafe { tp::gs_texture_get_obj(self.texture) };
            // SAFETY: `self.device` is live; scope the context read.
            let context = unsafe { d3d11::state(self.device) }.context;
            if !dst.is_null() && !context.is_null() {
                // SAFETY: both resources are live, matching desktop textures.
                unsafe { copy_resource(context, dst, texture) };
            }
        }
    }

    /// C's `gs_duplicator_update_frame` (`:335-386`).
    ///
    /// # Safety
    /// `self.duplicator` is NULL or a live duplication.
    unsafe fn update_frame(&mut self) -> bool {
        if self.duplicator.is_null() || self.updated {
            return self.updated && !self.duplicator.is_null();
        }
        let mut info: extras::DxgiOutduplFrameInfo = unsafe { std::mem::zeroed() };
        let mut resource = std::ptr::null_mut();
        // SAFETY: the duplication is live, the out pointers are valid and a
        // zero timeout is non-blocking.
        let hr = unsafe { acquire_next_frame(self.duplicator, &mut info, &mut resource) };
        match extras::classify_acquire_result(hr) {
            extras::AcquireOutcome::AccessLost => return false,
            extras::AcquireOutcome::WaitTimeout => return true,
            extras::AcquireOutcome::Failed => {
                if let Some(blog) = dxgi::blog() {
                    // SAFETY: the static format expects one HRESULT.
                    unsafe {
                        blog(
                            LOG_ERROR,
                            extras::LOG_DUPLICATOR_UPDATE_FRAME.as_ptr(),
                            hr as u32,
                        );
                    }
                }
                return false;
            }
            extras::AcquireOutcome::Frame => {}
        }
        if extras::is_cursor_only_frame(&info, !self.texture.is_null()) {
            // SAFETY: a frame is held by this duplication.
            unsafe { release_frame(self.duplicator) };
            if !resource.is_null() {
                // SAFETY: AcquireNextFrame returned this reference.
                unsafe { dxgi::release(resource) };
            }
            self.updated = true;
            return true;
        }
        // SAFETY: `resource` is a live IDXGIResource and the IID is static.
        let texture = match unsafe { tp::query_interface_hr(resource, &IID_ID3D11_TEXTURE2D) } {
            Ok(texture) => texture,
            Err(qi_hr) => {
                if let Some(blog) = dxgi::blog() {
                    // SAFETY: the static format expects one HRESULT.
                    unsafe {
                        blog(
                            LOG_ERROR,
                            extras::LOG_DUPLICATOR_UPDATE_FRAME_QI.as_ptr(),
                            qi_hr as u32,
                        );
                    }
                }
                // SAFETY: a frame is held by this duplication.
                unsafe { release_frame(self.duplicator) };
                // SAFETY: AcquireNextFrame returned this reference.
                unsafe { dxgi::release(resource) };
                // C returns true here with `updated` still false.
                return true;
            }
        };
        // SAFETY: `texture` is the desktop resource from this frame and the
        // device is live.
        unsafe { self.copy_texture(texture) };
        // SAFETY: a frame is held by this duplication.
        unsafe { release_frame(self.duplicator) };
        // SAFETY: both references were returned by this call.
        unsafe {
            dxgi::release(texture);
            dxgi::release(resource);
        }
        self.updated = true;
        true
    }
}

/// `device_get_duplicator_monitor_info`
/// (`d3d11-duplicator.cpp.hpp:175-225`): a NULL device or out pointer is a
/// safe no-op; failures leave `info` untouched.
///
/// # Safety
/// `device` is NULL or a live handle and `info` NULL or writable.
pub(crate) unsafe extern "C" fn device_get_duplicator_monitor_info(
    device: *mut gs_device_t,
    monitor_idx: c_int,
    info: *mut extras::gs_monitor_info,
) -> bool {
    if device.is_null() || info.is_null() {
        return false;
    }
    let mut output = std::ptr::null_mut();
    let result = (|| -> Result<bool, DuplicatorError> {
        // SAFETY: `device` is live and `output` is writable.
        if !unsafe { get_monitor(device, monitor_idx, &mut output) }? {
            return Ok(false);
        }
        let mut desc: extras::DxgiOutputDesc = unsafe { std::mem::zeroed() };
        // SAFETY: `output` is live and `desc` is writable.
        let hr = unsafe { output_desc(output, &mut desc) };
        if hr < 0 {
            return Err(DuplicatorError::Hr(HRError::new(extras::ERR_GET_DESC, hr)));
        }
        // SAFETY: `info` is a writable out pointer and `desc` was filled.
        unsafe { *info = extras::monitor_info_from_output_desc(&desc) };
        Ok(true)
    })();
    // SAFETY: `output` is the reference returned by get_monitor.
    if !output.is_null() {
        unsafe { dxgi::release(output) };
    }
    match result {
        Ok(found) => found,
        Err(error) => {
            log_error(LOG_ERROR, extras::LOG_GET_DUPLICATOR_MONITOR_INFO, error);
            false
        }
    }
}

/// `device_duplicator_get_monitor_index` (`:227-267`): returns the output
/// index whose `HMONITOR` matches, or -1. Any enumeration failure ends the
/// walk (C spins forever on a non-NOT_FOUND error; brief section 7.5).
///
/// # Safety
/// `device` is NULL or a live handle; `monitor` is opaque and never read.
pub(crate) unsafe extern "C" fn device_duplicator_get_monitor_index(
    device: *mut gs_device_t,
    monitor: *mut c_void,
) -> c_int {
    if device.is_null() || monitor.is_null() {
        return -1;
    }
    // SAFETY: `device` is live; scope the adapter read.
    let adapter = unsafe { d3d11::state(device) }.adapter;
    if adapter.is_null() {
        return -1;
    }
    let mut index = -1;
    for output_idx in 0u32.. {
        let mut output = std::ptr::null_mut();
        // SAFETY: the adapter is live and the out pointer is valid.
        let hr = unsafe { enum_outputs(adapter, output_idx, &mut output) };
        if hr < 0 || output.is_null() {
            break;
        }
        let mut desc: extras::DxgiOutputDesc = unsafe { std::mem::zeroed() };
        // SAFETY: `output` is a live IDXGIOutput and `desc` is writable.
        let desc_hr = unsafe { output_desc(output, &mut desc) };
        if desc_hr >= 0 {
            if desc.monitor == monitor {
                index = output_idx as c_int;
            }
        } else if let Some(blog) = dxgi::blog() {
            // SAFETY: the static format expects one HRESULT; the real
            // GetDesc failure is logged, not C's stale EnumOutputs value.
            unsafe {
                blog(
                    LOG_ERROR,
                    extras::LOG_DUPLICATOR_GET_MONITOR_INDEX_DESC.as_ptr(),
                    desc_hr as u32,
                );
            }
        }
        // SAFETY: we own the reference returned by EnumOutputs.
        unsafe { dxgi::release(output) };
        if index >= 0 {
            break;
        }
    }
    index
}

/// `device_duplicator_create` (`:278-303`): cache hits increment the
/// reference count; a constructor failure logs C's two catch formats and
/// returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle.
pub(crate) unsafe extern "C" fn device_duplicator_create(
    device: *mut gs_device_t,
    monitor_idx: c_int,
) -> *mut gs_duplicator_t {
    if device.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: `device` is live; scope the registry lookup.
    if let Some(existing) = unsafe { d3d11::state(device) }
        .duplicators
        .acquire(monitor_idx)
    {
        return existing;
    }
    let mut duplicator = Box::new(GsDuplicator::new(device, monitor_idx));
    // SAFETY: the object's device is live.
    if let Err(error) = unsafe { duplicator.start() } {
        let (format, level) = match error {
            DuplicatorError::Message(_) => (extras::LOG_DUPLICATOR_CREATE, LOG_DEBUG),
            DuplicatorError::Hr(_) => (extras::LOG_DUPLICATOR_CREATE_HR, LOG_DEBUG),
        };
        log_error(level, format, error);
        return std::ptr::null_mut();
    }
    let token = Box::into_raw(duplicator).cast::<gs_duplicator_t>();
    // SAFETY: `device` is live; scope the two registry writes.
    unsafe {
        let state = d3d11::state(device);
        state.duplicators.insert(monitor_idx, token);
        state
            .objects
            .register(ObjKind::Duplicator, token.cast::<c_void>());
    }
    token
}

/// `gs_duplicator_destroy` (`:305-311`): decrements the per-device registry
/// reference count and frees the object at zero. NULL and unknown handles
/// are no-ops in Rust (C would decrement a bogus count).
///
/// # Safety
/// `duplicator` is NULL or a handle from `device_duplicator_create`.
pub(crate) unsafe extern "C" fn gs_duplicator_destroy(duplicator: *mut gs_duplicator_t) {
    if duplicator.is_null() {
        return;
    }
    // SAFETY: the handle is live; scope the fields read before release.
    let (device, idx) = unsafe {
        let object = &*duplicator.cast::<GsDuplicator>();
        (object.device, object.idx)
    };
    let doomed = if device.is_null() {
        Some(duplicator)
    } else {
        // SAFETY: `device` is live; scope the registry release.
        unsafe { d3d11::state(device) }.duplicators.release(idx)
    };
    if let Some(ptr) = doomed {
        // SAFETY: this is the last reference; `release` drops the owned
        // texture and COM references before the Box is freed.
        unsafe {
            (*ptr.cast::<GsDuplicator>()).release();
            if !device.is_null() {
                d3d11::state(device)
                    .objects
                    .unregister(ptr.cast::<c_void>());
            }
            drop(Box::from_raw(ptr));
        }
    }
}

/// `gs_duplicator_update_frame` (`:335-386`), including the cursor-only
/// fast path and the QI-failure return of `true`.
///
/// # Safety
/// `duplicator` is NULL or a live handle.
pub(crate) unsafe extern "C" fn gs_duplicator_update_frame(
    duplicator: *mut gs_duplicator_t,
) -> bool {
    if duplicator.is_null() {
        return false;
    }
    // SAFETY: the handle is live per the contract above.
    unsafe { (*duplicator.cast::<GsDuplicator>()).update_frame() }
}

/// `gs_duplicator_get_texture` (`:388-391`).
///
/// # Safety
/// `duplicator` is NULL or a live handle.
pub(crate) unsafe extern "C" fn gs_duplicator_get_texture(
    duplicator: *mut gs_duplicator_t,
) -> *mut gs_texture_t {
    if duplicator.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the handle is live per the contract above.
    unsafe { (*duplicator.cast::<GsDuplicator>()).texture }
}

/// `gs_duplicator_get_color_space` (`:393-396`).
///
/// # Safety
/// `duplicator` is NULL or a live handle.
pub(crate) unsafe extern "C" fn gs_duplicator_get_color_space(
    duplicator: *mut gs_duplicator_t,
) -> gs_color_space {
    if duplicator.is_null() {
        return GS_CS_SRGB;
    }
    // SAFETY: the handle is live per the contract above.
    unsafe { (*duplicator.cast::<GsDuplicator>()).color_space }
}

/// `gs_duplicator_get_sdr_white_level` (`:398-401`).
///
/// # Safety
/// `duplicator` is NULL or a live handle.
pub(crate) unsafe extern "C" fn gs_duplicator_get_sdr_white_level(
    duplicator: *mut gs_duplicator_t,
) -> f32 {
    if duplicator.is_null() {
        return 80.0;
    }
    // SAFETY: the handle is live per the contract above.
    unsafe { (*duplicator.cast::<GsDuplicator>()).sdr_white_nits }
}

/// Releases a registered duplicator's COM references for the rebuild's
/// release pass, leaving the object (and its separately registered texture)
/// allocated for the rebuild pass.
pub(crate) fn release_token(duplicator: *mut gs_duplicator_t) {
    if duplicator.is_null() {
        return;
    }
    // SAFETY: registry entries are live `GsDuplicator` handles.
    unsafe { (*duplicator.cast::<GsDuplicator>()).release_com() };
}

/// Rebuilds a registered duplicator: release the COM duplication and run
/// `Start()` on the recreated device. The owned texture is a separate
/// registered entry rebuilt before this one (`d3d11-rebuild.cpp.hpp:548-553`).
/// C catches a failure and calls `Release()`; the safe arm does the same.
///
/// # Safety
/// `duplicator` is NULL or a registered live handle; `_d3d_device` is the
/// rebuilt device (the object reads it from its `DeviceState`).
pub(crate) unsafe fn rebuild_token(
    duplicator: *mut gs_duplicator_t,
    _d3d_device: *mut c_void,
) -> Result<(), HRError> {
    if duplicator.is_null() {
        return Ok(());
    }
    // SAFETY: the registry keeps the handle alive across the rebuild.
    unsafe {
        let object = &mut *duplicator.cast::<GsDuplicator>();
        object.release_com();
        if object.start().is_err() {
            object.release();
        }
    }
    Ok(())
}

/// C's `reset_duplicators` (`:271-276`) from `device_begin_frame`: clears
/// `updated` on every registered duplicator. A NULL device cannot name a
/// registry in this port, so it is a no-op.
pub(crate) fn reset_duplicators(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: `device` is live; scope the entry snapshot.
    let entries: Vec<_> = unsafe { d3d11::state(device) }
        .duplicators
        .entries()
        .to_vec();
    for entry in entries {
        if !entry.duplicator.is_null() {
            // SAFETY: registry entries are live duplicator handles.
            unsafe { (*entry.duplicator.cast::<GsDuplicator>()).updated = false };
        }
    }
}

/// Destroys every duplicator registered on a device before its context and
/// device are released (`device_destroy`). External handles become invalid,
/// as in C.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
pub(crate) unsafe fn destroy_all(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: `device` is live; scope the registry snapshot and clear it so
    // later `device_begin_frame` calls cannot use stale handles.
    let entries: Vec<_> = unsafe {
        let state = d3d11::state(device);
        let entries = state.duplicators.entries().to_vec();
        state.duplicators = extras::DuplicatorRegistry::new();
        entries
    };
    for entry in entries {
        let ptr = entry.duplicator;
        if ptr.is_null() {
            continue;
        }
        // SAFETY: every registered handle is a live boxed GsDuplicator.
        unsafe {
            let object = &mut *ptr.cast::<GsDuplicator>();
            object.release();
            d3d11::state(device)
                .objects
                .unregister(ptr.cast::<c_void>());
            drop(Box::from_raw(ptr));
        }
    }
}
