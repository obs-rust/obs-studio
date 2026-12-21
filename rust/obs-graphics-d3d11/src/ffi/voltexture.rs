//! The Windows D3D11 volume (3D) textures behind `device_voltexture_create`
//! and its destroy/accessor exports: the C backend's `gs_texture_3d`
//! (`libobs-d3d11/d3d11-texture3d.cpp.hpp:20-250`,
//! `d3d11-subsystem.cpp.hpp:1725-1758, 2958-2997`) and its `Rebuild`
//! (`libobs-d3d11/d3d11-rebuild.cpp.hpp:313-390`).
//!
//! The device-free bookkeeping (the `D3D11_TEXTURE3D_DESC` builder, the
//! volume SRV description, the SRD pitch columns, the rebuild fallback
//! descriptors and the accessor gates) lives in `voltexture_pure.rs`; this
//! file holds the heap object, the COM calls and the `pub(crate)` entry
//! points `exports.rs` and `rebuild.rs` call. The vtable slots and IIDs are
//! verified against d3d11.h 10.0.26100.0.
#![allow(
    unsafe_code,
    reason = "the D3D11 COM vtables and the gs_exports C ABI surface are \
              all unsafe"
)]

use std::ffi::c_void;
use std::ptr;

use super::d3d11;
use super::dxgi;
use super::exports::{gs_color_format, gs_device_t, gs_texture_t, gs_texture_type};
use super::rebuild_pure::ObjKind;
use super::swapchain::{add_ref, com_method, log_catch_error, unbind_texture_from_device};
use super::swapchain_pure::HRError;
use super::textures::{
    IID_IDXGI_KEYED_MUTEX, IID_IDXGI_RESOURCE, acquire_sync, check_create_hr, d3d_device,
    get_shared_handle, log_warning_hr, open_shared_resource, query_interface_hr,
    set_eviction_priority, texture_type_of,
};
use super::textures_pure as tp;
use super::voltexture_pure as pure;

/// `ID3D11Device::CreateTexture3D` (after `CreateTexture2D` at 5).
const SLOT_CREATE_TEXTURE3D: usize = 6;
/// `ID3D11Device::CreateShaderResourceView`.
const SLOT_CREATE_SHADER_RESOURCE_VIEW: usize = 7;

/// `IID_ID3D11Texture3D`: 037e866e-f56d-4357-a8af-9dabbe6e250e (`d3d11.h`).
const IID_ID3D11_TEXTURE3D: dxgi::Guid = dxgi::Guid {
    data1: 0x037e_866e,
    data2: 0xf56d,
    data3: 0x4357,
    data4: [0xa8, 0xaf, 0x9d, 0xab, 0xbe, 0x6e, 0x25, 0x0e],
};

/// `E_INVALIDARG`: the failure returned when `levels` or the initial-data
/// pitch/size math is rejected before `CreateTexture3D`.
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;

// --- COM wrappers -----------------------------------------------------------

/// `ID3D11Device::CreateTexture3D` (slot 6) with initial data.
///
/// # Safety
/// `device` is a live `ID3D11Device`, `desc` a live descriptor,
/// `initial_data` NULL or valid for the descriptor's subresource count, and
/// `out` a live out pointer.
unsafe fn create_texture_3d(
    device: *mut c_void,
    desc: &pure::D3d11Texture3DDesc,
    initial_data: *const tp::D3d11SubresourceData,
    out: *mut *mut c_void,
) -> i32 {
    type CreateTexture3D = unsafe extern "system" fn(
        *mut c_void,
        *const pure::D3d11Texture3DDesc,
        *const tp::D3d11SubresourceData,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateTexture3D = unsafe { com_method(device, SLOT_CREATE_TEXTURE3D) };
    // SAFETY: the caller's guarantees.
    unsafe { create(device, desc, initial_data, out) }
}

/// `ID3D11Device::CreateShaderResourceView` (slot 7) with a volume view
/// description. Layout-identical to the 2D helper in `textures.rs`, which
/// cannot name the `Texture3D` union arm's type.
///
/// # Safety
/// `device` is a live `ID3D11Device`, `resource` a live `ID3D11Resource`,
/// `desc` a live descriptor and `out` a live out pointer.
unsafe fn create_volume_srv(
    device: *mut c_void,
    resource: *mut c_void,
    desc: &pure::D3d11VolumeSrvDesc,
    out: *mut *mut c_void,
) -> i32 {
    type CreateShaderResourceView = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const pure::D3d11VolumeSrvDesc,
        *mut *mut c_void,
    ) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateShaderResourceView =
        unsafe { com_method(device, SLOT_CREATE_SHADER_RESOURCE_VIEW) };
    // SAFETY: the caller's guarantees.
    unsafe { create(device, resource, desc, out) }
}

