//! C ABI for `libobs/graphics/graphics-context.c.h`: `gs_create`,
//! `gs_destroy`, `gs_enter_context`, `gs_leave_context` and `gs_get_context`
//! (`EXPORT` in `graphics.h`). Every field, import and device operation goes
//! through the private adapters of `graphics-context-fields.c.h`, which keep
//! the context struct, its mutexes and its buffers in C.
use crate::context::{self, Host};
use obs_util::base::LOG_WARNING;
use obs_util::lock_order::{self, Reports, Violation};
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_void};
use std::ptr;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
    fn obs_graphics_context_valid(function: *const c_char) -> bool;
    fn obs_graphics_context_object_valid(
        object: *const c_void,
        function: *const c_char,
        name: *const c_char,
    ) -> bool;
    fn obs_graphics_context_get() -> *mut c_void;
    fn obs_graphics_context_set(graphics: *mut c_void);
    fn obs_graphics_context_alloc() -> *mut c_void;
    fn obs_graphics_context_free(graphics: *mut c_void);
    fn obs_graphics_context_init_mutex_values(graphics: *mut c_void);
    fn obs_graphics_context_open_module(graphics: *mut c_void, module: *const c_char) -> bool;
    fn obs_graphics_context_module(graphics: *mut c_void) -> *mut c_void;
    fn obs_graphics_context_close_module(module: *mut c_void);
    fn obs_graphics_context_load_imports(graphics: *mut c_void, module_name: *const c_char)
    -> bool;
    fn obs_graphics_context_device_create(graphics: *mut c_void, adapter: u32) -> c_int;
    fn obs_graphics_context_store(graphics: *mut *mut c_void, value: *mut c_void);
    fn obs_graphics_context_device_max_texture_size(graphics: *mut c_void) -> u32;
    fn obs_graphics_context_set_image_max_texture_size(size: u32);
    fn obs_graphics_context_init_image_deps();
    fn obs_graphics_context_free_image_deps();
    fn obs_graphics_context_init_matrix_stack(graphics: *mut c_void);
    fn obs_graphics_context_device_enter_context(graphics: *mut c_void);
    fn obs_graphics_context_device_leave_context(graphics: *mut c_void);
    fn obs_graphics_context_init_immediate_vb(graphics: *mut c_void) -> bool;
    fn obs_graphics_context_init_sprite_vbs(graphics: *mut c_void) -> bool;
    fn obs_graphics_context_init_mutex(graphics: *mut c_void) -> bool;
    fn obs_graphics_context_init_effect_mutex(graphics: *mut c_void) -> bool;
    fn obs_graphics_context_set_blend_state(graphics: *mut c_void);
    fn obs_graphics_context_has_device(graphics: *mut c_void) -> bool;
    fn obs_graphics_context_first_effect(graphics: *mut c_void) -> *mut c_void;
    fn obs_graphics_context_next_effect(effect: *mut c_void) -> *mut c_void;
    fn obs_graphics_context_destroy_effect(effect: *mut c_void);
    fn obs_graphics_context_destroy_subregion(graphics: *mut c_void);
    fn obs_graphics_context_destroy_sprite(graphics: *mut c_void, index: usize);
    fn obs_graphics_context_destroy_immediate(graphics: *mut c_void);
    fn obs_graphics_context_device_destroy(graphics: *mut c_void);
    fn obs_graphics_context_destroy_mutex(graphics: *mut c_void);
    fn obs_graphics_context_destroy_effect_mutex(graphics: *mut c_void);
    fn obs_graphics_context_free_matrix_stack(graphics: *mut c_void);
    fn obs_graphics_context_free_viewport_stack(graphics: *mut c_void);
    fn obs_graphics_context_free_blend_state_stack(graphics: *mut c_void);
    fn obs_graphics_context_lock(graphics: *mut c_void);
    fn obs_graphics_context_unlock(graphics: *mut c_void);
    fn obs_graphics_context_ref_inc(graphics: *mut c_void);
    fn obs_graphics_context_ref_dec(graphics: *mut c_void) -> c_long;
}

