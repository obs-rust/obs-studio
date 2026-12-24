//! Windows D3D11 NV12 bad-output probe behind `gs_device::HasBadNV12Output`
//! (`libobs-d3d11/d3d11-subsystem.cpp.hpp:322-446`): builds the probe's Y/UV
//! render targets, shaders, planar stage surface and clip-space vertex
//! buffer, draws both planes, unbinds every stage exactly once, stages the
//! Y plane and reads the UV-plane start byte. Errors are caught, logged and
//! never disable NV12, matching the C++ catch arms.

#![allow(
    unsafe_code,
    reason = "the probe drives live D3D11 device state through COM vtables"
)]

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::sync::LazyLock;

use super::d3d11;
use super::dxgi;
use super::exports::{gs_device_t, gs_stagesurf_t, gs_texture_t};
use super::probe_pure::{self as pp, ProbeError, ProbePlane};
use super::shaders as shader_mod;
use super::shaders_pure as pure;
use super::swapchain;
use super::textures::{self, StageSurface, Texture2d};
use super::textures_pure as tp;
use super::vertexbuffer::{self, Failure};

/// `LOG_WARNING` (`libobs/util/base.h:57`).
const LOG_WARNING: i32 = 200;
type BmallocFn = unsafe extern "C" fn(usize) -> *mut c_void;
static BMALLOC: LazyLock<Option<BmallocFn>> = LazyLock::new(|| {
    let symbol = dxgi::core_symbol(c"bmalloc")?;
    // SAFETY: `bmalloc` is `void *bmalloc(size_t)` (`util/bmem.h`), same pointer size.
    Some(unsafe { std::mem::transmute::<*const c_void, BmallocFn>(symbol) })
});

fn bmalloc_fn() -> Option<BmallocFn> {
    *BMALLOC
}

/// Guards one probe texture token in the device live-texture registries so
/// `device_set_render_target` / `flush_output_views` validate it. Removal
/// happens before the owned `Texture2d` box drops, on every path.
///
/// Fields drop in declaration order: `token` unregistration runs before the
/// caller-owned box drops because the caller declares this guard's owner
/// first (see `ProbeResources`).
struct LiveTextureGuard {
    device: *mut gs_device_t,
    token: *mut gs_texture_t,
}

/// RAII owner of the probe's GPU objects in reverse C++ creation order.
/// The unbind guard inside `run_probe` binds `RealOps` instead, so cleanup
/// runs before these fields drop on the success and error paths.
#[allow(dead_code, reason = "owned only to control drop order")]
struct ProbeResources {
    // Unregistration of `y`/`uv` must precede their box drops; these guards
    // are never read directly, they only unregister on drop. Declared first.
    _live_y: LiveTextureGuard,
    _live_uv: LiveTextureGuard,
    _vb_guard: VertBufferGuard,
    _stage: Box<StageSurface>,
    _uv_ps: Box<shader_mod::Shader>,
    _y_ps: Box<shader_mod::Shader>,
    _vs: Box<shader_mod::Shader>,
    _uv: Box<Texture2d>,
    _y: Box<Texture2d>,
}

struct VertBufferGuard {
    token: *mut super::exports::gs_vertbuffer_t,
}

impl Drop for VertBufferGuard {
    fn drop(&mut self) {
        if !self.token.is_null() {
            // SAFETY: the token came from `vertexbuffer::create_checked`
            // and has not been destroyed yet.
            unsafe { vertexbuffer::destroy(self.token) };
            self.token = ptr::null_mut();
        }
    }
}

impl Drop for LiveTextureGuard {
    fn drop(&mut self) {
        if self.token.is_null() {
            return;
        }
        // SAFETY: `device` is the live device that owns the token.
        unsafe {
            let state = d3d11::state(self.device);
            state.live_textures.retain(|&t| t != self.token);
        }
        textures::unregister_live_token(self.token);
        self.token = ptr::null_mut();
    }
}

fn map_create_error<T>(result: Result<T, shader_mod::CreateError>) -> Result<T, ProbeError> {
    match result {
        Ok(v) => Ok(v),
        Err(shader_mod::CreateError::Hr(e)) => Err(ProbeError::Hr(e)),
        Err(shader_mod::CreateError::Const(s)) => Err(ProbeError::Str(s)),
        Err(shader_mod::CreateError::Shader { errors }) => {
            // SAFETY: `errors` is the owned ID3D10Blob from D3DCompile.
            unsafe { dxgi::release(errors) };
            Err(ProbeError::Str(pure::ERR_FAILED_TO_COMPILE_SHADER))
        }
    }
}

