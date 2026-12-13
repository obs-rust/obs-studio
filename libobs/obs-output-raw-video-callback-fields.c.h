#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust default_raw_video_callback() (#6734), the
 * frame a raw output receives from the video mix: the frame's timestamp,
 * the pause check on the output's pause record, data_active(), the output
 * profiler's begin and end, the plugin's raw_video and the total_frames
 * count. Rust decides which run and in which order. Hidden in libobs: not
 * EXPORT.
 *
 * default_raw_video_callback() is static in obs-output.c.h's unity group,
 * where hook_data_capture() connects it and the stop path disconnects it:
 * the inline forwarder below keeps that name (and one address) for both,
 * on the hybrid's Rust body or the C reference's original
 * (libobs.ported-output-raw-video-callback). */

static inline bool data_active(struct obs_output *output);

void obs_output_raw_video_callback(void *param, struct video_data *frame);

static inline void default_raw_video_callback(void *param, struct video_data *frame)
{
	obs_output_raw_video_callback(param, frame);
}

uint64_t obs_output_raw_video_callback_frame_ts(const struct video_data *frame);
uint64_t obs_output_raw_video_callback_frame_ts(const struct video_data *frame)
{
	return frame->timestamp;
}

bool obs_output_raw_video_callback_pause_check(struct obs_output *output, uint64_t timestamp);
bool obs_output_raw_video_callback_pause_check(struct obs_output *output, uint64_t timestamp)
{
	return video_pause_check(&output->pause, timestamp);
}

bool obs_output_raw_video_callback_data_active(struct obs_output *output);
bool obs_output_raw_video_callback_data_active(struct obs_output *output)
{
	return data_active(output);
}

uint64_t obs_output_raw_video_callback_profiler_begin(void);
uint64_t obs_output_raw_video_callback_profiler_begin(void)
{
	return obs_output_profiler_begin();
}

void obs_output_raw_video_callback_raw_video(struct obs_output *output, struct video_data *frame);
void obs_output_raw_video_callback_raw_video(struct obs_output *output, struct video_data *frame)
{
	output->info.raw_video(output->context.data, frame);
}

void obs_output_raw_video_callback_profiler_end(struct obs_output *output, uint64_t start);
void obs_output_raw_video_callback_profiler_end(struct obs_output *output, uint64_t start)
{
	obs_output_profiler_end(&output->profiler, start);
}

void obs_output_raw_video_callback_count_frame(struct obs_output *output);
void obs_output_raw_video_callback_count_frame(struct obs_output *output)
{
	os_atomic_inc_long(&output->total_frames);
}
