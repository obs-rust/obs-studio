#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust cache_video() and free_async_cache()
 * (obs-internal.h, no EXPORT; obs-source::ffi::source_async_cache, #5934),
 * each one access of obs-source-async-cache.c.h: async_mutex, the queue's
 * count and resize, the cache's key fields, a frame's size, format, range,
 * trc, prev_frame and refs, the cache array's count, entries, erase, push
 * and resize, the two frame slots, and the calls of
 * obs_source_frame_create(), obs_source_frame_destroy() and
 * obs_source_frame_copy(). The callers pass a live source, a non-NULL frame
 * and an index below the count read before. */

void obs_source_async_cache_lock(obs_source_t *source);
void obs_source_async_cache_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->async_mutex);
}

void obs_source_async_cache_unlock(obs_source_t *source);
void obs_source_async_cache_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->async_mutex);
}

size_t obs_source_async_cache_queued(const obs_source_t *source);
size_t obs_source_async_cache_queued(const obs_source_t *source)
{
	return source->async_frames.num;
}

uint32_t obs_source_async_cache_width(const obs_source_t *source);
uint32_t obs_source_async_cache_width(const obs_source_t *source)
{
	return source->async_cache_width;
}

uint32_t obs_source_async_cache_height(const obs_source_t *source);
uint32_t obs_source_async_cache_height(const obs_source_t *source)
{
	return source->async_cache_height;
}

int obs_source_async_cache_format(const obs_source_t *source);
int obs_source_async_cache_format(const obs_source_t *source)
{
	return (int)source->async_cache_format;
}

bool obs_source_async_cache_full_range(const obs_source_t *source);
bool obs_source_async_cache_full_range(const obs_source_t *source)
{
	return source->async_cache_full_range;
}

uint8_t obs_source_async_cache_trc(const obs_source_t *source);
uint8_t obs_source_async_cache_trc(const obs_source_t *source)
{
	return source->async_cache_trc;
}

void obs_source_async_cache_set_width(obs_source_t *source, uint32_t width);
void obs_source_async_cache_set_width(obs_source_t *source, uint32_t width)
{
	source->async_cache_width = width;
}

void obs_source_async_cache_set_height(obs_source_t *source, uint32_t height);
void obs_source_async_cache_set_height(obs_source_t *source, uint32_t height)
{
	source->async_cache_height = height;
}

void obs_source_async_cache_set_format(obs_source_t *source, int format);
void obs_source_async_cache_set_format(obs_source_t *source, int format)
{
	source->async_cache_format = (enum video_format)format;
}

void obs_source_async_cache_set_full_range(obs_source_t *source, bool full_range);
void obs_source_async_cache_set_full_range(obs_source_t *source, bool full_range)
{
	source->async_cache_full_range = full_range;
}

void obs_source_async_cache_set_trc(obs_source_t *source, uint8_t trc);
void obs_source_async_cache_set_trc(obs_source_t *source, uint8_t trc)
{
	source->async_cache_trc = trc;
}

uint32_t obs_source_async_cache_frame_width(const struct obs_source_frame *frame);
uint32_t obs_source_async_cache_frame_width(const struct obs_source_frame *frame)
{
	return frame->width;
}

uint32_t obs_source_async_cache_frame_height(const struct obs_source_frame *frame);
uint32_t obs_source_async_cache_frame_height(const struct obs_source_frame *frame)
{
	return frame->height;
}

int obs_source_async_cache_frame_format(const struct obs_source_frame *frame);
int obs_source_async_cache_frame_format(const struct obs_source_frame *frame)
{
	return (int)frame->format;
}

bool obs_source_async_cache_frame_full_range(const struct obs_source_frame *frame);
bool obs_source_async_cache_frame_full_range(const struct obs_source_frame *frame)
{
	return frame->full_range;
}

uint8_t obs_source_async_cache_frame_trc(const struct obs_source_frame *frame);
uint8_t obs_source_async_cache_frame_trc(const struct obs_source_frame *frame)
{
	return frame->trc;
}

void obs_source_async_cache_frame_set_format(struct obs_source_frame *frame, int format);
void obs_source_async_cache_frame_set_format(struct obs_source_frame *frame, int format)
{
	frame->format = (enum video_format)format;
}

