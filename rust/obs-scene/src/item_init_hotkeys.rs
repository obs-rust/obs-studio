//! `init_hotkeys()` of `obs-sceneitem-init-hotkeys.c.h`: a new item's
//! visibility hotkey pair (#7219), which `obs_scene_add_internal()`
//! registers after the scene's full unlock for every item of a non-private
//! scene.
//!
//! It reads the scene source's hotkey data, then the item's id, which names
//! the pair `libobs.show_scene_item.<id>` / `libobs.hide_scene_item.<id>`;
//! builds the show and the hide description from the current templates
//! (`obs->hotkeys.sceneitem_show`, then `sceneitem_hide`) with every `%1`
//! replaced by the source's name (an empty or NULL template gives no
//! description, as an empty `dstr` does); copies a binding array saved under
//! the legacy name-based key `libobs.show_scene_item.<name>`, then
//! `libobs.hide_scene_item.<name>`, to the id-based key and releases it;
//! registers the pair on the scene's source and stores its id in
//! `item->toggle_visibility`.
//!
//! The safe core builds the names and decides the order; C keeps the hotkey
//! data, the templates, the `obs_data` calls, the registration and the
//! item's field behind [`InitHotkeys`]. No intentional differences: the C
//! reference takes the same reference on the hotkey data under the hotkey
//! mutex and drops it after the migration (#8421).

use crate::item_hotkeys::description;

/// The fields and calls of the registration.
pub trait InitHotkeys {
    /// The scene source's `context.hotkey_data` (NULL passes on unchanged).
    type Data: Copy;
    /// A binding array the hotkey data held.
    type Array;

    /// A new reference on `scene->source->context.hotkey_data`, taken under
    /// the hotkey mutex, which `obs_save_source()` holds while it swaps the
    /// data out and releases it on another thread (#8421).
    fn hotkey_data(&mut self) -> Self::Data;
    /// `obs_data_release(data)`: drops the reference `hotkey_data` took.
    fn release_data(&mut self, data: Self::Data);
    /// `item->id`.
    fn item_id(&mut self) -> i64;
    /// `obs->hotkeys.sceneitem_show` or `sceneitem_hide`; `None` for NULL.
    fn template(&mut self, show: bool) -> Option<Vec<u8>>;
    /// `obs_data_get_array(data, key)`; `None` for NULL.
    fn get_array(&mut self, data: Self::Data, key: &[u8]) -> Option<Self::Array>;
    /// `obs_data_set_array(data, key, array)`.
    fn set_array(&mut self, data: Self::Data, key: &[u8], array: &Self::Array);
    /// `obs_data_array_release(array)`.
    fn release_array(&mut self, array: Self::Array);
    /// `obs_hotkey_pair_register_source(scene->source, show, show_desc,
    /// hide, hide_desc, obs_sceneitem_hotkey_show, obs_sceneitem_hotkey_hide,
    /// item, item)`.
    fn register(
        &mut self,
        show: &[u8],
        show_desc: Option<&[u8]>,
        hide: &[u8],
        hide_desc: Option<&[u8]>,
    ) -> usize;
    /// `item->toggle_visibility = pair`.
    fn set_pair(&mut self, pair: usize);
}

/// What the C library's `%s` prints for a NULL name in the legacy keys.
const NULL_NAME: &[u8] = b"(null)";

/// `libobs.<side>_scene_item.<rest>`.
fn key(side: &[u8], rest: &[u8]) -> Vec<u8> {
    let mut key = b"libobs.".to_vec();
    key.extend_from_slice(side);
    key.extend_from_slice(b"_scene_item.");
    key.extend_from_slice(rest);
    key
}

/// `init_hotkeys(scene, item, name)`; `name` is `None` for a NULL name.
pub fn init_hotkeys<T: InitHotkeys>(t: &mut T, name: Option<&[u8]>) {
    let data = t.hotkey_data();

    let id = t.item_id().to_string();
    let show = key(b"show", id.as_bytes());
    let hide = key(b"hide", id.as_bytes());

    // `dstr_replace()` with a NULL replacement replaces with nothing.
    let replacement = name.unwrap_or_default();
    let show_desc = t
        .template(true)
        .and_then(|template| description(&template, replacement));
    let hide_desc = t
        .template(false)
        .and_then(|template| description(&template, replacement));

    // Check if legacy keys exist, migrate if necessary.
    let printed = name.unwrap_or(NULL_NAME);
    for (side, target) in [(&b"show"[..], &show), (&b"hide"[..], &hide)] {
        if let Some(array) = t.get_array(data, &key(side, printed)) {
            t.set_array(data, target, &array);
            t.release_array(array);
        }
    }
    t.release_data(data);

    let pair = t.register(&show, show_desc.as_deref(), &hide, hide_desc.as_deref());
    t.set_pair(pair);
}