fn optional<T>(pointer: *mut T) -> Option<*mut T> {
    if pointer.is_null() {
        None
    } else {
        Some(pointer)
    }
}

/// The violations of the lock order already logged.
static REPORTS: Reports = Reports::new();

/// Logs a violation of the lock order once (per filter id), or ends the
/// process when a test asks for it.
#[cold]
fn report(violation: &Violation) {
    let fatal = std::env::var_os(lock_order::FATAL_VARIABLE).is_some_and(|value| value == "1");
    if !fatal && !REPORTS.first(violation) {
        return;
    }
    let message = CString::new(violation.to_string()).unwrap_or_default();
    // SAFETY: one `%s` with one NUL-terminated string.
    unsafe { blog(LOG_WARNING, c"%s".as_ptr(), message.as_ptr()) };
    if fatal {
        std::process::abort();
    }
}

/// One `gs_create` call: `out` receives the finished context.
struct Live {
    out: *mut *mut c_void,
}

impl Host for Live {
    type Graphics = *mut c_void;
    type Module = *mut c_void;
    type Effect = *mut c_void;
    type Name = *const c_char;

    fn context(&self) -> Option<Self::Graphics> {
        // SAFETY: reads only this thread's current context; nothing is retained.
        optional(unsafe { obs_graphics_context_get() })
    }

    fn set_context(&mut self, graphics: Option<Self::Graphics>) {
        // SAFETY: stores the thread-local pointer only.
        unsafe { obs_graphics_context_set(graphics.unwrap_or(ptr::null_mut())) };
    }

    fn valid(&mut self, function: &CStr) -> bool {
        // SAFETY: `function` is a valid NUL-terminated name for the call.
        unsafe { obs_graphics_context_valid(function.as_ptr()) }
    }

    fn object_valid(&mut self, object: Self::Graphics, function: &CStr, name: &CStr) -> bool {
        // SAFETY: the adapters read neither pointer past its NUL.
        unsafe { obs_graphics_context_object_valid(object, function.as_ptr(), name.as_ptr()) }
    }

    fn alloc(&mut self) -> Self::Graphics {
        // SAFETY: returns a zeroed context or NULL, as the C does.
        unsafe { obs_graphics_context_alloc() }
    }

    fn free(&mut self, graphics: Self::Graphics) {
        // SAFETY: `graphics` came from `alloc` and is freed once here.
        unsafe { obs_graphics_context_free(graphics) };
    }

    fn init_mutex_values(&mut self, graphics: Self::Graphics) {
        // SAFETY: `graphics` is live storage from `alloc`.
        unsafe { obs_graphics_context_init_mutex_values(graphics) };
    }

    fn open_module(&mut self, graphics: Self::Graphics, module: Self::Name) -> bool {
        // SAFETY: `module` is the caller's NUL-terminated name or NULL.
        unsafe { obs_graphics_context_open_module(graphics, module) }
    }

    fn module(&self, graphics: Self::Graphics) -> Option<Self::Module> {
        // SAFETY: reads one field of a live context.
        optional(unsafe { obs_graphics_context_module(graphics) })
    }

    fn close_module(&mut self, module: Self::Module) {
        // SAFETY: `module` was returned by `open_module`.
        unsafe { obs_graphics_context_close_module(module) };
    }

    fn load_imports(&mut self, graphics: Self::Graphics, module: Self::Name) -> bool {
        // SAFETY: the context is live and `module` is the caller's name or NULL.
        unsafe { obs_graphics_context_load_imports(graphics, module) }
    }

    fn device_create(&mut self, graphics: Self::Graphics, adapter: u32) -> i32 {
        // SAFETY: the context has a module and an exports table by now.
        unsafe { obs_graphics_context_device_create(graphics, adapter) }
    }

