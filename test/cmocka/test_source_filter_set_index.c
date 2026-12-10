/* Characterization of obs_source_filter_set_index(), the absolute-position
 * filter move behind the filters dialog's drag and obs-websocket's
 * SetSourceFilterIndex helper.
 *
 * What it pins, on test-owned struct obs_source values (no core needed):
 *
 *   - NULL: a NULL source logs "obs_source_filter_set_index: Null 'source'
 *     parameter", a NULL filter "... Null 'filter' parameter", once each at
 *     LOG_DEBUG; the source is checked first. Nothing of the source is read
 *     (its list is NULL here), written or signalled.
 *   - A filter that is not in the source's list: nothing is moved,
 *     retargeted or signalled, whatever the index, and filter_mutex is free
 *     afterwards.
 *   - A listed filter moves to the absolute index given, moving the filters
 *     between its old and its new position one slot toward the old one,
 *     whether the index is above or below its own.
 *   - After the move every filter's filter_target is rewritten: the next
 *     filter in the list, the last one the source. A move onto the filter's
 *     own index still retargets and signals.
 *   - Only after a find, "reorder_filters" is signalled once on the source's
 *     own signal handler (no global signal), after filter_mutex is released,
 *     with the source as calldata "source".
 *   - Nothing else of the source or of any filter is written, and a
 *     non-NULL call logs nothing. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

static unsigned log_count;
static int log_level;
static char log_message[128];
#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	log_count++;
	log_level = level;
	vsnprintf(log_message, sizeof(log_message), format, args);
}

static log_handler_t saved_handler;
static void *saved_param;

static void capture_start(void)
{
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(capture_log, NULL);
	log_count = 0;
	log_level = -1;
	log_message[0] = '\0';
}

static void capture_stop(void)
{
	base_set_log_handler(saved_handler, saved_param);
}

#define FILTERS 6

/* A parent, its filters and one filter that is not in its list, every byte
 * noise-filled except the fields the call may read. The mutex is a plain
 * one, so a trylock from the signal handler tells whether it is held. */
struct fixture {
	struct obs_source parent;
	struct obs_source filters[FILTERS];
	struct obs_source outsider;
	obs_source_t *list[FILTERS];
	size_t count;
	struct obs_source parent_before;
	struct obs_source filters_before[FILTERS];
	struct obs_source outsider_before;

	/* What the "reorder_filters" handler saw. */
	size_t signals;
	void *signal_source;
	bool signal_unlocked;
	obs_source_t *signal_list[FILTERS];
};

static void reorder_filters(void *param, calldata_t *data)
{
	struct fixture *f = param;
	f->signals++;
	f->signal_source = calldata_ptr(data, "source");
	int locked = pthread_mutex_trylock(&f->parent.filter_mutex);
	if (locked == 0)
		pthread_mutex_unlock(&f->parent.filter_mutex);
	f->signal_unlocked = locked == 0;
	memcpy(f->signal_list, f->list, sizeof(f->list));
}

static void fixture_init(struct fixture *f, unsigned char fill, size_t count)
{
	memset(f, fill, sizeof(*f));
	assert_int_equal(pthread_mutex_init(&f->parent.filter_mutex, NULL), 0);
	f->parent.context.signals = signal_handler_create();
	assert_non_null(f->parent.context.signals);
	assert_true(signal_handler_add(f->parent.context.signals, "void reorder_filters(ptr source)"));
	signal_handler_connect(f->parent.context.signals, "reorder_filters", reorder_filters, f);
	for (size_t i = 0; i < FILTERS; i++)
		f->list[i] = &f->filters[i];
	f->count = count;
	f->parent.filters.array = f->list;
	f->parent.filters.num = count;
	f->parent.filters.capacity = FILTERS;
	f->signals = 0;
	f->signal_source = NULL;
	f->signal_unlocked = false;
	memcpy(&f->parent_before, &f->parent, sizeof(f->parent));
	memcpy(f->filters_before, f->filters, sizeof(f->filters));
	memcpy(&f->outsider_before, &f->outsider, sizeof(f->outsider));
}

static void fixture_free(struct fixture *f)
{
	signal_handler_destroy(f->parent.context.signals);
	assert_int_equal(pthread_mutex_destroy(&f->parent.filter_mutex), 0);
}

static void assert_bytes_equal_except(const void *before, const void *after, size_t size, size_t at, size_t len)
{
	const unsigned char *b = before;
	const unsigned char *a = after;
	assert_memory_equal(b, a, at);
	assert_memory_equal(b + at + len, a + at + len, size - at - len);
}

/* The parent's bytes outside its mutex are as they were, and so is every
 * filter's, except filter_target when retargeted is true. */
static void assert_unwritten(struct fixture *f, bool retargeted)
{
	assert_bytes_equal_except(&f->parent_before, &f->parent, sizeof(f->parent),
				  offsetof(struct obs_source, filter_mutex), sizeof(f->parent.filter_mutex));
	for (size_t i = 0; i < FILTERS; i++) {
		if (retargeted && i < f->count)
			assert_bytes_equal_except(&f->filters_before[i], &f->filters[i], sizeof(f->filters[i]),
						  offsetof(struct obs_source, filter_target),
						  sizeof(f->filters[i].filter_target));
		else
			assert_memory_equal(&f->filters_before[i], &f->filters[i], sizeof(f->filters[i]));
	}
	assert_memory_equal(&f->outsider_before, &f->outsider, sizeof(f->outsider));
}

static void assert_unlocked(struct fixture *f)
{
	assert_int_equal(pthread_mutex_trylock(&f->parent.filter_mutex), 0);
	pthread_mutex_unlock(&f->parent.filter_mutex);
}

