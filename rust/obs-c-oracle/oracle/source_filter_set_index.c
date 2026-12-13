/* Tier 3: the unchanged extracted obs_source_filter_set_index()
 * (libobs/obs-source-filter-set-index.c.h) over the real private layout,
 * and the production field adapters the Rust shim calls
 * (obs-source-filter-set-index-fields.c.h, defined once, here).
 *
 * Its retarget is the original reorder_filter_targets() too, which
 * oracle/source_reorder_filter_targets.c compiles as
 * oracle_reorder_filter_targets() (#6021). */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#define obs_source_filter_set_index oracle_obs_source_filter_set_index
#define reorder_filter_targets oracle_reorder_filter_targets
#include "libobs/build/libobs.pch.h"

/* obs_source_dosignal() (obs-internal.h) for both sides, without the core
 * the oracle has none of: a global signal name is only counted; the
 * source's own signal goes through its handler with the same calldata. */
static size_t sfi_global_signals;
static void sfi_dosignal(struct obs_source *source, const char *signal_obs, const char *signal_source)
{
	struct calldata data;
	uint8_t stack[128];

	calldata_init_fixed(&data, stack, sizeof(stack));
	calldata_set_ptr(&data, "source", source);
	if (signal_obs)
		sfi_global_signals++;
	if (signal_source)
		signal_handler_signal(source->context.signals, signal_source, &data);
}

#define obs_source_dosignal sfi_dosignal
#include "source-filter-set-index.inc"
#undef obs_source_filter_set_index
#undef reorder_filter_targets
#include "source_filter_set_index_fields.inc"
#undef obs_source_dosignal

#define SFI_FILTERS 7

/* What a filter_target holds after a call. */
enum {
	SFI_TARGET_UNTOUCHED = -3,
	SFI_TARGET_SOURCE = -2,
	SFI_TARGET_OTHER = -1,
};

/* The out array of oracle_sfi_run(), by index. */
enum {
	SFI_OUT_ORDER = 0,
	SFI_OUT_TARGETS = SFI_OUT_ORDER + SFI_FILTERS,
	SFI_OUT_SIGNALS = SFI_OUT_TARGETS + SFI_FILTERS,
	SFI_OUT_SIGNAL_SOURCE,
	SFI_OUT_SIGNAL_UNLOCKED,
	SFI_OUT_SIGNAL_LIST,
	SFI_OUT_UNCHANGED,
	SFI_OUT_UNLOCKED,
	SFI_OUT_LOGS,
	SFI_OUT_LOG_LEVEL,
	SFI_OUT_GLOBAL_SIGNALS,
	SFI_OUT_COUNT,
};

struct sfi_fixture {
	struct obs_source parent;
	struct obs_source filters[SFI_FILTERS];
	struct obs_source outsider;
	obs_source_t *list[SFI_FILTERS];
	struct obs_source parent_before;
	struct obs_source filters_before[SFI_FILTERS];
	struct obs_source outsider_before;
	size_t signals;
	void *signal_source;
	bool signal_unlocked;
	obs_source_t *signal_list[SFI_FILTERS];
};

static void sfi_reorder_filters(void *param, calldata_t *data)
{
	struct sfi_fixture *f = param;
	f->signals++;
	f->signal_source = calldata_ptr(data, "source");
	int locked = pthread_mutex_trylock(&f->parent.filter_mutex);
	if (locked == 0)
		pthread_mutex_unlock(&f->parent.filter_mutex);
	f->signal_unlocked = locked == 0;
	memcpy(f->signal_list, f->list, sizeof(f->list));
}

static struct sfi_fixture *sfi_new(uint8_t noise, size_t count)
{
	struct sfi_fixture *f = malloc(sizeof(*f));
	if (!f)
		return NULL;
	memset(f, noise, sizeof(*f));
	if (pthread_mutex_init(&f->parent.filter_mutex, NULL) != 0) {
		free(f);
		return NULL;
	}
	f->parent.context.signals = signal_handler_create();
	if (!f->parent.context.signals ||
	    !signal_handler_add(f->parent.context.signals, "void reorder_filters(ptr source)")) {
		signal_handler_destroy(f->parent.context.signals);
		pthread_mutex_destroy(&f->parent.filter_mutex);
		free(f);
		return NULL;
	}
	signal_handler_connect(f->parent.context.signals, "reorder_filters", sfi_reorder_filters, f);
	for (size_t i = 0; i < SFI_FILTERS; i++)
		f->list[i] = &f->filters[i];
	f->parent.filters.array = f->list;
	f->parent.filters.num = count;
	f->parent.filters.capacity = SFI_FILTERS;
	f->signals = 0;
	f->signal_source = NULL;
	f->signal_unlocked = false;
	memcpy(&f->parent_before, &f->parent, sizeof(f->parent));
	memcpy(f->filters_before, f->filters, sizeof(f->filters));
	memcpy(&f->outsider_before, &f->outsider, sizeof(f->outsider));
	return f;
}

static bool sfi_free(struct sfi_fixture *f)
{
	signal_handler_destroy(f->parent.context.signals);
	bool ok = pthread_mutex_destroy(&f->parent.filter_mutex) == 0;
	free(f);
	return ok;
}

static bool sfi_equal_except(const void *before, const void *after, size_t size, size_t at, size_t len)
{
	const unsigned char *b = before;
	const unsigned char *a = after;
	return memcmp(b, a, at) == 0 && memcmp(b + at + len, a + at + len, size - at - len) == 0;
}

