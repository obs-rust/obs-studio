//! Free graphics device-dispatch exports from
//! `graphics-device-dispatch.c.h`.
//!
//! The safe core owns the context guard and every wrapper-side decision: the
//! NULL-callback diagnostic, the one-`"Default"` adapter fallback, the literal
//! `"(null)"` marker name and the current-effect identity read. A live backend
//! still receives each argument unchanged.
use std::ffi::CStr;

pub const NOT_IN_CONTEXT: &str = "called while not in a graphics context";
/// The original's fallback adapter when enumeration is unsupported or declines.
pub const DEFAULT_ADAPTER_NAME: &str = "Default";
/// `GS_CS_SRGB`: the enum value zero and the default without a context.
pub const GS_CS_SRGB: i32 = 0;
/// The literal the original substitutes for a NULL debug-marker name.
pub const NULL_MARKER_NAME: &CStr = c"(null)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    EnumAdapters,
    FramebufferSrgbEnabled,
    IsMonitorHdr,
    GetRenderTarget,
    GetZstencilTarget,
    SetRenderTargetWithColorSpace,
    EnableFramebufferSrgb,
    StageTexture,
    GetColorSpace,
    DebugMarkerBegin,
    DebugMarkerEnd,
    GetEffect,
}

impl Entry {
    pub const fn name(self) -> &'static str {
        match self {
            Self::EnumAdapters => "gs_enum_adapters",
            Self::FramebufferSrgbEnabled => "gs_framebuffer_srgb_enabled",
            Self::IsMonitorHdr => "gs_is_monitor_hdr",
            Self::GetRenderTarget => "gs_get_render_target",
            Self::GetZstencilTarget => "gs_get_zstencil_target",
            Self::SetRenderTargetWithColorSpace => "gs_set_render_target_with_color_space",
            Self::EnableFramebufferSrgb => "gs_enable_framebuffer_srgb",
            Self::StageTexture => "gs_stage_texture",
            Self::GetColorSpace => "gs_get_color_space",
            Self::DebugMarkerBegin => "gs_debug_marker_begin",
            Self::DebugMarkerEnd => "gs_debug_marker_end",
            Self::GetEffect => "gs_get_effect",
        }
    }

    pub const fn c_name(self) -> &'static CStr {
        match self {
            Self::EnumAdapters => c"gs_enum_adapters",
            Self::FramebufferSrgbEnabled => c"gs_framebuffer_srgb_enabled",
            Self::IsMonitorHdr => c"gs_is_monitor_hdr",
            Self::GetRenderTarget => c"gs_get_render_target",
            Self::GetZstencilTarget => c"gs_get_zstencil_target",
            Self::SetRenderTargetWithColorSpace => c"gs_set_render_target_with_color_space",
            Self::EnableFramebufferSrgb => c"gs_enable_framebuffer_srgb",
            Self::StageTexture => c"gs_stage_texture",
            Self::GetColorSpace => c"gs_get_color_space",
            Self::DebugMarkerBegin => c"gs_debug_marker_begin",
            Self::DebugMarkerEnd => c"gs_debug_marker_end",
            Self::GetEffect => c"gs_get_effect",
        }
    }
}

/// The two wrapper-side diagnostics these exports can emit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NotInContext,
    NullAdapterCallback,
}

impl Problem {
    /// The exact line the original C logs at `LOG_DEBUG`.
    pub fn message(self, entry: Entry) -> String {
        match self {
            Self::NotInContext => format!("{}: {NOT_IN_CONTEXT}", entry.name()),
            Self::NullAdapterCallback => {
                format!("{}: Null 'callback_obj.obj' parameter", entry.name())
            }
        }
    }
}

/// A thread's current context and the backend calls reached through it.
/// Handles are opaque and forwarded even when absent.
pub trait Host {
    type Callback: Copy;
    type Param: Copy;
    type Texture: Copy;
    type Zstencil: Copy;
    type StageSurface: Copy;
    type Monitor: Copy;
    type Effect: Copy;
    type Color: Copy;

    fn has_context(&self) -> bool;
    fn debug(&mut self, entry: Entry, problem: Problem);

    fn has_enum_adapters(&self) -> bool;
    fn enum_adapters(&mut self, callback: Self::Callback, param: Self::Param) -> bool;
    fn default_adapter(&mut self, callback: Self::Callback, param: Self::Param);

