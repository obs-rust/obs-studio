//! The owner of a scene item's removed flag, active reference count and user
//! visibility (#7704, step 1): [`crate::item_state::ItemState`] behind the
//! `state` slot appended to `struct obs_scene_item`.
//!
//! `obs_scene_add_internal()` creates the state and `obs_sceneitem_release()`
//! frees it, just before the item itself. An item with a NULL slot, one a C
//! test built by hand, keeps its values in the C fields: every function here
//! then reads and writes those, as the original C did. With a state, the C
//! fields are only the mirror [`CFields`] writes.
//!
//! The C fields are reached through the layout-checked [`SceneItemPrefix`],
//! as raw pointers to one field each; the slot, which follows fields whose
//! size depends on the platform, through the one C accessor
//! `obs_sceneitem_state_slot()` (`libobs/obs-scene-item-state-fields.c.h`).
use super::item_state_getters::SceneItemPrefix;
use crate::item_state::{ItemState, Mirror};
use core::ffi::{c_long, c_void};
use core::ptr::addr_of_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};

unsafe extern "C" {
    fn obs_sceneitem_state_slot(item: *mut c_void) -> *mut *mut c_void;
}

/// The C fields of one item, the mirror of its state or, without a state,
/// the only store.
struct CFields(*mut SceneItemPrefix);

impl CFields {
    fn removed(&self) -> &AtomicBool {
        // SAFETY: a live item (the callers' contract); C reads and writes the
        // field only atomically.
        unsafe { AtomicBool::from_ptr(addr_of_mut!((*self.0).removed)) }
    }

    fn user_visible(&self) -> &AtomicBool {
        // SAFETY: as in `removed`.
        unsafe { AtomicBool::from_ptr(addr_of_mut!((*self.0).user_visible)) }
    }

    fn refs_ptr(&self) -> *mut c_long {
        // SAFETY: a live item; only the address is taken.
        unsafe { addr_of_mut!((*self.0).active_refs) }
    }

    /// `os_atomic_load_long()` on a C `long`, whose width is the host's.
    #[allow(
        clippy::unnecessary_cast,
        clippy::useless_conversion,
        reason = "a C `long` is `i64` or `i32` by host; each branch casts from the other"
    )]
    fn load_refs(&self) -> c_long {
        if size_of::<c_long>() == size_of::<i64>() {
            // SAFETY: a live, aligned 8-byte `long` that C accesses only
            // atomically; the value is a C `long`.
            (unsafe { AtomicI64::from_ptr(self.refs_ptr().cast()) }.load(Ordering::SeqCst))
                as c_long
        } else {
            // SAFETY: as above, 4 bytes.
            (unsafe { AtomicI32::from_ptr(self.refs_ptr().cast()) }.load(Ordering::SeqCst))
                as c_long
        }
    }

    #[allow(
        clippy::unnecessary_cast,
        reason = "a C `long` is `i64` or `i32` by host; each branch casts from the other"
    )]
    fn store_refs(&self, refs: c_long) {
        if size_of::<c_long>() == size_of::<i64>() {
            // SAFETY: as in `load_refs`; `refs` has the field's width.
            unsafe { AtomicI64::from_ptr(self.refs_ptr().cast()) }
                .store(refs as i64, Ordering::SeqCst);
        } else {
            // SAFETY: as in `load_refs`.
            unsafe { AtomicI32::from_ptr(self.refs_ptr().cast()) }
                .store(refs as i32, Ordering::SeqCst);
        }
    }

    /// `os_atomic_inc_long()` or `os_atomic_dec_long()`: the new count.
    #[allow(
        clippy::unnecessary_cast,
        reason = "a C `long` is `i64` or `i32` by host; each branch casts from the other"
    )]
    fn add_refs(&self, delta: c_long) -> c_long {
        if size_of::<c_long>() == size_of::<i64>() {
            // SAFETY: as in `load_refs`.
            let old = unsafe { AtomicI64::from_ptr(self.refs_ptr().cast()) }
                .fetch_add(delta as i64, Ordering::SeqCst);
            (old as c_long).wrapping_add(delta)
        } else {
            // SAFETY: as in `load_refs`.
            let old = unsafe { AtomicI32::from_ptr(self.refs_ptr().cast()) }
                .fetch_add(delta as i32, Ordering::SeqCst);
            (old as c_long).wrapping_add(delta)
        }
    }
}

impl Mirror for CFields {
    fn removed(&self, removed: bool) {
        CFields::removed(self).store(removed, Ordering::SeqCst);
    }

    fn active_refs(&self, refs: c_long) {
        self.store_refs(refs);
    }

