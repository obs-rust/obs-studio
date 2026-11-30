#include "libobs/build/libobs.pch.h"

/* The async frame cache: cache_video(), which obs_source_output_video_internal()
 * runs for every frame an async source outputs, free_async_cache() (both
 * declared in obs-internal.h without EXPORT), clean_cache() and the two key
 * helpers, moved verbatim out of obs-source.c.h (#5934). The cache step and
 * the per-entry ageing (obs-source-frame-copy.c) decide; this keeps
 * async_mutex, the cache array, the frame queue and the frame refs.
 * get_convert_type() and obs_source_frame_decref() are file-local copies of
 * obs-source.c.h's, which comes later in the group. */

static inline enum obs_source_convert_type async_cache_get_convert_type(enum video_format format, bool full_range,
									uint8_t trc)
{
	struct obs_source_conversion_plan plan;
	obs_source_conversion_plan_fill((int)format, full_range, trc, 0, 0, &plan);
	return (enum obs_source_convert_type)plan.convert_type;
}

static inline void async_cache_frame_decref(struct obs_source_frame *frame)
{
	if (os_atomic_dec_long(&frame->refs) == 0)
		obs_source_frame_destroy(frame);
}
#define get_convert_type async_cache_get_convert_type
#define obs_source_frame_decref async_cache_frame_decref

/* What async_texture_changed() compared: the cache's size and convert type,
 * and the frame's. */
static inline struct obs_source_frame_copy_key async_cache_key(const struct obs_source *source)
{
	const struct obs_source_frame_copy_key key = {
		.width = source->async_cache_width,
		.height = source->async_cache_height,
		.convert_type = (int)get_convert_type(source->async_cache_format, source->async_cache_full_range,
						      source->async_cache_trc),
	};
	return key;
}

static inline struct obs_source_frame_copy_key async_frame_key(const struct obs_source_frame *frame)
{
	const struct obs_source_frame_copy_key key = {
		.width = frame->width,
		.height = frame->height,
		.convert_type = (int)get_convert_type(frame->format, frame->full_range, frame->trc),
	};
	return key;
}

void free_async_cache(struct obs_source *source)
{
	for (size_t i = 0; i < source->async_cache.num; i++)
		obs_source_frame_decref(source->async_cache.array[i].frame);

	da_resize(source->async_cache, 0);
	da_resize(source->async_frames, 0);
	source->cur_async_frame = NULL;
	source->prev_async_frame = NULL;
}

/* frees frame allocations if they haven't been used for a specific period
 * of time */
static void clean_cache(obs_source_t *source)
{
	for (size_t i = source->async_cache.num; i > 0; i--) {
		struct async_frame *af = &source->async_cache.array[i - 1];
		const struct obs_source_frame_cache_age age =
			obs_source_frame_copy_cache_clean(af->used, af->unused_count);
		if (age.counted) {
			af->unused_count = age.unused_count;
			if (age.drop) {
				obs_source_frame_destroy(af->frame);
				da_erase(source->async_cache, i - 1);
			}
		}
	}
}

//if return value is not null then do (os_atomic_dec_long(&output->refs) == 0) && obs_source_frame_destroy(output)
struct obs_source_frame *cache_video(struct obs_source *source, const struct obs_source_frame *frame)
{
	struct obs_source_frame *new_frame = NULL;

	pthread_mutex_lock(&source->async_mutex);

	const enum obs_source_frame_cache_step step = obs_source_frame_copy_cache_step(
		source->async_frames.num, async_cache_key(source), async_frame_key(frame));
	/* The source profiler's queue counters (#5992) */
	obs_source_async_count_received(source, step == OBS_SOURCE_FRAME_CACHE_OVERFLOW);

	if (step == OBS_SOURCE_FRAME_CACHE_OVERFLOW) {
		free_async_cache(source);
		/* Overflow drops queued pictures, not source time. Keep the
		 * running clock so the next tick catches up after a graphics
		 * stall instead of anchoring audio to the leftover backlog. */
		pthread_mutex_unlock(&source->async_mutex);
		return NULL;
	}

	if (step == OBS_SOURCE_FRAME_CACHE_RESET) {
		free_async_cache(source);
		source->async_cache_width = frame->width;
		source->async_cache_height = frame->height;
	}

	const enum video_format format = frame->format;
	source->async_cache_format = format;
	source->async_cache_full_range = frame->full_range;
	source->async_cache_trc = frame->trc;

	for (size_t i = 0; i < source->async_cache.num; i++) {
		struct async_frame *af = &source->async_cache.array[i];
		if (!af->used) {
			new_frame = af->frame;
			new_frame->format = format;
			/* A frame from the cache starts unpaired, whatever its
			 * last use left on it (#2009). */
			new_frame->prev_frame = false;
			af->used = true;
			af->unused_count = 0;
			break;
		}
	}

	clean_cache(source);

	if (!new_frame) {
		struct async_frame new_af;

		new_frame = obs_source_frame_create(format, frame->width, frame->height);
		new_af.frame = new_frame;
		new_af.used = true;
		new_af.unused_count = 0;
		new_frame->refs = 1;

		da_push_back(source->async_cache, &new_af);
	}

	os_atomic_inc_long(&new_frame->refs);

	pthread_mutex_unlock(&source->async_mutex);

	obs_source_frame_copy(new_frame, frame);

	return new_frame;
}

#undef obs_source_frame_decref
#undef get_convert_type
