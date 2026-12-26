/* Original context rename pair (#6402) and the real-header adapters of
 * obs-context-setname-fields.c.h on one recording fixture. Under cargo test
 * these adapters are the only definitions of their real names, so the Rust
 * shims reach this fixture.
 *
 * The fixture holds a pool of real struct obs_context_data (the last two
 * private, the last one without a name), one real uthash name table (hh)
 * and two table mutexes. The mutex calls only record which mutex is held
 * (a table mutex, or a context's rename_cache_mutex), the table's size and,
 * for a rename-cache mutex, the size of that context's rename cache, so a
 * table or cache change on the wrong side of a lock or unlock shows.
 * dup_name(), obs_context_deduplicate_name() and blog() go to recorders:
 * dup_name copies the name, or hands out "__unnamed%04lld" from a fixture
 * counter for a NULL or empty one (NULL for a private context's NULL name); the deduplication looks the name up in the table it is given
 * and hands out "<name> <n>" from 2 up, the first free one; the log keeps
 * the level and the formatted message. A deduplication or warning without a
 * table mutex held is marked 'X', any of them without a rename-cache mutex
 * held 'Y'.
 *
 * Each step runs one rename (plain, or in the table) with a chosen name and
 * records the old and new name it hands out, or puts a context in the table or takes it out directly (as the name
 * pair, already ported, does), then appends the table: each entry in
 * next-link order with its name, the count, each context's stored mutex,
 * name and rename cache and, for a context in the table, whether its name
 * finds it (a listed context a plain rename left without a name is not
 * looked up). The probe runs a case with the original or with a candidate and
 * returns the trace, so two runs compare as strings.
 *
 * A step that would break the C's contract (a table rename of a context not
 * in the table, or one that leaves a NULL name to hash; putting a context
 * in twice or with a NULL name; taking out one that is not in) is skipped
 * and marked, the same way for both runs.
 *
 * Without a fixture on this thread the recorders do the plain work and record
 * nothing: the rename in a canvas's list (canvas_rename_source.c) gets here,
 * too. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include "source_registry.h"
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CS_POOL 6
#define CS_PRIVATE_FROM 4
#define CS_MUTEXES 2
#define CS_TRACE 65536

/* Requested names: NULL, "", three fixed names, and the context's own
 * current name pointer. */
#define CS_CHOICES 6
#define CS_OWN 5
static const char *const cs_choices[CS_OWN] = {NULL, "", "A", "A 2", "B"};
static const char *const cs_initial[CS_POOL] = {"A", "A", "B", "A 2", "A", NULL};

enum cs_kind {
	/* arg: the name choice. */
	CS_SETNAME = 0,
	/* arg: the name choice. */
	CS_SETNAME_HT = 1,
	/* arg: bit 0 the table mutex. */
	CS_INSERT = 2,
	CS_REMOVE = 3,
};

struct oracle_cs_op {
	uint8_t kind;
	uint8_t context;
	uint8_t arg;
};

typedef void (*cs_setname_fn)(struct obs_context_data *, const char *, struct obs_context_names *);
typedef void (*cs_setname_ht_fn)(struct obs_context_data *, const char *, void *, struct obs_context_names *);

struct cs_fixture {
	pthread_mutex_t mutexes[CS_MUTEXES];
	/* The original's table; the registry's name is the address of the core's
	 * own table head (source_registry.h). */
	struct obs_context_data *table;
	struct obs_core core;
	bool registry;
	/* Leave out what only a hash table has: the frees of its own blocks and
	 * the deduplication with its head. */
	bool quiet;
	struct obs_context_data contexts[CS_POOL];
	bool listed[CS_POOL];
	unsigned table_depth[CS_MUTEXES];
	unsigned rename_depth[CS_POOL];
	long long unnamed;
	char trace[CS_TRACE];
	size_t trace_len;
};

#if defined(_MSC_VER)
static __declspec(thread) struct cs_fixture *cs_current;
#else
static _Thread_local struct cs_fixture *cs_current;
#endif

static void cs_event(char value)
{
	struct cs_fixture *f = cs_current;
	if (f->trace_len + 1 < sizeof(f->trace)) {
		f->trace[f->trace_len++] = value;
		f->trace[f->trace_len] = '\0';
	}
}

static void cs_text(const char *text)
{
	if (!text) {
		cs_event('~');
		return;
	}
	cs_event('"');
	while (*text)
		cs_event(*text++);
	cs_event('"');
}

static char cs_label(size_t index)
{
	return (char)('a' + (int)index);
}

