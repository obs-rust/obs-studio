/* The by-name scene and transition lookups on a source without a name
 * (#6964), through the real libobs ABI.
 *
 * A private source created without a name keeps a NULL context.name
 * (obs_context_name_dup() returns NULL for a private context without a
 * name). obs_scene_add() attaches such a source, and obs->data.sources lists
 * private transitions. obs_scene_find_source(),
 * obs_scene_find_source_recursive() and obs_get_transition_by_name() compared
 * every name with strcmp() and read address 0 once they reached it.
 *
 * What it pins:
 *
 *   - Scene lookups, on stack fixtures with the real private layouts (no
 *     core): an unnamed item never matches, in the scene or in a group, and
 *     the walk goes on past it to a later match. A name no item has returns
 *     NULL. obs_scene_get_group() already skipped it.
 *   - The transition lookup, on a started core: an unnamed private transition
 *     never matches, a named one listed after it is found with one strong
 *     reference, and a name nobody has returns NULL. obs_startup() needs a
 *     display on Linux, so that case skips without one (run under
 *     xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "obs-scene.h"

/* obs_get_transition_by_name() is deprecated but still exported; its
 * behavior is pinned like every other export. */
#if defined(_MSC_VER)
#pragma warning(disable : 4996)
#else
#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
#endif

#define TRANSITION_ID "lookup_unnamed_source_transition"

/* ------------------------------------------------------------------------- */
/* scene lookups */

/* Top: unnamed -> group -> "same" -> unnamed group. Group: unnamed ->
 * "inner". The unnamed group has a scene of its own holding "hidden". */
struct scene_fixture {
	struct obs_scene scenes[3];
	struct obs_scene_item items[7];
	struct obs_source sources[7];
};

static void scene_fixture_init(struct scene_fixture *f)
{
	static char *const names[] = {NULL, "group", "same", NULL, NULL, "inner", "hidden"};
	memset(f, 0, sizeof(*f));
	for (size_t i = 0; i < 3; i++) {
		assert_int_equal(pthread_mutex_init(&f->scenes[i].video_mutex, NULL), 0);
		assert_int_equal(pthread_mutex_init(&f->scenes[i].audio_mutex, NULL), 0);
	}
	for (size_t i = 0; i < 7; i++) {
		f->items[i].source = &f->sources[i];
		f->items[i].id = (int64_t)i + 1;
		f->sources[i].context.name = names[i];
	}
	f->scenes[0].first_item = &f->items[0];
	f->items[0].next = &f->items[1];
	f->items[1].next = &f->items[2];
	f->items[2].next = &f->items[3];
	f->items[1].is_group = true;
	f->sources[1].context.data = &f->scenes[1];
	f->scenes[1].first_item = &f->items[4];
	f->items[4].next = &f->items[5];
	f->items[3].is_group = true;
	f->sources[3].context.data = &f->scenes[2];
	f->scenes[2].first_item = &f->items[6];
}

static void scene_fixture_free(struct scene_fixture *f)
{
	for (size_t i = 0; i < 3; i++) {
		assert_int_equal(pthread_mutex_destroy(&f->scenes[i].video_mutex), 0);
		assert_int_equal(pthread_mutex_destroy(&f->scenes[i].audio_mutex), 0);
	}
}

static void scene_lookups_pass_an_unnamed_item(void **state)
{
	(void)state;
	static struct scene_fixture f;
	scene_fixture_init(&f);

	/* The unnamed first item is passed on the way to every match. */
	assert_ptr_equal(obs_scene_find_source(&f.scenes[0], "group"), &f.items[1]);
	assert_ptr_equal(obs_scene_find_source(&f.scenes[0], "same"), &f.items[2]);
	assert_null(obs_scene_find_source(&f.scenes[0], "missing"));
	assert_null(obs_scene_find_source(&f.scenes[0], ""));
	assert_null(obs_scene_find_source(&f.scenes[0], "inner"));

	/* The group's unnamed first child too, and the unnamed group after it. */
	assert_ptr_equal(obs_scene_find_source_recursive(&f.scenes[0], "same"), &f.items[2]);
	assert_ptr_equal(obs_scene_find_source_recursive(&f.scenes[0], "inner"), &f.items[5]);
	assert_ptr_equal(obs_scene_find_source_recursive(&f.scenes[0], "hidden"), &f.items[6]);
	assert_null(obs_scene_find_source_recursive(&f.scenes[0], "missing"));
	assert_null(obs_scene_find_source_recursive(&f.scenes[0], ""));

	/* Unchanged: the group lookup already skipped an unnamed group. */
	assert_ptr_equal(obs_scene_get_group(&f.scenes[0], "group"), &f.items[1]);
	assert_null(obs_scene_get_group(&f.scenes[0], "missing"));

	/* An unnamed item alone. */
	f.scenes[0].first_item = &f.items[0];
	f.items[0].next = NULL;
	assert_null(obs_scene_find_source(&f.scenes[0], "same"));
	assert_null(obs_scene_find_source_recursive(&f.scenes[0], "same"));

	scene_fixture_free(&f);
}

/* ------------------------------------------------------------------------- */
/* transition lookup */

static const char *transition_name(void *type_data)
{
	(void)type_data;
	return "lookup unnamed source transition";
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

/* A transition is always composite, and obs_register_source() refuses a
 * composite source without audio_render. */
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

/* The strong-reference count behind a source's weak control. */
static long refs_of(obs_source_t *source)
{
	struct obs_weak_source *weak = (struct obs_weak_source *)source->context.control;
	assert_non_null(weak);
	return os_atomic_load_long(&weak->ref.refs);
}

static void transition_lookup_passes_an_unnamed_transition(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?), skipping\n");
		skip();
	}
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

	/* Created first, so the walk reaches it before the named one. */
	obs_source_t *unnamed = obs_source_create_private(TRANSITION_ID, NULL, NULL);
	assert_non_null(unnamed);
	assert_null(unnamed->context.name);
	/* Registered: a source of an unknown id is not a transition, and the
	 * lookup would never reach its name. */
	assert_int_equal(unnamed->info.type, OBS_SOURCE_TYPE_TRANSITION);
	assert_null(obs_get_transition_by_name("missing"));
	assert_null(obs_get_transition_by_name(""));

	obs_source_t *named = obs_source_create_private(TRANSITION_ID, "named", NULL);
	assert_non_null(named);
	const long unnamed_refs = refs_of(unnamed);
	const long named_refs = refs_of(named);

	obs_source_t *found = obs_get_transition_by_name("named");
	assert_ptr_equal(found, named);
	assert_int_equal(refs_of(named), named_refs + 1);
	assert_int_equal(refs_of(unnamed), unnamed_refs);
	obs_source_release(found);
	assert_null(obs_get_transition_by_name("missing"));
	assert_int_equal(refs_of(unnamed), unnamed_refs);
	assert_int_equal(refs_of(named), named_refs);

	obs_source_release(named);
	obs_source_release(unnamed);
	obs_wait_for_destroy_queue();
	obs_shutdown();
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(scene_lookups_pass_an_unnamed_item),
		cmocka_unit_test(transition_lookup_passes_an_unnamed_transition),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
