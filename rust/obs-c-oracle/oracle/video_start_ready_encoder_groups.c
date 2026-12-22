/* Original obs_video_start_ready_encoder_groups() and the real-header
 * adapters of obs-video-start-ready-encoder-groups-fields.c.h on one
 * recording fixture (#7407): a core video with a ready list, four encoders
 * with real weak controls, and two groups. Under cargo test these adapters,
 * and the obs_encoder_align_frame_rate_divisor() recorder below, are the only
 * definitions of their real names, so the Rust shim reaches this fixture.
 * Both sides upgrade, reference and release through the real encoder
 * exports and decide starts with the real obs_video_pacing_group_starts().
 *
 * The trace names each lock (L core, l<g> group), unlock (U, u<g>) and
 * alignment (a<e>), each followed by the sum of the strong and weak count
 * changes so far ([s<n>w<n>]), so the order of every upgrade, reference and
 * release relative to the locks is visible. An alignment also marks '!' when
 * a group mutex is held or the core mutex is not, and '#' when its
 * timestamp is not the group's start. The probe runs the original and a
 * candidate on the same fixture and reports, instead of aborting, any
 * difference, so mutants are observable. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define SR_ENCODERS 4
#define SR_GROUPS 2
#define SR_LIST 8
#define SR_NONE 0xff
#define SR_TRACE 256
#define SR_REFS 9
#define SR_WEAK_REFS 9

/* One run's starting state, mirrored by the Rust `SrCase`. */
struct sr_case {
	/* Ready entries: encoder codes, SR_NONE for a NULL entry. */
	uint8_t list[SR_LIST];
	uint8_t count;
	/* Extra slots allocated past `count`. */
	uint8_t spare;
	/* Bit e: encoder e is dead (its upgrade fails). Ignored for a member. */
	uint8_t dead;
	/* Each encoder's group, SR_NONE for none; members in encoder order. */
	uint8_t group_of[SR_ENCODERS];
	uint32_t started[SR_GROUPS];
	uint64_t start[SR_GROUPS];
	uint64_t frame_time;
};

/* One run's outcome, mirrored by the Rust `SrResult`. */
struct sr_result {
	char trace[SR_TRACE];
	int32_t strong[SR_ENCODERS];
	int32_t weak[SR_ENCODERS];
	uint64_t start[SR_GROUPS];
	bool emptied;
	bool untouched;
};

static _Thread_local struct obs_core_video sr_video;
static _Thread_local struct obs_core_video sr_video_before;
static _Thread_local struct obs_encoder sr_encoders[SR_ENCODERS];
static _Thread_local struct obs_encoder sr_encoders_before[SR_ENCODERS];
static _Thread_local struct obs_weak_encoder sr_weaks[SR_ENCODERS];
static _Thread_local struct obs_weak_encoder sr_weaks_before[SR_ENCODERS];
static _Thread_local struct obs_encoder_group sr_groups[SR_GROUPS];
static _Thread_local struct obs_encoder_group sr_groups_before[SR_GROUPS];
static _Thread_local obs_encoder_t *sr_members[SR_GROUPS][SR_ENCODERS];
static _Thread_local long sr_strong_start[SR_ENCODERS];
static _Thread_local bool sr_core_locked;
static _Thread_local int sr_group_locked;
static _Thread_local bool sr_armed;
static _Thread_local char sr_trace[SR_TRACE];
static _Thread_local size_t sr_trace_len;

static void sr_put(char value)
{
	if (sr_trace_len + 1 < sizeof(sr_trace)) {
		sr_trace[sr_trace_len++] = value;
		sr_trace[sr_trace_len] = '\0';
	}
}

/* No stdio here: an oracle member defining the UCRT stdio inlines can be
 * pulled into unrelated Windows test links. */
static void sr_put_int(long value)
{
	char digits[24];
	size_t n = 0;
	unsigned long magnitude = value < 0 ? 0UL - (unsigned long)value : (unsigned long)value;
	if (value < 0)
		sr_put('-');
	do {
		digits[n++] = (char)('0' + magnitude % 10);
		magnitude /= 10;
	} while (magnitude && n < sizeof(digits));
	while (n)
		sr_put(digits[--n]);
}

