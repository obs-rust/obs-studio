//! `init_hotkeys()` over the private adapter
//! `libobs/obs-sceneitem-init-hotkeys-fields.c.h`, which keeps the scene
//! source's hotkey data, the item's id and pair field, the templates of
//! `obs->hotkeys`, the `obs_data` calls and
//! `obs_hotkey_pair_register_source()` with the item's static callbacks in
//! C. No layout is mirrored: the scene, the item, the data and its arrays
//! stay opaque.
use crate::item_init_hotkeys::{self, InitHotkeys};
use core::ffi::{CStr, c_char, c_void};
use std::ffi::CString;
use std::ptr;

unsafe extern "C" {
    fn obs_sceneitem_init_hotkeys_data(scene: *const c_void) -> *mut c_void;
    fn obs_sceneitem_init_hotkeys_release_data(data: *mut c_void);
    fn obs_sceneitem_init_hotkeys_id(item: *const c_void) -> i64;
    fn obs_sceneitem_init_hotkeys_template(show: bool) -> *const c_char;
    fn obs_sceneitem_init_hotkeys_get_array(data: *mut c_void, key: *const c_char) -> *mut c_void;
    fn obs_sceneitem_init_hotkeys_set_array(
        data: *mut c_void,
        key: *const c_char,
        array: *mut c_void,
    );
    fn obs_sceneitem_init_hotkeys_release_array(array: *mut c_void);
    fn obs_sceneitem_init_hotkeys_register(
        scene: *mut c_void,
        item: *mut c_void,
        show: *const c_char,
        show_desc: *const c_char,
        hide: *const c_char,
        hide_desc: *const c_char,
    ) -> usize;
    fn obs_sceneitem_init_hotkeys_set_pair(item: *mut c_void, pair: usize);
}

/// The scene source's hotkey data, as the adapter read it first (NULL
/// passes on unchanged).
#[derive(Clone, Copy)]
struct Data(*mut c_void);

/// A binding array the hotkey data held, with a reference of its own.
struct Array(*mut c_void);

/// The adapter, over the scene and the new item.
struct Live {
    scene: *mut c_void,
    item: *mut c_void,
}

/// A key or description as a C string. Each one is built from the item's
/// id, a C string name and C string templates, so it holds no NUL.
fn c_string(bytes: &[u8]) -> CString {
    CString::new(bytes).expect("built from C strings, so no NUL")
}

// SAFETY (every call below): the scene and the item are the live ones the
// caller passed, the item added to the scene and not yet visible to any
// other thread through its hotkeys; the data is the one the adapter read
// from the scene's source and each array one the adapter returned and not
// yet released; every string is a C string live for the call.
impl InitHotkeys for Live {
    type Data = Data;
    type Array = Array;

    fn hotkey_data(&mut self) -> Data {
        // SAFETY: see the impl.
        Data(unsafe { obs_sceneitem_init_hotkeys_data(self.scene) })
    }

    fn release_data(&mut self, data: Data) {
        // SAFETY: see the impl; the reference the adapter took is dropped
        // once (NULL is ignored).
        unsafe { obs_sceneitem_init_hotkeys_release_data(data.0) }
    }

    fn item_id(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_init_hotkeys_id(self.item) }
    }

    fn template(&mut self, show: bool) -> Option<Vec<u8>> {
        // SAFETY: the adapter returns the current `obs->hotkeys` template,
        // NULL or a C string, copied before any other call.
        let template = unsafe { obs_sceneitem_init_hotkeys_template(show) };
        if template.is_null() {
            None
        } else {
            // SAFETY: non-NULL, a C string (see above).
            Some(unsafe { CStr::from_ptr(template) }.to_bytes().to_vec())
        }
    }

    fn get_array(&mut self, data: Data, key: &[u8]) -> Option<Array> {
        let key = c_string(key);
        // SAFETY: see the impl.
        let array = unsafe { obs_sceneitem_init_hotkeys_get_array(data.0, key.as_ptr()) };
        (!array.is_null()).then_some(Array(array))
    }

    fn set_array(&mut self, data: Data, key: &[u8], array: &Array) {
        let key = c_string(key);
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_init_hotkeys_set_array(data.0, key.as_ptr(), array.0) }
    }

    fn release_array(&mut self, array: Array) {
        // SAFETY: see the impl; the array's own reference is dropped once.
        unsafe { obs_sceneitem_init_hotkeys_release_array(array.0) }
    }

    fn register(
        &mut self,
        show: &[u8],
        show_desc: Option<&[u8]>,
        hide: &[u8],
        hide_desc: Option<&[u8]>,
    ) -> usize {
        let show = c_string(show);
        let hide = c_string(hide);
        let show_desc = show_desc.map(c_string);
        let hide_desc = hide_desc.map(c_string);
        // SAFETY: see the impl; the registration copies every string.
        unsafe {
            obs_sceneitem_init_hotkeys_register(
                self.scene,
                self.item,
                show.as_ptr(),
                show_desc.as_ref().map_or(ptr::null(), |d| d.as_ptr()),
                hide.as_ptr(),
                hide_desc.as_ref().map_or(ptr::null(), |d| d.as_ptr()),
            )
        }
    }

    fn set_pair(&mut self, pair: usize) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_init_hotkeys_set_pair(self.item, pair) }
    }
}

/// `init_hotkeys(scene, item, name)`: hidden (`rust-hidden.d`); the static
/// `init_hotkeys()` of `obs-sceneitem-init-hotkeys-fields.c.h` calls it for
/// `obs_scene_add_internal()`.
///
/// # Safety
/// `scene` must be a live `struct obs_scene` with a live source, `item` a
/// live `struct obs_scene_item` just added to it, and `name` NULL or a C
/// string, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_init_hotkeys_run(
    scene: *mut c_void,
    item: *mut c_void,
    name: *const c_char,
) {
    let name = if name.is_null() {
        None
    } else {
        // SAFETY: the caller guarantees a C string for this call.
        Some(unsafe { CStr::from_ptr(name) }.to_bytes())
    };
    item_init_hotkeys::init_hotkeys(&mut Live { scene, item }, name);
}
