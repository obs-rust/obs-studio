#include "libobs/build/libobs.pch.h"

/* Live adapter for obs_encoder_update() in rust/obs-output (#6329). The Rust
 * core runs these in the original's order; C keeps the settings object, the
 * codec data, the type's callback and its profiler timing, the active flag,
 * the group mutex and fields and the reconfigure copies, so no layout is
 * mirrored. Hidden in libobs: not EXPORT. The group copies also serve
 * obs-encoder-update-support.c.h, which lets the original run in the C
 * reference's isolated group. */
struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group);
void group_reconfig_set(struct obs_encoder_group *group, const struct obs_encoder_group_reconfig *reconfig);

obs_data_t *obs_encoder_update_entry_settings(const obs_encoder_t *encoder);
bool obs_encoder_update_entry_has_data(const obs_encoder_t *encoder);
bool obs_encoder_update_entry_has_callback(const obs_encoder_t *encoder);
bool obs_encoder_update_entry_active(const obs_encoder_t *encoder);
void obs_encoder_update_entry_call(obs_encoder_t *encoder);
struct obs_encoder_group *obs_encoder_update_entry_group(const obs_encoder_t *encoder);
void obs_encoder_update_entry_request_reconfigure(obs_encoder_t *encoder);
void obs_encoder_update_entry_lock_group(struct obs_encoder_group *group);
void obs_encoder_update_entry_unlock_group(struct obs_encoder_group *group);
void obs_encoder_update_entry_group_reconfig(const struct obs_encoder_group *group,
					     struct obs_encoder_group_reconfig *reconfig);
void obs_encoder_update_entry_set_group_reconfig(struct obs_encoder_group *group,
						 const struct obs_encoder_group_reconfig *reconfig);
size_t obs_encoder_update_entry_group_encoders(const struct obs_encoder_group *group);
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

struct obs_encoder_group *obs_encoder_update_entry_group(const obs_encoder_t *encoder)
{
	return encoder->encoder_group;
}

void obs_encoder_update_entry_request_reconfigure(obs_encoder_t *encoder)
{
	encoder->reconfigure_requested = true;
}

void obs_encoder_update_entry_lock_group(struct obs_encoder_group *group)
{
	pthread_mutex_lock(&group->mutex);
}

void obs_encoder_update_entry_unlock_group(struct obs_encoder_group *group)
{
	pthread_mutex_unlock(&group->mutex);
}

void obs_encoder_update_entry_group_reconfig(const struct obs_encoder_group *group,
					     struct obs_encoder_group_reconfig *reconfig)
{
	*reconfig = group_reconfig_get(group);
}

void obs_encoder_update_entry_set_group_reconfig(struct obs_encoder_group *group,
						 const struct obs_encoder_group_reconfig *reconfig)
{
	group_reconfig_set(group, reconfig);
}

size_t obs_encoder_update_entry_group_encoders(const struct obs_encoder_group *group)
{
	return group->encoders.num;
}

uint64_t obs_encoder_update_entry_last_handled(const obs_encoder_t *encoder)
{
	return encoder->last_handled_reconfigure_request;
}
