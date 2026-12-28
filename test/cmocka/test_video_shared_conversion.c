/* Inputs of one video output that ask for the same conversion, with the real
 * FFmpeg scaler (#6563). The Rust core converts each frame once for all of
 * them, and the C reference converts it for each. Every input must get the
 * bytes that a scaler of its own makes, also when an earlier callback writes
 * into its frame: the callback gets a mutable frame. */
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>

#include <obs.h>
#include <media-io/video-frame.h>
#include <media-io/video-io.h>
#include <media-io/video-scaler.h>
#include <util/threading.h>

#define IN_W 320
#define IN_H 180
#define OUT_W 160
#define OUT_H 90
#define FRAMES 6
#define EQUAL 3
/* The inputs with the same conversion, and one with another size. */
#define INPUTS (EQUAL + 1)

struct sink {
	const struct video_scale_info *conversion;
	struct video_frame *want; /* one per frame */
	int hits;
	int wrong;
	os_sem_t *done; /* posted by the last input */
};

static uint32_t plane_height(enum video_format format, uint32_t height, size_t plane)
{
	return format == VIDEO_FORMAT_NV12 && plane == 1 ? height / 2 : height;
}

static uint32_t plane_bytes(enum video_format format, uint32_t width)
{
	return format == VIDEO_FORMAT_NV12 ? width : width * 4;
}

static size_t planes(enum video_format format)
{
	return format == VIDEO_FORMAT_NV12 ? 2 : 1;
}

static void on_frame(void *param, struct video_data *frame)
{
	struct sink *sink = param;
	const struct video_scale_info *info = sink->conversion;

	if (sink->hits < FRAMES) {
		const struct video_frame *want = &sink->want[sink->hits];

		for (size_t p = 0; p < planes(info->format); p++) {
			for (uint32_t y = 0; y < plane_height(info->format, info->height, p); y++) {
				const uint8_t *a = frame->data[p] + (size_t)y * frame->linesize[p];
				const uint8_t *b = want->data[p] + (size_t)y * want->linesize[p];

				if (memcmp(a, b, plane_bytes(info->format, info->width)) != 0)
					sink->wrong++;
			}
		}
	}
	for (size_t p = 0; p < planes(info->format); p++)
		memset(frame->data[p], 0xee, (size_t)plane_height(info->format, info->height, p) * frame->linesize[p]);
	sink->hits++;
	if (sink->done)
		os_sem_post(sink->done);
}

/* A different picture for each frame. */
static void fill(struct video_frame *frame, uint32_t seed)
{
	uint32_t state = seed * 2654435761u + 1;

	for (uint32_t y = 0; y < IN_H; y++) {
		for (uint32_t x = 0; x < IN_W * 4; x++) {
			state = state * 1664525u + 1013904223u;
			frame->data[0][(size_t)y * frame->linesize[0] + x] = (uint8_t)(state >> 24);
		}
	}
}

static void equal_conversions_get_the_bytes_of_their_own_scaler(void **state)
{
	const struct video_scale_info from = {.format = VIDEO_FORMAT_BGRA,
					      .width = IN_W,
					      .height = IN_H,
					      .range = VIDEO_RANGE_FULL,
					      .colorspace = VIDEO_CS_709};
	const struct video_scale_info shared = {.format = VIDEO_FORMAT_NV12,
						.width = OUT_W,
						.height = OUT_H,
						.range = VIDEO_RANGE_PARTIAL,
						.colorspace = VIDEO_CS_709};
	struct video_scale_info other = shared;
	const struct video_scale_info *conversions[2] = {&shared, &other};
	struct video_output_info info = {.name = "shared conversion",
					 .format = from.format,
					 .fps_num = 30,
					 .fps_den = 1,
					 .width = IN_W,
					 .height = IN_H,
					 .cache_size = 2,
					 .colorspace = from.colorspace,
					 .range = from.range};
	struct video_frame source;
	struct video_frame want[2][FRAMES];
	struct sink sinks[INPUTS] = {0};
	video_t *video = NULL;
	os_sem_t *done;

	UNUSED_PARAMETER(state);
	other.width = OUT_W / 2;
	video_frame_init(&source, from.format, IN_W, IN_H);

	for (size_t c = 0; c < 2; c++) {
		const struct video_scale_info *to = conversions[c];
		video_scaler_t *scaler = NULL;

		assert_int_equal(video_scaler_create(&scaler, to, &from, VIDEO_SCALE_FAST_BILINEAR),
				 VIDEO_SCALER_SUCCESS);
		for (uint32_t i = 0; i < FRAMES; i++) {
			video_frame_init(&want[c][i], to->format, to->width, to->height);
			fill(&source, i);
			assert_true(video_scaler_scale(scaler, want[c][i].data, want[c][i].linesize,
						       (const uint8_t *const *)source.data, source.linesize));
		}
		video_scaler_destroy(scaler);
	}

	assert_int_equal(os_sem_init(&done, 0), 0);
	assert_int_equal(video_output_open(&video, &info), VIDEO_OUTPUT_SUCCESS);
	for (size_t i = 0; i < INPUTS; i++) {
		const size_t c = i < EQUAL ? 0 : 1;

		sinks[i].conversion = conversions[c];
		sinks[i].want = want[c];
		sinks[i].done = i == INPUTS - 1 ? done : NULL;
		assert_true(video_output_connect(video, conversions[c], on_frame, &sinks[i]));
	}

	for (uint32_t i = 0; i < FRAMES; i++) {
		struct video_frame frame;

		/* The first input leaves half way, and the others go on. */
		if (i == FRAMES / 2)
			video_output_disconnect(video, on_frame, &sinks[0]);
		assert_true(video_output_lock_frame(video, &frame, 1, i + 1));
		fill(&frame, i);
		video_output_unlock_frame(video);
		assert_int_equal(os_sem_wait(done), 0);
	}
	video_output_close(video);

	for (size_t i = 0; i < INPUTS; i++) {
		assert_int_equal(sinks[i].hits, i == 0 ? FRAMES / 2 : FRAMES);
		assert_int_equal(sinks[i].wrong, 0);
	}
	os_sem_destroy(done);
	for (size_t c = 0; c < 2; c++)
		for (size_t i = 0; i < FRAMES; i++)
			video_frame_free(&want[c][i]);
	video_frame_free(&source);
}

/* The video thread stores its profiler name in the OBS core. */
static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	return obs_startup("en-US", NULL, NULL) ? 0 : -1;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(equal_conversions_get_the_bytes_of_their_own_scaler),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
