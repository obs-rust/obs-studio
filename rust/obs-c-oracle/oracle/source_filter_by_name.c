/* Tier 3: the unchanged extracted obs_source_get_filter_by_name()
 * (libobs/obs-source-filter-by-name.c.h), renamed oracle_*, and the
 * production adapters the Rust shim reads through
 * (obs-source-filter-by-name-fields.c.h, under their real names, the one
 * definition of each in the test binaries), over the real private layout of
 * noise-filled sources with a real filter mutex. obs_source_get_ref() is the
 * recording stand-in both sides call, so the reference taken is visible. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#define obs_source_get_filter_by_name oracle_obs_source_get_filter_by_name
#include "libobs/build/libobs.pch.h"

#define BN_FILTERS 4
/* The stored names: the second and the third filter share one. */
static char *const bn_stored[BN_FILTERS] = {"alpha", "beta", "beta", "gamma"};
/* The names a lookup may ask for, the last one NULL. */
static const char *const bn_lookups[] = {"alpha", "beta", "gamma", "delta", NULL};
#define BN_LOOKUPS ((int)(sizeof(bn_lookups) / sizeof(bn_lookups[0])))
/* `lookup` for NULL, and for a name no filter has. */
#define BN_NAME_NULL (BN_LOOKUPS - 1)
#define BN_NAME_DELTA (BN_LOOKUPS - 2)
/* The returned filter: one of the list, NULL, or a pointer that is none. */
#define BN_NULL (-1)
#define BN_OTHER (-2)

/* One call on a source listing `count` filters. The lookup asks for
 * bn_lookups[lookup]; `refuse` (or -1) is the filter get_ref answers NULL
 * for. `present` false passes a NULL source. `unnamed` (or -1) is the filter
 * whose context.name is NULL, as a private filter created without a name
 * keeps it (#6485). */
struct bn_case {
	int8_t count;
	int8_t lookup;
	int8_t refuse;
	uint8_t present;
	uint8_t noise;
	int8_t unnamed;
};

/* What one side did, in indexes into `out` (BN_OUT_COUNT long): the filter
 * returned, how many references were taken and which filters, whether the
 * mutex is free after, whether every other byte is as it was, then the log
 * count and the level of the last line. */
#define BN_OUT_FILTER 0
#define BN_OUT_REFS 1
#define BN_OUT_REF_AT 2
#define BN_OUT_UNLOCKED (BN_OUT_REF_AT + BN_FILTERS)
#define BN_OUT_UNTOUCHED (BN_OUT_UNLOCKED + 1)
#define BN_OUT_LOGS (BN_OUT_UNTOUCHED + 1)
#define BN_OUT_LEVEL (BN_OUT_LOGS + 1)
#define BN_OUT_COUNT (BN_OUT_LEVEL + 1)

struct bn_fixture {
	struct obs_source parent;
	struct obs_source filters[BN_FILTERS];
	obs_source_t *list[BN_FILTERS];
	struct obs_source parent_before;
	struct obs_source filters_before[BN_FILTERS];
	const struct bn_case *c;
	long *out;
};

static struct bn_fixture *bn_current;

static long bn_index(const struct bn_fixture *f, const obs_source_t *filter)
{
	if (!filter)
		return BN_NULL;
	for (size_t i = 0; i < BN_FILTERS; i++) {
		if (filter == &f->filters[i])
			return (long)i;
	}
	return BN_OTHER;
}

/* The stand-in for obs_source_get_ref(): one reference recorded, and NULL
 * for the filter the case refuses. */
obs_source_t *bn_get_ref(obs_source_t *filter);
obs_source_t *bn_get_ref(obs_source_t *filter)
{
	struct bn_fixture *f = bn_current;
	if (!f)
		return NULL;
	const long at = f->out[BN_OUT_REFS];
	if (at >= 0 && at < BN_FILTERS)
		f->out[BN_OUT_REF_AT + at] = bn_index(f, filter);
	f->out[BN_OUT_REFS] = at + 1;
	if (f->c->refuse >= 0 && filter == &f->filters[f->c->refuse])
		return NULL;
	return filter;
}

#define obs_source_get_ref bn_get_ref
#include "source-filter-by-name.inc"
#undef obs_source_get_filter_by_name
#include "source_filter_by_name_fields.inc"
#undef obs_source_get_ref

