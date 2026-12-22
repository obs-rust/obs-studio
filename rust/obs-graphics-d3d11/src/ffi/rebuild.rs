//! The Windows D3D11 device-loss rebuild behind `device_present`: C's
//! `gs_device::RebuildDevice` (`libobs-d3d11/d3d11-rebuild.cpp.hpp:420-613`).
//!
//! The release and rebuild passes walk the object registry newest-first
//! (C's intrusive list order), dispatch each entry to its subsystem's
//! `Release`/`Rebuild`, then recreate the DXGI factory, adapter, D3D11 device
//! and immediate context, reset the cached pipeline state and recreate the
//! cached depth-stencil, rasterizer and blend states. Every failure logs
//! C's `bcrash` line and marks the device so later rebuild attempts return
//! immediately (the C backend would have aborted the host).

use std::ffi::{CStr, c_void};

use super::d3d11::{
    self, D3D_DRIVER_TYPE_UNKNOWN, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
    D3D11CreateDevice, DeviceState, FEATURE_LEVEL_10_0, FEATURE_LEVEL_10_1, FEATURE_LEVEL_11_0,
    SLOT_CLEAR_STATE,
};
use super::dxgi;
use super::exports::gs_device_t;
use super::rebuild_pure::{self as rb, ObjKind};
use super::swapchain;
use super::swapchain_pure::HRError;
use super::textures_pure::GS_MAX_TEXTURES;
use super::{shaders, textures, timers, vertexbuffer, voltexture};

/// `ID3D11DeviceContext::Flush` (`d3d11.h`): the slot after `ClearState`.
const SLOT_FLUSH: usize = 111;

/// `rebuildFeatureLevels` (`d3d11-rebuild.cpp.hpp:416-420`): the same levels
/// `device_create` passes, in C's order.
const FEATURE_LEVELS: [i32; 3] = [FEATURE_LEVEL_11_0, FEATURE_LEVEL_10_1, FEATURE_LEVEL_10_0];

/// `Failed to enumerate DXGIAdapter` as an `HRError` message
/// (`d3d11-subsystem.cpp.hpp:272-278`): `InitAdapter` throws
/// `UnsupportedHWError`, which the rebuild's `catch (const char *)` would
/// report; the port carries it as an `HRError`.
const ERR_ENUM_ADAPTER: &CStr = c"Failed to enumerate DXGIAdapter";

/// Logs C's `bcrash` line for a failed rebuild, latches the failure and
/// resets the device state so the torn-down device is inert.
///
/// The release pass has already released every registered object's COM
/// references and NULLed the context/device/adapter/factory, so the raw
/// pointers the reset clears (`cur_render_target`, `cur_samplers`,
/// `pipeline_state`, the cached-state fields and the dirty masks) would
/// otherwise name released objects or a NULL device on the next export
/// call. `reset_state` only stores NULLs and defaults, so it cannot
/// resurrect a released pointer.
///
/// # Safety
/// `device` is a live `device_create` handle.
unsafe fn fail(device: *mut gs_device_t, error: &HRError) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: the format is the static `%s (%08lX)` rebuild line and
        // the arguments are the error's message and HRESULT.
        unsafe {
            blog(
                d3d11::LOG_ERROR,
                rb::LOG_REBUILD_FAILED_HR.as_ptr(),
                error.message.as_ptr(),
                error.hr as u32,
            );
        }
    }
    // SAFETY: device is live; the borrow ends before the caller returns.
    unsafe {
        let state = d3d11::state(device);
        state.rebuild_failed = true;
        reset_state(state);
    }
}

