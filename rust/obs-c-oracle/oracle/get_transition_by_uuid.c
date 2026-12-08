/* Tier 3: original extracted obs_get_transition_by_uuid() against the Rust
 * shim over real obs_source and obs_weak_source layouts with shared call
 * recorders for source lookup and source release and a real-layout type check.
 * No intentional differences; no global obs state is touched. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

obs_source_t *oracle_obs_get_transition_by_uuid(const char *uuid);
obs_source_t *obs_get_transition_by_uuid_source(const char *uuid);
bool obs_get_transition_by_uuid_is_transition(const obs_source_t *source);
void obs_get_transition_by_uuid_release_source(obs_source_t *source);

#define obs_get_transition_by_uuid oracle_obs_get_transition_by_uuid
#define obs_get_source_by_uuid obs_get_transition_by_uuid_source
#define obs_source_release obs_get_transition_by_uuid_release_source
#include "get-transition-by-uuid.inc"
#undef obs_source_release
#undef obs_get_source_by_uuid
#undef obs_get_transition_by_uuid

#define GTBU_ENTRIES 4
#define GTBU_MAX_REPEATS 4
#define GTBU_TRACE_CAP 32

struct gtbu_event {
	uint32_t op;
	uint32_t arg_tag;
	uint32_t ret_tag;
	int64_t extra;
};

struct gtbu_fixture {
	struct obs_source sources[GTBU_ENTRIES];
	struct obs_weak_source controls[GTBU_ENTRIES];
	const char *entry_uuid[GTBU_ENTRIES];
	bool in_table[GTBU_ENTRIES];
	const char *query_uuid;
	struct gtbu_event trace[GTBU_TRACE_CAP];
	size_t trace_len;
	bool trace_overflow;
	uint32_t non_null_lookups;
	uint32_t type_checks;
	bool null_type_check;
};

#if defined(_MSC_VER)
static __declspec(thread) struct gtbu_fixture *gtbu_current;
#else
static _Thread_local struct gtbu_fixture *gtbu_current;
#endif

static uint32_t gtbu_source_tag(const struct gtbu_fixture *f, const obs_source_t *source)
{
	if (!source)
		return 0;
	for (uint32_t i = 0; i < GTBU_ENTRIES; ++i) {
		if (source == &f->sources[i])
			return i + 1;
	}
	return 99;
}

static void gtbu_record(struct gtbu_fixture *f, uint32_t op, uint32_t arg_tag, uint32_t ret_tag, int64_t extra)
{
	if (f->trace_len < GTBU_TRACE_CAP) {
		struct gtbu_event *ev = &f->trace[f->trace_len++];
		ev->op = op;
		ev->arg_tag = arg_tag;
		ev->ret_tag = ret_tag;
		ev->extra = extra;
	} else {
		f->trace_overflow = true;
	}
}

obs_source_t *obs_get_transition_by_uuid_source(const char *uuid)
{
	struct gtbu_fixture *f = gtbu_current;
	if (!f)
		return NULL;
	obs_source_t *found = NULL;
	if (uuid != NULL) {
		for (uint32_t i = 0; i < GTBU_ENTRIES; ++i) {
			if (!f->in_table[i] || !f->entry_uuid[i])
				continue;
			if (strcmp(f->entry_uuid[i], uuid) == 0 && os_atomic_load_long(&f->controls[i].ref.refs) >= 0) {
				os_atomic_inc_long(&f->controls[i].ref.refs);
				found = &f->sources[i];
				f->non_null_lookups++;
				break;
			}
		}
	}
	int64_t uuid_match = (uuid == f->query_uuid) ? 1 : 0;
	gtbu_record(f, 1, uuid ? 1 : 0, gtbu_source_tag(f, found), uuid_match);
	return found;
}

bool obs_get_transition_by_uuid_is_transition(const obs_source_t *source)
{
	struct gtbu_fixture *f = gtbu_current;
	if (!source) {
		if (f)
			f->null_type_check = true;
		return false;
	}
	if (f)
		f->type_checks++;
	return source->info.type == OBS_SOURCE_TYPE_TRANSITION;
}

void obs_get_transition_by_uuid_release_source(obs_source_t *source)
{
	struct gtbu_fixture *f = gtbu_current;
	if (!f)
		return;
	uint32_t stag = gtbu_source_tag(f, source);
	int64_t after = -999;
	if (stag >= 1 && stag <= GTBU_ENTRIES) {
		after = (int64_t)os_atomic_dec_long(&f->controls[stag - 1].ref.refs);
	}
	gtbu_record(f, 2, stag, 0, after);
}

typedef obs_source_t *(*get_transition_by_uuid_fn)(const char *);

static void gtbu_init_fixture(struct gtbu_fixture *f, const char *entry_uuid, const char *query_uuid,
			      int32_t primary_type, bool primary_in_table, bool primary_private, long init_refs)
{
	memset(f, 0, sizeof(*f));
	f->query_uuid = query_uuid;
	for (uint32_t i = 0; i < GTBU_ENTRIES; ++i) {
		f->sources[i].context.control = (obs_weak_object_t *)&f->controls[i];
		f->controls[i].source = &f->sources[i];
		f->controls[i].ref.refs = init_refs;
		f->controls[i].ref.weak_refs = 2;
	}

	/* Entry 0: configurable primary entry (type, table presence, privacy). */
	f->entry_uuid[0] = entry_uuid;
	f->in_table[0] = primary_in_table;
	f->sources[0].context.uuid = entry_uuid;
	f->sources[0].context.private = primary_private;
	f->sources[0].info.type = (enum obs_source_type)primary_type;

	/* Entry 1: fixed public transition. */
	f->entry_uuid[1] = "11111111-1111-1111-1111-111111111111";
	f->in_table[1] = true;
	f->sources[1].context.uuid = f->entry_uuid[1];
	f->sources[1].context.private = false;
	f->sources[1].info.type = OBS_SOURCE_TYPE_TRANSITION;

	/* Entry 2: fixed private transition. */
	f->entry_uuid[2] = "22222222-2222-2222-2222-222222222222";
	f->in_table[2] = true;
	f->sources[2].context.uuid = f->entry_uuid[2];
	f->sources[2].context.private = true;
	f->sources[2].info.type = OBS_SOURCE_TYPE_TRANSITION;

	/* Entry 3: fixed public input. */
	f->entry_uuid[3] = "33333333-3333-3333-3333-333333333333";
	f->in_table[3] = true;
	f->sources[3].context.uuid = f->entry_uuid[3];
	f->sources[3].context.private = false;
	f->sources[3].info.type = OBS_SOURCE_TYPE_INPUT;
}

