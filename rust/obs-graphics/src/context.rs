//! The graphics context lifecycle from `graphics-context.c.h`: `gs_create`,
//! `gs_destroy`, `gs_enter_context`, `gs_leave_context` and `gs_get_context`.
//! The context struct, its device, the exports table, the mutexes, the matrix
//! and viewport stacks, the cached effect list and the immediate and sprite
//! buffers stay in C behind [`Host`]; the order of the steps, the error codes
//! and the reference count are here. [`get_context`] is the thread's current
//! context, which the C keeps in one thread-local pointer.
use std::ffi::CStr;

pub const GS_SUCCESS: i32 = 0;
pub const GS_ERROR_FAIL: i32 = -1;
pub const GS_ERROR_MODULE_NOT_FOUND: i32 = -2;

/// The static sprite buffers, indexed by flip bits (`GS_SPRITE_BUFFER_COUNT`).
pub const SPRITE_BUFFER_COUNT: usize = 4;

/// The C fields one graphics context is made of.
pub trait Host {
    /// The context struct (`struct graphics_subsystem`).
    type Graphics: Copy + PartialEq;
    /// The loaded graphics module.
    type Module: Copy;
    /// A cached effect.
    type Effect: Copy;
    /// The module name exactly as `gs_create` received it.
    type Name: Copy;

    /// This thread's current context, if any.
    fn context(&self) -> Option<Self::Graphics>;
    fn set_context(&mut self, graphics: Option<Self::Graphics>);

    /// `gs_valid()`: logs and returns false when no context is current.
    fn valid(&mut self, function: &CStr) -> bool;
    /// `gs_obj_valid()`: logs and returns false when `object` is absent.
    fn object_valid(&mut self, object: Self::Graphics, function: &CStr, name: &CStr) -> bool;

    fn alloc(&mut self) -> Self::Graphics;
    fn free(&mut self, graphics: Self::Graphics);
    fn init_mutex_values(&mut self, graphics: Self::Graphics);

    fn open_module(&mut self, graphics: Self::Graphics, module: Self::Name) -> bool;
    fn module(&self, graphics: Self::Graphics) -> Option<Self::Module>;
    fn close_module(&mut self, module: Self::Module);
    fn load_imports(&mut self, graphics: Self::Graphics, module: Self::Name) -> bool;

    fn device_create(&mut self, graphics: Self::Graphics, adapter: u32) -> i32;
    /// Store the finished context at the pointer `gs_create` was given.
    fn store(&mut self, graphics: Self::Graphics);
    fn device_max_texture_size(&self, graphics: Self::Graphics) -> u32;
    fn set_image_max_texture_size(&mut self, size: u32);
    fn init_image_deps(&mut self);
    fn free_image_deps(&mut self);

    fn init_matrix_stack(&mut self, graphics: Self::Graphics);
    fn device_enter_context(&mut self, graphics: Self::Graphics);
    fn device_leave_context(&mut self, graphics: Self::Graphics);
    fn init_immediate_vb(&mut self, graphics: Self::Graphics) -> bool;
    fn init_sprite_vbs(&mut self, graphics: Self::Graphics) -> bool;
    fn init_mutex(&mut self, graphics: Self::Graphics) -> bool;
    fn init_effect_mutex(&mut self, graphics: Self::Graphics) -> bool;
    fn set_blend_state(&mut self, graphics: Self::Graphics);

    fn has_device(&self, graphics: Self::Graphics) -> bool;
    fn first_effect(&self, graphics: Self::Graphics) -> Option<Self::Effect>;
    fn next_effect(&self, effect: Self::Effect) -> Option<Self::Effect>;
    fn destroy_effect(&mut self, effect: Self::Effect);
    fn destroy_subregion(&mut self, graphics: Self::Graphics);
    fn destroy_sprite(&mut self, graphics: Self::Graphics, index: usize);
    fn destroy_immediate(&mut self, graphics: Self::Graphics);
    fn device_destroy(&mut self, graphics: Self::Graphics);

    fn destroy_mutex(&mut self, graphics: Self::Graphics);
    fn destroy_effect_mutex(&mut self, graphics: Self::Graphics);
    fn free_matrix_stack(&mut self, graphics: Self::Graphics);
    fn free_viewport_stack(&mut self, graphics: Self::Graphics);
    fn free_blend_state_stack(&mut self, graphics: Self::Graphics);

    fn lock(&mut self, graphics: Self::Graphics);
    fn unlock(&mut self, graphics: Self::Graphics);
    fn ref_inc(&mut self, graphics: Self::Graphics);
    /// One reference down; zero means the last one left the context.
    fn ref_dec(&mut self, graphics: Self::Graphics) -> i64;
}

/// Create a context on `module` and store it at the pointer the shim holds.
/// A failed step destroys the half-built context and returns its error code.
pub fn create<H: Host>(host: &mut H, module: H::Name, adapter: u32) -> i32 {
    let _ = (host, module, adapter);
    todo!()
}

pub fn destroy<H: Host>(host: &mut H, graphics: H::Graphics) {
    let _ = (host, graphics);
    todo!()
}

pub fn enter_context<H: Host>(host: &mut H, graphics: H::Graphics) {
    let _ = (host, graphics);
    todo!()
}

pub fn leave_context<H: Host>(host: &mut H) {
    let _ = host;
    todo!()
}

pub fn get_context<H: Host>(host: &H) -> Option<H::Graphics> {
    let _ = host;
    todo!()
}
