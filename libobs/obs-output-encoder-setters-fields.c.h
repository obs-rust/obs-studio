#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_set_video_encoder2(),
 * obs_output_set_video_encoder() and obs_output_set_audio_encoder() (#6200).
 * The Rust core runs them in the original's order; C keeps the NULL check
 * and its diagnostic, the flag checks and their logs, the fields, the
 * encoder reference counting and output links, the caption tracks and the
 * scaled size call, so no layout is mirrored. The C reference's original
 * (libobs.ported-output-encoder-setters) reaches the unity-local helpers of
 * obs-output.c.h through the last four. */

/* Unity-local helpers remain in obs-output.c.h, later in this group. */
static inline bool active(const struct obs_output *output);
static inline bool log_flag_encoded(const struct obs_output *output, const char *func_name, bool inverse_log);
static inline bool log_flag_video(const struct obs_output *output, const char *func_name);
static inline bool log_flag_audio(const struct obs_output *output, const char *func_name);
static void destroy_caption_track(struct caption_track_data **ctrack_ptr);
static struct caption_track_data *create_caption_track(void);

bool obs_output_encoder_setters_valid(const obs_output_t *output, const char *func);
bool obs_output_encoder_setters_flag_encoded(const obs_output_t *output, const char *func, bool inverse);
bool obs_output_encoder_setters_flag_kind(const obs_output_t *output, bool video, const char *func);
int obs_output_encoder_setters_type(const obs_encoder_t *encoder);
bool obs_output_encoder_setters_active(const obs_output_t *output);
const char *obs_output_encoder_setters_name(const obs_output_t *output);
uint32_t obs_output_encoder_setters_flags(const obs_output_t *output);
obs_encoder_t *obs_output_encoder_setters_slot(const obs_output_t *output, bool video, size_t idx);
void obs_output_encoder_setters_store(obs_output_t *output, bool video, size_t idx, obs_encoder_t *encoder);
void obs_output_encoder_setters_remove(obs_encoder_t *encoder, obs_output_t *output);
void obs_output_encoder_setters_release(obs_encoder_t *encoder);
obs_encoder_t *obs_output_encoder_setters_get_ref(obs_encoder_t *encoder);
void obs_output_encoder_setters_add(obs_encoder_t *encoder, obs_output_t *output);
void obs_output_encoder_setters_destroy_caption(obs_output_t *output, size_t idx);
void obs_output_encoder_setters_create_caption(obs_output_t *output, size_t idx);
void obs_output_encoder_setters_clear_caption(obs_output_t *output, size_t idx);
uint32_t obs_output_encoder_setters_scaled_width(const obs_output_t *output);
uint32_t obs_output_encoder_setters_scaled_height(const obs_output_t *output);
void obs_output_encoder_setters_set_scaled_size(obs_encoder_t *encoder, uint32_t width, uint32_t height);
void obs_output_encoder_setters_destroy_track(struct caption_track_data **ctrack_ptr);
struct caption_track_data *obs_output_encoder_setters_create_track(void);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_encoder_setters_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_encoder_setters_flag_encoded(const obs_output_t *output, const char *func, bool inverse)
{
	return log_flag_encoded(output, func, inverse);
}

bool obs_output_encoder_setters_flag_kind(const obs_output_t *output, bool video, const char *func)
{
	return video ? log_flag_video(output, func) : log_flag_audio(output, func);
}

int obs_output_encoder_setters_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

bool obs_output_encoder_setters_active(const obs_output_t *output)
{
	return active(output);
}

const char *obs_output_encoder_setters_name(const obs_output_t *output)
{
	return output->context.name;
}

uint32_t obs_output_encoder_setters_flags(const obs_output_t *output)
{
	return output->info.flags;
}

obs_encoder_t *obs_output_encoder_setters_slot(const obs_output_t *output, bool video, size_t idx)
{
	return video ? output->video_encoders[idx] : output->audio_encoders[idx];
}

void obs_output_encoder_setters_store(obs_output_t *output, bool video, size_t idx, obs_encoder_t *encoder)
{
	if (video)
		output->video_encoders[idx] = encoder;
	else
		output->audio_encoders[idx] = encoder;
}

void obs_output_encoder_setters_remove(obs_encoder_t *encoder, obs_output_t *output)
{
	obs_encoder_remove_output(encoder, output);
}

void obs_output_encoder_setters_release(obs_encoder_t *encoder)
{
	obs_encoder_release(encoder);
}

obs_encoder_t *obs_output_encoder_setters_get_ref(obs_encoder_t *encoder)
{
	return obs_encoder_get_ref(encoder);
}

void obs_output_encoder_setters_add(obs_encoder_t *encoder, obs_output_t *output)
{
	obs_encoder_add_output(encoder, output);
}

void obs_output_encoder_setters_destroy_caption(obs_output_t *output, size_t idx)
{
	destroy_caption_track(&output->caption_tracks[idx]);
}

void obs_output_encoder_setters_create_caption(obs_output_t *output, size_t idx)
{
	output->caption_tracks[idx] = create_caption_track();
}

void obs_output_encoder_setters_clear_caption(obs_output_t *output, size_t idx)
{
	output->caption_tracks[idx] = NULL;
}

uint32_t obs_output_encoder_setters_scaled_width(const obs_output_t *output)
{
	return output->scaled_width;
}

uint32_t obs_output_encoder_setters_scaled_height(const obs_output_t *output)
{
	return output->scaled_height;
}

void obs_output_encoder_setters_set_scaled_size(obs_encoder_t *encoder, uint32_t width, uint32_t height)
{
	obs_encoder_set_scaled_size(encoder, width, height);
}

void obs_output_encoder_setters_destroy_track(struct caption_track_data **ctrack_ptr)
{
	destroy_caption_track(ctrack_ptr);
}

struct caption_track_data *obs_output_encoder_setters_create_track(void)
{
	return create_caption_track();
}
