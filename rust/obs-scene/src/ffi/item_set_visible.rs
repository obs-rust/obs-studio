//! C ABI for `libobs/obs-scene-item-set-visible.c.h`. The item is opaque
//! except for `parent` and `source`, read plainly through the layout-checked
//! state prefix as the C reads them. Every other operation goes through the
//! live adapter `libobs/obs-scene-item-set-visible-fields.c.h`, one C
//! function per operation the original made: the timestamp, the atomic
//! `user_visible` load and store, the item and group-child transitions, the
//! group enumeration, the atomic `active_refs` increment and decrement, the
//! active-child insert, the `item_visible` signal (its calldata stays in C),
//! the audio check, the queued audio action and the immediate visibility.
use super::item_parent_getter::peek;
use super::item_state_getters::SceneItemPrefix;
use crate::item_set_visible::{self, GroupChild, VisibleItem};
use core::ffi::{c_long, c_void};
use core::ptr::{self, NonNull};

type ChildCallback = unsafe extern "C" fn(*mut c_void, *mut SceneItemPrefix, *mut c_void) -> bool;

unsafe extern "C" {
    fn obs_sceneitem_set_visible_now() -> u64;
    fn obs_sceneitem_set_visible_user_visible(item: *mut SceneItemPrefix) -> bool;
    fn obs_sceneitem_set_visible_store_user_visible(item: *mut SceneItemPrefix, visible: bool);
    fn obs_sceneitem_set_visible_transition(item: *mut SceneItemPrefix, visible: bool);
    fn obs_sceneitem_set_visible_is_group(item: *mut SceneItemPrefix) -> bool;
    fn obs_sceneitem_set_visible_enum_group(
        item: *mut SceneItemPrefix,
        callback: ChildCallback,
        param: *mut c_void,
    );
    fn obs_sceneitem_set_visible_child_visible(item: *mut SceneItemPrefix) -> bool;
    fn obs_sceneitem_set_visible_inc_refs(item: *mut SceneItemPrefix) -> c_long;
    fn obs_sceneitem_set_visible_dec_refs(item: *mut SceneItemPrefix);
    fn obs_sceneitem_set_visible_add_active_child(
        scene: *mut c_void,
        item: *mut SceneItemPrefix,
    ) -> bool;
    fn obs_sceneitem_set_visible_signal(
        scene: *mut c_void,
        item: *mut SceneItemPrefix,
        visible: bool,
    );
    fn obs_sceneitem_set_visible_source_has_audio(source: *mut c_void) -> bool;
    fn obs_sceneitem_set_visible_push_action(
        item: *mut SceneItemPrefix,
        visible: bool,
        timestamp: u64,
    );
    fn obs_sceneitem_set_visible_apply(item: *mut SceneItemPrefix, visible: bool);
}

struct Child(NonNull<SceneItemPrefix>);
impl GroupChild for Child {
    fn visible(&self) -> bool {
        // SAFETY: a live child the group enumeration handed us.
        unsafe { obs_sceneitem_set_visible_child_visible(self.0.as_ptr()) }
    }
    fn do_transition(&mut self, visible: bool) {
        // SAFETY: the same live child.
        unsafe { obs_sceneitem_set_visible_transition(self.0.as_ptr(), visible) }
    }
}

/// The group enumeration callback (the original's `group_item_transition`):
/// `param` points at the requested visibility; NULL `param` or child is skipped.
unsafe extern "C" fn transition_child(
    _scene: *mut c_void,
    item: *mut SceneItemPrefix,
    param: *mut c_void,
) -> bool {
    if param.is_null() {
        return true;
    }
    // SAFETY: param is the `bool` set_visible passes, live for the enumeration.
    let visible = unsafe { param.cast::<bool>().read() };
    item_set_visible::transition_child(NonNull::new(item).map(Child).as_mut(), visible)
}

struct Item(NonNull<SceneItemPrefix>);
impl Item {
    fn ptr(&self) -> *mut SceneItemPrefix {
        self.0.as_ptr()
    }
}

