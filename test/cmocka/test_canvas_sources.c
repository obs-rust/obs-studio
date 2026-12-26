/* The list of the sources of one canvas (#7702).
 *
 * - A renamed scene keeps its place in obs_canvas_enum_scenes(). The C takes it
 *   out of its table and adds it again, so there it moves to the end, and a
 *   callback that renames its scene ends the walk early. Intentional difference:
 *   the cases check both.
 * - No code of another module runs with the list locked when a name is already
 *   taken: the warning, which goes to the log handler, comes after the unlock.
 * - A scene, or the canvas itself, whose last reference a callback of the walk
 *   gives up is destroyed after the unlock, so it cannot deadlock with a thread
 *   that has the core's sources locked.
 * - Sources and their canvas can be destroyed at the same time.
 *
 * The C has the bugs of the last three groups (they are fixed in the Rust code
 * only), so these cases skip against libobs-c-reference.
 * OBS_TEST_C_REFERENCE_BUGS=1 runs them there too, to show them.
 *
 * A second thread that asks for the list shows whether it is locked. When it is,
 * that thread waits until the time limit, and nothing hangs. Public API only.
 * obs_startup() needs a display on Linux; without one the cases skip. */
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
#include <unistd.h>

#include <obs.h>
#include <util/base.h>
#include <util/threading.h>

#define LIMIT_MS 5000
#define SCENES 3
#define ROUNDS 2000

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

static void require_libobs(void)
{
	if (!obs_up)
		skip();
}

static void require_fixed_libobs(void)
{
	require_libobs();
	if (c_reference && !getenv("OBS_TEST_C_REFERENCE_BUGS")) {
		fprintf(stderr, "skipped: the C reference has this bug\n");
		skip();
	}
}

/* ------------------------------------------------------------------------- */
/* Whether another thread can use the list of a canvas now. */

struct lookup {
	obs_canvas_t *canvas;
	os_event_t *done;
	pthread_t thread;
	bool started;
	bool waited;
};

static void *lookup_thread(void *param)
{
	struct lookup *lookup = param;
	obs_source_release(obs_canvas_get_source_by_name(lookup->canvas, "no such scene"));
	os_event_signal(lookup->done);
	return NULL;
}

/* Runs inside libobs, so it does not assert. */
static void look_up(struct lookup *lookup)
{
	if (lookup->started)
		return;
	lookup->started = pthread_create(&lookup->thread, NULL, lookup_thread, lookup) == 0;
	lookup->waited = os_event_timedwait(lookup->done, LIMIT_MS) != 0;
}

static void lookup_init(struct lookup *lookup, obs_canvas_t *canvas)
{
	memset(lookup, 0, sizeof(*lookup));
	lookup->canvas = canvas;
	assert_int_equal(os_event_init(&lookup->done, OS_EVENT_TYPE_MANUAL), 0);
}

static void assert_list_was_free(struct lookup *lookup)
{
	assert_true(lookup->started);
	assert_int_equal(pthread_join(lookup->thread, NULL), 0);
	os_event_destroy(lookup->done);
	assert_false(lookup->waited);
}

/* ------------------------------------------------------------------------- */
/* A canvas with three scenes, and what a walk over it sees. */

struct walk {
	obs_canvas_t *canvas;
	obs_scene_t *scenes[SCENES];
	/* Called for the first scene of the walk. */
	void (*on_first)(struct walk *walk, obs_source_t *source);
	char seen[128];
	size_t count;
	struct lookup lookup;
	volatile long destroys;
	long destroys_in_callback;
};

static void walk_init(struct walk *walk, uint32_t flags)
{
	static const char *const names[SCENES] = {"a", "b", "c"};
	memset(walk, 0, sizeof(*walk));
	walk->canvas = obs_canvas_create_private("walk canvas", NULL, flags);
	assert_non_null(walk->canvas);
	for (size_t i = 0; i < SCENES; i++) {
		walk->scenes[i] = obs_canvas_scene_create(walk->canvas, names[i]);
		assert_non_null(walk->scenes[i]);
	}
}

