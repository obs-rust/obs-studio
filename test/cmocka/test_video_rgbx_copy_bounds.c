/* #6506: output_video_data() runs copy_rgbx_frame() whenever the mix has no
 * GPU conversion, which a plugin or script gets by resetting video with
 * gpu_conversion false or with a format that has no GPU conversion. The copy
 * writes rows of width * 4 bytes (the BGRA staging surface) at the output
 * frame's line size, so into a frame whose plane 0 is narrower the last rows ran
 * past the frame's one allocation for a packed format (Y800, YUY2, BGR3: heap
 * corruption). Such a frame now gets no copy at all.
 *
 * A raw video callback receives the video output's own cached frames: it
 * fills each with a marker byte, and every later frame, which reuses those
 * buffers, must still hold the marker. The canvas renders black (no
 * sources), so a copy from the staging surface (0x00 and 0xFF bytes)
 * changes it. A frame the callback has not filled yet (the first pass over
 * the cache) is only filled, not checked. Before the fix the copy wrote these
 * frames (and past them), so the check fails, or the corrupted heap aborts.
 *
 * The controls run the copy where it fits: BGRA, the format it is written
 * for, and NV12, whose chroma plane holds the rows that run past plane 0
 * (the media tests read those frames with gpu_conversion false). Their
 * frames must change, so the probe sees the copy run.
 *
 * Core video needs a graphics module, and libobs needs an X display on
 * Linux, so the cases skip without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define WIDTH 64
#define HEIGHT 32
#define MARKER 0x5A
/* frames to check after every buffer of the cache has been filled */
#define CHECKED_FRAMES 12
#define FRAME_TIMEOUT_MS 20000
/* more than any video output cache */
#define MAX_BUFFERS 64
/* a raw video callback this slow outlasts more than two 60 fps frames, so
 * the video output's cache fills and it sends its last frame again (#7028) */
#define SLOW_CALLBACK_MS 40

static bool obs_up;

struct probe {
	enum video_format format;
	size_t frame_bytes;
	uint32_t delay_ms;
	/* the frames filled so far, by their plane 0 pointer */
	uint8_t *filled[MAX_BUFFERS];
	size_t num_filled;
	/* plane 0 of the delivery before */
	uint8_t *last;
	long checked;
	long changed;
	bool too_many;
	os_event_t *done;
};

/* The bytes of all planes of one frame, from plane 0: video_frame_init()
 * puts every plane in one allocation, plane 0 first. */
static size_t frame_bytes(enum video_format format)
{
	switch (format) {
	case VIDEO_FORMAT_Y800:
		return WIDTH * HEIGHT;
	case VIDEO_FORMAT_YUY2:
		return 2 * WIDTH * HEIGHT;
	case VIDEO_FORMAT_BGR3:
		return 3 * WIDTH * HEIGHT;
	case VIDEO_FORMAT_NV12:
		return WIDTH * HEIGHT + WIDTH * (HEIGHT / 2);
	case VIDEO_FORMAT_BGRA:
		return 4 * WIDTH * HEIGHT;
	default:
		fail_msg("no layout for format %s", get_video_format_name(format));
		return 0;
	}
}

static bool seen(struct probe *p, const uint8_t *data)
{
	for (size_t i = 0; i < p->num_filled; i++)
		if (p->filled[i] == data)
			return true;
	return false;
}

static void probe_frame(void *param, struct video_data *frame)
{
	struct probe *p = param;
	uint8_t *data = frame->data[0];
	if (os_event_try(p->done) == 0)
		return;

	/* When the video thread is late, video_output_lock_frame() adds the
	 * frames it missed to the last cached frame's count, and the video
	 * output sends that same buffer again with no new copy (#7028). Such
	 * a repeat still holds this probe's marker: it is not a checked frame. */
	if (data == p->last)
		return;
	p->last = data;

	if (seen(p, data)) {
		bool kept = true;
		for (size_t i = 0; i < p->frame_bytes; i++) {
			if (data[i] != MARKER) {
				kept = false;
				break;
			}
		}
		p->checked++;
		if (!kept)
			p->changed++;
	} else if (p->num_filled < MAX_BUFFERS) {
		p->filled[p->num_filled++] = data;
	} else {
		p->too_many = true;
		os_event_signal(p->done);
		return;
	}

	memset(data, MARKER, p->frame_bytes);
	if (p->checked >= CHECKED_FRAMES)
		os_event_signal(p->done);
	else if (p->delay_ms)
		os_sleep_ms(p->delay_ms);
}

