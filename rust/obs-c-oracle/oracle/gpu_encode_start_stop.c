/* Original start_gpu_encode() / stop_gpu_encode() (#6432), renamed
 * oracle_start_gpu_encode / oracle_stop_gpu_encode, and the real-named
 * adapters of obs-gpu-encode-start-stop-fields.c.h, both compiled over the
 * same recording stand-ins for get_mix_for_video(), the atomic pin, the
 * encoder mutex, the teardown gate (#7707: its lock, wait, wake, flag and
 * waiter count), graphics, the GPU encoding pool, the
 * texture encoder counts, the idle wait of the GPU encode signal and
 * blog(). Under cargo test those adapters are the only definitions of
 * their real names. The Rust shim's Tier 3 probe runs
 * start_gpu_encode_with() / stop_gpu_encode_with() with
 * oracle_gess_get_mix() as its lookup, so every other step goes through
 * the real adapters into the same stand-ins. Both sides leave one
 * log (each call with the address it was given) and the fixture mix's
 * encoder array, pin count and teardown flag to compare.
 *
 * The teardown wait stand-in plays the other thread: it fails on a chosen
 * wait, and clears the teardown flag on a chosen wait (by the eighth at the
 * latest), so the original's wait loop runs a chosen number of times.
 *
 * Excluded: a stop whose mix is not found (the original dereferences NULL)
 * and an uninitialized core or dead encoder (outside the original's
 * contract; the real lookup stays covered by get_mix_for_video's own Tier 3
 * and the unchanged Tier 2 tests).
 *
 * #7093: a stop that is not the last counts itself as a waiter on the pool
 * and unpins after its inactive wait, and the last stop waits on the
 * teardown condition until no stop waits before it frees the pool. The C
 * stop has the same steps since #7191 (the C reference that Tier 2 mode OFF
 * loads hung without them), so the Rust stop matches it on every fixture.
 * The teardown wait stand-in also lets one waiting stop finish on each wait
 * (the fixture presets how many wait). */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

enum {
	GESS_GET_MIX = 1,
	GESS_INC = 2,
	GESS_DEC = 3,
	GESS_LOCK = 4,
	GESS_UNLOCK = 5,
	GESS_WAIT = 6,
	GESS_BROADCAST = 7,
	GESS_ENTER = 8,
	GESS_LEAVE = 9,
	GESS_INIT = 10,
	GESS_FREE = 11,
	GESS_STOP_THREAD = 12,
	GESS_TEX_INC = 13,
	GESS_TEX_DEC = 14,
	GESS_EVENT_WAIT = 15,
	GESS_LOG = 16,
};

#define GESS_LOG_MAX 64
#define GESS_WORDS 3
#define GESS_ENCODERS 3
#define GESS_WAIT_LIMIT 8

static uintptr_t gess_log[GESS_LOG_MAX][GESS_WORDS];
static size_t gess_count;
static struct obs_core_video_mix gess_mix;
static struct obs_encoder gess_encoders[GESS_ENCODERS];
static bool gess_found;
static unsigned gess_waits;
static unsigned gess_wait_fail_at;
static unsigned gess_clear_at;
static bool gess_init_answer;
static int gess_broadcast_answer;
/* The gate's flag and waiter count, which the gate stand-ins keep. */
static bool gess_tearing_down;
static long gess_waiters;

static void gess_record(uintptr_t kind, uintptr_t a, uintptr_t b)
{
	if (gess_count < GESS_LOG_MAX) {
		gess_log[gess_count][0] = kind;
		gess_log[gess_count][1] = a;
		gess_log[gess_count][2] = b;
	}
	++gess_count;
}

/* Clears the log and sets the fixture: whether the lookup finds the mix;
 * the encoders already in the mix's array (bit i: encoder i, in index
 * order); the teardown flag and pin count; the wait (1-based) that fails,
 * 0 for none; the wait on which the teardown flag clears (at the latest
 * the eighth); what the pool creation answers; what the broadcast returns. */
void oracle_gess_reset(bool found, unsigned preload, bool tearing_down, long active, unsigned wait_fail_at,
		       unsigned clear_at, bool init_answer, int broadcast_answer, long waiters);
