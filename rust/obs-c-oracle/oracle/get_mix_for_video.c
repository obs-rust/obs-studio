/* Original get_mix_for_video() (#6416), renamed oracle_get_mix_for_video,
 * and the real-header adapters of obs-get-mix-for-video-fields.c.h on one
 * recording fixture core. Under cargo test these adapters are the only
 * definitions of their real names, so the Rust shim reaches this fixture.
 * Every read of the core (one per list element indexed, so an early or late
 * stop shows) and the mutex lock and unlock are traced; the probe runs the
 * original and a candidate on the same fixture and reports, instead of
 * aborting, any difference in the answer or the trace, the mutex left held,
 * or any byte of the mix list or the mixes changed, so mutants are
 * observable.
 *
 * Excluded: an uninitialized core, a NULL or dead listed mix and a
 * concurrent mix list change (outside the original's contract; the real
 * lifecycle stays unchanged Tier 2, test_encoder_video_tex_active and the
 * encoder tests). No intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <string.h>

#define GMFV_POOL 8
#define GMFV_VIDEOS 4
#define GMFV_LIST 16
#define GMFV_TRACE 160

static _Thread_local struct obs_core gmfv_core;
static _Thread_local struct obs_core_video_mix gmfv_pool[GMFV_POOL];
static _Thread_local struct obs_core_video_mix *gmfv_storage[GMFV_LIST];
static _Thread_local unsigned char gmfv_tokens[GMFV_VIDEOS];
static _Thread_local bool gmfv_locked;
static _Thread_local char gmfv_trace[GMFV_TRACE];
static _Thread_local size_t gmfv_trace_len;

static void gmfv_event(char value)
{
	if (gmfv_trace_len + 1 < sizeof(gmfv_trace)) {
		gmfv_trace[gmfv_trace_len++] = value;
		gmfv_trace[gmfv_trace_len] = '\0';
	}
}

/* 'o' reads the core. */
static struct obs_core *gmfv_read_core(void)
{
	gmfv_event('o');
	return &gmfv_core;
}

/* 'L' locks; 'R' marks a recursive lock or another mutex. */
static int gmfv_lock(pthread_mutex_t *mutex)
{
	if (mutex != &gmfv_core.video.mixes_mutex || gmfv_locked)
		gmfv_event('R');
	gmfv_event('L');
	int result = pthread_mutex_lock(mutex);
	gmfv_locked = true;
	return result;
}

/* 'U' unlocks; 'R' marks an unlock without the lock or of another mutex. */
static int gmfv_unlock(pthread_mutex_t *mutex)
{
	if (mutex != &gmfv_core.video.mixes_mutex || !gmfv_locked)
		gmfv_event('R');
	gmfv_event('U');
	gmfv_locked = false;
	return pthread_mutex_unlock(mutex);
}

struct obs_core_video_mix *oracle_get_mix_for_video(video_t *v);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock gmfv_lock
#define pthread_mutex_unlock gmfv_unlock
#define obs gmfv_read_core()
#define get_mix_for_video oracle_get_mix_for_video
#include "libobs/obs-encoder-video-tex-active-mix.c.h"
#undef get_mix_for_video
#include "get_mix_for_video_fields.inc"
#undef obs
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef struct obs_core_video_mix *(*gmfv_fn)(video_t *v);

/* Video 0 is NULL; video k (1..3) is a distinct token address. */
static video_t *gmfv_video_of(uint8_t video)
{
	video = (uint8_t)(video % GMFV_VIDEOS);
	return video ? (video_t *)&gmfv_tokens[video] : NULL;
}

struct gmfv_result {
	char trace[GMFV_TRACE];
	/* The pool index of the answer, -1 for NULL, -2 for anything else. */
	int answer;
	bool untouched;
};

/* `list` names pool mixes (duplicates allowed); `videos` holds each pool
 * mix's video (0 NULL, 1..3 tokens). The bytes around the video are filled,
 * so a write anywhere in a mix shows. */
static void gmfv_arm(const uint8_t *list, size_t count, const uint8_t *videos)
{
	memset(&gmfv_core, 0, sizeof(gmfv_core));
	memset(gmfv_pool, 0x77, sizeof(gmfv_pool));
	memset(gmfv_storage, 0, sizeof(gmfv_storage));
	for (size_t i = 0; i < GMFV_POOL; i++)
		gmfv_pool[i].video = gmfv_video_of(videos[i]);
	pthread_mutex_init(&gmfv_core.video.mixes_mutex, NULL);
	for (size_t i = 0; i < count; i++)
		gmfv_storage[i] = &gmfv_pool[list[i] % GMFV_POOL];
	gmfv_core.video.mixes.array = gmfv_storage;
	gmfv_core.video.mixes.num = count;
	gmfv_core.video.mixes.capacity = GMFV_LIST;
	gmfv_locked = false;
	gmfv_trace_len = 0;
	gmfv_trace[0] = '\0';
}

