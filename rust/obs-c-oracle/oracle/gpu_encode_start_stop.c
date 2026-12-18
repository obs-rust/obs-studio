/* Original start_gpu_encode() / stop_gpu_encode() (#6432), renamed
 * oracle_start_gpu_encode / oracle_stop_gpu_encode, and the real-named
 * adapters of obs-gpu-encode-start-stop-fields.c.h, both compiled over the
 * same recording stand-ins for get_mix_for_video(), the atomic pin, the
 * mutexes, the teardown condition, graphics, the GPU encoding pool, the
 * texture encoder counts, the inactive event and blog(). Under cargo test
 * those adapters are the only definitions of their real names. The Rust
 * shim's Tier 3 probe runs start_gpu_encode_with() / stop_gpu_encode_with()
 * with oracle_gess_get_mix() as its lookup, so every other step goes
 * through the real adapters into the same stand-ins. Both sides leave one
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
 * Intentional difference (#7093): a stop that is not the last counts itself
 * as a waiter on the pool and unpins after its inactive wait, and the last
 * stop waits on the teardown condition until no stop waits before it frees
 * the pool. oracle_fixed_stop_gpu_encode below is the original stop with
 * only those steps added; the Rust stop must match it on every fixture, and
 * the original wherever the difference cannot be seen (a stop that returns
 * because a teardown runs). The teardown wait stand-in also lets one waiting
 * stop finish on each wait (the fixture presets how many wait). */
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
	gess_mix.gpu_encode_inactive = (os_event_t *)(uintptr_t)0x7300;
	for (size_t i = 0; i < GESS_ENCODERS; i++) {
		if (preload & (1u << i)) {
			obs_encoder_t *encoder = &gess_encoders[i];
			da_push_back(gess_mix.gpu_encoders, &encoder);
		}
	}
	gess_mix.gpu_encoder_tearing_down = tearing_down;
	gess_mix.gpu_encoder_active = active;
	gess_mix.gpu_encoder_stop_waiters = waiters;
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
	return gess_mix.gpu_encoder_stop_waiters;
}

bool oracle_gess_tearing_down(void);
bool oracle_gess_tearing_down(void)
{
	return gess_mix.gpu_encoder_tearing_down;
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

static int gess_cond_wait(pthread_cond_t *cond, pthread_mutex_t *mutex)
{
	gess_record(GESS_WAIT, (uintptr_t)cond, (uintptr_t)mutex);
	++gess_waits;
	if (gess_waits == gess_wait_fail_at)
		return 22;
	if (gess_waits >= gess_clear_at || gess_waits >= GESS_WAIT_LIMIT)
		gess_mix.gpu_encoder_tearing_down = false;
	if (gess_mix.gpu_encoder_stop_waiters > 0)
		gess_mix.gpu_encoder_stop_waiters--;
	return 0;
}

static int gess_cond_broadcast(pthread_cond_t *cond)
{
	gess_record(GESS_BROADCAST, (uintptr_t)cond, 0);
	return gess_broadcast_answer;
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

static void gess_event_wait(os_event_t *event)
{
	gess_record(GESS_EVENT_WAIT, (uintptr_t)event, 0);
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
#pragma push_macro("pthread_cond_wait")
#pragma push_macro("pthread_cond_broadcast")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef pthread_cond_wait
#undef pthread_cond_broadcast
#define pthread_mutex_lock gess_lock
#define pthread_mutex_unlock gess_unlock
#define pthread_cond_wait gess_cond_wait
#define pthread_cond_broadcast gess_cond_broadcast
#define obs_enter_graphics gess_enter
#define obs_leave_graphics gess_leave
#define init_gpu_encoding oracle_gess_init
#define free_gpu_encoding oracle_gess_free
#define stop_gpu_encoding_thread oracle_gess_stop_thread
#define video_output_inc_texture_encoders gess_tex_inc
#define video_output_dec_texture_encoders gess_tex_dec
/* The build renames os_event_wait to the oracle's own; replace that here. */
#undef os_event_wait
#define os_event_wait gess_event_wait
#define blog gess_blog
#include "libobs/obs-gpu-encode-start-stop.c.h"
#include "gpu_encode_start_stop_fields.inc"

/* The original stop_gpu_encode() with only the #7093 steps added: a stop
 * that is not the last is a waiter until its inactive wait is over and
 * unpins after it; the last stop waits until no stop waits. */
void oracle_fixed_stop_gpu_encode(obs_encoder_t *encoder);
void oracle_fixed_stop_gpu_encode(obs_encoder_t *encoder)
{
	struct obs_core_video_mix *video = get_mix_for_video(encoder->media);
	bool call_free = false;

	pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
	if (video->gpu_encoder_tearing_down) {
		pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);
		return;
	}

	pthread_mutex_lock(&video->gpu_encoder_mutex);
	da_erase_item(video->gpu_encoders, &encoder);
	if (!video->gpu_encoders.num) {
		call_free = true;
		video->gpu_encoder_tearing_down = true;
	} else {
		video->gpu_encoder_stop_waiters++;
	}
	video_output_dec_texture_encoders(video->video);
	pthread_mutex_unlock(&video->gpu_encoder_mutex);
	pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);

	os_event_wait(video->gpu_encode_inactive);

	if (!call_free) {
		pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
		if (--video->gpu_encoder_stop_waiters == 0 &&
		    pthread_cond_broadcast(&video->gpu_encoder_teardown_cond) != 0)
			blog(LOG_ERROR, "Could not wake GPU encoder starts after teardown");
		pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);
		os_atomic_dec_long(&video->gpu_encoder_active);
		return;
	}

	pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
	while (video->gpu_encoder_stop_waiters != 0) {
		if (pthread_cond_wait(&video->gpu_encoder_teardown_cond, &video->gpu_encoder_lifecycle_mutex) != 0) {
			blog(LOG_ERROR, "Could not wait for GPU encoder teardown");
			break;
		}
	}
	pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);

	stop_gpu_encoding_thread(video);

	obs_enter_graphics();
	pthread_mutex_lock(&video->gpu_encoder_mutex);
	free_gpu_encoding(video);
	pthread_mutex_unlock(&video->gpu_encoder_mutex);
	obs_leave_graphics();

	pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
	video->gpu_encoder_tearing_down = false;
	int broadcast_ret = pthread_cond_broadcast(&video->gpu_encoder_teardown_cond);
	if (broadcast_ret != 0)
		blog(LOG_ERROR, "Could not wake GPU encoder starts after teardown");
	pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);
	os_atomic_dec_long(&video->gpu_encoder_active);
}
#undef blog
#undef os_event_wait
#define os_event_wait oracle_os_event_wait
#undef video_output_dec_texture_encoders
#undef video_output_inc_texture_encoders
#undef stop_gpu_encoding_thread
#undef free_gpu_encoding
#undef init_gpu_encoding
#undef obs_leave_graphics
#undef obs_enter_graphics
#undef pthread_cond_broadcast
#undef pthread_cond_wait
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_cond_broadcast")
#pragma pop_macro("pthread_cond_wait")
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
#undef os_atomic_dec_long
#undef os_atomic_inc_long
#undef get_mix_for_video
#undef stop_gpu_encode
#undef start_gpu_encode
