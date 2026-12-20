#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust async_tick() (declared in obs-source.c.h, no
 * EXPORT; obs-source::ffi::source_async_tick, #5929), each one access of
 * obs-source-async-tick.c.h: the canvas frame time, async_mutex, the
 * deinterlace mode, the two frame slots, the queue and its timestamps,
 * last_sys_timestamp, last_frame_ts, async_unbuffered, a frame's refs,
 * async_update_texture, and the calls of remove_async_frame(),
 * deinterlace_process_last_frame(), filter_async_video() and
 * set_async_texture_size(). The callers pass a live source, a frame the
 * source holds and an index below the count read before. */

uint64_t obs_source_async_tick_frame_time(void);
uint64_t obs_source_async_tick_frame_time(void)
{
	return obs_video_stats_frame_time(&obs->video.stats);
}

void obs_source_async_tick_lock(obs_source_t *source);
void obs_source_async_tick_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->async_mutex);
}

void obs_source_async_tick_unlock(obs_source_t *source);
void obs_source_async_tick_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->async_mutex);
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

/* slot 0 cur_async_frame, 1 prev_async_frame */
struct obs_source_frame *obs_source_async_tick_frame(const obs_source_t *source, int slot);
struct obs_source_frame *obs_source_async_tick_frame(const obs_source_t *source, int slot)
{
	return slot ? source->prev_async_frame : source->cur_async_frame;
}

void obs_source_async_tick_set_frame(obs_source_t *source, int slot, struct obs_source_frame *frame);
void obs_source_async_tick_set_frame(obs_source_t *source, int slot, struct obs_source_frame *frame)
{
	if (slot)
		source->prev_async_frame = frame;
	else
		source->cur_async_frame = frame;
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

size_t obs_source_async_tick_queued(const obs_source_t *source);
size_t obs_source_async_tick_queued(const obs_source_t *source)
{
	return source->async_frames.num;
}

struct obs_source_frame *obs_source_async_tick_queued_frame(const obs_source_t *source, size_t index);
struct obs_source_frame *obs_source_async_tick_queued_frame(const obs_source_t *source, size_t index)
{
	return source->async_frames.array[index];
}

void obs_source_async_tick_erase_front(obs_source_t *source);
void obs_source_async_tick_erase_front(obs_source_t *source)
{
	da_erase(source->async_frames, 0);
}

uint64_t obs_source_async_tick_timestamp(const struct obs_source_frame *frame);
uint64_t obs_source_async_tick_timestamp(const struct obs_source_frame *frame)
{
	return frame->timestamp;
}

void obs_source_async_tick_add_ref(struct obs_source_frame *frame);
void obs_source_async_tick_add_ref(struct obs_source_frame *frame)
{
	os_atomic_inc_long(&frame->refs);
}

void obs_source_async_tick_drop_ref(struct obs_source_frame *frame);
void obs_source_async_tick_drop_ref(struct obs_source_frame *frame)
{
	os_atomic_dec_long(&frame->refs);
}

struct obs_source_frame *obs_source_async_tick_filter(obs_source_t *source, struct obs_source_frame *frame);
struct obs_source_frame *obs_source_async_tick_filter(obs_source_t *source, struct obs_source_frame *frame)
{
	return filter_async_video(source, frame);
}

bool obs_source_async_tick_set_texture_size(obs_source_t *source, const struct obs_source_frame *frame);
bool obs_source_async_tick_set_texture_size(obs_source_t *source, const struct obs_source_frame *frame)
{
	return set_async_texture_size(source, frame);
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
