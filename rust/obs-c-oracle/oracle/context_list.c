/* Original context list trio (#6387) and the real-header adapters of
 * obs-context-list-fields.c.h on one fixture. Under cargo test these
 * adapters are the only definitions of their real names, so the Rust shims
 * reach real struct obs_context_data fields and real pthread mutexes.
 *
 * A fixture holds real contexts, list heads and list mutexes. The test
 * applies the same operations with the original C or the Rust shims and
 * compares a snapshot of every context's mutex, prev_next and next and every
 * head, written as indices into the fixture so two fixtures compare equal. */
#define _NO_CRT_STDIO_INLINE
#define obs_context_data_insert oracle_obs_context_data_insert
#define obs_context_data_remove oracle_obs_context_data_remove
#define obs_context_wait oracle_obs_context_wait
#include "libobs/obs-context-list.c.h"
#undef obs_context_wait
#undef obs_context_data_remove
#undef obs_context_data_insert
#include "context_list_fields.inc"
#include <stdint.h>
#include <stdlib.h>

#define CL_LISTS 2
#define CL_CONTEXTS 8
#define CL_NONE (-1)

struct cl_fixture {
	pthread_mutex_t mutexes[CL_LISTS];
	struct obs_context_data *heads[CL_LISTS];
	struct obs_context_data contexts[CL_CONTEXTS];
};

/* One context's list fields, and the heads, as fixture indices: a mutex is
 * its list, a slot is a list head (0..CL_LISTS-1) or CL_LISTS + the index of
 * the context whose next it is. */
struct cl_snapshot {
	int32_t heads[CL_LISTS];
	int32_t mutex[CL_CONTEXTS];
	int32_t prev_next[CL_CONTEXTS];
	int32_t next[CL_CONTEXTS];
};

typedef void (*cl_insert_fn)(struct obs_context_data *, pthread_mutex_t *, void *);
typedef void (*cl_context_fn)(struct obs_context_data *);

void *oracle_context_list_new(void);
void oracle_context_list_free(void *fixture);
void oracle_context_list_insert(void *fixture, cl_insert_fn candidate, uint32_t context, uint32_t list);
void oracle_context_list_remove(void *fixture, cl_context_fn candidate, uint32_t context, bool null_context);
void oracle_context_list_wait(void *fixture, cl_context_fn candidate, uint32_t context);
void oracle_context_list_snapshot(const void *fixture, struct cl_snapshot *out);
void oracle_context_list_hold(void *fixture, uint32_t list, bool hold);
uint32_t oracle_context_list_counts(size_t index);

uint32_t oracle_context_list_counts(size_t index)
{
	const uint32_t counts[] = {CL_LISTS, CL_CONTEXTS};
	return index < 2 ? counts[index] : 0;
}

void *oracle_context_list_new(void)
{
	struct cl_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		return NULL;
	for (size_t i = 0; i < CL_LISTS; i++) {
		if (pthread_mutex_init(&f->mutexes[i], NULL) != 0)
			abort();
	}
	return f;
}

void oracle_context_list_free(void *fixture)
{
	struct cl_fixture *f = fixture;
	for (size_t i = 0; i < CL_LISTS; i++)
		pthread_mutex_destroy(&f->mutexes[i]);
	free(f);
}

void oracle_context_list_insert(void *fixture, cl_insert_fn candidate, uint32_t context, uint32_t list)
{
	struct cl_fixture *f = fixture;
	cl_insert_fn insert = candidate ? candidate : oracle_obs_context_data_insert;
	insert(&f->contexts[context], &f->mutexes[list], &f->heads[list]);
}

void oracle_context_list_remove(void *fixture, cl_context_fn candidate, uint32_t context, bool null_context)
{
	struct cl_fixture *f = fixture;
	cl_context_fn remove = candidate ? candidate : oracle_obs_context_data_remove;
	remove(null_context ? NULL : &f->contexts[context]);
}

void oracle_context_list_wait(void *fixture, cl_context_fn candidate, uint32_t context)
{
	struct cl_fixture *f = fixture;
	cl_context_fn wait = candidate ? candidate : oracle_obs_context_wait;
	wait(&f->contexts[context]);
}

/* Lock or unlock a list's mutex from the test, to show wait blocks. */
void oracle_context_list_hold(void *fixture, uint32_t list, bool hold)
{
	struct cl_fixture *f = fixture;
	if (hold)
		pthread_mutex_lock(&f->mutexes[list]);
	else
		pthread_mutex_unlock(&f->mutexes[list]);
}

static int32_t cl_context_index(const struct cl_fixture *f, const struct obs_context_data *context)
{
	for (int32_t i = 0; i < CL_CONTEXTS; i++) {
		if (context == &f->contexts[i])
			return i;
	}
	return context ? -2 : CL_NONE;
}

static int32_t cl_mutex_index(const struct cl_fixture *f, const pthread_mutex_t *mutex)
{
	for (int32_t i = 0; i < CL_LISTS; i++) {
		if (mutex == &f->mutexes[i])
			return i;
	}
	return mutex ? -2 : CL_NONE;
}

static int32_t cl_slot_index(const struct cl_fixture *f, struct obs_context_data *const *slot)
{
	for (int32_t i = 0; i < CL_LISTS; i++) {
		if (slot == &f->heads[i])
			return i;
	}
	for (int32_t i = 0; i < CL_CONTEXTS; i++) {
		if (slot == &f->contexts[i].next)
			return CL_LISTS + i;
	}
	return slot ? -2 : CL_NONE;
}

void oracle_context_list_snapshot(const void *fixture, struct cl_snapshot *out)
{
	const struct cl_fixture *f = fixture;
	for (size_t i = 0; i < CL_LISTS; i++)
		out->heads[i] = cl_context_index(f, f->heads[i]);
	for (size_t i = 0; i < CL_CONTEXTS; i++) {
		const struct obs_context_data *c = &f->contexts[i];
		out->mutex[i] = cl_mutex_index(f, c->mutex);
		out->prev_next[i] = cl_slot_index(f, c->prev_next);
		out->next[i] = cl_context_index(f, c->next);
	}
}
