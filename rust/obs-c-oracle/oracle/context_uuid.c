/* Original context UUID pair (#6394) and the real-header adapters of
 * obs-context-uuid-fields.c.h on one recording fixture. Under cargo test
 * these adapters are the only definitions of their real names, so the Rust
 * shims reach this fixture.
 *
 * The fixture holds a pool of real struct obs_context_data, one real
 * uthash uuid table (hh_uuid) and two mutexes. The mutex calls only record
 * which mutex is held and the table's size, so a table change on the wrong
 * side of a lock or unlock shows; bfree of a context's uuid,
 * os_generate_uuid() and
 * blog() go to recorders: the generator hands out a numbered, well formed
 * uuid, the same sequence for every run, and the log keeps the level and
 * the formatted message. Each step of a case runs one insert or remove,
 * then appends the table: each entry in next-link order with its uuid, the
 * count, each context's stored mutex and, for a context in the table,
 * whether its uuid finds it. A free, generation or warning outside any
 * lock is marked. The probe runs a case with the original or with a
 * candidate and returns the trace, so two runs compare as strings.
 *
 * A step that would break the C's contract (inserting a context already in
 * the table, removing one that is not) is skipped and marked, the same way
 * for both runs. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include "source_registry.h"
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CU_POOL 6
#define CU_MUTEXES 2
#define CU_UUIDS 3
#define CU_TRACE 16384
#define CU_UUID (UUID_STR_LENGTH + 1)

enum cu_kind {
	/* arg: bit 0 the mutex, bits 1-2 the uuid (CU_UUIDS: keep its own). */
	CU_INSERT = 0,
	/* arg: bit 0 the mutex. */
	CU_REMOVE = 1,
	CU_REMOVE_NULL_CONTEXT = 2,
	CU_REMOVE_NULL_TABLE = 3,
	/* An unlisted context whose uuid is dropped first. */
	CU_REMOVE_NO_UUID = 4,
};

struct oracle_cu_op {
	uint8_t kind;
	uint8_t context;
	uint8_t arg;
};

typedef void (*cu_insert_fn)(struct obs_context_data *, pthread_mutex_t *, void *);
typedef void (*cu_remove_fn)(struct obs_context_data *, pthread_mutex_t *, void *);

struct cu_fixture {
	pthread_mutex_t mutexes[CU_MUTEXES];
	/* The original's table; the registry's name is the address of the core's
	 * own table head (source_registry.h). */
	struct obs_context_data *table;
	struct obs_core core;
	bool registry;
	/* Leave out what only a hash table has: the frees of its own blocks and
	 * the deduplication with its head. */
	bool quiet;
	struct obs_context_data contexts[CU_POOL];
	bool listed[CU_POOL];
	unsigned depth[CU_MUTEXES];
	unsigned generated;
	char trace[CU_TRACE];
	size_t trace_len;
};

#if defined(_MSC_VER)
static __declspec(thread) struct cu_fixture *cu_current;
#else
static _Thread_local struct cu_fixture *cu_current;
#endif

static void cu_event(char value)
{
	struct cu_fixture *f = cu_current;
	if (f->trace_len + 1 < sizeof(f->trace)) {
		f->trace[f->trace_len++] = value;
		f->trace[f->trace_len] = '\0';
	}
}

static void cu_text(const char *text)
{
	while (*text)
		cu_event(*text++);
}

static char cu_name(size_t index)
{
	return (char)('A' + (int)index);
}

static size_t cu_count(const struct cu_fixture *f)
{
	return f->registry ? oracle_source_registry_count(false) : HASH_CNT(hh_uuid, f->table);
}

/* What the code under test gets as its table. */
static void *cu_table(struct cu_fixture *f)
{
	return f->registry ? (void *)&f->core.data.sources : (void *)&f->table;
}

static struct obs_context_data *cu_find(const struct cu_fixture *f, const char *key)
{
	struct obs_context_data *found = NULL;
	if (f->registry)
		return oracle_source_registry_ops()->find(false, key);
	HASH_FIND_UUID(f->table, key, found);
	return found;
}

static char cu_mutex_name(const struct cu_fixture *f, const pthread_mutex_t *mutex)
{
	for (size_t i = 0; i < CU_MUTEXES; i++) {
		if (mutex == &f->mutexes[i])
			return (char)('0' + (int)i);
	}
	return mutex ? '?' : '-';
}

/* 'X' marks a step without any table mutex held. */
static void cu_check_locked(void)
{
	struct cu_fixture *f = cu_current;
	for (size_t i = 0; i < CU_MUTEXES; i++) {
		if (f->depth[i])
			return;
	}
	cu_event('X');
}

/* 'L', the mutex and the table's size; 'R' marks a mutex not in the
 * fixture. */