// --- Heap object ------------------------------------------------------------

/// The heap object behind a `gs_texture_t` handle from
/// `device_voltexture_create`: C's `gs_texture_3d`
/// (`d3d11-subsystem.hpp:557-620`). The first two fields mirror
/// [`super::textures::TextureHeader`], so a token's type and device are
/// readable without knowing the heap kind.
#[repr(C)]
struct Texture3d {
    device: *mut gs_device_t,
    texture_type: gs_texture_type,
    width: u32,
    height: u32,
    depth: u32,
    format: gs_color_format,
    dxgi_format_view: i32,
    dxgi_format_view_linear: i32,
    texture: *mut c_void,
    shader_res: *mut c_void,
    shader_res_linear: *mut c_void,
    levels: u32,
    flags: u32,
    dxgi_format_resource: i32,
    is_dynamic: bool,
    is_shared: bool,
    gen_mipmaps: bool,
    shared_handle: u32,
    acquired: bool,
    /// C's `td` (`d3d11-subsystem.hpp:575-576`): retained for `Rebuild`.
    td: pure::D3d11Texture3DDesc,
    /// C's `viewDesc` / `viewDescLinear`, retained for `Rebuild`.
    view_desc: pure::D3d11VolumeSrvDesc,
    view_desc_linear: pure::D3d11VolumeSrvDesc,
    /// C's `data`: one backup plane per level; an empty plane means C's
    /// `BackupTexture` stopped at a NULL caller plane.
    data: Vec<Vec<u8>>,
}

impl Drop for Texture3d {
    fn drop(&mut self) {
        self.release();
    }
}

/// The `ID3D11Texture3D` behind a live `GS_TEXTURE_3D` token.
///
/// # Safety
/// `tex` is a live handle from `device_voltexture_create`.
pub(crate) unsafe fn texture_resource(tex: *mut gs_texture_t) -> *mut c_void {
    // SAFETY: per the contract above.
    unsafe { (*tex.cast::<Texture3d>()).texture }
}

/// The shader-resource view (linear when `srgb`) behind a live
/// `GS_TEXTURE_3D` token.
///
/// # Safety
/// `tex` is a live handle from `device_voltexture_create`.
pub(crate) unsafe fn srv_view(tex: *const gs_texture_t, srgb: bool) -> *const c_void {
    // SAFETY: per the contract above.
    let texture = unsafe { &*tex.cast::<Texture3d>() };
    if srgb {
        texture.shader_res_linear.cast_const()
    } else {
        texture.shader_res.cast_const()
    }
}

/// The copy/stage validation extent of a live `GS_TEXTURE_3D` token.
///
/// # Safety
/// `tex` is a live handle from `device_voltexture_create`.
pub(crate) unsafe fn extent(tex: *mut gs_texture_t) -> tp::TextureExtent {
    // SAFETY: per the contract above.
    let texture = unsafe { &*tex.cast::<Texture3d>() };
    tp::TextureExtent {
        texture_type: texture.texture_type,
        format: texture.format,
        width: texture.width,
        height: texture.height,
    }
}

impl Texture3d {
    /// C's `gs_texture_3d` destructor
    /// (`d3d11-subsystem.hpp:620`): release the linear SRV, the SRV and the
    /// texture. The oracle's destructor omits `shaderResLinear`; the issue's
    /// object model releases all three (the alias holds two references when
    /// the formats match, so this balances exactly).
    pub(crate) fn release(&mut self) {
        for reference in [self.shader_res_linear, self.shader_res, self.texture] {
            if !reference.is_null() {
                // SAFETY: the field owns one COM reference.
                unsafe { dxgi::release(reference) };
            }
        }
        self.shader_res_linear = ptr::null_mut();
        self.shader_res = ptr::null_mut();
        self.texture = ptr::null_mut();
    }