static long sfi_index(struct sfi_fixture *f, const obs_source_t *filter)
{
	for (size_t i = 0; i < SFI_FILTERS; i++) {
		if (filter == &f->filters[i])
			return (long)i;
	}
	return -1;
}

static long sfi_target(struct sfi_fixture *f, size_t i)
{
	const size_t at = offsetof(struct obs_source, filter_target);
	if (memcmp((const unsigned char *)&f->filters_before[i] + at, (const unsigned char *)&f->filters[i] + at,
		   sizeof(f->filters[i].filter_target)) == 0)
		return SFI_TARGET_UNTOUCHED;
	if (f->filters[i].filter_target == &f->parent)
		return SFI_TARGET_SOURCE;
	long index = sfi_index(f, f->filters[i].filter_target);
	return index < 0 ? SFI_TARGET_OTHER : index;
}

struct sfi_log {
	unsigned count;
	int level;
	char message[128];
};
#if defined(__GNUC__) || defined(__clang__)
static void sfi_capture(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void sfi_capture(int level, const char *format, va_list args, void *param)
{
	struct sfi_log *captured = param;
	captured->count++;
	captured->level = level;
	vsnprintf(captured->message, sizeof(captured->message), format, args);
}

static void sfi_copy(char *dst, size_t size, const char *src)
{
	size_t len = strlen(src);
	if (len >= size)
		len = size - 1;
	memcpy(dst, src, len);
	dst[len] = '\0';
}

typedef void (*sfi_set_index)(obs_source_t *, obs_source_t *, size_t);
typedef void (*sfi_get_log)(log_handler_t *, void **);
typedef void (*sfi_set_log)(log_handler_t, void *);

/* Runs set_index (the Rust export or a mutant; NULL for the original) on a
 * fresh fixture of count filters: on the parent (NULL when present is
 * false), with filter `which` (an index, SFI_FILTERS for one not in the
 * list, anything larger for NULL) moved to absolute position `index`.
 * Writes what it observed to out[SFI_OUT_COUNT] and the log line to
 * message; false when the fixture could not be built. */
bool oracle_sfi_run(sfi_set_index set_index, sfi_get_log get_log, sfi_set_log set_log, bool present, uint8_t noise,
		    size_t count, size_t which, size_t index, long *out, char *message, size_t message_size);
bool oracle_sfi_run(sfi_set_index set_index, sfi_get_log get_log, sfi_set_log set_log, bool present, uint8_t noise,
		    size_t count, size_t which, size_t index, long *out, char *message, size_t message_size)
{
	if (count > SFI_FILTERS || message_size == 0)
		return false;
	struct sfi_fixture *f = sfi_new(noise, count);
	if (!f)
		return false;
	obs_source_t *filter = which < SFI_FILTERS ? &f->filters[which] : which == SFI_FILTERS ? &f->outsider : NULL;
	struct sfi_log captured = {.level = -1};
	log_handler_t previous;
	void *param;

	get_log(&previous, &param);
	sfi_global_signals = 0;
	set_log(sfi_capture, &captured);
	if (set_index)
		set_index(present ? &f->parent : NULL, filter, index);
	else
		oracle_obs_source_filter_set_index(present ? &f->parent : NULL, filter, index);
	set_log(previous, param);

	for (size_t i = 0; i < SFI_FILTERS; i++) {
		out[SFI_OUT_ORDER + i] = sfi_index(f, f->list[i]);
		out[SFI_OUT_TARGETS + i] = sfi_target(f, i);
	}
	out[SFI_OUT_SIGNALS] = (long)f->signals;
	out[SFI_OUT_SIGNAL_SOURCE] = f->signals == 0 || f->signal_source == &f->parent;
	out[SFI_OUT_SIGNAL_UNLOCKED] = f->signals == 0 || f->signal_unlocked;
	out[SFI_OUT_SIGNAL_LIST] = f->signals == 0 || memcmp(f->signal_list, f->list, sizeof(f->list)) == 0;

	bool unchanged = sfi_equal_except(&f->parent_before, &f->parent, sizeof(f->parent),
					  offsetof(struct obs_source, filter_mutex), sizeof(f->parent.filter_mutex)) &&
			 memcmp(&f->outsider_before, &f->outsider, sizeof(f->outsider)) == 0;
	for (size_t i = 0; i < SFI_FILTERS; i++)
		unchanged = unchanged && sfi_equal_except(&f->filters_before[i], &f->filters[i], sizeof(f->filters[i]),
							  offsetof(struct obs_source, filter_target),
							  sizeof(f->filters[i].filter_target));
	out[SFI_OUT_UNCHANGED] = unchanged;

	int locked = pthread_mutex_trylock(&f->parent.filter_mutex);
	if (locked == 0)
		pthread_mutex_unlock(&f->parent.filter_mutex);
	out[SFI_OUT_UNLOCKED] = locked == 0;
	out[SFI_OUT_LOGS] = (long)captured.count;
	out[SFI_OUT_LOG_LEVEL] = captured.level;
	out[SFI_OUT_GLOBAL_SIGNALS] = (long)sfi_global_signals;
	sfi_copy(message, message_size, captured.message);
	return sfi_free(f);
}

/* The sizes the Rust side mirrors: 0 the out array, 1 the most filters. */
size_t oracle_sfi_layout(size_t which);
size_t oracle_sfi_layout(size_t which)
{
	return which == 0 ? SFI_OUT_COUNT : which == 1 ? SFI_FILTERS : 0;
}
