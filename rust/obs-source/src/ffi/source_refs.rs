//! `obs_source_addref()`, `obs_source_release()`, `obs_source_get_ref()` and
//! `obs_weak_source_get_source()` (`libobs/obs-source-refs.c.h`), over the
//! shared control block. The block, the core check and the destroy come from
//! the source's own adapters in `obs-source-refs-fields.c.h`: the Tier 3 view
//! tests pass stand-in sources through these entries, and hook in there.
use core::ffi::{c_char, c_int, c_void};
use core::ptr::{NonNull, null_mut};
use obs_core::control_block::{self as rule, CoreCheck, Counts, Object};
use obs_core::ffi::control_block::{self, ControlBlock};

unsafe extern "C" {
    fn obs_source_refs_control(source: *mut c_void) -> *mut ControlBlock;
    fn obs_source_refs_core_alive() -> bool;
    fn obs_source_refs_destroy(source: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// `LOG_WARNING`.
const LOG_WARNING: c_int = 200;

/// A source handle.
struct Source(*mut c_void);

impl Object for Source {
    type Control = NonNull<ControlBlock>;
    fn is_null(&self) -> bool {
        self.0.is_null()
    }
    fn core_alive(&mut self) -> bool {
        // SAFETY: reads the core pointer; callers synchronize shutdown, as in C.
        unsafe { obs_source_refs_core_alive() }
    }
    fn warn_shutdown(&mut self) {
        // SAFETY: static NUL-terminated format with no conversions.
        unsafe {
            blog(
                LOG_WARNING,
                c"Tried to release a source when the OBS core is shut down!".as_ptr(),
            );
        }
    }
    fn control(&mut self) -> Option<Self::Control> {
        if self.is_null() {
            return None;
        }
        // SAFETY: the callers below pass a live source, and NULL was rejected.
        NonNull::new(unsafe { obs_source_refs_control(self.0) })
    }
    fn counts(&self, control: Self::Control) -> &Counts {
        // SAFETY: the caller's reference keeps the block alive, and after the
        // destroy the source's own weak reference does.
        unsafe { ControlBlock::counts(control) }
    }
    fn destroy(&mut self) {
        // SAFETY: the last strong reference is gone, so this runs once. The
        // source is not used again.
        unsafe { obs_source_refs_destroy(self.0) }
    }
    fn free(&mut self, control: Self::Control) {
        // SAFETY: called once, for the last weak reference.
        unsafe { ControlBlock::free(control) }
    }
}

/// # Safety
/// The caller holds a strong reference to a non-NULL source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_addref(source: *mut c_void) {
    let mut source = Source(source);
    if let Some(control) = source.control() {
        source.counts(control).addref();
    }
}

/// # Safety
/// The caller gives up one strong reference to a non-NULL source; the last
/// one destroys it. Callers synchronize core shutdown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_release(source: *mut c_void) {
    rule::release(&mut Source(source), CoreCheck::AfterNull);
}

/// # Safety
/// A non-NULL source is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_ref(source: *mut c_void) -> *mut c_void {
    let control = Source(source).control().map_or(null_mut(), NonNull::as_ptr);
    // SAFETY: the source keeps its block alive.
    unsafe { control_block::upgrade(control) }
}

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_source_get_source(weak: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::upgrade(weak.cast()) }
}