static char cs_digit(size_t value)
{
	return (char)('0' + (int)(value % 10));
}

static size_t cs_count(const struct cs_fixture *f)
{
	return f->registry ? oracle_source_registry_count(true) : HASH_CNT(hh, f->table);
}

/* What the code under test gets as its table. */
static void *cs_table(struct cs_fixture *f)
{
	return f->registry ? (void *)&f->core.data.public_sources : (void *)&f->table;
}

static struct obs_context_data *cs_find(const struct cs_fixture *f, const char *key)
{
	struct obs_context_data *found = NULL;
	if (f->registry)
		return oracle_source_registry_ops()->find(true, key);
	HASH_FIND_STR(f->table, key, found);
	return found;
}

/* A table mutex is '0'/'1', context i's rename-cache mutex is 'a' + i. */
static char cs_mutex_name(const struct cs_fixture *f, const pthread_mutex_t *mutex)
{
	for (size_t i = 0; i < CS_MUTEXES; i++) {
		if (mutex == &f->mutexes[i])
			return (char)('0' + (int)i);
	}
	for (size_t i = 0; i < CS_POOL; i++) {
		if (mutex == &f->contexts[i].rename_cache_mutex)
			return cs_label(i);
	}
	return mutex ? '?' : '-';
}

static void cs_check_locked(bool table)
{
	struct cs_fixture *f = cs_current;
	bool table_held = false, rename_held = false;
	for (size_t i = 0; i < CS_MUTEXES; i++)
		table_held = table_held || f->table_depth[i];
	for (size_t i = 0; i < CS_POOL; i++)
		rename_held = rename_held || f->rename_depth[i];
	if (table && !table_held)
		cs_event('X');
	if (!rename_held)
		cs_event('Y');
}

/* The mutex, the table's size and, for a rename-cache mutex, that
 * context's cache size; 'R' marks a mutex not in the fixture, or an unlock
 * without a hold. */
static int cs_mutex_event(pthread_mutex_t *mutex, char what, int delta)
{
	struct cs_fixture *f = cs_current;
	char name = cs_mutex_name(f, mutex);
	unsigned *depth = NULL;
	size_t context = CS_POOL;
	if (name >= '0' && name <= '9') {
		depth = &f->table_depth[name - '0'];
	} else if (name >= 'a' && name < cs_label(CS_POOL)) {
		context = (size_t)(name - 'a');
		depth = &f->rename_depth[context];
	}
	if (!depth || (delta < 0 && !*depth)) {
		cs_event('R');
		return 0;
	}
	cs_event(what);
	cs_event(name);
	*depth = delta < 0 ? *depth - 1 : *depth + 1;
	cs_event(cs_digit(cs_count(f)));
	if (context < CS_POOL)
		cs_event(cs_digit(f->contexts[context].rename_cache.num));
	return 0;
}

static int cs_lock(pthread_mutex_t *mutex)
{
	if (!cs_current)
		return pthread_mutex_lock(mutex);
	return cs_mutex_event(mutex, 'L', 1);
}

static int cs_unlock(pthread_mutex_t *mutex)
{
	if (!cs_current)
		return pthread_mutex_unlock(mutex);
	return cs_mutex_event(mutex, 'U', -1);
}

/* 'D', the name, 'p' for private; then the copy. */
static char *cs_dup_name(const char *name, bool private)
{
	struct cs_fixture *f = cs_current;
	if (!f)
		return name && *name ? bstrdup(name) : NULL;
	cs_check_locked(false);
	cs_event('D');
	cs_text(name);
	cs_event(private ? 'p' : 'q');
	char *copy;
	if (name && *name) {
		copy = bstrdup(name);
	} else if (private && !name) {
		copy = NULL;
	} else {
		char unnamed[32];
		snprintf(unnamed, sizeof(unnamed), "__unnamed%04lld", f->unnamed++);
		copy = bstrdup(unnamed);
	}
	cs_text(copy);
	return copy;
}

/* 'd', the table it was given ('t' for the fixture's, '?' otherwise) and
 * the name; then the unique name or '0' when the name is free. */
