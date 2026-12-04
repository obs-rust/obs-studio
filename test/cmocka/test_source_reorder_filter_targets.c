/* Characterization of reorder_filter_targets() (#6021), the retarget that
 * runs after every filter move: obs_source_filter_set_index() and
 * obs_source_filter_set_order() call it under filter_mutex once the list
 * has moved. It is declared in obs-internal.h without EXPORT, so this test
 * reaches it through those two public calls, on test-owned struct obs_source
 * values (no core needed).
 *
 * What it pins:
 *
 *   - Every listed filter's filter_target is rewritten: filters.array[i]
 *     targets filters.array[i + 1], the last one the source itself. The old
 *     targets (noise here) are not read.
 *   - Nothing else of the source or of any filter is written, entries past
 *     filters.num are not touched, and filter_mutex is free afterwards.
 *   - With no filters, or a filter that is not listed, no target is
 *     written.
 *
 * obs_source_filter_set_index() moving a filter to the index it already has
 * moves nothing and still retargets every filter, which is the retarget on
 * its own. Only indexes inside the list are used here. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

#define FILTERS 6

/* A parent, its filters and one filter that is not in its list, every byte
 * noise-filled except the fields the calls read. */
struct fixture {
	struct obs_source parent;
	struct obs_source filters[FILTERS];
	struct obs_source outsider;
	obs_source_t *list[FILTERS];
	size_t count;
	struct obs_source parent_before;
	struct obs_source filters_before[FILTERS];
	struct obs_source outsider_before;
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
	for (size_t i = 0; i < FILTERS; i++) {
		/* All of one kind, so up and down step one place. */
		f->filters[i].info.output_flags = OBS_SOURCE_VIDEO;
		f->list[i] = &f->filters[i];
	}
	f->outsider.info.output_flags = OBS_SOURCE_VIDEO;
	f->count = count;
	f->parent.filters.array = f->list;
	f->parent.filters.num = count;
	f->parent.filters.capacity = FILTERS;
	f->signals = 0;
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
 * filter's, except a listed filter's filter_target when retargeted. */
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

static const unsigned char fills[] = {0x00, 0xff, 0x5a};
static const size_t identity[FILTERS] = {0, 1, 2, 3, 4, 5};

static void no_filters_writes_no_target(void **state)
{
	(void)state;
	static struct fixture f;

	for (size_t fill = 0; fill < sizeof(fills); fill++) {
		fixture_init(&f, fills[fill], 0);
		obs_source_filter_set_index(&f.parent, &f.filters[0], 0);
		obs_source_filter_set_order(&f.parent, &f.filters[0], OBS_ORDER_MOVE_BOTTOM);
		assert_int_equal(f.signals, 0);
		assert_order(&f, identity);
		assert_unwritten(&f, false);
		assert_unlocked(&f);
		fixture_free(&f);
	}
}

static void unlisted_filter_writes_no_target(void **state)
{
	(void)state;
	static struct fixture f;

	for (size_t count = 1; count <= FILTERS; count++) {
		fixture_init(&f, 0x5a, count);
		obs_source_filter_set_index(&f.parent, &f.outsider, 0);
		obs_source_filter_set_order(&f.parent, &f.outsider, OBS_ORDER_MOVE_TOP);
		assert_int_equal(f.signals, 0);
		assert_order(&f, identity);
		assert_unwritten(&f, false);
		assert_unlocked(&f);
		fixture_free(&f);
	}
}

static void one_filter_targets_the_source(void **state)
{
	(void)state;
	static struct fixture f;

	for (size_t fill = 0; fill < sizeof(fills); fill++) {
		fixture_init(&f, fills[fill], 1);
		obs_source_filter_set_index(&f.parent, &f.filters[0], 0);
		assert_int_equal(f.signals, 1);
		assert_ptr_equal(f.filters[0].filter_target, &f.parent);
		assert_order(&f, identity);
		assert_unwritten(&f, true);
		assert_unlocked(&f);
		fixture_free(&f);
	}
}

/* set_index to the filter's own index: no move, every filter retargeted. */
static void same_index_retargets_every_filter(void **state)
{
	(void)state;
	static struct fixture f;

	for (size_t fill = 0; fill < sizeof(fills); fill++) {
		for (size_t count = 1; count <= FILTERS; count++) {
			for (size_t idx = 0; idx < count; idx++) {
				fixture_init(&f, fills[fill], count);
				obs_source_filter_set_index(&f.parent, &f.filters[idx], idx);
				assert_int_equal(f.signals, 1);
				assert_order(&f, identity);
				assert_retargeted(&f);
				assert_unwritten(&f, true);
				assert_unlocked(&f);
				fixture_free(&f);
			}
		}
	}
}

static void three_filters_follow_every_move(void **state)
{
	(void)state;
	static struct fixture f;

	/* set_index: filter 0 to the end, filter 2 to the start. */
	fixture_init(&f, 0x5a, 3);
	obs_source_filter_set_index(&f.parent, &f.filters[0], 2);
	assert_order(&f, (const size_t[]){1, 2, 0});
	assert_ptr_equal(f.filters[1].filter_target, &f.filters[2]);
	assert_ptr_equal(f.filters[2].filter_target, &f.filters[0]);
	assert_ptr_equal(f.filters[0].filter_target, &f.parent);
	obs_source_filter_set_index(&f.parent, &f.filters[0], 0);
	assert_order(&f, identity);
	assert_retargeted(&f);
	assert_int_equal(f.signals, 2);
	assert_unwritten(&f, true);
	assert_unlocked(&f);
	fixture_free(&f);

	/* set_order: up, down, top and bottom. */
	fixture_init(&f, 0xff, 3);
	obs_source_filter_set_order(&f.parent, &f.filters[0], OBS_ORDER_MOVE_UP);
	assert_order(&f, (const size_t[]){1, 0, 2});
	assert_ptr_equal(f.filters[1].filter_target, &f.filters[0]);
	assert_ptr_equal(f.filters[0].filter_target, &f.filters[2]);
	assert_ptr_equal(f.filters[2].filter_target, &f.parent);
	obs_source_filter_set_order(&f.parent, &f.filters[2], OBS_ORDER_MOVE_DOWN);
	assert_order(&f, (const size_t[]){1, 2, 0});
	assert_retargeted(&f);
	obs_source_filter_set_order(&f.parent, &f.filters[1], OBS_ORDER_MOVE_TOP);
	assert_order(&f, (const size_t[]){2, 0, 1});
	assert_retargeted(&f);
	obs_source_filter_set_order(&f.parent, &f.filters[1], OBS_ORDER_MOVE_BOTTOM);
	assert_order(&f, (const size_t[]){1, 2, 0});
	assert_ptr_equal(f.filters[1].filter_target, &f.filters[2]);
	assert_ptr_equal(f.filters[2].filter_target, &f.filters[0]);
	assert_ptr_equal(f.filters[0].filter_target, &f.parent);
	assert_int_equal(f.signals, 4);
	assert_unwritten(&f, true);
	assert_unlocked(&f);
	fixture_free(&f);
}

/* Every in-list index move of every listed filter, up to FILTERS. */
static void every_index_move_retargets_the_new_order(void **state)
{
	(void)state;
	static struct fixture f;

	for (size_t count = 1; count <= FILTERS; count++) {
		for (size_t from = 0; from < count; from++) {
			for (size_t to = 0; to < count; to++) {
				fixture_init(&f, (unsigned char)(count * 37u + from * 5u + to), count);
				obs_source_filter_set_index(&f.parent, &f.filters[from], to);
				assert_ptr_equal(f.list[to], &f.filters[from]);
				assert_int_equal(f.signals, 1);
				assert_retargeted(&f);
				assert_unwritten(&f, true);
				assert_unlocked(&f);
				fixture_free(&f);
			}
		}
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(no_filters_writes_no_target),
		cmocka_unit_test(unlisted_filter_writes_no_target),
		cmocka_unit_test(one_filter_targets_the_source),
		cmocka_unit_test(same_index_retargets_every_filter),
		cmocka_unit_test(three_filters_follow_every_move),
		cmocka_unit_test(every_index_move_retargets_the_new_order),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
