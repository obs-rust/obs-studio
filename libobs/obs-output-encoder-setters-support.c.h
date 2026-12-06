#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original encoder
 * setters call, for the C reference's isolated group
 * libobs.ported-output-encoder-setters (#6200). Each forwards to the live
 * adapter obs-output-encoder-setters-fields.c.h in libobs.core-output, which
 * calls the helper itself, so the original runs the same code as before. */
bool obs_output_encoder_setters_flag_encoded(const obs_output_t *output, const char *func, bool inverse);
bool obs_output_encoder_setters_flag_kind(const obs_output_t *output, bool video, const char *func);
bool obs_output_encoder_setters_active(const obs_output_t *output);
void obs_output_encoder_setters_destroy_track(struct caption_track_data **ctrack_ptr);
struct caption_track_data *obs_output_encoder_setters_create_track(void);

static inline bool active(const struct obs_output *output)
{
	return obs_output_encoder_setters_active(output);
}

static inline bool log_flag_encoded(const struct obs_output *output, const char *func_name, bool inverse_log)
{
	return obs_output_encoder_setters_flag_encoded(output, func_name, inverse_log);
}

static inline bool log_flag_video(const struct obs_output *output, const char *func_name)
{
	return obs_output_encoder_setters_flag_kind(output, true, func_name);
}

static inline bool log_flag_audio(const struct obs_output *output, const char *func_name)
{
	return obs_output_encoder_setters_flag_kind(output, false, func_name);
}

static void destroy_caption_track(struct caption_track_data **ctrack_ptr)
{
	obs_output_encoder_setters_destroy_track(ctrack_ptr);
}

static struct caption_track_data *create_caption_track(void)
{
	return obs_output_encoder_setters_create_track();
}
