#include "libobs/build/libobs.pch.h"

/* The C reference's obs_sceneitem_init_hotkeys_run(), which the static
 * init_hotkeys() of obs-sceneitem-init-hotkeys-fields.c.h calls: the
 * original static of obs-sceneitem-init-hotkeys.c.h, later in this group
 * (#7219). The hybrid's is the Rust one.
 *
 * The original names the two static hotkey callbacks of
 * obs-scene-item-hotkey-bridge.c.h, which is in another group: this group
 * forwards them to the live adapter, which calls them, so a press runs the
 * same code as before. */
void obs_sceneitem_init_hotkeys_run(obs_scene_t *scene, obs_sceneitem_t *item, const char *name);
bool obs_sceneitem_init_hotkeys_show(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed);
bool obs_sceneitem_init_hotkeys_hide(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed);

static bool obs_sceneitem_hotkey_show(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	return obs_sceneitem_init_hotkeys_show(data, id, hotkey, pressed);
}

static bool obs_sceneitem_hotkey_hide(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	return obs_sceneitem_init_hotkeys_hide(data, id, hotkey, pressed);
}

static void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name);

void obs_sceneitem_init_hotkeys_run(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	init_hotkeys(scene, item, name);
}
