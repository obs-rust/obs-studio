/* Tier 3: the unchanged extracted get_new_filter_name() and
 * filter_compatible() (libobs/obs-source-filter-name.c.h) over the real
 * private layout, with the original decisions of obs-source-duplicate.c.h
 * and obs-source-filter-chain.c.h (their oracle_* builds), and the
 * production field adapters the Rust shims call
 * (obs-source-filter-name-fields.c.h, defined once, here).
 *
 * Both sides reach the same recording stand-ins for the by-name lookup and
 * the release, so the log of calls (the destination, each candidate, each
 * hit and its release) compares exactly. A lookup can rewrite the caller's
 * name bytes, which the C reads again for every retry. The real calls run
 * through the real core in test_source_copy_filters. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <string.h>
#define get_new_filter_name oracle_get_new_filter_name
#define filter_compatible oracle_filter_compatible
/* C-only; lives renamed in oracle/dstr_libc.c. */
#define dstr_printf oracle_dstr_printf
#include "libobs/build/libobs.pch.h"

int oracle_obs_source_duplicate_filter_number(int taken);
bool oracle_obs_source_filter_chain_compatible(uint32_t source_flags, uint32_t filter_flags);

#define SFN_FILTERS 8
#define SFN_NAME 64
#define SFN_LOG 2048