    fn store(&mut self, graphics: Self::Graphics) {
        // SAFETY: `out` is the pointer `gs_create` was given, written once.
        unsafe { obs_graphics_context_store(self.out, graphics) };
    }

    fn device_max_texture_size(&self, graphics: Self::Graphics) -> u32 {
        // SAFETY: the device exists once `device_create` succeeded.
        unsafe { obs_graphics_context_device_max_texture_size(graphics) }
    }

    fn set_image_max_texture_size(&mut self, size: u32) {
        // SAFETY: no pointers involved.
        unsafe { obs_graphics_context_set_image_max_texture_size(size) };
    }

    fn init_image_deps(&mut self) {
        // SAFETY: no pointers involved.
        unsafe { obs_graphics_context_init_image_deps() };
    }

    fn free_image_deps(&mut self) {
        // SAFETY: releasing what `init_image_deps` took.
        unsafe { obs_graphics_context_free_image_deps() };
    }

    fn init_matrix_stack(&mut self, graphics: Self::Graphics) {
        // SAFETY: `graphics` is live storage from `alloc`.
        unsafe { obs_graphics_context_init_matrix_stack(graphics) };
    }

    fn device_enter_context(&mut self, graphics: Self::Graphics) {
        // SAFETY: the device exists once `device_create` succeeded.
        unsafe { obs_graphics_context_device_enter_context(graphics) };
    }

    fn device_leave_context(&mut self, graphics: Self::Graphics) {
        // SAFETY: balances one `device_enter_context`.
        unsafe { obs_graphics_context_device_leave_context(graphics) };
    }

    fn init_immediate_vb(&mut self, graphics: Self::Graphics) -> bool {
        // SAFETY: the device is entered and the exports table is loaded.
        unsafe { obs_graphics_context_init_immediate_vb(graphics) }
    }

    fn init_sprite_vbs(&mut self, graphics: Self::Graphics) -> bool {
        // SAFETY: the device is entered and the exports table is loaded.
        unsafe { obs_graphics_context_init_sprite_vbs(graphics) }
    }

    fn init_mutex(&mut self, graphics: Self::Graphics) -> bool {
        // SAFETY: `graphics` is live storage from `alloc`.
        unsafe { obs_graphics_context_init_mutex(graphics) }
    }

    fn init_effect_mutex(&mut self, graphics: Self::Graphics) -> bool {
        // SAFETY: `graphics` is live storage from `alloc`.
        unsafe { obs_graphics_context_init_effect_mutex(graphics) }
    }

    fn set_blend_state(&mut self, graphics: Self::Graphics) {
        // SAFETY: the device is entered and the exports table is loaded.
        unsafe { obs_graphics_context_set_blend_state(graphics) };
    }

    fn has_device(&self, graphics: Self::Graphics) -> bool {
        // SAFETY: reads one field of a live context.
        unsafe { obs_graphics_context_has_device(graphics) }
    }

    fn first_effect(&self, graphics: Self::Graphics) -> Option<Self::Effect> {
        // SAFETY: reads one field of a live context.
        optional(unsafe { obs_graphics_context_first_effect(graphics) })
    }

    fn next_effect(&self, effect: Self::Effect) -> Option<Self::Effect> {
        // SAFETY: `effect` is a live cached effect.
        optional(unsafe { obs_graphics_context_next_effect(effect) })
    }

    fn destroy_effect(&mut self, effect: Self::Effect) {
        // SAFETY: `effect` is a live cached effect, destroyed once.
        unsafe { obs_graphics_context_destroy_effect(effect) };
    }

    fn destroy_subregion(&mut self, graphics: Self::Graphics) {
        // SAFETY: called with the device entered, as the C does.
        unsafe { obs_graphics_context_destroy_subregion(graphics) };
    }

    fn destroy_sprite(&mut self, graphics: Self::Graphics, index: usize) {
        // SAFETY: `index` is below `SPRITE_BUFFER_COUNT`.
        unsafe { obs_graphics_context_destroy_sprite(graphics, index) };
    }

