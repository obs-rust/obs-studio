//! Thin C ABI over the safe free device-dispatch core and private adapters.
use crate::device_dispatch::{self as core, Entry, Host, Problem};
use std::ffi::{CStr, c_char, c_float, c_int, c_void};
use std::ptr;

type AdapterCallback =
    unsafe extern "C" fn(param: *mut c_void, name: *const c_char, id: u32) -> bool;

unsafe extern "C" {
    fn obs_graphics_device_dispatch_context() -> *mut c_void;
    fn obs_graphics_device_dispatch_debug_context(function: *const c_char);
    fn obs_graphics_device_dispatch_debug_callback(function: *const c_char);
    fn obs_graphics_device_dispatch_has_enum_adapters(graphics: *mut c_void) -> bool;
    fn obs_graphics_device_dispatch_enum_adapters(
        graphics: *mut c_void,
        callback: AdapterCallback,
        param: *mut c_void,
    ) -> bool;
    fn obs_graphics_device_dispatch_default_adapter(callback: AdapterCallback, param: *mut c_void);
    fn obs_graphics_device_dispatch_framebuffer_srgb_enabled(graphics: *mut c_void) -> bool;
    fn obs_graphics_device_dispatch_is_monitor_hdr(
        graphics: *mut c_void,
        monitor: *mut c_void,
    ) -> bool;
    fn obs_graphics_device_dispatch_render_target(graphics: *mut c_void) -> *mut c_void;
    fn obs_graphics_device_dispatch_zstencil_target(graphics: *mut c_void) -> *mut c_void;
    fn obs_graphics_device_dispatch_set_render_target_with_color_space(
        graphics: *mut c_void,
        texture: *mut c_void,
        zstencil: *mut c_void,
        space: c_int,
    );
    fn obs_graphics_device_dispatch_enable_framebuffer_srgb(graphics: *mut c_void, enable: bool);
    fn obs_graphics_device_dispatch_stage_texture(
        graphics: *mut c_void,
        dst: *mut c_void,
        src: *mut c_void,
    );
    fn obs_graphics_device_dispatch_color_space(graphics: *mut c_void) -> c_int;
    fn obs_graphics_device_dispatch_debug_marker_begin(
        graphics: *mut c_void,
        markername: *const c_char,
        color: *const c_float,
    );
    fn obs_graphics_device_dispatch_debug_marker_end(graphics: *mut c_void);
    fn obs_graphics_device_dispatch_effect(graphics: *mut c_void) -> *mut c_void;
}

struct Context(*mut c_void);

fn current() -> Context {
    // SAFETY: reads only this thread's current context; nothing is retained.
    Context(unsafe { obs_graphics_device_dispatch_context() })
}

impl Host for Context {
    type Callback = AdapterCallback;
    type Param = *mut c_void;
    type Texture = *mut c_void;
    type Zstencil = *mut c_void;
    type StageSurface = *mut c_void;
    type Monitor = *mut c_void;
    type Effect = *mut c_void;
    type Color = *const c_float;

    fn has_context(&self) -> bool {
        !self.0.is_null()
    }

    fn debug(&mut self, entry: Entry, problem: Problem) {
        // SAFETY: every entry name is a static NUL-terminated C string.
        match problem {
            Problem::NotInContext => unsafe {
                obs_graphics_device_dispatch_debug_context(entry.c_name().as_ptr())
            },
            Problem::NullAdapterCallback => unsafe {
                obs_graphics_device_dispatch_debug_callback(entry.c_name().as_ptr())
            },
        }
    }

    fn has_enum_adapters(&self) -> bool {
        // SAFETY: the core checked the context before reading this field.
        unsafe { obs_graphics_device_dispatch_has_enum_adapters(self.0) }
    }

    fn enum_adapters(&mut self, callback: AdapterCallback, param: *mut c_void) -> bool {
        // SAFETY: the core checked the context and the optional export first.
        unsafe { obs_graphics_device_dispatch_enum_adapters(self.0, callback, param) }
    }

    fn default_adapter(&mut self, callback: AdapterCallback, param: *mut c_void) {
        // SAFETY: the core checked the context; the caller supplied a callback.
        unsafe { obs_graphics_device_dispatch_default_adapter(callback, param) }
    }

    fn framebuffer_srgb_enabled(&mut self) -> bool {
        // SAFETY: the core checked the context before field access.
        unsafe { obs_graphics_device_dispatch_framebuffer_srgb_enabled(self.0) }
    }

    fn is_monitor_hdr(&mut self, monitor: *mut c_void) -> bool {
        // SAFETY: the core checked the context before field access.
        unsafe { obs_graphics_device_dispatch_is_monitor_hdr(self.0, monitor) }
    }

    fn render_target(&mut self) -> *mut c_void {
        // SAFETY: the core checked the context before field access.
        unsafe { obs_graphics_device_dispatch_render_target(self.0) }
    }

    fn zstencil_target(&mut self) -> *mut c_void {
        // SAFETY: the core checked the context before field access.
        unsafe { obs_graphics_device_dispatch_zstencil_target(self.0) }
    }

