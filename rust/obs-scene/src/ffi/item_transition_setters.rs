//! Writable access through the existing real-header transition field adapter.
use super::item_bounds_getters::SceneItemPrefix;
use super::item_transition_getters::Fields;
use crate::item_transition_setters::Item;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_scene_item_transition_fields(item: *const c_void) -> Fields;
    fn obs_source_release(source: *mut c_void);
    fn obs_source_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_fields_lock(item: *const SceneItemPrefix) -> *mut c_void;
    fn obs_sceneitem_fields_unlock(scene: *mut c_void);
    fn obs_scene_audio_render_lock(scene: *mut c_void);
    fn obs_scene_audio_render_unlock(scene: *mut c_void);
}

/// Source lifetime and parent lock calls, injectable for differential tests.
pub trait Calls {
    /// # Safety
    /// `source` is a live reference owned by the selected item slot.
    unsafe fn release(source: *mut c_void);
    /// # Safety
    /// `source` satisfies the original obs_source_get_ref contract (including NULL).
    unsafe fn get_ref(source: *mut c_void) -> *mut c_void;
    /// # Safety
    /// `item` is a live item; its parent, if any, stays live until the unlock.
    unsafe fn lock(item: *mut c_void) -> *mut c_void;
    /// # Safety
    /// `parent` is exactly what the matching `lock` returned (NULL included).
    unsafe fn unlock(parent: *mut c_void);
    /// # Safety
    /// `parent` is what `lock` returned (NULL included), and `unlock` has not
    /// run yet.
    unsafe fn audio_lock(parent: *mut c_void);
    /// # Safety
    /// As `audio_lock`, whose lock this drops.
    unsafe fn audio_unlock(parent: *mut c_void);
}

/// Calls supplied by hybrid libobs.
pub enum Libobs {}
impl Calls for Libobs {
    unsafe fn release(source: *mut c_void) {
        // SAFETY: forwarded from the caller's source lifetime contract.
        unsafe { obs_source_release(source) }
    }
    unsafe fn get_ref(source: *mut c_void) -> *mut c_void {
        // SAFETY: forwarded from the caller's source lifetime contract.
        unsafe { obs_source_get_ref(source) }
    }
    unsafe fn lock(item: *mut c_void) -> *mut c_void {
        // SAFETY: a live item; C captures and locks its parent's video mutex.
        unsafe { obs_sceneitem_fields_lock(item.cast_const().cast()) }
    }
    unsafe fn unlock(parent: *mut c_void) {
        // SAFETY: the exact parent captured by the matching lock.
        unsafe { obs_sceneitem_fields_unlock(parent) }
    }
    unsafe fn audio_lock(parent: *mut c_void) {
        if !parent.is_null() {
            // SAFETY: the live parent whose video mutex the caller holds; C
            // locks its recursive audio mutex, the one of scene_audio_render().
            unsafe { obs_scene_audio_render_lock(parent) }
        }
    }
    unsafe fn audio_unlock(parent: *mut c_void) {
        if !parent.is_null() {
            // SAFETY: the parent whose audio mutex audio_lock locked.
            unsafe { obs_scene_audio_render_unlock(parent) }
        }
    }
}

struct BorrowedItem<C> {
    item: NonNull<c_void>,
    fields: Fields,
    calls: PhantomData<C>,
}
impl<C: Calls> Item for BorrowedItem<C> {
    type Source = NonNull<c_void>;
    type Parent = *mut c_void;
    fn transition(&self, show: bool) -> Option<Self::Source> {
        let field = if show {
            self.fields.show_transition
        } else {
            self.fields.hide_transition
        };
        // SAFETY: constructed only for a live item; read only the selected slot.
        NonNull::new(unsafe { *field })
    }
    fn release(&mut self, source: Self::Source) {
        // SAFETY: the slot owned this reference until it was replaced.
        unsafe { C::release(source.as_ptr()) }
    }
    fn get_ref(&mut self, source: Option<Self::Source>) -> Option<Self::Source> {
        // SAFETY: the original source contract is required by set_transition_with.
        NonNull::new(unsafe { C::get_ref(source.map_or(core::ptr::null_mut(), NonNull::as_ptr)) })
    }
    fn lock(&mut self) -> Self::Parent {
        // SAFETY: constructed only for a live item.
        unsafe { C::lock(self.item.as_ptr()) }
    }
    fn unlock(&mut self, parent: Self::Parent) {
        // SAFETY: the parent captured by `lock` above.
        unsafe { C::unlock(parent) }
    }
    fn audio_lock(&mut self, parent: &Self::Parent) {
        // SAFETY: the parent `lock` captured, still locked.
        unsafe { C::audio_lock(*parent) }
    }
    fn audio_unlock(&mut self, parent: &Self::Parent) {
        // SAFETY: the parent `audio_lock` locked.
        unsafe { C::audio_unlock(*parent) }
    }
    fn store_transition(&mut self, show: bool, source: Option<Self::Source>) {
        let field = if show {
            self.fields.show_transition
        } else {
            self.fields.hide_transition
        };
        // SAFETY: the real adapter addresses writable fields of the live mutable
        // item. No Rust field reference is held across release/get_ref callbacks.
        unsafe { *field.cast_mut() = source.map_or(core::ptr::null_mut(), NonNull::as_ptr) };
    }
    fn store_duration(&mut self, show: bool, duration: u32) {
        let field = if show {
            self.fields.show_duration
        } else {
            self.fields.hide_duration
        };
        // SAFETY: the adapter addresses a writable uint32_t in the live item.
        unsafe { *field.cast_mut() = duration };
    }
}

unsafe fn item<C>(item: *mut c_void) -> Option<BorrowedItem<C>> {
    NonNull::new(item).map(|item| {
        // SAFETY: NULL is excluded before forming addresses; caller supplies a
        // live mutable item under the original C synchronization contract.
        let fields = unsafe { obs_scene_item_transition_fields(item.as_ptr()) };
        BorrowedItem {
            item,
            fields,
            calls: PhantomData,
        }
    })
}

/// # Safety
/// Non-NULL item and source obey the original setter's lifetime contract; the
/// transition pointer itself is swapped under the parent's video and audio locks.
pub unsafe fn set_transition_with<C: Calls>(
    item_ptr: *mut c_void,
    show: bool,
    source: *mut c_void,
) {
    // SAFETY: caller supplies the original mutable-item contract.
    let mut item = unsafe { item::<C>(item_ptr) };
    crate::item_transition_setters::set_transition(item.as_mut(), show, NonNull::new(source));
}

/// # Safety
/// Non-NULL item and source obey the original setter's lifetime contract,
/// including source validity across release/get_ref.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_set_transition(
    item: *mut c_void,
    show: bool,
    source: *mut c_void,
) {
    // SAFETY: caller supplies the C setter contract; production uses libobs calls.
    unsafe { set_transition_with::<Libobs>(item, show, source) }
}

/// # Safety
/// A non-NULL item is live and writable under the original C setter contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_set_transition_duration(
    item_ptr: *mut c_void,
    show: bool,
    duration: u32,
) {
    // SAFETY: caller supplies the original mutable-item contract.
    let mut item = unsafe { item::<Libobs>(item_ptr) };
    crate::item_transition_setters::set_duration(item.as_mut(), show, duration);
}
