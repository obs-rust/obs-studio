/* The production adapters of the Rust owner of a source's async frames
 * (libobs/obs-source-async-frames-fields.c.h, #7690), compiled here once for
 * every test binary, and the original C they are compared with over whole
 * sequences of calls.
 *
 * Several oracles watch the owner's lock and frame calls, each with its own
 * recorder. They install it here for the calling thread; a thread with none
 * gets the real calls. */
#define _NO_CRT_STDIO_INLINE
#include <string.h>
#include "source_async_frames.h"

static THREAD_LOCAL const struct oracle_async_frames_hooks *af_hooks;

void oracle_async_frames_set_hooks(const struct oracle_async_frames_hooks *hooks)
{
	af_hooks = hooks;
}

static int af_lock(pthread_mutex_t *mutex)
{
	return af_hooks && af_hooks->lock ? af_hooks->lock(mutex) : pthread_mutex_lock(mutex);
}

static int af_unlock(pthread_mutex_t *mutex)
{
	return af_hooks && af_hooks->unlock ? af_hooks->unlock(mutex) : pthread_mutex_unlock(mutex);
}

static struct obs_source_frame *af_create(enum video_format format, uint32_t width, uint32_t height)
{
	return af_hooks && af_hooks->create ? af_hooks->create(format, width, height)
					    : obs_source_frame_create(format, width, height);
}

static THREAD_LOCAL size_t af_destroyed;

static void af_destroy(struct obs_source_frame *frame)
{
	af_destroyed++;
	if (af_hooks && af_hooks->destroy)
		af_hooks->destroy(frame);
	else
		obs_source_frame_destroy(frame);
}

static void af_copy(struct obs_source_frame *dst, const struct obs_source_frame *src)
{
	if (af_hooks && af_hooks->copy)
		af_hooks->copy(dst, src);
	else
		obs_source_frame_copy(dst, src);
}

static void af_free_array(struct darray *array)
{
	if (af_hooks && af_hooks->free_array)
		af_hooks->free_array(array);
	else
		darray_free(array);
}

/* The original C on the real calls, for the sequence test. */
#define remove_async_frame oracle_afr_remove_async_frame
#define obs_source_get_frame oracle_afr_get_frame
#define obs_source_release_frame oracle_afr_release_frame
#define cache_video oracle_afr_cache_video
#define free_async_cache oracle_afr_free_async_cache
#define obs_source_frame_copy_cache_step oracle_obs_source_frame_copy_cache_step
#define obs_source_frame_copy_cache_clean oracle_obs_source_frame_copy_cache_clean
#define obs_source_conversion_plan_fill oracle_obs_source_conversion_plan_fill

void oracle_afr_remove_async_frame(obs_source_t *source, struct obs_source_frame *frame);
struct obs_source_frame *oracle_afr_get_frame(obs_source_t *source);
void oracle_afr_release_frame(obs_source_t *source, struct obs_source_frame *frame);
struct obs_source_frame *oracle_afr_cache_video(struct obs_source *source, const struct obs_source_frame *frame);
void oracle_afr_free_async_cache(struct obs_source *source);
enum obs_source_frame_cache_step oracle_obs_source_frame_copy_cache_step(size_t queued,
									 struct obs_source_frame_copy_key cache,
									 struct obs_source_frame_copy_key frame);
struct obs_source_frame_cache_age oracle_obs_source_frame_copy_cache_clean(bool used, long unused_count);
void oracle_obs_source_conversion_plan_fill(int format, bool full_range, int trc, uint32_t width, uint32_t height,
					    struct obs_source_conversion_plan *plan);

#include "source-get-release-frame.inc"
#include "source-async-cache.inc"

#undef obs_source_conversion_plan_fill
#undef obs_source_frame_copy_cache_clean
#undef obs_source_frame_copy_cache_step
#undef free_async_cache
#undef cache_video
#undef obs_source_release_frame
#undef obs_source_get_frame
#undef remove_async_frame

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock af_lock
#define pthread_mutex_unlock af_unlock
#define obs_source_frame_create af_create
#define obs_source_frame_destroy af_destroy
#define obs_source_frame_copy af_copy
#define darray_free af_free_array

