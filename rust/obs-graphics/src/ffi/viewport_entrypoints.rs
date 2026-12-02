//! The C ABI of the viewport, scissor and projection calls.
//!
//! The context read, the debug lines and the device calls are one-line C
//! adapters (`libobs/graphics/viewport-entrypoints-fields.c.h`), which keep
//! the private graphics layout and the device ABI in C. Each call reads this
//! thread's context once, when it is made, and makes at most one device call;
//! nothing is cached or allocated.
use crate::viewport_entrypoints::{self as viewport, Entry, Host, Problem};
use std::ffi::{c_char, c_int, c_void};

unsafe extern "C" {
    fn obs_graphics_viewport_entry_context() -> *mut c_void;
    fn obs_graphics_viewport_entry_debug(function: *const c_char, null_rect: bool);
    fn obs_graphics_viewport_entry_set(
        graphics: *mut c_void,
        x: c_int,
        y: c_int,
        width: c_int,
        height: c_int,
    );
    fn obs_graphics_viewport_entry_get(graphics: *mut c_void, rect: *mut c_void);
    fn obs_graphics_viewport_entry_scissor(graphics: *mut c_void, rect: *const c_void);
    fn obs_graphics_viewport_entry_ortho(
        graphics: *mut c_void,
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        znear: f32,
        zfar: f32,
    );
    fn obs_graphics_viewport_entry_frustum(
        graphics: *mut c_void,
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        znear: f32,
        zfar: f32,
    );
    fn obs_graphics_viewport_entry_projection_push(graphics: *mut c_void);
    fn obs_graphics_viewport_entry_projection_pop(graphics: *mut c_void);
}

/// This thread's graphics context, as read at the start of the call.
struct Context(*mut c_void);

fn current() -> Context {
    // SAFETY: reads the calling thread's context pointer; nothing is retained
    // past the call.
    Context(unsafe { obs_graphics_viewport_entry_context() })
}

// SAFETY (every device call below): the core calls them only after
// `has_context` saw a non-NULL context, which stays current on this thread for
// the call; the device and its exports belong to the backend. The rect is the
// caller's own `struct gs_rect`, passed by identity: the getter writes through
// it and the scissor call only reads it, NULL included.
impl Host for Context {
    type Rect = *mut c_void;

    fn has_context(&self) -> bool {
        !self.0.is_null()
    }
    fn debug(&mut self, entry: Entry, problem: Problem) {
        // SAFETY: a static terminated name, read during the call.
        unsafe {
            obs_graphics_viewport_entry_debug(entry.c_name().as_ptr(), problem == Problem::NullRect)
        }
    }
    fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
        // SAFETY: the core validated the context; these are scalar arguments.
        unsafe { obs_graphics_viewport_entry_set(self.0, x, y, width, height) }
    }
    fn get_viewport(&mut self, rect: *mut c_void) {
        // SAFETY: the core validated the context and rejected a NULL rect.
        unsafe { obs_graphics_viewport_entry_get(self.0, rect) }
    }
    fn set_scissor_rect(&mut self, rect: Option<*mut c_void>) {
        // SAFETY: the core validated the context; NULL is the device's to check.
        unsafe { obs_graphics_viewport_entry_scissor(self.0, rect.unwrap_or(std::ptr::null_mut())) }
    }
    fn ortho(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        // SAFETY: the core validated the context; these are scalar arguments.
        unsafe { obs_graphics_viewport_entry_ortho(self.0, left, right, top, bottom, znear, zfar) }
    }
    fn frustum(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        // SAFETY: the core validated the context; these are scalar arguments.
        unsafe {
            obs_graphics_viewport_entry_frustum(self.0, left, right, top, bottom, znear, zfar)
        }
    }
    fn projection_push(&mut self) {
        // SAFETY: the core validated the context; the stack belongs to the device.
        unsafe { obs_graphics_viewport_entry_projection_push(self.0) }
    }
    fn projection_pop(&mut self) {
        // SAFETY: the core validated the context; the stack belongs to the device.
        unsafe { obs_graphics_viewport_entry_projection_pop(self.0) }
    }
}

/// Set the current device's viewport; the arguments are passed on unchecked.
/// # Safety
/// A current context must hold a live device and its exports.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_set_viewport(x: c_int, y: c_int, width: c_int, height: c_int) {
    viewport::set_viewport(&mut current(), x, y, width, height);
}

/// Read the current device's viewport into the caller's rect; a NULL rect
/// inside a context logs ptr_valid's line and dispatches nothing.
/// # Safety
/// A current context must hold a live device and its exports; a non-NULL rect
/// must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_viewport(rect: *mut c_void) {
    viewport::get_viewport(&mut current(), (!rect.is_null()).then_some(rect));
}

/// Set the current device's scissor rect; the pointer (NULL too) is passed on
/// unchecked.
/// # Safety
/// A current context must hold a live device and its exports; a non-NULL rect
/// must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_set_scissor_rect(rect: *const c_void) {
    viewport::set_scissor_rect(&mut current(), (!rect.is_null()).then_some(rect.cast_mut()));
}

/// Set the current device's orthographic projection; the planes keep their
/// exact bits.
/// # Safety
/// A current context must hold a live device and its exports.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_ortho(
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    znear: f32,
    zfar: f32,
) {
    viewport::ortho(&mut current(), left, right, top, bottom, znear, zfar);
}

/// Set the current device's frustum projection; the planes keep their exact
/// bits.
/// # Safety
/// A current context must hold a live device and its exports.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_frustum(
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    znear: f32,
    zfar: f32,
) {
    viewport::frustum(&mut current(), left, right, top, bottom, znear, zfar);
}

/// Push the current device's projection stack.
/// # Safety
/// A current context must hold a live device and its exports.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_projection_push() {
    viewport::projection_push(&mut current());
}

/// Pop the current device's projection stack, empty or not.
/// # Safety
/// A current context must hold a live device and its exports.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_projection_pop() {
    viewport::projection_pop(&mut current());
}