    fn set_render_target_with_color_space(
        &mut self,
        texture: *mut c_void,
        zstencil: *mut c_void,
        space: i32,
    ) {
        // SAFETY: the core checked the context; handles satisfy the backend.
        unsafe {
            obs_graphics_device_dispatch_set_render_target_with_color_space(
                self.0, texture, zstencil, space,
            )
        }
    }

    fn enable_framebuffer_srgb(&mut self, enable: bool) {
        // SAFETY: the core checked the context before field access.
        unsafe { obs_graphics_device_dispatch_enable_framebuffer_srgb(self.0, enable) }
    }

    fn stage_texture(&mut self, dst: *mut c_void, src: *mut c_void) {
        // SAFETY: the core checked the context; handles satisfy the backend.
        unsafe { obs_graphics_device_dispatch_stage_texture(self.0, dst, src) }
    }

    fn color_space(&mut self) -> i32 {
        // SAFETY: the core checked the context before field access.
        unsafe { obs_graphics_device_dispatch_color_space(self.0) }
    }

    fn debug_marker_begin(&mut self, markername: &CStr, color: *const c_float) {
        // SAFETY: the core checked the context; the name is NUL-terminated and
        // the color pointer is forwarded unchanged, NULL included.
        unsafe {
            obs_graphics_device_dispatch_debug_marker_begin(self.0, markername.as_ptr(), color)
        }
    }

    fn debug_marker_end(&mut self) {
        // SAFETY: the core checked the context before field access.
        unsafe { obs_graphics_device_dispatch_debug_marker_end(self.0) }
    }

    fn current_effect(&mut self) -> *mut c_void {
        // SAFETY: the core checked the context before reading this field.
        unsafe { obs_graphics_device_dispatch_effect(self.0) }
    }
}

/// Enumerate adapters, or report one `"Default"` when unsupported or declined.
/// # Safety
/// A current context must have a live backend; a non-NULL callback must stay
/// valid for the call. A NULL callback only logs the original diagnostic.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_enum_adapters(callback: Option<AdapterCallback>, param: *mut c_void) {
    core::enum_adapters(&mut current(), callback, param);
}

/// Return whether framebuffer sRGB is enabled, or false without a context.
/// # Safety
/// A current context must have a live backend vtable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_framebuffer_srgb_enabled() -> bool {
    core::framebuffer_srgb_enabled(&mut current()).unwrap_or(false)
}

/// Return whether the monitor is HDR, or false without a context.
/// # Safety
/// A current context must have a live backend vtable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_is_monitor_hdr(monitor: *mut c_void) -> bool {
    core::is_monitor_hdr(&mut current(), monitor).unwrap_or(false)
}

/// Return the current render target, or NULL without a context.
/// # Safety
/// A current context must have a live backend vtable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_render_target() -> *mut c_void {
    core::get_render_target(&mut current()).unwrap_or(ptr::null_mut())
}

/// Return the current zstencil target, or NULL without a context.
/// # Safety
/// A current context must have a live backend vtable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_zstencil_target() -> *mut c_void {
    core::get_zstencil_target(&mut current()).unwrap_or(ptr::null_mut())
}

/// Set the render target and its color space; the pointers are not validated.
/// # Safety
/// A current context must have a live backend vtable. Supplied handles must
/// satisfy that backend's contract; this wrapper does not dereference them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_set_render_target_with_color_space(
    texture: *mut c_void,
    zstencil: *mut c_void,
    space: c_int,
) {
    core::set_render_target_with_color_space(&mut current(), texture, zstencil, space);
}

/// Enable or disable framebuffer sRGB.
/// # Safety
/// A current context must have a live backend vtable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_enable_framebuffer_srgb(enable: bool) {
    core::enable_framebuffer_srgb(&mut current(), enable);
}

/// Stage a texture; both handles are forwarded without validation.
/// # Safety
/// A current context must have a live backend vtable. Supplied handles must
/// satisfy that backend's contract; this wrapper does not dereference them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stage_texture(dst: *mut c_void, src: *mut c_void) {
    core::stage_texture(&mut current(), dst, src);
}

/// Return the backend color space unchanged, or `GS_CS_SRGB` without a context.
/// # Safety
/// A current context must have a live backend vtable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_color_space() -> c_int {
    core::get_color_space(&mut current()).unwrap_or(core::GS_CS_SRGB)
}

/// Begin a debug marker; a NULL name becomes `"(null)"`.
/// # Safety
/// A current context must have a live backend vtable. The name, when not NULL,
/// must be NUL-terminated; the color pointer is forwarded unchanged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_debug_marker_begin(color: *const c_float, markername: *const c_char) {
    // SAFETY: a non-NULL name comes from the caller and is NUL-terminated by
    // the C API contract; the reference is used only for this call.
    let markername = (!markername.is_null()).then(|| unsafe { CStr::from_ptr(markername) });
    core::debug_marker_begin(&mut current(), markername, color);
}

/// End a debug marker.
/// # Safety
/// A current context must have a live backend vtable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_debug_marker_end() {
    core::debug_marker_end(&mut current());
}

/// Return the effect currently being rendered, or NULL without a context.
/// # Safety
/// A current context must have a live backend vtable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_effect() -> *mut c_void {
    core::get_effect(&mut current()).unwrap_or(ptr::null_mut())
}