static void walk_free(struct walk *walk)
{
	for (size_t i = 0; i < SCENES; i++)
		obs_scene_release(walk->scenes[i]);
	obs_canvas_release(walk->canvas);
	obs_wait_for_destroy_queue();
}

static bool see(void *param, obs_source_t *source)
{
	struct walk *walk = param;
	size_t used = strlen(walk->seen);
	snprintf(walk->seen + used, sizeof(walk->seen) - used, "%s ", obs_source_get_name(source));
	if (walk->count++ == 0 && walk->on_first)
		walk->on_first(walk, source);
	return walk->count < 20;
}

static const char *scenes_of(struct walk *walk)
{
	walk->seen[0] = 0;
	walk->count = 0;
	obs_canvas_enum_scenes(walk->canvas, see, walk);
	return walk->seen;
}

/* ------------------------------------------------------------------------- */
/* Order */

static void a_renamed_scene_keeps_its_place(void **state)
{
	(void)state;
	require_libobs();
	struct walk walk;
	walk_init(&walk, PROGRAM);
	assert_string_equal(scenes_of(&walk), "a b c ");

	obs_source_set_name(obs_scene_get_source(walk.scenes[0]), "z");
	assert_string_equal(scenes_of(&walk), c_reference ? "b c z " : "z b c ");
	obs_source_set_name(obs_scene_get_source(walk.scenes[1]), "y");
	assert_string_equal(scenes_of(&walk), c_reference ? "c z y " : "z y c ");
	walk_free(&walk);
}

static void rename_it(struct walk *walk, obs_source_t *source)
{
	(void)walk;
	obs_source_set_name(source, "renamed");
}

static void a_walk_goes_on_after_a_rename(void **state)
{
	(void)state;
	require_libobs();
	struct walk walk;
	walk_init(&walk, PROGRAM);
	walk.on_first = rename_it;
	assert_string_equal(scenes_of(&walk), c_reference ? "a " : "a b c ");
	walk.on_first = NULL;
	assert_string_equal(scenes_of(&walk), c_reference ? "b c renamed " : "renamed b c ");
	walk_free(&walk);
}

static void remove_first_two(struct walk *walk, obs_source_t *source)
{
	(void)source;
	obs_source_remove(obs_scene_get_source(walk->scenes[0]));
	obs_source_remove(obs_scene_get_source(walk->scenes[1]));
}

/* The test holds a reference on both, so that a walk over their old links reads
 * no freed memory here. */
static void a_walk_does_not_visit_a_removed_neighbour(void **state)
{
	(void)state;
	require_fixed_libobs();
	struct walk walk;
	walk_init(&walk, PROGRAM);
	walk.on_first = remove_first_two;
	assert_string_equal(scenes_of(&walk), "a c ");
	walk_free(&walk);
}

static void add_one(struct walk *walk, obs_source_t *source)
{
	(void)source;
	obs_scene_release(obs_canvas_scene_create(walk->canvas, "new"));
}

static void a_scene_created_during_the_walk_is_visited(void **state)
{
	(void)state;
	require_libobs();
	struct walk walk;
	walk_init(&walk, PROGRAM);
	walk.on_first = add_one;
	assert_string_equal(scenes_of(&walk), "a b c new ");
	walk_free(&walk);
}

/* ------------------------------------------------------------------------- */
/* Between the two halves of a move the scene is in no canvas. */

struct move {
	obs_canvas_t *from;
	obs_canvas_t *to;
	char uuid[64];
	int calls;
	bool in_from;
	bool in_to;
	bool by_uuid;
	bool saved;
	bool saved_canvas;
};

static bool has_scene(obs_canvas_t *canvas, const char *name)
{
	obs_source_t *source = obs_canvas_get_source_by_name(canvas, name);
	obs_source_release(source);
	return source != NULL;
}

