/* The core's list of sources, used by several threads at once and changed by
 * the callbacks that walk it (#7702).
 *
 * One thread creates sources of one name and drops their last reference, while
 * others look sources up by name and by UUID, enumerate and save them. What a
 * lookup gives must be alive: another reference to it can be taken. Before
 * #6486 a lookup could hand out a source that was being destroyed.
 *
 * The callback cases have no video thread, so nothing else holds a reference.
 * Not here, because the original C reads a freed source: a callback that
 * destroys the next source, and a save filter that drops the last reference of
 * the source it is asked about. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/threading.h>

#define ROUNDS 2000
#define SOURCES 4
#define NAME "shared"
#define SOURCE_ID "source_registry_test_source"

static void quiet_log(int lvl, const char *msg, va_list args, void *p)
{
	(void)lvl;
	(void)msg;
	(void)args;
	(void)p;
}

static const char *type_name(void *unused)
{
	(void)unused;
	return "source registry test source";
}

static void *type_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void type_destroy(void *data)
{
	(void)data;
}

static const struct obs_source_info source_info = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.get_name = type_name,
	.create = type_create,
	.destroy = type_destroy,
};

struct race {
	pthread_mutex_t mutex;
	char uuid[UUID_STR_LENGTH + 1];
	volatile bool done;
	volatile long bad;
	volatile long by_name;
	volatile long by_uuid;
};

static void found(struct race *race, obs_source_t *source, volatile long *count)
{
	if (!source)
		return;
	obs_source_t *again = obs_source_get_ref(source);
	if (!again || strcmp(obs_source_get_id(source), SOURCE_ID) != 0)
		os_atomic_inc_long(&race->bad);
	obs_source_release(again);
	obs_source_release(source);
	os_atomic_inc_long(count);
}

static void *look_by_name(void *param)
{
	struct race *race = param;

	while (!os_atomic_load_bool(&race->done))
		found(race, obs_get_source_by_name(NAME), &race->by_name);
	return NULL;
}

static void *look_by_uuid(void *param)
{
	struct race *race = param;
	char uuid[UUID_STR_LENGTH + 1];

	while (!os_atomic_load_bool(&race->done)) {
		pthread_mutex_lock(&race->mutex);
		memcpy(uuid, race->uuid, sizeof(uuid));
		pthread_mutex_unlock(&race->mutex);
		found(race, obs_get_source_by_uuid(uuid), &race->by_uuid);
	}
	return NULL;
}

static bool check_id(void *param, obs_source_t *source)
{
	struct race *race = param;

	if (strcmp(obs_source_get_id(source), SOURCE_ID) != 0)
		os_atomic_inc_long(&race->bad);
	return true;
}

static void *walk(void *param)
{
	struct race *race = param;

	while (!os_atomic_load_bool(&race->done)) {
		obs_enum_sources(check_id, race);
		obs_enum_all_sources(check_id, race);
		obs_data_array_release(obs_save_sources_filtered(check_id, race));
	}
	return NULL;
}

static obs_source_t *publish(struct race *race)
{
	obs_source_t *source = obs_source_create(SOURCE_ID, NAME, NULL, NULL);
	if (source) {
		pthread_mutex_lock(&race->mutex);
		snprintf(race->uuid, sizeof(race->uuid), "%s", obs_source_get_uuid(source));
		pthread_mutex_unlock(&race->mutex);
	}
	return source;
}

static void sources_are_alive_when_found(void **state)
{
	(void)state;
	struct race race = {0};
	void *(*const run[])(void *) = {look_by_name, look_by_uuid, walk};
	pthread_t threads[3];

	assert_int_equal(pthread_mutex_init(&race.mutex, NULL), 0);
	for (size_t i = 0; i < 3; i++)
		assert_int_equal(pthread_create(&threads[i], NULL, run[i], &race), 0);

	for (int round = 0; round < ROUNDS; round++) {
		obs_source_t *source = publish(&race);
		if (!source)
			os_atomic_inc_long(&race.bad);
		obs_source_release(source);
	}

	/* At least one hit each, whatever the scheduler did above. */
	obs_wait_for_destroy_queue();
	obs_source_t *last = publish(&race);
	while (last && (!os_atomic_load_long(&race.by_name) || !os_atomic_load_long(&race.by_uuid)))
		os_sleep_ms(1);
	os_atomic_set_bool(&race.done, true);
	for (size_t i = 0; i < 3; i++)
		pthread_join(threads[i], NULL);

	assert_non_null(last);
	assert_int_equal(race.bad, 0);
	obs_source_release(last);
	obs_wait_for_destroy_queue();
	assert_null(obs_get_source_by_name(NAME));
	assert_null(obs_get_source_by_uuid(race.uuid));
	pthread_mutex_destroy(&race.mutex);
}

struct script {
	obs_source_t *sources[SOURCES + 1];
	size_t visits;
	size_t act_on;
	bool release;
	bool create;
	bool rename;
};