static int cu_lock(pthread_mutex_t *mutex)
{
	struct cu_fixture *f = cu_current;
	char name = cu_mutex_name(f, mutex);
	if (name < '0' || name > '9') {
		cu_event('R');
		return 0;
	}
	cu_event('L');
	cu_event(name);
	f->depth[name - '0']++;
	cu_event((char)('0' + (int)cu_count(f)));
	return 0;
}

/* 'U', the mutex and the table's size; 'R' marks an unlock without a
 * hold. */
static int cu_unlock(pthread_mutex_t *mutex)
{
	struct cu_fixture *f = cu_current;
	char name = cu_mutex_name(f, mutex);
	if (name < '0' || name > '9' || !f->depth[name - '0']) {
		cu_event('R');
		return 0;
	}
	cu_event('U');
	cu_event(name);
	f->depth[name - '0']--;
	cu_event((char)('0' + (int)cu_count(f)));
	return 0;
}

/* 'f' and the context whose current uuid it is; 'T' for any other block
 * (the table's own). */
static void cu_bfree(void *ptr)
{
	struct cu_fixture *f = cu_current;
	size_t i = 0;
	while (i < CU_POOL && !(ptr && f->contexts[i].uuid == ptr))
		i++;
	if (i < CU_POOL) {
		cu_check_locked();
		cu_event('f');
		cu_event(cu_name(i));
	} else if (!f->quiet) {
		cu_event('T');
	}
	bfree(ptr);
}

static void cu_hex(char *out, size_t digits, unsigned value)
{
	static const char hex[] = "0123456789abcdef";
	for (size_t i = digits; i > 0; i--) {
		out[i - 1] = hex[value & 0xf];
		value >>= 4;
	}
}

/* A well formed uuid: `tag` repeated in the first group, `n` in the last. */
static char *cu_format(char tag, unsigned n)
{
	char *uuid = bmalloc(CU_UUID);
	memcpy(uuid, "00000000-0000-4000-8000-000000000000", CU_UUID);
	memset(uuid, tag, 8);
	cu_hex(uuid + 24, 12, n);
	return uuid;
}

/* 'g' and the number handed out. */
static char *cu_generate(void)
{
	struct cu_fixture *f = cu_current;
	cu_check_locked();
	unsigned n = ++f->generated;
	cu_event('g');
	cu_event((char)('0' + (int)(n % 10)));
	return cu_format('b', n);
}

/* 'W', the level, the message, ';'. */
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void cu_blog(int level, const char *format, ...)
{
	char message[256];
	va_list args;
	va_start(args, format);
	vsnprintf(message, sizeof(message), format, args);
	va_end(args);
	cu_check_locked();
	cu_event('W');
	cu_event((char)('0' + level / 100));
	cu_text(message);
	cu_event(';');
}

void oracle_obs_context_data_insert_uuid(struct obs_context_data *context, pthread_mutex_t *mutex, void *pfirst_uuid);
void oracle_obs_context_data_remove_uuid(struct obs_context_data *context, pthread_mutex_t *mutex, void *puuid_head);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock cu_lock
#define pthread_mutex_unlock cu_unlock
#define bfree cu_bfree
#define os_generate_uuid cu_generate
#define blog cu_blog
/* The shipped RelWithDebInfo build has NDEBUG: remove's assert(uuid_head)
 * is not there, and a NULL table returns. */
#pragma push_macro("assert")
#undef assert
#define assert(expr) ((void)0)
#define obs_context_data_insert_uuid oracle_obs_context_data_insert_uuid
#define obs_context_data_remove_uuid oracle_obs_context_data_remove_uuid
#include "libobs/obs-context-uuid.c.h"
#undef obs_context_data_remove_uuid
#undef obs_context_data_insert_uuid
#undef assert
#pragma pop_macro("assert")
#include "context-uuid-fields.inc"
#undef blog
#undef os_generate_uuid
#undef bfree
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static void cu_arm(struct cu_fixture *f, bool registry, bool quiet)
{
	memset(f, 0, sizeof(*f));
	cu_current = f;
	f->registry = registry;
	f->quiet = quiet;
	if (registry)
		oracle_source_registry_use(&f->core);
	for (size_t i = 0; i < CU_POOL; i++)
		f->contexts[i].uuid = cu_format('a', (unsigned)(i % CU_UUIDS));
}

static size_t cu_index(const struct cu_fixture *f, const struct obs_context_data *context)
{
	for (size_t i = 0; i < CU_POOL; i++) {
		if (context == &f->contexts[i])
			return i;
	}
	return CU_POOL;
}

