#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_destroy() calls, for the C reference's isolated group
 * libobs.ported-output-destroy (#6265). Each forwards to the live adapter
 * obs-output-destroy-fields.c.h in libobs.core-output, which calls the
 * helper itself, so the original runs the same code as before. */
bool obs_output_destroy_entry_active(const obs_output_t *output);
bool obs_output_destroy_entry_reconnecting(const obs_output_t *output);
void obs_output_destroy_entry_join_end_data_capture(obs_output_t *output);
void obs_output_destroy_entry_clear_raw_audio_buffers(obs_output_t *output);
void obs_output_destroy_entry_destroy_track(struct caption_track_data **ctrack_ptr);

static inline bool active(const struct obs_output *output)
{
	return obs_output_destroy_entry_active(output);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return obs_output_destroy_entry_reconnecting(output);
}

static inline void join_end_data_capture_thread(struct obs_output *output)
{
	obs_output_destroy_entry_join_end_data_capture(output);
}

static inline void clear_raw_audio_buffers(obs_output_t *output)
{
	obs_output_destroy_entry_clear_raw_audio_buffers(output);
}

static void destroy_caption_track(struct caption_track_data **ctrack_ptr)
{
	obs_output_destroy_entry_destroy_track(ctrack_ptr);
}