static bool act(void *param, obs_source_t *source)
{
	struct script *s = param;
	size_t visit = s->visits++;

	assert_true(visit <= SOURCES);
	assert_ptr_equal(source, s->sources[visit]);
	if (s->release && visit < SOURCES) {
		s->sources[visit] = NULL;
		obs_source_release(source);
	}
	if (s->create && visit == s->act_on)
		s->sources[SOURCES] = obs_source_create(SOURCE_ID, "new", NULL, NULL);
	if (s->rename && visit == s->act_on) {
		/* Itself, one before it and one after it. */
		obs_source_set_name(s->sources[visit - 1], "renamed before");
		obs_source_set_name(s->sources[visit], "renamed");
		obs_source_set_name(s->sources[visit + 1], "renamed after");
	}
	return true;
}

static void populate(struct script *s)
{
	for (size_t i = 0; i < SOURCES; i++) {
		char name[16];
		snprintf(name, sizeof(name), "source %u", (unsigned)i);
		s->sources[i] = obs_source_create(SOURCE_ID, name, NULL, NULL);
		assert_non_null(s->sources[i]);
	}
}

static void clear(struct script *s)
{
	for (size_t i = 0; i <= SOURCES; i++)
		obs_source_release(s->sources[i]);
	obs_wait_for_destroy_queue();
	*s = (struct script){0};
}

static bool never(void *param, obs_source_t *source)
{
	(void)param;
	(void)source;
	fprintf(stderr, "a source is still listed\n");
	fail();
	return false;
}

static void a_callback_destroys_the_source_it_gets(void **state)
{
	(void)state;
	struct script s = {.release = true};

	populate(&s);
	obs_enum_all_sources(act, &s);
	assert_int_equal(s.visits, SOURCES);
	obs_wait_for_destroy_queue();
	obs_enum_all_sources(never, NULL);
}

static void a_callback_creates_a_source(void **state)
{
	(void)state;
	/* The first source's callback, then the last one's. obs_enum_sources()
	 * finds the next source after the callback, obs_enum_all_sources()
	 * before it. */
	for (size_t last = 0; last < 2; last++) {
		size_t act_on = last ? SOURCES - 1 : 0;
		struct script s = {.create = true, .act_on = act_on};

		populate(&s);
		obs_enum_sources(act, &s);
		assert_int_equal(s.visits, SOURCES + 1);
		clear(&s);

		s = (struct script){.create = true, .act_on = act_on};
		populate(&s);
		obs_enum_all_sources(act, &s);
		assert_int_equal(s.visits, last ? SOURCES : SOURCES + 1);
		clear(&s);
	}
}

static void a_save_filter_renames_and_creates(void **state)
{
	(void)state;
	static const char *const names[] = {"source 0", "renamed", "renamed after", "source 3", "new"};
	struct script s = {.create = true, .rename = true, .act_on = 1};

	populate(&s);
	obs_data_array_t *saved = obs_save_sources_filtered(act, &s);
	assert_int_equal(s.visits, SOURCES + 1);
	assert_int_equal(obs_data_array_count(saved), SOURCES + 1);
	for (size_t i = 0; i <= SOURCES; i++) {
		obs_data_t *item = obs_data_array_item(saved, i);
		assert_string_equal(obs_data_get_string(item, "name"), names[i]);
		assert_string_equal(obs_data_get_string(item, "uuid"), obs_source_get_uuid(s.sources[i]));
		obs_data_release(item);
	}
	obs_data_array_release(saved);

	/* A rename moves the key of the lookup, not the place in the save. */
	assert_null(obs_get_source_by_name("source 0"));
	obs_source_t *renamed = obs_get_source_by_name("renamed before");
	assert_ptr_equal(renamed, s.sources[0]);
	obs_source_release(renamed);
	saved = obs_save_sources();
	for (size_t i = 0; i <= SOURCES; i++) {
		obs_data_t *item = obs_data_array_item(saved, i);
		obs_data_t *alone = obs_save_source(s.sources[i]);
		assert_string_equal(obs_data_get_json(item), obs_data_get_json(alone));
		obs_data_release(alone);
		obs_data_release(item);
	}
	obs_data_array_release(saved);
	clear(&s);
}

/* obs_enum_sources() calls back with the list unlocked (#8020): while the
 * callback of the first source runs, another thread does `work`. */
struct meanwhile {
	obs_source_t *sources[SOURCES + 1];
	obs_source_t *seen[SOURCES + 2];
	size_t visits;
	size_t stop_after;
	bool release;
	bool rename;
	void (*work)(struct meanwhile *m);
	pthread_t thread;
	os_event_t *done;
	bool finished;
	char uuid[UUID_STR_LENGTH + 1];
	bool uuid_kept;
	bool uuid_new;
};

static void *run_work(void *param)
{
	struct meanwhile *m = param;
	m->work(m);
	os_event_signal(m->done);
	return NULL;
}

