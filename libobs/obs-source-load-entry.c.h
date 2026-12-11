#include "libobs/build/libobs.pch.h"

/* obs-source-load.h copies these */
_Static_assert(OBS_SOURCE_LOAD_MONITOR_ONLY_BEFORE == MAKE_SEMANTIC_VERSION(23, 2, 2), "23.2.2");
_Static_assert(OBS_SOURCE_LOAD_MONITORING_ENABLED_BEFORE == MAKE_SEMANTIC_VERSION(33, 0, 0), "33.0.0");
_Static_assert(OBS_SOURCE_LOAD_MONITOR_BY_DEFAULT == OBS_SOURCE_MONITOR_BY_DEFAULT, "OBS_SOURCE_MONITOR_BY_DEFAULT");
_Static_assert(OBS_SOURCE_LOAD_MONITORING_NONE == OBS_MONITORING_TYPE_NONE, "OBS_MONITORING_TYPE_NONE");
_Static_assert(OBS_SOURCE_LOAD_MONITORING_MONITOR_ONLY == OBS_MONITORING_TYPE_MONITOR_ONLY,
	       "OBS_MONITORING_TYPE_MONITOR_ONLY");
_Static_assert(OBS_SOURCE_LOAD_ALL_MIXERS == (1 << MAX_AUDIO_MIXES) - 1, "MAX_AUDIO_MIXES");
_Static_assert(OBS_SOURCE_LOAD_DEINTERLACE_DISABLE == OBS_DEINTERLACE_MODE_DISABLE, "OBS_DEINTERLACE_MODE_DISABLE");