static void on_half_moved(void *param, calldata_t *cd)
{
	struct move *move = param;
	obs_source_t *source = calldata_ptr(cd, "source");
	move->calls++;
	move->in_from = has_scene(move->from, "moved");
	move->in_to = has_scene(move->to, "moved");
	obs_source_t *found = obs_get_source_by_uuid(move->uuid);
	move->by_uuid = found == source;
	obs_source_release(found);
	obs_data_t *data = obs_save_source(source);
	move->saved = data && strcmp(obs_data_get_string(data, "name"), "moved") == 0;
	move->saved_canvas = data && obs_data_has_user_value(data, "canvas_uuid");
	obs_data_release(data);
}

static void a_scene_half_moved_is_found_by_uuid_only(void **state)
{
	(void)state;
	require_libobs();
	struct move move = {0};
	move.from = obs_canvas_create_private("move from", NULL, PROGRAM);
	move.to = obs_canvas_create_private("move to", NULL, PROGRAM);
	obs_scene_t *scene = obs_canvas_scene_create(move.from, "moved");
	snprintf(move.uuid, sizeof(move.uuid), "%s", obs_source_get_uuid(obs_scene_get_source(scene)));
	signal_handler_connect(obs_canvas_get_signal_handler(move.from), "source_remove", on_half_moved, &move);
	obs_canvas_move_scene(scene, move.to);

	assert_int_equal(move.calls, 1);
	assert_false(move.in_from);
	assert_false(move.in_to);
	assert_true(move.by_uuid);
	assert_true(move.saved);
	assert_true(move.saved_canvas);
	assert_false(has_scene(move.from, "moved"));
	assert_true(has_scene(move.to, "moved"));

	obs_scene_release(scene);
	obs_canvas_release(move.from);
	obs_canvas_release(move.to);
	obs_wait_for_destroy_queue();
}

/* ------------------------------------------------------------------------- */
/* The warning about a name that is taken */

static log_handler_t old_log;
static void *old_log_param;
static struct lookup *log_lookup;
static obs_canvas_t *log_release;

static void on_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char line[512];
	va_list copy;
	va_copy(copy, args);
	vsnprintf(line, sizeof(line), format, copy);
	va_end(copy);
	if (level == LOG_WARNING && strstr(line, "duplicate name")) {
		if (log_release) {
			obs_canvas_t *canvas = log_release;
			log_release = NULL;
			obs_canvas_release(canvas);
		} else if (log_lookup) {
			look_up(log_lookup);
		}
	}
	old_log(level, format, args, old_log_param);
}

static void watch_log(struct lookup *lookup, obs_canvas_t *release)
{
	log_lookup = lookup;
	log_release = release;
	base_get_log_handler(&old_log, &old_log_param);
	base_set_log_handler(on_log, NULL);
}

static void a_taken_name_is_logged_unlocked(bool rename)
{
	require_fixed_libobs();
	struct walk walk;
	walk_init(&walk, PROGRAM);
	struct lookup lookup;
	lookup_init(&lookup, walk.canvas);
	watch_log(&lookup, NULL);
	obs_scene_t *again = NULL;
	if (rename)
		obs_source_set_name(obs_scene_get_source(walk.scenes[1]), "a");
	else
		again = obs_canvas_scene_create(walk.canvas, "a");
	base_set_log_handler(old_log, old_log_param);
	assert_list_was_free(&lookup);
	assert_string_equal(scenes_of(&walk), rename ? "a a 2 c " : "a b c a 2 ");
	obs_scene_release(again);
	walk_free(&walk);
}

static void an_insert_with_a_taken_name_logs_unlocked(void **state)
{
	(void)state;
	a_taken_name_is_logged_unlocked(false);
}

static void a_rename_to_a_taken_name_logs_unlocked(void **state)
{
	(void)state;
	a_taken_name_is_logged_unlocked(true);
}

