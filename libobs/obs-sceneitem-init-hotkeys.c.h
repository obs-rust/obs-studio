#include "libobs/build/libobs.pch.h"

/* init_hotkeys(), moved verbatim out of obs-scene.c.h, kept for the C
 * reference (group libobs.ported-sceneitem-init-hotkeys), where
 * obs_sceneitem_init_hotkeys_run() in obs-sceneitem-init-hotkeys-entry.c.h
 * calls it and gives it the two static callbacks of
 * obs-scene-item-hotkey-bridge.c.h it names. The hybrid runs the Rust port
 * (obs-scene::item_init_hotkeys, #7219) over
 * obs-sceneitem-init-hotkeys-fields.c.h. */
static void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	struct obs_data_array *hotkey_array;
	/* A reference of its own, taken under the hotkey mutex, which
	 * obs_save_source() holds while it swaps the data out (#8421). */
	obs_hotkeys_mutex_lock();
	obs_data_t *hotkey_data = scene->source->context.hotkey_data;
	obs_data_addref(hotkey_data);
	obs_hotkeys_mutex_unlock();

	struct dstr show = {0};
	struct dstr hide = {0};
	struct dstr legacy = {0};
	struct dstr show_desc = {0};
	struct dstr hide_desc = {0};

	dstr_printf(&show, "libobs.show_scene_item.%" PRIi64, item->id);
	dstr_printf(&hide, "libobs.hide_scene_item.%" PRIi64, item->id);

	dstr_copy(&show_desc, obs->hotkeys.sceneitem_show);
	dstr_replace(&show_desc, "%1", name);
	dstr_copy(&hide_desc, obs->hotkeys.sceneitem_hide);
	dstr_replace(&hide_desc, "%1", name);

	/* Check if legacy keys exists, migrate if necessary */
	dstr_printf(&legacy, "libobs.show_scene_item.%s", name);
	hotkey_array = obs_data_get_array(hotkey_data, legacy.array);
	if (hotkey_array) {
		obs_data_set_array(hotkey_data, show.array, hotkey_array);
		obs_data_array_release(hotkey_array);
	}

	dstr_printf(&legacy, "libobs.hide_scene_item.%s", name);
	hotkey_array = obs_data_get_array(hotkey_data, legacy.array);
	if (hotkey_array) {
		obs_data_set_array(hotkey_data, hide.array, hotkey_array);
		obs_data_array_release(hotkey_array);
	}
	obs_data_release(hotkey_data);

	item->toggle_visibility =
		obs_hotkey_pair_register_source(scene->source, show.array, show_desc.array, hide.array, hide_desc.array,
						obs_sceneitem_hotkey_show, obs_sceneitem_hotkey_hide, item, item);

	dstr_free(&show);
	dstr_free(&hide);
	dstr_free(&legacy);
	dstr_free(&show_desc);
	dstr_free(&hide_desc);
}
