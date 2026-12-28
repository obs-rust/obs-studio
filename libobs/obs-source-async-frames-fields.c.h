#include "libobs/build/libobs.pch.h"

/* What the Rust owner of a source's async frames (obs-source,
 * ffi/async_frames.rs, #7690) needs from C: the addresses of the fields it
 * owns, async_mutex, and the frame calls that are header inlines or another
 * unit's. The queue, the cache, the two slots and the cache's key stay in
 * struct obs_source, because the unchanged C tests read and write them
 * there; ci/test_async_frames_field_access.py lists who else may.
 *
 * The callers pass a live source and frames it holds. */

void obs_source_async_frames_fields(obs_source_t *source, struct obs_source_async_frames_fields *out)
{
	out->frames = &source->async_frames.da;
	out->cache = &source->async_cache.da;
	out->cur = &source->cur_async_frame;
	out->prev = &source->prev_async_frame;
	out->cache_format = &source->async_cache_format;
	out->cache_full_range = &source->async_cache_full_range;
	out->cache_trc = &source->async_cache_trc;
	out->cache_width = &source->async_cache_width;
	out->cache_height = &source->async_cache_height;
}

/* Takes async_mutex, then fills *out: one call for each critical section. */
void obs_source_async_frames_lock(obs_source_t *source, struct obs_source_async_frames_fields *out)
{
	pthread_mutex_lock(&source->async_mutex);
	obs_source_async_frames_fields(source, out);
}

void obs_source_async_frames_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->async_mutex);
}

struct obs_source_frame *obs_source_async_frames_create(int format, uint32_t width, uint32_t height)
{
	return obs_source_frame_create((enum video_format)format, width, height);
}

void obs_source_async_frames_destroy(struct obs_source_frame *frame)
{
	obs_source_frame_destroy(frame);
}

/* da_free() of the queue or the cache, in the source's destroy. */
void obs_source_async_frames_free_array(struct darray *array)
{
	darray_free(array);
}

void obs_source_async_frames_copy(struct obs_source_frame *dst, const struct obs_source_frame *src)
{
	obs_source_frame_copy(dst, src);
}
