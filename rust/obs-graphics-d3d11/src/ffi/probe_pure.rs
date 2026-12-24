//! Device-free helpers for `gs_device::HasBadNV12Output`
//! (`libobs-d3d11/d3d11-subsystem.cpp.hpp:288-446`): the probe's clip-space
//! points and verbatim HLSL sources, the direct-draw shader flush order
//! (`d3d11-direct-draw.hpp:32-120`), the run-once unbind guard and cleanup
//! order, the `GetDeviceRemovedReason` predicate, the bad-output byte test,
//! the error log formats and a device-free driver of the probe sequence.
//!
//! Shared by `probe.rs` and the Tier 1 tests.

use std::ffi::CStr;

use super::extras_pure;
use super::swapchain_pure::HRError;
use super::textures_pure::{GS_NEITHER, gs_cull_mode};

/// The probe's planar staging surface and Y texture dimensions
/// (`NV12_CX` / `NV12_CY`, `d3d11-subsystem.cpp.hpp:322-330`).
pub const NV12_CX: u32 = 128;
pub const NV12_CY: u32 = 128;
/// The UV texture dimensions: `NV12_CX / 2`, `NV12_CY / 2`.
pub const NV12_UV_CX: u32 = NV12_CX / 2;
pub const NV12_UV_CY: u32 = NV12_CY / 2;
/// `context->Draw(4, 0)` (`d3d11-subsystem.cpp.hpp:373-376`).
pub const NV12_VERTEX_COUNT: u32 = 4;

/// The flags both probe textures pass (`GS_RENDER_TARGET | GS_SHARED_KM_TEX`,
/// `d3d11-subsystem.cpp.hpp:326-327`).
pub const NV12_TEXTURE_FLAGS: u32 = extras_pure::GS_RENDER_TARGET | extras_pure::GS_SHARED_KM_TEX;

/// The four clip-space points as `vec3`s in memory order (`vec3_set` stores
/// `_mm_set_ps(0.0f, z, y, x)`, `libobs/graphics/vec3.h:49-52`):
/// `points[i].m = { x, y, z, w }` with `w = 0`.
pub const NV12_CLIP_POINTS: [[f32; 4]; 4] = [
    [-1.0, -1.0, 0.0, 0.0],
    [-1.0, 1.0, 0.0, 0.0],
    [1.0, -1.0, 0.0, 0.0],
    [1.0, 1.0, 0.0, 0.0],
];

/// `#define VERT_IN_OUT` (`d3d11-subsystem.cpp.hpp:290-294`), after C line
/// splicing (including the literal tab before `float4` and trailing space).
pub const SHADER_VERT_IN_OUT: &CStr = c"struct VertInOut { \tfloat4 pos : POSITION; }; ";
/// `#define NV12_Y_PS` (`d3d11-subsystem.cpp.hpp:296-302`):
/// `VERT_IN_OUT` concatenated with its body.
pub const SHADER_NV12_Y_PS: &CStr =
    c"struct VertInOut { \tfloat4 pos : POSITION; }; float main(VertInOut vert_in) : TARGET { \treturn 1.0; }";
/// `#define NV12_UV_PS` (`d3d11-subsystem.cpp.hpp:304-310`):
/// `VERT_IN_OUT` concatenated with its body.
pub const SHADER_NV12_UV_PS: &CStr =
    c"struct VertInOut { \tfloat4 pos : POSITION; }; float2 main(VertInOut vert_in) : TARGET { \treturn float2(1.0, 1.0); }";
/// `#define NV12_VS` (`d3d11-subsystem.cpp.hpp:312-320`):
/// `VERT_IN_OUT` concatenated with its body (including the trailing space
/// after the closing brace).
pub const SHADER_NV12_VS: &CStr =
    c"struct VertInOut { \tfloat4 pos : POSITION; }; VertInOut main(VertInOut vert_in) { \tVertInOut vert_out; \tvert_out.pos = float4(vert_in.pos.xyz, 1.0); \treturn vert_out; } ";

/// `const char *` thrown by the probe when the staging surface cannot be
/// mapped (`d3d11-subsystem.cpp.hpp:420`).
pub const ERR_COULD_NOT_MAP_SURFACE: &CStr = c"Could not map surface";

