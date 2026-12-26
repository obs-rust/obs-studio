/* A source and its canvas let go of each other on two threads.
 *
 * #7742: a scene renamed after it left its canvas's name table was put back in
 *        the table, or crashed the rename. A rename also changed the table
 *        without the canvas's lock.
 * #7743: a scene's size was read through the weak canvas reference that
 *        obs_source_remove() had just freed.
 * #7744: a source destroyed after the last reference of its canvas, but before
 *        the canvas emptied its list, stayed in the list and was read there
 *        after it was freed.
 * #7763: a scene's size read took a strong canvas reference. When another
 *        thread released the others meanwhile, the read destroyed the canvas
 *        under the locks its caller held: a deadlock, or in insert_group a
 *        stack overflow (#7925).
 * #7980: a group that left its canvas was taken out of the canvas's scenes with
 *        the canvas's lock held, so a scene's lock was taken inside it. Code
 *        that runs with a scene locked takes the two the other way round.
 *
 * For #7742, #7744 and #7980 a libobs signal is emitted at the bad moment, so its
 * handler puts the two steps in order: no sleeps and no repetition. #7743 has
 * no such point. Its case runs the two threads against each other many times:
 * it fails under AddressSanitizer or ThreadSanitizer, not in a plain build.
 * rename_while_the_list_changes also runs two threads many times. The #7763
 * cases do so too, but fail in a plain build: they note which thread destroys
 * the canvas.
 *
 * The original C has all five bugs (they are fixed in the Rust code only), so
 * these cases skip against libobs-c-reference. OBS_TEST_C_REFERENCE_BUGS=1 runs
 * them there too, to show them. Public API only. obs_startup() needs a display
 * on Linux; without one the cases skip. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE /* dladdr() */
#endif
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/bmem.h>
#include <util/threading.h>

static bool obs_up;
static bool c_reference;

/* Tier 2 runs the C reference from its own directory with LD_LIBRARY_PATH. */
static bool loaded_c_reference(void)
{
	Dl_info info;
	if (!dladdr((void *)obs_startup, &info) || !info.dli_fname)
		return false;
	return strstr(info.dli_fname, "obs-c-reference") != NULL;
}

static void require_fixed_libobs(void)
{
	if (!obs_up)
		skip();
	if (c_reference && !getenv("OBS_TEST_C_REFERENCE_BUGS")) {
		fprintf(stderr, "skipped: the C reference has this bug\n");
		skip();
	}
}

static void on_thread(void *(*run)(void *), void *param)
{
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, run, param), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
}

static pthread_barrier_t round_edge;

static bool canvas_has(obs_canvas_t *canvas, const char *name)
{
	obs_source_t *source = obs_canvas_get_source_by_name(canvas, name);
	obs_source_release(source);
	return source != NULL;
}

/* ------------------------------------------------------------------------- */
/* #7742 */

static int renames;

static void *rename_thread(void *source)
{
	obs_source_set_name(source, "renamed");
	return NULL;
}

static void rename_on_remove(void *param, calldata_t *cd)
{
	(void)param;
	on_thread(rename_thread, calldata_ptr(cd, "source"));
}

static void count_rename(void *param, calldata_t *cd)
{
	(void)param;
	(void)cd;
	renames++;
}

static void rename_while_leaving(bool others)
{
	require_fixed_libobs();
	obs_canvas_t *canvas = obs_canvas_create_private("rename canvas", NULL, PROGRAM);
	assert_non_null(canvas);
	obs_scene_t *other = others ? obs_canvas_scene_create(canvas, "other") : NULL;
	obs_scene_t *scene = obs_canvas_scene_create(canvas, "scene");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);
	obs_weak_source_t *weak = obs_source_get_weak_source(source);

	signal_handler_t *signals = obs_canvas_get_signal_handler(canvas);
	signal_handler_connect(signals, "source_remove", rename_on_remove, NULL);
	signal_handler_connect(signals, "source_rename", count_rename, NULL);
	renames = 0;
	obs_source_remove(source);
	signal_handler_disconnect(signals, "source_remove", rename_on_remove, NULL);

	/* As a rename after the removal: nothing happens. */
	assert_int_equal(renames, 0);
	assert_string_equal(obs_source_get_name(source), "scene");
	assert_false(canvas_has(canvas, "scene"));
	assert_false(canvas_has(canvas, "renamed"));
	assert_int_equal(canvas_has(canvas, "other"), others);
	obs_source_set_name(source, "renamed later");
	assert_string_equal(obs_source_get_name(source), "scene");

	/* The table still works, and the scene is not held by it. */
	obs_scene_t *next = obs_canvas_scene_create(canvas, "scene");
	assert_string_equal(obs_source_get_name(obs_scene_get_source(next)), "scene");
	obs_source_set_name(obs_scene_get_source(next), "next");
	assert_int_equal(renames, 1);
	assert_true(canvas_has(canvas, "next"));

	obs_scene_release(scene);
	obs_wait_for_destroy_queue();
	assert_true(obs_weak_source_expired(weak));
	obs_weak_source_release(weak);

	obs_scene_release(next);
	obs_scene_release(other);
	obs_canvas_release(canvas);
	obs_wait_for_destroy_queue();
}

