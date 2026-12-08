#include "libobs/build/libobs.pch.h"

/* The encoder and group steps of add_connection() (#6307). The Rust core
 * runs them in the original's order; C keeps the type, the audio and video
 * info (get_audio_info() and get_video_info(), which may call the plugin),
 * the media calls with receive_audio() and receive_video(),
 * gpu_encode_available() and start_gpu_encode(), the group mutex and fields,
 * add_ready_encoder_group() and the active flag, so no layout is mirrored
 * beyond struct video_scale_info, a public struct the core passes back
 * unchanged. Hidden in libobs: not EXPORT. get_audio_info(),
 * get_video_info() and gpu_encode_available() stay in obs-encoder.c.h; the
 * entries for them also serve obs-encoder-add-connection-support.c.h, which
 * lets the original run in the C reference's isolated group (the two receive
 * callbacks are not static, so it connects the very ones remove_connection()
 * disconnects). */
static inline void get_audio_info(const struct obs_encoder *encoder, struct audio_convert_info *info);
static inline void get_video_info(struct obs_encoder *encoder, struct video_scale_info *info);
static inline bool gpu_encode_available(const struct obs_encoder *encoder);
void receive_audio(void *param, size_t mix_idx, struct audio_data *in);
void receive_video(void *param, struct video_data *frame);

int obs_encoder_add_connection_entry_type(const obs_encoder_t *encoder);
void obs_encoder_add_connection_entry_audio_info(const obs_encoder_t *encoder, struct audio_convert_info *info);
void obs_encoder_add_connection_entry_connect_audio(obs_encoder_t *encoder);
void obs_encoder_add_connection_entry_video_info(obs_encoder_t *encoder, struct video_scale_info *info);
bool obs_encoder_add_connection_entry_gpu_encode(const obs_encoder_t *encoder);
void obs_encoder_add_connection_entry_start_gpu_encode(obs_encoder_t *encoder);
void obs_encoder_add_connection_entry_start_raw_video(obs_encoder_t *encoder, const struct video_scale_info *info);
struct obs_encoder_group *obs_encoder_add_connection_entry_group(const obs_encoder_t *encoder);
void obs_encoder_add_connection_entry_lock_group(struct obs_encoder_group *group);
void obs_encoder_add_connection_entry_unlock_group(struct obs_encoder_group *group);
uint32_t obs_encoder_add_connection_entry_divisors_lcm(const struct obs_encoder_group *group);
void obs_encoder_add_connection_entry_set_divisors_lcm(struct obs_encoder_group *group, uint32_t lcm);
uint32_t obs_encoder_add_connection_entry_frame_rate_divisor(const obs_encoder_t *encoder);
uint32_t obs_encoder_add_connection_entry_group_started(const struct obs_encoder_group *group);
void obs_encoder_add_connection_entry_set_group_started(struct obs_encoder_group *group, uint32_t started);
size_t obs_encoder_add_connection_entry_group_encoders(const struct obs_encoder_group *group);
void obs_encoder_add_connection_entry_add_ready_group(obs_encoder_t *encoder);
void obs_encoder_add_connection_entry_set_active(obs_encoder_t *encoder);

int obs_encoder_add_connection_entry_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

void obs_encoder_add_connection_entry_audio_info(const obs_encoder_t *encoder, struct audio_convert_info *info)
{
	get_audio_info(encoder, info);
}

/* The original's audio route: the info starts zeroed. */
void obs_encoder_add_connection_entry_connect_audio(obs_encoder_t *encoder)
{
	struct audio_convert_info audio_info = {0};
	get_audio_info(encoder, &audio_info);

	audio_output_connect(encoder->media, encoder->mixer_idx, &audio_info, receive_audio, encoder);
}

void obs_encoder_add_connection_entry_video_info(obs_encoder_t *encoder, struct video_scale_info *info)
{
	get_video_info(encoder, info);
}

bool obs_encoder_add_connection_entry_gpu_encode(const obs_encoder_t *encoder)
{
	return gpu_encode_available(encoder);
}

void obs_encoder_add_connection_entry_start_gpu_encode(obs_encoder_t *encoder)
{
	start_gpu_encode(encoder);
}

void obs_encoder_add_connection_entry_start_raw_video(obs_encoder_t *encoder, const struct video_scale_info *info)
{
	start_raw_video(encoder->media, info, encoder->frame_rate_divisor, receive_video, encoder);
}

struct obs_encoder_group *obs_encoder_add_connection_entry_group(const obs_encoder_t *encoder)
{
	return encoder->encoder_group;
}

void obs_encoder_add_connection_entry_lock_group(struct obs_encoder_group *group)
{
	pthread_mutex_lock(&group->mutex);
}

void obs_encoder_add_connection_entry_unlock_group(struct obs_encoder_group *group)
{
	pthread_mutex_unlock(&group->mutex);
}

uint32_t obs_encoder_add_connection_entry_divisors_lcm(const struct obs_encoder_group *group)
{
	return group->frame_rate_divisors_lcm;
}

void obs_encoder_add_connection_entry_set_divisors_lcm(struct obs_encoder_group *group, uint32_t lcm)
{
	group->frame_rate_divisors_lcm = lcm;
}

uint32_t obs_encoder_add_connection_entry_frame_rate_divisor(const obs_encoder_t *encoder)
{
	return encoder->frame_rate_divisor;
}

uint32_t obs_encoder_add_connection_entry_group_started(const struct obs_encoder_group *group)
{
	return group->num_encoders_started;
}

void obs_encoder_add_connection_entry_set_group_started(struct obs_encoder_group *group, uint32_t started)
{
	group->num_encoders_started = started;
}

size_t obs_encoder_add_connection_entry_group_encoders(const struct obs_encoder_group *group)
{
	return group->encoders.num;
}

void obs_encoder_add_connection_entry_add_ready_group(obs_encoder_t *encoder)
{
	add_ready_encoder_group(encoder);
}

void obs_encoder_add_connection_entry_set_active(obs_encoder_t *encoder)
{
	os_atomic_set_bool(&encoder->active, true);
}