/// The bad-driver warning (`d3d11-subsystem.cpp.hpp:424-425`), two spaces
/// after the exclamation mark; pinned to `extras_pure::LOG_BAD_NV12`.
pub const LOG_BAD_NV12: &CStr = extras_pure::LOG_BAD_NV12;

/// `HasBadNV12Output`'s `HRError` catch format without a removed reason
/// (`d3d11-subsystem.cpp.hpp:435`).
pub const LOG_HAS_BAD_NV12_HR: &CStr = c"HasBadNV12Output failed: %s (%08lX)";
/// `HasBadNV12Output`'s `HRError` catch format with a removed reason
/// (`d3d11-subsystem.cpp.hpp:432-433`).
pub const LOG_HAS_BAD_NV12_HR_REMOVED: &CStr =
    c"HasBadNV12Output failed: %s (%08lX, Device Removed Reason: %08lX)";
/// `HasBadNV12Output`'s `const char *` catch format without a removed reason
/// (`d3d11-subsystem.cpp.hpp:439`).
pub const LOG_HAS_BAD_NV12_STR: &CStr = c"HasBadNV12Output failed: %s";
/// `HasBadNV12Output`'s `const char *` catch format with a removed reason
/// (`d3d11-subsystem.cpp.hpp:437`).
pub const LOG_HAS_BAD_NV12_STR_REMOVED: &CStr =
    c"HasBadNV12Output failed: %s (Device Removed Reason: %08lX)";

/// What `HasBadNV12Output` catches: an `HRError` or a C string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeError {
    Hr(HRError),
    Str(&'static CStr),
}

/// The four catch-log shapes (`d3d11-subsystem.cpp.hpp:429-441`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorLogKind {
    Hr,
    HrWithRemovedReason,
    Str,
    StrWithRemovedReason,
}

impl ErrorLogKind {
    /// The `blog` format string C passes for this catch arm.
    pub fn format(self) -> &'static CStr {
        match self {
            Self::Hr => LOG_HAS_BAD_NV12_HR,
            Self::HrWithRemovedReason => LOG_HAS_BAD_NV12_HR_REMOVED,
            Self::Str => LOG_HAS_BAD_NV12_STR,
            Self::StrWithRemovedReason => LOG_HAS_BAD_NV12_STR_REMOVED,
        }
    }
}

/// `obs_d3d11::IsDeviceRemovedReason` (`d3d11-direct-draw.hpp:120`): true
/// for any non-`S_OK` reason.
pub fn is_device_removed_reason(hr: i32) -> bool {
    hr != 0
}

/// Selects the catch-log arm for `error` and the device-removed reason
/// `GetDeviceRemovedReason()` returned (`S_OK` or the failed HRESULT).
pub fn error_log_kind(error: &ProbeError, removed_reason: i32) -> ErrorLogKind {
    match error {
        ProbeError::Hr(_) if is_device_removed_reason(removed_reason) => {
            ErrorLogKind::HrWithRemovedReason
        }
        ProbeError::Hr(_) => ErrorLogKind::Hr,
        ProbeError::Str(_) if is_device_removed_reason(removed_reason) => {
            ErrorLogKind::StrWithRemovedReason
        }
        ProbeError::Str(_) => ErrorLogKind::Str,
    }
}

/// Renders the exact warning `blog` writes for `error` and `removed_reason`
/// (`d3d11-subsystem.cpp.hpp:432-440`), with `%08lX` formatted as uppercase
/// eight-digit hex of the 32-bit value.
pub fn error_log_message(error: &ProbeError, removed_reason: i32) -> String {
    match error {
        ProbeError::Hr(e) if is_device_removed_reason(removed_reason) => format!(
            "HasBadNV12Output failed: {} ({:08X}, Device Removed Reason: {:08X})",
            e.message.to_string_lossy(),
            e.hr as u32,
            removed_reason as u32
        ),
        ProbeError::Hr(e) => format!(
            "HasBadNV12Output failed: {} ({:08X})",
            e.message.to_string_lossy(),
            e.hr as u32
        ),
        ProbeError::Str(s) if is_device_removed_reason(removed_reason) => format!(
            "HasBadNV12Output failed: {} (Device Removed Reason: {:08X})",
            s.to_string_lossy(),
            removed_reason as u32
        ),
        ProbeError::Str(s) => {
            format!("HasBadNV12Output failed: {}", s.to_string_lossy())
        }
    }
}