static obs_source_t *obs_load_source_type(obs_data_t *source_data, bool is_private)
{
	obs_data_array_t *filters = obs_data_get_array(source_data, "filters");
	obs_source_t *source;
	const char *name = obs_data_get_string(source_data, "name");
	const char *uuid = obs_data_get_string(source_data, "uuid");
	const char *id = obs_data_get_string(source_data, "id");
	const char *v_id = obs_data_get_string(source_data, "versioned_id");
	obs_data_t *settings = obs_data_get_obj(source_data, "settings");
	obs_data_t *hotkeys = obs_data_get_obj(source_data, "hotkeys");
	obs_canvas_t *canvas = NULL;
	double volume;
	double balance;
	int64_t sync;
	int64_t ptm_delay;
	int64_t ptt_delay;
	uint32_t prev_ver;
	uint32_t caps;
	uint32_t flags;
	uint32_t mixers;
	int di_order;
	int64_t di_mode;
	int64_t monitoring_type;
	struct obs_source_load_monitoring monitoring;

	prev_ver = obs_source_load_prev_ver(obs_data_get_int(source_data, "prev_ver"));

	if (!*v_id)
		v_id = id;

	if (obs_source_type_is_scene(id) || obs_source_type_is_group(id)) {
		const char *canvas_uuid = obs_data_get_string(source_data, "canvas_uuid");
		canvas = obs_get_canvas_by_uuid(canvas_uuid);
		/* Fall back to main canvas if canvas cannot be found. */
		if (!canvas) {
			canvas = obs_canvas_get_ref(obs->data.main_canvas);
		}
	}

	source = obs_source_create_set_last_ver(canvas, v_id, name, uuid, settings, hotkeys, prev_ver, is_private);

	if (source->owns_info_id) {
		bfree((void *)(uintptr_t)source->info.unversioned_id);
		source->info.unversioned_id = bstrdup(id);
	}

	obs_canvas_release(canvas);
	obs_data_release(hotkeys);

	caps = obs_source_get_output_flags(source);

	/* the value rules and the monitoring migration are in
	 * obs-source-load.c */
	obs_data_set_default_double(source_data, "volume", 1.0);
	volume = obs_data_get_double(source_data, "volume");
	obs_source_set_volume(source, obs_source_load_volume(volume));

	obs_data_set_default_double(source_data, "balance", 0.5);
	balance = obs_data_get_double(source_data, "balance");
	obs_source_set_balance_value(source, obs_source_load_balance(balance));

	sync = obs_data_get_int(source_data, "sync");
	obs_source_set_sync_offset(source, sync);

	obs_data_set_default_int(source_data, "mixers", 0x3F);
	mixers = (uint32_t)obs_data_get_int(source_data, "mixers");
	obs_source_set_audio_mixers(source, mixers);

	obs_data_set_default_int(source_data, "flags", source->default_flags);
	flags = (uint32_t)obs_data_get_int(source_data, "flags");
	obs_source_set_flags(source, flags);

	obs_data_set_default_bool(source_data, "enabled", true);
	obs_source_set_enabled(source, obs_data_get_bool(source_data, "enabled"));

	obs_data_set_default_bool(source_data, "muted", false);
	obs_source_set_muted(source, obs_data_get_bool(source_data, "muted"));

	obs_data_set_default_bool(source_data, "push-to-mute", false);
	obs_source_enable_push_to_mute(source, obs_data_get_bool(source_data, "push-to-mute"));

	obs_data_set_default_int(source_data, "push-to-mute-delay", 0);
	ptm_delay = obs_data_get_int(source_data, "push-to-mute-delay");
	obs_source_set_push_to_mute_delay(source, obs_source_load_delay(ptm_delay));

	obs_data_set_default_bool(source_data, "push-to-talk", false);
	obs_source_enable_push_to_talk(source, obs_data_get_bool(source_data, "push-to-talk"));

	obs_data_set_default_int(source_data, "push-to-talk-delay", 0);
	ptt_delay = obs_data_get_int(source_data, "push-to-talk-delay");
	obs_source_set_push_to_talk_delay(source, obs_source_load_delay(ptt_delay));

	di_mode = obs_data_get_int(source_data, "deinterlace_mode");
	obs_source_set_deinterlace_mode(source, (enum obs_deinterlace_mode)obs_source_load_deinterlace_mode(di_mode));

	di_order = (int)obs_data_get_int(source_data, "deinterlace_field_order");
	obs_source_set_deinterlace_field_order(source, (enum obs_deinterlace_field_order)di_order);

	monitoring_type = obs_data_get_int(source_data, "monitoring_type");
	monitoring = obs_source_load_monitoring_migration(prev_ver, caps, monitoring_type);
	if (monitoring.set_mixers)
		obs_source_set_audio_mixers(source, monitoring.mixers);

	obs_data_set_default_bool(source_data, "monitoring_enabled", false);
	if (monitoring.store_enabled)
		obs_data_set_bool(source_data, "monitoring_enabled", monitoring.enabled);
	obs_source_set_monitoring_enabled(source, obs_data_get_bool(source_data, "monitoring_enabled"));
	/* a pre-33.0 Monitor Only source is monitored and muted, so it stays
	 * out of the outputs (#2444) */
	if (obs_source_load_monitor_only_mutes(prev_ver, caps, monitoring_type))
		obs_source_set_muted(source, true);

	obs_data_release(source->private_settings);
	source->private_settings = obs_data_get_obj(source_data, "private_settings");
	if (!source->private_settings)
		source->private_settings = obs_data_create();

	if (filters) {
		size_t count = obs_data_array_count(filters);

		for (size_t i = 0; i < count; i++) {
			obs_data_t *filter_data = obs_data_array_item(filters, i);

			obs_source_t *filter = obs_load_source_type(filter_data, true);
			if (filter) {
				obs_source_filter_add(source, filter);
				obs_source_release(filter);
			}

			obs_data_release(filter_data);
		}

		obs_data_array_release(filters);
	}

	obs_data_release(settings);

	return source;
}

obs_source_t *obs_load_source(obs_data_t *source_data)
{
	return obs_load_source_type(source_data, false);
}

obs_source_t *obs_load_private_source(obs_data_t *source_data)
{
	return obs_load_source_type(source_data, true);
}