static void rename_while_leaving_the_last_place(void **state)
{
	(void)state;
	rename_while_leaving(false);
}

static void rename_while_leaving_other_scenes(void **state)
{
	(void)state;
	rename_while_leaving(true);
}

/* Two threads change one canvas's name table: one renames a scene, the other
 * adds and removes scenes. Both must hold the canvas's lock. */
#define TABLE_ROUNDS 20000

static void *rename_many(void *source)
{
	pthread_barrier_wait(&round_edge);
	for (int i = 0; i < TABLE_ROUNDS; i++)
		obs_source_set_name(source, i % 2 ? "odd" : "even");
	return NULL;
}

static void rename_while_the_list_changes(void **state)
{
	(void)state;
	require_fixed_libobs();
	obs_canvas_t *canvas = obs_canvas_create_private("table canvas", NULL, PROGRAM);
	obs_scene_t *scene = obs_canvas_scene_create(canvas, "renamed scene");
	pthread_barrier_init(&round_edge, NULL, 2);
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, rename_many, obs_scene_get_source(scene)), 0);
	pthread_barrier_wait(&round_edge);
	for (int i = 0; i < TABLE_ROUNDS / 10; i++) {
		obs_scene_t *other = obs_canvas_scene_create(canvas, "comes and goes");
		assert_true(canvas_has(canvas, "comes and goes"));
		obs_source_remove(obs_scene_get_source(other));
		obs_scene_release(other);
		assert_false(canvas_has(canvas, "comes and goes"));
	}
	assert_int_equal(pthread_join(thread, NULL), 0);
	pthread_barrier_destroy(&round_edge);
	assert_true(canvas_has(canvas, "odd"));
	assert_false(canvas_has(canvas, "even"));
	obs_scene_release(scene);
	obs_canvas_release(canvas);
	obs_wait_for_destroy_queue();
}

/* The same mistake with another second step: the source_remove handler removes
 * or moves the scene again. Only one of the two may drop the canvas's
 * reference on it. */
static obs_canvas_t *move_to;

static void *move_thread(void *source)
{
	obs_canvas_move_scene(obs_scene_from_source(source), move_to);
	return NULL;
}

static void move_on_remove(void *param, calldata_t *cd)
{
	(void)param;
	on_thread(move_thread, calldata_ptr(cd, "source"));
}

static void move_while_leaving(void **state)
{
	(void)state;
	require_fixed_libobs();
	obs_canvas_t *from = obs_canvas_create_private("move from", NULL, PROGRAM);
	move_to = obs_canvas_create_private("move to", NULL, PROGRAM);
	obs_scene_t *scene = obs_canvas_scene_create(from, "moved");
	obs_source_t *source = obs_scene_get_source(scene);
	obs_weak_source_t *weak = obs_source_get_weak_source(source);

	signal_handler_t *signals = obs_canvas_get_signal_handler(from);
	signal_handler_connect(signals, "source_remove", move_on_remove, NULL);
	obs_source_remove(source);
	signal_handler_disconnect(signals, "source_remove", move_on_remove, NULL);

	assert_false(canvas_has(from, "moved"));
	assert_true(canvas_has(move_to, "moved"));
	obs_canvas_t *canvas = obs_source_get_canvas(source);
	assert_ptr_equal(canvas, move_to);
	obs_canvas_release(canvas);

	/* The new canvas's reference is the only one left. */
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();
	assert_false(obs_weak_source_expired(weak));
	obs_canvas_release(from);
	obs_canvas_release(move_to);
	obs_wait_for_destroy_queue();
	assert_true(obs_weak_source_expired(weak));
	obs_weak_source_release(weak);
}

