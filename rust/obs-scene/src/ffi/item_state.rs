//! The owner of a scene item's removed flag, active reference count and user
//! visibility (#7704, step 1). RED stub: nothing is created, read or written.
use core::ffi::{c_long, c_void};

/// Give a new item its state (stub).
///
/// # Safety
/// `item` is a live scene item no other thread can see yet, with a NULL slot.
pub unsafe fn create(_item: *mut c_void) {}

/// Free the item's state (stub).
///
/// # Safety
/// `item` is a scene item whose last reference is gone, not yet freed.
pub unsafe fn destroy(_item: *mut c_void) {}

/// `item->removed` (stub).
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn removed(_item: *const c_void) -> bool {
    false
}

/// `os_atomic_store_bool(&item->removed, true)` (stub).
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn set_removed(_item: *mut c_void) {}

/// `os_atomic_load_long(&item->active_refs)` (stub).
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn active_refs(_item: *const c_void) -> c_long {
    0
}

/// `os_atomic_inc_long()` / `os_atomic_dec_long()` (stub).
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn add_active_refs(_item: *mut c_void, _delta: c_long) -> c_long {
    0
}

/// `os_atomic_set_long(&item->active_refs, refs)` (stub).
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn set_active_refs(_item: *mut c_void, _refs: c_long) {}

/// `os_atomic_load_bool(&item->user_visible)` (stub).
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn user_visible(_item: *const c_void) -> bool {
    false
}

/// `os_atomic_set_bool(&item->user_visible, visible)` (stub).
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn set_user_visible(_item: *mut c_void, _visible: bool) {}
