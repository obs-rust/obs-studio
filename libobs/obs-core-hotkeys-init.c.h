#include "libobs/build/libobs.pch.h"

static pthread_once_t obs_pthread_once_init_token = PTHREAD_ONCE_INIT;
bool obs_init_hotkeys(void)
{
	struct obs_core_hotkeys *hotkeys = &obs->hotkeys;
	bool success = false;

	assert(hotkeys != NULL);

	hotkeys->hotkeys = NULL;
	hotkeys->hotkey_pairs = NULL;
	hotkeys->signals = obs->signals;
	hotkeys->name_map_init_token = obs_pthread_once_init_token;
	hotkeys->mute = bstrdup("Mute");
	hotkeys->unmute = bstrdup("Unmute");
	hotkeys->push_to_mute = bstrdup("Push-to-mute");
	hotkeys->push_to_talk = bstrdup("Push-to-talk");
	hotkeys->sceneitem_show = bstrdup("Show '%1'");
	hotkeys->sceneitem_hide = bstrdup("Hide '%1'");
	/* Before any thread that reads it starts: the hotkey thread polls with
	 * it, and the portal thread of the Wayland platform layer injects with
	 * it (obs-rust/obs-studio#7379). */
	hotkeys->strict_modifiers = true;

	/* The mutex must exist before the platform layer initializes: on
	 * Wayland it starts a portal thread and keyboard listeners that take
	 * it right away. */
	if (pthread_mutex_init_recursive(&hotkeys->mutex) != 0)
		return false;

	if (!obs_hotkeys_platform_init(hotkeys))
		goto fail;

	if (os_event_init(&hotkeys->stop_event, OS_EVENT_TYPE_MANUAL) != 0)
		goto fail;
	if (os_event_init(&hotkeys->ready_event, OS_EVENT_TYPE_MANUAL) != 0)
		goto fail;
	if (pthread_create(&hotkeys->hotkey_thread, NULL, obs_hotkey_thread, hotkeys->ready_event)) {
		os_event_destroy(hotkeys->ready_event);
		hotkeys->ready_event = NULL;
		goto fail;
	}
	/* Let the thread finish its one-time allocations first. The event must
	 * outlive the thread: the signalling thread may still be inside
	 * pthread_mutex_unlock() on it when this wait returns, so destroying it
	 * here is a use-after-free on macOS (obs-rust/obs-studio#684). It is
	 * destroyed in stop_hotkeys() after the thread is joined. */
	os_event_wait(hotkeys->ready_event);

	hotkeys->hotkey_thread_initialized = true;

	success = true;

fail:
	return success;
}

void stop_hotkeys(void)
{
	struct obs_core_hotkeys *hotkeys = &obs->hotkeys;
	void *thread_ret;

	if (hotkeys->hotkey_thread_initialized) {
		os_event_signal(hotkeys->stop_event);
		pthread_join(hotkeys->hotkey_thread, &thread_ret);
		hotkeys->hotkey_thread_initialized = false;
	}

	os_event_destroy(hotkeys->stop_event);
	os_event_destroy(hotkeys->ready_event);
	hotkeys->ready_event = NULL;
	obs_hotkeys_free();
}

void obs_free_hotkeys(void)
{
	struct obs_core_hotkeys *hotkeys = &obs->hotkeys;

	bfree(hotkeys->mute);
	bfree(hotkeys->unmute);
	bfree(hotkeys->push_to_mute);
	bfree(hotkeys->push_to_talk);
	bfree(hotkeys->sceneitem_show);
	bfree(hotkeys->sceneitem_hide);
	bfree(hotkeys->monitor_on);
	bfree(hotkeys->monitor_off);

	obs_hotkey_name_map_free();

	obs_hotkeys_platform_free(hotkeys);
	obs_hotkeys_background_clear_shortcuts(&hotkeys->background);
	da_free(hotkeys->background.shortcuts);
	bfree(hotkeys->background.error);
	pthread_mutex_destroy(&hotkeys->mutex);
}