/* ------------------------------------------------------------------------- */
/* #7743 */

#define SIZE_ROUNDS 3000

static obs_scene_t *sized;

static void *read_sizes(void *param)
{
	(void)param;
	for (int i = 0; i < SIZE_ROUNDS; i++) {
		pthread_barrier_wait(&round_edge);
		obs_source_t *source = obs_scene_get_source(sized);
		for (int j = 0; j < 100; j++) {
			obs_source_get_width(source);
			obs_source_get_height(source);
			obs_canvas_release(obs_source_get_canvas(source));
		}
		pthread_barrier_wait(&round_edge);
	}
	return NULL;
}

static void size_while_leaving(void **state)
{
	(void)state;
	require_fixed_libobs();
	pthread_barrier_init(&round_edge, NULL, 2);
	pthread_t reader;
	assert_int_equal(pthread_create(&reader, NULL, read_sizes, NULL), 0);
	long before = bnum_allocs();

	for (int i = 0; i < SIZE_ROUNDS; i++) {
		/* The scene keeps the last weak reference on its canvas. */
		obs_canvas_t *canvas = obs_canvas_create_private("size canvas", NULL, DEVICE);
		sized = obs_canvas_scene_create(canvas, "sized");
		obs_canvas_release(canvas);
		pthread_barrier_wait(&round_edge);
		obs_source_remove(obs_scene_get_source(sized));
		pthread_barrier_wait(&round_edge);
		obs_scene_release(sized);
	}

	assert_int_equal(pthread_join(reader, NULL), 0);
	pthread_barrier_destroy(&round_edge);
	obs_wait_for_destroy_queue();
	/* Every reader gave its reference back. */
	assert_true(bnum_allocs() - before < SIZE_ROUNDS / 2);
}

/* ------------------------------------------------------------------------- */
/* #7744 */

static void *release_scene_thread(void *scene)
{
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();
	return NULL;
}

static void release_on_destroy(void *param, calldata_t *cd)
{
	(void)cd;
	on_thread(release_scene_thread, param);
}

static void destroy_with_canvas(bool others)
{
	require_fixed_libobs();
	/* A DEVICE canvas holds no reference on its scenes. */
	obs_canvas_t *canvas = obs_canvas_create_private("destroy canvas", NULL, DEVICE);
	obs_scene_t *first = others ? obs_canvas_scene_create(canvas, "first") : NULL;
	obs_scene_t *scene = obs_canvas_scene_create(canvas, "scene");
	obs_scene_t *last = others ? obs_canvas_scene_create(canvas, "last") : NULL;
	obs_weak_source_t *weak = obs_source_get_weak_source(obs_scene_get_source(scene));

	signal_handler_connect(obs_canvas_get_signal_handler(canvas), "destroy", release_on_destroy, scene);
	obs_canvas_release(canvas);

	assert_true(obs_weak_source_expired(weak));
	obs_weak_source_release(weak);
	/* The scenes that outlive the canvas can still be destroyed. */
	obs_scene_release(first);
	obs_scene_release(last);
	obs_wait_for_destroy_queue();
}

static void source_destroyed_with_its_canvas(void **state)
{
	(void)state;
	destroy_with_canvas(false);
}

static void source_destroyed_between_others(void **state)
{
	(void)state;
	destroy_with_canvas(true);
}

/* A scene removed or moved in the same window leaves the list as well, and the
 * reference a PROGRAM canvas has on it is dropped once. */
static void *remove_scene_thread(void *scene)
{
	obs_source_remove(obs_scene_get_source(scene));
	return NULL;
}

static void remove_on_destroy(void *param, calldata_t *cd)
{
	(void)cd;
	on_thread(remove_scene_thread, param);
}

static void *move_scene_thread(void *scene)
{
	obs_canvas_move_scene(scene, move_to);
	return NULL;
}

static void move_on_destroy(void *param, calldata_t *cd)
{
	(void)cd;
	on_thread(move_scene_thread, param);
}