/// Releases every COM reference one registered object owns, keeping the
/// heap object alive for the rebuild pass.
fn release_entry(entry: &rb::ObjEntry) {
    // SAFETY: registry entries are live objects of their recorded kind.
    unsafe {
        match entry.kind {
            ObjKind::VertexBuffer => vertexbuffer::release_token(entry.ptr.cast()),
            ObjKind::IndexBuffer => shaders::release_indexbuffer_token(entry.ptr.cast()),
            ObjKind::Texture2d => textures::release_texture_token(entry.ptr.cast()),
            ObjKind::ZStencil => swapchain::release_zstencil_token(entry.ptr.cast()),
            ObjKind::StageSurface => textures::release_stage_surface_token(entry.ptr.cast()),
            ObjKind::SamplerState => (*(entry.ptr.cast::<textures::SamplerState>())).release(),
            ObjKind::VertexShader | ObjKind::PixelShader => {
                shaders::release_shader_token(entry.ptr.cast())
            }
            ObjKind::SwapChain => swapchain::release_swapchain_token(entry.ptr.cast()),
            ObjKind::Timer => (*(entry.ptr.cast::<timers::Timer>())).release(),
            ObjKind::TimerRange => (*(entry.ptr.cast::<timers::TimerRange>())).release(),
            ObjKind::Texture3d => voltexture::release_token(entry.ptr.cast()),
            ObjKind::Duplicator => super::duplicator::release_token(entry.ptr.cast()),
        }
    }
}

/// Recreates one registered object on the rebuilt device.
///
/// # Safety
/// `d3d_device` is the live `ID3D11Device` of the rebuilt device.
unsafe fn rebuild_entry(entry: &rb::ObjEntry, d3d_device: *mut c_void) -> Result<(), HRError> {
    // SAFETY: registry entries are live objects of their recorded kind and
    // `d3d_device` is the live rebuilt device.
    unsafe {
        match entry.kind {
            ObjKind::VertexBuffer => vertexbuffer::rebuild_token(entry.ptr.cast(), d3d_device),
            ObjKind::IndexBuffer => {
                shaders::rebuild_indexbuffer_token(entry.ptr.cast(), d3d_device)
            }
            ObjKind::Texture2d => textures::rebuild_texture_token(entry.ptr.cast(), d3d_device),
            ObjKind::ZStencil => swapchain::rebuild_zstencil_token(entry.ptr.cast(), d3d_device),
            ObjKind::StageSurface => {
                textures::rebuild_stage_surface_token(entry.ptr.cast(), d3d_device)
            }
            ObjKind::SamplerState => {
                (*(entry.ptr.cast::<textures::SamplerState>())).rebuild(d3d_device)
            }
            ObjKind::VertexShader | ObjKind::PixelShader => {
                shaders::rebuild_shader_token(entry.ptr.cast(), d3d_device)
            }
            ObjKind::SwapChain => swapchain::rebuild_swapchain_token(entry.ptr.cast()),
            ObjKind::Timer => (*(entry.ptr.cast::<timers::Timer>())).rebuild(d3d_device),
            ObjKind::TimerRange => (*(entry.ptr.cast::<timers::TimerRange>())).rebuild(d3d_device),
            ObjKind::Texture3d => voltexture::rebuild_token(entry.ptr.cast(), d3d_device),
            ObjKind::Duplicator => super::duplicator::rebuild_token(entry.ptr.cast(), d3d_device),
        }
    }
}

/// Applies C's post-rebuild state reset (`d3d11-rebuild.cpp.hpp:572-591`).
fn reset_state(state: &mut DeviceState) {
    let plan = rb::reset_plan();
    if plan.clear_render_target {
        state.core.cur_render_target = std::ptr::null_mut();
    }
    if plan.clear_zstencil {
        state.core.cur_zstencil_buffer = std::ptr::null_mut();
    }
    state.core.cur_render_side = plan.render_side;
    if plan.clear_textures {
        state.core.cur_textures = [std::ptr::null_mut(); GS_MAX_TEXTURES];
    }
    if plan.clear_samplers {
        state.cur_samplers = [std::ptr::null_mut(); GS_MAX_TEXTURES];
    }
    if plan.clear_bindings {
        state.cur_vertex_buffer = std::ptr::null_mut();
        state.cur_index_buffer = std::ptr::null_mut();
        state.cur_vertex_shader = std::ptr::null_mut();
        state.cur_pixel_shader = std::ptr::null_mut();
    }
    if plan.clear_last_bindings {
        state.last_vertex_buffer = std::ptr::null_mut();
        state.last_vertex_shader = std::ptr::null_mut();
    }
    if plan.reset_pipeline_state {
        state.core.pipeline_state.reset();
    }
    if plan.clear_swap_chain {
        state.core.cur_swap_chain = std::ptr::null_mut();
        state.core.swap_target = std::ptr::null_mut();
        state.core.swap_zs = std::ptr::null_mut();
    }
    state.cur_topology = plan.topology;
    if plan.mark_states_changed {
        state.zstencil_state_changed = true;
        state.raster_state_changed = true;
        state.blend_state_changed = true;
    }
    if plan.clear_state_objects {
        state.cur_depth_stencil_state = std::ptr::null_mut();
        state.cur_raster_state = std::ptr::null_mut();
        state.cur_blend_state = std::ptr::null_mut();
    }
}

