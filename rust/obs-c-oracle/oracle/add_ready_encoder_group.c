/* Original add_ready_encoder_group() and the real-header adapters of
 * obs-add-ready-encoder-group-fields.c.h on one recording fixture core
 * (#7390). Under cargo test these adapters are the only definitions of
 * their real names, so the Rust shim reaches this fixture. Both sides take
 * the weak reference through the real obs_encoder_get_weak_encoder() export
 * on a fixture encoder with a real control. Every read of the core and the
 * mutex lock and unlock are traced, each lock and unlock with the weak count
 * and the list length it sees; the probe runs the original and a candidate
 * on the same fixture and reports, instead of aborting, any difference in
 * the trace, the list left behind, the weak count, or the bytes of the
 * encoder, its control, the listed handles and the rest of the core, so
 * mutants are observable. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define AR_POOL 4
#define AR_LIST 16
#define AR_NONE 0xff
#define AR_TRACE 48

static _Thread_local struct obs_core ar_core;
static _Thread_local struct obs_core ar_core_before;
static _Thread_local struct obs_core *ar_current;
static _Thread_local struct obs_encoder ar_encoder;
static _Thread_local struct obs_encoder ar_encoder_before;
static _Thread_local struct obs_weak_encoder ar_control;
static _Thread_local struct obs_weak_encoder ar_control_before;
static _Thread_local struct obs_weak_encoder ar_pool[AR_POOL];
static _Thread_local struct obs_weak_encoder ar_pool_before[AR_POOL];
static _Thread_local bool ar_has_control;
static _Thread_local long ar_weak_start;
static _Thread_local bool ar_locked;
static _Thread_local char ar_trace[AR_TRACE];
static _Thread_local size_t ar_trace_len;

/* One run's starting state, mirrored by the Rust `ArCase`. `list` names pool
 * handles (AR_NONE is a NULL entry); `capacity` is the list's allocation,
 * at least `count` (equal: the append must grow it). */
struct ar_case {
	uint8_t list[AR_LIST];
	uint8_t count;
	uint8_t capacity;
	bool control;
	int32_t weak_refs;
};

static void ar_event(char value)
{
	if (ar_trace_len + 1 < sizeof(ar_trace)) {
		ar_trace[ar_trace_len++] = value;
		ar_trace[ar_trace_len] = '\0';
	}
}

static char ar_name(const struct obs_weak_encoder *weak)
{
	if (!weak)
		return '-';
	if (weak == &ar_control)
		return 'W';
	for (size_t i = 0; i < AR_POOL; i++) {
		if (weak == &ar_pool[i])
			return (char)('0' + i);
	}
	return '?';
}

/* The list's length as one letter: 'a' for empty. */
static char ar_length(void)
{
	return (char)('a' + (ar_core.video.ready_encoder_groups.num & 0x1f));
}

/* The weak count as the lock or unlock sees it: 'w' already taken once,
 * 'n' not yet taken, '?' anything else; nothing without a control. */
static void ar_weak_state(void)
{
	if (!ar_has_control)
		return;
	long now = ar_control.ref.weak_refs;
	ar_event(now == ar_weak_start + 1 ? 'w' : now == ar_weak_start ? 'n' : '?');
}

/* 'o' reads the core. */
static struct obs_core *ar_read_core(void)
{
	ar_event('o');
	return ar_current;
}

/* 'L', then the weak state and the list length; 'R' first marks a recursive
 * lock or another mutex. */
static int ar_lock(pthread_mutex_t *mutex)
{
	if (mutex != &ar_core.video.encoder_group_mutex || ar_locked)
		ar_event('R');
	int result = pthread_mutex_lock(mutex);
	ar_locked = true;
	ar_event('L');
	ar_weak_state();
	ar_event(ar_length());
	return result;
}

/* 'U', then the weak state and the list length; 'R' first marks an unlock
 * without the lock or of another mutex. */
static int ar_unlock(pthread_mutex_t *mutex)
{
	if (mutex != &ar_core.video.encoder_group_mutex || !ar_locked)
		ar_event('R');
	ar_event('U');
	ar_weak_state();
	ar_event(ar_length());
	ar_locked = false;
	return pthread_mutex_unlock(mutex);
}

void oracle_add_ready_encoder_group(obs_encoder_t *encoder);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock ar_lock
#define pthread_mutex_unlock ar_unlock
#define obs ar_read_core()
#define add_ready_encoder_group oracle_add_ready_encoder_group
#include "libobs/obs-add-ready-encoder-group.c.h"
#undef add_ready_encoder_group
#include "add_ready_encoder_group_fields.inc"
#undef obs
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef void (*ar_add_fn)(obs_encoder_t *encoder);

/* One run's outcome, mirrored by the Rust `ArResult`. */
struct ar_result {
	char trace[AR_TRACE];
	char list[AR_LIST + 2];
	int32_t weak_delta;
	bool grown;
	bool untouched;
};