/// `data[linesize * NV12_CY]`'s index (`d3d11-subsystem.cpp.hpp:417`): the
/// C `uint32_t` product widened for indexing.
pub fn nv12_probe_offset(linesize: u32) -> usize {
    linesize.wrapping_mul(NV12_CY) as usize
}

/// The bad-driver predicate: the staged byte at the UV-plane start is zero
/// (`data[linesize * NV12_CY] == 0`, `d3d11-subsystem.cpp.hpp:417`).
pub fn is_bad_nv12_byte(byte: u8) -> bool {
    byte == 0
}

/// `obs_d3d11::FlushThenDraw` (`d3d11-direct-draw.hpp:32-38`): flush the
/// vertex shader, pixel shader and samplers in that order, then draw.
pub fn flush_then_draw<T: ?Sized, Fv, Fp, Fs, D>(
    target: &mut T,
    mut flush_vs: Fv,
    mut flush_ps: Fp,
    mut flush_samplers: Fs,
    mut draw: D,
) where
    Fv: FnMut(&mut T),
    Fp: FnMut(&mut T),
    Fs: FnMut(&mut T),
    D: FnMut(&mut T),
{
    flush_vs(target);
    flush_ps(target);
    flush_samplers(target);
    draw(target);
}

/// `obs_d3d11::UnbindOnce` (`d3d11-direct-draw.hpp:40-67`): runs the unbind
/// callback once, on the first explicit [`run`](Self::run) or on drop.
/// Declared after the probe's GPU objects so unwinding runs it before they
/// drop.
pub struct UnbindOnce<'a, T: ?Sized, F: FnMut(&mut T)> {
    target: &'a mut T,
    unbind: F,
    done: bool,
}

impl<'a, T: ?Sized, F: FnMut(&mut T)> UnbindOnce<'a, T, F> {
    pub fn new(target: &'a mut T, unbind: F) -> Self {
        Self {
            target,
            unbind,
            done: false,
        }
    }

    /// Runs the unbind callback the first time; later calls are no-ops.
    pub fn run(&mut self) {
        if self.done {
            return;
        }
        self.done = true;
        let Self { target, unbind, .. } = self;
        unbind(target);
    }

    /// The wrapped target, for the caller's probe steps while the guard is
    /// alive.
    pub fn target(&mut self) -> &mut T {
        self.target
    }
}

impl<T: ?Sized, F: FnMut(&mut T)> Drop for UnbindOnce<'_, T, F> {
    fn drop(&mut self) {
        self.run();
    }
}

/// `obs_d3d11::CleanupDirectDrawProbe` (`d3d11-direct-draw.hpp:72-81`):
/// unbind shaders, then the vertex buffer, then the render target.
pub fn cleanup_direct_draw_probe<T: ?Sized, Fs, Fv, Fr>(
    target: &mut T,
    mut unbind_shaders: Fs,
    mut unbind_vertex_buffer: Fv,
    mut unbind_render_target: Fr,
) where
    Fs: FnMut(&mut T),
    Fv: FnMut(&mut T),
    Fr: FnMut(&mut T),
{
    unbind_shaders(target);
    unbind_vertex_buffer(target);
    unbind_render_target(target);
}

/// The plane the probe binds as render target or pixel shader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbePlane {
    /// The Y plane (`nv12_y` / `nv12_y_ps`, 128x128).
    Y,
    /// The UV plane (`nv12_uv` / `nv12_uv_ps`, 64x64).
    Uv,
}