    /// C's `InitSRD` + `BackupTexture` (`d3d11-texture3d.cpp.hpp:20-72`):
    /// copies the caller's level planes into owned backups and builds the
    /// `D3D11_SUBRESOURCE_DATA` array. C's `levels == 0` UB (it resizes
    /// `data` to zero and then reads `actual_levels` entries) is given the
    /// safe result: `actual_levels` backups, NULL `pSysMem` for every plane
    /// after the first NULL. The pitch and size products are computed in
    /// `u64` with checked multiplication, and a level whose
    /// `SysMemSlicePitch * depth` does not fit its backup is rejected.
    ///
    /// # Safety
    /// `data` points to one readable level plane per selected level: `levels`
    /// planes, or `tp::gs_get_total_levels(width, height, depth)` when
    /// `levels` is zero.
    unsafe fn build_initial_data(
        width: u32,
        height: u32,
        depth: u32,
        color_format: gs_color_format,
        levels: u32,
        data: *const *const u8,
    ) -> Result<(Vec<Vec<u8>>, Vec<tp::D3d11SubresourceData>), HRError> {
        let actual_levels = if levels == 0 {
            tp::gs_get_total_levels(width, height, depth)
        } else {
            levels
        };
        let Some(sizes) = volume_level_sizes(width, height, depth, color_format, actual_levels)
        else {
            return Err(HRError::new(tp::ERR_CREATE_3D_TEXTURE, E_INVALIDARG));
        };
        let pitches = pure::volume_srd_pitches(
            width,
            height,
            tp::gs_get_format_bpp(color_format),
            actual_levels,
        );
        if !volume_pitches_covered_by_backups(&pitches, &sizes, depth) {
            return Err(HRError::new(tp::ERR_CREATE_3D_TEXTURE, E_INVALIDARG));
        }
        let mut backups: Vec<Vec<u8>> = Vec::with_capacity(actual_levels as usize);
        let mut srds: Vec<tp::D3d11SubresourceData> = Vec::with_capacity(actual_levels as usize);
        let mut stopped = false;
        for (level, (&size, pitch)) in sizes.iter().zip(pitches.iter()).enumerate() {
            let plane = if stopped {
                ptr::null()
            } else {
                // SAFETY: the caller guarantees one entry per level.
                unsafe { *data.add(level) }
            };
            if plane.is_null() {
                stopped = true;
                backups.push(Vec::new());
                srds.push(tp::D3d11SubresourceData {
                    sys_mem: ptr::null(),
                    sys_mem_pitch: pitch.row,
                    sys_mem_slice_pitch: pitch.slice,
                });
                continue;
            }
            // A zero-length level keeps a NULL `pSysMem` instead of an
            // empty Vec's dangling pointer.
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
            srds.push(tp::D3d11SubresourceData {
                sys_mem,
                sys_mem_pitch: pitch.row,
                sys_mem_slice_pitch: pitch.slice,
            });
        }
        Ok((backups, srds))
    }