static char *cs_deduplicate(void *phash, const char *name)
{
	struct cs_fixture *f = cs_current;
	struct obs_context_data *head = phash;
	struct obs_context_data *item = NULL;

	cs_check_locked(true);
	if (!f->quiet) {
		cs_event('d');
		cs_event(head == f->table ? 't' : '?');
		cs_text(name);
	}

	HASH_FIND_STR(head, name, item);
	if (!item) {
		if (!f->quiet)
			cs_event('0');
		return NULL;
	}
	for (int n = 2;; n++) {
		char candidate[64];
		snprintf(candidate, sizeof(candidate), "%s %d", name, n);
		item = NULL;
		HASH_FIND_STR(head, candidate, item);
		if (!item) {
			if (!f->quiet)
				cs_text(candidate);
			return bstrdup(candidate);
		}
	}
}

/* 'W', the level, the message, ';'. */
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void cs_blog(int level, const char *format, ...)
{
	char message[256];
	va_list args;
	if (!cs_current)
		return;
	va_start(args, format);
	vsnprintf(message, sizeof(message), format, args);
	va_end(args);
	cs_check_locked(true);
	cs_event('W');
	cs_event((char)('0' + level / 100));
	for (const char *c = message; *c; c++)
		cs_event(*c);
	cs_event(';');
}

void oracle_obs_context_data_setname(struct obs_context_data *context, const char *name,
				     struct obs_context_names *names);
void oracle_obs_context_data_setname_ht(struct obs_context_data *context, const char *name, void *phead,
					struct obs_context_names *names);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock cs_lock
#define pthread_mutex_unlock cs_unlock
#define blog cs_blog
#define dup_name cs_dup_name
#define obs_context_deduplicate_name cs_deduplicate
#define obs_context_data_setname oracle_obs_context_data_setname
#define obs_context_data_setname_ht oracle_obs_context_data_setname_ht
#include "libobs/obs-context-setname.c.h"
#undef obs_context_data_setname_ht
#undef obs_context_data_setname
/* The setname adapter calls the runtime adapter's dup_name() and
 * obs_context_deduplicate_name(); route them to this fixture's recorders, as
 * the original did before they moved to obs-context-runtime-fields.c.h. */
#define obs_context_runtime_dup_name cs_dup_name
#define obs_context_runtime_deduplicate_name cs_deduplicate

#include "context-setname-fields.inc"
#undef obs_context_runtime_deduplicate_name
#undef obs_context_runtime_dup_name

#undef obs_context_deduplicate_name
#undef dup_name
#undef blog
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static void cs_arm(struct cs_fixture *f, bool registry, bool quiet)
{
	memset(f, 0, sizeof(*f));
	cs_current = f;
	f->registry = registry;
	f->quiet = quiet;
	if (registry)
		oracle_source_registry_use(&f->core);
	for (size_t i = 0; i < CS_POOL; i++) {
		f->contexts[i].private = i >= CS_PRIVATE_FROM;
		f->contexts[i].name = cs_initial[i] ? bstrdup(cs_initial[i]) : NULL;
	}
}

static size_t cs_index(const struct cs_fixture *f, const struct obs_context_data *context)
{
	for (size_t i = 0; i < CS_POOL; i++) {
		if (context == &f->contexts[i])
			return i;
	}
	return CS_POOL;
}

/* '|', the table by next link (context and name), '#' and the count, then
 * per context its stored mutex, its name, its rename cache in '[' ']' and,
 * when listed, 'y' when its name finds it; '.' ends the step. */
static void cs_summary(struct cs_fixture *f)
{
	const struct obs_context_data *context;
	const struct obs_context_data *next = f->table;
	uint64_t place = 0;
	cs_event('|');
	while ((context = f->registry ? oracle_source_registry_ops()->walk(true, &place) : next) != NULL) {
		next = context->hh.next;
		size_t i = cs_index(f, context);
		if (i == CS_POOL) {
			cs_event('?');
			break;
		}
		cs_event(cs_label(i));
		cs_text(context->name);
	}
	cs_event('#');
	cs_event(cs_digit(cs_count(f)));
	for (size_t i = 0; i < CS_POOL; i++) {
		context = &f->contexts[i];
		cs_event(cs_mutex_name(f, context->mutex));
		cs_text(context->name);
		cs_event('[');
		for (size_t n = 0; n < context->rename_cache.num; n++)
			cs_text(context->rename_cache.array[n]);
		cs_event(']');
		if (f->listed[i] && context->name) {
			cs_event(cs_find(f, context->name) == context ? 'y' : 'n');
		}
	}
	cs_event('.');
}

static void cs_disarm(struct cs_fixture *f)
{
	if (f->registry)
		oracle_source_registry_end();
	HASH_CLEAR(hh, f->table);
	for (size_t i = 0; i < CS_POOL; i++) {
		struct obs_context_data *context = &f->contexts[i];
		bfree(context->name);
		for (size_t n = 0; n < context->rename_cache.num; n++)
			bfree(context->rename_cache.array[n]);
		da_free(context->rename_cache);
	}
	cs_current = NULL;
}

