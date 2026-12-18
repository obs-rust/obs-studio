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
//! item's field behind [`InitHotkeys`]. No intentional differences.

/// The fields and calls of the registration.
pub trait InitHotkeys {
    /// The scene source's `context.hotkey_data` (NULL passes on unchanged).
    type Data: Copy;
    /// A binding array the hotkey data held.
    type Array;

    /// `scene->source->context.hotkey_data`.
    fn hotkey_data(&mut self) -> Self::Data;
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

/// `init_hotkeys(scene, item, name)`; `name` is `None` for a NULL name.
pub fn init_hotkeys<T: InitHotkeys>(_t: &mut T, _name: Option<&[u8]>) {
    todo!("#7219")
}
