#include "libobs/build/libobs.pch.h"

/* What obs_source_create_internal() allocates, reads, stores, logs and calls
 * (the obs-source shim of obs_source_create_internal_entry(), #5994): each
 * is one allocation, one field read or store, one log line or one call. The
 * registered type info is `info`, the pointer get_source_info() returned;
 * the source's own copy is `source->info`. */

bool obs_source_create_internal_init(struct obs_source *source);
void obs_source_create_internal_finalize(struct obs_source *source, obs_canvas_t *canvas);
void obs_source_init_audio_hotkeys(struct obs_source *source);

obs_source_t *obs_source_create_internal_alloc(void);
obs_source_t *obs_source_create_internal_alloc(void)
{
	return bzalloc(sizeof(struct obs_source));
}

const struct obs_source_info *obs_source_create_internal_find_info(const char *id);
const struct obs_source_info *obs_source_create_internal_find_info(const char *id)
{
	return get_source_info(id);
}

void obs_source_create_internal_log_not_found(const char *id);
void obs_source_create_internal_log_not_found(const char *id)
{
	blog(LOG_ERROR, "Source ID '%s' not found", id);
}

void obs_source_create_internal_set_unknown_id(obs_source_t *source, const char *id);
void obs_source_create_internal_set_unknown_id(obs_source_t *source, const char *id)
{
	source->info.id = bstrdup(id);
}

void obs_source_create_internal_set_owns_info_id(obs_source_t *source);
void obs_source_create_internal_set_owns_info_id(obs_source_t *source)
{
	source->owns_info_id = true;
}

void obs_source_create_internal_set_unknown_unversioned_id(obs_source_t *source);
void obs_source_create_internal_set_unknown_unversioned_id(obs_source_t *source)
{
	source->info.unversioned_id = bstrdup(source->info.id);
}

void obs_source_create_internal_copy_info(obs_source_t *source, const struct obs_source_info *info);
void obs_source_create_internal_copy_info(obs_source_t *source, const struct obs_source_info *info)
{
	source->info = *info;
}

uint32_t obs_source_create_internal_info_type(const struct obs_source_info *info);
uint32_t obs_source_create_internal_info_type(const struct obs_source_info *info)
{
	return (uint32_t)info->type;
}

void obs_source_create_internal_set_mute_unmute_key(obs_source_t *source);
void obs_source_create_internal_set_mute_unmute_key(obs_source_t *source)
{
	source->mute_unmute_key = OBS_INVALID_HOTKEY_PAIR_ID;
}

void obs_source_create_internal_set_monitor_on_off_key(obs_source_t *source);
void obs_source_create_internal_set_monitor_on_off_key(obs_source_t *source)
{
	source->monitor_on_off_key = OBS_INVALID_HOTKEY_PAIR_ID;
}

void obs_source_create_internal_set_push_to_mute_key(obs_source_t *source);
void obs_source_create_internal_set_push_to_mute_key(obs_source_t *source)
{
	source->push_to_mute_key = OBS_INVALID_HOTKEY_ID;
}

void obs_source_create_internal_set_push_to_talk_key(obs_source_t *source);
void obs_source_create_internal_set_push_to_talk_key(obs_source_t *source)
{
	source->push_to_talk_key = OBS_INVALID_HOTKEY_ID;
}

void obs_source_create_internal_set_last_obs_ver(obs_source_t *source, uint32_t last_obs_ver);
void obs_source_create_internal_set_last_obs_ver(obs_source_t *source, uint32_t last_obs_ver)
{
	source->last_obs_ver = last_obs_ver;
}

bool obs_source_create_internal_init_context(obs_source_t *source, obs_data_t *settings, const char *name,
					     const char *uuid, obs_data_t *hotkey_data, bool private);
bool obs_source_create_internal_init_context(obs_source_t *source, obs_data_t *settings, const char *name,
					     const char *uuid, obs_data_t *hotkey_data, bool private)
{
	return obs_source_init_context(source, settings, name, uuid, hotkey_data, private);
}

void obs_source_create_internal_set_owner(obs_source_t *source, const struct obs_source_info *info);
void obs_source_create_internal_set_owner(obs_source_t *source, const struct obs_source_info *info)
{
	source->context.owner = obs_source_get_module(info->unversioned_id);
}

bool obs_source_create_internal_has_get_defaults(const struct obs_source_info *info);
bool obs_source_create_internal_has_get_defaults(const struct obs_source_info *info)
{
	return info->get_defaults != NULL;
}

void obs_source_create_internal_get_defaults(obs_source_t *source, const struct obs_source_info *info);
void obs_source_create_internal_get_defaults(obs_source_t *source, const struct obs_source_info *info)
{
	info->get_defaults(source->context.settings);
}