void obs_source_async_cache_frame_clear_prev(struct obs_source_frame *frame);
void obs_source_async_cache_frame_clear_prev(struct obs_source_frame *frame)
{
	frame->prev_frame = false;
}

void obs_source_async_cache_frame_set_refs(struct obs_source_frame *frame, long refs);
void obs_source_async_cache_frame_set_refs(struct obs_source_frame *frame, long refs)
{
	frame->refs = refs;
}

void obs_source_async_cache_frame_add_ref(struct obs_source_frame *frame);
void obs_source_async_cache_frame_add_ref(struct obs_source_frame *frame)
{
	os_atomic_inc_long(&frame->refs);
}

long obs_source_async_cache_frame_drop_ref(struct obs_source_frame *frame);
long obs_source_async_cache_frame_drop_ref(struct obs_source_frame *frame)
{
	return os_atomic_dec_long(&frame->refs);
}

size_t obs_source_async_cache_len(const obs_source_t *source);
size_t obs_source_async_cache_len(const obs_source_t *source)
{
	return source->async_cache.num;
}

struct obs_source_frame *obs_source_async_cache_entry_frame(const obs_source_t *source, size_t index);
struct obs_source_frame *obs_source_async_cache_entry_frame(const obs_source_t *source, size_t index)
{
	return source->async_cache.array[index].frame;
}

bool obs_source_async_cache_entry_used(const obs_source_t *source, size_t index);
bool obs_source_async_cache_entry_used(const obs_source_t *source, size_t index)
{
	return source->async_cache.array[index].used;
}

void obs_source_async_cache_entry_set_used(obs_source_t *source, size_t index, bool used);
void obs_source_async_cache_entry_set_used(obs_source_t *source, size_t index, bool used)
{
	source->async_cache.array[index].used = used;
}

long obs_source_async_cache_entry_unused_count(const obs_source_t *source, size_t index);
long obs_source_async_cache_entry_unused_count(const obs_source_t *source, size_t index)
{
	return source->async_cache.array[index].unused_count;
}

void obs_source_async_cache_entry_set_unused_count(obs_source_t *source, size_t index, long count);
void obs_source_async_cache_entry_set_unused_count(obs_source_t *source, size_t index, long count)
{
	source->async_cache.array[index].unused_count = count;
}

void obs_source_async_cache_erase(obs_source_t *source, size_t index);
void obs_source_async_cache_erase(obs_source_t *source, size_t index)
{
	da_erase(source->async_cache, index);
}

/* cache_video()'s new entry: the frame, used, count 0. */
void obs_source_async_cache_push(obs_source_t *source, struct obs_source_frame *frame);
void obs_source_async_cache_push(obs_source_t *source, struct obs_source_frame *frame)
{
	struct async_frame new_af;

	new_af.frame = frame;
	new_af.used = true;
	new_af.unused_count = 0;

	da_push_back(source->async_cache, &new_af);
}

void obs_source_async_cache_clear(obs_source_t *source);
void obs_source_async_cache_clear(obs_source_t *source)
{
	da_resize(source->async_cache, 0);
}

void obs_source_async_cache_clear_queue(obs_source_t *source);
void obs_source_async_cache_clear_queue(obs_source_t *source)
{
	da_resize(source->async_frames, 0);
}

void obs_source_async_cache_clear_cur(obs_source_t *source);
void obs_source_async_cache_clear_cur(obs_source_t *source)
{
	source->cur_async_frame = NULL;
}

void obs_source_async_cache_clear_prev(obs_source_t *source);
void obs_source_async_cache_clear_prev(obs_source_t *source)
{
	source->prev_async_frame = NULL;
}

struct obs_source_frame *obs_source_async_cache_create(int format, uint32_t width, uint32_t height);
struct obs_source_frame *obs_source_async_cache_create(int format, uint32_t width, uint32_t height)
{
	return obs_source_frame_create((enum video_format)format, width, height);
}

void obs_source_async_cache_destroy(struct obs_source_frame *frame);
void obs_source_async_cache_destroy(struct obs_source_frame *frame)
{
	obs_source_frame_destroy(frame);
}

void obs_source_async_cache_copy(struct obs_source_frame *dst, const struct obs_source_frame *src);
void obs_source_async_cache_copy(struct obs_source_frame *dst, const struct obs_source_frame *src)
{
	obs_source_frame_copy(dst, src);
}
