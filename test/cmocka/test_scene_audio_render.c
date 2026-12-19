/* Characterizes scene_audio_render() (#7333), the scene and group source
 * types' .audio_render, on real scenes of a started libobs with no audio
 * thread: the test calls the scene source's audio_render itself, so every
 * tick is one call with the inputs the test set.
 *
 * The children's audio state is set on the sources the way the audio
 * thread leaves it before a scene renders: audio_pending, audio_ts,
 * audio_is_duplicated and audio_output_buf (pointed at buffers the test
 * fills, put back before the source goes). A child stands in for an item
 * transition through its transitioning_audio and transitioning_video flags,
 * which are all the render reads of a transition. The cases:
 *
 *   - a scene whose items all have their audio pending is silent: false,
 *     the timestamp and the output left alone, and every queued audio action
 *     of every item applied at once;
 *   - an item mixes its source's audio into the selected mixers' channels
 *     only, from frame 0 when its timestamp is the tick's, and the tick's
 *     timestamp is returned;
 *   - the tick's timestamp is the earliest one; a later source starts on its
 *     own frame, and one a whole tick or more later is not mixed;
 *   - a hidden item is not heard and does not count towards the timestamp;
 *     a hidden item whose hide transition runs is heard through that
 *     transition, and a visible item whose show transition runs is heard
 *     through it, not its source;
 *   - a source whose audio is duplicated in the tick counts but is not added;
 *   - an item's queued hide falls on its frame: the source is heard before
 *     it and not from it on;
 *   - more than 64 items (one batch) all mix, and the earliest timestamp is
 *     found past the first batch;
 *   - the render holds the scene's audio lock: with the lock held by the
 *     test it waits, and finishes once the lock is free.
 *
 * Fields are read from obs-internal.h and obs-scene.h, as
 * test_group_hide_transition_audio reads them; the structs stay C in the
 * hybrid libobs, so the test covers it too. obs_startup() needs a display on
 * Linux, so the cases skip without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_audio_render_input"
#define SKIP 77
#define RATE 48000
#define FRAMES AUDIO_OUTPUT_FRAMES
#define CHANNELS 2
/* any tick time; 10 ms is exactly 480 frames at 48 kHz */
#define T0 1000000000ULL
#define MS 1000000ULL
#define UNTOUCHED 9.0f

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "audio render input";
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

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

/* ------------------------------------------------------------------------ */
/* A child with the audio state the audio thread would leave                 */

struct child {
	obs_source_t *source;
	float *saved[MAX_AUDIO_MIXES][MAX_AUDIO_CHANNELS];
	float buf[MAX_AUDIO_MIXES][MAX_AUDIO_CHANNELS][FRAMES];
};

/* Every mix and channel of the child holds `level` plus a mark of its mix
 * and channel, so a sample says which plane it came from. */
static float plane_level(float level, size_t mix, size_t ch)
{
	return level + (float)(mix * MAX_AUDIO_CHANNELS + ch) / 1024.0f;
}

/* The children of the running case, put back by its teardown if a check
 * failed before the case did: a source must not free the test's buffers. */
#define MAX_LIVE 8
static struct child *live[MAX_LIVE];

static struct child *child_create(const char *name, float level, uint64_t ts)
{
	struct child *c = bzalloc(sizeof(*c));
	size_t slot = 0;
	while (slot < MAX_LIVE && live[slot])
		slot++;
	assert_true(slot < MAX_LIVE);
	live[slot] = c;
	c->source = obs_source_create(INPUT_ID, name, NULL, NULL);
	assert_non_null(c->source);
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
			for (size_t i = 0; i < FRAMES; i++)
				c->buf[mix][ch][i] = plane_level(level, mix, ch);
			c->saved[mix][ch] = c->source->audio_output_buf[mix][ch];
			c->source->audio_output_buf[mix][ch] = c->buf[mix][ch];
		}
	}
	c->source->audio_pending = false;
	c->source->audio_ts = ts;
	return c;
}

