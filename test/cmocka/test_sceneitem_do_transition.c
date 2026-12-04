/* Characterizes obs_sceneitem_do_transition(item, visible), which starts an
 * item's show (visible) or hide transition, on real scenes of a started
 * libobs (no graphics):
 *
 *   - a NULL item, or an item without the transition asked for, does nothing;
 *   - the transition becomes an active child of the item's scene, gets the
 *     item source's width and height, OBS_ALIGN_CENTER and
 *     OBS_TRANSITION_SCALE_ASPECT, and runs for the item's duration, 300 ms
 *     when that is 0;
 *   - hide runs from the item's source to nothing, show from nothing to the
 *     item's source;
 *   - its "transition_stop" handler is connected: stopping the transition
 *     takes it out of the scene's active children;
 *   - a running show or hide transition of the item is force-stopped and
 *     cleared first (out of the active children, no sources, not running),
 *     the one about to start included; one that is not running keeps its
 *     sources.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "sceneitem_do_transition_input"
#define TRANSITION_ID "sceneitem_do_transition_transition"
#define INPUT_CX 32
#define INPUT_CY 48
#define SKIP 77
#define MS 1000000ULL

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
	return "do transition input";
}

static const char *transition_name(void *type_data)
{
	(void)type_data;
	return "do transition transition";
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

static uint32_t input_width(void *data)
{
	(void)data;
	return INPUT_CX;
}

static uint32_t input_height(void *data)
{
	(void)data;
	return INPUT_CY;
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

static bool running(obs_source_t *transition)
{
	return os_atomic_load_bool(&transition->transitioning_video) ||
	       os_atomic_load_bool(&transition->transitioning_audio);
}

/* The source in a transition's slot, without the reference
 * obs_transition_get_source() adds. */
static obs_source_t *slot(obs_source_t *transition, enum obs_transition_target target)
{
	obs_source_t *source = obs_transition_get_source(transition, target);
	obs_source_release(source);
	return source;
}

struct fixture {
	obs_scene_t *scene;
	obs_source_t *parent;
	obs_source_t *input;
	obs_sceneitem_t *item;
	obs_source_t *show;
	obs_source_t *hide;
};

static obs_source_t *new_transition(const char *name)
{
	obs_source_t *transition = obs_source_create_private(TRANSITION_ID, name, NULL);
	assert_non_null(transition);
	assert_int_equal(obs_source_get_type(transition), OBS_SOURCE_TYPE_TRANSITION);
	/* Not what obs_sceneitem_do_transition() sets. */
	obs_transition_set_alignment(transition, OBS_ALIGN_LEFT | OBS_ALIGN_TOP);
	obs_transition_set_scale_type(transition, OBS_TRANSITION_SCALE_STRETCH);
	obs_transition_set_size(transition, 7, 9);
	return transition;
}

/* A scene shown in the main view with one item of an input, with a show
 * and/or a hide transition. */
static void begin(struct fixture *f, const char *name, bool show, bool hide)
{
	f->scene = obs_scene_create(name);
	assert_non_null(f->scene);
	f->parent = obs_scene_get_source(f->scene);
	f->input = obs_source_create_private(INPUT_ID, "input", NULL);
	assert_non_null(f->input);
	f->item = obs_scene_add(f->scene, f->input);
	assert_non_null(f->item);
	if (show) {
		f->show = new_transition("show");
		obs_sceneitem_set_transition(f->item, true, f->show);
	}
	if (hide) {
		f->hide = new_transition("hide");
		obs_sceneitem_set_transition(f->item, false, f->hide);
	}
	obs_source_inc_active(f->parent);
	assert_int_equal(showing(f->parent), 1);
	assert_int_equal(active(f->parent), 1);
}

static void end(struct fixture *f)
{
	if (f->show) {
		obs_transition_force_stop(f->show);
		obs_transition_clear(f->show);
	}
	if (f->hide) {
		obs_transition_force_stop(f->hide);
		obs_transition_clear(f->hide);
	}
	obs_source_dec_active(f->parent);
	obs_sceneitem_remove(f->item);
	obs_source_release(f->show);
	obs_source_release(f->hide);
	obs_source_release(f->input);
	obs_scene_release(f->scene);
	drain();
}

static void assert_idle(obs_source_t *transition)
{
	assert_false(running(transition));
	assert_int_equal(showing(transition), 0);
	assert_int_equal(active(transition), 0);
	assert_null(slot(transition, OBS_TRANSITION_SOURCE_A));
	assert_null(slot(transition, OBS_TRANSITION_SOURCE_B));
}

/* What a started transition looks like: an active child of the scene, the
 * input's size, centered, aspect-scaled, running for `duration_ms` from `a`
 * to `b`. */
static void assert_started(struct fixture *f, obs_source_t *transition, uint64_t duration_ms, obs_source_t *a,
			   obs_source_t *b)
{
	assert_true(running(transition));
	assert_int_equal(showing(transition), 1);
	assert_int_equal(active(transition), 1);
	uint32_t cx = 0, cy = 0;
	obs_transition_get_size(transition, &cx, &cy);
	assert_int_equal(cx, INPUT_CX);
	assert_int_equal(cy, INPUT_CY);
	assert_int_equal(obs_transition_get_alignment(transition), OBS_ALIGN_CENTER);
	assert_int_equal(obs_transition_get_scale_type(transition), OBS_TRANSITION_SCALE_ASPECT);
	assert_int_equal(transition->transition_duration, duration_ms * MS);
	assert_ptr_equal(slot(transition, OBS_TRANSITION_SOURCE_A), a);
	assert_ptr_equal(slot(transition, OBS_TRANSITION_SOURCE_B), b);
	(void)f;
}