bool oracle_get_transition_by_uuid_probe(const char *entry_uuid, const char *query_uuid, int32_t primary_type,
					 bool primary_in_table, bool primary_private, long init_refs, uint32_t repeats,
					 get_transition_by_uuid_fn candidate);
bool oracle_get_transition_by_uuid_probe(const char *entry_uuid, const char *query_uuid, int32_t primary_type,
					 bool primary_in_table, bool primary_private, long init_refs, uint32_t repeats,
					 get_transition_by_uuid_fn candidate)
{
	if (repeats == 0 || repeats > GTBU_MAX_REPEATS || !candidate)
		return false;

	struct gtbu_fixture fixtures[2];
	uint32_t returns[2][GTBU_MAX_REPEATS];
	long final_refs[2][GTBU_ENTRIES];
	long final_weak[2][GTBU_ENTRIES];
	bool unchanged[2] = {false, false};

	memset(returns, 0, sizeof(returns));
	for (unsigned side = 0; side < 2; ++side) {
		struct gtbu_fixture *f = &fixtures[side];
		gtbu_init_fixture(f, entry_uuid, query_uuid, primary_type, primary_in_table, primary_private,
				  init_refs);
		struct obs_source sources_before[GTBU_ENTRIES];
		memcpy(sources_before, f->sources, sizeof(sources_before));

		get_transition_by_uuid_fn fn = side ? candidate : oracle_obs_get_transition_by_uuid;
		gtbu_current = f;
		for (uint32_t r = 0; r < repeats; ++r) {
			obs_source_t *source = fn(query_uuid);
			returns[side][r] = gtbu_source_tag(f, source);
		}
		gtbu_current = NULL;

		for (uint32_t i = 0; i < GTBU_ENTRIES; ++i) {
			final_refs[side][i] = os_atomic_load_long(&f->controls[i].ref.refs);
			final_weak[side][i] = os_atomic_load_long(&f->controls[i].ref.weak_refs);
		}
		unchanged[side] = !f->trace_overflow && !f->null_type_check &&
				  memcmp(sources_before, f->sources, sizeof(sources_before)) == 0;
	}

	return unchanged[0] && unchanged[1] && fixtures[1].type_checks == fixtures[1].non_null_lookups &&
	       fixtures[0].trace_len == fixtures[1].trace_len &&
	       memcmp(returns[0], returns[1], sizeof(returns[0])) == 0 &&
	       memcmp(final_refs[0], final_refs[1], sizeof(final_refs[0])) == 0 &&
	       memcmp(final_weak[0], final_weak[1], sizeof(final_weak[0])) == 0 &&
	       memcmp(fixtures[0].trace, fixtures[1].trace, fixtures[0].trace_len * sizeof(struct gtbu_event)) == 0;
}
