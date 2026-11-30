/* Tier 3: the unchanged reorder_filter_targets() of
 * libobs/obs-source-reorder-filter-targets.c.h (#6021) as
 * oracle_reorder_filter_targets(), over the real private layout. It calls
 * the filter chain rule by its libobs name, so it runs on the rule hybrid
 * libobs ships (obs-source's source_filter_chain, with its own parity). The
 * Rust shim writes through the obs-source-filter-set-order-fields.c.h
 * adapters that oracle/source_filter_set_order.c defines once; that file's
 * original obs_source_filter_set_order() calls this function. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <string.h>
#include "obs-internal.h"

void oracle_reorder_filter_targets(obs_source_t *source);

#define reorder_filter_targets oracle_reorder_filter_targets
#include "libobs/obs-source-reorder-filter-targets.c.h"
#undef reorder_filter_targets

#define RFT_FILTERS 8

/* What a filter_target holds after a call. */
enum {
	RFT_TARGET_UNTOUCHED = -3,
	RFT_TARGET_SOURCE = -2,
	RFT_TARGET_OTHER = -1,
};

struct rft_fixture {
	struct obs_source parent;
	struct obs_source filters[RFT_FILTERS];
	obs_source_t *list[RFT_FILTERS];
	struct obs_source parent_before;
	struct obs_source filters_before[RFT_FILTERS];
	obs_source_t *list_before[RFT_FILTERS];
};

static long rft_target(struct rft_fixture *f, size_t i)
{
	const size_t at = offsetof(struct obs_source, filter_target);
	if (memcmp((const unsigned char *)&f->filters_before[i] + at, (const unsigned char *)&f->filters[i] + at,
		   sizeof(f->filters[i].filter_target)) == 0)
		return RFT_TARGET_UNTOUCHED;
	if (f->filters[i].filter_target == &f->parent)
		return RFT_TARGET_SOURCE;
	for (size_t j = 0; j < RFT_FILTERS; j++) {
		if (f->filters[i].filter_target == &f->filters[j])
			return (long)j;
	}
	return RFT_TARGET_OTHER;
}

static bool rft_equal_except(const void *before, const void *after, size_t size, size_t at, size_t len)
{
	const unsigned char *b = before;
	const unsigned char *a = after;
	return memcmp(b, a, at) == 0 && memcmp(b + at + len, a + at + len, size - at - len) == 0;
}

typedef void (*rft_reorder)(obs_source_t *);

/* Runs reorder (the Rust export or a mutant; NULL for the original) on a
 * fresh noise-filled parent whose list holds count filters, entry i being
 * filters[ids[i]]. Writes each filter's target (an index, or one of the
 * RFT_TARGET_ values) to out[0..RFT_FILTERS] and whether every other byte
 * of the parent, the filters and the list is unchanged to out[RFT_FILTERS];
 * false when the input is out of range or the fixture could not be
 * built. */
bool oracle_rft_run(rft_reorder reorder, uint8_t noise, size_t count, const size_t *ids, long *out);
bool oracle_rft_run(rft_reorder reorder, uint8_t noise, size_t count, const size_t *ids, long *out)
{
	if (count > RFT_FILTERS)
		return false;
	for (size_t i = 0; i < count; i++) {
		if (ids[i] >= RFT_FILTERS)
			return false;
	}
	struct rft_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	memset(f, noise, sizeof(*f));
	for (size_t i = 0; i < count; i++)
		f->list[i] = &f->filters[ids[i]];
	f->parent.filters.array = f->list;
	f->parent.filters.num = count;
	f->parent.filters.capacity = RFT_FILTERS;
	memcpy(&f->parent_before, &f->parent, sizeof(f->parent));
	memcpy(f->filters_before, f->filters, sizeof(f->filters));
	memcpy(f->list_before, f->list, sizeof(f->list));

	if (reorder)
		reorder(&f->parent);
	else
		oracle_reorder_filter_targets(&f->parent);

	bool unchanged = memcmp(&f->parent_before, &f->parent, sizeof(f->parent)) == 0 &&
			 memcmp(f->list_before, f->list, sizeof(f->list)) == 0;
	for (size_t i = 0; i < RFT_FILTERS; i++) {
		out[i] = rft_target(f, i);
		unchanged = unchanged && rft_equal_except(&f->filters_before[i], &f->filters[i], sizeof(f->filters[i]),
							  offsetof(struct obs_source, filter_target),
							  sizeof(f->filters[i].filter_target));
	}
	out[RFT_FILTERS] = unchanged;
	free(f);
	return true;
}

/* The most filters a list holds. */
size_t oracle_rft_filters(void);
size_t oracle_rft_filters(void)
{
	return RFT_FILTERS;
}
