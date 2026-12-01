#include "libobs/build/libobs.pch.h"

/* C owns the scene item's reference counter (its layout, the platform's long
 * and the atomic) and every field obs_sceneitem_destroy() frees. The Rust
 * obs_sceneitem_release() decrements through obs_sceneitem_release_decrement()
 * and, at 0, runs the destroy's steps through obs_sceneitem_destroy_has() and
 * obs_sceneitem_destroy_step(), in the original's order. The step numbers are
 * obs_scene::item_release::Step. obs_sceneitem_hotkey_renamed() is the static
 * rename handler of obs-scene-item-hotkey-bridge.c.h, earlier in this unity
 * group; obs_sceneitem_release_renamed_handler() hands it to the original
 * obs_sceneitem_release() of the C reference, in its own group. */
long obs_sceneitem_release_decrement(obs_sceneitem_t *item);
bool obs_sceneitem_destroy_has(const obs_sceneitem_t *item, uint32_t step);
void obs_sceneitem_destroy_step(obs_sceneitem_t *item, uint32_t step);
signal_callback_t obs_sceneitem_release_renamed_handler(void);

enum obs_sceneitem_destroy_step {
	OBS_SCENEITEM_DESTROY_TEXRENDER = 0,
	OBS_SCENEITEM_DESTROY_PRIVATE_SETTINGS = 1,
	OBS_SCENEITEM_DESTROY_HOTKEYS = 2,
	OBS_SCENEITEM_DESTROY_ACTIONS_MUTEX = 3,
	OBS_SCENEITEM_DESTROY_RENAME_HANDLER = 4,
	OBS_SCENEITEM_DESTROY_SHOW_TRANSITION = 5,
	OBS_SCENEITEM_DESTROY_HIDE_TRANSITION = 6,
	OBS_SCENEITEM_DESTROY_SOURCE = 7,
	OBS_SCENEITEM_DESTROY_AUDIO_ACTIONS = 8,
	OBS_SCENEITEM_DESTROY_FREE = 9,
};

long obs_sceneitem_release_decrement(obs_sceneitem_t *item)
{
	return os_atomic_dec_long(&item->ref);
}

/* The four fields the original checks before freeing; every other step is
 * unconditional, and the Rust core never asks about it. */
bool obs_sceneitem_destroy_has(const obs_sceneitem_t *item, uint32_t step)
{
	switch (step) {
	case OBS_SCENEITEM_DESTROY_TEXRENDER:
		return item->item_render != NULL;
	case OBS_SCENEITEM_DESTROY_SHOW_TRANSITION:
		return item->show_transition != NULL;
	case OBS_SCENEITEM_DESTROY_HIDE_TRANSITION:
		return item->hide_transition != NULL;
	case OBS_SCENEITEM_DESTROY_SOURCE:
		return item->source != NULL;
	default:
		return true;
	}
}

void obs_sceneitem_destroy_step(obs_sceneitem_t *item, uint32_t step)
{
	switch (step) {
	case OBS_SCENEITEM_DESTROY_TEXRENDER:
		obs_enter_graphics();
		gs_texrender_destroy(item->item_render);
		obs_leave_graphics();
		break;
	case OBS_SCENEITEM_DESTROY_PRIVATE_SETTINGS:
		obs_data_release(item->private_settings);
		break;
	case OBS_SCENEITEM_DESTROY_HOTKEYS:
		obs_hotkey_pair_unregister(item->toggle_visibility);
		break;
	case OBS_SCENEITEM_DESTROY_ACTIONS_MUTEX:
		pthread_mutex_destroy(&item->actions_mutex);
		break;
	case OBS_SCENEITEM_DESTROY_RENAME_HANDLER:
		signal_handler_disconnect(obs_source_get_signal_handler(item->source), "rename",
					  obs_sceneitem_hotkey_renamed, item);
		break;
	case OBS_SCENEITEM_DESTROY_SHOW_TRANSITION:
		obs_source_release(item->show_transition);
		break;
	case OBS_SCENEITEM_DESTROY_HIDE_TRANSITION:
		obs_source_release(item->hide_transition);
		break;
	case OBS_SCENEITEM_DESTROY_SOURCE:
		obs_source_release(item->source);
		break;
	case OBS_SCENEITEM_DESTROY_AUDIO_ACTIONS:
		da_free(item->audio_actions);
		break;
	case OBS_SCENEITEM_DESTROY_FREE:
		bfree(item);
		break;
	default:
		break;
	}
}

signal_callback_t obs_sceneitem_release_renamed_handler(void)
{
	return obs_sceneitem_hotkey_renamed;
}
