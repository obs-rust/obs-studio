#include "libobs/build/libobs.pch.h"

static void obs_source_push_hotkey_store(void *data, bool talk, bool pressed)
{
	struct obs_source *source = data;
	if (talk)
		source->user_push_to_talk_pressed = pressed;
	else
		source->user_push_to_mute_pressed = pressed;
}

static void obs_source_hotkey_push_to_mute(void *data, obs_hotkey_id id, obs_hotkey_t *key, bool pressed)
{
	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(key);
	obs_source_push_hotkey_dispatch(data, false, pressed, os_gettime_ns, obs_source_push_hotkey_store);
}

static void obs_source_hotkey_push_to_talk(void *data, obs_hotkey_id id, obs_hotkey_t *key, bool pressed)
{
	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(key);
	obs_source_push_hotkey_dispatch(data, true, pressed, os_gettime_ns, obs_source_push_hotkey_store);
}

/* obs-source.c.h's hidden getter (no EXPORT) for this file's callbacks, so
 * obs_source_init_audio_hotkeys() and its fields adapter pick one by name.
 * Moved here from obs-source.c.h, which only the C reference compiles
 * now. */
obs_hotkey_func obs_source_audio_hotkeys_push_func(bool talk);
obs_hotkey_func obs_source_audio_hotkeys_push_func(bool talk)
{
	return talk ? obs_source_hotkey_push_to_talk : obs_source_hotkey_push_to_mute;
}