void oracle_gess_reset(bool found, unsigned preload, bool tearing_down, long active, unsigned wait_fail_at,
		       unsigned clear_at, bool init_answer, int broadcast_answer, long waiters)
{
	gess_count = 0;
	memset(gess_log, 0, sizeof(gess_log));
	da_free(gess_mix.gpu_encoders);
	memset(&gess_mix, 0, sizeof(gess_mix));
	memset(gess_encoders, 0, sizeof(gess_encoders));
	for (size_t i = 0; i < GESS_ENCODERS; i++)
		gess_encoders[i].media = (void *)(uintptr_t)(0x7100 + 0x10 * i);
	gess_mix.video = (video_t *)(uintptr_t)0x7200;
	gess_mix.gpu_encode_signal = (struct gpu_encode_signal *)(uintptr_t)0x7300;
	gess_mix.gpu_encode_gate = (struct gpu_encode_gate *)(uintptr_t)0x7400;
	for (size_t i = 0; i < GESS_ENCODERS; i++) {
		if (preload & (1u << i)) {
			obs_encoder_t *encoder = &gess_encoders[i];
			da_push_back(gess_mix.gpu_encoders, &encoder);
		}
	}
	gess_tearing_down = tearing_down;
	gess_mix.gpu_encoder_active = active;
	gess_waiters = waiters;
	gess_found = found;
	gess_waits = 0;
	gess_wait_fail_at = wait_fail_at;
	gess_clear_at = clear_at;
	gess_init_answer = init_answer;
	gess_broadcast_answer = broadcast_answer;
}

obs_encoder_t *oracle_gess_encoder(size_t index);
obs_encoder_t *oracle_gess_encoder(size_t index)
{
	return index < GESS_ENCODERS ? &gess_encoders[index] : NULL;
}

/* The mix's encoders as fixture indices (GESS_ENCODERS for a stranger),
 * up to max of them; returns the count. */
size_t oracle_gess_encoders(size_t *out, size_t max);
size_t oracle_gess_encoders(size_t *out, size_t max)
{
	for (size_t i = 0; i < gess_mix.gpu_encoders.num && i < max; i++) {
		size_t index = GESS_ENCODERS;
		for (size_t e = 0; e < GESS_ENCODERS; e++)
			if (gess_mix.gpu_encoders.array[i] == &gess_encoders[e])
				index = e;
		out[i] = index;
	}
	return gess_mix.gpu_encoders.num;
}

long oracle_gess_active(void);
long oracle_gess_active(void)
{
	return gess_mix.gpu_encoder_active;
}

long oracle_gess_waiters(void);
long oracle_gess_waiters(void)
{
	return gess_waiters;
}

bool oracle_gess_tearing_down(void);
bool oracle_gess_tearing_down(void)
{
	return gess_tearing_down;
}

/* Copies the log out: the count of calls (may exceed GESS_LOG_MAX), and up
 * to max rows of three words each: kind and up to two arguments. */
size_t oracle_gess_log(uintptr_t *out, size_t max);
size_t oracle_gess_log(uintptr_t *out, size_t max)
{
	size_t n = gess_count < GESS_LOG_MAX ? gess_count : GESS_LOG_MAX;
	for (size_t i = 0; i < n && i < max; i++)
		for (size_t w = 0; w < GESS_WORDS; w++)
			out[i * GESS_WORDS + w] = gess_log[i][w];
	return gess_count;
}

struct obs_core_video_mix *oracle_gess_get_mix(video_t *v);
struct obs_core_video_mix *oracle_gess_get_mix(video_t *v)
{
	gess_record(GESS_GET_MIX, (uintptr_t)v, 0);
	return gess_found ? &gess_mix : NULL;
}

static long gess_inc_long(volatile long *val)
{
	gess_record(GESS_INC, (uintptr_t)val, 0);
	return ++*val;
}

static long gess_dec_long(volatile long *val)
{
	gess_record(GESS_DEC, (uintptr_t)val, 0);
	return --*val;
}

static int gess_lock(pthread_mutex_t *mutex)
{
	gess_record(GESS_LOCK, (uintptr_t)mutex, 0);
	return 0;
}

static int gess_unlock(pthread_mutex_t *mutex)
{
	gess_record(GESS_UNLOCK, (uintptr_t)mutex, 0);
	return 0;
}

static void gess_gate_lock(struct gpu_encode_gate *gate)
{
	gess_record(GESS_LOCK, (uintptr_t)gate, 0);
}

static void gess_gate_unlock(struct gpu_encode_gate *gate)
{
	gess_record(GESS_UNLOCK, (uintptr_t)gate, 0);
}

static bool gess_gate_wait(struct gpu_encode_gate *gate)
{
	gess_record(GESS_WAIT, (uintptr_t)gate, 0);
	++gess_waits;
	if (gess_waits == gess_wait_fail_at)
		return false;
	if (gess_waits >= gess_clear_at || gess_waits >= GESS_WAIT_LIMIT)
		gess_tearing_down = false;
	if (gess_waiters > 0)
		gess_waiters--;
	return true;
}

static bool gess_gate_wake(struct gpu_encode_gate *gate)
{
	gess_record(GESS_BROADCAST, (uintptr_t)gate, 0);
	return gess_broadcast_answer == 0;
}

static bool gess_gate_tearing_down(struct gpu_encode_gate *gate)
{
	(void)gate;
	return gess_tearing_down;
}

static void gess_gate_set_tearing_down(struct gpu_encode_gate *gate, bool tearing_down)
{
	(void)gate;
	gess_tearing_down = tearing_down;
}