static void scene_leaves_dying_canvas(void **state)
{
	(void)state;
	require_fixed_libobs();
	const uint32_t flags[] = {PROGRAM, DEVICE};
	for (size_t i = 0; i < OBS_COUNTOF(flags); i++) {
		obs_canvas_t *canvas = obs_canvas_create_private("leave canvas", NULL, flags[i]);
		move_to = obs_canvas_create_private("leave to", NULL, flags[i]);
		obs_scene_t *stays = obs_canvas_scene_create(canvas, "stays");
		obs_scene_t *removed = obs_canvas_scene_create(canvas, "removed");
		obs_scene_t *moved = obs_canvas_scene_create(canvas, "moved");
		obs_weak_source_t *weak[] = {
			obs_source_get_weak_source(obs_scene_get_source(stays)),
			obs_source_get_weak_source(obs_scene_get_source(removed)),
			obs_source_get_weak_source(obs_scene_get_source(moved)),
		};

		signal_handler_t *signals = obs_canvas_get_signal_handler(canvas);
		signal_handler_connect(signals, "destroy", remove_on_destroy, removed);
		signal_handler_connect(signals, "destroy", move_on_destroy, moved);
		obs_canvas_release(canvas);

		assert_true(canvas_has(move_to, "moved"));
		obs_scene_release(stays);
		obs_scene_release(removed);
		obs_wait_for_destroy_queue();
		assert_true(obs_weak_source_expired(weak[0]));
		assert_true(obs_weak_source_expired(weak[1]));
		assert_false(obs_weak_source_expired(weak[2]));
		obs_scene_release(moved);
		obs_canvas_release(move_to);
		obs_wait_for_destroy_queue();
		assert_true(obs_weak_source_expired(weak[2]));
		for (size_t j = 0; j < OBS_COUNTOF(weak); j++)
			obs_weak_source_release(weak[j]);
	}
}

/* ------------------------------------------------------------------------- */
/* #7763 */

#define LAST_ROUNDS 500
#define GROUP_ITEMS 32
#define GROUP_ROUNDS 100

static pthread_t size_reader;
static int destroyed_by_reader;
static volatile long canvas_gone;

static void note_destroyer(void *param, calldata_t *cd)
{
	(void)param;
	(void)cd;
	if (pthread_equal(pthread_self(), size_reader))
		destroyed_by_reader++;
	os_atomic_set_long(&canvas_gone, 1);
}

static obs_canvas_t *noted_canvas(uint32_t flags)
{
	obs_canvas_t *canvas = obs_canvas_create_private("last canvas", NULL, flags);
	signal_handler_connect(obs_canvas_get_signal_handler(canvas), "destroy", note_destroyer, NULL);
	os_atomic_set_long(&canvas_gone, 0);
	return canvas;
}

/* Runs with the scene locked. The destroy is on its way, so this ends. */
static void read_until_gone(void *param, obs_scene_t *scene)
{
	(void)param;
	pthread_barrier_wait(&round_edge);
	while (!os_atomic_load_long(&canvas_gone))
		obs_source_get_width(obs_scene_get_source(scene));
}

static void *read_locked(void *scene)
{
	obs_scene_atomic_update(scene, read_until_gone, NULL);
	return NULL;
}

static void size_read_is_never_the_last_owner(void **state)
{
	(void)state;
	require_fixed_libobs();
	destroyed_by_reader = 0;
	pthread_barrier_init(&round_edge, NULL, 2);
	for (int i = 0; i < LAST_ROUNDS; i++) {
		obs_canvas_t *canvas = noted_canvas(DEVICE);
		obs_scene_t *scene = obs_canvas_scene_create(canvas, "last scene");
		assert_int_equal(pthread_create(&size_reader, NULL, read_locked, scene), 0);
		pthread_barrier_wait(&round_edge);
		obs_canvas_release(canvas);
		assert_int_equal(pthread_join(size_reader, NULL), 0);
		assert_int_equal(obs_source_get_width(obs_scene_get_source(scene)), 0);
		obs_scene_release(scene);
	}
	pthread_barrier_destroy(&round_edge);
	obs_wait_for_destroy_queue();
	assert_int_equal(destroyed_by_reader, 0);
}

/* insert_group reads the size for each item, with both scenes locked. The
 * first "item_transform" lets the other thread release the canvas. */
static bool transform_seen;

static void on_transform(void *param, calldata_t *cd)
{
	(void)param;
	(void)cd;
	if (pthread_equal(pthread_self(), size_reader) && !transform_seen) {
		transform_seen = true;
		pthread_barrier_wait(&round_edge);
	}
}

static obs_sceneitem_t *grouped[GROUP_ITEMS];

