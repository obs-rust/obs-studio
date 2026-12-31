#include "libobs/build/libobs.pch.h"

/* Live adapter for obs_encoder_update() in rust/obs-output (#6329). The Rust
 * core runs these in the original's order; C keeps the settings object, the
 * codec data, the type's callback and its profiler timing and the active flag,
 * so no layout is mirrored. The group has its own owner
 * (obs-encoder-group-fields.c.h, #7706). Hidden in libobs: not EXPORT. */

obs_data_t *obs_encoder_update_entry_settings(const obs_encoder_t *encoder);
bool obs_encoder_update_entry_has_data(const obs_encoder_t *encoder);
bool obs_encoder_update_entry_has_callback(const obs_encoder_t *encoder);
bool obs_encoder_update_entry_active(const obs_encoder_t *encoder);
void obs_encoder_update_entry_call(obs_encoder_t *encoder);
void obs_encoder_update_entry_request_reconfigure(obs_encoder_t *encoder);
uint64_t obs_encoder_update_entry_last_handled(const obs_encoder_t *encoder);

obs_data_t *obs_encoder_update_entry_settings(const obs_encoder_t *encoder)
{
	return encoder->context.settings;
}

bool obs_encoder_update_entry_has_data(const obs_encoder_t *encoder)
{
	return encoder->context.data != NULL;
}

bool obs_encoder_update_entry_has_callback(const obs_encoder_t *encoder)
{
	return encoder->info.update != NULL;
}

bool obs_encoder_update_entry_active(const obs_encoder_t *encoder)
{
	return os_atomic_load_bool(&encoder->active);
}

void obs_encoder_update_entry_call(obs_encoder_t *encoder)
{
	/* Timed for the source profiler (#6085) */
	const uint64_t start = obs_settings_profiler_begin();
	encoder->info.update(encoder->context.data, encoder->context.settings);
	obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
}

void obs_encoder_update_entry_request_reconfigure(obs_encoder_t *encoder)
{
	encoder->reconfigure_requested = true;
}

uint64_t obs_encoder_update_entry_last_handled(const obs_encoder_t *encoder)
{
	return encoder->last_handled_reconfigure_request;
}