static void sr_put_counts(void)
{
	long strong = 0, weak = 0;
	for (size_t i = 0; i < SR_ENCODERS; i++) {
		strong += sr_weaks[i].ref.refs - sr_strong_start[i];
		weak += sr_weaks[i].ref.weak_refs - SR_WEAK_REFS;
	}
	sr_put('[');
	sr_put('s');
	sr_put_int(strong);
	sr_put('w');
	sr_put_int(weak);
	sr_put(']');
}

static int sr_group_index(const pthread_mutex_t *mutex)
{
	for (int i = 0; i < SR_GROUPS; i++) {
		if (mutex == &sr_groups[i].mutex)
			return i;
	}
	return -1;
}

static int sr_encoder_index(const obs_encoder_t *encoder)
{
	for (int i = 0; i < SR_ENCODERS; i++) {
		if (encoder == &sr_encoders[i])
			return i;
	}
	return -1;
}

/* 'R' marks a lock of an unknown mutex or a lock already held. */
static int sr_lock(pthread_mutex_t *mutex)
{
	int group = sr_group_index(mutex);
	if (group < 0) {
		if (mutex != &sr_video.encoder_group_mutex || sr_core_locked)
			sr_put('R');
		sr_core_locked = true;
		sr_put('L');
	} else {
		if (!sr_core_locked || sr_group_locked >= 0)
			sr_put('R');
		sr_group_locked = group;
		sr_put('l');
		sr_put_int(group);
	}
	sr_put_counts();
	return pthread_mutex_lock(mutex);
}

/* 'R' marks an unlock of an unknown mutex or one not held. */
static int sr_unlock(pthread_mutex_t *mutex)
{
	int group = sr_group_index(mutex);
	if (group < 0) {
		if (mutex != &sr_video.encoder_group_mutex || !sr_core_locked || sr_group_locked >= 0)
			sr_put('R');
		sr_core_locked = false;
		sr_put('U');
	} else {
		if (sr_group_locked != group)
			sr_put('R');
		sr_group_locked = -1;
		sr_put('u');
		sr_put_int(group);
	}
	sr_put_counts();
	return pthread_mutex_unlock(mutex);
}

/* The real name: video-io's alignment, recorded. Outside an armed run it
 * does nothing. */
void obs_encoder_align_frame_rate_divisor(obs_encoder_t *encoder, uint64_t timestamp);
void obs_encoder_align_frame_rate_divisor(obs_encoder_t *encoder, uint64_t timestamp)
{
	if (!sr_armed)
		return;
	int index = sr_encoder_index(encoder);
	sr_put('a');
	sr_put_int(index);
	if (!sr_core_locked || sr_group_locked >= 0)
		sr_put('!');
	if (index < 0 || !encoder->encoder_group || timestamp != encoder->encoder_group->start_timestamp)
		sr_put('#');
	sr_put_counts();
}

void oracle_obs_video_start_ready_encoder_groups(struct obs_core_video *video, uint64_t frame_time);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock sr_lock
#define pthread_mutex_unlock sr_unlock
#define obs_video_start_ready_encoder_groups oracle_obs_video_start_ready_encoder_groups
#include "libobs/obs-video-start-ready-encoder-groups.c.h"
#undef obs_video_start_ready_encoder_groups
#include "video_start_ready_encoder_groups_fields.inc"
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef void (*sr_drain_fn)(struct obs_core_video *video, uint64_t frame_time);