static void *insert_group_thread(void *scene)
{
	void *group = obs_scene_insert_group(scene, "last group", grouped, GROUP_ITEMS);
	if (!transform_seen)
		pthread_barrier_wait(&round_edge); /* no signal came: do not hang */
	return group;
}

static void insert_group_while_the_canvas_goes(bool active)
{
	require_fixed_libobs();
	destroyed_by_reader = 0;
	pthread_barrier_init(&round_edge, NULL, 2);
	for (int i = 0; i < GROUP_ROUNDS; i++) {
		obs_canvas_t *canvas = noted_canvas(active ? PROGRAM : DEVICE);
		obs_scene_t *scene = obs_canvas_scene_create(canvas, "grouped scene");
		for (size_t j = 0; j < GROUP_ITEMS; j++) {
			obs_scene_t *inner = obs_scene_create_private("grouped item");
			grouped[j] = obs_scene_add(scene, obs_scene_get_source(inner));
			assert_non_null(grouped[j]);
			obs_scene_release(inner);
		}
		if (active)
			obs_canvas_set_channel(canvas, 0, obs_scene_get_source(scene));
		signal_handler_t *signals = obs_source_get_signal_handler(obs_scene_get_source(scene));
		signal_handler_connect(signals, "item_transform", on_transform, NULL);

		transform_seen = false;
		void *group = NULL;
		assert_int_equal(pthread_create(&size_reader, NULL, insert_group_thread, scene), 0);
		pthread_barrier_wait(&round_edge);
		obs_canvas_release(canvas);
		assert_int_equal(pthread_join(size_reader, &group), 0);
		assert_int_equal(os_atomic_load_long(&canvas_gone), 1);
		assert_non_null(group);
		assert_ptr_equal(obs_sceneitem_get_scene(group), scene);
		signal_handler_disconnect(signals, "item_transform", on_transform, NULL);
		obs_scene_release(scene);
	}
	pthread_barrier_destroy(&round_edge);
	obs_wait_for_destroy_queue();
	assert_int_equal(destroyed_by_reader, 0);
}

static void insert_group_is_never_the_last_owner(void **state)
{
	(void)state;
	insert_group_while_the_canvas_goes(false);
}

/* The destroy also deactivates the scene, so it walks the scene's sources. */
static void insert_group_in_an_active_scene(void **state)
{
	(void)state;
	insert_group_while_the_canvas_goes(true);
}

/* ------------------------------------------------------------------------- */
/* #7980 */

#define LOOKUP_LIMIT_MS 5000

struct leaving_group {
	obs_canvas_t *canvas;
	obs_source_t *group;
	obs_canvas_t *move_to;
	os_event_t *looked_up;
	pthread_t lookup;
	obs_scene_t *late;
	/* What the handler saw; it runs inside libobs, so it does not assert. */
	int calls;
	bool started;
	bool lookup_waited;
	bool added_again;
};

/* Any use of the canvas's list: it takes the canvas's lock. */
static void *lookup_thread(void *param)
{
	struct leaving_group *leaving = param;
	obs_source_release(obs_canvas_get_source_by_name(leaving->canvas, "no such scene"));
	os_event_signal(leaving->looked_up);
	return NULL;
}

/* The first scene is locked and has just lost the group. Another thread that
 * needs the canvas's list must get it now: it could hold the next scene's lock,
 * which this thread takes next. Nothing deadlocks here, the wait only ends. */
static void on_group_item_remove(void *param, calldata_t *cd)
{
	(void)cd;
	struct leaving_group *leaving = param;
	if (leaving->calls++)
		return;
	leaving->started = pthread_create(&leaving->lookup, NULL, lookup_thread, leaving) == 0;
	leaving->lookup_waited = os_event_timedwait(leaving->looked_up, LOOKUP_LIMIT_MS) != 0;

	/* A scene that joins the canvas now is not walked any more. */
	leaving->late = obs_canvas_scene_create(leaving->canvas, "late scene");
	if (!leaving->move_to)
		leaving->added_again = obs_scene_add(leaving->late, leaving->group) != NULL;
}

static bool count_item(obs_scene_t *scene, obs_sceneitem_t *item, void *count)
{
	(void)scene;
	(void)item;
	(*(int *)count)++;
	return true;
}

static int items_in(obs_scene_t *scene)
{
	int count = 0;
	obs_scene_enum_items(scene, count_item, &count);
	return count;
}

