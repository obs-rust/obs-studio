#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_save_source() (#6549): each is one call
 * or one field read or write of the original, on a source whose layout stays
 * in C. Which steps are made, and in which order, is the Rust shim's; the C
 * reference keeps the original (obs-source-save-entry.c.h). */

obs_data_array_t *obs_source_save_array_create(void);
obs_data_array_t *obs_source_save_array_create(void)
{
	return obs_data_array_create();
}

obs_data_t *obs_source_save_data_create(void);
obs_data_t *obs_source_save_data_create(void)
{
	return obs_data_create();
}

obs_data_t *obs_source_save_settings(obs_source_t *source);
obs_data_t *obs_source_save_settings(obs_source_t *source)
{
	return obs_source_get_settings(source);
}

obs_data_t *obs_source_save_hotkey_data(const obs_source_t *source);
obs_data_t *obs_source_save_hotkey_data(const obs_source_t *source)
{
	return source->context.hotkey_data;
}

float obs_source_save_volume(const obs_source_t *source);
float obs_source_save_volume(const obs_source_t *source)
{
	return obs_source_get_volume(source);
}

float obs_source_save_balance(const obs_source_t *source);
float obs_source_save_balance(const obs_source_t *source)
{
	return obs_source_get_balance_value(source);
}

uint32_t obs_source_save_mixers(const obs_source_t *source);
uint32_t obs_source_save_mixers(const obs_source_t *source)
{
	return obs_source_get_audio_mixers(source);
}

int64_t obs_source_save_sync(const obs_source_t *source);
int64_t obs_source_save_sync(const obs_source_t *source)
{
	return obs_source_get_sync_offset(source);
}

uint32_t obs_source_save_flags(const obs_source_t *source);
uint32_t obs_source_save_flags(const obs_source_t *source)
{
	return obs_source_get_flags(source);
}

const char *obs_source_save_name(const obs_source_t *source);
const char *obs_source_save_name(const obs_source_t *source)
{
	return obs_source_get_name(source);
}

const char *obs_source_save_uuid(const obs_source_t *source);
const char *obs_source_save_uuid(const obs_source_t *source)
{
	return obs_source_get_uuid(source);
}

const char *obs_source_save_unversioned_id(const obs_source_t *source);
const char *obs_source_save_unversioned_id(const obs_source_t *source)
{
	return source->info.unversioned_id;
}

const char *obs_source_save_versioned_id(const obs_source_t *source);
const char *obs_source_save_versioned_id(const obs_source_t *source)
{
	return source->info.id;
}

bool obs_source_save_enabled(const obs_source_t *source);
bool obs_source_save_enabled(const obs_source_t *source)
{
	return obs_source_enabled(source);
}

bool obs_source_save_muted(const obs_source_t *source);
bool obs_source_save_muted(const obs_source_t *source)
{
	return obs_source_muted(source);
}

bool obs_source_save_push_to_mute(obs_source_t *source);
bool obs_source_save_push_to_mute(obs_source_t *source)
{
	return obs_source_push_to_mute_enabled(source);
}

uint64_t obs_source_save_push_to_mute_delay(obs_source_t *source);
uint64_t obs_source_save_push_to_mute_delay(obs_source_t *source)
{
	return obs_source_get_push_to_mute_delay(source);
}

bool obs_source_save_push_to_talk(obs_source_t *source);
bool obs_source_save_push_to_talk(obs_source_t *source)
{
	return obs_source_push_to_talk_enabled(source);
}

uint64_t obs_source_save_push_to_talk_delay(obs_source_t *source);
uint64_t obs_source_save_push_to_talk_delay(obs_source_t *source)
{
	return obs_source_get_push_to_talk_delay(source);
}

bool obs_source_save_monitoring(const obs_source_t *source);
bool obs_source_save_monitoring(const obs_source_t *source)
{
	return obs_source_get_monitoring_enabled(source);
}

int obs_source_save_deinterlace_mode(const obs_source_t *source);
int obs_source_save_deinterlace_mode(const obs_source_t *source)
{
	return (int)obs_source_get_deinterlace_mode(source);
}

int obs_source_save_deinterlace_field_order(const obs_source_t *source);
int obs_source_save_deinterlace_field_order(const obs_source_t *source)
{
	return (int)obs_source_get_deinterlace_field_order(source);
}

obs_canvas_t *obs_source_save_canvas(const obs_source_t *source);
obs_canvas_t *obs_source_save_canvas(const obs_source_t *source)
{
	return obs_source_get_canvas(source);
}

void obs_source_save_source_save(obs_source_t *source);
void obs_source_save_source_save(obs_source_t *source)
{
	obs_source_save(source);
}