static void child_destroy(struct child *c)
{
	if (!c)
		return;
	for (size_t slot = 0; slot < MAX_LIVE; slot++)
		if (live[slot] == c)
			live[slot] = NULL;
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++)
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
			c->source->audio_output_buf[mix][ch] = c->saved[mix][ch];
	os_atomic_set_bool(&c->source->transitioning_audio, false);
	os_atomic_set_bool(&c->source->transitioning_video, false);
	obs_source_release(c->source);
	bfree(c);
}

/* ------------------------------------------------------------------------ */
/* The scene's output and one tick                                           */

struct output {
	float buf[MAX_AUDIO_MIXES][MAX_AUDIO_CHANNELS][FRAMES];
	struct obs_source_audio_mix mix;
};

static struct output *output_create(void)
{
	struct output *o = bzalloc(sizeof(*o));
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
			/* the channels the scene is not asked for must stay */
			const float fill = ch < CHANNELS ? 0.0f : UNTOUCHED;
			for (size_t i = 0; i < FRAMES; i++)
				o->buf[mix][ch][i] = fill;
			o->mix.output[mix].data[ch] = o->buf[mix][ch];
		}
	}
	return o;
}

static bool render(obs_scene_t *scene, uint64_t *ts, struct output *o, uint32_t mixers)
{
	obs_source_t *source = obs_scene_get_source(scene);
	return source->info.audio_render(source->context.data, ts, &o->mix, mixers, CHANNELS, RATE);
}

/* Each asked-for mix's channels hold, on every frame, `before` up to frame
 * `at` and `after` from it on, each plus the plane mark times `marks`; the
 * mixes not asked for and the channels past CHANNELS are untouched. */
static void check_output(const struct output *o, uint32_t mixers, size_t at, float before, float after,
			 float marks_before, float marks_after, const char *what)
{
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
			const bool asked = (mixers & (1u << mix)) != 0 && ch < CHANNELS;
			const float mark = (float)(mix * MAX_AUDIO_CHANNELS + ch) / 1024.0f;
			for (size_t i = 0; i < FRAMES; i++) {
				float want;
				if (!asked)
					want = ch < CHANNELS ? 0.0f : UNTOUCHED;
				else if (i < at)
					want = before + mark * marks_before;
				else
					want = after + mark * marks_after;
				if (o->buf[mix][ch][i] != want) {
					fprintf(stderr, "%s: mix %zu channel %zu frame %zu is %.9g, expected %.9g\n",
						what, mix, ch, i, o->buf[mix][ch][i], want);
					fail();
				}
			}
		}
	}
}

static void check_silent_output(const struct output *o, const char *what)
{
	check_output(o, 0, 0, 0.0f, 0.0f, 0.0f, 0.0f, what);
}

static void queue_action(obs_sceneitem_t *item, bool visible, uint64_t ts)
{
	struct item_action action = {.visible = visible, .timestamp = ts};
	pthread_mutex_lock(&item->actions_mutex);
	da_push_back(item->audio_actions, &action);
	pthread_mutex_unlock(&item->actions_mutex);
}

static size_t queued_actions(obs_sceneitem_t *item)
{
	pthread_mutex_lock(&item->actions_mutex);
	size_t n = item->audio_actions.num;
	pthread_mutex_unlock(&item->actions_mutex);
	return n;
}

/* obs_scene_add() of a source with audio leaves the item hidden with a
 * queued show at the time of the call, for the audio thread to apply; there
 * is none here, so the item is shown at once. */
static obs_sceneitem_t *add_shown(obs_scene_t *scene, obs_source_t *source)
{
	obs_sceneitem_t *item = obs_scene_add(scene, source);
	assert_non_null(item);
	pthread_mutex_lock(&item->actions_mutex);
	assert_int_equal(item->audio_actions.num, 1);
	assert_true(item->audio_actions.array[0].visible);
	da_resize(item->audio_actions, 0);
	pthread_mutex_unlock(&item->actions_mutex);
	assert_false(os_atomic_load_bool(&item->visible));
	os_atomic_set_bool(&item->visible, true);
	return item;
}