struct RealOps {
    device: *mut gs_device_t,
    y_token: *mut gs_texture_t,
    uv_token: *mut gs_texture_t,
    vs_token: *mut super::exports::gs_shader_t,
    y_ps_token: *mut super::exports::gs_shader_t,
    uv_ps_token: *mut super::exports::gs_shader_t,
    // Kept boxed and alive by `ProbeResources`; tokens above are stable
    // pointers into those boxes for the draw sequence.
    vb_token: *mut super::exports::gs_vertbuffer_t,
    stage_token: *mut gs_stagesurf_t,
    mapped_data: *mut u8,
    mapped_linesize: u32,
}

impl RealOps {
    fn token_for(&self, plane: ProbePlane) -> *mut gs_texture_t {
        match plane {
            ProbePlane::Y => self.y_token,
            ProbePlane::Uv => self.uv_token,
        }
    }
    fn ps_for(&self, plane: ProbePlane) -> *mut super::exports::gs_shader_t {
        match plane {
            ProbePlane::Y => self.y_ps_token,
            ProbePlane::Uv => self.uv_ps_token,
        }
    }
}

impl pp::ProbeOps for RealOps {
    fn load_vertex_buffer(&mut self) {
        // SAFETY: `device` and `vb_token` are live probe objects.
        unsafe { vertexbuffer::load(self.device, self.vb_token) };
    }
    fn load_vertex_shader(&mut self) {
        // SAFETY: `device` and `vs_token` are live probe objects.
        unsafe { shader_mod::device_load_vertexshader(self.device, self.vs_token) };
    }
    fn set_trianglestrip_topology(&mut self) {
        // SAFETY: `device` is live; the context slot is live when non-NULL.
        unsafe {
            let state = d3d11::state(self.device);
            if !state.context.is_null() {
                let topology = pure::convert_gs_topology(pure::GS_TRISTRIP);
                shader_mod::ia_set_primitive_topology(state.context, topology);
            }
            state.cur_topology = pure::convert_gs_topology(pure::GS_TRISTRIP);
        }
    }
    fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
        // SAFETY: `device` is live.
        unsafe { textures::device_set_viewport(self.device, x, y, width, height) };
    }
    fn set_cull_mode(&mut self, mode: tp::gs_cull_mode) {
        // SAFETY: `device` is live.
        unsafe { textures::device_set_cull_mode(self.device, mode) };
    }
    fn set_depth_test(&mut self, enable: bool) {
        // SAFETY: `device` is live.
        unsafe { textures::device_enable_depth_test(self.device, enable) };
    }
    fn set_blending(&mut self, enable: bool) {
        // SAFETY: `device` is live.
        unsafe { textures::device_enable_blending(self.device, enable) };
    }
    fn load_vertex_buffer_data(&mut self) {
        // SAFETY: `device` is live; the current VB/VS are probe objects.
        unsafe {
            let state = d3d11::state(self.device);
            shader_mod::load_vertex_buffer_data(state);
        }
    }
    fn bind_render_target(&mut self, plane: ProbePlane) {
        // SAFETY: `device` is live; the token is registered live.
        unsafe {
            swapchain::device_set_render_target(self.device, self.token_for(plane), ptr::null_mut())
        };
    }
    fn load_pixel_shader(&mut self, plane: ProbePlane) {
        // SAFETY: `device` and the PS token are live probe objects.
        unsafe { shader_mod::device_load_pixelshader(self.device, self.ps_for(plane)) };
    }
    fn update_blend_state(&mut self) -> Result<(), ProbeError> {
        // SAFETY: `device` is live.
        unsafe { shader_mod::update_blend_state(d3d11::state(self.device)).map_err(ProbeError::Hr) }
    }
    fn update_raster_state(&mut self) -> Result<(), ProbeError> {
        // SAFETY: `device` is live.
        unsafe {
            shader_mod::update_raster_state(d3d11::state(self.device)).map_err(ProbeError::Hr)
        }
    }
    fn update_zstencil_state(&mut self) -> Result<(), ProbeError> {
        // SAFETY: `device` is live.
        unsafe {
            shader_mod::update_zstencil_state(d3d11::state(self.device)).map_err(ProbeError::Hr)
        }
    }
    fn flush_output_views(&mut self) {
        // SAFETY: `device` is live.
        unsafe { textures::flush_output_views(d3d11::state(self.device)) };
    }
    fn flush_vertex_shader(&mut self) {
        // SAFETY: `device` is live.
        unsafe { shader_mod::flush_vertex_shader(d3d11::state(self.device)) };
    }
    fn flush_pixel_shader(&mut self) {
        // SAFETY: `device` is live.
        unsafe { shader_mod::flush_pixel_shader(d3d11::state(self.device)) };
    }
    fn flush_samplers(&mut self) {
        // SAFETY: `device` is live.
        unsafe { shader_mod::flush_samplers(d3d11::state(self.device)) };
    }
    fn draw(&mut self, vertex_count: u32, start_vertex: u32) {
        // SAFETY: `device` is live; the context is live when non-NULL.
        unsafe {
            let context = d3d11::state(self.device).context;
            if !context.is_null() {
                shader_mod::draw(context, vertex_count, start_vertex);
            }
        }
    }
    fn unload_pixel_shader(&mut self) {
        // SAFETY: `device` is live.
        unsafe { shader_mod::device_load_pixelshader(self.device, ptr::null_mut()) };
    }
    fn unload_vertex_shader(&mut self) {
        // SAFETY: `device` is live.
        unsafe { shader_mod::device_load_vertexshader(self.device, ptr::null_mut()) };
    }
    fn unload_vertex_buffer(&mut self) {
        // SAFETY: `device` is live.
        unsafe { vertexbuffer::load(self.device, ptr::null_mut()) };
    }
    fn reset_vertex_buffer_cache(&mut self) {
        // SAFETY: `device` is live; the context slot is live when non-NULL.
        unsafe {
            let state = d3d11::state(self.device);
            state.last_vertex_buffer = ptr::null_mut();
            state.last_vertex_shader = ptr::null_mut();
            if !state.context.is_null() {
                let null_buffer: *mut c_void = ptr::null_mut();
                let zero: u32 = 0;
                shader_mod::ia_set_vertex_buffers(state.context, 0, 1, &null_buffer, &zero, &zero);
            }
            state.cur_topology = 0;
        }
    }
    fn unbind_render_target(&mut self) {
        // SAFETY: `device` is live.
        unsafe {
            swapchain::device_set_render_target(self.device, ptr::null_mut(), ptr::null_mut())
        };
    }
    fn stage_y(&mut self) {
        // SAFETY: `device`, the stage surface and Y token are live.
        unsafe { textures::device_stage_texture(self.device, self.stage_token, self.y_token) };
    }
    fn map_stage(&mut self) -> Option<u32> {
        let mut data: *mut u8 = ptr::null_mut();
        let mut linesize: u32 = 0;
        // SAFETY: `stage_token` is a live heap StageSurface; out pointers valid.
        let ok =
            unsafe { textures::gs_stagesurface_map(self.stage_token, &mut data, &mut linesize) };
        if ok {
            self.mapped_data = data;
            self.mapped_linesize = linesize;
            Some(linesize)
        } else {
            None
        }
    }
    fn read_stage_byte(&mut self, offset: usize) -> u8 {
        // SAFETY: `map_stage` succeeded; `mapped_data` is valid for
        // `offset` bytes (linesize * NV12_CY within the 128x128 staging
        // surface pitch).
        unsafe { self.mapped_data.add(offset).read() }
    }
    fn unmap_stage(&mut self) {
        // SAFETY: `stage_token` is live and currently mapped.
        unsafe { textures::gs_stagesurface_unmap(self.stage_token) };
        self.mapped_data = ptr::null_mut();
        self.mapped_linesize = 0;
    }
}

