//! The control block itself (#7689): `struct obs_weak_object` and its
//! per-type twins (`obs_weak_source`, `obs_weak_output`, `obs_weak_encoder`,
//! `obs_weak_service`, `obs_weak_canvas`), which all have this layout. The
//! per-type exports are thin calls into here.
//!
//! Rust allocates and frees the block, with libobs's own allocator (the Rust
//! `bmem` port) and not with `Box`: C tests build blocks with `bzalloc()` and
//! let libobs free them, and the C reference frees with `bfree()`.
//!
//! `context.control` stays in the C context, read through one accessor,
//! `obs_object_ref_control()`. The context is the first member of every
//! object, so an object pointer is a context pointer.
use crate::control_block::{self, CoreCheck, Counts, Object, references};
use crate::ffi::core_initialized::obs_initialized;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::{align_of, offset_of, size_of};
use core::ptr::{NonNull, null_mut};
use obs_util::ffi::bmem::{bfree, bmalloc};

/// One control block. Opaque to every other module.
#[repr(C)]
pub struct ControlBlock {
    counts: Counts,
    /// The object, set when the block is made and never changed.
    object: *mut c_void,
}

unsafe extern "C" {
    fn obs_object_ref_control(object: *const c_void) -> *mut ControlBlock;
    fn obs_object_ref_destroy(object: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

const LOG_WARNING: c_int = 200;

impl ControlBlock {
    /// Size and alignment of the block, then the offsets of its counts and
    /// its object, for the layout test.
    pub const LAYOUT: [usize; 4] = [
        size_of::<Self>(),
        align_of::<Self>(),
        offset_of!(Self, counts),
        offset_of!(Self, object),
    ];

    /// A block that names `object`, with one strong and one weak reference.
    pub fn allocate(object: *mut c_void) -> *mut Self {
        // SAFETY: bmalloc() returns a suitably aligned allocation of this
        // size or does not return, and nobody else has it yet.
        unsafe {
            let block: *mut Self = bmalloc(size_of::<Self>()).cast();
            block.write(Self {
                counts: Counts::new(0, 0),
                object,
            });
            block
        }
    }

    /// Free the block after its last weak reference.
    ///
    /// # Safety
    /// `block` came from [`Self::allocate`] or from C `bmalloc()`, and nobody
    /// uses it any more.
    pub unsafe fn free(block: NonNull<Self>) {
        // SAFETY: by contract.
        unsafe { bfree(block.as_ptr().cast()) }
    }

    /// # Safety
    /// The caller's reference keeps the block alive while it uses the counts.
    pub unsafe fn counts<'a>(block: NonNull<Self>) -> &'a Counts {
        // SAFETY: by contract. Only the atomics are borrowed, which C also
        // accesses atomically.
        unsafe { &(*block.as_ptr()).counts }
    }

    /// # Safety
    /// `block` is alive.
    unsafe fn object(block: NonNull<Self>) -> *mut c_void {
        // SAFETY: by contract; the field never changes.
        unsafe { (*block.as_ptr()).object }
    }
}

/// The block of a live object; NULL for NULL.
///
/// # Safety
/// A non-NULL `object` is alive.
unsafe fn control(object: *const c_void) -> *mut ControlBlock {
    if object.is_null() {
        return null_mut();
    }
    // SAFETY: by contract, and NULL was rejected.
    unsafe { obs_object_ref_control(object) }
}

/// `obs_weak_*_addref()`.
///
/// # Safety
/// The caller holds a reference that keeps a non-NULL `weak` alive.
pub unsafe fn weak_addref(weak: *mut ControlBlock) {
    if let Some(weak) = NonNull::new(weak) {
        // SAFETY: by contract.
        unsafe { ControlBlock::counts(weak) }.weak_addref();
    }
}

/// `obs_weak_*_release()`.
///
/// # Safety
/// The caller gives up one weak reference to a non-NULL `weak`.
pub unsafe fn weak_release(weak: *mut ControlBlock) {
    if let Some(weak) = NonNull::new(weak)
        // SAFETY: by contract the reference is still held here.
        && unsafe { ControlBlock::counts(weak) }.weak_release()
    {
        // SAFETY: that was the last reference.
        unsafe { ControlBlock::free(weak) };
    }
}

/// `obs_*_get_weak_*()`: the object's block with one more weak reference.
///
/// # Safety
/// A non-NULL `object` is alive throughout the call.
pub unsafe fn get_weak(object: *mut c_void) -> *mut ControlBlock {
    // SAFETY: by contract; the object keeps its block alive.
    unsafe {
        let weak = control(object);
        weak_addref(weak);
        weak
    }
}

/// `obs_weak_*_get_*()`: the named object with one more strong reference, or
/// NULL when its last one is gone. A block that names NULL still counts.
///
/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
pub unsafe fn upgrade(weak: *mut ControlBlock) -> *mut c_void {
    match NonNull::new(weak) {
        // SAFETY: by contract.
        Some(weak) if unsafe { ControlBlock::counts(weak) }.try_upgrade() => unsafe {
            ControlBlock::object(weak)
        },
        _ => null_mut(),
    }
}

/// `obs_*_get_ref()`.
///
/// # Safety
/// A non-NULL `object` is alive throughout the call.
pub unsafe fn get_ref(object: *mut c_void) -> *mut c_void {
    // SAFETY: by contract; the object keeps its block alive.
    unsafe { upgrade(control(object)) }
}

/// `obs_weak_*_expired()`: true for NULL.
///
/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
pub unsafe fn expired(weak: *mut ControlBlock) -> bool {
    // SAFETY: by contract.
    NonNull::new(weak).is_none_or(|weak| unsafe { ControlBlock::counts(weak) }.expired())
}

/// `obs_weak_*_references_*()`. `object` is only compared.
///
/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
pub unsafe fn names(weak: *mut ControlBlock, object: *const c_void) -> bool {
    // SAFETY: by contract.
    let named = NonNull::new(weak).map(|weak| unsafe { ControlBlock::object(weak) }.addr());
    references(named, object.addr())
}

/// A strong reference that is being given back.
struct Handle {
    object: *mut c_void,
    warning: &'static CStr,
}

impl Object for Handle {
    type Control = NonNull<ControlBlock>;
    fn is_null(&self) -> bool {
        self.object.is_null()
    }
    fn core_alive(&mut self) -> bool {
        // SAFETY: callers synchronize core startup and shutdown, as in C.
        unsafe { obs_initialized() }
    }
    fn warn_shutdown(&mut self) {
        // SAFETY: every caller passes a static format without conversions. It
        // is the format itself because log handlers compare that, as in C.
        unsafe { blog(LOG_WARNING, self.warning.as_ptr()) };
    }
    fn control(&mut self) -> Option<Self::Control> {
        // SAFETY: the caller of `release` holds a strong reference.
        NonNull::new(unsafe { control(self.object) })
    }
    fn counts(&self, control: Self::Control) -> &Counts {
        // SAFETY: the reference being given back keeps the block alive, and
        // after the destroy the object's own weak reference does.
        unsafe { ControlBlock::counts(control) }
    }
    fn destroy(&mut self) {
        // SAFETY: the last strong reference is gone, so this runs once. It
        // may free the object, which is not used again.
        unsafe { obs_object_ref_destroy(self.object) };
    }
    fn free(&mut self, control: Self::Control) {
        // SAFETY: called once, for the last weak reference.
        unsafe { ControlBlock::free(control) };
    }
}

/// `obs_*_release()`: the last reference runs the `context.destroy` that
/// `obs_context_init_control()` stored. `warning` is logged when `check`
/// finds the core shut down.
///
/// # Safety
/// The caller gives up one strong reference to a non-NULL `object`.
pub unsafe fn release(object: *mut c_void, check: CoreCheck, warning: &'static CStr) {
    control_block::release(&mut Handle { object, warning }, check);
}