    fn destroy_immediate(&mut self, graphics: Self::Graphics) {
        // SAFETY: called with the device entered, as the C does.
        unsafe { obs_graphics_context_destroy_immediate(graphics) };
    }

    fn device_destroy(&mut self, graphics: Self::Graphics) {
        // SAFETY: the device exists and the exports table is loaded.
        unsafe { obs_graphics_context_device_destroy(graphics) };
    }

    fn destroy_mutex(&mut self, graphics: Self::Graphics) {
        // SAFETY: the mutex was initialized by `init_mutex` or zeroed.
        unsafe { obs_graphics_context_destroy_mutex(graphics) };
    }

    fn destroy_effect_mutex(&mut self, graphics: Self::Graphics) {
        // SAFETY: the mutex was initialized by `init_effect_mutex` or zeroed.
        unsafe { obs_graphics_context_destroy_effect_mutex(graphics) };
    }

    fn free_matrix_stack(&mut self, graphics: Self::Graphics) {
        // SAFETY: frees the array the context owns, then zeroes it.
        unsafe { obs_graphics_context_free_matrix_stack(graphics) };
    }

    fn free_viewport_stack(&mut self, graphics: Self::Graphics) {
        // SAFETY: frees the array the context owns, then zeroes it.
        unsafe { obs_graphics_context_free_viewport_stack(graphics) };
    }

    fn free_blend_state_stack(&mut self, graphics: Self::Graphics) {
        // SAFETY: frees the array the context owns, then zeroes it.
        unsafe { obs_graphics_context_free_blend_state_stack(graphics) };
    }

    fn check_lock_order(&mut self) {
        if let Some(violation) = lock_order::violation() {
            report(&violation);
        }
    }

    fn lock(&mut self, graphics: Self::Graphics) {
        // SAFETY: locks the context's own mutex.
        unsafe { obs_graphics_context_lock(graphics) };
    }

    fn unlock(&mut self, graphics: Self::Graphics) {
        // SAFETY: balances one `lock` on the same context.
        unsafe { obs_graphics_context_unlock(graphics) };
    }

    fn ref_inc(&mut self, graphics: Self::Graphics) {
        // SAFETY: atomic increment of the context's reference count.
        unsafe { obs_graphics_context_ref_inc(graphics) };
    }

    fn ref_dec(&mut self, graphics: Self::Graphics) -> i64 {
        // SAFETY: atomic decrement of the context's reference count.
        unsafe { obs_graphics_context_ref_dec(graphics) as i64 }
    }
}

fn live() -> Live {
    Live {
        out: ptr::null_mut(),
    }
}

/// Create a graphics context from a backend module and adapter.
/// # Safety
/// `pgraphics` must be writable; `module` must be a NUL-terminated path or
/// NULL. The returned context is owned by the caller and released by
/// `gs_destroy`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_create(
    pgraphics: *mut *mut c_void,
    module: *const c_char,
    adapter: u32,
) -> c_int {
    context::create(&mut Live { out: pgraphics }, module, adapter)
}

/// Destroy a graphics context and release its device and buffers.
/// # Safety
/// `graphics` must come from `gs_create` and not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_destroy(graphics: *mut c_void) {
    context::destroy(&mut live(), graphics);
}

/// Make `graphics` this thread's current context.
/// # Safety
/// `graphics` must be a live context created by `gs_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_enter_context(graphics: *mut c_void) {
    context::enter_context(&mut live(), graphics);
}

/// Leave this thread's current context.
/// # Safety
/// Each call must balance one `gs_enter_context` on this thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_leave_context() {
    context::leave_context(&mut live());
}

/// This thread's current context, or NULL.
/// # Safety
/// The returned pointer is borrowed; it stays valid until the context is
/// destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_get_context() -> *mut c_void {
    context::get_context(&live()).unwrap_or(ptr::null_mut())
}