/// C's `InitFactory` + `InitAdapter(adpIdx)` + `InitDevice`
/// (`d3d11-rebuild.cpp.hpp:495-520`): recreate the factory, the adapter at
/// the recorded index and the D3D11 device, storing each on success.
///
/// # Safety
/// `device` is a live `device_create` handle whose factory/adapter/device/
/// context the release pass already released and NULLed.
unsafe fn recreate_device(device: *mut gs_device_t) -> Result<*mut c_void, HRError> {
    // SAFETY: device is live; the factory creation failure is an HRError.
    unsafe { swapchain::init_factory(d3d11::state(device)) }?;
    // SAFETY: device is live; scope the adapter index read.
    let adapter_idx = unsafe { d3d11::state(device).adapter_idx };
    // SAFETY: the factory is live; slot 12 is EnumAdapters1.
    let adapter = unsafe {
        let factory = d3d11::state(device).factory;
        let enumerate: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            swapchain::com_method(factory, dxgi::SLOT_ENUM_ADAPTERS1);
        let mut out: *mut c_void = std::ptr::null_mut();
        let hr = enumerate(factory, adapter_idx, &mut out);
        if hr < 0 || out.is_null() {
            if !out.is_null() {
                dxgi::release(out);
            }
            return Err(HRError::new(ERR_ENUM_ADAPTER, hr));
        }
        out
    };
    // SAFETY: device is live; scope the adapter store.
    unsafe { d3d11::state(device).adapter = adapter };

    let mut d3d_device: *mut c_void = std::ptr::null_mut();
    let mut context: *mut c_void = std::ptr::null_mut();
    // SAFETY: the adapter is live, the feature levels are static and the
    // out-params are valid; on success we own both references.
    let hr = unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            std::ptr::null_mut(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            FEATURE_LEVELS.as_ptr(),
            FEATURE_LEVELS.len() as u32,
            D3D11_SDK_VERSION,
            &mut d3d_device,
            std::ptr::null_mut(),
            &mut context,
        )
    };
    if hr < 0 || d3d_device.is_null() || context.is_null() {
        if !d3d_device.is_null() {
            // SAFETY: release an out reference set on failure.
            unsafe { dxgi::release(d3d_device) };
        }
        if !context.is_null() {
            // SAFETY: release an out reference set on failure.
            unsafe { dxgi::release(context) };
        }
        return Err(HRError::new(rb::ERR_CREATE_DEVICE, hr));
    }
    // SAFETY: device is live; scope the device/context store.
    unsafe {
        let state = d3d11::state(device);
        state.device = d3d_device;
        state.context = context;
    }
    Ok(d3d_device)
}