static obs_scene_t *new_scene(const char *name)
{
	obs_scene_t *scene = obs_scene_create_private(name);
	assert_non_null(scene);
	return scene;
}

/* ------------------------------------------------------------------------ */
/* Cases                                                                     */

static void pending_scene_is_silent_and_runs_actions(void **state)
{
	(void)state;
	obs_scene_t *scene = new_scene("pending");
	struct child *a = child_create("pending a", 0.5f, T0);
	struct child *b = child_create("pending b", 0.25f, T0);
	obs_sceneitem_t *ia = add_shown(scene, a->source);
	obs_sceneitem_t *ib = add_shown(scene, b->source);
	a->source->audio_pending = true;
	b->source->audio_pending = true;

	/* a hide then a show on a, a hide on b, all far in the future */
	queue_action(ia, false, T0 + 1000 * MS);
	queue_action(ia, true, T0 + 2000 * MS);
	queue_action(ib, false, T0 + 3000 * MS);

	struct output *o = output_create();
	uint64_t ts = 12345;
	assert_false(render(scene, &ts, o, 0x3f));
	assert_int_equal(ts, 12345);
	check_silent_output(o, "pending scene");
	assert_int_equal(queued_actions(ia), 0);
	assert_int_equal(queued_actions(ib), 0);
	assert_true(os_atomic_load_bool(&ia->visible));
	assert_false(os_atomic_load_bool(&ib->visible));

	/* the hidden b alone with its audio in: still silent */
	obs_sceneitem_remove(ia);
	b->source->audio_pending = false;
	ts = 12345;
	assert_false(render(scene, &ts, o, 0x3f));
	assert_int_equal(ts, 12345);
	check_silent_output(o, "hidden item alone");

	bfree(o);
	obs_scene_release(scene);
	child_destroy(a);
	child_destroy(b);
	drain();
}

static void item_mixes_into_selected_mixers(void **state)
{
	(void)state;
	obs_scene_t *scene = new_scene("mixers");
	struct child *a = child_create("mixers a", 0.5f, T0);
	add_shown(scene, a->source);

	const uint32_t mixers = (1u << 0) | (1u << 2) | (1u << 5);
	struct output *o = output_create();
	uint64_t ts = 0;
	assert_true(render(scene, &ts, o, mixers));
	assert_int_equal(ts, T0);
	check_output(o, mixers, 0, 0.5f, 0.5f, 1.0f, 1.0f, "one item");

	/* a second tick adds onto what the output holds */
	assert_true(render(scene, &ts, o, mixers));
	check_output(o, mixers, 0, 1.0f, 1.0f, 2.0f, 2.0f, "one item, two ticks");

	bfree(o);
	obs_scene_release(scene);
	child_destroy(a);
	drain();
}

static void earliest_timestamp_and_late_starts(void **state)
{
	(void)state;
	obs_scene_t *scene = new_scene("earliest");
	/* listed latest first: the earliest is not the first item */
	struct child *late = child_create("earliest late", 0.25f, T0 + 10 * MS);
	struct child *early = child_create("earliest early", 0.5f, T0);
	struct child *past = child_create("earliest past", 2.0f, T0 + 30 * MS);
	add_shown(scene, late->source);
	add_shown(scene, past->source);
	add_shown(scene, early->source);

	struct output *o = output_create();
	uint64_t ts = 0;
	assert_true(render(scene, &ts, o, 1));
	assert_int_equal(ts, T0);
	/* early from frame 0, late from frame 480, past (1440) never */
	check_output(o, 1, 480, 0.5f, 0.75f, 1.0f, 2.0f, "earliest");

	bfree(o);
	obs_scene_release(scene);
	child_destroy(late);
	child_destroy(early);
	child_destroy(past);
	drain();
}