impl VisibleItem for Item {
    fn now(&mut self) -> u64 {
        // SAFETY: os_gettime_ns() has no preconditions.
        unsafe { obs_sceneitem_set_visible_now() }
    }
    fn user_visible(&self) -> bool {
        // SAFETY: a live item; one atomic load.
        unsafe { obs_sceneitem_set_visible_user_visible(self.ptr()) }
    }
    fn has_parent(&self) -> bool {
        // SAFETY: a live item; one read of parent.
        !unsafe { peek(self.ptr().cast()) }.is_null()
    }
    fn do_transition(&mut self, visible: bool) {
        // SAFETY: a live item with a parent.
        unsafe { obs_sceneitem_set_visible_transition(self.ptr(), visible) }
    }
    fn is_group(&self) -> bool {
        // SAFETY: a live item.
        unsafe { obs_sceneitem_set_visible_is_group(self.ptr()) }
    }
    fn transition_group_children(&mut self, visible: bool) {
        let mut visible = visible;
        // SAFETY: a live group item; `visible` outlives the synchronous
        // enumeration, which hands the callback live children.
        unsafe {
            obs_sceneitem_set_visible_enum_group(
                self.ptr(),
                transition_child,
                ptr::addr_of_mut!(visible).cast(),
            )
        }
    }
    fn set_user_visible(&mut self, visible: bool) {
        // SAFETY: a live item; one atomic store.
        unsafe { obs_sceneitem_set_visible_store_user_visible(self.ptr(), visible) }
    }
    fn take_active_ref(&mut self) -> bool {
        // SAFETY: a live item; one atomic increment returning the new count.
        unsafe { obs_sceneitem_set_visible_inc_refs(self.ptr()) == 1 }
    }
    fn dec_active_refs(&mut self) {
        // SAFETY: a live item; one atomic decrement.
        unsafe { obs_sceneitem_set_visible_dec_refs(self.ptr()) }
    }
    fn add_active_child(&mut self) -> bool {
        // SAFETY: a live item whose parent scene and source the caller keeps.
        // It has no parent when another thread, or a handler of the
        // transition, removed it since the check (#7738).
        unsafe {
            let scene = peek(self.ptr().cast());
            !scene.is_null() && obs_sceneitem_set_visible_add_active_child(scene, self.ptr())
        }
    }
    fn signal_visible(&mut self, visible: bool) {
        // SAFETY: a live item, and its parent unless it was removed
        // meanwhile (#7738); no Rust reference crosses the
        // signal, whose handlers may touch the item.
        unsafe {
            let scene = peek(self.ptr().cast());
            if !scene.is_null() {
                obs_sceneitem_set_visible_signal(scene, self.ptr(), visible);
            }
        }
    }
    fn has_audio(&self) -> bool {
        // SAFETY: a live item; one plain read of source, as the C makes, and
        // the source stays live while the item holds it.
        unsafe {
            let source = ptr::addr_of!((*self.ptr()).source).read();
            obs_sceneitem_set_visible_source_has_audio(source)
        }
    }
    fn push_audio_action(&mut self, visible: bool, timestamp: u64) {
        // SAFETY: a live item; the adapter locks its actions mutex.
        unsafe { obs_sceneitem_set_visible_push_action(self.ptr(), visible, timestamp) }
    }
    fn set_visibility(&mut self, visible: bool) {
        // SAFETY: a live item with a parent, as obs_sceneitem_set_visibility needs.
        unsafe { obs_sceneitem_set_visible_apply(self.ptr(), visible) }
    }
}

/// Show or hide a scene item; false for NULL, an unchanged request, a
/// parentless item or a failed active-child insert.
///
/// # Safety
/// A non-null item must remain live for the call, with its parent scene and
/// source, under the original C API's contract. Signal handlers and group
/// children run synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_set_visible(item: *mut c_void, visible: bool) -> bool {
    item_set_visible::set_visible(NonNull::new(item.cast()).map(Item).as_mut(), visible)
}