static const char *cs_requested(const struct obs_context_data *context, unsigned choice)
{
	return choice == CS_OWN ? context->name : cs_choices[choice];
}

/* 'N', the old and the new name the rename handed out. */
static void cs_names(const struct obs_context_names *names)
{
	if (!names)
		return;
	cs_event('N');
	cs_text(names->prev_name);
	cs_text(names->new_name);
}

static void cs_step(struct cs_fixture *f, cs_setname_fn setname, cs_setname_ht_fn setname_ht,
		    const struct oracle_cs_op *op)
{
	size_t i = op->context % CS_POOL;
	struct obs_context_data *context = &f->contexts[i];
	unsigned choice = op->arg % CS_CHOICES;
	struct obs_context_names names = {0};
	/* A context with an odd index does not ask for the names. */
	struct obs_context_names *wanted = i % 2 ? NULL : &names;

	cs_event('>');
	cs_event((char)('0' + op->kind));
	cs_event(cs_label(i));
	switch (op->kind) {
	case CS_SETNAME:
		cs_event(cs_digit(choice));
		setname(context, cs_requested(context, choice), wanted);
		cs_names(wanted);
		break;
	case CS_SETNAME_HT: {
		const char *name = cs_requested(context, choice);
		cs_event(cs_digit(choice));
		if (!f->listed[i] || (!name && context->private)) {
			cs_event('-');
			return;
		}
		setname_ht(context, name, cs_table(f), wanted);
		cs_names(wanted);
		break;
	}
	case CS_INSERT:
		if (f->listed[i] || !context->name) {
			cs_event('-');
			return;
		}
		context->mutex = &f->mutexes[op->arg & 1];
		if (f->registry)
			oracle_source_registry_ops()->insert(true, context, context->name);
		else
			HASH_ADD_STR(f->table, name, context);
		f->listed[i] = true;
		break;
	case CS_REMOVE:
		if (!f->listed[i]) {
			cs_event('-');
			return;
		}
		if (f->registry)
			oracle_source_registry_ops()->remove(true, context);
		else
			HASH_DEL(f->table, context);
		f->listed[i] = false;
		break;
	default:
		cs_event('-');
		return;
	}
	cs_summary(f);
}

/* Runs `count` steps with the original (NULL candidates) or the candidates
 * and copies the trace, NUL-terminated, into `out`; returns its length, or
 * SIZE_MAX when out of memory. A mutex left held ends the trace with '!'.
 * With `sources`, the candidates get the table of the core's public sources, so
 * they use the registry; both traces are then without what only a hash table
 * has. */
size_t oracle_context_setname_run(cs_setname_fn setname, cs_setname_ht_fn setname_ht, const struct oracle_cs_op *ops,
				  size_t count, bool sources, char *out, size_t cap);
size_t oracle_context_setname_run(cs_setname_fn setname, cs_setname_ht_fn setname_ht, const struct oracle_cs_op *ops,
				  size_t count, bool sources, char *out, size_t cap)
{
	struct cs_fixture *f = malloc(sizeof(*f));
	if (!f)
		return SIZE_MAX;
	cs_arm(f, sources && setname_ht, sources);
	for (size_t i = 0; i < count; i++)
		cs_step(f, setname ? setname : oracle_obs_context_data_setname,
			setname_ht ? setname_ht : oracle_obs_context_data_setname_ht, &ops[i]);
	for (size_t i = 0; i < CS_MUTEXES; i++) {
		if (f->table_depth[i])
			cs_event('!');
	}
	for (size_t i = 0; i < CS_POOL; i++) {
		if (f->rename_depth[i])
			cs_event('!');
	}
	size_t len = f->trace_len < cap ? f->trace_len : (cap ? cap - 1 : 0);
	if (cap) {
		memcpy(out, f->trace, len);
		out[len] = '\0';
	}
	cs_disarm(f);
	free(f);
	return len;
}

/* The size, alignment and field offsets of struct obs_context_names. */
void oracle_context_names_layout(size_t *layout);
void oracle_context_names_layout(size_t *layout)
{
	layout[0] = sizeof(struct obs_context_names);
	layout[1] = _Alignof(struct obs_context_names);
	layout[2] = offsetof(struct obs_context_names, prev_name);
	layout[3] = offsetof(struct obs_context_names, new_name);
}
