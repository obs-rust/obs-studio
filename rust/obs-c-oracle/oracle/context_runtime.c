/* Test-only oracle: the original libobs/obs-context-runtime.c.h (#7091),
 * unmodified, with its three static helpers renamed to oracle_* and the two
 * context_names functions it calls routed to the C reference
 * (oracle/context_names.c) behind recorders.
 *
 * The fixture holds one real struct obs_core for the unnamed counter
 * (obs->data.unnamed_index) and one real uthash name table of struct
 * obs_context_data, filled with HASH_ADD_STR. The unmodified dup_name() reads
 * the counter through obs, context_name_exists() does HASH_FIND_STR on the
 * table it is given and obs_context_deduplicate_name() passes that lookup to
 * obs_context_name_deduplicate_table(). The trace records, in order, 'U' each
 * time dup_name() hands the counter's address on, and 'E' for each lookup
 * question with whether the table is this fixture's ('t') or not ('?') and
 * the name as text ("..." or '~' for NULL).
 *
 * The fixture is per thread (tests run in parallel). The driver arms it with
 * a counter, adds the taken names, runs dup_name, context_name_exists or
 * obs_context_deduplicate_name one call at a time, and leaves the counter and
 * the trace for the parity test. NULL names are excluded from the exists
 * and dedup calls: the unmodified lookup would hand NULL to HASH_FIND_STR
 * (strlen), so only dup_name is driven with NULL. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <string.h>

#define RT_POOL 64
#define RT_TRACE 8192

struct rt_fixture {
	struct obs_core core;
	struct obs_context_data *table;
	struct obs_context_data contexts[RT_POOL];
	size_t count;
	obs_context_name_exists_t inner_exists;
	char trace[RT_TRACE];
	size_t trace_len;
};

#if defined(_MSC_VER)
static __declspec(thread) struct rt_fixture rt_fixture;
#else
static _Thread_local struct rt_fixture rt_fixture;
#endif

/* The C reference of libobs/obs-context-names.c.h (oracle/context_names.c). */
char *oracle_obs_context_name_dup(const char *name, bool private, long long *unnamed_index);
char *oracle_obs_context_name_deduplicate_table(const char *name, obs_context_name_exists_t exists, void *table);

static void rt_event(char value)
{
	if (rt_fixture.trace_len + 1 < sizeof(rt_fixture.trace)) {
		rt_fixture.trace[rt_fixture.trace_len++] = value;
		rt_fixture.trace[rt_fixture.trace_len] = '\0';
	}
}

static void rt_text(const char *text)
{
	if (!text) {
		rt_event('~');
		return;
	}
	rt_event('"');
	while (*text)
		rt_event(*text++);
	rt_event('"');
}

static char rt_table_mark(const void *table)
{
	return table == (const void *)rt_fixture.table ? 't' : '?';
}

static void rt_record_exists(const void *table, const char *name)
{
	rt_event('E');
	rt_event(rt_table_mark(table));
	rt_text(name);
}

/* The counter address the unmodified dup_name() hands to
 * obs_context_name_dup(): recorded, then the C reference does the name. */
static char *rt_name_dup(const char *name, bool private, long long *unnamed_index)
{
	rt_event('U');
	return oracle_obs_context_name_dup(name, private, unnamed_index);
}

/* The exists() the unmodified obs_context_deduplicate_name() passes to
 * obs_context_name_deduplicate_table(): records the question, then asks the
 * unmodified context_name_exists(). */
static bool rt_exists_record(void *param, const char *name)
{
	rt_record_exists(param, name);
	return rt_fixture.inner_exists(param, name);
}

/* What the unmodified obs_context_deduplicate_name() calls: the C reference
 * obs_context_name_deduplicate_table() (no hints, suffix from 2 each time)
 * with the recording exists(). */
static char *rt_deduplicate_table(const char *name, obs_context_name_exists_t exists, void *table)
{
	char *result;

	rt_fixture.inner_exists = exists;
	result = oracle_obs_context_name_deduplicate_table(name, rt_exists_record, table);
	rt_fixture.inner_exists = NULL;
	return result;
}

/* obs is &obs_core of the fixture, as the unmodified file reads it. */
static struct obs_core *rt_current_core(void)
{
	return &rt_fixture.core;
}

#define dup_name oracle_dup_name
#define context_name_exists oracle_context_name_exists
#define obs_context_deduplicate_name oracle_obs_context_deduplicate_name
#define obs_context_name_dup rt_name_dup
#define obs_context_name_deduplicate_table rt_deduplicate_table
#define obs rt_current_core()
#include "libobs/obs-context-runtime.c.h"
/* The real adapters: the Rust shims of obs-core::ffi::context_runtime call
 * these names, and inside this macro region their `obs` is the fixture's core,
 * so the unnamed counter is the one the fixture drives. */
#include "context-runtime-fields.inc"

#undef obs
#undef obs_context_name_deduplicate_table
#undef obs_context_name_dup
#undef obs_context_deduplicate_name
#undef context_name_exists
#undef dup_name

static void rt_clear(void)
{
	HASH_CLEAR(hh, rt_fixture.table);
	for (size_t i = 0; i < rt_fixture.count; i++)
		bfree(rt_fixture.contexts[i].name);
	rt_fixture.count = 0;
	rt_fixture.inner_exists = NULL;
	rt_fixture.trace_len = 0;
	rt_fixture.trace[0] = '\0';
}

void oracle_context_runtime_reset(long long counter);
void oracle_context_runtime_reset(long long counter)
{
	rt_clear();
	memset(&rt_fixture, 0, sizeof(rt_fixture));
	rt_fixture.core.data.unnamed_index = counter;
}

void oracle_context_runtime_taken(const char *name);
void oracle_context_runtime_taken(const char *name)
{
	struct obs_context_data *context;

	if (!name || rt_fixture.count >= RT_POOL)
		return;
	context = &rt_fixture.contexts[rt_fixture.count];
	context->name = bstrdup(name);
	HASH_ADD_STR(rt_fixture.table, name, context);
	rt_fixture.count++;
}

char *oracle_context_runtime_dup(const char *name, bool private);
char *oracle_context_runtime_dup(const char *name, bool private)
{
	return oracle_dup_name(name, private);
}

bool oracle_context_runtime_exists(const char *name);
bool oracle_context_runtime_exists(const char *name)
{
	rt_record_exists(rt_fixture.table, name);
	return oracle_context_name_exists(rt_fixture.table, name);
}

char *oracle_context_runtime_deduplicate(const char *name);
char *oracle_context_runtime_deduplicate(const char *name)
{
	return oracle_obs_context_deduplicate_name(rt_fixture.table, name);
}

long long oracle_context_runtime_counter(void);
long long oracle_context_runtime_counter(void)
{
	return rt_fixture.core.data.unnamed_index;
}

const char *oracle_context_runtime_trace(void);
const char *oracle_context_runtime_trace(void)
{
	return rt_fixture.trace;
}

void oracle_context_runtime_clear(void);
void oracle_context_runtime_clear(void)
{
	rt_clear();
}
