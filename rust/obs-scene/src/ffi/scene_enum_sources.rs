//! `scene_enum_active_sources` and `scene_enum_all_sources`, the
//! `enum_active_sources` and `enum_all_sources` callbacks of `scene_info` and
//! `group_info`, over the private adapter
//! `libobs/obs-scene-enum-sources-fields.c.h`, which keeps the scene's full
//! lock, the item links and fields, the running check and the item
//! references in C. No layout is mirrored.
use crate::scene_enum_sources::{self, Walk};
use core::ffi::c_void;
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_scene_enum_sources_lock(scene: *mut c_void);
    fn obs_scene_enum_sources_unlock(scene: *mut c_void);
    fn obs_scene_enum_sources_first(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_enum_sources_next(item: *mut c_void) -> *mut c_void;
    fn obs_scene_enum_sources_addref(item: *mut c_void);
    fn obs_scene_enum_sources_release(item: *mut c_void);
    fn obs_scene_enum_sources_show(item: *mut c_void) -> *mut c_void;
    fn obs_scene_enum_sources_hide(item: *mut c_void) -> *mut c_void;
    fn obs_scene_enum_sources_running(transition: *mut c_void) -> bool;
    fn obs_scene_enum_sources_active(item: *mut c_void) -> bool;
    fn obs_scene_enum_sources_source(item: *mut c_void) -> *mut c_void;
    fn obs_scene_enum_sources_parent(scene: *mut c_void) -> *mut c_void;
}

/// `obs_source_enum_proc_t`: `(parent, child, param)`.
pub type EnumProc = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

/// A non-NULL scene item.
#[derive(Clone, Copy)]
struct Item(NonNull<c_void>);

/// A non-NULL source.
#[derive(Clone, Copy)]
struct Source(NonNull<c_void>);

fn raw(source: Option<Source>) -> *mut c_void {
    source.map_or(ptr::null_mut(), |source| source.0.as_ptr())
}

/// One call's scene (the source type's data), callback and param, passed
/// through as given.
struct Libobs {
    scene: *mut c_void,
    callback: EnumProc,
    param: *mut c_void,
}

impl Walk for Libobs {
    type Item = Item;
    type Source = Source;

    fn lock(&mut self) {
        // SAFETY: the source type's data, a live scene for the call.
        unsafe { obs_scene_enum_sources_lock(self.scene) }
    }

    fn unlock(&mut self) {
        // SAFETY: as in `lock`; this thread holds the lock it releases.
        unsafe { obs_scene_enum_sources_unlock(self.scene) }
    }

    fn first(&mut self) -> Option<Item> {
        // SAFETY: a live scene, read under its lock.
        NonNull::new(unsafe { obs_scene_enum_sources_first(self.scene) }).map(Item)
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: an item of the scene's list, read under the scene's lock
        // before its callbacks run, as the original reads it.
        NonNull::new(unsafe { obs_scene_enum_sources_next(item.0.as_ptr()) }).map(Item)
    }

    fn addref(&mut self, item: Item) {
        // SAFETY: an item of the scene's list, under its lock.
        unsafe { obs_scene_enum_sources_addref(item.0.as_ptr()) }
    }

    fn release(&mut self, item: Item) {
        // SAFETY: the reference `addref` took keeps the item alive until
        // this release, whatever the callbacks did to it.
        unsafe { obs_scene_enum_sources_release(item.0.as_ptr()) }
    }

    fn show_transition(&mut self, item: Item) -> Option<Source> {
        // SAFETY: an item the walk holds a reference on.
        NonNull::new(unsafe { obs_scene_enum_sources_show(item.0.as_ptr()) }).map(Source)
    }

    fn hide_transition(&mut self, item: Item) -> Option<Source> {
        // SAFETY: as in `show_transition`.
        NonNull::new(unsafe { obs_scene_enum_sources_hide(item.0.as_ptr()) }).map(Source)
    }

    fn running(&mut self, transition: Option<Source>) -> bool {
        // SAFETY: NULL or an item's transition, which the item holds a
        // reference on; scene_transition_active() checks for NULL.
        unsafe { obs_scene_enum_sources_running(raw(transition)) }
    }

    fn active(&mut self, item: Item) -> bool {
        // SAFETY: an item the walk holds a reference on.
        unsafe { obs_scene_enum_sources_active(item.0.as_ptr()) }
    }

    fn source(&mut self, item: Item) -> Option<Source> {
        // SAFETY: an item the walk holds a reference on.
        NonNull::new(unsafe { obs_scene_enum_sources_source(item.0.as_ptr()) }).map(Source)
    }

    fn visit(&mut self, child: Option<Source>) {
        // SAFETY: a live scene; the caller's callback with the scene's own
        // source, read at each call as the original does, the child and the
        // param as given.
        unsafe {
            let parent = obs_scene_enum_sources_parent(self.scene);
            (self.callback)(parent, raw(child), self.param);
        }
    }
}

/// `scene_enum_active_sources(data, enum_callback, param)`, the
/// `enum_active_sources` of `scene_info` and `group_info`. Hidden
/// (`rust-hidden.d`), as the C is not `EXPORT`.
///
/// # Safety
/// As the original: `data` is a live scene (the source type's data) and
/// `enum_callback` a function taking `(parent, child, param)`; `param` is
/// passed through unchanged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scene_enum_active_sources(
    data: *mut c_void,
    enum_callback: EnumProc,
    param: *mut c_void,
) {
    let mut walk = Libobs {
        scene: data,
        callback: enum_callback,
        param,
    };
    scene_enum_sources::enum_sources(&mut walk, true);
}

/// `scene_enum_all_sources(data, enum_callback, param)`, the
/// `enum_all_sources` of `scene_info` and `group_info`. Hidden
/// (`rust-hidden.d`), as the C is not `EXPORT`.
///
/// # Safety
/// As [`scene_enum_active_sources`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scene_enum_all_sources(
    data: *mut c_void,
    enum_callback: EnumProc,
    param: *mut c_void,
) {
    let mut walk = Libobs {
        scene: data,
        callback: enum_callback,
        param,
    };
    scene_enum_sources::enum_sources(&mut walk, false);
}