/* The log handler gives up the last reference of the canvas. The call that
 * logged still uses the canvas, so the canvas goes when that call is done. */
static void the_log_handler_gives_up_the_canvas(bool rename)
{
	require_fixed_libobs();
	struct walk walk;
	walk_init(&walk, DEVICE);
	obs_weak_canvas_t *weak = obs_canvas_get_weak_canvas(walk.canvas);
	watch_log(NULL, walk.canvas);
	obs_scene_t *again = NULL;
	if (rename)
		obs_source_set_name(obs_scene_get_source(walk.scenes[1]), "a");
	else
		again = obs_canvas_scene_create(walk.canvas, "a");
	base_set_log_handler(old_log, old_log_param);
	walk.canvas = NULL;
	assert_null(log_release);
	assert_null(obs_weak_canvas_get_canvas(weak));
	obs_weak_canvas_release(weak);
	obs_scene_release(again);
	walk_free(&walk);
}

static void an_insert_outlives_the_canvas_references(void **state)
{
	(void)state;
	the_log_handler_gives_up_the_canvas(false);
}

static void a_rename_outlives_the_canvas_references(void **state)
{
	(void)state;
	the_log_handler_gives_up_the_canvas(true);
}

/* ------------------------------------------------------------------------- */
/* The last reference goes in a callback of the walk. */

/* The release that destroys a source takes it out of its canvas at once. The
 * source's own destroy signal comes later, from the destruction thread. */
static void on_scene_leaves(void *param, calldata_t *cd)
{
	(void)cd;
	struct walk *walk = param;
	look_up(&walk->lookup);
}

static void give_up_scene(struct walk *walk, obs_source_t *source)
{
	(void)source;
	obs_scene_release(walk->scenes[0]);
	walk->scenes[0] = NULL;
}

static void a_scene_given_up_in_the_walk_is_destroyed_unlocked(void **state)
{
	(void)state;
	require_fixed_libobs();
	struct walk walk;
	/* A DEVICE canvas holds no reference on its scenes. */
	walk_init(&walk, DEVICE);
	lookup_init(&walk.lookup, walk.canvas);
	signal_handler_t *signals = obs_canvas_get_signal_handler(walk.canvas);
	signal_handler_connect(signals, "source_remove", on_scene_leaves, &walk);
	walk.on_first = give_up_scene;
	assert_string_equal(scenes_of(&walk), "a b c ");
	signal_handler_disconnect(signals, "source_remove", on_scene_leaves, &walk);
	assert_list_was_free(&walk.lookup);
	walk.on_first = NULL;
	assert_string_equal(scenes_of(&walk), "b c ");
	walk_free(&walk);
}

/* The two locks in both orders: another thread has the core's sources locked and
 * asks for the canvas's list, while the walk, whose callback gave a scene up,
 * destroys it. That takes the scene out of the core's sources first, before any
 * signal, so the other thread starts in the callback. Without the fix the walk
 * has the list locked for the destroy, and both wait forever. */
struct opposite {
	struct walk walk; /* first: the callback gets its address */
	os_event_t *core_locked;
	os_event_t *walked;
	pthread_t core_thread;
	bool started;
};

static bool ask_for_the_list(void *param, obs_source_t *source)
{
	struct opposite *opposite = param;
	(void)source;
	os_event_signal(opposite->core_locked);
	obs_source_release(obs_canvas_get_source_by_name(opposite->walk.canvas, "b"));
	return false;
}

static void *walk_the_core(void *param)
{
	obs_enum_all_sources(ask_for_the_list, param);
	return NULL;
}

static void give_up_scene_beside_the_core_walk(struct walk *walk, obs_source_t *source)
{
	struct opposite *opposite = (struct opposite *)walk;
	opposite->started = pthread_create(&opposite->core_thread, NULL, walk_the_core, opposite) == 0;
	if (opposite->started)
		os_event_wait(opposite->core_locked);
	give_up_scene(walk, source);
}