#include "source-async-frames-fields.inc"

#undef darray_free
#undef obs_source_frame_copy
#undef obs_source_frame_destroy
#undef obs_source_frame_create
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* ------------------------------------------------------------------------ */
/* the fixture of the owner's own tests */

/* A source with async_mutex as obs_source_init() leaves it, and nothing
 * queued or cached. */
struct obs_source *oracle_afr_source_new(void);
struct obs_source *oracle_afr_source_new(void)
{
	struct obs_source *source = bzalloc(sizeof(*source));
	if (pthread_mutex_init_recursive(&source->async_mutex) != 0) {
		bfree(source);
		return NULL;
	}
	return source;
}

/* The frames are given up first, by the side that owns them. */
void oracle_afr_source_free(struct obs_source *source);
void oracle_afr_source_free(struct obs_source *source)
{
	da_free(source->async_cache);
	da_free(source->async_frames);
	pthread_mutex_destroy(&source->async_mutex);
	bfree(source);
}

/* The frames the Rust owner destroyed on this thread since the last call. */
size_t oracle_afr_take_destroyed(void);
size_t oracle_afr_take_destroyed(void)
{
	const size_t count = af_destroyed;
	af_destroyed = 0;
	return count;
}

/* What obs_source_output_video_internal() does after cache_video(): `made`
 * goes to the queue, or away if the cache let go of it. */
void oracle_afr_queue(struct obs_source *source, struct obs_source_frame *made);
void oracle_afr_queue(struct obs_source *source, struct obs_source_frame *made)
{
	pthread_mutex_lock(&source->async_mutex);
	if (os_atomic_dec_long(&made->refs) == 0)
		obs_source_frame_destroy(made);
	else
		da_push_back(source->async_frames, &made);
	pthread_mutex_unlock(&source->async_mutex);
}

/* What async_tick() does with the slots: the current frame goes back to the
 * cache, and the oldest queued one takes its place. */
void oracle_afr_tick(struct obs_source *source);
void oracle_afr_tick(struct obs_source *source)
{
	pthread_mutex_lock(&source->async_mutex);
	if (source->cur_async_frame) {
		oracle_afr_remove_async_frame(source, source->cur_async_frame);
		source->cur_async_frame = NULL;
	}
	if (source->async_frames.num) {
		source->cur_async_frame = source->async_frames.array[0];
		da_erase(source->async_frames, 0);
	}
	pthread_mutex_unlock(&source->async_mutex);
}

/* sizeof and the offsets of struct async_frame, then of
 * struct obs_source_async_frames_fields. */
size_t oracle_afr_layout(size_t *out, size_t max);
size_t oracle_afr_layout(size_t *out, size_t max)
{
	const size_t layout[] = {
		sizeof(struct async_frame),
		_Alignof(struct async_frame),
		offsetof(struct async_frame, frame),
		offsetof(struct async_frame, unused_count),
		offsetof(struct async_frame, used),
		sizeof(struct obs_source_async_frames_fields),
		_Alignof(struct obs_source_async_frames_fields),
		offsetof(struct obs_source_async_frames_fields, frames),
		offsetof(struct obs_source_async_frames_fields, cache),
		offsetof(struct obs_source_async_frames_fields, cur),
		offsetof(struct obs_source_async_frames_fields, prev),
		offsetof(struct obs_source_async_frames_fields, cache_format),
		offsetof(struct obs_source_async_frames_fields, cache_full_range),
		offsetof(struct obs_source_async_frames_fields, cache_trc),
		offsetof(struct obs_source_async_frames_fields, cache_width),
		offsetof(struct obs_source_async_frames_fields, cache_height),
	};
	const size_t count = sizeof(layout) / sizeof(layout[0]);
	for (size_t i = 0; i < count && i < max; i++)
		out[i] = layout[i];
	return count;
}
