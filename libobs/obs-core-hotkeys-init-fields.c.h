#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_init_hotkeys(), stop_hotkeys() and
 * obs_free_hotkeys() (#6536): each is one step of the original on the core's
 * private hotkey state, which stays in C with the hotkey thread and the
 * platform layer. The order, the early returns and the default strings are
 * the Rust shim's; the C reference keeps the original
 * (obs-core-hotkeys-init.c.h). */

/* The name map's once token starts unused on every core start. */
static pthread_once_t obs_core_hotkeys_init_once_token = PTHREAD_ONCE_INIT;

/* No hotkeys or pairs yet, the core's signals, an unused name-map token. */
void obs_core_hotkeys_init_reset_fields(void);
void obs_core_hotkeys_init_reset_fields(void)
{
	struct obs_core_hotkeys *hotkeys = &obs->hotkeys;

	hotkeys->hotkeys = NULL;
	hotkeys->hotkey_pairs = NULL;
	hotkeys->signals = obs->signals;
	hotkeys->name_map_init_token = obs_core_hotkeys_init_once_token;
}

/* bstrdup() copies of the six default strings the Rust passes, in this
 * order. */
void obs_core_hotkeys_init_set_strings(const char *mute, const char *unmute, const char *push_to_mute,
				       const char *push_to_talk, const char *sceneitem_show,
				       const char *sceneitem_hide);
void obs_core_hotkeys_init_set_strings(const char *mute, const char *unmute, const char *push_to_mute,
				       const char *push_to_talk, const char *sceneitem_show, const char *sceneitem_hide)
{
	struct obs_core_hotkeys *hotkeys = &obs->hotkeys;

	hotkeys->mute = bstrdup(mute);
	hotkeys->unmute = bstrdup(unmute);
	hotkeys->push_to_mute = bstrdup(push_to_mute);
	hotkeys->push_to_talk = bstrdup(push_to_talk);
	hotkeys->sceneitem_show = bstrdup(sceneitem_show);
	hotkeys->sceneitem_hide = bstrdup(sceneitem_hide);
}

bool obs_core_hotkeys_init_mutex(void);
bool obs_core_hotkeys_init_mutex(void)
{
	return pthread_mutex_init_recursive(&obs->hotkeys.mutex) == 0;
}

bool obs_core_hotkeys_init_platform(void);
bool obs_core_hotkeys_init_platform(void)
{
	return obs_hotkeys_platform_init(&obs->hotkeys);
}

bool obs_core_hotkeys_init_stop_event(void);
bool obs_core_hotkeys_init_stop_event(void)
{
	return os_event_init(&obs->hotkeys.stop_event, OS_EVENT_TYPE_MANUAL) == 0;
}

bool obs_core_hotkeys_init_ready_event(void);
bool obs_core_hotkeys_init_ready_event(void)
{
	return os_event_init(&obs->hotkeys.ready_event, OS_EVENT_TYPE_MANUAL) == 0;
}

/* obs_hotkey_thread() started with the ready event; true when it runs. */
bool obs_core_hotkeys_init_start_thread(void);
bool obs_core_hotkeys_init_start_thread(void)
{
	struct obs_core_hotkeys *hotkeys = &obs->hotkeys;

	return pthread_create(&hotkeys->hotkey_thread, NULL, obs_hotkey_thread, hotkeys->ready_event) == 0;
}

/* os_event_destroy() of the ready event, then ready_event = NULL. */
void obs_core_hotkeys_init_destroy_ready_event(void);
void obs_core_hotkeys_init_destroy_ready_event(void)
{
	struct obs_core_hotkeys *hotkeys = &obs->hotkeys;

	os_event_destroy(hotkeys->ready_event);
	hotkeys->ready_event = NULL;
}

void obs_core_hotkeys_init_wait_ready(void);
void obs_core_hotkeys_init_wait_ready(void)
{
	os_event_wait(obs->hotkeys.ready_event);
}

void obs_core_hotkeys_init_set_strict_modifiers(void);
void obs_core_hotkeys_init_set_strict_modifiers(void)
{
	obs->hotkeys.strict_modifiers = true;
}

void obs_core_hotkeys_init_set_thread_initialized(bool initialized);
void obs_core_hotkeys_init_set_thread_initialized(bool initialized)
{
	obs->hotkeys.hotkey_thread_initialized = initialized;
}

bool obs_core_hotkeys_init_thread_initialized(void);
bool obs_core_hotkeys_init_thread_initialized(void)
{
	return obs->hotkeys.hotkey_thread_initialized;
}

void obs_core_hotkeys_init_signal_stop(void);
void obs_core_hotkeys_init_signal_stop(void)
{
	os_event_signal(obs->hotkeys.stop_event);
}

void obs_core_hotkeys_init_join_thread(void);
void obs_core_hotkeys_init_join_thread(void)
{
	void *thread_ret;

	pthread_join(obs->hotkeys.hotkey_thread, &thread_ret);
}

void obs_core_hotkeys_init_destroy_stop_event(void);
void obs_core_hotkeys_init_destroy_stop_event(void)
{
	os_event_destroy(obs->hotkeys.stop_event);
}

/* obs_hotkeys_free(): every registered hotkey and pair. */
void obs_core_hotkeys_init_free_registered(void);
void obs_core_hotkeys_init_free_registered(void)
{
	obs_hotkeys_free();
}

/* The six default strings and the two monitoring ones. */
void obs_core_hotkeys_init_free_strings(void);
void obs_core_hotkeys_init_free_strings(void)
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
}

void obs_core_hotkeys_init_free_name_map(void);
void obs_core_hotkeys_init_free_name_map(void)
{
	obs_hotkey_name_map_free();
}

void obs_core_hotkeys_init_free_platform(void);
void obs_core_hotkeys_init_free_platform(void)
{
	obs_hotkeys_platform_free(&obs->hotkeys);
}

/* The background shortcuts cleared, their array and the error string
 * freed. */
void obs_core_hotkeys_init_free_background(void);
void obs_core_hotkeys_init_free_background(void)
{
	struct obs_core_hotkeys *hotkeys = &obs->hotkeys;

	obs_hotkeys_background_clear_shortcuts(&hotkeys->background);
	da_free(hotkeys->background.shortcuts);
	bfree(hotkeys->background.error);
}

void obs_core_hotkeys_init_destroy_mutex(void);
void obs_core_hotkeys_init_destroy_mutex(void)
{
	pthread_mutex_destroy(&obs->hotkeys.mutex);
}
