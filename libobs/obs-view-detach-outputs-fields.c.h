#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_view_detach_outputs(). The core's mix
 * list, the outputs list and their two mutexes stay in C; Rust decides when
 * each is locked, read or written, in the original's order. As in the
 * original, a mix entry is read without a NULL check (the caller reads its
 * view first), the outputs list is read under outputs_mutex and the encoders
 * list under encoders_mutex. */
video_t *obs_view_detach_outputs_mix_video(size_t index);
video_t *obs_view_detach_outputs_mix_video(size_t index)
{
	return obs->video.mixes.array[index]->video;
}

void obs_view_detach_outputs_outputs_lock(void);
void obs_view_detach_outputs_outputs_lock(void)
{
	pthread_mutex_lock(&obs->data.outputs_mutex);
}

void obs_view_detach_outputs_outputs_unlock(void);
void obs_view_detach_outputs_outputs_unlock(void)
{
	pthread_mutex_unlock(&obs->data.outputs_mutex);
}

struct obs_output *obs_view_detach_outputs_output_first(void);
struct obs_output *obs_view_detach_outputs_output_first(void)
{
	return (struct obs_output *)obs_context_registry_first(OBS_OBJ_TYPE_OUTPUT);
}

struct obs_output *obs_view_detach_outputs_output_next(struct obs_output *output);
struct obs_output *obs_view_detach_outputs_output_next(struct obs_output *output)
{
	return (struct obs_output *)obs_context_registry_next(&output->context);
}

video_t *obs_view_detach_outputs_output_video(const struct obs_output *output);
video_t *obs_view_detach_outputs_output_video(const struct obs_output *output)
{
	return output->video;
}

void obs_view_detach_outputs_output_set_video(struct obs_output *output, video_t *video);
void obs_view_detach_outputs_output_set_video(struct obs_output *output, video_t *video)
{
	output->video = video;
}

void obs_view_detach_outputs_encoders_lock(void);
void obs_view_detach_outputs_encoders_lock(void)
{
	pthread_mutex_lock(&obs->data.encoders_mutex);
}

void obs_view_detach_outputs_encoders_unlock(void);
void obs_view_detach_outputs_encoders_unlock(void)
{
	pthread_mutex_unlock(&obs->data.encoders_mutex);
}

struct obs_encoder *obs_view_detach_outputs_encoder_first(void);
struct obs_encoder *obs_view_detach_outputs_encoder_first(void)
{
	return (struct obs_encoder *)obs_context_registry_first(OBS_OBJ_TYPE_ENCODER);
}

struct obs_encoder *obs_view_detach_outputs_encoder_next(struct obs_encoder *encoder);
struct obs_encoder *obs_view_detach_outputs_encoder_next(struct obs_encoder *encoder)
{
	return (struct obs_encoder *)obs_context_registry_next(&encoder->context);
}

void *obs_view_detach_outputs_encoder_media(const struct obs_encoder *encoder);
void *obs_view_detach_outputs_encoder_media(const struct obs_encoder *encoder)
{
	return encoder->media;
}

void obs_view_detach_outputs_encoder_set_media(struct obs_encoder *encoder, void *media);
void obs_view_detach_outputs_encoder_set_media(struct obs_encoder *encoder, void *media)
{
	encoder->media = media;
}

/* Frees the child video_t an encoder's frame rate divisor made of its media,
 * if it has one. */
void obs_view_detach_outputs_encoder_drop_fps_override(struct obs_encoder *encoder);
void obs_view_detach_outputs_encoder_drop_fps_override(struct obs_encoder *encoder)
{
	if (encoder->fps_override) {
		video_output_free_frame_rate_divisor(encoder->fps_override);
		encoder->fps_override = NULL;
	}
}