static void sr_arm(const struct sr_case *c)
{
	memset(&sr_video, 0x5a, sizeof(sr_video));
	memset(sr_encoders, 0x3c, sizeof(sr_encoders));
	memset(sr_weaks, 0, sizeof(sr_weaks));
	memset(sr_groups, 0x77, sizeof(sr_groups));
	memset(sr_members, 0, sizeof(sr_members));
	pthread_mutex_init(&sr_video.encoder_group_mutex, NULL);
	for (size_t g = 0; g < SR_GROUPS; g++) {
		pthread_mutex_init(&sr_groups[g].mutex, NULL);
		sr_groups[g].encoders.array = sr_members[g];
		sr_groups[g].encoders.num = 0;
		sr_groups[g].encoders.capacity = SR_ENCODERS;
		sr_groups[g].num_encoders_started = c->started[g];
		sr_groups[g].start_timestamp = c->start[g];
	}
	for (size_t e = 0; e < SR_ENCODERS; e++) {
		uint8_t group = c->group_of[e];
		bool member = group < SR_GROUPS;
		sr_weaks[e].ref.refs = (c->dead & (1u << e)) && !member ? -1 : SR_REFS;
		sr_weaks[e].ref.weak_refs = SR_WEAK_REFS;
		sr_weaks[e].encoder = &sr_encoders[e];
		sr_strong_start[e] = sr_weaks[e].ref.refs;
		sr_encoders[e].context.control = (struct obs_weak_object *)&sr_weaks[e];
		sr_encoders[e].encoder_group = member ? &sr_groups[group] : NULL;
		if (member) {
			struct obs_encoder_group *g = &sr_groups[group];
			sr_members[group][g->encoders.num++] = &sr_encoders[e];
		}
	}
	size_t count = c->count < SR_LIST ? c->count : SR_LIST;
	size_t capacity = count + c->spare;
	memset(&sr_video.ready_encoder_groups, 0, sizeof(sr_video.ready_encoder_groups));
	if (capacity) {
		sr_video.ready_encoder_groups.array = bmalloc(capacity * sizeof(obs_weak_encoder_t *));
		sr_video.ready_encoder_groups.capacity = capacity;
	}
	for (size_t i = 0; i < count; i++)
		sr_video.ready_encoder_groups.array[i] = c->list[i] == SR_NONE ? NULL
									       : &sr_weaks[c->list[i] % SR_ENCODERS];
	sr_video.ready_encoder_groups.num = count;
	memcpy(&sr_video_before, &sr_video, sizeof(sr_video));
	memcpy(sr_encoders_before, sr_encoders, sizeof(sr_encoders));
	memcpy(sr_weaks_before, sr_weaks, sizeof(sr_weaks));
	memcpy(sr_groups_before, sr_groups, sizeof(sr_groups));
	sr_core_locked = false;
	sr_group_locked = -1;
	sr_trace_len = 0;
	sr_trace[0] = '\0';
	sr_armed = true;
}

static void sr_finish(struct sr_result *out)
{
	sr_armed = false;
	memcpy(out->trace, sr_trace, sizeof(out->trace));
	for (size_t e = 0; e < SR_ENCODERS; e++) {
		out->strong[e] = (int32_t)(sr_weaks[e].ref.refs - sr_strong_start[e]);
		out->weak[e] = (int32_t)(sr_weaks[e].ref.weak_refs - SR_WEAK_REFS);
	}
	for (size_t g = 0; g < SR_GROUPS; g++)
		out->start[g] = sr_groups[g].start_timestamp;
	out->emptied = sr_video.ready_encoder_groups.num == 0 &&
		       sr_video.ready_encoder_groups.array == sr_video_before.ready_encoder_groups.array &&
		       sr_video.ready_encoder_groups.capacity == sr_video_before.ready_encoder_groups.capacity;
	/* Everything but the list, the counts, the start timestamps and the
	 * mutexes' bytes stays as armed. */
	sr_video_before.ready_encoder_groups.num = sr_video.ready_encoder_groups.num;
	memcpy(&sr_video_before.encoder_group_mutex, &sr_video.encoder_group_mutex,
	       sizeof(sr_video.encoder_group_mutex));
	bool untouched = memcmp(&sr_video, &sr_video_before, sizeof(sr_video)) == 0 &&
			 memcmp(sr_encoders, sr_encoders_before, sizeof(sr_encoders)) == 0;
	for (size_t e = 0; e < SR_ENCODERS; e++) {
		/* This thread-local fixture is idle. Copy the bytes for memcmp without
		 * requiring aggregate atomic load/store helpers on Windows. */
		memcpy(&sr_weaks_before[e].ref, &sr_weaks[e].ref, sizeof(sr_weaks[e].ref));
		untouched = untouched && memcmp(&sr_weaks[e], &sr_weaks_before[e], sizeof(sr_weaks[e])) == 0;
	}
	for (size_t g = 0; g < SR_GROUPS; g++) {
		sr_groups_before[g].start_timestamp = sr_groups[g].start_timestamp;
		memcpy(&sr_groups_before[g].mutex, &sr_groups[g].mutex, sizeof(sr_groups[g].mutex));
		untouched = untouched && memcmp(&sr_groups[g], &sr_groups_before[g], sizeof(sr_groups[g])) == 0;
		pthread_mutex_destroy(&sr_groups[g].mutex);
	}
	out->untouched = untouched && !sr_core_locked && sr_group_locked < 0;
	bfree(sr_video.ready_encoder_groups.array);
	pthread_mutex_destroy(&sr_video.encoder_group_mutex);
}

