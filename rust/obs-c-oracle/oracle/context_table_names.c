/* Original context name pair (#6398) and the real-header adapters of
 * obs-context-table-names-fields.c.h on one recording fixture. Under cargo
 * test these adapters are the only definitions of their real names, so the
 * Rust shims reach this fixture.
 *
 * The fixture holds a pool of real struct obs_context_data, one real
 * uthash name table (hh) and two mutexes. The mutex calls only record which
 * mutex is held and the table's size, so a table change on the wrong side
 * of a lock or unlock shows; obs_context_deduplicate_name(), bfree of a
 * context's name and blog() go to recorders: the deduplication looks the
 * name up in the table it is given and hands out "<name> <n>" from 2 up,
 * the first free one, and the log keeps the level and the formatted
 * message. Each step of a case runs one insert or remove, then appends the
 * table: each entry in next-link order with its name, the count, each
 * context's stored mutex and name and, for a context in the table, whether
 * its name finds it. A deduplication, free or warning outside any lock is
 * marked. The probe runs a case with the original or with a candidate and
 * returns the trace, so two runs compare as strings.
 *
 * A step that would break the C's contract (inserting a context already in
 * the table, removing one that is not, or a NULL table or mutex for a
 * context in the table, which the shipped C dereferences) is skipped and
 * marked, the same way for both runs. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CN_POOL 6
#define CN_MUTEXES 2
#define CN_NAMES 3
#define CN_TRACE 32768

static const char *const cn_names[CN_NAMES] = {"A", "A 2", "B"};

enum cn_kind {
	/* arg: bit 0 the mutex, bits 1-2 the name (CN_NAMES: keep its own). */
	CN_INSERT = 0,
	/* arg: bit 0 the mutex. */
	CN_REMOVE = 1,
	CN_REMOVE_NULL_CONTEXT = 2,
	/* A context never inserted; arg: bit 0 the mutex, bit 1 a NULL table,
	 * bit 2 a NULL mutex. */
	CN_REMOVE_NEVER_ADDED = 3,
};

struct oracle_cn_op {
	uint8_t kind;
	uint8_t context;
	uint8_t arg;
};

typedef void (*cn_fn)(struct obs_context_data *, pthread_mutex_t *, void *);

struct cn_fixture {
	pthread_mutex_t mutexes[CN_MUTEXES];
	struct obs_context_data *table;
	struct obs_context_data contexts[CN_POOL];
	bool listed[CN_POOL];
	bool ever[CN_POOL];
	unsigned depth[CN_MUTEXES];
	char trace[CN_TRACE];
	size_t trace_len;
};

#if defined(_MSC_VER)
static __declspec(thread) struct cn_fixture *cn_current;
#else
static _Thread_local struct cn_fixture *cn_current;
#endif

static void cn_event(char value)
{
	struct cn_fixture *f = cn_current;
	if (f->trace_len + 1 < sizeof(f->trace)) {
		f->trace[f->trace_len++] = value;
		f->trace[f->trace_len] = '\0';
	}
}

static void cn_text(const char *text)
{
	if (!text) {
		cn_event('~');
		return;
	}
	cn_event('"');
	while (*text)
		cn_event(*text++);
	cn_event('"');
}

static char cn_label(size_t index)
{
	return (char)('a' + (int)index);
}

static char cn_mutex_name(const struct cn_fixture *f, const pthread_mutex_t *mutex)
{
	for (size_t i = 0; i < CN_MUTEXES; i++) {
		if (mutex == &f->mutexes[i])
			return (char)('0' + (int)i);
	}
	return mutex ? '?' : '-';
}

/* 'X' marks a step without any table mutex held. */
static void cn_check_locked(void)
{
	struct cn_fixture *f = cn_current;
	for (size_t i = 0; i < CN_MUTEXES; i++) {
		if (f->depth[i])
			return;
	}
	cn_event('X');
}

/* 'L', the mutex and the table's size; 'R' marks a mutex not in the
 * fixture. */
static int cn_lock(pthread_mutex_t *mutex)
{
	struct cn_fixture *f = cn_current;
	char name = cn_mutex_name(f, mutex);
	if (name < '0' || name > '9') {
		cn_event('R');
		return 0;
	}
	cn_event('L');
	cn_event(name);
	f->depth[name - '0']++;
	cn_event((char)('0' + (int)HASH_CNT(hh, f->table)));
	return 0;
}

