#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_release() and the destroy it runs at the last reference,
 * moved verbatim from obs-scene.c.h (#6029); the C reference compiles them in
 * their own group. obs_sceneitem_hotkey_renamed() is the static rename
 * handler of obs-scene-item-hotkey-bridge.c.h, in libobs.core-source, which
 * obs-sceneitem-release-fields.c.h hands over. */
signal_callback_t obs_sceneitem_release_renamed_handler(void);

#define obs_sceneitem_hotkey_renamed obs_sceneitem_release_renamed_handler()

static void obs_sceneitem_destroy(obs_sceneitem_t *item)
{
	if (item) {
		if (item->item_render) {
			obs_enter_graphics();
			gs_texrender_destroy(item->item_render);
			obs_leave_graphics();
		}
		obs_data_release(item->private_settings);
		/* Disconnect the rename handler first: the disconnect waits for a
		 * running "rename" emission, whose handler sets the descriptions
		 * of the pair unregistered next (#7741). */
		signal_handler_disconnect(obs_source_get_signal_handler(item->source), "rename",
					  obs_sceneitem_hotkey_renamed, item);
		obs_hotkey_pair_unregister(item->toggle_visibility);
		pthread_mutex_destroy(&item->actions_mutex);
		if (item->show_transition)
			obs_source_release(item->show_transition);
		if (item->hide_transition)
			obs_source_release(item->hide_transition);
		if (item->source)
			obs_source_release(item->source);
		da_free(item->audio_actions);
		bfree(item);
	}
}

void obs_sceneitem_release(obs_sceneitem_t *item)
{
	if (!item)
		return;

	if (os_atomic_dec_long(&item->ref) == 0)
		obs_sceneitem_destroy(item);
}

#undef obs_sceneitem_hotkey_renamed