static void gess_gate_add_waiter(struct gpu_encode_gate *gate)
{
	(void)gate;
	gess_waiters++;
}

static bool gess_gate_remove_waiter(struct gpu_encode_gate *gate)
{
	(void)gate;
	return --gess_waiters == 0;
}

static bool gess_gate_has_waiters(struct gpu_encode_gate *gate)
{
	(void)gate;
	return gess_waiters != 0;
}

static void gess_enter(void)
{
	gess_record(GESS_ENTER, 0, 0);
}

static void gess_leave(void)
{
	gess_record(GESS_LEAVE, 0, 0);
}

bool oracle_gess_init(struct obs_core_video_mix *video);
bool oracle_gess_init(struct obs_core_video_mix *video)
{
	gess_record(GESS_INIT, (uintptr_t)video, 0);
	return gess_init_answer;
}

void oracle_gess_free(struct obs_core_video_mix *video);
void oracle_gess_free(struct obs_core_video_mix *video)
{
	gess_record(GESS_FREE, (uintptr_t)video, 0);
}

void oracle_gess_stop_thread(struct obs_core_video_mix *video);
void oracle_gess_stop_thread(struct obs_core_video_mix *video)
{
	gess_record(GESS_STOP_THREAD, (uintptr_t)video, 0);
}

static void gess_tex_inc(video_t *video)
{
	gess_record(GESS_TEX_INC, (uintptr_t)video, 0);
}

static void gess_tex_dec(video_t *video)
{
	gess_record(GESS_TEX_DEC, (uintptr_t)video, 0);
}

static void gess_signal_wait_idle(struct gpu_encode_signal *signal)
{
	gess_record(GESS_EVENT_WAIT, (uintptr_t)signal, 0);
}

/* The messages carry no arguments: record the level and a hash of the text. */
static void gess_blog(int level, const char *format, ...)
{
	uintptr_t hash = 5381;
	for (const unsigned char *c = (const unsigned char *)format; *c; c++)
		hash = hash * 33 + *c;
	gess_record(GESS_LOG, (uintptr_t)level, hash);
}

bool oracle_start_gpu_encode(obs_encoder_t *encoder);
void oracle_stop_gpu_encode(obs_encoder_t *encoder);

#define start_gpu_encode oracle_start_gpu_encode
#define stop_gpu_encode oracle_stop_gpu_encode
#define get_mix_for_video oracle_gess_get_mix
#define os_atomic_inc_long gess_inc_long
#define os_atomic_dec_long gess_dec_long
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock gess_lock
#define pthread_mutex_unlock gess_unlock
#define obs_gpu_encode_gate_lock gess_gate_lock
#define obs_gpu_encode_gate_unlock gess_gate_unlock
#define obs_gpu_encode_gate_wait gess_gate_wait
#define obs_gpu_encode_gate_wake gess_gate_wake
#define obs_gpu_encode_gate_tearing_down gess_gate_tearing_down
#define obs_gpu_encode_gate_set_tearing_down gess_gate_set_tearing_down
#define obs_gpu_encode_gate_add_waiter gess_gate_add_waiter
#define obs_gpu_encode_gate_remove_waiter gess_gate_remove_waiter
#define obs_gpu_encode_gate_has_waiters gess_gate_has_waiters
#define obs_enter_graphics gess_enter
#define obs_leave_graphics gess_leave
#define init_gpu_encoding oracle_gess_init
#define free_gpu_encoding oracle_gess_free
#define stop_gpu_encoding_thread oracle_gess_stop_thread
#define video_output_inc_texture_encoders gess_tex_inc
#define video_output_dec_texture_encoders gess_tex_dec
#define obs_gpu_encode_signal_wait_idle gess_signal_wait_idle
#define blog gess_blog
#include "libobs/obs-gpu-encode-start-stop.c.h"
#include "gpu_encode_start_stop_fields.inc"

#undef blog
#undef obs_gpu_encode_signal_wait_idle
#undef video_output_dec_texture_encoders
#undef video_output_inc_texture_encoders
#undef stop_gpu_encoding_thread
#undef free_gpu_encoding
#undef init_gpu_encoding
#undef obs_leave_graphics
#undef obs_enter_graphics
#undef obs_gpu_encode_gate_has_waiters
#undef obs_gpu_encode_gate_remove_waiter
#undef obs_gpu_encode_gate_add_waiter
#undef obs_gpu_encode_gate_set_tearing_down
#undef obs_gpu_encode_gate_tearing_down
#undef obs_gpu_encode_gate_wake
#undef obs_gpu_encode_gate_wait
#undef obs_gpu_encode_gate_unlock
#undef obs_gpu_encode_gate_lock
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
#undef os_atomic_dec_long
#undef os_atomic_inc_long
#undef get_mix_for_video
#undef stop_gpu_encode
#undef start_gpu_encode