/// Allocates the probe's `gs_vb_data` with libobs's `bmalloc` and copies the
/// clip-space points, mirroring `gs_vbdata_create` + `bmemdup`.
///
/// # Safety
/// `bmalloc` must be resolvable from the loaded core; failure returns a
/// string error (C would abort inside `bmalloc`).
unsafe fn create_probe_vb_data() -> Result<*mut crate::boot_path_pure::gs_vb_data, ProbeError> {
    let Some(bmalloc) = bmalloc_fn() else {
        return Err(ProbeError::Str(c"bmalloc is not available"));
    };
    // SAFETY: `bmalloc` takes a byte size and returns a writable block.
    let raw = unsafe { bmalloc(size_of::<crate::boot_path_pure::gs_vb_data>()) };
    if raw.is_null() {
        return Err(ProbeError::Str(
            c"Failed to allocate probe vertex buffer data",
        ));
    }
    let vbd = raw.cast::<crate::boot_path_pure::gs_vb_data>();
    // SAFETY: the block was just allocated for exactly this struct.
    unsafe {
        ptr::write_bytes(vbd, 0, 1);
        (*vbd).num = 4;
    }
    let points_bytes = pp::NV12_CLIP_POINTS.len() * size_of::<[f32; 4]>();
    // SAFETY: `bmalloc` takes a byte size and returns a writable block.
    let points_raw = unsafe { bmalloc(points_bytes) };
    if points_raw.is_null() {
        if let Some(bfree) = vertexbuffer::bfree_fn() {
            // SAFETY: `raw` came from `bmalloc` above.
            unsafe { bfree(raw) };
        }
        return Err(ProbeError::Str(
            c"Failed to allocate probe vertex buffer data",
        ));
    }
    // SAFETY: `points_raw` holds `points_bytes` writable bytes; the points
    // are `Copy` f32 arrays.
    unsafe {
        ptr::copy_nonoverlapping(
            pp::NV12_CLIP_POINTS.as_ptr().cast::<u8>(),
            points_raw.cast::<u8>(),
            points_bytes,
        );
        (*vbd).points = points_raw;
    }
    Ok(vbd)
}