/// C's `gs_device::RebuildDevice` (`d3d11-rebuild.cpp.hpp:422-613`): release
/// every registered object and cached state, drop the context/device/adapter/
/// factory, recreate them, rebuild the objects and the cached states, then
/// reset the pipeline state. A failure logs C's `bcrash` line, marks the
/// device so later attempts return immediately and resets the state so the
/// torn-down device is inert.
///
/// # Safety
/// `device` is a live `device_create` handle.
pub(crate) unsafe fn rebuild_device(device: *mut gs_device_t) {
    if device.is_null() {
        return;
    }
    // SAFETY: device is live; every state borrow below is scoped to one step
    // because the release/rebuild calls re-enter `d3d11::state(device)` for
    // the same handle.
    if unsafe { d3d11::state(device) }.rebuild_failed {
        return;
    }
    if let Some(blog) = dxgi::blog() {
        // SAFETY: a static format string with no arguments.
        unsafe { blog(dxgi::LOG_WARNING, rb::LOG_REBUILDING.as_ptr()) };
    }

    // C walks the intrusive list newest-first for both passes; the registry
    // is unchanged by the passes, so one snapshot serves both.
    // SAFETY: device is live; snapshot the callbacks because a release
    // callback may unregister itself.
    let loss_callbacks = unsafe { d3d11::state(device) }.loss_callbacks.snapshot();
    for callback in loss_callbacks {
        if let Some(release) = callback.device_loss_release {
            // SAFETY: the callback and data are the ones registered on this
            // device.
            unsafe { release(callback.data) };
        }
    }
    // SAFETY: device is live; scope the snapshot read.
    let snapshot: Vec<rb::ObjEntry> = unsafe { d3d11::state(device) }
        .objects
        .iter_rev()
        .copied()
        .collect();
    for entry in &snapshot {
        release_entry(entry);
    }
    // SAFETY: device is live; scope the cached-state release.
    unsafe { shaders::release_cached_states(d3d11::state(device)) };

    // C's ClearState + Flush (`:493-494`).
    // SAFETY: the context is NULL or a live ID3D11DeviceContext with slots
    // 110 and 111.
    unsafe {
        let context = d3d11::state(device).context;
        if !context.is_null() {
            let clear_state: unsafe extern "system" fn(*mut c_void) =
                swapchain::com_method(context, SLOT_CLEAR_STATE);
            clear_state(context);
            let flush: unsafe extern "system" fn(*mut c_void) =
                swapchain::com_method(context, SLOT_FLUSH);
            flush(context);
        }
    }
    // ComPtr::Clear() of context, device, adapter, factory.
    // SAFETY: device is live and each non-NULL field owns one COM reference.
    unsafe {
        let state = d3d11::state(device);
        for object in [state.context, state.device, state.adapter] {
            if !object.is_null() {
                dxgi::release(object);
            }
        }
        state.context = std::ptr::null_mut();
        state.device = std::ptr::null_mut();
        state.adapter = std::ptr::null_mut();
        if !state.factory.is_null() {
            dxgi::release(state.factory);
        }
        state.factory = std::ptr::null_mut();
    }

    // InitFactory + InitAdapter(adpIdx) + InitDevice (`:495-520`).
    // SAFETY: device is live and its COM fields were just cleared.
    let d3d_device = match unsafe { recreate_device(device) } {
        Ok(d3d_device) => d3d_device,
        Err(error) => {
            // SAFETY: device is live.
            unsafe { fail(device, &error) };
            return;
        }
    };

    for entry in &snapshot {
        if entry.kind == ObjKind::Texture2d {
            // SAFETY: device is live; the registry check does not dereference
            // the token, whose entry may outlive a texture destroyed after
            // the snapshot was taken (e.g. by a release callback).
            let still_live = unsafe { d3d11::state(device) }
                .live_textures
                .iter()
                .any(|token| token.cast::<c_void>() == entry.ptr);
            if !still_live {
                continue;
            }
        }
        // SAFETY: the rebuilt device is live and every entry is still a live
        // object of its recorded kind.
        if let Err(error) = unsafe { rebuild_entry(entry, d3d_device) } {
            // SAFETY: device is live.
            unsafe { fail(device, &error) };
            return;
        }
    }

    // SAFETY: device is live; scope the state reset.
    unsafe { reset_state(d3d11::state(device)) };

    // SAFETY: the rebuilt device is live; the cached state lists keep their
    // keys.
    if let Err(error) = unsafe { shaders::rebuild_cached_states(d3d11::state(device)) } {
        // SAFETY: device is live.
        unsafe { fail(device, &error) };
        return;
    }
    // SAFETY: device is live; snapshot the callbacks because a rebuild
    // callback may unregister itself.
    let loss_callbacks = unsafe { d3d11::state(device) }.loss_callbacks.snapshot();
    for callback in loss_callbacks {
        if let Some(rebuild) = callback.device_loss_rebuild {
            // SAFETY: the callback and data are the ones registered on this
            // device; the first argument is the new ID3D11Device as in C.
            unsafe { rebuild(d3d_device, callback.data) };
        }
    }
}