/* 'U', the mutex and the table's size; 'R' marks an unlock without a
 * hold. */
static int cn_unlock(pthread_mutex_t *mutex)
{
	struct cn_fixture *f = cn_current;
	char name = cn_mutex_name(f, mutex);
	if (name < '0' || name > '9' || !f->depth[name - '0']) {
		cn_event('R');
		return 0;
	}
	cn_event('U');
	cn_event(name);
	f->depth[name - '0']--;
	cn_event((char)('0' + (int)HASH_CNT(hh, f->table)));
	return 0;
}

/* 'f' and the context whose current name it is; 'T' for any other block
 * (the table's own). */
static void cn_bfree(void *ptr)
{
	struct cn_fixture *f = cn_current;
	size_t i = 0;
	while (i < CN_POOL && !(ptr && f->contexts[i].name == ptr))
		i++;
	if (i < CN_POOL) {
		cn_check_locked();
		cn_event('f');
		cn_event(cn_label(i));
	} else {
		cn_event('T');
	}
	bfree(ptr);
}

/* 'd', the table it was given ('t' for the fixture's, '?' otherwise) and
 * the name; then the unique name or '0' when the name is free. */
static char *cn_deduplicate(void *phash, const char *name)
{
	struct cn_fixture *f = cn_current;
	struct obs_context_data *head = phash;
	struct obs_context_data *item = NULL;

	cn_check_locked();
	cn_event('d');
	cn_event(head == f->table ? 't' : '?');
	cn_text(name);

	HASH_FIND_STR(head, name, item);
	if (!item) {
		cn_event('0');
		return NULL;
	}
	for (int n = 2;; n++) {
		char candidate[64];
		snprintf(candidate, sizeof(candidate), "%s %d", name, n);
		item = NULL;
		HASH_FIND_STR(head, candidate, item);
		if (!item) {
			cn_text(candidate);
			return bstrdup(candidate);
		}
	}
}

/* 'W', the level, the message, ';'. */
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void cn_blog(int level, const char *format, ...)
{
	char message[256];
	va_list args;
	va_start(args, format);
	vsnprintf(message, sizeof(message), format, args);
	va_end(args);
	cn_check_locked();
	cn_event('W');
	cn_event((char)('0' + level / 100));
	for (const char *c = message; *c; c++)
		cn_event(*c);
	cn_event(';');
}

void oracle_obs_context_data_insert_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *pfirst);
void oracle_obs_context_data_remove_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *phead);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock cn_lock
#define pthread_mutex_unlock cn_unlock
#define bfree cn_bfree
#define blog cn_blog
#define obs_context_deduplicate_name cn_deduplicate
/* The shipped RelWithDebInfo build has NDEBUG: the asserts are not there. */
#pragma push_macro("assert")
#undef assert
#define assert(expr) ((void)0)
#define obs_context_data_insert_name oracle_obs_context_data_insert_name
#define obs_context_data_remove_name oracle_obs_context_data_remove_name
#include "libobs/obs-context-table-names.c.h"
#undef obs_context_data_remove_name
#undef obs_context_data_insert_name
#undef assert
#pragma pop_macro("assert")
/* The table-names adapter calls the runtime adapter's
 * obs_context_deduplicate_name(); route it to this fixture's recorder, as the
 * original did before it moved to obs-context-runtime-fields.c.h. */
#define obs_context_runtime_deduplicate_name cn_deduplicate

#include "context-table-names-fields.inc"
#undef obs_context_runtime_deduplicate_name

#undef obs_context_deduplicate_name
#undef blog
#undef bfree
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static void cn_arm(struct cn_fixture *f)
{
	memset(f, 0, sizeof(*f));
	cn_current = f;
	for (size_t i = 0; i < CN_POOL; i++)
		f->contexts[i].name = bstrdup(cn_names[i % CN_NAMES]);
}

static size_t cn_index(const struct cn_fixture *f, const struct obs_context_data *context)
{
	for (size_t i = 0; i < CN_POOL; i++) {
		if (context == &f->contexts[i])
			return i;
	}
	return CN_POOL;
}