    /// C's `InitTexture` (`d3d11-texture3d.cpp.hpp:93-155`): retained
    /// backups, the COM texture and the shared-texture path.
    ///
    /// # Safety
    /// `self.device` is a live `device_create` handle; `data` is NULL or
    /// points to one readable level plane per selected level.
    unsafe fn init_texture(&mut self, data: *const *const u8) -> Result<(), HRError> {
        let (backups, srds) = if data.is_null() {
            (Vec::new(), Vec::new())
        } else {
            // SAFETY: per the contract above.
            unsafe {
                Self::build_initial_data(
                    self.width,
                    self.height,
                    self.depth,
                    self.format,
                    self.levels,
                    data,
                )?
            }
        };
        let initial_data: *const tp::D3d11SubresourceData = if srds.is_empty() {
            ptr::null()
        } else {
            srds.as_ptr()
        };
        // SAFETY: device is live per the contract above.
        let d3d_device = unsafe { d3d_device(self.device) };
        if d3d_device.is_null() {
            // A failed rebuild leaves the device torn down; report the
            // creation failure instead of calling CreateTexture3D on NULL.
            return Err(HRError::new(tp::ERR_CREATE_3D_TEXTURE, 0));
        }
        let mut com_texture: *mut c_void = ptr::null_mut();
        // SAFETY: the descriptor and subresource array are live for the call
        // and `com_texture` is a valid out pointer.
        let hr = unsafe { create_texture_3d(d3d_device, &self.td, initial_data, &mut com_texture) };
        self.texture = unsafe { check_create_hr(hr, com_texture, tp::ERR_CREATE_3D_TEXTURE)? };
        self.data = backups;

        if self.is_shared {
            // SAFETY: the texture was just created live.
            unsafe { set_eviction_priority(self.texture, tp::D3D11_RESOURCE_PRIORITY_MAXIMUM) };
            // SAFETY: the texture is a live COM object.
            match unsafe { query_interface_hr(self.texture, &IID_IDXGI_RESOURCE) } {
                Err(hr) => log_warning_hr(tp::LOG_QUERY_INTERFACE_FAILED, hr),
                Ok(dxgi_resource) => {
                    let mut handle: *mut c_void = ptr::null_mut();
                    // SAFETY: dxgi_resource is a live IDXGIResource.
                    let hr = unsafe { get_shared_handle(dxgi_resource, &mut handle) };
                    if hr < 0 {
                        log_warning_hr(tp::LOG_GET_SHARED_HANDLE_FAILED, hr);
                    } else {
                        self.shared_handle = handle as usize as u32;
                    }
                    let result = if self.flags & pure::GS_SHARED_KM_TEX != 0 {
                        // SAFETY: the texture is a live COM object.
                        match unsafe { query_interface_hr(self.texture, &IID_IDXGI_KEYED_MUTEX) } {
                            Err(hr) => Err(HRError::new(tp::ERR_QUERY_KEYED_MUTEX, hr)),
                            Ok(mutex) => {
                                // SAFETY: mutex is a live IDXGIKeyedMutex; the
                                // oracle ignores AcquireSync's result.
                                let _ = unsafe { acquire_sync(mutex, 0, tp::INFINITE) };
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

    /// C's `InitResourceView` (`d3d11-texture3d.cpp.hpp:157-185`).
    ///
    /// # Safety
    /// `d3d_device` is the live `ID3D11Device` that created `self.texture`.
    unsafe fn init_resource_view(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        let mut shader_res: *mut c_void = ptr::null_mut();
        // SAFETY: the texture is live and `shader_res` is a valid out
        // pointer.
        let hr = unsafe {
            create_volume_srv(d3d_device, self.texture, &self.view_desc, &mut shader_res)
        };
        let shader_res = unsafe { check_create_hr(hr, shader_res, tp::ERR_CREATE_3D_SRV)? };
        self.shader_res = shader_res;
        if self.view_desc.format == self.view_desc_linear.format {
            // SAFETY: the alias keeps an extra COM reference per field.
            unsafe { add_ref(shader_res) };
            self.shader_res_linear = shader_res;
        } else {
            let mut shader_res_linear: *mut c_void = ptr::null_mut();
            // SAFETY: the texture is live and `shader_res_linear` is a valid
            // out pointer.
            let hr = unsafe {
                create_volume_srv(
                    d3d_device,
                    self.texture,
                    &self.view_desc_linear,
                    &mut shader_res_linear,
                )
            };
            self.shader_res_linear =
                unsafe { check_create_hr(hr, shader_res_linear, tp::ERR_CREATE_LINEAR_3D_SRV)? };
        }
        Ok(())
    }

    /// C's `gs_texture_3d` constructor
    /// (`d3d11-texture3d.cpp.hpp:200-232`).
    ///
    /// # Safety
    /// `device` is a live `device_create` handle; `data` is NULL or points
    /// to one readable level plane per selected level. When `levels == 0` and
    /// `data` is non-NULL the caller must supply
    /// `tp::gs_get_total_levels(width, height, depth)` readable level planes;
    /// otherwise `levels` planes, which must not exceed that total.
    #[allow(clippy::too_many_arguments, reason = "mirrors the C constructor")]
    unsafe fn create(
        device: *mut gs_device_t,
        width: u32,
        height: u32,
        depth: u32,
        color_format: gs_color_format,
        levels: u32,
        data: *const *const u8,
        flags: u32,
    ) -> Result<Box<Self>, HRError> {
        // Caller-controlled `levels` must not exceed the mip count C's
        // `gs_get_total_levels` derives; reject before the `Box` allocation
        // or any `data` dereference.
        if levels != 0 && levels > tp::gs_get_total_levels(width, height, depth) {
            return Err(HRError::new(tp::ERR_CREATE_3D_TEXTURE, E_INVALIDARG));
        }
        let dxgi_format_resource = tp::convert_gs_texture_format_resource(color_format);
        let dxgi_format_view = tp::convert_gs_texture_format_view(color_format);
        let dxgi_format_view_linear = tp::convert_gs_texture_format_view_linear(color_format);
        let gen_mipmaps = flags & pure::GS_BUILD_MIPMAPS != 0;
        let mut texture = Box::new(Self {
            device,
            texture_type: pure::GS_TEXTURE_3D,
            width,
            height,
            depth,
            format: color_format,
            dxgi_format_view,
            dxgi_format_view_linear,
            texture: ptr::null_mut(),
            shader_res: ptr::null_mut(),
            shader_res_linear: ptr::null_mut(),
            levels,
            flags,
            dxgi_format_resource,
            is_dynamic: flags & pure::GS_DYNAMIC != 0,
            is_shared: flags & (pure::GS_SHARED_TEX | pure::GS_SHARED_KM_TEX) != 0,
            gen_mipmaps,
            shared_handle: tp::GS_INVALID_HANDLE,
            acquired: false,
            td: pure::texture3d_desc(width, height, depth, dxgi_format_resource, levels, flags),
            view_desc: pure::volume_srv_desc(dxgi_format_view, levels, gen_mipmaps),
            view_desc_linear: pure::volume_srv_desc(dxgi_format_view_linear, levels, gen_mipmaps),
            data: Vec::new(),
        });
        // SAFETY: device is live and `data` matches the contract above.
        unsafe { (*texture).init_texture(data)? };
        // SAFETY: the texture is live.
        let d3d_device = unsafe { d3d_device(device) };
        // SAFETY: the texture and device are live.
        unsafe { (*texture).init_resource_view(d3d_device)? };
        Ok(texture)
    }

    /// The `D3D11_SUBRESOURCE_DATA` array for [`Self::rebuild`], regenerated
    /// from the retained backups and the current descriptor (the oracle
    /// reuses its creation-time `srd`, whose pointers are stale after a
    /// fallback). Empty (NULL initial data) when nothing was retained or the
    /// layout does not match.
    fn rebuild_srd(&self) -> Vec<tp::D3d11SubresourceData> {
        if self.data.is_empty() {
            return Vec::new();
        }
        let actual_levels = if self.levels == 0 {
            tp::gs_get_total_levels(self.td.width, self.td.height, self.td.depth)
        } else {
            self.levels
        };
        if self.data.len() != actual_levels as usize {
            return Vec::new();
        }
        let pitches = pure::volume_srd_pitches(
            self.td.width,
            self.td.height,
            tp::gs_get_format_bpp(self.format),
            actual_levels,
        );
        self.data
            .iter()
            .zip(pitches.iter())
            .map(|(plane, pitch)| tp::D3d11SubresourceData {
                sys_mem: if plane.is_empty() {
                    ptr::null()
                } else {
                    plane.as_ptr().cast::<c_void>()
                },
                sys_mem_pitch: pitch.row,
                sys_mem_slice_pitch: pitch.slice,
            })
            .collect()
    }

    /// C's `RebuildSharedTextureFallback` (`d3d11-rebuild.cpp.hpp:313-347`):
    /// a 2x2x2 `GS_BGRA` volume. The retained planes are sized for the old
    /// descriptor, so the fallback starts blank instead of re-pitching them.
    fn rebuild_shared_texture_fallback(&mut self) {
        let td = pure::fallback_desc();
        self.width = td.width;
        self.height = td.height;
        self.depth = td.depth;
        self.dxgi_format_resource = tp::convert_gs_texture_format_resource(pure::GS_BGRA);
        self.dxgi_format_view = tp::convert_gs_texture_format_view(pure::GS_BGRA);
        self.dxgi_format_view_linear = tp::convert_gs_texture_format_view_linear(pure::GS_BGRA);
        self.levels = 1;
        self.td = td;
        self.view_desc = pure::fallback_srv_desc(false);
        self.view_desc_linear = pure::fallback_srv_desc(true);
        self.is_shared = false;
        self.data.clear();
    }

    /// C's `gs_texture_3d::Rebuild` (`d3d11-rebuild.cpp.hpp:350-390`):
    /// reopen a shared texture (falling back to a blank one on failure) or
    /// recreate the resource from the retained descriptor and backups, then
    /// rebuild the views and the shared handle.
    ///
    /// # Safety
    /// `d3d_device` is a live `ID3D11Device` from the rebuilt device.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        if self.is_shared {
            let mut shared: *mut c_void = ptr::null_mut();
            // SAFETY: d3d_device is live and `shared` is a valid out pointer.
            let hr = unsafe {
                open_shared_resource(
                    d3d_device,
                    self.shared_handle,
                    &IID_ID3D11_TEXTURE3D,
                    &mut shared,
                )
            };
            if hr < 0 {
                log_warning_hr(tp::LOG_REBUILD_SHARED_TEXTURE_FAILED, hr);
                self.rebuild_shared_texture_fallback();
            } else {
                self.texture = shared;
            }
        }
        if !self.is_shared {
            let srds = self.rebuild_srd();
            let initial_data: *const tp::D3d11SubresourceData = if srds.is_empty() {
                ptr::null()
            } else {
                srds.as_ptr()
            };
            let mut com_texture: *mut c_void = ptr::null_mut();
            // SAFETY: the descriptor and subresource array are live for the
            // call and `com_texture` is a valid out pointer.
            let hr =
                unsafe { create_texture_3d(d3d_device, &self.td, initial_data, &mut com_texture) };
            self.texture = unsafe { check_create_hr(hr, com_texture, tp::ERR_CREATE_3D_TEXTURE)? };
        }
        // SAFETY: the texture is live and d3d_device created it.
        unsafe { self.init_resource_view(d3d_device)? };
        self.acquired = false;
        if self.td.misc_flags & pure::D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX != 0 {
            // SAFETY: the texture is live.
            match unsafe { query_interface_hr(self.texture, &IID_IDXGI_RESOURCE) } {
                Err(hr) => log_warning_hr(tp::LOG_QUERY_INTERFACE_FAILED, hr),
                Ok(dxgi_resource) => {
                    let mut handle: *mut c_void = ptr::null_mut();
                    // SAFETY: dxgi_resource is a live IDXGIResource.
                    let hr = unsafe { get_shared_handle(dxgi_resource, &mut handle) };
                    if hr < 0 {
                        log_warning_hr(tp::LOG_GET_SHARED_HANDLE_FAILED, hr);
                    } else {
                        self.shared_handle = handle as usize as u32;
                    }
                    // SAFETY: the QueryInterface reference is released.
                    unsafe { dxgi::release(dxgi_resource) };
                }
            }
            // C's `device_texture_acquire_sync` returns -1 for any type but
            // GS_TEXTURE_2D, so a rebuilt volume never re-acquires a keyed
            // mutex.
        }
        Ok(())
    }
}

/// Releases the `Texture3d` behind a registered `ObjKind::Texture3d`
/// token, leaving the heap object allocated for `rebuild_token`.
pub(crate) fn release_token(voltex: *mut gs_texture_t) {
    if voltex.is_null() {
        return;
    }
    // SAFETY: registry entries are live `Texture3d` handles.
    unsafe { (*voltex.cast::<Texture3d>()).release() };
}

/// C's `gs_texture_3d::Rebuild` for a registered `Texture3d` token.
///
/// # Safety
/// `voltex` is NULL or a live `Texture3d` handle; `d3d_device` is the
/// live device from the rebuild.
pub(crate) unsafe fn rebuild_token(
    voltex: *mut gs_texture_t,
    d3d_device: *mut c_void,
) -> Result<(), HRError> {
    if voltex.is_null() {
        return Ok(());
    }
    // SAFETY: per the contract above; the registry keeps the handle alive
    // across the rebuild.
    unsafe { (*voltex.cast::<Texture3d>()).rebuild(d3d_device) }
}

/// `gs_texture_3d::BackupTexture`'s per-level byte counts
/// (`d3d11-texture3d.cpp.hpp:45-72`): `bpp * w * h * d / 8` with each
/// extent halved (never below 1) per level. `None` when a product does not
/// fit in `u32`/`usize`; the products are computed in `u64` with checked
/// multiplication, so the C `uint32_t` intermediates cannot wrap.
fn volume_level_sizes(
    width: u32,
    height: u32,
    depth: u32,
    color_format: gs_color_format,
    levels: u32,
) -> Option<Vec<usize>> {
    let bpp = u64::from(tp::gs_get_format_bpp(color_format));
    let (mut w, mut h, mut d) = (width, height, depth);
    let mut result = Vec::with_capacity(levels as usize);
    for _ in 0..levels {
        let bits = bpp
            .checked_mul(u64::from(w))?
            .checked_mul(u64::from(h))?
            .checked_mul(u64::from(d))?;
        result.push(usize::try_from(u32::try_from(bits / 8).ok()?).ok()?);
        if w > 1 {
            w /= 2;
        }
        if h > 1 {
            h /= 2;
        }
        if d > 1 {
            d /= 2;
        }
    }
    Some(result)
}

/// Whether every level's `SysMemSlicePitch * level_depth` (the span D3D11
/// may read with that slice pitch) fits inside that level's backup. The
/// oracle would accept these inputs: it halves `SysMemPitch` and
/// `SysMemSlicePitch` while `BackupTexture` halves the mip extents, so an
/// odd mip extent leaves a pitch larger than the level's true byte count,
/// and hands that pitch to D3D11 over the shorter backup (an out-of-bounds
/// read). The port rejects such a pitch instead (the caller fails with
/// `E_INVALIDARG`).
fn volume_pitches_covered_by_backups(
    pitches: &[pure::SrvPitch],
    sizes: &[usize],
    depth: u32,
) -> bool {
    if pitches.len() != sizes.len() {
        return false;
    }
    let mut depth = depth;
    for (pitch, &size) in pitches.iter().zip(sizes.iter()) {
        if u64::from(pitch.slice) * u64::from(depth) > size as u64 {
            return false;
        }
        if depth > 1 {
            depth /= 2;
        }
    }
    true
}

// --- Exports ----------------------------------------------------------------

/// C's `gs_voltexture_destroy` (`d3d11-subsystem.cpp.hpp:2958-2964`): NULL is
/// a no-op; otherwise unbind from the device, remove the live-token and
/// registry registrations and free the object.
///
/// # Safety
/// `voltex` is NULL or a live handle from `device_voltexture_create` that has
/// not been destroyed.
pub(crate) unsafe fn destroy(voltex: *mut gs_texture_t) {
    if voltex.is_null() {
        return;
    }
    // SAFETY: non-NULL handles from `device_voltexture_create` are heap
    // `Texture3d`s.
    let pointer = voltex.cast::<Texture3d>();
    // SAFETY: the handle is live.
    let (device, resource) = unsafe { ((*pointer).device, (*pointer).texture) };
    if !device.is_null() {
        // SAFETY: device is live; `voltex` and `resource` are this texture's
        // identity token and COM resource.
        unsafe { unbind_texture_from_device(device, voltex.cast::<c_void>(), resource) };
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            let state = d3d11::state(device);
            let live = &mut state.live_textures3d;
            if let Some(index) = live.iter().position(|&token| token == voltex) {
                live.swap_remove(index);
            }
            state.objects.unregister(voltex.cast::<c_void>());
        }
    }
    // SAFETY: the boxed Texture3d is unbound and no longer referenced by the
    // device; Drop releases its COM references.
    drop(unsafe { Box::from_raw(pointer) });
}

/// C's `device_voltexture_create` (`d3d11-subsystem.cpp.hpp:1745-1758`): NULL
/// device returns NULL silently; a creation failure logs the `HRError` catch
/// string (plus `LogD3D11ErrorDetails`) and returns NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `data` is NULL or
/// points to one readable level plane per level.
#[allow(clippy::too_many_arguments, reason = "mirrors the C export signature")]
pub(crate) unsafe fn device_voltexture_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    depth: u32,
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
        Texture3d::create(
            device,
            width,
            height,
            depth,
            color_format,
            levels,
            data,
            flags,
        )
    } {
        Ok(texture) => texture,
        Err(error) => {
            // SAFETY: device is live.
            unsafe { log_catch_error(tp::LOG_VOLTEXTURE_CREATE_FAILED, &error, device) };
            return ptr::null_mut();
        }
    };
    let token = Box::into_raw(texture).cast::<gs_texture_t>();
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        let state = d3d11::state(device);
        state.live_textures3d.push(token);
        state.objects.register(ObjKind::Texture3d, token.cast());
    }
    token
}

/// C's `gs_voltexture_get_width` (`d3d11-subsystem.cpp.hpp:2966-2972`): the
/// stored width for a `GS_TEXTURE_3D`, `0` for NULL or any other type. The
/// oracle returns 0 unconditionally (`/* TODO */`); the issue's object model
/// makes the accessor report the real extent.
///
/// # Safety
/// `voltex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_voltexture_get_width(voltex: *const gs_texture_t) -> u32 {
    // SAFETY: `voltex` is NULL or a live handle per the contract above.
    unsafe { volume_accessor(voltex, |texture| texture.width, 0) }
}

