//! C owns the context layout, the validation log, the GPU memory table and
//! the device exports; the core decides dispatch.
use crate::resource_destroy::{self, Host, Kind};
use std::ffi::{c_char, c_void};
use std::ptr::NonNull;

unsafe extern "C" {
    fn obs_graphics_resource_destroy_context() -> *mut c_void;
    fn obs_graphics_resource_destroy_log(function: *const c_char);
    fn obs_graphics_resource_destroy_memory(context: *mut c_void, resource: *mut c_void);
    fn obs_graphics_resource_destroy_device(context: *mut c_void, kind: i32, resource: *mut c_void);
}

struct C(*mut c_void);

impl Host for C {
    fn has_context(&self) -> bool {
        !self.0.is_null()
    }

    fn no_context(&mut self, kind: Kind) {
        // SAFETY: the name is static and terminated; the adapter copies it into
        // the log synchronously.
        unsafe { obs_graphics_resource_destroy_log(kind.function_c().as_ptr()) };
    }

    fn memory_destroyed(&mut self, resource: NonNull<c_void>) {
        // SAFETY: the core calls this only for a live context and a non-null
        // resource; the adapter only reports it to the memory hook.
        unsafe { obs_graphics_resource_destroy_memory(self.0, resource.as_ptr()) };
    }

    fn destroy(&mut self, kind: Kind, resource: NonNull<c_void>) {
        // SAFETY: the core calls this only for a live context and a non-null
        // resource; the caller guarantees the resource belongs to the device
        // and stays live until the destroy export runs.
        unsafe {
            obs_graphics_resource_destroy_device(self.0, kind as i32, resource.as_ptr());
        }
    }
}

unsafe fn run(kind: Kind, resource: *mut c_void) {
    // SAFETY: the adapter returns this thread's live graphics context, or NULL.
    let context = unsafe { obs_graphics_resource_destroy_context() };
    let mut host = C(context);
    resource_destroy::destroy(&mut host, kind, NonNull::new(resource));
}

/// Destroy a 2D texture.
///
/// # Safety
/// A non-null texture must belong to the current device and stay live until
/// its destroy export runs. The current context must remain live during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_destroy(texture: *mut c_void) {
    // SAFETY: forwards the caller's device ownership and lifetime contract.
    unsafe { run(Kind::Texture, texture) };
}

/// Destroy a volume texture.
///
/// # Safety
/// A non-null volume texture must belong to the current device and stay live
/// until its destroy export runs. The current context must remain live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_voltexture_destroy(texture: *mut c_void) {
    // SAFETY: forwards the caller's device ownership and lifetime contract.
    unsafe { run(Kind::VolumeTexture, texture) };
}

/// Destroy a stage surface.
///
/// # Safety
/// A non-null stage surface must belong to the current device and stay live
/// until its destroy export runs. The current context must remain live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_destroy(stagesurf: *mut c_void) {
    // SAFETY: forwards the caller's device ownership and lifetime contract.
    unsafe { run(Kind::StageSurface, stagesurf) };
}

/// Destroy a depth-stencil surface.
///
/// # Safety
/// A non-null z-stencil must belong to the current device and stay live until
/// its destroy export runs. The current context must remain live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_zstencil_destroy(zstencil: *mut c_void) {
    // SAFETY: forwards the caller's device ownership and lifetime contract.
    unsafe { run(Kind::ZStencil, zstencil) };
}

/// Destroy a swap chain.
///
/// # Safety
/// A non-null swap chain must belong to the current device and stay live
/// until its destroy export runs. The current context must remain live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_swapchain_destroy(swapchain: *mut c_void) {
    // SAFETY: forwards the caller's device ownership and lifetime contract.
    unsafe { run(Kind::Swapchain, swapchain) };
}