static void *walk_the_canvas(void *param)
{
	struct opposite *opposite = param;
	scenes_of(&opposite->walk);
	os_event_signal(opposite->walked);
	return NULL;
}

static void a_scene_given_up_in_the_walk_does_not_deadlock(void **state)
{
	(void)state;
	require_fixed_libobs();
	/* Static: the threads still use it when they hang. */
	static struct opposite opposite;
	walk_init(&opposite.walk, DEVICE);
	assert_int_equal(os_event_init(&opposite.core_locked, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&opposite.walked, OS_EVENT_TYPE_MANUAL), 0);
	opposite.walk.on_first = give_up_scene_beside_the_core_walk;
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, walk_the_canvas, &opposite), 0);
	if (os_event_timedwait(opposite.walked, LIMIT_MS) != 0) {
		/* obs_shutdown() would wait for the same locks. */
		fprintf(stderr, "[  FAILED  ] deadlock between the canvas's list and the core's sources\n");
		fflush(NULL);
		_exit(1);
	}
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_true(opposite.started);
	assert_int_equal(pthread_join(opposite.core_thread, NULL), 0);
	os_event_destroy(opposite.core_locked);
	os_event_destroy(opposite.walked);
	walk_free(&opposite.walk);
}

static void on_canvas_destroy(void *param, calldata_t *cd)
{
	(void)cd;
	struct walk *walk = param;
	os_atomic_inc_long(&walk->destroys);
}

static void *release_scene_thread(void *scene)
{
	obs_scene_release(scene);
	return NULL;
}

static pthread_t leaver;

/* A scene leaves on another thread while the canvas loses its last reference
 * here. If the canvas died now, with its list locked by this thread, the two
 * threads would wait for each other. */
static void give_up_canvas(struct walk *walk, obs_source_t *source)
{
	(void)source;
	if (pthread_create(&leaver, NULL, release_scene_thread, walk->scenes[2]) == 0)
		walk->scenes[2] = NULL;
	obs_canvas_release(walk->canvas);
	walk->destroys_in_callback = os_atomic_load_long(&walk->destroys);
}

static void a_canvas_given_up_in_the_walk_is_destroyed_after_it(void **state)
{
	(void)state;
	require_fixed_libobs();
	struct walk walk;
	walk_init(&walk, DEVICE);
	signal_handler_connect(obs_canvas_get_signal_handler(walk.canvas), "destroy", on_canvas_destroy, &walk);
	walk.on_first = give_up_canvas;
	scenes_of(&walk);
	walk.canvas = NULL;
	assert_null(walk.scenes[2]);
	assert_int_equal(pthread_join(leaver, NULL), 0);
	assert_int_equal(walk.destroys_in_callback, 0);
	assert_int_equal(os_atomic_load_long(&walk.destroys), 1);
	walk_free(&walk);
}

/* ------------------------------------------------------------------------- */
/* The canvas's destroy waits for the sources that are leaving. */

static obs_canvas_t *handler_release;

static void release_on_remove(void *param, calldata_t *cd)
{
	(void)param;
	(void)cd;
	obs_canvas_t *canvas = handler_release;
	handler_release = NULL;
	obs_canvas_release(canvas);
}

/* The thread that removes a scene is then the one that destroys the canvas. It
 * must not wait for itself. */
static void a_remove_handler_gives_up_the_canvas(void **state)
{
	(void)state;
	require_fixed_libobs();
	const uint32_t flags[] = {PROGRAM, DEVICE};
	for (size_t i = 0; i < OBS_COUNTOF(flags); i++) {
		struct walk walk;
		walk_init(&walk, flags[i]);
		signal_handler_t *signals = obs_canvas_get_signal_handler(walk.canvas);
		signal_handler_connect(signals, "source_remove", release_on_remove, NULL);
		signal_handler_connect(signals, "destroy", on_canvas_destroy, &walk);
		handler_release = walk.canvas;
		walk.canvas = NULL;
		obs_source_remove(obs_scene_get_source(walk.scenes[1]));
		assert_int_equal(os_atomic_load_long(&walk.destroys), 1);
		walk_free(&walk);
	}
}