static void ar_arm(const struct ar_case *c)
{
	memset(&ar_core, 0, sizeof(ar_core));
	memset(&ar_encoder, 0x5a, sizeof(ar_encoder));
	memset(&ar_control, 0x3c, sizeof(ar_control));
	memset(ar_pool, 0x77, sizeof(ar_pool));
	ar_has_control = c->control;
	ar_weak_start = c->weak_refs;
	ar_control.ref.refs = 17;
	ar_control.ref.weak_refs = c->weak_refs;
	ar_control.encoder = &ar_encoder;
	ar_encoder.context.control = c->control ? (struct obs_weak_object *)&ar_control : NULL;
	pthread_mutex_init(&ar_core.video.encoder_group_mutex, NULL);
	size_t count = c->count < AR_LIST ? c->count : AR_LIST;
	size_t capacity = c->capacity < count ? count : c->capacity;
	da_init(ar_core.video.ready_encoder_groups);
	if (capacity) {
		ar_core.video.ready_encoder_groups.array = bmalloc(capacity * sizeof(struct obs_weak_encoder *));
		ar_core.video.ready_encoder_groups.capacity = capacity;
	}
	for (size_t i = 0; i < count; i++)
		ar_core.video.ready_encoder_groups.array[i] = c->list[i] == AR_NONE ? NULL
										    : &ar_pool[c->list[i] % AR_POOL];
	ar_core.video.ready_encoder_groups.num = count;
	memcpy(&ar_core_before, &ar_core, sizeof(ar_core));
	memcpy(&ar_encoder_before, &ar_encoder, sizeof(ar_encoder));
	memcpy(&ar_control_before, &ar_control, sizeof(ar_control));
	memcpy(ar_pool_before, ar_pool, sizeof(ar_pool));
	ar_current = &ar_core;
	ar_locked = false;
	ar_trace_len = 0;
	ar_trace[0] = '\0';
}

static void ar_finish(struct ar_result *out)
{
	memcpy(out->trace, ar_trace, sizeof(out->trace));
	size_t n = ar_core.video.ready_encoder_groups.num;
	for (size_t i = 0; i < n && i < AR_LIST + 1; i++)
		out->list[i] = ar_name(ar_core.video.ready_encoder_groups.array[i]);
	out->list[n < AR_LIST + 1 ? n : AR_LIST + 1] = '\0';
	out->weak_delta = (int32_t)(ar_control.ref.weak_refs - ar_weak_start);
	out->grown = ar_core.video.ready_encoder_groups.capacity > ar_core_before.video.ready_encoder_groups.capacity;
	/* Everything but the list and the weak count stays as armed; the
	 * mutex's bytes are left to the platform. */
	ar_core_before.video.ready_encoder_groups = ar_core.video.ready_encoder_groups;
	memcpy(&ar_core_before.video.encoder_group_mutex, &ar_core.video.encoder_group_mutex,
	       sizeof(ar_core.video.encoder_group_mutex));
	ar_control_before.ref.weak_refs = ar_control.ref.weak_refs;
	out->untouched = memcmp(&ar_core, &ar_core_before, sizeof(ar_core)) == 0 &&
			 memcmp(&ar_encoder, &ar_encoder_before, sizeof(ar_encoder)) == 0 &&
			 memcmp(&ar_control, &ar_control_before, sizeof(ar_control)) == 0 &&
			 memcmp(ar_pool, ar_pool_before, sizeof(ar_pool)) == 0 && !ar_locked;
	da_free(ar_core.video.ready_encoder_groups);
	ar_current = NULL;
	pthread_mutex_destroy(&ar_core.video.encoder_group_mutex);
}

static void ar_run(ar_add_fn add, const struct ar_case *c, struct ar_result *out)
{
	ar_arm(c);
	add(&ar_encoder);
	ar_finish(out);
}

/* 0: match. 1: the traces differ, 2: the lists left differ, 4: the weak
 * counts differ, 8: a side touched anything else or left the lock held,
 * 16: only one side grew the list. */
unsigned oracle_add_ready_encoder_group_probe(ar_add_fn candidate, const struct ar_case *c);
unsigned oracle_add_ready_encoder_group_probe(ar_add_fn candidate, const struct ar_case *c)
{
	static _Thread_local struct ar_result original, actual;
	ar_run(oracle_add_ready_encoder_group, c, &original);
	ar_run(candidate, c, &actual);
	unsigned diff = 0;
	if (strcmp(original.trace, actual.trace) != 0)
		diff |= 1;
	if (strcmp(original.list, actual.list) != 0)
		diff |= 2;
	if (original.weak_delta != actual.weak_delta)
		diff |= 4;
	if (!actual.untouched || !original.untouched)
		diff |= 8;
	if (original.grown != actual.grown)
		diff |= 16;
	return diff;
}

/* The original's outcome, for the characterization checks. */
void oracle_add_ready_encoder_group_original(const struct ar_case *c, struct ar_result *out);
void oracle_add_ready_encoder_group_original(const struct ar_case *c, struct ar_result *out)
{
	ar_run(oracle_add_ready_encoder_group, c, out);
}

/* The adapters' addresses against the real fields, and their traces. */
bool oracle_add_ready_encoder_group_adapters(void);
bool oracle_add_ready_encoder_group_adapters(void)
{
	static const struct ar_case c = {.list = {2, AR_NONE}, .count = 2, .capacity = 4, .control = true};
	ar_arm(&c);
	bool ok = obs_add_ready_encoder_group_list() == &ar_core.video.ready_encoder_groups.da &&
		  obs_add_ready_encoder_group_list()->num == 2;
	obs_add_ready_encoder_group_lock();
	ok = ok && ar_locked;
	obs_add_ready_encoder_group_unlock();
	ok = ok && !ar_locked && strcmp(ar_trace, "oooLncoUnc") == 0;
	struct ar_result result;
	ar_finish(&result);
	return ok && result.untouched && strcmp(result.list, "2-") == 0;
}
