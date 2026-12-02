//! The viewport, scissor and projection calls from `viewport-entrypoints.c.h`:
//! `gs_set_viewport`, `gs_get_viewport`, `gs_set_scissor_rect`, `gs_ortho`,
//! `gs_frustum`, `gs_projection_push` and `gs_projection_pop`.
//!
//! Each call checks for a graphics context first. Without one it writes the
//! context's debug line under its own name and returns; with one it makes
//! exactly one device call with its arguments unchanged. `gs_get_viewport`
//! also checks its output pointer: a NULL rect inside a context writes
//! `"Null 'rect' parameter"` and dispatches nothing, while outside one it
//! writes only the context line. The scissor rect is passed by identity, NULL
//! included, and the projection planes keep their exact bits.

use std::ffi::CStr;

/// The debug line's reason, after the call's name.
pub const NOT_IN_CONTEXT: &str = "called while not in a graphics context";
/// The debug line's reason when `gs_get_viewport`'s output is NULL.
pub const NULL_RECT: &str = "Null 'rect' parameter";

/// The seven calls, for the name in their debug line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    SetViewport,
    GetViewport,
    SetScissorRect,
    Ortho,
    Frustum,
    ProjectionPush,
    ProjectionPop,
}

impl Entry {
    /// The exported C name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::SetViewport => "gs_set_viewport",
            Self::GetViewport => "gs_get_viewport",
            Self::SetScissorRect => "gs_set_scissor_rect",
            Self::Ortho => "gs_ortho",
            Self::Frustum => "gs_frustum",
            Self::ProjectionPush => "gs_projection_push",
            Self::ProjectionPop => "gs_projection_pop",
        }
    }

    /// The exported C name, terminated, for the C debug line.
    pub const fn c_name(self) -> &'static CStr {
        match self {
            Self::SetViewport => c"gs_set_viewport",
            Self::GetViewport => c"gs_get_viewport",
            Self::SetScissorRect => c"gs_set_scissor_rect",
            Self::Ortho => c"gs_ortho",
            Self::Frustum => c"gs_frustum",
            Self::ProjectionPush => c"gs_projection_push",
            Self::ProjectionPop => c"gs_projection_pop",
        }
    }
}

/// What a call can fail to reach the device with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The thread has no graphics context.
    NotInContext,
    /// `gs_get_viewport`'s output pointer is NULL.
    NullRect,
}

/// The current thread's graphics context and its device.
///
/// `has_context` is asked once per call, before anything else; the device
/// calls are made only when it said yes.
pub trait Host {
    /// A `struct gs_rect`, passed by identity (the getter writes through it).
    type Rect: Copy;

    fn has_context(&self) -> bool;
    /// Write the entry's diagnostic at debug level.
    fn debug(&mut self, entry: Entry, problem: Problem);

    fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32);
    fn get_viewport(&mut self, rect: Self::Rect);
    fn set_scissor_rect(&mut self, rect: Option<Self::Rect>);
    fn ortho(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32);
    fn frustum(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32);
    fn projection_push(&mut self);
    fn projection_pop(&mut self);
}

/// The context check: without a context, the debug line and no device call.
fn valid(host: &mut impl Host, entry: Entry) -> bool {
    if host.has_context() {
        return true;
    }
    host.debug(entry, Problem::NotInContext);
    false
}

pub fn set_viewport(host: &mut impl Host, x: i32, y: i32, width: i32, height: i32) {
    if valid(host, Entry::SetViewport) {
        host.set_viewport(x, y, width, height);
    }
}

/// A NULL rect inside a context is the pointer check's own line: no dispatch.
pub fn get_viewport<H: Host>(host: &mut H, rect: Option<H::Rect>) {
    if !valid(host, Entry::GetViewport) {
        return;
    }
    match rect {
        Some(rect) => host.get_viewport(rect),
        None => host.debug(Entry::GetViewport, Problem::NullRect),
    }
}

/// The scissor rect is passed by identity: NULL is the device's to check.
pub fn set_scissor_rect<H: Host>(host: &mut H, rect: Option<H::Rect>) {
    if valid(host, Entry::SetScissorRect) {
        host.set_scissor_rect(rect);
    }
}

pub fn ortho(
    host: &mut impl Host,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    znear: f32,
    zfar: f32,
) {
    if valid(host, Entry::Ortho) {
        host.ortho(left, right, top, bottom, znear, zfar);
    }
}

pub fn frustum(
    host: &mut impl Host,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    znear: f32,
    zfar: f32,
) {
    if valid(host, Entry::Frustum) {
        host.frustum(left, right, top, bottom, znear, zfar);
    }
}

pub fn projection_push(host: &mut impl Host) {
    if valid(host, Entry::ProjectionPush) {
        host.projection_push();
    }
}

pub fn projection_pop(host: &mut impl Host) {
    if valid(host, Entry::ProjectionPop) {
        host.projection_pop();
    }
}
