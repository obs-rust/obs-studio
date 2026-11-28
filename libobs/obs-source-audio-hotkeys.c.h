#include "libobs/build/libobs.pch.h"

/* obs_source_init_audio_hotkeys(), moved verbatim out of obs-source.c.h,
 * whose obs_source_create_internal() calls it for every source that is not
 * private. The callbacks it registers are static in
 * obs-source-mute-monitor-hotkey-registration.c.h and
 * obs-source-push-hotkey-registration.c.h; this file reaches them through
 * obs-source.c.h's hidden getters (no EXPORT), under their original names,
 * scoped to this file. */
obs_hotkey_active_func obs_source_audio_hotkeys_pair_func(bool monitor, bool on);
obs_hotkey_func obs_source_audio_hotkeys_push_func(bool talk);
#define obs_source_hotkey_mute obs_source_audio_hotkeys_pair_func(false, true)
#define obs_source_hotkey_unmute obs_source_audio_hotkeys_pair_func(false, false)
#define obs_source_hotkey_monitor_on obs_source_audio_hotkeys_pair_func(true, true)
#define obs_source_hotkey_monitor_off obs_source_audio_hotkeys_pair_func(true, false)
#define obs_source_hotkey_push_to_mute obs_source_audio_hotkeys_push_func(false)
#define obs_source_hotkey_push_to_talk obs_source_audio_hotkeys_push_func(true)

void obs_source_init_audio_hotkeys(struct obs_source *source);
void obs_source_init_audio_hotkeys(struct obs_source *source)
{
	if (!(source->info.output_flags & OBS_SOURCE_AUDIO) || source->info.type != OBS_SOURCE_TYPE_INPUT) {
		source->mute_unmute_key = OBS_INVALID_HOTKEY_PAIR_ID;
		source->monitor_on_off_key = OBS_INVALID_HOTKEY_PAIR_ID;
		source->push_to_mute_key = OBS_INVALID_HOTKEY_ID;
		source->push_to_talk_key = OBS_INVALID_HOTKEY_ID;
		return;
	}

	source->mute_unmute_key = obs_hotkey_pair_register_source(source, "libobs.mute", obs->hotkeys.mute,
								  "libobs.unmute", obs->hotkeys.unmute,
								  obs_source_hotkey_mute, obs_source_hotkey_unmute,
								  source, source);

	source->monitor_on_off_key = obs_hotkey_pair_register_source(
		source, "libobs.monitor-on", obs->hotkeys.monitor_on, "libobs.monitor-off", obs->hotkeys.monitor_off,
		obs_source_hotkey_monitor_on, obs_source_hotkey_monitor_off, source, source);

	source->push_to_mute_key = obs_hotkey_register_source(source, "libobs.push-to-mute", obs->hotkeys.push_to_mute,
							      obs_source_hotkey_push_to_mute, source);

	source->push_to_talk_key = obs_hotkey_register_source(source, "libobs.push-to-talk", obs->hotkeys.push_to_talk,
							      obs_source_hotkey_push_to_talk, source);
}

#undef obs_source_hotkey_push_to_talk
#undef obs_source_hotkey_push_to_mute
#undef obs_source_hotkey_monitor_off
#undef obs_source_hotkey_monitor_on
#undef obs_source_hotkey_unmute
#undef obs_source_hotkey_mute
