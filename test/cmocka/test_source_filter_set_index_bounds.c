/* obs_source_filter_set_index() with an index at or past the filter count
 * (#6511): the filters dialog's drag hands it (size_t)-1 when the neighbour
 * it reads was removed meanwhile, and scripts and plugins can pass anything.
 * da_move_item() would read and write past the list.
 *
 * What it pins, on test-owned struct obs_source values (no core needed):
 *
 *   - A listed filter asked to move to filters.num, just past it, or to
 *     SIZE_MAX stays where it is: the list, every filter_target and every
 *     other byte of the source and the filters are as they were.
 *   - No "reorder_filters" signal is sent, nothing is logged, and
 *     filter_mutex is free afterwards.
 *   - The slots past filters.num (inside the list's capacity) are not
 *     written either.
 *   - A move inside the list still works on the same source afterwards. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

static unsigned log_count;
static void count_log(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)format;
	(void)args;
	(void)param;
	log_count++;
}

#define FILTERS 5
/* Spare slots past the most filters listed, so a move to num or num + 1
 * that still happens stays inside the array and shows as a wrong order. */
#define SLOTS (FILTERS + 2)

struct fixture {
	struct obs_source parent;
	struct obs_source filters[SLOTS];
	obs_source_t *list[SLOTS];
	struct obs_source parent_before;
	struct obs_source filters_before[SLOTS];
	size_t signals;
};

static void reorder_filters(void *param, calldata_t *data)
{
	(void)data;
	struct fixture *f = param;
	f->signals++;
}

static void fixture_init(struct fixture *f, unsigned char fill, size_t count)
{
	memset(f, fill, sizeof(*f));
	assert_int_equal(pthread_mutex_init(&f->parent.filter_mutex, NULL), 0);
	f->parent.context.signals = signal_handler_create();
	assert_non_null(f->parent.context.signals);
	assert_true(signal_handler_add(f->parent.context.signals, "void reorder_filters(ptr source)"));
	signal_handler_connect(f->parent.context.signals, "reorder_filters", reorder_filters, f);
	for (size_t i = 0; i < SLOTS; i++)
		f->list[i] = &f->filters[i];
	f->parent.filters.array = f->list;
	f->parent.filters.num = count;
	f->parent.filters.capacity = SLOTS;
	f->signals = 0;
	memcpy(&f->parent_before, &f->parent, sizeof(f->parent));
	memcpy(f->filters_before, f->filters, sizeof(f->filters));
}

static void fixture_free(struct fixture *f)
{
	signal_handler_destroy(f->parent.context.signals);
	assert_int_equal(pthread_mutex_destroy(&f->parent.filter_mutex), 0);
}

/* Nothing moved, retargeted, signalled or logged; the lock is free. */
static void assert_untouched(struct fixture *f)
{
	for (size_t i = 0; i < SLOTS; i++)
		assert_ptr_equal(f->list[i], &f->filters[i]);
	assert_int_equal(f->signals, 0);
	assert_int_equal(log_count, 0);

	const size_t at = offsetof(struct obs_source, filter_mutex);
	const size_t len = sizeof(f->parent.filter_mutex);
	const unsigned char *before = (const unsigned char *)&f->parent_before;
	const unsigned char *after = (const unsigned char *)&f->parent;
	assert_memory_equal(before, after, at);
	assert_memory_equal(before + at + len, after + at + len, sizeof(f->parent) - at - len);
	assert_memory_equal(f->filters_before, f->filters, sizeof(f->filters));

	assert_int_equal(pthread_mutex_trylock(&f->parent.filter_mutex), 0);
	pthread_mutex_unlock(&f->parent.filter_mutex);
}

static void run(struct fixture *f, unsigned char fill, size_t count, size_t idx, size_t index)
{
	log_handler_t saved;
	void *param;

	fixture_init(f, fill, count);
	base_get_log_handler(&saved, &param);
	log_count = 0;
	base_set_log_handler(count_log, NULL);
	obs_source_filter_set_index(&f->parent, &f->filters[idx], index);
	base_set_log_handler(saved, param);
}

static void an_index_at_or_just_past_the_count_moves_nothing(void **state)
{
	(void)state;
	static struct fixture f;
	static const unsigned char fills[] = {0x00, 0xff, 0x5a};

	for (size_t fill = 0; fill < sizeof(fills); fill++) {
		for (size_t count = 1; count <= FILTERS; count++) {
			for (size_t idx = 0; idx < count; idx++) {
				for (size_t index = count; index <= count + 1; index++) {
					run(&f, fills[fill], count, idx, index);
					assert_untouched(&f);
					fixture_free(&f);
				}
			}
		}
	}
}

static void size_max_moves_nothing(void **state)
{
	(void)state;
	static struct fixture f;

	/* What the filters dialog passes for obs_source_filter_get_index()'s -1. */
	for (size_t count = 1; count <= FILTERS; count++) {
		for (size_t idx = 0; idx < count; idx++) {
			run(&f, 0x5a, count, idx, SIZE_MAX);
			assert_untouched(&f);
			fixture_free(&f);
			run(&f, 0x5a, count, idx, SIZE_MAX - 1);
			assert_untouched(&f);
			fixture_free(&f);
		}
	}
}

static void a_move_inside_the_list_still_works(void **state)
{
	(void)state;
	static struct fixture f;

	/* Refused first, then the last of three filters to the front. */
	run(&f, 0x00, 3, 2, 3);
	assert_untouched(&f);
	obs_source_filter_set_index(&f.parent, &f.filters[2], 0);
	assert_ptr_equal(f.list[0], &f.filters[2]);
	assert_ptr_equal(f.list[1], &f.filters[0]);
	assert_ptr_equal(f.list[2], &f.filters[1]);
	assert_ptr_equal(f.list[3], &f.filters[3]);
	assert_ptr_equal(f.filters[2].filter_target, &f.filters[0]);
	assert_ptr_equal(f.filters[0].filter_target, &f.filters[1]);
	assert_ptr_equal(f.filters[1].filter_target, &f.parent);
	assert_int_equal(f.signals, 1);
	fixture_free(&f);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(an_index_at_or_just_past_the_count_moves_nothing),
		cmocka_unit_test(size_max_moves_nothing),
		cmocka_unit_test(a_move_inside_the_list_still_works),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
