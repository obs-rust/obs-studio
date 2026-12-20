//! `duplicate_item_data()` over the private adapter
//! `libobs/obs-scenes-duplicate-item-data-fields.c.h`, which keeps the
//! items' fields, the visibility, transition, crop and lock setters, the
//! transition duplicate, the hotkey pair calls and `obs_data_apply()` in C.
//! No layout is mirrored: the items, scenes, transitions and arrays stay
//! opaque.
use crate::duplicate_item_data::{self, ItemData};
use core::ffi::{c_char, c_void};
use std::ffi::CString;

unsafe extern "C" {
    fn obs_scene_item_data_parent(item: *mut c_void) -> *mut c_void;
    fn obs_scene_item_data_user_visible(item: *mut c_void) -> bool;
    fn obs_scene_item_data_hide(item: *mut c_void);
    fn obs_scene_item_data_copy_fields(dst: *mut c_void, src: *mut c_void);
    fn obs_scene_item_data_transition(item: *mut c_void, show: bool) -> *mut c_void;
    fn obs_scene_item_data_duplicate_transition(t: *mut c_void) -> *mut c_void;
    fn obs_scene_item_data_set_transition(item: *mut c_void, show: bool, t: *mut c_void);
    fn obs_scene_item_data_release_transition(t: *mut c_void);
    fn obs_scene_item_data_copy_durations(dst: *mut c_void, src: *mut c_void);
    fn obs_scene_item_data_scene_private(scene: *mut c_void) -> bool;
    fn obs_scene_item_data_save_hotkeys(
        src: *mut c_void,
        data0: *mut *mut c_void,
        data1: *mut *mut c_void,
    );
    fn obs_scene_item_data_load_hotkeys(dst: *mut c_void, data0: *mut c_void, data1: *mut c_void);
    fn obs_scene_item_data_id(item: *mut c_void) -> i64;
    fn obs_scene_item_data_set_hotkey_names(
        dst: *mut c_void,
        show: *const c_char,
        hide: *const c_char,
    );
    fn obs_scene_item_data_release_array(array: *mut c_void);
    fn obs_scene_item_data_copy_crop(dst: *mut c_void, src: *mut c_void);
    fn obs_scene_item_data_copy_locked(dst: *mut c_void, src: *mut c_void);
    fn obs_scene_item_data_defer_update(item: *mut c_void);
    fn obs_scene_item_data_apply_private_settings(dst: *mut c_void, src: *mut c_void);
}

/// A scene item.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A scene.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// A transition source, never NULL.
#[derive(Clone, Copy)]
struct Transition(*mut c_void);

/// A binding array, NULL or not.
#[derive(Clone, Copy)]
struct Array(*mut c_void);

/// The adapter.
struct Live;

fn transition(t: Option<Transition>) -> *mut c_void {
    t.map_or(core::ptr::null_mut(), |t| t.0)
}

fn some_transition(p: *mut c_void) -> Option<Transition> {
    (!p.is_null()).then_some(Transition(p))
}

// SAFETY (every call below): the items are the live destination and source
// items the caller passed, the scene is the destination's parent read from
// it, the transitions are the source item's (or their copies, owned until
// released), the arrays the ones the save gave, and every other pointer is a
// local that outlives the call, as in the original.
impl ItemData for Live {
    type Item = Item;
    type Scene = Scene;
    type Transition = Transition;
    type Array = Array;

    fn parent(&mut self, item: Item) -> Scene {
        // SAFETY: see the impl.
        Scene(unsafe { obs_scene_item_data_parent(item.0) })
    }

    fn user_visible(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_user_visible(item.0) }
    }

    fn hide(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_hide(item.0) }
    }

    fn copy_fields(&mut self, dst: Item, src: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_copy_fields(dst.0, src.0) }
    }

    fn transition(&mut self, item: Item, show: bool) -> Option<Transition> {
        // SAFETY: see the impl.
        some_transition(unsafe { obs_scene_item_data_transition(item.0, show) })
    }

    fn duplicate_transition(&mut self, t: Transition) -> Option<Transition> {
        // SAFETY: see the impl.
        some_transition(unsafe { obs_scene_item_data_duplicate_transition(t.0) })
    }

    fn set_transition(&mut self, item: Item, show: bool, t: Option<Transition>) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_set_transition(item.0, show, transition(t)) }
    }

    fn release_transition(&mut self, t: Option<Transition>) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_release_transition(transition(t)) }
    }

    fn copy_durations(&mut self, dst: Item, src: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_copy_durations(dst.0, src.0) }
    }

    fn scene_private(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_scene_private(scene.0) }
    }

    fn save_hotkeys(&mut self, src: Item) -> (Array, Array) {
        let mut data0 = core::ptr::null_mut();
        let mut data1 = core::ptr::null_mut();
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_save_hotkeys(src.0, &mut data0, &mut data1) };
        (Array(data0), Array(data1))
    }

    fn load_hotkeys(&mut self, dst: Item, data0: Array, data1: Array) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_load_hotkeys(dst.0, data0.0, data1.0) }
    }

    fn item_id(&mut self, item: Item) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_id(item.0) }
    }

    fn set_hotkey_names(&mut self, dst: Item, show: &[u8], hide: &[u8]) {
        // The names are digits and ASCII letters: no NUL.
        let show = CString::new(show).unwrap_or_default();
        let hide = CString::new(hide).unwrap_or_default();
        // SAFETY: see the impl; both strings outlive the call.
        unsafe { obs_scene_item_data_set_hotkey_names(dst.0, show.as_ptr(), hide.as_ptr()) }
    }

    fn release_array(&mut self, array: Array) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_release_array(array.0) }
    }

    fn copy_crop(&mut self, dst: Item, src: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_copy_crop(dst.0, src.0) }
    }

    fn copy_locked(&mut self, dst: Item, src: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_copy_locked(dst.0, src.0) }
    }

    fn defer_update(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_defer_update(item.0) }
    }

    fn apply_private_settings(&mut self, dst: Item, src: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_data_apply_private_settings(dst.0, src.0) }
    }
}

/// `duplicate_item_data(dst, src, defer_texture_update, duplicate_hotkeys)`:
/// hidden (`rust-hidden.d`); the static of
/// `obs-scenes-duplicate-item-data-fields.c.h` calls it for the scene
/// duplicate and the group ungroup.
///
/// # Safety
/// `dst` and `src` must be live scene items, `dst` with a live parent scene,
/// as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_data_copy_run(
    dst: *mut c_void,
    src: *mut c_void,
    defer_texture_update: bool,
    duplicate_hotkeys: bool,
) {
    duplicate_item_data::duplicate_item_data(
        &mut Live,
        Item(dst),
        Item(src),
        defer_texture_update,
        duplicate_hotkeys,
    );
}
