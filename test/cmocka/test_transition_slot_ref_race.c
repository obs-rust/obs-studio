/* Regression test for obs-rust/obs-studio#6510: obs_transition_start() (on a
 * running transition) and obs_transition_set_manual_time() (manual mode,
 * time 0) handed obs_transition_set() the source in slot B or slot A after
 * the transition's mutex was released, with no reference of their own.
 * obs_transition_set() walks that source's tree before it takes its
 * reference, so another thread that replaced the slot in between could drop
 * the source's last reference, and obs_source_get_ref() then read a source
 * that was being destroyed.
 *
 * Each case parks the caller inside that walk (the slot's source is a test
 * input whose enum_all_sources waits once), replaces the transition's
 * sources from the test thread (which releases the parked source's slot
 * reference), and lets the caller go on. With the caller holding its own
 * reference the source survives and ends in slot A; on the unfixed code its
 * last reference is gone and slot A ends empty.
 *
 * Transitions need core graphics, so the test is built on Linux only and
 * runs under xvfb-run; without a display the cases skip. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define WALKED_ID "test_transition_slot_ref_walked"
#define FADE_ID "test_transition_slot_ref_fade"

static bool obs_up;

/* The source whose tree walk parks once (written before the caller thread
 * starts), whether the park is still armed, and the events around it. */
static void *park_target;
static volatile bool park_armed;
static os_event_t *parked;
static os_event_t *resume;

static const char *walked_name(void *unused)
{
	(void)unused;
	return "walked";
}

static void *walked_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void walked_destroy(void *data)
{
	(void)data;
}

static uint32_t walked_size(void *data)
{
	(void)data;
	return 64;
}

/* Called by obs_source_enum_full_tree() from obs_transition_set()'s
 * recursion check, on the caller's thread, before it takes its reference. */
static void walked_enum_all(void *data, obs_source_enum_proc_t enum_callback, void *param)
{
	(void)enum_callback;
	(void)param;
	if (data != park_target || !os_atomic_exchange_bool(&park_armed, false))
		return;
	os_event_signal(parked);
	/* Bounded, so a broken test cannot hang the caller forever. */
	os_event_timedwait(resume, 5000);
}

static const char *fade_name(void *unused)
{
	(void)unused;
	return "fade";
}

static void *fade_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void fade_destroy(void *data)
{
	(void)data;
}

static void fade_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	obs_transition_video_render(data, NULL);
}

static float mix_a(void *data, float t)
{
	(void)data;
	return 1.0f - t;
}

static float mix_b(void *data, float t)
{
	(void)data;
	return t;
}

static bool fade_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
			      size_t channels, size_t sample_rate)
{
	return obs_transition_audio_render(data, ts_out, audio, mixers, channels, sample_rate, mix_a, mix_b);
}

static void register_sources(void)
{
	struct obs_source_info walked = {
		.id = WALKED_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = walked_name,
		.create = walked_create,
		.destroy = walked_destroy,
		.get_width = walked_size,
		.get_height = walked_size,
		.enum_all_sources = walked_enum_all,
	};
	obs_register_source(&walked);

	struct obs_source_info fade = {
		.id = FADE_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = fade_name,
		.create = fade_create,
		.destroy = fade_destroy,
		.video_render = fade_render,
		.audio_render = fade_audio_render,
	};
	obs_register_source(&fade);
}

struct caller {
	obs_source_t *transition;
	obs_source_t *dest;
	bool manual_time;
	volatile bool done;
};

static void *call_transition(void *data)
{
	struct caller *c = data;
	if (c->manual_time)
		obs_transition_set_manual_time(c->transition, 0.0f);
	else
		obs_transition_start(c->transition, OBS_TRANSITION_MODE_AUTO, 100000, c->dest);
	os_atomic_set_bool(&c->done, true);
	return NULL;
}

/* Runs `c` on another thread, parks it in the walk of `walked`, replaces the
 * transition's sources with `other` meanwhile, and lets it finish. Returns
 * whether slot A then holds `walked` (compared by address only: on the
 * unfixed code it may be gone). */
