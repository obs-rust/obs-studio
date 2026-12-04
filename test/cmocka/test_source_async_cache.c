/* Characterize the async frame cache (#5934): cache_video(), clean_cache()
 * and free_async_cache(), which every frame an async source outputs goes
 * through (obs_source_output_video() ends in obs_source_output_video_internal(),
 * which calls cache_video(), and free_async_cache() for a NULL frame). They
 * run on a private async source under a started core without video, so
 * nothing ticks and what the cache holds stays there to be seen:
 * - The first frame makes an entry: used, unused count 0, a frame of the
 *   frame's format and size holding the cache's reference only (the worker
 *   drops the one cache_video() adds), and the cache's key is the frame's
 *   (size, format, full range, transfer).
 * - A frame takes the first unused entry: the entry's frame gets the new
 *   format and loses prev_frame, the entry is used with count 0. Each
 *   unused entry left counts one more call; at 5 its frame is destroyed and
 *   the entry erased; a used entry is not counted. With no unused entry a
 *   new one is pushed after the ageing.
 * - A frame of another size or convert type resets the cache: every entry's
 *   frame loses a reference (a frame someone still holds lives on), the
 *   cache and the queue are emptied, cur_async_frame and prev_async_frame
 *   are NULL, and the cache takes the new size. A frame of the same convert
 *   type in another format keeps the cache.
 * - With 30 frames queued (MAX_ASYNC_FRAMES), the next frame frees the cache
 *   the same way and is refused; the cache's key stays as it was.
 * - A NULL frame frees the cache the same way.
 * - async_mutex is free afterwards. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/platform.h"
#include "util/threading.h"

#define SOURCE_ID "test_source_async_cache"

static const char *source_name(void *unused)
{
	(void)unused;
	return SOURCE_ID;
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void source_destroy(void *data)
{
	(void)data;
}

static int setup(void **state)
{
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	struct obs_source_info info = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&info);
	obs_source_t *source = obs_source_create_private(SOURCE_ID, "async cache", NULL);
	if (!source)
		return -1;
	*state = source;
	return 0;
}

static int teardown(void **state)
{
	/* The source's destroy frees the cache and the queue. */
	obs_source_release(*state);
	obs_wait_for_destroy_queue();
	obs_shutdown();
	return 0;
}

/* Plane bytes: BGRA and BGRX 2x2 use plane 0 (8 a row), 4x2 (16 a row) and
 * 2x1; I420 2x2 planes 0 (2 a row, 2 rows), 1 and 2 (1 a row, 1 row). */
static uint8_t plane0[32] = {1,  2,  3,  4,  5,  6,  7,  8,  9,  10, 11, 12, 13, 14, 15, 16,
			     17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32};
static uint8_t plane1[4] = {41, 42, 43, 44};
static uint8_t plane2[4] = {51, 52, 53, 54};

static struct obs_source_frame frame_of(enum video_format format, uint32_t width, uint32_t height, uint64_t timestamp)
{
	struct obs_source_frame frame = {
		.width = width,
		.height = height,
		.timestamp = timestamp,
		.format = format,
		.full_range = true,
		.trc = VIDEO_TRC_SRGB,
		.refs = 77,
		.prev_frame = true,
	};
	frame.data[0] = plane0;
	if (format == VIDEO_FORMAT_I420) {
		frame.data[1] = plane1;
		frame.data[2] = plane2;
		frame.linesize[0] = width;
		frame.linesize[1] = width / 2;
		frame.linesize[2] = width / 2;
	} else {
		frame.linesize[0] = width * 4;
	}
	return frame;
}

/* The mutex is recursive, so probe it from another thread. */
struct probe {
	pthread_mutex_t *mutex;
	int result;
};

static void *trylock(void *data)
{
	struct probe *p = data;
	p->result = pthread_mutex_trylock(p->mutex);
	if (p->result == 0)
		pthread_mutex_unlock(p->mutex);
	return NULL;
}

static void expect_unlocked(obs_source_t *source)
{
	struct probe p = {&source->async_mutex, -1};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, trylock, &p), 0);
	pthread_join(thread, NULL);
	assert_int_equal(p.result, 0);
}

/* What remove_async_frame() does once the render is done with a queued
 * frame, after the tick took it off the queue: the entry is unused. */
static void give_back(obs_source_t *source, struct obs_source_frame *frame)
{
	pthread_mutex_lock(&source->async_mutex);
	for (size_t i = 0; i < source->async_frames.num; i++) {
		if (source->async_frames.array[i] == frame) {
			da_erase(source->async_frames, i);
			break;
		}
	}
	frame->prev_frame = false;
	for (size_t i = 0; i < source->async_cache.num; i++) {
		if (source->async_cache.array[i].frame == frame)
			source->async_cache.array[i].used = false;
	}
	pthread_mutex_unlock(&source->async_mutex);
}

