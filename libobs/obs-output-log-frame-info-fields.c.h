#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust log_frame_info() (#6716), the frame log of
 * an output with video that stops: the video's drawn and lagged counters,
 * the output's starting counts, its dropped and total frames, and every
 * line with its format string, so the log text cannot change. Rust decides
 * which lines are logged, with which numbers, in which order. Hidden in
 * libobs: not EXPORT.
 *
 * log_frame_info() is static in obs-output.c.h's unity group, where
 * obs-output-end-data-capture-fields.c.h calls it: the inline forwarder
 * below keeps that name for it, on the hybrid's Rust body or the C
 * reference's original (libobs.ported-output-log-frame-info). */

void obs_output_log_frame_info(obs_output_t *output);

static inline void log_frame_info(struct obs_output *output)
{
	obs_output_log_frame_info(output);
}

void obs_output_log_frame_info_video_counts(uint32_t *total_frames, uint32_t *lagged_frames);
void obs_output_log_frame_info_video_counts(uint32_t *total_frames, uint32_t *lagged_frames)
{
	obs_video_stats_frame_counts(&obs->video.stats, total_frames, lagged_frames);
}

uint32_t obs_output_log_frame_info_starting_drawn(const obs_output_t *output);
uint32_t obs_output_log_frame_info_starting_drawn(const obs_output_t *output)
{
	return output->starting_drawn_count;
}

uint32_t obs_output_log_frame_info_starting_lagged(const obs_output_t *output);
uint32_t obs_output_log_frame_info_starting_lagged(const obs_output_t *output)
{
	return output->starting_lagged_count;
}

int obs_output_log_frame_info_frames_dropped(const obs_output_t *output);
int obs_output_log_frame_info_frames_dropped(const obs_output_t *output)
{
	return obs_output_get_frames_dropped(output);
}

int obs_output_log_frame_info_total_frames(obs_output_t *output);
int obs_output_log_frame_info_total_frames(obs_output_t *output)
{
	return (int)os_atomic_load_long(&output->total_frames);
}

void obs_output_log_frame_info_stopping(const obs_output_t *output);
void obs_output_log_frame_info_stopping(const obs_output_t *output)
{
	blog(LOG_INFO, "Output '%s': stopping", output->context.name);
}

void obs_output_log_frame_info_output(const obs_output_t *output, int frames_output);
void obs_output_log_frame_info_output(const obs_output_t *output, int frames_output)
{
	blog(LOG_INFO, "Output '%s': Total frames output: %d", output->context.name, frames_output);
}

void obs_output_log_frame_info_output_attempted(const obs_output_t *output, int frames_output, int total);
void obs_output_log_frame_info_output_attempted(const obs_output_t *output, int frames_output, int total)
{
	blog(LOG_INFO,
	     "Output '%s': Total frames output: %d"
	     " (%d attempted)",
	     output->context.name, frames_output, total);
}

void obs_output_log_frame_info_drawn(const obs_output_t *output, uint32_t frames_drawn);
void obs_output_log_frame_info_drawn(const obs_output_t *output, uint32_t frames_drawn)
{
	blog(LOG_INFO, "Output '%s': Total drawn frames: %" PRIu32, output->context.name, frames_drawn);
}

void obs_output_log_frame_info_drawn_attempted(const obs_output_t *output, uint32_t frames_drawn, uint32_t drawn);
void obs_output_log_frame_info_drawn_attempted(const obs_output_t *output, uint32_t frames_drawn, uint32_t drawn)
{
	blog(LOG_INFO, "Output '%s': Total drawn frames: %" PRIu32 " (%" PRIu32 " attempted)", output->context.name,
	     frames_drawn, drawn);
}

void obs_output_log_frame_info_lagged(const obs_output_t *output, uint32_t lagged, double percentage_lagged);
void obs_output_log_frame_info_lagged(const obs_output_t *output, uint32_t lagged, double percentage_lagged)
{
	blog(LOG_INFO,
	     "Output '%s': Number of lagged frames due "
	     "to rendering lag/stalls: %" PRIu32 " (%0.1f%%)",
	     output->context.name, lagged, percentage_lagged);
}

void obs_output_log_frame_info_dropped(const obs_output_t *output, int dropped, double percentage_dropped);
void obs_output_log_frame_info_dropped(const obs_output_t *output, int dropped, double percentage_dropped)
{
	blog(LOG_INFO,
	     "Output '%s': Number of dropped frames due "
	     "to insufficient bandwidth/connection stalls: "
	     "%d (%0.1f%%)",
	     output->context.name, dropped, percentage_dropped);
}
