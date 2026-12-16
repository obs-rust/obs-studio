/*
 * Two rescaling encoders that start at the same time must both hold a
 * reference on the encoder-only video mix they end up sharing (#6508).
 *
 * maybe_set_up_gpu_rescale() (obs-encoder.c.h) searches the mixes under
 * mixes_mutex for one that matches the encoder's scaled size. When none
 * does, it unlocks, creates its own mix and locks again to check whether
 * another encoder added a matching mix meanwhile. The first search takes a
 * reference (encoder_refs += 1) on the mix it finds; the second one used to
 * attach the encoder without one. The mix is freed when its refs reach 0
 * (maybe_clear_encoder_core_video_mix() in obs-encoder-shutdown.c.h), so
 * stopping the other encoder freed the mix under this one.
 *
 * The case makes the race deterministic. obs_create_video_mix() enters the
 * graphics context, so with the test thread inside obs_enter_graphics(),
 * encoder A's start (on a worker thread) stops in the window between the two
 * searches. Encoder B, same size, then starts on the test thread (graphics
 * is recursive per thread), finds nothing and adds its mix. When graphics is
 * released, A's second search finds B's mix and attaches to it. Stopping B
 * must leave that mix running: A keeps getting frames.
 *
 * The video thread is parked in a tick callback while the test holds
 * graphics. Its output_frames() holds mixes_mutex while it waits for
 * graphics, and B's start takes mixes_mutex while the test holds graphics:
 * a video thread that reached output_frames() first would deadlock the test
 * (#6705). In its tick callback it holds neither.
 *
 * Core video needs a graphics module and libobs needs an X display on
 * Linux, so the case runs under xvfb-run and skips without a display.
 */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define FPS 30
#define PARK_MS 300
#define SETTLE_MS 300
#define RUN_MS 600
#define MIN_FRAMES 5

/* ------------------------------------------------------------------------ */
/* Raw video encoder that counts the frames it is given, per slot.         */

static volatile long frames[2];

static const char *venc_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "rescale race test encoder";
}

static void *venc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(encoder);
	long *slot = bzalloc(sizeof(*slot));
	*slot = (long)obs_data_get_int(settings, "slot");
	return slot;
}

static void venc_destroy(void *data)
{
	bfree(data);
}

static bool venc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received_packet)
{
	const long *slot = data;
	UNUSED_PARAMETER(frame);
	UNUSED_PARAMETER(packet);
	os_atomic_inc_long(&frames[*slot]);
	*received_packet = false;
	return true;
}

static struct obs_encoder_info venc_info = {
	.id = "test_rescale_race_venc",
	.type = OBS_ENCODER_VIDEO,
	.codec = "h264",
	.get_name = venc_name,
	.create = venc_create,
	.destroy = venc_destroy,
	.encode = venc_encode,
};

/* Video-only encoded output that starts its encoder, as real outputs do. */
static const char *out_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "rescale race test output";
}

static void *out_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	return output;
}

static void out_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool out_start(void *data)
{
	obs_output_t *output = data;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	if (!obs_output_initialize_encoders(output, 0))
		return false;
	return obs_output_begin_data_capture(output, 0);
}

static void out_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	obs_output_end_data_capture(data);
}

static void out_packet(void *data, struct encoder_packet *packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
}

static struct obs_output_info out_info = {
	.id = "test_rescale_race_output",
	.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
	.encoded_video_codecs = "h264",
	.get_name = out_name,
	.create = out_create,
	.destroy = out_destroy,
	.start = out_start,
	.stop = out_stop,
	.encoded_packet = out_packet,
};

/* ------------------------------------------------------------------------ */

static bool init_core(void)
{
	if (!obs_startup("en-US", NULL, NULL))
		return false;

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = FPS,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS)
		return false;

	obs_register_encoder(&venc_info);
	obs_register_output(&out_info);
	return true;
}

struct run {
	obs_encoder_t *encoder;
	obs_output_t *output;
	volatile bool started;
	volatile bool done;
	bool ok;
};

/* An encoder rescaled to 32x32 on the main mix, and its output. */
static void run_create(struct run *run, long slot)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "slot", slot);
	run->encoder = obs_video_encoder_create("test_rescale_race_venc", "venc", settings, NULL);
	obs_data_release(settings);
	obs_encoder_set_gpu_scale_type(run->encoder, OBS_SCALE_BICUBIC);
	obs_encoder_set_scaled_size(run->encoder, 32, 32);
	obs_encoder_set_video(run->encoder, obs_get_video());

	run->output = obs_output_create("test_rescale_race_output", "out", NULL, NULL);
	obs_output_set_video_encoder(run->output, run->encoder);
	os_atomic_set_bool(&run->started, false);
	run->done = false;
	run->ok = false;
}