/* '|', the table by next link (context and name), '#' and the count, then
 * per context its stored mutex, its name and, when listed, 'y' when its
 * name finds it; '.' ends the step. */
static void cn_summary(struct cn_fixture *f)
{
	struct obs_context_data *head = f->table;
	cn_event('|');
	for (struct obs_context_data *context = head; context; context = context->hh.next) {
		size_t i = cn_index(f, context);
		if (i == CN_POOL) {
			cn_event('?');
			break;
		}
		cn_event(cn_label(i));
		cn_text(context->name);
	}
	cn_event('#');
	cn_event((char)('0' + (int)HASH_CNT(hh, head)));
	for (size_t i = 0; i < CN_POOL; i++) {
		struct obs_context_data *context = &f->contexts[i];
		cn_event(cn_mutex_name(f, context->mutex));
		cn_text(context->name);
		if (f->listed[i]) {
			struct obs_context_data *found = NULL;
			HASH_FIND_STR(head, context->name, found);
			cn_event(found == context ? 'y' : 'n');
		}
	}
	cn_event('.');
}

static void cn_disarm(struct cn_fixture *f)
{
	HASH_CLEAR(hh, f->table);
	for (size_t i = 0; i < CN_POOL; i++)
		bfree(f->contexts[i].name);
	cn_current = NULL;
}

static void cn_step(struct cn_fixture *f, cn_fn insert, cn_fn remove, const struct oracle_cn_op *op)
{
	size_t i = op->context % CN_POOL;
	struct obs_context_data *context = &f->contexts[i];
	pthread_mutex_t *mutex = &f->mutexes[op->arg & 1];

	cn_event('>');
	cn_event((char)('0' + op->kind));
	cn_event(cn_label(i));
	switch (op->kind) {
	case CN_INSERT: {
		if (f->listed[i]) {
			cn_event('-');
			return;
		}
		unsigned name = (op->arg >> 1) & 3;
		if (name < CN_NAMES) {
			bfree(context->name);
			context->name = bstrdup(cn_names[name]);
		}
		insert(context, mutex, &f->table);
		f->listed[i] = true;
		f->ever[i] = true;
		break;
	}
	case CN_REMOVE:
		if (!f->listed[i]) {
			cn_event('-');
			return;
		}
		remove(context, mutex, &f->table);
		f->listed[i] = false;
		break;
	case CN_REMOVE_NULL_CONTEXT:
		remove(NULL, mutex, &f->table);
		break;
	case CN_REMOVE_NEVER_ADDED:
		/* After a removal the context's hh.tbl is left as it was; only a
		 * context never added has it zeroed. */
		if (f->ever[i]) {
			cn_event('-');
			return;
		}
		remove(context, (op->arg & 4) ? NULL : mutex, (op->arg & 2) ? NULL : (void *)&f->table);
		break;
	default:
		cn_event('-');
		return;
	}
	cn_summary(f);
}

/* Runs `count` steps with the original (NULL candidates) or the candidates
 * and copies the trace, NUL-terminated, into `out`; returns its length, or
 * SIZE_MAX when out of memory. A mutex left held ends the trace with '!'. */
size_t oracle_context_table_names_run(cn_fn insert, cn_fn remove, const struct oracle_cn_op *ops, size_t count,
				      char *out, size_t cap);
size_t oracle_context_table_names_run(cn_fn insert, cn_fn remove, const struct oracle_cn_op *ops, size_t count,
				      char *out, size_t cap)
{
	struct cn_fixture *f = malloc(sizeof(*f));
	if (!f)
		return SIZE_MAX;
	cn_arm(f);
	for (size_t i = 0; i < count; i++)
		cn_step(f, insert ? insert : oracle_obs_context_data_insert_name,
			remove ? remove : oracle_obs_context_data_remove_name, &ops[i]);
	for (size_t i = 0; i < CN_MUTEXES; i++) {
		if (f->depth[i])
			cn_event('!');
	}
	size_t len = f->trace_len < cap ? f->trace_len : (cap ? cap - 1 : 0);
	if (cap) {
		memcpy(out, f->trace, len);
		out[len] = '\0';
	}
	cn_disarm(f);
	free(f);
	return len;
}