static void expect_entry(obs_source_t *source, size_t index, struct obs_source_frame *frame, bool used,
			 long unused_count)
{
	assert_true(index < source->async_cache.num);
	const struct async_frame *af = &source->async_cache.array[index];
	if (frame)
		assert_ptr_equal(af->frame, frame);
	assert_int_equal(af->used, used);
	assert_int_equal(af->unused_count, unused_count);
}

static void expect_key(obs_source_t *source, uint32_t width, uint32_t height, enum video_format format, bool full_range,
		       uint8_t trc)
{
	assert_int_equal(source->async_cache_width, width);
	assert_int_equal(source->async_cache_height, height);
	assert_int_equal(source->async_cache_format, format);
	assert_int_equal(source->async_cache_full_range, full_range);
	assert_int_equal(source->async_cache_trc, trc);
}

static void first_frame_makes_an_entry(void **state)
{
	obs_source_t *source = *state;
	struct obs_source_frame bgra = frame_of(VIDEO_FORMAT_BGRA, 2, 2, 100);
	bgra.trc = VIDEO_TRC_PQ;

	obs_source_output_video(source, &bgra);

	assert_int_equal(source->async_cache.num, 1);
	assert_int_equal(source->async_frames.num, 1);
	struct obs_source_frame *made = source->async_cache.array[0].frame;
	expect_entry(source, 0, made, true, 0);
	assert_ptr_equal(source->async_frames.array[0], made);
	assert_int_equal(made->refs, 1);
	assert_int_equal(made->format, VIDEO_FORMAT_BGRA);
	assert_int_equal(made->width, 2);
	assert_int_equal(made->height, 2);
	assert_int_equal(made->timestamp, 100);
	assert_false(made->prev_frame);
	assert_ptr_not_equal(made->data[0], plane0);
	for (uint32_t y = 0; y < 2; y++)
		assert_memory_equal(made->data[0] + y * made->linesize[0], plane0 + y * 8, 8);
	expect_key(source, 2, 2, VIDEO_FORMAT_BGRA, true, VIDEO_TRC_PQ);
	expect_unlocked(source);
}

static void first_unused_entry_is_taken(void **state)
{
	obs_source_t *source = *state;
	struct obs_source_frame bgra = frame_of(VIDEO_FORMAT_BGRA, 2, 2, 100);
	for (int i = 0; i < 3; i++)
		obs_source_output_video(source, &bgra);
	struct obs_source_frame *a = source->async_cache.array[0].frame;
	struct obs_source_frame *b = source->async_cache.array[1].frame;
	struct obs_source_frame *c = source->async_cache.array[2].frame;
	give_back(source, b);
	give_back(source, c);
	b->prev_frame = true;
	c->prev_frame = true;

	/* BGRX is BGRA's convert type: the cache is kept. */
	struct obs_source_frame bgrx = frame_of(VIDEO_FORMAT_BGRX, 2, 2, 200);
	obs_source_output_video(source, &bgrx);

	assert_int_equal(source->async_cache.num, 3);
	expect_entry(source, 0, a, true, 0);
	expect_entry(source, 1, b, true, 0);
	/* the entry left counts the call */
	expect_entry(source, 2, c, false, 1);
	assert_true(c->prev_frame);
	assert_int_equal(c->format, VIDEO_FORMAT_BGRA);
	/* the entry taken: the new format, unpaired, the cache's reference */
	assert_int_equal(b->format, VIDEO_FORMAT_BGRX);
	assert_false(b->prev_frame);
	assert_int_equal(b->refs, 1);
	assert_int_equal(b->timestamp, 200);
	assert_int_equal(source->async_frames.num, 2);
	assert_ptr_equal(source->async_frames.array[0], a);
	assert_ptr_equal(source->async_frames.array[1], b);
	expect_key(source, 2, 2, VIDEO_FORMAT_BGRX, true, VIDEO_TRC_SRGB);
	expect_unlocked(source);
}