/// C's `gs_voltexture_get_height` (`d3d11-subsystem.cpp.hpp:2974-2980`): the
/// stored height for a `GS_TEXTURE_3D`, `0` otherwise (the oracle returns 0
/// unconditionally; see [`gs_voltexture_get_width`]).
///
/// # Safety
/// `voltex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_voltexture_get_height(voltex: *const gs_texture_t) -> u32 {
    // SAFETY: `voltex` is NULL or a live handle per the contract above.
    unsafe { volume_accessor(voltex, |texture| texture.height, 0) }
}

/// C's `gs_voltexture_get_depth` (`d3d11-subsystem.cpp.hpp:2982-2988`): the
/// stored depth for a `GS_TEXTURE_3D`, `0` otherwise (the oracle returns 0
/// unconditionally; see [`gs_voltexture_get_width`]).
///
/// # Safety
/// `voltex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_voltexture_get_depth(voltex: *const gs_texture_t) -> u32 {
    // SAFETY: `voltex` is NULL or a live handle per the contract above.
    unsafe { volume_accessor(voltex, |texture| texture.depth, 0) }
}

/// C's `gs_voltexture_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:2990-2997`): the stored format for a
/// `GS_TEXTURE_3D`, `GS_UNKNOWN` otherwise (the oracle returns `GS_UNKNOWN`
/// unconditionally; see [`gs_voltexture_get_width`]).
///
/// # Safety
/// `voltex` is NULL or a live handle from one of the texture creates.
pub(crate) unsafe fn gs_voltexture_get_color_format(
    voltex: *const gs_texture_t,
) -> gs_color_format {
    // SAFETY: `voltex` is NULL or a live handle per the contract above.
    unsafe { volume_accessor(voltex, |texture| texture.format, pure::GS_UNKNOWN) }
}

/// The shared accessor gate: NULL or a non-`GS_TEXTURE_3D` handle yields
/// `fallback` (through `voltexture_pure`'s gate), a live volume reads `get`.
///
/// # Safety
/// `voltex` is NULL or a live handle from one of the texture creates.
unsafe fn volume_accessor<T: Copy>(
    voltex: *const gs_texture_t,
    get: impl Fn(&Texture3d) -> T,
    fallback: T,
) -> T {
    if voltex.is_null() {
        return fallback;
    }
    // SAFETY: a live token's header records its type.
    if unsafe { texture_type_of(voltex) } != pure::GS_TEXTURE_3D {
        return fallback;
    }
    // SAFETY: a GS_TEXTURE_3D token is a live heap Texture3d.
    get(unsafe { &*voltex.cast::<Texture3d>() })
}