static bool visit_meanwhile(void *param, obs_source_t *source)
{
	struct meanwhile *m = param;

	if (m->visits < SOURCES + 2)
		m->seen[m->visits] = source;
	m->visits++;

	if (m->work && m->visits == 1) {
		const char *uuid = obs_source_get_uuid(source);
		snprintf(m->uuid, sizeof(m->uuid), "%s", uuid);
		if (pthread_create(&m->thread, NULL, run_work, m) == 0) {
			/* The bound only turns a deadlock into a failure. */
			m->finished = os_event_timedwait(m->done, 5000) == 0;
			m->uuid_kept = m->finished && strcmp(uuid, m->uuid) == 0;
		}
	}
	if (m->release) {
		/* The walk has the last reference now. */
		m->sources[m->visits - 1] = NULL;
		obs_source_release(source);
	}
	if (m->rename && m->visits == 2) {
		obs_source_set_name(m->sources[0], "renamed before");
		obs_source_set_name(m->sources[1], "renamed");
		obs_source_set_name(m->sources[2], "renamed after");
	}
	return m->visits != m->stop_after;
}

/* Cleans up before the caller checks, so that a failure stays in its case. */
static void walk_meanwhile(struct meanwhile *m)
{
	struct script s = {0};

	populate(&s);
	memcpy(m->sources, s.sources, sizeof(m->sources));
	assert_int_equal(os_event_init(&m->done, OS_EVENT_TYPE_MANUAL), 0);
	obs_enum_sources(visit_meanwhile, m);
	if (m->work) {
		pthread_join(m->thread, NULL);
		m->uuid_new = strcmp(obs_source_get_uuid(m->sources[0]), m->uuid) != 0;
	}
	os_event_destroy(m->done);

	for (size_t i = 0; i <= SOURCES; i++)
		obs_source_release(m->sources[i]);
	obs_wait_for_destroy_queue();
	/* The walk gave every reference back. */
	obs_enum_all_sources(never, NULL);
	assert_true(!m->work || m->finished);
}

static void find_and_add(struct meanwhile *m)
{
	obs_source_t *found = obs_get_source_by_name("source 3");
	if (found == m->sources[3])
		m->sources[SOURCES] = obs_source_create(SOURCE_ID, "new", NULL, NULL);
	obs_source_release(found);
}

static void another_thread_adds_a_source_during_a_callback(void **state)
{
	(void)state;
	struct meanwhile m = {.work = find_and_add};

	walk_meanwhile(&m);
	assert_non_null(m.sources[SOURCES]);
	assert_int_equal(m.visits, SOURCES + 1);
	assert_memory_equal(m.seen, m.sources, sizeof(m.sources));
}

static void remove_the_third(struct meanwhile *m)
{
	obs_source_release(m->sources[2]);
	m->sources[2] = NULL;
}

static void another_thread_removes_a_source_before_its_turn(void **state)
{
	(void)state;
	struct meanwhile m = {.work = remove_the_third};

	walk_meanwhile(&m);
	assert_int_equal(m.visits, SOURCES - 1);
	assert_ptr_equal(m.seen[0], m.sources[0]);
	assert_ptr_equal(m.seen[1], m.sources[1]);
	assert_ptr_equal(m.seen[2], m.sources[3]);
}

static void reset_uuids(struct meanwhile *m)
{
	(void)m;
	obs_reset_source_uuids();
}

static void a_uuid_stays_readable_during_a_reset(void **state)
{
	(void)state;
	struct meanwhile m = {.work = reset_uuids};

	walk_meanwhile(&m);
	assert_true(m.uuid_kept);
	assert_true(m.uuid_new);
	assert_int_equal(m.visits, SOURCES);
	assert_memory_equal(m.seen, m.sources, SOURCES * sizeof(m.seen[0]));
}

static void a_false_answer_ends_the_walk(void **state)
{
	(void)state;
	struct meanwhile m = {.stop_after = 2};

	walk_meanwhile(&m);
	assert_int_equal(m.visits, 2);
}

static void a_callback_renames_sources(void **state)
{
	(void)state;
	struct meanwhile m = {.rename = true};

	walk_meanwhile(&m);
	assert_int_equal(m.visits, SOURCES);
	assert_memory_equal(m.seen, m.sources, SOURCES * sizeof(m.seen[0]));
}

static void a_callback_gives_up_the_source_it_gets(void **state)
{
	(void)state;
	struct meanwhile m = {.release = true};

	walk_meanwhile(&m);
	assert_int_equal(m.visits, SOURCES);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&source_info);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(sources_are_alive_when_found),
		cmocka_unit_test(a_callback_destroys_the_source_it_gets),
		cmocka_unit_test(a_callback_creates_a_source),
		cmocka_unit_test(a_save_filter_renames_and_creates),
		cmocka_unit_test(another_thread_adds_a_source_during_a_callback),
		cmocka_unit_test(another_thread_removes_a_source_before_its_turn),
		cmocka_unit_test(a_uuid_stays_readable_during_a_reset),
		cmocka_unit_test(a_false_answer_ends_the_walk),
		cmocka_unit_test(a_callback_renames_sources),
		cmocka_unit_test(a_callback_gives_up_the_source_it_gets),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