static void cu_uuid_label(const char *uuid)
{
	if (!uuid) {
		cu_event('~');
		return;
	}
	cu_event(uuid[0]);
	cu_event(uuid[35]);
}

/* '|', the table by next link (context and uuid), '#' and the count, then
 * per context its stored mutex and, when listed, 'y' when its uuid finds
 * it; '.' ends the step. */
static void cu_summary(struct cu_fixture *f)
{
	const struct obs_context_data *context;
	const struct obs_context_data *next = f->table;
	uint64_t place = 0;
	cu_event('|');
	while ((context = f->registry ? oracle_source_registry_ops()->walk(false, &place) : next) != NULL) {
		next = context->hh_uuid.next;
		size_t i = cu_index(f, context);
		if (i == CU_POOL) {
			cu_event('?');
			break;
		}
		cu_event(cu_name(i));
		cu_uuid_label(context->uuid);
	}
	cu_event('#');
	cu_event((char)('0' + (int)cu_count(f)));
	for (size_t i = 0; i < CU_POOL; i++) {
		context = &f->contexts[i];
		cu_event(cu_mutex_name(f, context->mutex));
		if (f->listed[i]) {
			cu_event(cu_find(f, context->uuid) == context ? 'y' : 'n');
		}
	}
	cu_event('.');
}

static void cu_disarm(struct cu_fixture *f)
{
	if (f->registry)
		oracle_source_registry_end();
	HASH_CLEAR(hh_uuid, f->table);
	for (size_t i = 0; i < CU_POOL; i++)
		bfree((void *)(uintptr_t)f->contexts[i].uuid);
	cu_current = NULL;
}

static void cu_step(struct cu_fixture *f, cu_insert_fn insert, cu_remove_fn remove, const struct oracle_cu_op *op)
{
	size_t i = op->context % CU_POOL;
	struct obs_context_data *context = &f->contexts[i];
	pthread_mutex_t *mutex = &f->mutexes[op->arg & 1];

	cu_event('>');
	cu_event((char)('0' + op->kind));
	cu_event(cu_name(i));
	switch (op->kind) {
	case CU_INSERT: {
		if (f->listed[i]) {
			cu_event('-');
			return;
		}
		unsigned uuid = (op->arg >> 1) & 3;
		if (uuid < CU_UUIDS || !context->uuid) {
			bfree((void *)(uintptr_t)context->uuid);
			context->uuid = cu_format('a', uuid % CU_UUIDS);
		}
		insert(context, mutex, cu_table(f));
		f->listed[i] = true;
		break;
	}
	case CU_REMOVE:
		if (!f->listed[i]) {
			cu_event('-');
			return;
		}
		remove(context, mutex, cu_table(f));
		f->listed[i] = false;
		break;
	case CU_REMOVE_NULL_CONTEXT:
		remove(NULL, mutex, cu_table(f));
		break;
	case CU_REMOVE_NULL_TABLE:
		remove(context, mutex, NULL);
		break;
	case CU_REMOVE_NO_UUID:
		if (f->listed[i]) {
			cu_event('-');
			return;
		}
		bfree((void *)(uintptr_t)context->uuid);
		context->uuid = NULL;
		remove(context, mutex, cu_table(f));
		break;
	default:
		cu_event('-');
		return;
	}
	cu_summary(f);
}

/* Runs `count` steps with the original (NULL candidates) or the candidates
 * and copies the trace, NUL-terminated, into `out`; returns its length, or
 * SIZE_MAX when out of memory. A mutex left held ends the trace with '!'.
 * With `sources`, the candidates get the table of the core's sources, so they
 * use the registry; both traces are then without what only a hash table has. */
size_t oracle_context_uuid_run(cu_insert_fn insert, cu_remove_fn remove, const struct oracle_cu_op *ops, size_t count,
			       bool sources, char *out, size_t cap);
size_t oracle_context_uuid_run(cu_insert_fn insert, cu_remove_fn remove, const struct oracle_cu_op *ops, size_t count,
			       bool sources, char *out, size_t cap)
{
	struct cu_fixture *f = malloc(sizeof(*f));
	if (!f)
		return SIZE_MAX;
	cu_arm(f, sources && insert, sources);
	for (size_t i = 0; i < count; i++)
		cu_step(f, insert ? insert : oracle_obs_context_data_insert_uuid,
			remove ? remove : oracle_obs_context_data_remove_uuid, &ops[i]);
	for (size_t i = 0; i < CU_MUTEXES; i++) {
		if (f->depth[i])
			cu_event('!');
	}
	size_t len = f->trace_len < cap ? f->trace_len : (cap ? cap - 1 : 0);
	if (cap) {
		memcpy(out, f->trace, len);
		out[len] = '\0';
	}
	cu_disarm(f);
	free(f);
	return len;
}
