#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust async_tick() (declared in obs-source.c.h, no
 * EXPORT; obs-source::ffi::source_async_tick, #5929), each one access of
 * obs-source-async-tick.c.h: the canvas frame time, the deinterlace mode,
 * last_sys_timestamp, last_frame_ts, async_unbuffered, async_update_texture,
 * the format of the textures, the graphics context, and the calls of
 * deinterlace_process_last_frame(), filter_async_video() and
 * set_async_texture_size(). async_mutex, the slots, the queue and the
 * frames are the Rust owner's (obs-source-async-frames-fields.c.h, #7690).
 * The callers pass a live source and a frame the source holds. */

uint64_t obs_source_async_tick_frame_time(void);
uint64_t obs_source_async_tick_frame_time(void)
{
	return obs_video_stats_frame_time(&obs->video.stats);
}

bool obs_source_async_tick_deinterlacing(const obs_source_t *source);
bool obs_source_async_tick_deinterlacing(const obs_source_t *source)
{
	return os_atomic_load_long(&source->deinterlace_mode) != OBS_DEINTERLACE_MODE_DISABLE;
}

void obs_source_async_tick_deinterlace_last_frame(obs_source_t *source, uint64_t sys_time);
void obs_source_async_tick_deinterlace_last_frame(obs_source_t *source, uint64_t sys_time)
{
	deinterlace_process_last_frame(source, sys_time);
}

void obs_source_async_tick_remove_frame(obs_source_t *source, struct obs_source_frame *frame);
void obs_source_async_tick_remove_frame(obs_source_t *source, struct obs_source_frame *frame)
{
	remove_async_frame(source, frame);
}

uint64_t obs_source_async_tick_last_sys_timestamp(const obs_source_t *source);
uint64_t obs_source_async_tick_last_sys_timestamp(const obs_source_t *source)
{
	return source->last_sys_timestamp;
}

void obs_source_async_tick_set_last_sys_timestamp(obs_source_t *source, uint64_t ts);
void obs_source_async_tick_set_last_sys_timestamp(obs_source_t *source, uint64_t ts)
{
	source->last_sys_timestamp = ts;
}

uint64_t obs_source_async_tick_last_frame_ts(const obs_source_t *source);
uint64_t obs_source_async_tick_last_frame_ts(const obs_source_t *source)
{
	return source->last_frame_ts;
}

/* last_frame_ts by address: the audio monitors read it on the source's audio
 * path with no lock, so the Rust side stores it as a relaxed 64-bit atomic
 * (#7089). */
uint64_t *obs_source_async_tick_last_frame_ts_ptr(obs_source_t *source);
uint64_t *obs_source_async_tick_last_frame_ts_ptr(obs_source_t *source)
{
	return &source->last_frame_ts;
}

bool obs_source_async_tick_unbuffered(const obs_source_t *source);
bool obs_source_async_tick_unbuffered(const obs_source_t *source)
{
	return source->async_unbuffered;
}

struct obs_source_frame *obs_source_async_tick_filter(obs_source_t *source, struct obs_source_frame *frame);
struct obs_source_frame *obs_source_async_tick_filter(obs_source_t *source, struct obs_source_frame *frame)
{
	return filter_async_video(source, frame);
}

struct obs_source_async_upload_format obs_source_async_tick_texture_format(const obs_source_t *source);
struct obs_source_async_upload_format obs_source_async_tick_texture_format(const obs_source_t *source)
{
	return (struct obs_source_async_upload_format){
		.width = source->async_width,
		.height = source->async_height,
		.format = (int)source->async_format,
		.full_range = source->async_full_range,
		.trc = source->async_trc,
	};
}

void obs_source_async_tick_enter_context(void);
void obs_source_async_tick_enter_context(void)
{
	gs_enter_context(obs->video.graphics);
}

void obs_source_async_tick_leave_context(void);
void obs_source_async_tick_leave_context(void)
{
	gs_leave_context();
}

bool obs_source_async_tick_set_texture_size(obs_source_t *source, struct obs_source_async_upload_format shape);
bool obs_source_async_tick_set_texture_size(obs_source_t *source, struct obs_source_async_upload_format shape)
{
	const struct obs_source_frame frame = {
		.width = shape.width,
		.height = shape.height,
		.format = (enum video_format)shape.format,
		.full_range = shape.full_range,
		.trc = shape.trc,
	};
	return set_async_texture_size(source, &frame);
}

void obs_source_async_tick_set_update_texture(obs_source_t *source, bool update);
void obs_source_async_tick_set_update_texture(obs_source_t *source, bool update)
{
	source->async_update_texture = update;
}

/* The frame queue counters (#5992): the source profiler reads them, the
 * Rust ports of async_tick(), the deinterlace walk and cache_video() count
 * through these. */
void obs_source_profiler_async_counters(const obs_source_t *source, struct obs_source_async_counters *out)
{
	out->queued = (uint32_t)os_atomic_load_long(&source->async_queue_seen);
	out->received = (uint32_t)os_atomic_load_long(&source->async_frames_received);
	out->dropped = (uint32_t)os_atomic_load_long(&source->async_frames_dropped);
	out->refused = (uint32_t)os_atomic_load_long(&source->async_frames_refused);
}

void obs_source_async_tick_count_queue(obs_source_t *source, size_t queued, size_t dropped);
void obs_source_async_tick_count_queue(obs_source_t *source, size_t queued, size_t dropped)
{
	obs_source_async_count_queue(source, queued, dropped);
}

void obs_source_async_tick_count_received(obs_source_t *source, bool refused);
void obs_source_async_tick_count_received(obs_source_t *source, bool refused)
{
	obs_source_async_count_received(source, refused);
}