static void group_leaves_its_canvas(bool move)
{
	require_fixed_libobs();
	struct leaving_group leaving = {0};
	assert_int_equal(os_event_init(&leaving.looked_up, OS_EVENT_TYPE_MANUAL), 0);
	leaving.canvas = obs_canvas_create_private("group canvas", NULL, PROGRAM);
	leaving.move_to = move ? obs_canvas_create_private("group canvas 2", NULL, PROGRAM) : NULL;

	/* The group is in two scenes of three. */
	static const char *const names[] = {"scene 1", "scene 2", "scene 3"};
	obs_scene_t *scenes[OBS_COUNTOF(names)];
	for (size_t i = 0; i < OBS_COUNTOF(names); i++) {
		scenes[i] = obs_canvas_scene_create(leaving.canvas, names[i]);
		signal_handler_connect(obs_source_get_signal_handler(obs_scene_get_source(scenes[i])), "item_remove",
				       on_group_item_remove, &leaving);
	}
	obs_sceneitem_t *item = obs_scene_add_group(scenes[0], "group");
	assert_non_null(item);
	leaving.group = obs_source_get_ref(obs_sceneitem_get_source(item));
	assert_true(canvas_has(leaving.canvas, "group"));
	assert_non_null(obs_scene_add(scenes[2], leaving.group));

	if (move) {
		/* Moves the groups of a scene with it, out of the other scenes. */
		obs_canvas_move_scene(scenes[1], leaving.move_to);
		assert_int_equal(leaving.calls, 0);
		obs_canvas_move_scene(scenes[0], leaving.move_to);
	} else {
		obs_source_remove(leaving.group);
	}
	assert_true(leaving.started);
	assert_int_equal(pthread_join(leaving.lookup, NULL), 0);
	assert_false(leaving.lookup_waited);

	assert_false(canvas_has(leaving.canvas, "group"));
	assert_int_equal(leaving.calls, move ? 1 : 2);
	assert_int_equal(items_in(scenes[0]), move ? 1 : 0);
	assert_int_equal(items_in(scenes[1]), 0);
	assert_int_equal(items_in(scenes[2]), 0);
	assert_non_null(leaving.late);
	assert_false(leaving.added_again);
	assert_int_equal(items_in(leaving.late), 0);

	/* Every reference taken on the way was given back. */
	obs_weak_source_t *weak[OBS_COUNTOF(scenes) + 1];
	for (size_t i = 0; i < OBS_COUNTOF(scenes); i++) {
		weak[i] = obs_source_get_weak_source(obs_scene_get_source(scenes[i]));
		obs_scene_release(scenes[i]);
	}
	weak[OBS_COUNTOF(scenes)] = obs_source_get_weak_source(leaving.group);
	obs_source_release(leaving.group);
	obs_scene_release(leaving.late);
	obs_canvas_release(leaving.canvas);
	obs_canvas_release(leaving.move_to);
	obs_wait_for_destroy_queue();
	for (size_t i = 0; i < OBS_COUNTOF(weak); i++) {
		assert_true(obs_weak_source_expired(weak[i]));
		obs_weak_source_release(weak[i]);
	}
	os_event_destroy(leaving.looked_up);
}

static void removed_group_leaves_the_list_unlocked(void **state)
{
	(void)state;
	group_leaves_its_canvas(false);
}

static void moved_group_leaves_the_list_unlocked(void **state)
{
	(void)state;
	group_leaves_its_canvas(true);
}

static int group_setup(void **state)
{
	(void)state;
	c_reference = loaded_c_reference();
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up)
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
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
		cmocka_unit_test(rename_while_leaving_other_scenes),
		cmocka_unit_test(rename_while_leaving_the_last_place),
		cmocka_unit_test(rename_while_the_list_changes),
		cmocka_unit_test(move_while_leaving),
		cmocka_unit_test(size_while_leaving),
		cmocka_unit_test(source_destroyed_with_its_canvas),
		cmocka_unit_test(source_destroyed_between_others),
		cmocka_unit_test(scene_leaves_dying_canvas),
		cmocka_unit_test(size_read_is_never_the_last_owner),
		cmocka_unit_test(insert_group_is_never_the_last_owner),
		cmocka_unit_test(insert_group_in_an_active_scene),
		cmocka_unit_test(removed_group_leaves_the_list_unlocked),
		cmocka_unit_test(moved_group_leaves_the_list_unlocked),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