fn log_probe_error(error: &ProbeError, removed_reason: i32) {
    let Some(blog) = dxgi::blog() else {
        return;
    };
    let kind = pp::error_log_kind(error, removed_reason);
    // SAFETY: static formats; each arm passes exactly the varargs its format
    // expects (`%s` is a NUL-terminated C string, `%08lX` a u32).
    unsafe {
        match error {
            ProbeError::Hr(e) if pp::is_device_removed_reason(removed_reason) => {
                blog(
                    LOG_WARNING,
                    kind.format().as_ptr(),
                    e.message.as_ptr(),
                    e.hr as u32,
                    removed_reason as u32,
                );
            }
            ProbeError::Hr(e) => {
                blog(
                    LOG_WARNING,
                    kind.format().as_ptr(),
                    e.message.as_ptr(),
                    e.hr as u32,
                );
            }
            ProbeError::Str(s) if pp::is_device_removed_reason(removed_reason) => {
                blog(
                    LOG_WARNING,
                    kind.format().as_ptr(),
                    s.as_ptr(),
                    removed_reason as u32,
                );
            }
            ProbeError::Str(s) => {
                blog(LOG_WARNING, kind.format().as_ptr(), s.as_ptr());
            }
        }
    }
}

/// Runs the probe and maps its outcome. Never panics across the caller:
/// creation errors become `ProbeError`, and the unbind guard in
/// `pp::run_probe` runs before any owned resource drops.
///
/// # Safety
/// `device` is a live `device_create` handle whose `DeviceState` is fully
/// initialized (the probe runs inside `create` after the box exists).
unsafe fn run_has_bad_nv12_output(device: *mut gs_device_t) -> Result<bool, ProbeError> {
    // SAFETY: per the contract above.
    unsafe {
        let flags = pp::NV12_TEXTURE_FLAGS;
        let y = textures::Texture2d::create(
            device,
            pp::NV12_CX,
            pp::NV12_CY,
            tp::GS_R8,
            1,
            ptr::null(),
            flags,
            tp::GS_TEXTURE_2D,
            false,
            true,
        )
        .map_err(ProbeError::Hr)?;
        let uv = textures::Texture2d::from_chroma(device, y.resource(), flags)
            .map_err(ProbeError::Hr)?;
        let vs = map_create_error(shader_mod::create_shader(
            device,
            pure::GS_SHADER_VERTEX,
            pp::SHADER_NV12_VS.as_ptr(),
            c"".as_ptr(),
        ))?;
        let y_ps = map_create_error(shader_mod::create_shader(
            device,
            pure::GS_SHADER_PIXEL,
            pp::SHADER_NV12_Y_PS.as_ptr(),
            c"".as_ptr(),
        ))?;
        let uv_ps = map_create_error(shader_mod::create_shader(
            device,
            pure::GS_SHADER_PIXEL,
            pp::SHADER_NV12_UV_PS.as_ptr(),
            c"".as_ptr(),
        ))?;
        let stage = StageSurface::create_planar(device, pp::NV12_CX, pp::NV12_CY, false)
            .map_err(ProbeError::Hr)?;

        let vbd = create_probe_vb_data()?;
        let vb_token = match vertexbuffer::create_checked(device, vbd, 0) {
            Ok(token) => token,
            Err(Failure::Message(s)) => return Err(ProbeError::Str(s)),
            Err(Failure::Hr(s, hr)) => {
                return Err(ProbeError::Hr(super::swapchain_pure::HRError::new(s, hr)));
            }
        };

        // Stable stack-style tokens (C stack objects): the boxes live in
        // `resources` until after `run_probe` returns, and the VB guard
        // unregisters/destroys the checked VB on drop.
        let y_token = &*y as *const Texture2d as *mut gs_texture_t;
        let uv_token = &*uv as *const Texture2d as *mut gs_texture_t;
        let vs_token = &*vs as *const shader_mod::Shader as *mut super::exports::gs_shader_t;
        let y_ps_token = &*y_ps as *const shader_mod::Shader as *mut super::exports::gs_shader_t;
        let uv_ps_token = &*uv_ps as *const shader_mod::Shader as *mut super::exports::gs_shader_t;
        let stage_token = &*stage as *const StageSurface as *mut gs_stagesurf_t;

        // SAFETY: `device` is live; scope the state borrow.
        {
            let state = d3d11::state(device);
            for token in [y_token, uv_token] {
                state.live_textures.push(token);
                textures::register_live_token(token);
            }
        }

        let mut ops = RealOps {
            device,
            y_token,
            uv_token,
            vs_token,
            y_ps_token,
            uv_ps_token,
            vb_token,
            stage_token,
            mapped_data: ptr::null_mut(),
            mapped_linesize: 0,
        };

        // `resources` drops in field order after `run_probe` returns:
        // live guards unregister, VB guard destroys, then GPU boxes drop.
        // No gs_*_destroy / registry unregister for stack-style objects:
        // dropping the boxes releases their COM references directly.
        let resources = ProbeResources {
            _live_y: LiveTextureGuard {
                device,
                token: y_token,
            },
            _live_uv: LiveTextureGuard {
                device,
                token: uv_token,
            },
            _vb_guard: VertBufferGuard { token: vb_token },
            _stage: stage,
            _uv_ps: uv_ps,
            _y_ps: y_ps,
            _vs: vs,
            _uv: uv,
            _y: y,
        };
        let _ = &resources;

        pp::run_probe(&mut ops)
    }
}