    fn framebuffer_srgb_enabled(&mut self) -> bool;
    fn is_monitor_hdr(&mut self, monitor: Self::Monitor) -> bool;
    fn render_target(&mut self) -> Self::Texture;
    fn zstencil_target(&mut self) -> Self::Zstencil;
    fn set_render_target_with_color_space(
        &mut self,
        texture: Self::Texture,
        zstencil: Self::Zstencil,
        space: i32,
    );
    fn enable_framebuffer_srgb(&mut self, enable: bool);
    fn stage_texture(&mut self, dst: Self::StageSurface, src: Self::Texture);
    fn color_space(&mut self) -> i32;
    fn debug_marker_begin(&mut self, markername: &CStr, color: Self::Color);
    fn debug_marker_end(&mut self);
    fn current_effect(&mut self) -> Self::Effect;
}

/// Check before the host can access any device fields.
fn valid<H: Host>(host: &mut H, entry: Entry) -> bool {
    if host.has_context() {
        return true;
    }
    host.debug(entry, Problem::NotInContext);
    false
}

/// `None` means no context; otherwise the backend answer decides the fallback.
pub fn enum_adapters<H: Host>(host: &mut H, callback: Option<H::Callback>, param: H::Param) {
    if !valid(host, Entry::EnumAdapters) {
        return;
    }
    let Some(callback) = callback else {
        host.debug(Entry::EnumAdapters, Problem::NullAdapterCallback);
        return;
    };
    if host.has_enum_adapters() && host.enum_adapters(callback, param) {
        return;
    }
    host.default_adapter(callback, param);
}

/// `None` means no context; the backend's bool is returned unchanged.
pub fn framebuffer_srgb_enabled<H: Host>(host: &mut H) -> Option<bool> {
    valid(host, Entry::FramebufferSrgbEnabled).then(|| host.framebuffer_srgb_enabled())
}

/// `None` means no context; the backend's bool is returned unchanged.
pub fn is_monitor_hdr<H: Host>(host: &mut H, monitor: H::Monitor) -> Option<bool> {
    valid(host, Entry::IsMonitorHdr).then(|| host.is_monitor_hdr(monitor))
}

/// `None` means no context; a backend NULL is `Some(NULL)`.
pub fn get_render_target<H: Host>(host: &mut H) -> Option<H::Texture> {
    valid(host, Entry::GetRenderTarget).then(|| host.render_target())
}

/// `None` means no context; a backend NULL is `Some(NULL)`.
pub fn get_zstencil_target<H: Host>(host: &mut H) -> Option<H::Zstencil> {
    valid(host, Entry::GetZstencilTarget).then(|| host.zstencil_target())
}

/// No wrapper-side pointer validation: every argument is forwarded as given.
pub fn set_render_target_with_color_space<H: Host>(
    host: &mut H,
    texture: H::Texture,
    zstencil: H::Zstencil,
    space: i32,
) {
    if valid(host, Entry::SetRenderTargetWithColorSpace) {
        host.set_render_target_with_color_space(texture, zstencil, space);
    }
}

/// Forward the flag unchanged.
pub fn enable_framebuffer_srgb<H: Host>(host: &mut H, enable: bool) {
    if valid(host, Entry::EnableFramebufferSrgb) {
        host.enable_framebuffer_srgb(enable);
    }
}

/// No wrapper-side pointer validation: both handles are forwarded as given.
pub fn stage_texture<H: Host>(host: &mut H, dst: H::StageSurface, src: H::Texture) {
    if valid(host, Entry::StageTexture) {
        host.stage_texture(dst, src);
    }
}

/// `None` means no context; the backend enum is returned unchanged, even out
/// of range.
pub fn get_color_space<H: Host>(host: &mut H) -> Option<i32> {
    valid(host, Entry::GetColorSpace).then(|| host.color_space())
}

/// A NULL name becomes `"(null)"`; the color pointer is forwarded unchanged.
pub fn debug_marker_begin<H: Host>(host: &mut H, markername: Option<&CStr>, color: H::Color) {
    if valid(host, Entry::DebugMarkerBegin) {
        host.debug_marker_begin(markername.unwrap_or(NULL_MARKER_NAME), color);
    }
}

/// Forward without arguments.
pub fn debug_marker_end<H: Host>(host: &mut H) {
    if valid(host, Entry::DebugMarkerEnd) {
        host.debug_marker_end();
    }
}

/// `None` means no context; otherwise the current effect is returned by
/// identity, with no device call.
pub fn get_effect<H: Host>(host: &mut H) -> Option<H::Effect> {
    valid(host, Entry::GetEffect).then(|| host.current_effect())
}
