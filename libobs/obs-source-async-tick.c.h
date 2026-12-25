#include "libobs/build/libobs.pch.h"

/* async_tick() (no EXPORT; obs_source_video_tick() runs it once per tick for
 * a source with OBS_SOURCE_ASYNC) and its two steps, filter_frame() and
 * get_closest_frame(), moved verbatim out of obs-source.c.h (#5929). The
 * route (obs-source-video-tick.c), the pacing (obs-source-async-pacing.c)
 * and the filter walk (filter_async_video(), obs-source-async-filter.c.h)
 * decide; this keeps async_mutex, the frame queue and the frame refs.
 * deinterlacing_enabled() is a file-local copy of obs-source.c.h's, and
 * MAX_ASYNC_FRAMES is obs-source.c.h's 30 under the frame copy's name. */

static inline bool async_tick_deinterlacing_enabled(const struct obs_source *source)
{
	return os_atomic_load_long(&source->deinterlace_mode) != OBS_DEINTERLACE_MODE_DISABLE;
}
#define deinterlacing_enabled async_tick_deinterlacing_enabled
#define MAX_ASYNC_FRAMES OBS_SOURCE_FRAME_COPY_MAX_ASYNC_FRAMES

/* async_mutex is held (async_tick()). obs-source-async-pacing.c decides from
 * the queue's timestamps; this applies the result in the order
 * ready_async_frame() and get_closest_frame() did: the dropped frames off the
 * front, each erased and then released to the cache, the new last_frame_ts,
 * and the front frame taken. */
static inline struct obs_source_frame *get_closest_frame(obs_source_t *source, uint64_t sys_time)
{
	uint64_t stack_timestamps[MAX_ASYNC_FRAMES];
	uint64_t *timestamps = stack_timestamps;
	const size_t num = source->async_frames.num;
	struct obs_source_async_pacing_result pacing;
	struct obs_source_frame *frame = NULL;

	if (!num) {
		obs_source_async_count_queue(source, 0, 0);
		return NULL;
	}

	/* cache_video() stops at MAX_ASYNC_FRAMES, but it unlocks async_mutex
	 * before obs_source_output_video_internal() queues the frame, so
	 * sources that output from more than one thread can queue a few more. */
	if (num > MAX_ASYNC_FRAMES)
		timestamps = bmalloc(num * sizeof(*timestamps));
	for (size_t i = 0; i < num; i++)
		timestamps[i] = source->async_frames.array[i]->timestamp;

	pacing = obs_source_async_pacing(timestamps, num, sys_time, source->last_frame_ts, source->last_sys_timestamp,
					 source->async_unbuffered);

	if (timestamps != stack_timestamps)
		bfree(timestamps);

	for (size_t i = 0; i < pacing.drop_front; i++) {
		struct obs_source_frame *dropped = source->async_frames.array[0];
		da_erase(source->async_frames, 0);
		remove_async_frame(source, dropped);
	}
	/* The source profiler's queue counters (#5992) */
	obs_source_async_count_queue(source, num, pacing.drop_front);

	source->last_frame_ts = pacing.last_frame_ts;

	if (pacing.take_first) {
		frame = source->async_frames.array[0];
		da_erase(source->async_frames, 0);
	}

	return frame;
}

static void filter_frame(obs_source_t *source, struct obs_source_frame **ref_frame)
{
	struct obs_source_frame *frame = *ref_frame;
	if (frame) {
		os_atomic_inc_long(&frame->refs);
		frame = filter_async_video(source, frame);
		if (frame)
			os_atomic_dec_long(&frame->refs);
	}

	*ref_frame = frame;
}

/* Makes the textures async_tick() found too small, too large or of another
 * format for the current frame, whose shape it copied. Called with
 * async_mutex released: a thread that needs both locks enters graphics
 * first (#7690). A draw on another thread may have come first; it has then
 * taken the frame and fitted the textures itself, so they are left alone. */
static void refit_async_textures(obs_source_t *source, const struct obs_source_async_upload_format *shape)
{
	const struct obs_source_frame frame = {
		.width = shape->width,
		.height = shape->height,
		.format = (enum video_format)shape->format,
		.full_range = shape->full_range,
		.trc = shape->trc,
	};

	gs_enter_context(obs->video.graphics);

	pthread_mutex_lock(&source->async_mutex);
	const bool waiting = source->cur_async_frame != NULL;
	pthread_mutex_unlock(&source->async_mutex);

	if (waiting && !set_async_texture_size(source, &frame)) {
		pthread_mutex_lock(&source->async_mutex);
		source->async_update_texture = false;
		pthread_mutex_unlock(&source->async_mutex);
	}

	gs_leave_context();
}

void async_tick(obs_source_t *source);
void async_tick(obs_source_t *source)
{
	uint64_t sys_time = obs_video_stats_frame_time(&obs->video.stats);
	struct obs_source_async_upload_format shape = {0};
	bool refit = false;

	pthread_mutex_lock(&source->async_mutex);

	/* Read once: async_mutex does not guard the mode, and a switch on
	 * another thread during the tick must not give the two steps below
	 * different modes (obs-rust/obs-studio#7385). */
	const bool deinterlace = obs_source_video_tick_async_route(deinterlacing_enabled(source)) ==
				 OBS_SOURCE_VIDEO_TICK_ASYNC_DEINTERLACE;

	if (deinterlace) {
		deinterlace_process_last_frame(source, sys_time);
	} else {
		if (source->cur_async_frame) {
			remove_async_frame(source, source->cur_async_frame);
			source->cur_async_frame = NULL;
		}

		source->cur_async_frame = get_closest_frame(source, sys_time);
	}

	source->last_sys_timestamp = sys_time;

	if (deinterlace)
		filter_frame(source, &source->prev_async_frame);
	filter_frame(source, &source->cur_async_frame);

	const struct obs_source_frame *cur = source->cur_async_frame;
	if (cur) {
		const struct obs_source_async_upload_format textures = {
			.width = source->async_width,
			.height = source->async_height,
			.format = (int)source->async_format,
			.full_range = source->async_full_range,
			.trc = source->async_trc,
		};
		shape.width = cur->width;
		shape.height = cur->height;
		shape.format = (int)cur->format;
		shape.full_range = cur->full_range;
		shape.trc = cur->trc;
		refit = obs_source_async_upload_texture_changed(textures, shape);
		/* before the unlock: a draw on another thread can take the
		 * frame as soon as async_mutex is free, and must upload it */
		source->async_update_texture = true;
	}

	pthread_mutex_unlock(&source->async_mutex);

	if (refit)
		refit_async_textures(source, &shape);
}

#undef MAX_ASYNC_FRAMES
#undef deinterlacing_enabled