static void hidden_items_and_transitions(void **state)
{
	(void)state;
	obs_scene_t *scene = new_scene("transitions");
	struct child *shown = child_create("shown", 0.5f, T0);
	struct child *show_tr = child_create("show transition", 0.125f, T0);
	struct child *hidden = child_create("hidden", 4.0f, T0 - 5 * MS);
	struct child *hiding = child_create("hiding", 8.0f, T0);
	struct child *hide_tr = child_create("hide transition", 0.25f, T0 + 10 * MS);

	obs_sceneitem_t *i_shown = add_shown(scene, shown->source);
	obs_sceneitem_t *i_hidden = add_shown(scene, hidden->source);
	obs_sceneitem_t *i_hiding = add_shown(scene, hiding->source);
	obs_sceneitem_set_transition(i_shown, true, show_tr->source);
	obs_sceneitem_set_transition(i_hiding, false, hide_tr->source);
	os_atomic_set_bool(&i_hidden->visible, false);
	os_atomic_set_bool(&i_hiding->visible, false);

	/* no transition running: shown's source only; the hidden items neither
	 * count (hidden's earlier timestamp is not the tick's) nor mix */
	struct output *o = output_create();
	uint64_t ts = 0;
	assert_true(render(scene, &ts, o, 1));
	assert_int_equal(ts, T0);
	check_output(o, 1, 0, 0.5f, 0.5f, 1.0f, 1.0f, "no transition running");
	bfree(o);

	/* the show transition runs: heard instead of shown's source */
	os_atomic_set_bool(&show_tr->source->transitioning_audio, true);
	o = output_create();
	assert_true(render(scene, &ts, o, 1));
	assert_int_equal(ts, T0);
	check_output(o, 1, 0, 0.125f, 0.125f, 1.0f, 1.0f, "show transition running");
	bfree(o);
	os_atomic_set_bool(&show_tr->source->transitioning_audio, false);

	/* the hide transition runs (its video side): hiding is heard through it,
	 * from its own frame */
	os_atomic_set_bool(&hide_tr->source->transitioning_video, true);
	o = output_create();
	assert_true(render(scene, &ts, o, 1));
	assert_int_equal(ts, T0);
	check_output(o, 1, 480, 0.5f, 0.75f, 1.0f, 2.0f, "hide transition running");
	bfree(o);

	/* with shown hidden too, the hide transition alone sets the tick */
	os_atomic_set_bool(&i_shown->visible, false);
	o = output_create();
	assert_true(render(scene, &ts, o, 1));
	assert_int_equal(ts, T0 + 10 * MS);
	check_output(o, 1, 0, 0.25f, 0.25f, 1.0f, 1.0f, "hide transition alone");
	bfree(o);

	obs_scene_release(scene);
	child_destroy(shown);
	child_destroy(show_tr);
	child_destroy(hidden);
	child_destroy(hiding);
	child_destroy(hide_tr);
	drain();
}

static void duplicated_audio_counts_but_is_not_added(void **state)
{
	(void)state;
	obs_scene_t *scene = new_scene("duplicated");
	struct child *dup = child_create("duplicated", 0.5f, T0);
	struct child *other = child_create("other", 0.25f, T0 + 10 * MS);
	add_shown(scene, dup->source);
	add_shown(scene, other->source);
	dup->source->audio_is_duplicated = true;

	struct output *o = output_create();
	uint64_t ts = 0;
	assert_true(render(scene, &ts, o, 1));
	assert_int_equal(ts, T0);
	check_output(o, 1, 480, 0.0f, 0.25f, 0.0f, 1.0f, "duplicated");

	dup->source->audio_is_duplicated = false;
	bfree(o);
	obs_scene_release(scene);
	child_destroy(dup);
	child_destroy(other);
	drain();
}