static bool reset_video(enum video_format format, bool gpu_conversion)
{
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 60,
		.fps_den = 1,
		.base_width = WIDTH,
		.base_height = HEIGHT,
		.output_width = WIDTH,
		.output_height = HEIGHT,
		.output_format = format,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.gpu_conversion = gpu_conversion,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	return obs_reset_video(&ovi) == OBS_VIDEO_SUCCESS;
}

static void run_probe(struct probe *p, enum video_format format, bool gpu_conversion, uint32_t delay_ms)
{
	memset(p, 0, sizeof(*p));
	p->format = format;
	p->delay_ms = delay_ms;
	p->frame_bytes = frame_bytes(format);
	assert_true(reset_video(format, gpu_conversion));

	assert_int_equal(os_event_init(&p->done, OS_EVENT_TYPE_MANUAL), 0);
	obs_add_raw_video_callback(NULL, probe_frame, p);
	int waited = os_event_timedwait(p->done, FRAME_TIMEOUT_MS);
	obs_remove_raw_video_callback(probe_frame, p);
	os_event_destroy(p->done);

	assert_true(reset_video(VIDEO_FORMAT_NV12, true));
	if (waited != 0)
		fail_msg("format %s: %ld of %d frames checked in %d ms", get_video_format_name(format), p->checked,
			 CHECKED_FRAMES, FRAME_TIMEOUT_MS);
	assert_false(p->too_many);
}

static void expect_untouched(enum video_format format, bool gpu_conversion)
{
	if (!obs_up) {
		skip();
		return;
	}
	struct probe p;
	run_probe(&p, format, gpu_conversion, 0);
	if (p.changed)
		fail_msg("format %s, gpu_conversion %d: %ld of %ld frames written by the RGBX copy",
			 get_video_format_name(format), (int)gpu_conversion, p.changed, p.checked);
}

static void y800_without_gpu_conversion_is_not_written(void **state)
{
	(void)state;
	expect_untouched(VIDEO_FORMAT_Y800, false);
}

static void yuy2_without_gpu_conversion_is_not_written(void **state)
{
	(void)state;
	expect_untouched(VIDEO_FORMAT_YUY2, false);
}

static void yuy2_with_no_gpu_plan_is_not_written(void **state)
{
	(void)state;
	/* YUY2 has no GPU conversion, so libobs turns it off and falls back
	 * to the RGBX copy */
	expect_untouched(VIDEO_FORMAT_YUY2, true);
}

static void bgr3_without_gpu_conversion_is_not_written(void **state)
{
	(void)state;
	expect_untouched(VIDEO_FORMAT_BGR3, false);
}

static void expect_copied(enum video_format format, uint32_t delay_ms)
{
	if (!obs_up) {
		skip();
		return;
	}
	struct probe p;
	run_probe(&p, format, false, delay_ms);
	assert_int_equal(p.changed, p.checked);
}

static void bgra_without_gpu_conversion_is_copied(void **state)
{
	(void)state;
	/* the control: the copy runs for the format it is written for */
	expect_copied(VIDEO_FORMAT_BGRA, 0);
}

static void bgra_copy_is_seen_with_a_slow_callback(void **state)
{
	(void)state;
	/* #7028: a late video thread (TSan) sends a cached frame again with
	 * no new copy; the control must still see every copy that ran */
	expect_copied(VIDEO_FORMAT_BGRA, SLOW_CALLBACK_MS);
}

static void nv12_without_gpu_conversion_is_copied(void **state)
{
	(void)state;
	/* the rows past plane 0 land in the chroma plane, inside the frame */
	expect_copied(VIDEO_FORMAT_NV12, 0);
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	if (!reset_video(VIDEO_FORMAT_NV12, true)) {
		fprintf(stderr, "skipped: obs_reset_video failed\n");
		obs_shutdown();
		obs_up = false;
	}
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(bgra_without_gpu_conversion_is_copied),
		cmocka_unit_test(bgra_copy_is_seen_with_a_slow_callback),
		cmocka_unit_test(nv12_without_gpu_conversion_is_copied),
		cmocka_unit_test(y800_without_gpu_conversion_is_not_written),
		cmocka_unit_test(yuy2_without_gpu_conversion_is_not_written),
		cmocka_unit_test(yuy2_with_no_gpu_plan_is_not_written),
		cmocka_unit_test(bgr3_without_gpu_conversion_is_not_written),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