static void sr_run(sr_drain_fn drain, const struct sr_case *c, struct sr_result *out)
{
	sr_arm(c);
	drain(&sr_video, c->frame_time);
	sr_finish(out);
}

/* 0: match. 1: the traces differ, 2: the strong counts, 4: the weak
 * counts, 8: the group start timestamps, 16: the list left, 32: a side
 * touched anything else or left a lock held. */
unsigned oracle_video_start_ready_encoder_groups_probe(sr_drain_fn candidate, const struct sr_case *c);
unsigned oracle_video_start_ready_encoder_groups_probe(sr_drain_fn candidate, const struct sr_case *c)
{
	static _Thread_local struct sr_result original, actual;
	sr_run(oracle_obs_video_start_ready_encoder_groups, c, &original);
	sr_run(candidate, c, &actual);
	unsigned diff = 0;
	if (strcmp(original.trace, actual.trace) != 0)
		diff |= 1;
	if (memcmp(original.strong, actual.strong, sizeof(original.strong)) != 0)
		diff |= 2;
	if (memcmp(original.weak, actual.weak, sizeof(original.weak)) != 0)
		diff |= 4;
	if (memcmp(original.start, actual.start, sizeof(original.start)) != 0)
		diff |= 8;
	if (original.emptied != actual.emptied)
		diff |= 16;
	if (!original.untouched || !actual.untouched)
		diff |= 32;
	return diff;
}

/* The original's outcome, for the characterization checks. */
void oracle_video_start_ready_encoder_groups_original(const struct sr_case *c, struct sr_result *out);
void oracle_video_start_ready_encoder_groups_original(const struct sr_case *c, struct sr_result *out)
{
	sr_run(oracle_obs_video_start_ready_encoder_groups, c, out);
}

/* The adapters against the real fields. */
bool oracle_video_start_ready_encoder_groups_adapters(void);
bool oracle_video_start_ready_encoder_groups_adapters(void)
{
	static const struct sr_case c = {
		.list = {2, SR_NONE, 0},
		.count = 3,
		.spare = 1,
		.group_of = {SR_NONE, 1, 1, SR_NONE},
		.started = {0, 2},
		.start = {0, 55},
	};
	sr_arm(&c);
	struct obs_core_video *v = &sr_video;
	struct obs_encoder_group *g = &sr_groups[1];
	bool ok = obs_video_start_ready_encoder_groups_count(v) == 3 &&
		  obs_video_start_ready_encoder_groups_at(v, 0) == &sr_weaks[2] &&
		  obs_video_start_ready_encoder_groups_at(v, 1) == NULL &&
		  obs_video_start_ready_encoder_groups_group(&sr_encoders[1]) == g &&
		  obs_video_start_ready_encoder_groups_group(&sr_encoders[0]) == NULL &&
		  obs_video_start_ready_encoder_groups_group_started(g) == 2 &&
		  obs_video_start_ready_encoder_groups_group_count(g) == 2 &&
		  obs_video_start_ready_encoder_groups_group_member(g, 1) == &sr_encoders[2] &&
		  obs_video_start_ready_encoder_groups_group_start(g) == 55;
	obs_video_start_ready_encoder_groups_set_group_start(g, 77);
	ok = ok && g->start_timestamp == 77;
	obs_video_start_ready_encoder_groups_lock(v);
	obs_video_start_ready_encoder_groups_group_lock(g);
	obs_video_start_ready_encoder_groups_group_unlock(g);
	obs_video_start_ready_encoder_groups_clear(v);
	obs_video_start_ready_encoder_groups_unlock(v);
	ok = ok && strcmp(sr_trace, "L[s0w0]l1[s0w0]u1[s0w0]U[s0w0]") == 0;
	struct sr_result result;
	sr_finish(&result);
	return ok && result.emptied && result.untouched;
}
