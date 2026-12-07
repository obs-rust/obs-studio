#include "libobs/build/libobs.pch.h"

/* The encoder and group steps of remove_connection() (#6296). The Rust core
 * runs them in the original's order; C keeps the type, the media calls with
 * receive_audio() and receive_video(), gpu_encode_available(), the group
 * mutex and fields, the reconfigure copies, obs_encoder_shutdown() and the
 * encoder's flags, so no layout is mirrored. Hidden in libobs: not EXPORT.
 * gpu_encode_available(), receive_audio(), receive_video() and the group
 * reconfigure copies stay in obs-encoder.c.h; the entries for
 * gpu_encode_available() and the copies also serve
 * obs-encoder-remove-connection-support.c.h, which lets the original run in
 * the C reference's isolated group (the two receive callbacks are not
 * static, so it disconnects the ones add_connection() connected). */
static inline bool gpu_encode_available(const struct obs_encoder *encoder);
void receive_audio(void *param, size_t mix_idx, struct audio_data *in);
void receive_video(void *param, struct video_data *frame);
static inline struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group);
static inline void group_reconfig_set(struct obs_encoder_group *group,
				      const struct obs_encoder_group_reconfig *reconfig);

int obs_encoder_remove_connection_entry_type(const obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_disconnect_audio(obs_encoder_t *encoder);
bool obs_encoder_remove_connection_entry_gpu_encode(const obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_stop_gpu_encode(obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_stop_raw_video(obs_encoder_t *encoder);
struct obs_encoder_group *obs_encoder_remove_connection_entry_group(const obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_lock_group(struct obs_encoder_group *group);
void obs_encoder_remove_connection_entry_unlock_group(struct obs_encoder_group *group);
uint32_t obs_encoder_remove_connection_entry_group_started(const struct obs_encoder_group *group);
void obs_encoder_remove_connection_entry_set_group_started(struct obs_encoder_group *group, uint32_t started);
void obs_encoder_remove_connection_entry_clear_start_timestamp(struct obs_encoder_group *group);
void obs_encoder_remove_connection_entry_reset_divisors_lcm(struct obs_encoder_group *group);
void obs_encoder_remove_connection_entry_group_reconfig(const struct obs_encoder_group *group,
							struct obs_encoder_group_reconfig *reconfig);
void obs_encoder_remove_connection_entry_set_group_reconfig(struct obs_encoder_group *group,
							    const struct obs_encoder_group_reconfig *reconfig);
void obs_encoder_remove_connection_entry_shutdown(obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_clear_initialized(obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_set_inactive(obs_encoder_t *encoder);

int obs_encoder_remove_connection_entry_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

void obs_encoder_remove_connection_entry_disconnect_audio(obs_encoder_t *encoder)
{
	audio_output_disconnect(encoder->media, encoder->mixer_idx, receive_audio, encoder);
}

bool obs_encoder_remove_connection_entry_gpu_encode(const obs_encoder_t *encoder)
{
	return gpu_encode_available(encoder);
}

void obs_encoder_remove_connection_entry_stop_gpu_encode(obs_encoder_t *encoder)
{
	stop_gpu_encode(encoder);
}

void obs_encoder_remove_connection_entry_stop_raw_video(obs_encoder_t *encoder)
{
	stop_raw_video(encoder->media, receive_video, encoder);
}

struct obs_encoder_group *obs_encoder_remove_connection_entry_group(const obs_encoder_t *encoder)
{
	return encoder->encoder_group;
}

void obs_encoder_remove_connection_entry_lock_group(struct obs_encoder_group *group)
{
	pthread_mutex_lock(&group->mutex);
}

void obs_encoder_remove_connection_entry_unlock_group(struct obs_encoder_group *group)
{
	pthread_mutex_unlock(&group->mutex);
}

uint32_t obs_encoder_remove_connection_entry_group_started(const struct obs_encoder_group *group)
{
	return group->num_encoders_started;
}

void obs_encoder_remove_connection_entry_set_group_started(struct obs_encoder_group *group, uint32_t started)
{
	group->num_encoders_started = started;
}

void obs_encoder_remove_connection_entry_clear_start_timestamp(struct obs_encoder_group *group)
{
	group->start_timestamp = 0;
}

void obs_encoder_remove_connection_entry_reset_divisors_lcm(struct obs_encoder_group *group)
{
	group->frame_rate_divisors_lcm = 1;
}

void obs_encoder_remove_connection_entry_group_reconfig(const struct obs_encoder_group *group,
							struct obs_encoder_group_reconfig *reconfig)
{
	*reconfig = group_reconfig_get(group);
}

void obs_encoder_remove_connection_entry_set_group_reconfig(struct obs_encoder_group *group,
							    const struct obs_encoder_group_reconfig *reconfig)
{
	group_reconfig_set(group, reconfig);
}

void obs_encoder_remove_connection_entry_shutdown(obs_encoder_t *encoder)
{
	obs_encoder_shutdown(encoder);
}

void obs_encoder_remove_connection_entry_clear_initialized(obs_encoder_t *encoder)
{
	encoder->initialized = false;
}

void obs_encoder_remove_connection_entry_set_inactive(obs_encoder_t *encoder)
{
	os_atomic_set_bool(&encoder->active, false);
}
