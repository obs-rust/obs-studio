/* Characterizes obs_sceneitem_transition_stop(), the "transition_stop"
 * handler obs_sceneitem_do_transition() connects on an item's show or hide
 * transition with the scene's source as its data, on real scenes of a started
 * libobs (no graphics):
 *
 *   - when the transition stops, the handler takes the transition out of the
 *     scene's active children (both counters back where they were) and
 *     disconnects itself, so a second stop changes nothing;
 *   - it takes the transition to remove from the calldata's "source", not
 *     from the emitter: another source there leaves the active children,
 *     while the transition stays and the handler stays connected;
 *   - a NULL "source" removes nothing and keeps the handler connected.
 *
 * The transitions are stopped with obs_transition_force_stop(), which sends
 * the same signal the render thread sends at the end of a transition.
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "sceneitem_transition_stop_input"
#define TRANSITION_ID "sceneitem_transition_stop_transition"
#define SKIP 77

static void quiet_log(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
}

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "transition stop input";
}

static const char *transition_name(void *type_data)
{
	(void)type_data;
	return "transition stop transition";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void data_destroy(void *data)
{
	(void)data;
}

static uint32_t input_size(void *data)
{
	(void)data;
	return 32;
}

/* A transition type registers only with an audio_render callback. */
static bool transition_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
				    size_t channels, size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio;
	(void)mixers;
	(void)channels;
	(void)sample_rate;
	return false;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static long showing(obs_source_t *source)
{
	return os_atomic_load_long(&source->show_refs);
}

static long active(obs_source_t *source)
{
	return os_atomic_load_long(&source->activate_refs);
}

struct fixture {
	obs_scene_t *scene;
	obs_source_t *parent;
	obs_source_t *input;
	obs_sceneitem_t *item;
	obs_source_t *transition;
	bool visible;
};

/* A scene shown in the main view with one item of an input, which gets
 * `visible` toggled through a transition of its own. */
static void begin(struct fixture *f, const char *name, bool visible)
{
	f->visible = visible;
	f->scene = obs_scene_create(name);
	assert_non_null(f->scene);
	f->parent = obs_scene_get_source(f->scene);
	f->input = obs_source_create_private(INPUT_ID, "input", NULL);
	assert_non_null(f->input);
	f->item = obs_scene_add(f->scene, f->input);
	assert_non_null(f->item);
	f->transition = obs_source_create_private(TRANSITION_ID, visible ? "show" : "hide", NULL);
	assert_non_null(f->transition);
	assert_int_equal(obs_source_get_type(f->transition), OBS_SOURCE_TYPE_TRANSITION);

	/* A shown item starts hidden, without a hide transition. */
	if (visible)
		assert_true(obs_sceneitem_set_visible(f->item, false));
	obs_sceneitem_set_transition(f->item, visible, f->transition);
	obs_sceneitem_set_transition_duration(f->item, visible, 500);

	obs_source_inc_active(f->parent);
	assert_int_equal(showing(f->parent), 1);
	assert_int_equal(active(f->parent), 1);
	assert_int_equal(showing(f->transition), 0);
	assert_int_equal(active(f->transition), 0);

	/* obs_sceneitem_do_transition(): the transition becomes an active child
	 * of the scene and runs. */
	assert_true(obs_sceneitem_set_visible(f->item, visible));
	assert_int_equal(showing(f->transition), 1);
	assert_int_equal(active(f->transition), 1);
}

static void end(struct fixture *f)
{
	obs_transition_force_stop(f->transition);
	obs_source_dec_active(f->parent);
	obs_sceneitem_remove(f->item);
	obs_source_release(f->transition);
	obs_source_release(f->input);
	obs_scene_release(f->scene);
	drain();
}

/* Back as an active child by hand: a stop that still reached the handler
 * would take it out again. */
static void assert_disconnected(struct fixture *f)
{
	obs_source_add_active_child(f->parent, f->transition);
	assert_int_equal(showing(f->transition), 1);
	assert_int_equal(active(f->transition), 1);
	obs_transition_force_stop(f->transition);
	assert_int_equal(showing(f->transition), 1);
	assert_int_equal(active(f->transition), 1);
	obs_source_remove_active_child(f->parent, f->transition);
	assert_int_equal(showing(f->transition), 0);
	assert_int_equal(active(f->transition), 0);
}

static void stop_once(bool visible)
{
	struct fixture f = {0};
	begin(&f, visible ? "transition-stop-show" : "transition-stop-hide", visible);

	obs_transition_force_stop(f.transition);
	assert_int_equal(showing(f.transition), 0);
	assert_int_equal(active(f.transition), 0);
	assert_int_equal(showing(f.parent), 1);
	assert_int_equal(active(f.parent), 1);

	assert_disconnected(&f);
	end(&f);
}

static void hide_transition_stops_once(void **state)
{
	(void)state;
	stop_once(false);
}

static void show_transition_stops_once(void **state)
{
	(void)state;
	stop_once(true);
}

static void emit_stop(obs_source_t *transition, obs_source_t *source)
{
	calldata_t cd;
	calldata_init(&cd);
	calldata_set_ptr(&cd, "source", source);
	signal_handler_signal(obs_source_get_signal_handler(transition), "transition_stop", &cd);
	calldata_free(&cd);
}

/* The handler removes the calldata's "source", whoever sent the signal, and
 * disconnects from that source's signals only. */
static void removes_the_calldata_source(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "transition-stop-other", false);
	obs_source_t *other = obs_source_create_private(INPUT_ID, "other", NULL);
	assert_non_null(other);
	obs_source_add_active_child(f.parent, other);
	assert_int_equal(showing(other), 1);
	assert_int_equal(active(other), 1);

	emit_stop(f.transition, other);
	assert_int_equal(showing(other), 0);
	assert_int_equal(active(other), 0);
	assert_int_equal(showing(f.transition), 1);
	assert_int_equal(active(f.transition), 1);

	/* Still connected to the transition. */
	obs_transition_force_stop(f.transition);
	assert_int_equal(showing(f.transition), 0);
	assert_int_equal(active(f.transition), 0);
	assert_disconnected(&f);

	obs_source_release(other);
	end(&f);
}

/* A NULL "source" removes nothing and the handler stays connected. */
static void null_calldata_source_keeps_the_handler(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "transition-stop-null", false);

	emit_stop(f.transition, NULL);
	assert_int_equal(showing(f.transition), 1);
	assert_int_equal(active(f.transition), 1);
	assert_int_equal(showing(f.parent), 1);
	assert_int_equal(active(f.parent), 1);

	obs_transition_force_stop(f.transition);
	assert_int_equal(showing(f.transition), 0);
	assert_int_equal(active(f.transition), 0);
	assert_disconnected(&f);
	end(&f);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
		.get_width = input_size,
		.get_height = input_size,
	};
	obs_register_source(&input);
	struct obs_source_info transition = {
		.id = TRANSITION_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = transition_name,
		.create = data_create,
		.destroy = data_destroy,
		.audio_render = transition_audio_render,
	};
	obs_register_source(&transition);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	drain();
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(hide_transition_stops_once),
		cmocka_unit_test(show_transition_stops_once),
		cmocka_unit_test(removes_the_calldata_source),
		cmocka_unit_test(null_calldata_source_keeps_the_handler),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