fn removed_reason(device: *mut gs_device_t) -> i32 {
    if device.is_null() {
        return 0;
    }
    // SAFETY: `device` is a live handle per the probe contract.
    let d3d_device = unsafe { d3d11::state(device).device };
    if d3d_device.is_null() {
        return 0;
    }
    // SAFETY: `d3d_device` is a live ID3D11Device.
    unsafe { swapchain::get_device_removed_reason(d3d_device) }
}

/// `gs_device::HasBadNV12Output` (`d3d11-subsystem.cpp.hpp:322-446`): a real
/// draw/readback probe, not a feature bit. Returns true only when the
/// staged UV-plane byte is zero; every error logs the exact catch format
/// and returns false (errors never disable NV12).
///
/// # Safety
/// `device` is a live `device_create` handle with initialized state.
pub(crate) unsafe fn has_bad_nv12_output(device: *mut gs_device_t) -> bool {
    // SAFETY: per the contract above.
    match unsafe { run_has_bad_nv12_output(device) } {
        Ok(true) => {
            if let Some(blog) = dxgi::blog() {
                // SAFETY: static format without conversions.
                unsafe { blog(LOG_WARNING, pp::LOG_BAD_NV12.as_ptr()) };
            }
            true
        }
        Ok(false) => false,
        Err(error) => {
            let reason = removed_reason(device);
            log_probe_error(&error, reason);
            false
        }
    }
}
