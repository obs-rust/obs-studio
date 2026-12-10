/* Original obs_load_effect() (#6414), renamed oracle_obs_load_effect, over
 * recording stand-ins for the file lookup, the effect creation and the
 * free. The Rust shim's Tier 3 probe runs obs_load_effect_with() over the
 * same stand-ins, so both sides leave one log to compare: each call with
 * its argument and what the watched slot held at that moment. */
#include <stddef.h>
#include <stdint.h>
#include "libobs/build/libobs.pch.h"

char *oracle_load_effect_find(const char *file);
gs_effect_t *oracle_load_effect_create(const char *file, char **error_string);
void oracle_load_effect_free(void *ptr);
gs_effect_t *oracle_obs_load_effect(gs_effect_t **effect, const char *file);

#define obs_load_effect oracle_obs_load_effect
#define obs_find_data_file oracle_load_effect_find
#define gs_effect_create_from_file oracle_load_effect_create
#define bfree oracle_load_effect_free
#include "obs-load-effect.c.h"
#undef bfree
#undef gs_effect_create_from_file
#undef obs_find_data_file
#undef obs_load_effect

enum { LOAD_EFFECT_FIND = 1, LOAD_EFFECT_CREATE = 2, LOAD_EFFECT_FREE = 3 };

struct load_effect_event {
	uint32_t kind;
	const void *arg;
	const void *extra;
	const void *slot;
};

#define LOAD_EFFECT_LOG_MAX 32

static struct load_effect_event load_effect_log[LOAD_EFFECT_LOG_MAX];
static size_t load_effect_count;
static gs_effect_t **load_effect_watch;
static char *load_effect_found;
static gs_effect_t *load_effect_created;

static void load_effect_record(uint32_t kind, const void *arg, const void *extra)
{
	if (load_effect_count < LOAD_EFFECT_LOG_MAX) {
		struct load_effect_event *e = &load_effect_log[load_effect_count];
		e->kind = kind;
		e->arg = arg;
		e->extra = extra;
		e->slot = load_effect_watch ? *load_effect_watch : NULL;
	}
	++load_effect_count;
}

/* Clears the log, watches slot and sets what find and create answer. */
void oracle_load_effect_reset(gs_effect_t **slot, char *found, gs_effect_t *created);
void oracle_load_effect_reset(gs_effect_t **slot, char *found, gs_effect_t *created)
{
	load_effect_count = 0;
	load_effect_watch = slot;
	load_effect_found = found;
	load_effect_created = created;
}

char *oracle_load_effect_find(const char *file)
{
	load_effect_record(LOAD_EFFECT_FIND, file, NULL);
	return load_effect_found;
}

gs_effect_t *oracle_load_effect_create(const char *file, char **error_string)
{
	load_effect_record(LOAD_EFFECT_CREATE, file, error_string);
	return load_effect_created;
}

void oracle_load_effect_free(void *ptr)
{
	load_effect_record(LOAD_EFFECT_FREE, ptr, NULL);
}

/* Copies the log out: the count of calls (may exceed max), and up to max
 * events, four words each: kind, argument, extra argument, slot. */
size_t oracle_load_effect_log(uintptr_t *out, size_t max);
size_t oracle_load_effect_log(uintptr_t *out, size_t max)
{
	size_t n = load_effect_count < LOAD_EFFECT_LOG_MAX ? load_effect_count : LOAD_EFFECT_LOG_MAX;
	for (size_t i = 0; i < n && i < max; i++) {
		out[i * 4] = load_effect_log[i].kind;
		out[i * 4 + 1] = (uintptr_t)load_effect_log[i].arg;
		out[i * 4 + 2] = (uintptr_t)load_effect_log[i].extra;
		out[i * 4 + 3] = (uintptr_t)load_effect_log[i].slot;
	}
	return load_effect_count;
}