obs_data_t *obs_source_save_hotkeys(obs_source_t *source);
obs_data_t *obs_source_save_hotkeys(obs_source_t *source)
{
	return obs_hotkeys_save_source(source);
}

/* Stores the saved bindings and returns the data they replace, under the
 * hotkey mutex: obs_hotkey_register_internal() and init_hotkeys() read the
 * source's hotkey data under it on other threads (#8421). */
obs_data_t *obs_source_save_swap_hotkey_data(obs_source_t *source, obs_data_t *data);
obs_data_t *obs_source_save_swap_hotkey_data(obs_source_t *source, obs_data_t *data)
{
	obs_hotkeys_mutex_lock();
	obs_data_t *old = source->context.hotkey_data;
	source->context.hotkey_data = data;
	obs_hotkeys_mutex_unlock();
	return old;
}

void obs_source_save_data_release(obs_data_t *data);
void obs_source_save_data_release(obs_data_t *data)
{
	obs_data_release(data);
}

void obs_source_save_set_int(obs_data_t *data, const char *name, long long value);
void obs_source_save_set_int(obs_data_t *data, const char *name, long long value)
{
	obs_data_set_int(data, name, value);
}

void obs_source_save_set_string(obs_data_t *data, const char *name, const char *value);
void obs_source_save_set_string(obs_data_t *data, const char *name, const char *value)
{
	obs_data_set_string(data, name, value);
}

void obs_source_save_set_obj(obs_data_t *data, const char *name, obs_data_t *obj);
void obs_source_save_set_obj(obs_data_t *data, const char *name, obs_data_t *obj)
{
	obs_data_set_obj(data, name, obj);
}

void obs_source_save_set_double(obs_data_t *data, const char *name, double value);
void obs_source_save_set_double(obs_data_t *data, const char *name, double value)
{
	obs_data_set_double(data, name, value);
}

void obs_source_save_set_bool(obs_data_t *data, const char *name, bool value);
void obs_source_save_set_bool(obs_data_t *data, const char *name, bool value)
{
	obs_data_set_bool(data, name, value);
}

void obs_source_save_set_array(obs_data_t *data, const char *name, obs_data_array_t *array);
void obs_source_save_set_array(obs_data_t *data, const char *name, obs_data_array_t *array)
{
	obs_data_set_array(data, name, array);
}

const char *obs_source_save_canvas_uuid(const obs_canvas_t *canvas);
const char *obs_source_save_canvas_uuid(const obs_canvas_t *canvas)
{
	return obs_canvas_get_uuid(canvas);
}

void obs_source_save_canvas_release(obs_canvas_t *canvas);
void obs_source_save_canvas_release(obs_canvas_t *canvas)
{
	obs_canvas_release(canvas);
}

obs_data_t *obs_source_save_private_settings(const obs_source_t *source);
obs_data_t *obs_source_save_private_settings(const obs_source_t *source)
{
	return source->private_settings;
}

bool obs_source_save_is_transition(const obs_source_t *source);
bool obs_source_save_is_transition(const obs_source_t *source)
{
	return source->info.type == OBS_SOURCE_TYPE_TRANSITION;
}

void obs_source_save_transition_save(obs_source_t *source, obs_data_t *data);
void obs_source_save_transition_save(obs_source_t *source, obs_data_t *data)
{
	obs_transition_save(source, data);
}

void obs_source_save_filter_lock(obs_source_t *source);
void obs_source_save_filter_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->filter_mutex);
}

void obs_source_save_filter_unlock(obs_source_t *source);
void obs_source_save_filter_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->filter_mutex);
}

size_t obs_source_save_filter_count(const obs_source_t *source);
size_t obs_source_save_filter_count(const obs_source_t *source)
{
	return source->filters.num;
}

obs_source_t *obs_source_save_filter_at(const obs_source_t *source, size_t index);
obs_source_t *obs_source_save_filter_at(const obs_source_t *source, size_t index)
{
	return source->filters.array[index];
}

obs_source_t *obs_source_save_get_ref(obs_source_t *source);
obs_source_t *obs_source_save_get_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

void obs_source_save_release(obs_source_t *source);
void obs_source_save_release(obs_source_t *source)
{
	obs_source_release(source);
}

void obs_source_save_array_push(obs_data_array_t *array, obs_data_t *data);
void obs_source_save_array_push(obs_data_array_t *array, obs_data_t *data)
{
	obs_data_array_push_back(array, data);
}

void obs_source_save_array_release(obs_data_array_t *array);
void obs_source_save_array_release(obs_data_array_t *array)
{
	obs_data_array_release(array);
}
