#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_load_source() and
 * obs_load_private_source() (#6581): each is one call or one field read or
 * write of the original obs_load_source_type(), on a source whose layout
 * stays in C. Which steps are made, and in which order, is the Rust shim's;
 * the C reference keeps the original (obs-source-load-entry.c.h). */

obs_data_array_t *obs_source_load_entry_get_array(obs_data_t *data, const char *name);
obs_data_array_t *obs_source_load_entry_get_array(obs_data_t *data, const char *name)
{
	return obs_data_get_array(data, name);
}

const char *obs_source_load_entry_get_string(obs_data_t *data, const char *name);
const char *obs_source_load_entry_get_string(obs_data_t *data, const char *name)
{
	return obs_data_get_string(data, name);
}

obs_data_t *obs_source_load_entry_get_obj(obs_data_t *data, const char *name);
obs_data_t *obs_source_load_entry_get_obj(obs_data_t *data, const char *name)
{
	return obs_data_get_obj(data, name);
}

long long obs_source_load_entry_get_int(obs_data_t *data, const char *name);
long long obs_source_load_entry_get_int(obs_data_t *data, const char *name)
{
	return obs_data_get_int(data, name);
}

double obs_source_load_entry_get_double(obs_data_t *data, const char *name);
double obs_source_load_entry_get_double(obs_data_t *data, const char *name)
{
	return obs_data_get_double(data, name);
}

bool obs_source_load_entry_get_bool(obs_data_t *data, const char *name);
bool obs_source_load_entry_get_bool(obs_data_t *data, const char *name)
{
	return obs_data_get_bool(data, name);
}

void obs_source_load_entry_set_default_double(obs_data_t *data, const char *name, double value);
void obs_source_load_entry_set_default_double(obs_data_t *data, const char *name, double value)
{
	obs_data_set_default_double(data, name, value);
}

void obs_source_load_entry_set_default_int(obs_data_t *data, const char *name, long long value);
void obs_source_load_entry_set_default_int(obs_data_t *data, const char *name, long long value)
{
	obs_data_set_default_int(data, name, value);
}

void obs_source_load_entry_set_default_bool(obs_data_t *data, const char *name, bool value);
void obs_source_load_entry_set_default_bool(obs_data_t *data, const char *name, bool value)
{
	obs_data_set_default_bool(data, name, value);
}

void obs_source_load_entry_set_bool(obs_data_t *data, const char *name, bool value);
void obs_source_load_entry_set_bool(obs_data_t *data, const char *name, bool value)
{
	obs_data_set_bool(data, name, value);
}

bool obs_source_load_entry_type_is_scene(const char *id);
bool obs_source_load_entry_type_is_scene(const char *id)
{
	return obs_source_type_is_scene(id);
}

bool obs_source_load_entry_type_is_group(const char *id);
bool obs_source_load_entry_type_is_group(const char *id)
{
	return obs_source_type_is_group(id);
}

obs_canvas_t *obs_source_load_entry_canvas_by_uuid(const char *uuid);
obs_canvas_t *obs_source_load_entry_canvas_by_uuid(const char *uuid)
{
	return obs_get_canvas_by_uuid(uuid);
}

obs_canvas_t *obs_source_load_entry_main_canvas_ref(void);
obs_canvas_t *obs_source_load_entry_main_canvas_ref(void)
{
	return obs_canvas_get_ref(obs->data.main_canvas);
}

obs_source_t *obs_source_load_entry_create(obs_canvas_t *canvas, const char *id, const char *name, const char *uuid,
					   obs_data_t *settings, obs_data_t *hotkeys, uint32_t prev_ver,
					   bool is_private);
obs_source_t *obs_source_load_entry_create(obs_canvas_t *canvas, const char *id, const char *name, const char *uuid,
					   obs_data_t *settings, obs_data_t *hotkeys, uint32_t prev_ver,
					   bool is_private)
{
	return obs_source_create_set_last_ver(canvas, id, name, uuid, settings, hotkeys, prev_ver, is_private);
}

bool obs_source_load_entry_owns_info_id(const obs_source_t *source);
bool obs_source_load_entry_owns_info_id(const obs_source_t *source)
{
	return source->owns_info_id;
}

void obs_source_load_entry_set_unversioned_id(obs_source_t *source, const char *id);
void obs_source_load_entry_set_unversioned_id(obs_source_t *source, const char *id)
{
	bfree((void *)(uintptr_t)source->info.unversioned_id);
	source->info.unversioned_id = bstrdup(id);
}

void obs_source_load_entry_canvas_release(obs_canvas_t *canvas);
void obs_source_load_entry_canvas_release(obs_canvas_t *canvas)
{
	obs_canvas_release(canvas);
}

void obs_source_load_entry_data_release(obs_data_t *data);
void obs_source_load_entry_data_release(obs_data_t *data)
{
	obs_data_release(data);
}

uint32_t obs_source_load_entry_output_flags(const obs_source_t *source);
uint32_t obs_source_load_entry_output_flags(const obs_source_t *source)
{
	return obs_source_get_output_flags(source);
}

void obs_source_load_entry_set_volume(obs_source_t *source, float volume);
void obs_source_load_entry_set_volume(obs_source_t *source, float volume)
{
	obs_source_set_volume(source, volume);
}

void obs_source_load_entry_set_balance(obs_source_t *source, float balance);
void obs_source_load_entry_set_balance(obs_source_t *source, float balance)
{
	obs_source_set_balance_value(source, balance);
}

void obs_source_load_entry_set_sync_offset(obs_source_t *source, int64_t offset);
void obs_source_load_entry_set_sync_offset(obs_source_t *source, int64_t offset)
{
	obs_source_set_sync_offset(source, offset);
}

void obs_source_load_entry_set_audio_mixers(obs_source_t *source, uint32_t mixers);
void obs_source_load_entry_set_audio_mixers(obs_source_t *source, uint32_t mixers)
{
	obs_source_set_audio_mixers(source, mixers);
}

uint32_t obs_source_load_entry_default_flags(const obs_source_t *source);
uint32_t obs_source_load_entry_default_flags(const obs_source_t *source)
{
	return source->default_flags;
}

void obs_source_load_entry_set_flags(obs_source_t *source, uint32_t flags);
void obs_source_load_entry_set_flags(obs_source_t *source, uint32_t flags)
{
	obs_source_set_flags(source, flags);
}

void obs_source_load_entry_set_enabled(obs_source_t *source, bool enabled);
void obs_source_load_entry_set_enabled(obs_source_t *source, bool enabled)
{
	obs_source_set_enabled(source, enabled);
}

void obs_source_load_entry_set_muted(obs_source_t *source, bool muted);
void obs_source_load_entry_set_muted(obs_source_t *source, bool muted)
{
	obs_source_set_muted(source, muted);
}

void obs_source_load_entry_enable_push_to_mute(obs_source_t *source, bool enabled);
void obs_source_load_entry_enable_push_to_mute(obs_source_t *source, bool enabled)
{
	obs_source_enable_push_to_mute(source, enabled);
}

void obs_source_load_entry_set_push_to_mute_delay(obs_source_t *source, uint64_t delay);
void obs_source_load_entry_set_push_to_mute_delay(obs_source_t *source, uint64_t delay)
{
	obs_source_set_push_to_mute_delay(source, delay);
}

void obs_source_load_entry_enable_push_to_talk(obs_source_t *source, bool enabled);
void obs_source_load_entry_enable_push_to_talk(obs_source_t *source, bool enabled)
{
	obs_source_enable_push_to_talk(source, enabled);
}

void obs_source_load_entry_set_push_to_talk_delay(obs_source_t *source, uint64_t delay);
void obs_source_load_entry_set_push_to_talk_delay(obs_source_t *source, uint64_t delay)
{
	obs_source_set_push_to_talk_delay(source, delay);
}

void obs_source_load_entry_set_deinterlace_mode(obs_source_t *source, int mode);
void obs_source_load_entry_set_deinterlace_mode(obs_source_t *source, int mode)
{
	obs_source_set_deinterlace_mode(source, (enum obs_deinterlace_mode)mode);
}

void obs_source_load_entry_set_deinterlace_field_order(obs_source_t *source, int order);
void obs_source_load_entry_set_deinterlace_field_order(obs_source_t *source, int order)
{
	obs_source_set_deinterlace_field_order(source, (enum obs_deinterlace_field_order)order);
}

void obs_source_load_entry_set_monitoring_enabled(obs_source_t *source, bool enabled);
void obs_source_load_entry_set_monitoring_enabled(obs_source_t *source, bool enabled)
{
	obs_source_set_monitoring_enabled(source, enabled);
}

obs_data_t *obs_source_load_entry_private_settings(const obs_source_t *source);
obs_data_t *obs_source_load_entry_private_settings(const obs_source_t *source)
{
	return source->private_settings;
}

void obs_source_load_entry_set_private_settings(obs_source_t *source, obs_data_t *data);
void obs_source_load_entry_set_private_settings(obs_source_t *source, obs_data_t *data)
{
	source->private_settings = data;
}

obs_data_t *obs_source_load_entry_data_create(void);
obs_data_t *obs_source_load_entry_data_create(void)
{
	return obs_data_create();
}

size_t obs_source_load_entry_array_count(obs_data_array_t *array);
size_t obs_source_load_entry_array_count(obs_data_array_t *array)
{
	return obs_data_array_count(array);
}

obs_data_t *obs_source_load_entry_array_item(obs_data_array_t *array, size_t index);
obs_data_t *obs_source_load_entry_array_item(obs_data_array_t *array, size_t index)
{
	return obs_data_array_item(array, index);
}

void obs_source_load_entry_filter_add(obs_source_t *source, obs_source_t *filter);
void obs_source_load_entry_filter_add(obs_source_t *source, obs_source_t *filter)
{
	obs_source_filter_add(source, filter);
}

void obs_source_load_entry_release(obs_source_t *source);
void obs_source_load_entry_release(obs_source_t *source)
{
	obs_source_release(source);
}

void obs_source_load_entry_array_release(obs_data_array_t *array);
void obs_source_load_entry_array_release(obs_data_array_t *array)
{
	obs_data_array_release(array);
}