static int gmfv_index(const struct obs_core_video_mix *mix)
{
	if (!mix)
		return -1;
	for (size_t i = 0; i < GMFV_POOL; i++) {
		if (mix == &gmfv_pool[i])
			return (int)i;
	}
	return -2;
}

static void gmfv_run(gmfv_fn lookup, const uint8_t *list, size_t count, const uint8_t *videos, uint8_t video,
		     struct gmfv_result *out)
{
	static _Thread_local struct obs_core_video_mix pool_before[GMFV_POOL];
	static _Thread_local struct obs_core_video_mix *storage_before[GMFV_LIST];
	gmfv_arm(list, count, videos);
	memcpy(pool_before, gmfv_pool, sizeof(gmfv_pool));
	memcpy(storage_before, gmfv_storage, sizeof(gmfv_storage));
	out->answer = gmfv_index(lookup(gmfv_video_of(video)));
	memcpy(out->trace, gmfv_trace, sizeof(out->trace));
	out->untouched = memcmp(gmfv_pool, pool_before, sizeof(gmfv_pool)) == 0 &&
			 memcmp(gmfv_storage, storage_before, sizeof(gmfv_storage)) == 0 && !gmfv_locked &&
			 gmfv_core.video.mixes.array == gmfv_storage && gmfv_core.video.mixes.num == count &&
			 gmfv_core.video.mixes.capacity == GMFV_LIST;
	pthread_mutex_destroy(&gmfv_core.video.mixes_mutex);
}

/* 0: match. 1: the answers differ, 2: the traces differ, 4: the candidate
 * (or the original) left the mutex held or changed a byte of the list or a
 * mix. 0x100: the list is too long for the fixture. */
unsigned oracle_get_mix_for_video_probe(gmfv_fn candidate, const uint8_t *list, size_t count, const uint8_t *videos,
					uint8_t video);
unsigned oracle_get_mix_for_video_probe(gmfv_fn candidate, const uint8_t *list, size_t count, const uint8_t *videos,
					uint8_t video)
{
	static _Thread_local struct gmfv_result original, actual;
	if (count > GMFV_LIST)
		return 0x100;
	gmfv_run(oracle_get_mix_for_video, list, count, videos, video, &original);
	gmfv_run(candidate, list, count, videos, video, &actual);
	unsigned diff = 0;
	if (original.answer != actual.answer)
		diff |= 1;
	if (strcmp(original.trace, actual.trace) != 0)
		diff |= 2;
	if (!actual.untouched || !original.untouched)
		diff |= 4;
	return diff;
}

/* No stdio here: an oracle member defining the UCRT stdio inlines can be
 * pulled into unrelated Windows test links. */
static void gmfv_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

/* The original's answer (pool index, -1 NULL) and trace, for the
 * characterization checks. */
int oracle_get_mix_for_video_original(const uint8_t *list, size_t count, const uint8_t *videos, uint8_t video,
				      char *trace, size_t trace_size);
int oracle_get_mix_for_video_original(const uint8_t *list, size_t count, const uint8_t *videos, uint8_t video,
				      char *trace, size_t trace_size)
{
	static _Thread_local struct gmfv_result result;
	if (count > GMFV_LIST)
		return -3;
	gmfv_run(oracle_get_mix_for_video, list, count, videos, video, &result);
	gmfv_copy(trace, trace_size, result.trace);
	return result.answer;
}

/* The adapters' reads against the real fields. */
bool oracle_get_mix_for_video_adapters(void);
bool oracle_get_mix_for_video_adapters(void)
{
	static const uint8_t list[] = {3, 1};
	uint8_t videos[GMFV_POOL] = {0};
	videos[3] = 2;
	gmfv_arm(list, 2, videos);
	obs_get_mix_for_video_lock();
	bool ok = gmfv_locked && obs_get_mix_for_video_count() == 2 && obs_get_mix_for_video_at(0) == &gmfv_pool[3] &&
		  obs_get_mix_for_video_at(1) == &gmfv_pool[1] &&
		  obs_get_mix_for_video_video(&gmfv_pool[3]) == (video_t *)&gmfv_tokens[2] &&
		  obs_get_mix_for_video_video(&gmfv_pool[1]) == NULL;
	obs_get_mix_for_video_unlock();
	ok = ok && !gmfv_locked && strcmp(gmfv_trace, "oLooooU") == 0;
	pthread_mutex_destroy(&gmfv_core.video.mixes_mutex);
	return ok;
}