    fn user_visible(&self, visible: bool) {
        CFields::user_visible(self).store(visible, Ordering::SeqCst);
    }
}

/// The item's state and its C fields.
struct Item {
    fields: CFields,
    state: Option<*const ItemState>,
}

impl Item {
    /// # Safety
    /// `item` is a live scene item.
    unsafe fn new(item: *const c_void) -> Self {
        let item = item.cast_mut();
        // SAFETY: a live item; the slot is written only before the item is
        // published and after its last reference is gone.
        let state = unsafe { obs_sceneitem_state_slot(item).read() };
        Self {
            fields: CFields(item.cast()),
            state: (!state.is_null()).then_some(state.cast_const().cast()),
        }
    }

    fn state(&self) -> Option<&ItemState> {
        // SAFETY: a non-null slot holds the `Box<ItemState>` `create` made,
        // which lives until `destroy`, after the item's last reference.
        self.state.map(|state| unsafe { &*state })
    }
}

/// Give a new item its state, mirrored into its C fields: not removed,
/// visible and with one active reference.
///
/// # Safety
/// `item` is a live scene item no other thread can see yet, with a NULL slot.
pub unsafe fn create(item: *mut c_void) {
    let fields = CFields(item.cast());
    let state = Box::into_raw(Box::new(ItemState::new(&fields)));
    // SAFETY: the caller's contract; the slot is the item's own.
    unsafe { obs_sceneitem_state_slot(item).write(state.cast()) };
}

/// Free the item's state, if it has one.
///
/// # Safety
/// `item` is a scene item whose last reference is gone, not yet freed.
pub unsafe fn destroy(item: *mut c_void) {
    // SAFETY: the caller's contract.
    let slot = unsafe { obs_sceneitem_state_slot(item) };
    // SAFETY: the item's own slot; nothing else reads it any more.
    let state = unsafe { slot.read() };
    if !state.is_null() {
        // SAFETY: `create` made it with `Box::into_raw`, and it is freed once.
        drop(unsafe { Box::from_raw(state.cast::<ItemState>()) });
        // SAFETY: as above.
        unsafe { slot.write(core::ptr::null_mut()) };
    }
}

/// `item->removed`.
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn removed(item: *const c_void) -> bool {
    // SAFETY: the caller's contract.
    let item = unsafe { Item::new(item) };
    match item.state() {
        Some(state) => state.removed(),
        None => item.fields.removed().load(Ordering::SeqCst),
    }
}

/// `os_atomic_store_bool(&item->removed, true)`.
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn set_removed(item: *mut c_void) {
    // SAFETY: the caller's contract.
    let item = unsafe { Item::new(item) };
    match item.state() {
        Some(state) => state.set_removed(&item.fields),
        None => Mirror::removed(&item.fields, true),
    }
}

/// `os_atomic_load_long(&item->active_refs)`.
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn active_refs(item: *const c_void) -> c_long {
    // SAFETY: the caller's contract.
    let item = unsafe { Item::new(item) };
    match item.state() {
        Some(state) => state.active_refs(),
        None => item.fields.load_refs(),
    }
}

/// `os_atomic_inc_long(&item->active_refs)` (`delta` 1) or
/// `os_atomic_dec_long()` (`delta` -1): the new count.
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn add_active_refs(item: *mut c_void, delta: c_long) -> c_long {
    // SAFETY: the caller's contract.
    let item = unsafe { Item::new(item) };
    match item.state() {
        Some(state) => state.add_active_refs(delta, &item.fields),
        None => item.fields.add_refs(delta),
    }
}

/// `os_atomic_set_long(&item->active_refs, refs)`.
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn set_active_refs(item: *mut c_void, refs: c_long) {
    // SAFETY: the caller's contract.
    let item = unsafe { Item::new(item) };
    match item.state() {
        Some(state) => state.set_active_refs(refs, &item.fields),
        None => item.fields.store_refs(refs),
    }
}

/// `os_atomic_load_bool(&item->user_visible)`.
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn user_visible(item: *const c_void) -> bool {
    // SAFETY: the caller's contract.
    let item = unsafe { Item::new(item) };
    match item.state() {
        Some(state) => state.user_visible(),
        None => item.fields.user_visible().load(Ordering::SeqCst),
    }
}

/// `os_atomic_set_bool(&item->user_visible, visible)`.
///
/// # Safety
/// `item` is a live scene item.
pub unsafe fn set_user_visible(item: *mut c_void, visible: bool) {
    // SAFETY: the caller's contract.
    let item = unsafe { Item::new(item) };
    match item.state() {
        Some(state) => state.set_user_visible(visible, &item.fields),
        None => Mirror::user_visible(&item.fields, visible),
    }
}
