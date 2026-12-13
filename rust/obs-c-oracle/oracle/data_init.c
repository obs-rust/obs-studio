/* Original obs_init_data() (#6539), renamed oracle_obs_init_data, and the
 * real-named adapters of obs-core-data-init-fields.c.h (under cargo test the
 * only definitions of their names), on one recording fixture core: a real
 * struct obs_core filled with 0x5a. Both sides reach the same recording
 * stand-ins for every call the original makes: pthread_mutex_init_value
 * (which mutex; the real one then runs, so its bytes are compared too), the
 * recursive mutex init (which mutex; the setup says which one fails) and
 * obs_data_create (a marker object). No mutex is really made: the stand-ins
 * only record.
 *
 * The probe runs the original and a candidate from the same core and
 * reports, instead of aborting, any difference in the result, the step log
 * or the bytes of the whole core afterwards, so mutants are observable.
 * Excluded: a dead core (the original reads it unchecked). The real mutexes
 * and private data are the unchanged Tier 2 (the startup and shutdown
 * tests). No intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define ODI_EVENTS 24

/* One call, field by field (never compared as bytes). */
struct odi_event {
	char kind;
	int32_t a;
};

struct odi_log {
	size_t count;
	struct odi_event events[ODI_EVENTS];
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct obs_core *odi_obs;
static _Thread_local struct odi_log odi_log;
/* Bit n set: the n-th mutex of the original's order fails. */
static _Thread_local uint32_t odi_fail;

/* A non-NULL private data object, only compared. */
static char odi_private_storage;
#define ODI_PRIVATE ((obs_data_t *)&odi_private_storage)

static struct odi_event *odi_push(char kind)
{
	static _Thread_local struct odi_event overflow;
	if (odi_log.count >= ODI_EVENTS) {
		odi_log.count++;
		return &overflow;
	}
	struct odi_event *e = &odi_log.events[odi_log.count++];
	memset(e, 0, sizeof(*e));
	e->kind = kind;
	return e;
}

/* 1 + n for the n-th mutex of the original's order, 0 any other. */
static int32_t odi_which(const pthread_mutex_t *mutex)
{
	const struct obs_core_data *data = &odi_obs->data;
	const pthread_mutex_t *order[] = {
		&data->sources_mutex,  &data->audio_sources_mutex, &data->displays_mutex,       &data->outputs_mutex,
		&data->encoders_mutex, &data->services_mutex,      &data->draw_callbacks_mutex, &data->canvases_mutex,
	};
	for (size_t i = 0; i < sizeof(order) / sizeof(order[0]); i++)
		if (mutex == order[i])
			return 1 + (int32_t)i;
	return 0;
}

static void odi_mutex_init_value(pthread_mutex_t *mutex)
{
	odi_push('v')->a = odi_which(mutex);
	pthread_mutex_init_value(mutex);
}

static int odi_mutex_init_recursive(pthread_mutex_t *mutex)
{
	int32_t which = odi_which(mutex);
	odi_push('r')->a = which;
	return which > 0 && (odi_fail & (1u << (which - 1))) ? -1 : 0;
}

static obs_data_t *odi_data_create(void)
{
	odi_push('c');
	return ODI_PRIVATE;
}

bool oracle_obs_init_data(void);

#define obs odi_obs
#define pthread_mutex_init_value odi_mutex_init_value
#define pthread_mutex_init_recursive odi_mutex_init_recursive
#define obs_data_create odi_data_create
#define obs_init_data oracle_obs_init_data
#include "libobs/obs-core-data-init.c.h"
#undef obs_init_data
#include "core_data_init_fields.inc"
#undef obs_data_create
#undef pthread_mutex_init_recursive
#undef pthread_mutex_init_value
#undef obs

typedef bool (*odi_init_fn)(void);

struct odi_run {
	bool result;
	struct odi_log log;
};

/* Runs `init` on a fresh fixture core and leaves the core in odi_obs. */
static void odi_run(odi_init_fn init, uint32_t fail, bool valid, struct odi_run *run)
{
	memset(odi_obs, 0x5a, sizeof(*odi_obs));
	memset(&odi_log, 0, sizeof(odi_log));
	odi_fail = fail;
	odi_obs->data.valid = valid;

	memset(run, 0, sizeof(*run));
	run->result = init();
	memcpy(&run->log, &odi_log, sizeof(odi_log));
}

static bool odi_same_event(const struct odi_event *x, const struct odi_event *y)
{
	return x->kind == y->kind && x->a == y->a;
}

/* 0: the candidate matches the original. Else 1: results differ, 2: step
 * logs differ (count, order, kinds, mutexes), 4: the core's bytes differ
 * afterwards, 8: a log overflowed, 16: no fixture core. *original receives
 * the original's result and *steps its step count. */
unsigned oracle_data_init_probe(odi_init_fn init, uint32_t fail, bool valid, bool *original, uint32_t *steps);
unsigned oracle_data_init_probe(odi_init_fn init, uint32_t fail, bool valid, bool *original, uint32_t *steps)
{
	struct odi_run c_run;
	struct odi_run rust_run;
	unsigned diff = 0;

	if (!odi_obs)
		odi_obs = malloc(sizeof(*odi_obs));
	struct obs_core *c_core = malloc(sizeof(*c_core));
	if (!odi_obs || !c_core) {
		free(c_core);
		return 16;
	}

	odi_run(oracle_obs_init_data, fail, valid, &c_run);
	memcpy(c_core, odi_obs, sizeof(*c_core));
	odi_run(init, fail, valid, &rust_run);

	*original = c_run.result;
	*steps = (uint32_t)c_run.log.count;
	if (c_run.result != rust_run.result)
		diff |= 1;
	if (c_run.log.count != rust_run.log.count)
		diff |= 2;
	for (size_t i = 0; i < c_run.log.count && i < rust_run.log.count && i < ODI_EVENTS; i++)
		if (!odi_same_event(&c_run.log.events[i], &rust_run.log.events[i]))
			diff |= 2;
	if (memcmp(c_core, odi_obs, sizeof(*c_core)) != 0)
		diff |= 4;
	if (c_run.log.count > ODI_EVENTS || rust_run.log.count > ODI_EVENTS)
		diff |= 8;
	free(c_core);
	return diff;
}
