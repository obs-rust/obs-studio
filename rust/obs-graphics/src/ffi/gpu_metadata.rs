//! Thin public ABI over the safe GPU-metadata core and private native adapters.
use crate::gpu_metadata::{self as core, Entry, Host};
use std::ffi::{c_char, c_void};

unsafe extern "C" {
    fn obs_graphics_gpu_metadata_context() -> *mut c_void;
    fn obs_graphics_gpu_metadata_debug(function: *const c_char);
    fn obs_graphics_gpu_metadata_has_driver_version(context: *mut c_void) -> bool;
    fn obs_graphics_gpu_metadata_driver_version(context: *mut c_void) -> *const c_char;
    fn obs_graphics_gpu_metadata_has_renderer(context: *mut c_void) -> bool;
    fn obs_graphics_gpu_metadata_renderer(context: *mut c_void) -> *const c_char;
    fn obs_graphics_gpu_metadata_has_dmem(context: *mut c_void) -> bool;
    fn obs_graphics_gpu_metadata_dmem(context: *mut c_void) -> u64;
    fn obs_graphics_gpu_metadata_has_smem(context: *mut c_void) -> bool;
    fn obs_graphics_gpu_metadata_smem(context: *mut c_void) -> u64;
}

struct Context(*mut c_void);

fn current() -> Context {
    // SAFETY: reads the calling thread's context without dereferencing it.
    Context(unsafe { obs_graphics_gpu_metadata_context() })
}

impl Host for Context {
    type Text = *const c_char;
    type Memory = u64;
    fn has_context(&self) -> bool {
        !self.0.is_null()
    }
    fn debug(&mut self, entry: Entry) {
        // SAFETY: the function name is static and NUL-terminated.
        unsafe { obs_graphics_gpu_metadata_debug(entry.c_name().as_ptr()) }
    }
    fn has_driver_version(&self) -> bool {
        // SAFETY: the safe core checked context before reading this field.
        unsafe { obs_graphics_gpu_metadata_has_driver_version(self.0) }
    }
    fn driver_version(&mut self) -> Self::Text {
        // SAFETY: the safe core checked context and callback presence first.
        // The backend keeps ownership of the returned string.
        unsafe { obs_graphics_gpu_metadata_driver_version(self.0) }
    }
    fn has_renderer(&self) -> bool {
        // SAFETY: the safe core checked context before reading this field.
        unsafe { obs_graphics_gpu_metadata_has_renderer(self.0) }
    }
    fn renderer(&mut self) -> Self::Text {
        // SAFETY: the safe core checked context and callback presence first.
        // The backend keeps ownership of the returned string.
        unsafe { obs_graphics_gpu_metadata_renderer(self.0) }
    }
    fn has_dmem(&self) -> bool {
        // SAFETY: the safe core checked context before reading this field.
        unsafe { obs_graphics_gpu_metadata_has_dmem(self.0) }
    }
    fn dmem(&mut self) -> Self::Memory {
        // SAFETY: the safe core checked context and callback presence first.
        unsafe { obs_graphics_gpu_metadata_dmem(self.0) }
    }
    fn has_smem(&self) -> bool {
        // SAFETY: the safe core checked context before reading this field.
        unsafe { obs_graphics_gpu_metadata_has_smem(self.0) }
    }
    fn smem(&mut self) -> Self::Memory {
        // SAFETY: the safe core checked context and callback presence first.
        unsafe { obs_graphics_gpu_metadata_smem(self.0) }
    }
}

/// Borrow the backend's driver version, or return NULL without a context.
/// # Safety
/// Any current context and supplied backend callback must be live for the
/// lifetime of the returned string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_driver_version() -> *const c_char {
    core::get_driver_version(&mut current())
}

/// Borrow the backend's renderer, or return NULL without a context.
/// # Safety
/// Any current context and supplied backend callback must be live for the
/// lifetime of the returned string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_renderer() -> *const c_char {
    core::get_renderer(&mut current())
}

/// Return the backend's dedicated GPU memory, or zero without a context.
/// # Safety
/// Any current context and supplied backend callback must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_gpu_dmem() -> u64 {
    core::get_gpu_dmem(&mut current())
}

/// Return the backend's shared GPU memory, or zero without a context.
/// # Safety
/// Any current context and supplied backend callback must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_gpu_smem() -> u64 {
    core::get_gpu_smem(&mut current())
}