static void unused_entries_age_out(void **state)
{
	obs_source_t *source = *state;
	struct obs_source_frame bgra = frame_of(VIDEO_FORMAT_BGRA, 2, 2, 100);
	for (int i = 0; i < 4; i++)
		obs_source_output_video(source, &bgra);
	struct obs_source_frame *a = source->async_cache.array[0].frame;
	struct obs_source_frame *b = source->async_cache.array[1].frame;
	struct obs_source_frame *c = source->async_cache.array[2].frame;
	struct obs_source_frame *d = source->async_cache.array[3].frame;
	give_back(source, b);
	give_back(source, c);
	give_back(source, d);
	source->async_cache.array[2].unused_count = 4;
	source->async_cache.array[3].unused_count = 2;

	/* b is taken; c reaches 5 and goes, d counts on. */
	obs_source_output_video(source, &bgra);

	assert_int_equal(source->async_cache.num, 3);
	expect_entry(source, 0, a, true, 0);
	expect_entry(source, 1, b, true, 0);
	expect_entry(source, 2, d, false, 3);
	assert_int_equal(source->async_frames.num, 2);

	/* The next frame takes d; the one after finds no unused entry and
	 * pushes a new one after the ageing. */
	obs_source_output_video(source, &bgra);
	assert_int_equal(source->async_cache.num, 3);
	expect_entry(source, 2, d, true, 0);
	obs_source_output_video(source, &bgra);
	assert_int_equal(source->async_cache.num, 4);
	expect_entry(source, 3, NULL, true, 0);
	assert_int_equal(source->async_cache.array[3].frame->refs, 1);
	assert_int_equal(source->async_frames.num, 4);
	expect_unlocked(source);
}

static void used_entries_are_not_counted(void **state)
{
	obs_source_t *source = *state;
	struct obs_source_frame bgra = frame_of(VIDEO_FORMAT_BGRA, 2, 2, 100);
	obs_source_output_video(source, &bgra);
	obs_source_output_video(source, &bgra);
	struct obs_source_frame *b = source->async_cache.array[1].frame;
	give_back(source, b);
	source->async_cache.array[1].unused_count = 4;
	/* Used again with a count left over: the next frame finds no unused
	 * entry, and the ageing passes a used one by. */
	source->async_cache.array[1].used = true;
	obs_source_output_video(source, &bgra);
	assert_int_equal(source->async_cache.num, 3);
	/* a used entry is not counted, nor reset */
	expect_entry(source, 1, b, true, 4);
	expect_entry(source, 2, NULL, true, 0);
	expect_unlocked(source);
}

/* An entry's frame someone else holds (cur_async_frame, with a reference
 * of its own) loses the cache's reference and lives on. */
static struct obs_source_frame *hold(obs_source_t *source, size_t index)
{
	struct obs_source_frame *frame = source->async_cache.array[index].frame;
	os_atomic_inc_long(&frame->refs);
	return frame;
}

static void release(struct obs_source_frame *frame)
{
	if (os_atomic_dec_long(&frame->refs) == 0)
		obs_source_frame_destroy(frame);
}

static void expect_freed(obs_source_t *source)
{
	assert_int_equal(source->async_cache.num, 0);
	assert_int_equal(source->async_frames.num, 0);
	assert_null(source->cur_async_frame);
	assert_null(source->prev_async_frame);
}

static void changed_size_resets_the_cache(void **state)
{
	obs_source_t *source = *state;
	struct obs_source_frame bgra = frame_of(VIDEO_FORMAT_BGRA, 2, 2, 100);
	obs_source_output_video(source, &bgra);
	obs_source_output_video(source, &bgra);
	struct obs_source_frame *held = hold(source, 0);
	source->cur_async_frame = held;
	source->prev_async_frame = source->async_cache.array[1].frame;

	struct obs_source_frame wide = frame_of(VIDEO_FORMAT_BGRA, 4, 2, 200);
	obs_source_output_video(source, &wide);

	assert_int_equal(held->refs, 1);
	assert_null(source->cur_async_frame);
	assert_null(source->prev_async_frame);
	assert_int_equal(source->async_cache.num, 1);
	assert_int_equal(source->async_frames.num, 1);
	struct obs_source_frame *made = source->async_cache.array[0].frame;
	expect_entry(source, 0, made, true, 0);
	assert_int_equal(made->width, 4);
	assert_int_equal(made->refs, 1);
	expect_key(source, 4, 2, VIDEO_FORMAT_BGRA, true, VIDEO_TRC_SRGB);

	/* Another height. */
	struct obs_source_frame tall = frame_of(VIDEO_FORMAT_BGRA, 2, 1, 300);
	obs_source_output_video(source, &tall);
	assert_int_equal(source->async_cache.num, 1);
	assert_int_equal(source->async_frames.num, 1);
	expect_key(source, 2, 1, VIDEO_FORMAT_BGRA, true, VIDEO_TRC_SRGB);
	expect_unlocked(source);
	release(held);
}