/* The "transition_stop" handler is connected: a stop takes the transition
 * out of the scene's active children. */
static void assert_stop_leaves(obs_source_t *transition)
{
	obs_transition_force_stop(transition);
	assert_int_equal(showing(transition), 0);
	assert_int_equal(active(transition), 0);
}

static void null_item_does_nothing(void **state)
{
	(void)state;
	obs_sceneitem_do_transition(NULL, true);
	obs_sceneitem_do_transition(NULL, false);
}

/* An item without the transition asked for: nothing starts, and the other
 * side's transition is left alone. */
static void no_transition_does_nothing(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-none", false, true);
	obs_sceneitem_do_transition(f.item, true);
	assert_idle(f.hide);
	uint32_t cx = 0, cy = 0;
	obs_transition_get_size(f.hide, &cx, &cy);
	assert_int_equal(cx, 7);
	assert_int_equal(cy, 9);
	assert_int_equal(obs_transition_get_alignment(f.hide), OBS_ALIGN_LEFT | OBS_ALIGN_TOP);
	assert_int_equal(obs_transition_get_scale_type(f.hide), OBS_TRANSITION_SCALE_STRETCH);
	assert_int_equal(showing(f.parent), 1);
	end(&f);
}

/* Hide runs from the item's source to nothing, for the item's duration. */
static void hide_runs_from_the_source(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-hide", true, true);
	obs_sceneitem_set_transition_duration(f.item, false, 500);
	obs_sceneitem_do_transition(f.item, false);
	assert_started(&f, f.hide, 500, f.input, NULL);
	assert_idle(f.show);
	assert_stop_leaves(f.hide);
	end(&f);
}

/* Show runs from nothing to the item's source; a duration of 0 runs 300 ms. */
static void show_runs_to_the_source(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-show", true, true);
	obs_sceneitem_set_transition_duration(f.item, true, 0);
	obs_sceneitem_do_transition(f.item, true);
	assert_started(&f, f.show, 300, NULL, f.input);
	assert_idle(f.hide);
	assert_stop_leaves(f.show);
	end(&f);
}

static void zero_hide_duration_runs_300_ms(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-hide-default", false, true);
	obs_sceneitem_do_transition(f.item, false);
	assert_started(&f, f.hide, 300, f.input, NULL);
	end(&f);
}

/* A running hide transition is force-stopped (its handler takes it out of
 * the active children) and cleared before the show transition starts. */
static void running_hide_stops_for_show(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-hide-then-show", true, true);
	obs_sceneitem_set_transition_duration(f.item, true, 700);
	obs_sceneitem_do_transition(f.item, false);
	assert_true(running(f.hide));
	obs_sceneitem_do_transition(f.item, true);
	assert_idle(f.hide);
	assert_started(&f, f.show, 700, NULL, f.input);
	end(&f);
}

/* And a running show transition before the hide transition starts. */
static void running_show_stops_for_hide(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-show-then-hide", true, true);
	obs_sceneitem_do_transition(f.item, true);
	assert_true(running(f.show));
	obs_sceneitem_do_transition(f.item, false);
	assert_idle(f.show);
	assert_started(&f, f.hide, 300, f.input, NULL);
	end(&f);
}

/* A running show transition with no hide transition to start is still
 * stopped and cleared. */
static void running_show_stops_without_hide(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-show-no-hide", true, false);
	obs_sceneitem_do_transition(f.item, true);
	assert_true(running(f.show));
	obs_sceneitem_do_transition(f.item, false);
	assert_idle(f.show);
	assert_int_equal(showing(f.parent), 1);
	end(&f);
}

/* The transition about to start is stopped and cleared too, then starts
 * again: one active child, not two. */
static void running_transition_restarts(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-restart", false, true);
	obs_sceneitem_set_transition_duration(f.item, false, 400);
	obs_sceneitem_do_transition(f.item, false);
	obs_sceneitem_do_transition(f.item, false);
	assert_started(&f, f.hide, 400, f.input, NULL);
	assert_stop_leaves(f.hide);
	end(&f);
}

/* A transition that holds a source but is not running is neither stopped
 * nor cleared. */
static void idle_transition_keeps_its_source(void **state)
{
	(void)state;
	struct fixture f = {0};
	begin(&f, "do-transition-idle", true, true);
	obs_source_t *other = obs_source_create_private(INPUT_ID, "other", NULL);
	assert_non_null(other);
	obs_transition_set(f.hide, other);
	assert_false(running(f.hide));
	obs_sceneitem_do_transition(f.item, true);
	assert_ptr_equal(slot(f.hide, OBS_TRANSITION_SOURCE_A), other);
	assert_started(&f, f.show, 300, NULL, f.input);
	obs_transition_clear(f.hide);
	obs_source_release(other);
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
		.get_width = input_width,
		.get_height = input_height,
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
		cmocka_unit_test(null_item_does_nothing),         cmocka_unit_test(no_transition_does_nothing),
		cmocka_unit_test(hide_runs_from_the_source),      cmocka_unit_test(show_runs_to_the_source),
		cmocka_unit_test(zero_hide_duration_runs_300_ms), cmocka_unit_test(running_hide_stops_for_show),
		cmocka_unit_test(running_show_stops_for_hide),    cmocka_unit_test(running_show_stops_without_hide),
		cmocka_unit_test(running_transition_restarts),    cmocka_unit_test(idle_transition_keeps_its_source),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