/* Every listed filter targets the next one, the last one the parent. */
static void assert_retargeted(struct fixture *f)
{
	for (size_t i = 0; i < f->count; i++) {
		obs_source_t *expected = i + 1 == f->count ? &f->parent : f->list[i + 1];
		assert_ptr_equal(f->list[i]->filter_target, expected);
	}
}

/* The list holds filters[order[i]] at position i. */
static void assert_order(struct fixture *f, const size_t *order)
{
	for (size_t i = 0; i < f->count; i++)
		assert_ptr_equal(f->list[i], &f->filters[order[i]]);
	for (size_t i = f->count; i < FILTERS; i++)
		assert_ptr_equal(f->list[i], &f->filters[i]);
}

/* Where the filter at idx ends after moving to index (the model of
 * darray_move_item()): the filters between one slot closer to idx. */
static void model_move(size_t count, size_t idx, size_t index, size_t *order)
{
	for (size_t i = 0; i < count; i++)
		order[i] = i;
	if (idx == index)
		return;
	if (index > idx)
		for (size_t i = idx; i < index; i++)
			order[i] = i + 1;
	else
		for (size_t i = idx; i > index; i--)
			order[i] = i - 1;
	order[index] = idx;
}

static void null_arguments_log_once_and_do_nothing(void **state)
{
	(void)state;
	static struct fixture f;
	fixture_init(&f, 0x5a, 3);
	/* Reading the list would crash. */
	f.parent.filters.array = NULL;
	memcpy(&f.parent_before, &f.parent, sizeof(f.parent));

	capture_start();
	obs_source_filter_set_index(NULL, &f.filters[0], 0);
	capture_stop();
	assert_int_equal(log_count, 1);
	assert_int_equal(log_level, LOG_DEBUG);
	assert_string_equal(log_message, "obs_source_filter_set_index: Null 'source' parameter");

	/* The source is checked first. */
	capture_start();
	obs_source_filter_set_index(NULL, NULL, 2);
	capture_stop();
	assert_int_equal(log_count, 1);
	assert_string_equal(log_message, "obs_source_filter_set_index: Null 'source' parameter");

	capture_start();
	obs_source_filter_set_index(&f.parent, NULL, 2);
	capture_stop();
	assert_int_equal(log_count, 1);
	assert_int_equal(log_level, LOG_DEBUG);
	assert_string_equal(log_message, "obs_source_filter_set_index: Null 'filter' parameter");

	assert_int_equal(f.signals, 0);
	assert_unwritten(&f, false);
	assert_unlocked(&f);
	f.parent.filters.array = f.list;
	fixture_free(&f);
}

static void unlisted_filter_moves_nothing(void **state)
{
	(void)state;
	static const unsigned char fills[] = {0x00, 0xff, 0x5a};
	static struct fixture f;
	const size_t identity[FILTERS] = {0, 1, 2, 3, 4, 5};

	capture_start();
	for (size_t fill = 0; fill < sizeof(fills); fill++) {
		for (size_t count = 0; count <= FILTERS; count++) {
			for (size_t index = 0; index < count; index++) {
				fixture_init(&f, fills[fill], count);
				obs_source_filter_set_index(&f.parent, &f.outsider, index);
				assert_int_equal(f.signals, 0);
				assert_order(&f, identity);
				assert_unwritten(&f, false);
				assert_unlocked(&f);
				fixture_free(&f);
			}
		}
	}
	capture_stop();
	assert_int_equal(log_count, 0);
}

/* The filter at idx moves to index, the list ends as model_move says and
 * every filter is retargeted, one signal sent. */
static void check_move(unsigned char fill, size_t count, size_t idx, size_t index)
{
	static struct fixture f;
	size_t order[FILTERS];

	fixture_init(&f, fill, count);
	capture_start();
	obs_source_filter_set_index(&f.parent, &f.filters[idx], index);
	capture_stop();
	assert_int_equal(log_count, 0);
	model_move(count, idx, index, order);
	assert_order(&f, order);
	assert_retargeted(&f);
	assert_unwritten(&f, true);
	assert_int_equal(f.signals, 1);
	assert_ptr_equal(f.signal_source, &f.parent);
	assert_true(f.signal_unlocked);
	/* The list was already moved when the signal ran. */
	assert_memory_equal(f.signal_list, f.list, sizeof(f.list));
	assert_unlocked(&f);
	fixture_free(&f);
}

static void every_listed_filter_moves_to_every_position(void **state)
{
	(void)state;
	for (size_t count = 1; count <= FILTERS; count++)
		for (size_t idx = 0; idx < count; idx++)
			for (size_t index = 0; index < count; index++)
				check_move((unsigned char)(count * 37u + idx), count, idx, index);
}

static void a_move_onto_its_own_index_still_retargets_and_signals(void **state)
{
	(void)state;
	for (size_t count = 1; count <= FILTERS; count++)
		for (size_t idx = 0; idx < count; idx++)
			check_move(0x5a, count, idx, idx);
}

/* The last filter moves to the front and the first to the back, the ends
 * both directions of the move can reach. */
static void the_ends_move(void **state)
{
	(void)state;
	check_move(0x00, 4, 3, 0);
	check_move(0x00, 4, 0, 3);
	check_move(0xff, FILTERS, FILTERS - 1, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_arguments_log_once_and_do_nothing),
		cmocka_unit_test(unlisted_filter_moves_nothing),
		cmocka_unit_test(every_listed_filter_moves_to_every_position),
		cmocka_unit_test(a_move_onto_its_own_index_still_retargets_and_signals),
		cmocka_unit_test(the_ends_move),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