struct sfn_fixture {
	struct obs_source dst;
	struct obs_source filters[SFN_FILTERS];
	struct obs_source dst_before;
	struct obs_source filters_before[SFN_FILTERS];
	const char *taken[SFN_FILTERS];
	size_t taken_count;
	bool null_taken;
	char name[SFN_NAME];
	long lookups;
	long rename_at;
	char rename_to[SFN_NAME];
	char log[SFN_LOG];
	size_t log_len;
	bool overflow;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct sfn_fixture *sfn_current;

static void sfn_put(const char *text)
{
	struct sfn_fixture *f = sfn_current;
	size_t len = strlen(text);
	if (f->log_len + len >= SFN_LOG) {
		f->overflow = true;
		return;
	}
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void sfn_put_long(long value)
{
	char digits[24];
	size_t i = sizeof(digits) - 1;
	bool negative = value < 0;
	unsigned long magnitude = negative ? 0ul - (unsigned long)value : (unsigned long)value;
	digits[i] = '\0';
	do {
		digits[--i] = (char)('0' + magnitude % 10);
		magnitude /= 10;
	} while (magnitude && i > 1);
	if (negative)
		digits[--i] = '-';
	sfn_put(digits + i);
}

/* The destination as 'D', NULL as 'N', a fixture filter as its index,
 * anything else as '?'. */
static void sfn_put_source(const obs_source_t *source)
{
	struct sfn_fixture *f = sfn_current;
	if (!source) {
		sfn_put("N");
		return;
	}
	if (source == &f->dst) {
		sfn_put("D");
		return;
	}
	for (size_t i = 0; i < SFN_FILTERS; i++) {
		if (source == &f->filters[i]) {
			sfn_put_long((long)i);
			return;
		}
	}
	sfn_put("?");
}

/* obs_source_get_filter_by_name(): a fixture filter for a taken name (the
 * last filter for a NULL name when null_taken), after the n-th lookup's
 * rewrite of the caller's name. */
static obs_source_t *sfn_lookup(obs_source_t *dst, const char *name)
{
	struct sfn_fixture *f = sfn_current;
	obs_source_t *hit = NULL;
	sfn_put("L(");
	sfn_put_source(dst);
	if (name) {
		sfn_put(",\"");
		sfn_put(name);
		sfn_put("\"");
	} else {
		sfn_put(",NULL");
	}
	if (!name) {
		if (f->null_taken)
			hit = &f->filters[SFN_FILTERS - 1];
	} else {
		for (size_t i = 0; i < f->taken_count; i++) {
			if (strcmp(f->taken[i], name) == 0) {
				hit = &f->filters[i];
				break;
			}
		}
	}
	sfn_put(")=");
	sfn_put_source(hit);
	sfn_put(";");
	if (f->lookups++ == f->rename_at)
		memcpy(f->name, f->rename_to, sizeof(f->name));
	return hit;
}

static void sfn_release(obs_source_t *source)
{
	sfn_put("R(");
	sfn_put_source(source);
	sfn_put(");");
}

#define obs_source_get_filter_by_name sfn_lookup
#define obs_source_release sfn_release
#define obs_source_duplicate_filter_number oracle_obs_source_duplicate_filter_number
#define obs_source_filter_chain_compatible oracle_obs_source_filter_chain_compatible
#include "source-filter-name.inc"
#undef obs_source_duplicate_filter_number
#undef obs_source_filter_chain_compatible
#include "source_filter_name_fields.inc"
#undef obs_source_get_filter_by_name
#undef obs_source_release

typedef char *(*sfn_name_fn)(obs_source_t *, const char *);
typedef bool (*sfn_compatible_fn)(obs_source_t *, obs_source_t *);

/* One get_new_filter_name() call; NULL runs the original C. `name` is
 * copied into the caller's buffer (NULL passes NULL); `taken` holds the
 * filters' names; the lookup counted from 0 at `rename_at` rewrites the
 * buffer to `rename_to`. Writes the log, the result (or `null_result`)
 * and whether the fixture's bytes are unchanged; false when a buffer
 * overflowed. */
bool oracle_sfn_name_run(sfn_name_fn fn, uint8_t noise, bool null_dst, const char *name, const char *const *taken,
			 size_t taken_count, bool null_taken, long rename_at, const char *rename_to, char *log,
			 size_t log_size, char *result, size_t result_size, bool *null_result, bool *unchanged);
bool oracle_sfn_name_run(sfn_name_fn fn, uint8_t noise, bool null_dst, const char *name, const char *const *taken,
			 size_t taken_count, bool null_taken, long rename_at, const char *rename_to, char *log,
			 size_t log_size, char *result, size_t result_size, bool *null_result, bool *unchanged)
{
	struct sfn_fixture *f = malloc(sizeof(*f));
	if (!f || taken_count > SFN_FILTERS || (name && strlen(name) >= SFN_NAME) ||
	    (rename_to && strlen(rename_to) >= SFN_NAME)) {
		free(f);
		return false;
	}
	memset(f, noise, sizeof(*f));
	for (size_t i = 0; i < taken_count; i++)
		f->taken[i] = taken[i];
	f->taken_count = taken_count;
	f->null_taken = null_taken;
	memset(f->name, 0, sizeof(f->name));
	if (name)
		memcpy(f->name, name, strlen(name));
	f->lookups = 0;
	f->rename_at = rename_at;
	memset(f->rename_to, 0, sizeof(f->rename_to));
	if (rename_to)
		memcpy(f->rename_to, rename_to, strlen(rename_to));
	f->log[0] = '\0';
	f->log_len = 0;
	f->overflow = false;
	memcpy(&f->dst_before, &f->dst, sizeof(f->dst));
	memcpy(f->filters_before, f->filters, sizeof(f->filters));
	sfn_current = f;

	obs_source_t *dst = null_dst ? NULL : &f->dst;
	const char *arg = name ? f->name : NULL;
	char *out = fn ? fn(dst, arg) : oracle_get_new_filter_name(dst, arg);

	sfn_current = NULL;
	bool ok = !f->overflow && f->log_len < log_size;
	if (ok)
		memcpy(log, f->log, f->log_len + 1);
	*null_result = out == NULL;
	if (out) {
		size_t len = strlen(out);
		if (len >= result_size)
			ok = false;
		else
			memcpy(result, out, len + 1);
		bfree(out);
	}
	*unchanged = memcmp(&f->dst_before, &f->dst, sizeof(f->dst)) == 0 &&
		     memcmp(f->filters_before, f->filters, sizeof(f->filters)) == 0;
	free(f);
	return ok;
}

/* One filter_compatible() call on noise-filled real-layout sources; NULL
 * runs the original C. `same` passes the source as its own filter. Returns
 * the answer as 0 or 1, or -1 when the fixture could not be made. */
int oracle_sfn_compatible_run(sfn_compatible_fn fn, uint8_t noise, uint32_t source_flags, uint32_t filter_flags,
			      bool same, bool *unchanged);
int oracle_sfn_compatible_run(sfn_compatible_fn fn, uint8_t noise, uint32_t source_flags, uint32_t filter_flags,
			      bool same, bool *unchanged)
{
	struct obs_source *sources = malloc(4 * sizeof(*sources));
	if (!sources)
		return -1;
	memset(sources, noise, 4 * sizeof(*sources));
	sources[0].info.output_flags = source_flags;
	sources[1].info.output_flags = filter_flags;
	memcpy(&sources[2], &sources[0], 2 * sizeof(*sources));
	obs_source_t *filter = same ? &sources[0] : &sources[1];
	bool out = fn ? fn(&sources[0], filter) : oracle_filter_compatible(&sources[0], filter);
	*unchanged = memcmp(&sources[0], &sources[2], 2 * sizeof(*sources)) == 0;
	free(sources);
	return out ? 1 : 0;
}
