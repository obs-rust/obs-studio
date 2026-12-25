//! Borrow the parent field through C's private layout after checking the item.
use core::ffi::c_void;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicPtr, Ordering};

unsafe extern "C" {
    fn obs_sceneitem_parent_fields(item: *const c_void) -> *const *mut c_void;
}

/// The item's parent field. It is written under the scene's full lock
/// (`item_link::store_parent`), and read without it too.
///
/// # Safety
/// The item must be live for as long as the result is used.
pub(super) unsafe fn parent_field<'a>(item: NonNull<c_void>) -> &'a AtomicPtr<c_void> {
    // SAFETY: the item is live, so its parent field is an aligned pointer that
    // C allocated writable and writes only before the item is shared.
    unsafe { AtomicPtr::from_ptr(obs_sceneitem_parent_fields(item.as_ptr()).cast_mut()) }
}

/// `item->parent` (NULL for a NULL item), for a caller that may not hold the
/// scene's lock. Another thread can move or remove the item meanwhile (#7738),
/// so read it again under the lock before relying on it.
///
/// # Safety
/// A non-null item must be live.
pub(super) unsafe fn peek(item: *mut c_void) -> *mut c_void {
    NonNull::new(item).map_or(core::ptr::null_mut(), |item| {
        // SAFETY: the item is live for this read.
        unsafe { parent_field(item) }.load(Ordering::Acquire)
    })
}

/// # Safety
/// A non-null item must be live and readable under the original C contract.
/// The returned scene is borrowed; this call does not acquire a reference.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_get_scene(item: *const c_void) -> *mut c_void {
    let value = NonNull::new(item.cast_mut()).map(|item| {
        // SAFETY: the caller keeps the non-null item and its parent field readable.
        unsafe { peek(item.as_ptr()) }
    });
    crate::item_parent_getter::parent(value)
}
