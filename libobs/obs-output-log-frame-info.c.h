#include "libobs/build/libobs.pch.h"

/* The frame log of an output with video that stops (#6716):
 * log_frame_info() reads the video's drawn and lagged counters, the
 * output's starting counts, its dropped and total frames, and logs the
 * numbers obs_output_stop_stats() returns. Moved verbatim out of
 * obs-output.c.h. */

static void log_frame_info(struct obs_output *output)
{
	struct obs_core_video *video = &obs->video;

	uint32_t total_frames;
	uint32_t lagged_frames;
	obs_video_stats_frame_counts(&video->stats, &total_frames, &lagged_frames);
	uint32_t starting_drawn = output->starting_drawn_count;
	uint32_t starting_lagged = output->starting_lagged_count;

	int dropped = obs_output_get_frames_dropped(output);
	int total = (int)os_atomic_load_long(&output->total_frames);

	struct obs_output_stop_stats stats =
		obs_output_stop_stats(total_frames, lagged_frames, starting_drawn, starting_lagged, dropped, total);

	blog(LOG_INFO, "Output '%s': stopping", output->context.name);
	if (!stats.output_attempted)
		blog(LOG_INFO, "Output '%s': Total frames output: %d", output->context.name, stats.frames_output);
	else
		blog(LOG_INFO,
		     "Output '%s': Total frames output: %d"
		     " (%d attempted)",
		     output->context.name, stats.frames_output, total);

	if (!stats.drawn_attempted)
		blog(LOG_INFO, "Output '%s': Total drawn frames: %" PRIu32, output->context.name, stats.frames_drawn);
	else
		blog(LOG_INFO, "Output '%s': Total drawn frames: %" PRIu32 " (%" PRIu32 " attempted)",
		     output->context.name, stats.frames_drawn, stats.drawn);

	if (stats.lag_line)
		blog(LOG_INFO,
		     "Output '%s': Number of lagged frames due "
		     "to rendering lag/stalls: %" PRIu32 " (%0.1f%%)",
		     output->context.name, stats.lagged, stats.percentage_lagged);
	if (stats.drop_line)
		blog(LOG_INFO,
		     "Output '%s': Number of dropped frames due "
		     "to insufficient bandwidth/connection stalls: "
		     "%d (%0.1f%%)",
		     output->context.name, dropped, stats.percentage_dropped);
}
