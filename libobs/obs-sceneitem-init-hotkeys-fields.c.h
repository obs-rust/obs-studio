#include "libobs/build/libobs.pch.h"

/* The fields and calls of init_hotkeys() (#7219), which the Rust
 * obs_sceneitem_init_hotkeys_run() runs in the original's order; C keeps the
 * scene source's hotkey data, the item's id and pair field, the templates of
 * obs->hotkeys, the obs_data calls and obs_hotkey_pair_register_source()
 * with the static callbacks of obs-scene-item-hotkey-bridge.c.h (earlier in
 * this unity group), so no layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * init_hotkeys() stays static here for obs_scene_add_internal() of
 * obs-scene.c.h, which declares it. The C reference's
 * obs-sceneitem-init-hotkeys-entry.c.h calls
 * obs_sceneitem_init_hotkeys_show() and obs_sceneitem_init_hotkeys_hide()
 * for the two static callbacks the original names. */
void obs_sceneitem_init_hotkeys_run(obs_scene_t *scene, obs_sceneitem_t *item, const char *name);

obs_data_t *obs_sceneitem_init_hotkeys_data(const obs_scene_t *scene);
void obs_sceneitem_init_hotkeys_release_data(obs_data_t *data);
int64_t obs_sceneitem_init_hotkeys_id(const obs_sceneitem_t *item);
const char *obs_sceneitem_init_hotkeys_template(bool show);
obs_data_array_t *obs_sceneitem_init_hotkeys_get_array(obs_data_t *data, const char *key);
void obs_sceneitem_init_hotkeys_set_array(obs_data_t *data, const char *key, obs_data_array_t *array);
void obs_sceneitem_init_hotkeys_release_array(obs_data_array_t *array);
obs_hotkey_pair_id obs_sceneitem_init_hotkeys_register(obs_scene_t *scene, obs_sceneitem_t *item, const char *show,
						       const char *show_desc, const char *hide, const char *hide_desc);
void obs_sceneitem_init_hotkeys_set_pair(obs_sceneitem_t *item, obs_hotkey_pair_id pair);
bool obs_sceneitem_init_hotkeys_show(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed);
bool obs_sceneitem_init_hotkeys_hide(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed);

static inline void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	obs_sceneitem_init_hotkeys_run(scene, item, name);
}

/* A new reference on the scene source's hotkey data, taken under the hotkey
 * mutex: obs_save_source() swaps and releases that data under it on another
 * thread (#8421). */
obs_data_t *obs_sceneitem_init_hotkeys_data(const obs_scene_t *scene)
{
	obs_hotkeys_mutex_lock();
	obs_data_t *data = scene->source->context.hotkey_data;
	obs_data_addref(data);
	obs_hotkeys_mutex_unlock();
	return data;
}

void obs_sceneitem_init_hotkeys_release_data(obs_data_t *data)
{
	obs_data_release(data);
}

int64_t obs_sceneitem_init_hotkeys_id(const obs_sceneitem_t *item)
{
	return item->id;
}

const char *obs_sceneitem_init_hotkeys_template(bool show)
{
	return show ? obs->hotkeys.sceneitem_show : obs->hotkeys.sceneitem_hide;
}

obs_data_array_t *obs_sceneitem_init_hotkeys_get_array(obs_data_t *data, const char *key)
{
	return obs_data_get_array(data, key);
}

void obs_sceneitem_init_hotkeys_set_array(obs_data_t *data, const char *key, obs_data_array_t *array)
{
	obs_data_set_array(data, key, array);
}

void obs_sceneitem_init_hotkeys_release_array(obs_data_array_t *array)
{
	obs_data_array_release(array);
}

obs_hotkey_pair_id obs_sceneitem_init_hotkeys_register(obs_scene_t *scene, obs_sceneitem_t *item, const char *show,
						       const char *show_desc, const char *hide, const char *hide_desc)
{
	return obs_hotkey_pair_register_source(scene->source, show, show_desc, hide, hide_desc,
					       obs_sceneitem_hotkey_show, obs_sceneitem_hotkey_hide, item, item);
}

void obs_sceneitem_init_hotkeys_set_pair(obs_sceneitem_t *item, obs_hotkey_pair_id pair)
{
	item->toggle_visibility = pair;
}

bool obs_sceneitem_init_hotkeys_show(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	return obs_sceneitem_hotkey_show(data, id, hotkey, pressed);
}

bool obs_sceneitem_init_hotkeys_hide(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	return obs_sceneitem_hotkey_hide(data, id, hotkey, pressed);
}