bool obs_source_create_internal_has_get_defaults2(const struct obs_source_info *info);
bool obs_source_create_internal_has_get_defaults2(const struct obs_source_info *info)
{
	return info->get_defaults2 != NULL;
}

void obs_source_create_internal_get_defaults2(obs_source_t *source, const struct obs_source_info *info);
void obs_source_create_internal_get_defaults2(obs_source_t *source, const struct obs_source_info *info)
{
	info->get_defaults2(info->type_data, source->context.settings);
}

bool obs_source_create_internal_call_init(obs_source_t *source);
bool obs_source_create_internal_call_init(obs_source_t *source)
{
	return obs_source_create_internal_init(source);
}

uint32_t obs_source_create_internal_output_flags(const obs_source_t *source);
uint32_t obs_source_create_internal_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

void obs_source_create_internal_log_no_canvas(void);
void obs_source_create_internal_log_no_canvas(void)
{
	blog(LOG_WARNING, "Attempted to add Scene without specifying a canvas! Using default canvas instead.");
}

obs_canvas_t *obs_source_create_internal_main_canvas(void);
obs_canvas_t *obs_source_create_internal_main_canvas(void)
{
	return obs->data.main_canvas;
}

void obs_source_create_internal_init_audio_hotkeys(obs_source_t *source);
void obs_source_create_internal_init_audio_hotkeys(obs_source_t *source)
{
	obs_source_init_audio_hotkeys(source);
}

void obs_source_create_internal_set_flags_to_default(obs_source_t *source);
void obs_source_create_internal_set_flags_to_default(obs_source_t *source)
{
	source->flags = source->default_flags;
}

void obs_source_create_internal_set_enabled(obs_source_t *source);
void obs_source_create_internal_set_enabled(obs_source_t *source)
{
	source->enabled = true;
}

bool obs_source_create_internal_has_create(const struct obs_source_info *info);
bool obs_source_create_internal_has_create(const struct obs_source_info *info)
{
	return info->create != NULL;
}

void obs_source_create_internal_create(obs_source_t *source, const struct obs_source_info *info);
void obs_source_create_internal_create(obs_source_t *source, const struct obs_source_info *info)
{
	obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
	source->context.data = info->create(source->context.settings, source);
	obs_gpu_owner_pop(gpu_previous);
}

bool obs_source_create_internal_has_data(const obs_source_t *source);
bool obs_source_create_internal_has_data(const obs_source_t *source)
{
	return source->context.data != NULL;
}

void obs_source_create_internal_log_create_failed(const char *name);
void obs_source_create_internal_log_create_failed(const char *name)
{
	blog(LOG_ERROR, "Failed to create source '%s'!", name);
}

void obs_source_create_internal_log_created(bool private, const char *name, const char *id);
void obs_source_create_internal_log_created(bool private, const char *name, const char *id)
{
	blog(LOG_DEBUG, "%ssource '%s' (%s) created", private ? "private " : "", name, id);
}

bool obs_source_create_internal_flags_changed(const obs_source_t *source);
bool obs_source_create_internal_flags_changed(const obs_source_t *source)
{
	return source->flags != source->default_flags;
}

void obs_source_create_internal_clear_audio_is_duplicated(obs_source_t *source);
void obs_source_create_internal_clear_audio_is_duplicated(obs_source_t *source)
{
	source->audio_is_duplicated = false;
}

void obs_source_create_internal_call_finalize(obs_source_t *source, obs_canvas_t *canvas);
void obs_source_create_internal_call_finalize(obs_source_t *source, obs_canvas_t *canvas)
{
	obs_source_create_internal_finalize(source, canvas);
}

void obs_source_create_internal_signal_create_canvas(obs_source_t *source, obs_canvas_t *canvas);
void obs_source_create_internal_signal_create_canvas(obs_source_t *source, obs_canvas_t *canvas)
{
	obs_source_dosignal_canvas(source, canvas, "source_create_canvas", NULL);
}

void obs_source_create_internal_signal_create(obs_source_t *source);
void obs_source_create_internal_signal_create(obs_source_t *source)
{
	obs_source_dosignal(source, "source_create", NULL);
}

void obs_source_create_internal_log_failed(void);
void obs_source_create_internal_log_failed(void)
{
	blog(LOG_ERROR, "obs_source_create failed");
}

void obs_source_create_internal_destroy(obs_source_t *source);
void obs_source_create_internal_destroy(obs_source_t *source)
{
	obs_source_destroy(source);
}

_Static_assert(OBS_SOURCE_TYPE_FILTER == 1, "obs-source::source_create_internal::OBS_SOURCE_TYPE_FILTER");
_Static_assert(OBS_SOURCE_REQUIRES_CANVAS == (1 << 17),
	       "obs-source::source_create_internal::OBS_SOURCE_REQUIRES_CANVAS");