static void changed_convert_type_resets_the_cache(void **state)
{
	obs_source_t *source = *state;
	struct obs_source_frame i420 = frame_of(VIDEO_FORMAT_I420, 2, 2, 100);
	obs_source_output_video(source, &i420);
	obs_source_output_video(source, &i420);
	assert_int_equal(source->async_cache.num, 2);

	/* A YUV frame's range is not its convert type: the cache is kept. */
	struct obs_source_frame limited = i420;
	limited.full_range = false;
	obs_source_output_video(source, &limited);
	assert_int_equal(source->async_cache.num, 3);
	expect_key(source, 2, 2, VIDEO_FORMAT_I420, false, VIDEO_TRC_SRGB);

	/* PQ I420 is another convert type. */
	struct obs_source_frame pq = i420;
	pq.trc = VIDEO_TRC_PQ;
	obs_source_output_video(source, &pq);
	assert_int_equal(source->async_cache.num, 1);
	assert_int_equal(source->async_frames.num, 1);
	expect_key(source, 2, 2, VIDEO_FORMAT_I420, true, VIDEO_TRC_PQ);

	/* So is BGRA. */
	struct obs_source_frame bgra = frame_of(VIDEO_FORMAT_BGRA, 2, 2, 200);
	obs_source_output_video(source, &bgra);
	assert_int_equal(source->async_cache.num, 1);
	assert_int_equal(source->async_frames.num, 1);
	assert_int_equal(source->async_cache.array[0].frame->format, VIDEO_FORMAT_BGRA);
	expect_key(source, 2, 2, VIDEO_FORMAT_BGRA, true, VIDEO_TRC_SRGB);
	expect_unlocked(source);
}

static void overflow_frees_the_cache(void **state)
{
	obs_source_t *source = *state;
	struct obs_source_frame bgra = frame_of(VIDEO_FORMAT_BGRA, 2, 2, 0);
	for (uint64_t i = 1; i <= 30; i++) {
		bgra.timestamp = i * 10;
		obs_source_output_video(source, &bgra);
	}
	assert_int_equal(source->async_cache.num, 30);
	struct obs_source_frame *held = hold(source, 4);
	source->cur_async_frame = held;
	source->prev_async_frame = source->async_cache.array[5].frame;

	/* Another shape: refused before the key is looked at. */
	struct obs_source_frame wide = frame_of(VIDEO_FORMAT_I420, 4, 2, 310);
	wide.trc = VIDEO_TRC_PQ;
	obs_source_output_video(source, &wide);

	expect_freed(source);
	assert_int_equal(held->refs, 1);
	expect_key(source, 2, 2, VIDEO_FORMAT_BGRA, true, VIDEO_TRC_SRGB);
	expect_unlocked(source);

	/* The next frame resets the empty cache and is queued. */
	obs_source_output_video(source, &wide);
	assert_int_equal(source->async_cache.num, 1);
	assert_int_equal(source->async_frames.num, 1);
	expect_key(source, 4, 2, VIDEO_FORMAT_I420, true, VIDEO_TRC_PQ);
	release(held);
}

static void null_frame_frees_the_cache(void **state)
{
	obs_source_t *source = *state;
	struct obs_source_frame bgra = frame_of(VIDEO_FORMAT_BGRA, 2, 2, 100);
	obs_source_output_video(source, &bgra);
	obs_source_output_video(source, &bgra);
	obs_source_output_video(source, &bgra);
	give_back(source, source->async_cache.array[2].frame);
	struct obs_source_frame *held = hold(source, 1);
	source->cur_async_frame = source->async_cache.array[0].frame;
	source->prev_async_frame = held;

	obs_source_output_video(source, NULL);

	expect_freed(source);
	assert_int_equal(held->refs, 1);
	/* the key stays */
	expect_key(source, 2, 2, VIDEO_FORMAT_BGRA, true, VIDEO_TRC_SRGB);
	expect_unlocked(source);

	/* A frame of the same shape after that keeps the (empty) cache. */
	obs_source_output_video(source, &bgra);
	assert_int_equal(source->async_cache.num, 1);
	assert_int_equal(source->async_frames.num, 1);
	release(held);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(first_frame_makes_an_entry, setup, teardown),
		cmocka_unit_test_setup_teardown(first_unused_entry_is_taken, setup, teardown),
		cmocka_unit_test_setup_teardown(unused_entries_age_out, setup, teardown),
		cmocka_unit_test_setup_teardown(used_entries_are_not_counted, setup, teardown),
		cmocka_unit_test_setup_teardown(changed_size_resets_the_cache, setup, teardown),
		cmocka_unit_test_setup_teardown(changed_convert_type_resets_the_cache, setup, teardown),
		cmocka_unit_test_setup_teardown(overflow_frees_the_cache, setup, teardown),
		cmocka_unit_test_setup_teardown(null_frame_frees_the_cache, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
