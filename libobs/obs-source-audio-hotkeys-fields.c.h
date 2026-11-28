#include "libobs/build/libobs.pch.h"

/* What obs_source_init_audio_hotkeys() reads, registers and stores (the
 * obs-source shim), each one step of the original: the source's output
 * flags and type, the core's descriptions, the two pair registrations and
 * the two single ones with their callbacks (static in this group's
 * registration files, reached through obs-source.c.h's hidden getters), and
 * the source's four hotkey fields. Rust decides which run, and in what
 * order. Hidden: no EXPORT. */

obs_hotkey_active_func obs_source_audio_hotkeys_pair_func(bool monitor, bool on);
obs_hotkey_func obs_source_audio_hotkeys_push_func(bool talk);

uint32_t obs_source_audio_hotkeys_output_flags(const obs_source_t *source);
uint32_t obs_source_audio_hotkeys_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

int obs_source_audio_hotkeys_type(const obs_source_t *source);
int obs_source_audio_hotkeys_type(const obs_source_t *source)
{
	return (int)source->info.type;
}

/* 0 mute, 1 unmute, 2 monitor on, 3 monitor off, 4 push-to-mute,
 * 5 push-to-talk; NULL for anything else. */
const char *obs_source_audio_hotkeys_description(int which);
const char *obs_source_audio_hotkeys_description(int which)
{
	switch (which) {
	case 0:
		return obs->hotkeys.mute;
	case 1:
		return obs->hotkeys.unmute;
	case 2:
		return obs->hotkeys.monitor_on;
	case 3:
		return obs->hotkeys.monitor_off;
	case 4:
		return obs->hotkeys.push_to_mute;
	case 5:
		return obs->hotkeys.push_to_talk;
	default:
		return NULL;
	}
}

/* The mute/unmute pair, or with `monitor` the monitor-on/off pair. */
obs_hotkey_pair_id obs_source_audio_hotkeys_register_pair(obs_source_t *source, bool monitor, const char *name0,
							  const char *description0, const char *name1,
							  const char *description1);
obs_hotkey_pair_id obs_source_audio_hotkeys_register_pair(obs_source_t *source, bool monitor, const char *name0,
							  const char *description0, const char *name1,
							  const char *description1)
{
	return obs_hotkey_pair_register_source(source, name0, description0, name1, description1,
					       obs_source_audio_hotkeys_pair_func(monitor, true),
					       obs_source_audio_hotkeys_pair_func(monitor, false), source, source);
}

/* Push-to-mute, or with `talk` push-to-talk. */
obs_hotkey_id obs_source_audio_hotkeys_register(obs_source_t *source, bool talk, const char *name,
						const char *description);
obs_hotkey_id obs_source_audio_hotkeys_register(obs_source_t *source, bool talk, const char *name,
						const char *description)
{
	return obs_hotkey_register_source(source, name, description, obs_source_audio_hotkeys_push_func(talk), source);
}

/* 0 mute_unmute_key, 1 monitor_on_off_key, 2 push_to_mute_key,
 * 3 push_to_talk_key; nothing for anything else. */
void obs_source_audio_hotkeys_set_key(obs_source_t *source, int key, size_t id);
void obs_source_audio_hotkeys_set_key(obs_source_t *source, int key, size_t id)
{
	switch (key) {
	case 0:
		source->mute_unmute_key = id;
		break;
	case 1:
		source->monitor_on_off_key = id;
		break;
	case 2:
		source->push_to_mute_key = id;
		break;
	case 3:
		source->push_to_talk_key = id;
		break;
	default:
		break;
	}
}