typedef obs_source_t *(*bn_query)(obs_source_t *, const char *);
typedef void (*bn_get_log)(log_handler_t *, void **);
typedef void (*bn_set_log)(log_handler_t, void *);

struct bn_log {
	long *out;
	unsigned count;
	int level;
};
#if defined(__GNUC__) || defined(__clang__)
static void bn_capture(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void bn_capture(int level, const char *format, va_list args, void *param)
{
	struct bn_log *log = param;
	(void)format;
	(void)args;
	log->count++;
	log->level = level;
}

/* Runs one case through `query` (NULL for the original) on a fresh
 * noise-filled source. False when the fixture could not be built, or when an
 * adapter does not read the field it names. */
bool oracle_filter_by_name_run(bn_query query, bn_get_log get, bn_set_log set, const struct bn_case *c, long *out,
			       size_t out_count);
bool oracle_filter_by_name_run(bn_query query, bn_get_log get, bn_set_log set, const struct bn_case *c, long *out,
			       size_t out_count)
{
	if (out_count < BN_OUT_COUNT || c->count < 0 || c->count > BN_FILTERS || c->lookup < 0 ||
	    c->lookup >= BN_LOOKUPS || c->refuse < -1 || c->refuse >= BN_FILTERS || c->unnamed < -1 ||
	    c->unnamed >= BN_FILTERS)
		return false;

	struct bn_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	memset(f, c->noise, sizeof(*f));
	memset(out, 0, out_count * sizeof(long));
	if (pthread_mutex_init(&f->parent.filter_mutex, NULL) != 0) {
		free(f);
		return false;
	}
	f->c = c;
	f->out = out;
	out[BN_OUT_FILTER] = BN_NULL;
	out[BN_OUT_LEVEL] = -1;
	char *stored[BN_FILTERS];
	for (size_t i = 0; i < BN_FILTERS; i++) {
		stored[i] = (int)i == c->unnamed ? NULL : bn_stored[i];
		f->filters[i].context.name = stored[i];
		f->list[i] = &f->filters[i];
	}
	f->parent.filters.array = f->list;
	f->parent.filters.num = (size_t)c->count;
	f->parent.filters.capacity = BN_FILTERS;

	/* The real adapters reach the fields they name. */
	bool valid = true;
	for (size_t i = 0; i < BN_FILTERS; i++) {
		valid = valid && obs_source_filter_by_name_name(&f->filters[i]) == stored[i];
	}
	valid = valid && obs_source_filter_by_name_count(&f->parent) == (size_t)c->count;
	for (size_t i = 0; i < (size_t)c->count; i++) {
		valid = valid && obs_source_filter_by_name_at(&f->parent, i) == &f->filters[i];
	}
	memcpy(&f->parent_before, &f->parent, sizeof(f->parent));
	memcpy(f->filters_before, f->filters, sizeof(f->filters));

	struct bn_log log = {out, 0, -1};
	log_handler_t previous;
	void *param;
	get(&previous, &param);
	bn_current = f;
	set(bn_capture, &log);
	obs_source_t *found =
		query ? query(c->present ? &f->parent : NULL, bn_lookups[c->lookup])
		      : oracle_obs_source_get_filter_by_name(c->present ? &f->parent : NULL, bn_lookups[c->lookup]);
	set(previous, param);
	bn_current = NULL;

	out[BN_OUT_FILTER] = bn_index(f, found);
	const size_t at = offsetof(struct obs_source, filter_mutex);
	const size_t end = at + sizeof(f->parent.filter_mutex);
	out[BN_OUT_UNTOUCHED] = memcmp(&f->parent_before, &f->parent, at) == 0 &&
				memcmp((const unsigned char *)&f->parent_before + end,
				       (const unsigned char *)&f->parent + end, sizeof(f->parent) - end) == 0 &&
				memcmp(f->filters_before, f->filters, sizeof(f->filters)) == 0;
	bool unlocked = pthread_mutex_trylock(&f->parent.filter_mutex) == 0;
	if (unlocked)
		pthread_mutex_unlock(&f->parent.filter_mutex);
	out[BN_OUT_UNLOCKED] = unlocked;
	out[BN_OUT_LOGS] = (long)log.count;
	out[BN_OUT_LEVEL] = log.level;

	valid = pthread_mutex_destroy(&f->parent.filter_mutex) == 0 && valid;
	free(f);
	return valid;
}