static void release_scenes_on_destroy(void *param, calldata_t *cd)
{
	(void)cd;
	struct walk *walk = param;
	os_atomic_inc_long(&walk->destroys);
	for (size_t i = 0; i < SCENES; i++) {
		obs_scene_release(walk->scenes[i]);
		walk->scenes[i] = NULL;
	}
}

/* The scenes leave the dying canvas on the thread that destroys it. */
static void a_destroy_handler_gives_up_the_scenes(void **state)
{
	(void)state;
	require_fixed_libobs();
	const uint32_t flags[] = {PROGRAM, DEVICE};
	for (size_t i = 0; i < OBS_COUNTOF(flags); i++) {
		struct walk walk;
		walk_init(&walk, flags[i]);
		signal_handler_connect(obs_canvas_get_signal_handler(walk.canvas), "destroy", release_scenes_on_destroy,
				       &walk);
		obs_canvas_t *canvas = walk.canvas;
		walk.canvas = NULL;
		obs_canvas_release(canvas);
		assert_int_equal(os_atomic_load_long(&walk.destroys), 1);
		walk_free(&walk);
	}
}

static pthread_barrier_t edge;

static void *release_scenes_thread(void *param)
{
	struct walk *walk = param;
	pthread_barrier_wait(&edge);
	for (size_t i = 0; i < SCENES; i++) {
		obs_scene_release(walk->scenes[i]);
		walk->scenes[i] = NULL;
	}
	return NULL;
}

static void scenes_and_their_canvas_go_together(void **state)
{
	(void)state;
	require_fixed_libobs();
	pthread_barrier_init(&edge, NULL, 2);
	for (int i = 0; i < ROUNDS; i++) {
		struct walk walk;
		walk_init(&walk, i % 2 ? DEVICE : PROGRAM);
		pthread_t thread;
		assert_int_equal(pthread_create(&thread, NULL, release_scenes_thread, &walk), 0);
		pthread_barrier_wait(&edge);
		obs_canvas_release(walk.canvas);
		walk.canvas = NULL;
		assert_int_equal(pthread_join(thread, NULL), 0);
		walk_free(&walk);
	}
	pthread_barrier_destroy(&edge);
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
		cmocka_unit_test(a_renamed_scene_keeps_its_place),
		cmocka_unit_test(a_walk_goes_on_after_a_rename),
		cmocka_unit_test(a_walk_does_not_visit_a_removed_neighbour),
		cmocka_unit_test(a_scene_created_during_the_walk_is_visited),
		cmocka_unit_test(a_scene_half_moved_is_found_by_uuid_only),
		cmocka_unit_test(an_insert_with_a_taken_name_logs_unlocked),
		cmocka_unit_test(a_rename_to_a_taken_name_logs_unlocked),
		cmocka_unit_test(a_scene_given_up_in_the_walk_is_destroyed_unlocked),
		cmocka_unit_test(a_remove_handler_gives_up_the_canvas),
		cmocka_unit_test(a_destroy_handler_gives_up_the_scenes),
		cmocka_unit_test(scenes_and_their_canvas_go_together),
		/* Without the fix this one ends the program. */
		cmocka_unit_test(a_scene_given_up_in_the_walk_does_not_deadlock),
		/* Last: without the fix these use the canvas after it is freed. */
		cmocka_unit_test(a_rename_outlives_the_canvas_references),
		cmocka_unit_test(an_insert_outlives_the_canvas_references),
		cmocka_unit_test(a_canvas_given_up_in_the_walk_is_destroyed_after_it),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