static bool race(struct caller *c, obs_source_t *walked, obs_source_t *other)
{
	assert_int_equal(os_event_init(&parked, OS_EVENT_TYPE_AUTO), 0);
	assert_int_equal(os_event_init(&resume, OS_EVENT_TYPE_MANUAL), 0);
	/* walked_create() makes the source its own data. */
	park_target = walked;
	os_atomic_set_bool(&park_armed, true);

	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, call_transition, c), 0);
	if (os_event_timedwait(parked, 5000) != 0) {
		os_event_signal(resume);
		pthread_join(thread, NULL);
		fprintf(stderr, "the caller never walked the slot's source\n");
		fail();
	}

	/* The caller is inside obs_transition_set()'s walk of `walked`. Replace
	 * the slots: this releases the transition's reference on `walked`. */
	obs_transition_set(c->transition, other);

	os_event_signal(resume);
	pthread_join(thread, NULL);
	assert_true(os_atomic_load_bool(&c->done));
	os_event_destroy(parked);
	os_event_destroy(resume);

	obs_source_t *a = obs_transition_get_source(c->transition, OBS_TRANSITION_SOURCE_A);
	bool kept = a == walked;
	fprintf(stderr, "slot A after the race: %s\n", kept ? "the walked source" : a ? "another source" : "empty");
	obs_source_release(a);
	return kept;
}

static void manual_time_keeps_slot_a_alive(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *transition = obs_source_create_private(FADE_ID, "manual", NULL);
	obs_source_t *a = obs_source_create_private(WALKED_ID, "a", NULL);
	obs_source_t *b = obs_source_create_private(WALKED_ID, "b", NULL);
	obs_source_t *other = obs_source_create_private(WALKED_ID, "other", NULL);
	assert_non_null(transition);
	assert_non_null(a);
	assert_non_null(b);
	assert_non_null(other);

	obs_transition_set(transition, a);
	assert_true(obs_transition_start(transition, OBS_TRANSITION_MODE_MANUAL, 0, b));
	/* Slot A now holds the only reference on `a`. */
	obs_source_release(a);
	obs_source_release(b);

	struct caller c = {transition, NULL, true, false};
	bool kept = race(&c, a, other);

	obs_source_release(other);
	obs_source_release(transition);
	obs_wait_for_destroy_queue();

	if (!kept) {
		fprintf(stderr, "obs_transition_set_manual_time handed obs_transition_set slot A's source without a "
				"reference: it lost its last reference while being walked\n");
		fail();
	}
}

static void start_keeps_slot_b_alive(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *transition = obs_source_create_private(FADE_ID, "auto", NULL);
	obs_source_t *a = obs_source_create_private(WALKED_ID, "a", NULL);
	obs_source_t *b = obs_source_create_private(WALKED_ID, "b", NULL);
	obs_source_t *next = obs_source_create_private(WALKED_ID, "next", NULL);
	obs_source_t *other = obs_source_create_private(WALKED_ID, "other", NULL);
	assert_non_null(transition);
	assert_non_null(a);
	assert_non_null(b);
	assert_non_null(next);
	assert_non_null(other);

	obs_transition_set(transition, a);
	assert_true(obs_transition_start(transition, OBS_TRANSITION_MODE_AUTO, 100000, b));
	obs_source_t *running = obs_transition_get_active_source(transition);
	bool running_to_b = running == b;
	obs_source_release(running);
	if (!running_to_b) {
		fprintf(stderr, "the transition is not running to b\n");
		fail();
	}
	/* Slot B now holds the only reference on `b`. */
	obs_source_release(a);
	obs_source_release(b);

	struct caller c = {transition, next, false, false};
	bool kept = race(&c, b, other);

	obs_source_release(next);
	obs_source_release(other);
	obs_source_release(transition);
	obs_wait_for_destroy_queue();

	if (!kept) {
		fprintf(stderr, "obs_transition_start handed obs_transition_set slot B's source without a reference: "
				"it lost its last reference while being walked\n");
		fail();
	}
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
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
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: obs_reset_audio failed\n");
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	register_sources();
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
		cmocka_unit_test(manual_time_keeps_slot_a_alive),
		cmocka_unit_test(start_keeps_slot_b_alive),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