static void queued_hide_falls_on_its_frame(void **state)
{
	(void)state;
	obs_scene_t *scene = new_scene("ramp");
	struct child *a = child_create("ramp a", 0.5f, T0);
	struct child *b = child_create("ramp b", 0.25f, T0);
	obs_sceneitem_t *ia = add_shown(scene, a->source);
	add_shown(scene, b->source);
	queue_action(ia, false, T0 + 10 * MS);

	struct output *o = output_create();
	uint64_t ts = 0;
	assert_true(render(scene, &ts, o, 1));
	assert_int_equal(ts, T0);
	check_output(o, 1, 480, 0.75f, 0.25f, 2.0f, 1.0f, "queued hide");
	assert_int_equal(queued_actions(ia), 0);
	assert_false(os_atomic_load_bool(&ia->visible));

	/* the next tick: a is hidden */
	bfree(o);
	o = output_create();
	assert_true(render(scene, &ts, o, 1));
	check_output(o, 1, 0, 0.25f, 0.25f, 1.0f, 1.0f, "after the hide");

	bfree(o);
	obs_scene_release(scene);
	child_destroy(a);
	child_destroy(b);
	drain();
}

#define MANY 70

static void more_than_one_batch(void **state)
{
	(void)state;
	obs_scene_t *scene = new_scene("many");
	/* the first 64 items start on frame 480; the last 6, past the first
	 * batch, set the tick's timestamp */
	struct child *a = child_create("many a", 0.0625f, T0 + 10 * MS);
	struct child *b = child_create("many b", 0.125f, T0);
	for (int i = 0; i < MANY; i++)
		add_shown(scene, i < 64 ? a->source : b->source);

	struct output *o = output_create();
	uint64_t ts = 0;
	assert_true(render(scene, &ts, o, 1));
	assert_int_equal(ts, T0);
	check_output(o, 1, 480, 0.75f, 4.75f, 6.0f, 70.0f, "70 items");

	bfree(o);
	obs_scene_release(scene);
	child_destroy(a);
	child_destroy(b);
	drain();
}

struct render_thread {
	obs_scene_t *scene;
	struct output *o;
	uint64_t ts;
	volatile bool done;
	bool ret;
};

static void *render_thread(void *data)
{
	struct render_thread *rt = data;
	rt->ret = render(rt->scene, &rt->ts, rt->o, 1);
	os_atomic_set_bool(&rt->done, true);
	return NULL;
}

static void holds_the_audio_lock(void **state)
{
	(void)state;
	obs_scene_t *scene = new_scene("lock");
	struct child *a = child_create("lock a", 0.5f, T0);
	add_shown(scene, a->source);

	struct render_thread rt = {.scene = scene, .o = output_create()};
	pthread_t thread;
	pthread_mutex_lock(&scene->audio_mutex);
	assert_int_equal(pthread_create(&thread, NULL, render_thread, &rt), 0);
	os_sleep_ms(200);
	const bool done_while_locked = os_atomic_load_bool(&rt.done);
	pthread_mutex_unlock(&scene->audio_mutex);
	pthread_join(thread, NULL);
	assert_false(done_while_locked);
	assert_true(rt.ret);
	assert_int_equal(rt.ts, T0);
	check_output(rt.o, 1, 0, 0.5f, 0.5f, 1.0f, 1.0f, "after the lock");

	/* the lock is free after the render */
	assert_int_equal(pthread_mutex_trylock(&scene->audio_mutex), 0);
	pthread_mutex_unlock(&scene->audio_mutex);

	bfree(rt.o);
	obs_scene_release(scene);
	child_destroy(a);
	drain();
}

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
	};
	obs_register_source(&input);
	return 0;
}

static int case_teardown(void **state)
{
	(void)state;
	for (size_t slot = 0; slot < MAX_LIVE; slot++)
		child_destroy(live[slot]);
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
		cmocka_unit_test_teardown(pending_scene_is_silent_and_runs_actions, case_teardown),
		cmocka_unit_test_teardown(item_mixes_into_selected_mixers, case_teardown),
		cmocka_unit_test_teardown(earliest_timestamp_and_late_starts, case_teardown),
		cmocka_unit_test_teardown(hidden_items_and_transitions, case_teardown),
		cmocka_unit_test_teardown(duplicated_audio_counts_but_is_not_added, case_teardown),
		cmocka_unit_test_teardown(queued_hide_falls_on_its_frame, case_teardown),
		cmocka_unit_test_teardown(more_than_one_batch, case_teardown),
		cmocka_unit_test_teardown(holds_the_audio_lock, case_teardown),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