static void run_stop(struct run *run)
{
	obs_output_force_stop(run->output);
	obs_output_release(run->output);
	obs_encoder_release(run->encoder);
}

static void *start_thread(void *param)
{
	struct run *run = param;
	os_atomic_set_bool(&run->started, true);
	run->ok = obs_output_start(run->output);
	run->done = true;
	return NULL;
}

static bool core_ready;

/* The video thread's tick callback parks it, once per arming, until the
 * test lets it go. */
static volatile bool park_armed;
static os_event_t *video_parked;
static os_event_t *video_resume;

static void park_tick(void *param, float seconds)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(seconds);
	if (!os_atomic_exchange_bool(&park_armed, false))
		return;
	os_event_signal(video_parked);
	os_event_timedwait(video_resume, 20000);
}

/* Set when encoder A was left on a freed mix: stopping it or shutting the
 * core down would touch the freed video_t, so the teardown leaves both. */
static bool poisoned;

static int setup(void **state)
{
	UNUSED_PARAMETER(state);
	const char *display = getenv("DISPLAY");
	if (display && *display)
		core_ready = init_core();
	if (core_ready && (os_event_init(&video_parked, OS_EVENT_TYPE_AUTO) != 0 ||
			   os_event_init(&video_resume, OS_EVENT_TYPE_AUTO) != 0))
		return -1;
	if (core_ready)
		obs_add_tick_callback(park_tick, NULL);
	if (!core_ready)
		fprintf(stderr, "no display or no core video: the case skips\n");
	return 0;
}

static int teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (core_ready && !poisoned)
		obs_remove_tick_callback(park_tick, NULL);
	if (!poisoned && obs_initialized())
		obs_shutdown();
	return 0;
}

static long frames_of(long slot)
{
	return os_atomic_load_long(&frames[slot]);
}

static void double_checked_mix_outlives_other_encoder(void **state)
{
	UNUSED_PARAMETER(state);
	if (!core_ready)
		skip();

	struct run a, b;
	run_create(&a, 0);
	run_create(&b, 1);

	/* Park the video thread first, outside output_frames(). */
	os_atomic_set_bool(&park_armed, true);
	if (os_event_timedwait(video_parked, 5000) != 0) {
		fprintf(stderr, "the video thread did not reach its tick\n");
		fail();
	}

	/* Park A between its two searches: obs_create_video_mix() waits for
	 * the graphics context the test thread holds. */
	pthread_t thread;
	obs_enter_graphics();
	if (pthread_create(&thread, NULL, start_thread, &a) != 0) {
		obs_leave_graphics();
		os_event_signal(video_resume);
		fprintf(stderr, "could not start the thread for encoder A\n");
		fail();
	}
	while (!os_atomic_load_bool(&a.started))
		os_sleep_ms(1);
	os_sleep_ms(PARK_MS);

	/* B finds no mix, adds one; A is still waiting. */
	bool b_ok = obs_output_start(b.output);
	bool a_parked = !a.done;
	obs_leave_graphics();
	os_event_signal(video_resume);
	pthread_join(thread, NULL);

	if (!a.ok || !b_ok) {
		fprintf(stderr, "an output did not start: A %s, B %s\n", a.ok ? "ok" : "failed",
			b_ok ? "ok" : "failed");
		fail();
	}
	bool shared = obs_encoder_video(a.encoder) == obs_encoder_video(b.encoder);
	fprintf(stderr, "A parked while B started: %s; A on B's mix: %s\n", a_parked ? "yes" : "no",
		shared ? "yes" : "no");
	if (!a_parked || !shared) {
		/* The race was not set up: A started before or after B
		 * entirely, so it never reached the second search. */
		fprintf(stderr, "encoder A did not reach the double check\n");
		fail();
	}

	os_sleep_ms(SETTLE_MS);
	run_stop(&b);

	long before = frames_of(0);
	os_sleep_ms(RUN_MS);
	long after = frames_of(0);
	fprintf(stderr, "encoder A after B stopped: %ld frames in %d ms\n", after - before, RUN_MS);
	if (after - before < MIN_FRAMES) {
		fprintf(stderr, "stopping B freed the mix that A shares: A takes no reference on it\n");
		poisoned = true;
		fail();
	}

	run_stop(&a);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(double_checked_mix_outlives_other_encoder),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
