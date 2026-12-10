//! `obs_gpu_owner_push()` / `obs_gpu_owner_pop()` and `gpu_memory_hook`
//! (#6470), hidden in libobs (`obs-internal.h`, `rust-hidden.d`). What they
//! do is the safe core's ([`crate::gpu_owner`]). The owner is this thread's
//! (a `thread_local!`, as the C's `THREAD_LOCAL`), NULL on a new thread.
//! The owner's name stays C behind the private adapter of
//! `libobs/obs-gpu-owner-fields.c.h`; its plugin is obs-source's
//! `obs_source_get_owner_mod_name()` and the table the source profiler's
//! own `source_profiler_gpu_create()` / `_destroy()`. They go through
//! [`Calls`], so the Tier 3 probe can run the same `created` body over
//! recording stand-ins.
use core::cell::Cell;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::source_profiler::{source_profiler_gpu_create, source_profiler_gpu_destroy};
use crate::gpu_owner::{self as owner, Table};

unsafe extern "C" {
    fn obs_gpu_owner_name(source: *const c_void) -> *const c_char;
    fn obs_source_get_owner_mod_name(source: *const c_void) -> *const c_char;
}

thread_local! {
    static OWNER: Cell<*mut c_void> = const { Cell::new(ptr::null_mut()) };
}

/// # Safety
/// None beyond the C's: `source` is only stored.
#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_owner_push(source: *mut c_void) -> *mut c_void {
    // RED stub (#6470): stores nothing.
    let _ = (source, owner::push::<u8>);
    ptr::null_mut()
}

/// # Safety
/// None beyond the C's: `previous` is only stored.
#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_owner_pop(previous: *mut c_void) {
    // RED stub (#6470): restores nothing.
    let _ = (previous, owner::pop::<u8>);
}

/// This thread's owner, NULL when there is none.
pub fn current() -> *mut c_void {
    OWNER.with(Cell::get)
}

/// The libobs calls `created` makes.
pub trait Calls {
    /// `owner->context.name`.
    ///
    /// # Safety
    /// `owner` is a live source.
    unsafe fn name(&mut self, owner: *const c_void) -> *const c_char;
    /// `obs_source_get_owner_mod_name(owner)`.
    ///
    /// # Safety
    /// `owner` is a live source.
    unsafe fn plugin(&mut self, owner: *const c_void) -> *const c_char;
    /// `source_profiler_gpu_create(resource, owner, name, plugin, bytes)`.
    ///
    /// # Safety
    /// `name` and `plugin` are NULL or NUL-terminated and live for the call.
    unsafe fn create(
        &mut self,
        resource: *const c_void,
        owner: *const c_void,
        name: *const c_char,
        plugin: *const c_char,
        bytes: u64,
    );
}

/// libobs's own.
pub struct Libobs;

impl Calls for Libobs {
    unsafe fn name(&mut self, owner: *const c_void) -> *const c_char {
        // SAFETY: forwarded from this function's contract.
        unsafe { obs_gpu_owner_name(owner) }
    }

    unsafe fn plugin(&mut self, owner: *const c_void) -> *const c_char {
        // SAFETY: forwarded from this function's contract.
        unsafe { obs_source_get_owner_mod_name(owner) }
    }

    unsafe fn create(
        &mut self,
        resource: *const c_void,
        owner: *const c_void,
        name: *const c_char,
        plugin: *const c_char,
        bytes: u64,
    ) {
        // SAFETY: forwarded from this function's contract.
        unsafe { source_profiler_gpu_create(resource, owner, name, plugin, bytes) }
    }
}

/// The safe core's view of [`Calls`].
struct Bridge<'a, C>(&'a mut C);

impl<C: Calls> Table for Bridge<'_, C> {
    type Source = *const c_void;
    type Resource = *const c_void;

    fn create_owned(&mut self, resource: *const c_void, owner: *const c_void, bytes: u64) {
        // SAFETY: an owner is pushed only by a source callback running on
        // this thread, so it is live; the name and plugin are the source's
        // own and live for the call.
        unsafe {
            let name = self.0.name(owner);
            let plugin = self.0.plugin(owner);
            self.0.create(resource, owner, name, plugin, bytes);
        }
    }

    fn create_core(&mut self, resource: *const c_void, bytes: u64) {
        // SAFETY: NULL name and plugin.
        unsafe {
            self.0
                .create(resource, ptr::null(), ptr::null(), ptr::null(), bytes);
        }
    }
}

/// `gpu_memory_created()` over `calls`, with `owner` as the thread's owner.
///
/// # Safety
/// `owner` is NULL or a live source.
pub unsafe fn gpu_memory_created_with<C: Calls>(
    calls: &mut C,
    owner: *const c_void,
    resource: *const c_void,
    bytes: u64,
) {
    // RED stub (#6470): files nothing.
    let _ = (
        calls,
        owner,
        resource,
        bytes,
        owner::created::<Bridge<'_, C>>,
    );
}

unsafe extern "C" fn gpu_memory_created(resource: *const c_void, bytes: u64) {
    // SAFETY: the thread's owner is live while its callback runs.
    unsafe { gpu_memory_created_with(&mut Libobs, current(), resource, bytes) }
}

/// `struct gs_memory_hook` (`graphics/graphics-internal.h`).
#[repr(C)]
pub struct GsMemoryHook {
    /// After the device made `resource` of `bytes`.
    pub created: Option<unsafe extern "C" fn(resource: *const c_void, bytes: u64)>,
    /// Before the device frees `resource`.
    pub destroyed: Option<unsafe extern "C" fn(resource: *const c_void)>,
}

/// The hook `obs_init_graphics()` installs.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static gpu_memory_hook: GsMemoryHook = GsMemoryHook {
    created: Some(gpu_memory_created),
    destroyed: Some(source_profiler_gpu_destroy),
};