/// The device operations `gs_device::HasBadNV12Output` performs
/// (`d3d11-subsystem.cpp.hpp:322-446`). `probe.rs` implements it over the
/// real `DeviceState`; the Tier 1 tests use recording fakes.
pub trait ProbeOps {
    fn load_vertex_buffer(&mut self);
    fn load_vertex_shader(&mut self);
    /// `context->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP)`.
    fn set_trianglestrip_topology(&mut self);
    fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32);
    fn set_cull_mode(&mut self, mode: gs_cull_mode);
    fn set_depth_test(&mut self, enable: bool);
    fn set_blending(&mut self, enable: bool);
    fn load_vertex_buffer_data(&mut self);

    fn bind_render_target(&mut self, plane: ProbePlane);
    fn load_pixel_shader(&mut self, plane: ProbePlane);
    fn update_blend_state(&mut self) -> Result<(), ProbeError>;
    fn update_raster_state(&mut self) -> Result<(), ProbeError>;
    fn update_zstencil_state(&mut self) -> Result<(), ProbeError>;
    fn flush_output_views(&mut self);

    fn flush_vertex_shader(&mut self);
    fn flush_pixel_shader(&mut self);
    fn flush_samplers(&mut self);
    fn draw(&mut self, vertex_count: u32, start_vertex: u32);

    fn unload_pixel_shader(&mut self);
    fn unload_vertex_shader(&mut self);
    fn unload_vertex_buffer(&mut self);
    fn reset_vertex_buffer_cache(&mut self);
    fn unbind_render_target(&mut self);

    fn stage_y(&mut self);
    fn map_stage(&mut self) -> Option<u32>;
    fn read_stage_byte(&mut self, offset: usize) -> u8;
    fn unmap_stage(&mut self);

    /// `CleanupDirectDrawProbe`'s shaders -> vertex buffer -> render target
    /// order, expanded to the probe's exact unbind calls.
    fn cleanup_direct_draw(&mut self) {
        cleanup_direct_draw_probe(
            self,
            |ops| {
                ops.unload_pixel_shader();
                ops.unload_vertex_shader();
                ops.flush_vertex_shader();
                ops.flush_pixel_shader();
            },
            |ops| {
                ops.unload_vertex_buffer();
                ops.reset_vertex_buffer_cache();
            },
            |ops| {
                ops.unbind_render_target();
                ops.flush_output_views();
            },
        );
    }
}

/// Draws one probe plane through `FlushThenDraw` (`d3d11-subsystem.cpp.hpp:373-376`).
fn draw_plane<O: ProbeOps>(ops: &mut O) {
    flush_then_draw(
        ops,
        |ops| ops.flush_vertex_shader(),
        |ops| ops.flush_pixel_shader(),
        |ops| ops.flush_samplers(),
        |ops| ops.draw(NV12_VERTEX_COUNT, 0),
    );
}

/// Executes the probe's draw, unbind and staging-read sequence against `ops`
/// (`d3d11-subsystem.cpp.hpp:322-446`): returns `Ok(true)` when the staged
/// byte at `linesize * NV12_CY` is zero (bad driver), `Ok(false)` when it is
/// non-zero, and `Err` when a state update fails or the staging surface
/// cannot be mapped. The unbind guard is created before any draw and drops
/// before the caller's GPU objects, running exactly once on every path.
pub fn run_probe<O: ProbeOps>(ops: &mut O) -> Result<bool, ProbeError> {
    let mut guard = UnbindOnce::new(ops, |ops: &mut O| ops.cleanup_direct_draw());
    {
        let target = guard.target();
        target.load_vertex_buffer();
        target.load_vertex_shader();
        target.set_trianglestrip_topology();
        target.set_viewport(0, 0, NV12_CX as i32, NV12_CY as i32);
        target.set_cull_mode(GS_NEITHER);
        target.set_depth_test(false);
        target.set_blending(false);
        target.load_vertex_buffer_data();
        target.bind_render_target(ProbePlane::Y);
        target.load_pixel_shader(ProbePlane::Y);
        target.update_blend_state()?;
        target.update_raster_state()?;
        target.update_zstencil_state()?;
        target.flush_output_views();
        draw_plane(target);
        target.set_viewport(0, 0, NV12_UV_CX as i32, NV12_UV_CY as i32);
        target.bind_render_target(ProbePlane::Uv);
        target.load_pixel_shader(ProbePlane::Uv);
        target.update_blend_state()?;
        target.update_raster_state()?;
        target.update_zstencil_state()?;
        target.flush_output_views();
        draw_plane(target);
    }
    guard.run();
    let target = guard.target();
    target.stage_y();
    let Some(linesize) = target.map_stage() else {
        return Err(ProbeError::Str(ERR_COULD_NOT_MAP_SURFACE));
    };
    let byte = target.read_stage_byte(nv12_probe_offset(linesize));
    target.unmap_stage();
    Ok(is_bad_nv12_byte(byte))
}
