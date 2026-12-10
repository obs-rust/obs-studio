/* Original start_raw_video() / stop_raw_video() (#6420), renamed
 * oracle_start_raw_video / oracle_stop_raw_video, over recording stand-ins
 * for get_mix_for_video(), video_output_connect2() and
 * video_output_disconnect2(), and the real-named adapters of
 * obs-raw-video-start-stop-fields.c.h. Under cargo test those adapters are
 * the only definitions of their real names. The Rust shim's Tier 3 probe
 * runs start_raw_video_with() / stop_raw_video_with() over the same
 * stand-ins, the count moves going through oracle_rvss_raise/lower, which
 * record and then call the real adapters; the original's
 * os_atomic_inc_long / os_atomic_dec_long record the same way and then move
 * the count. Both sides leave one log (each call with its arguments, the
 * count's address for a move) and the fixture mixes' counts to compare.
 *
 * Excluded: an uninitialized core and a dead video or mix (outside the
 * original's contract; the real connection and lookup stay covered by
 * video-io's and get_mix_for_video's own Tier 3 and the unchanged Tier 2
 * tests). No intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

enum {
	RVSS_GET_MIX = 1,
	RVSS_CONNECT = 2,
	RVSS_DISCONNECT = 3,
	RVSS_INC = 4,
	RVSS_DEC = 5,
};

#define RVSS_LOG_MAX 16
#define RVSS_WORDS 6
#define RVSS_MIXES 2

static uintptr_t rvss_log[RVSS_LOG_MAX][RVSS_WORDS];
static size_t rvss_count;
static struct obs_core_video_mix rvss_mixes[RVSS_MIXES];
static struct obs_core_video_mix *rvss_found;
static bool rvss_answer;

static void rvss_record(uintptr_t kind, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, uintptr_t e)
{
	if (rvss_count < RVSS_LOG_MAX) {
		uintptr_t *row = rvss_log[rvss_count];
		row[0] = kind;
		row[1] = a;
		row[2] = b;
		row[3] = c;
		row[4] = d;
		row[5] = e;
	}
	++rvss_count;
}

/* Clears the log and the fixture mixes' counts to `start`; the lookup will
 * answer fixture mix `found` (or NULL for any other value) and the
 * connection `answer`. */
void oracle_rvss_reset(size_t found, bool answer, long start);
void oracle_rvss_reset(size_t found, bool answer, long start)
{
	rvss_count = 0;
	memset(rvss_log, 0, sizeof(rvss_log));
	memset(rvss_mixes, 0x5a, sizeof(rvss_mixes));
	for (size_t i = 0; i < RVSS_MIXES; i++)
		rvss_mixes[i].raw_active = start;
	rvss_found = found < RVSS_MIXES ? &rvss_mixes[found] : NULL;
	rvss_answer = answer;
}

/* The address of fixture mix `index`'s raw_active, for the expected log. */
volatile long *oracle_rvss_counter(size_t index);
volatile long *oracle_rvss_counter(size_t index)
{
	return index < RVSS_MIXES ? &rvss_mixes[index].raw_active : NULL;
}

/* The fixture mix's raw_active count. */
long oracle_rvss_raw_active(size_t index);
long oracle_rvss_raw_active(size_t index)
{
	return index < RVSS_MIXES ? rvss_mixes[index].raw_active : 0;
}

/* Whether every byte of the fixture mixes besides raw_active is untouched. */
bool oracle_rvss_untouched(void);
bool oracle_rvss_untouched(void)
{
	for (size_t i = 0; i < RVSS_MIXES; i++) {
		const unsigned char *bytes = (const unsigned char *)&rvss_mixes[i];
		const size_t at = offsetof(struct obs_core_video_mix, raw_active);
		for (size_t b = 0; b < sizeof(rvss_mixes[i]); b++) {
			if (b >= at && b < at + sizeof(rvss_mixes[i].raw_active))
				continue;
			if (bytes[b] != 0x5a)
				return false;
		}
	}
	return true;
}

struct obs_core_video_mix *oracle_rvss_get_mix(video_t *v);
struct obs_core_video_mix *oracle_rvss_get_mix(video_t *v)
{
	rvss_record(RVSS_GET_MIX, (uintptr_t)v, 0, 0, 0, 0);
	return rvss_found;
}

bool oracle_rvss_connect(video_t *v, const struct video_scale_info *conversion, uint32_t frame_rate_divisor,
			 void (*callback)(void *param, struct video_data *frame), void *param);
bool oracle_rvss_connect(video_t *v, const struct video_scale_info *conversion, uint32_t frame_rate_divisor,
			 void (*callback)(void *param, struct video_data *frame), void *param)
{
	rvss_record(RVSS_CONNECT, (uintptr_t)v, (uintptr_t)conversion, frame_rate_divisor, (uintptr_t)callback,
		    (uintptr_t)param);
	return rvss_answer;
}

bool oracle_rvss_disconnect(video_t *v, void (*callback)(void *param, struct video_data *frame), void *param);
bool oracle_rvss_disconnect(video_t *v, void (*callback)(void *param, struct video_data *frame), void *param)
{
	rvss_record(RVSS_DISCONNECT, (uintptr_t)v, (uintptr_t)callback, (uintptr_t)param, 0, 0);
	return rvss_answer;
}

static long rvss_inc_long(volatile long *val)
{
	rvss_record(RVSS_INC, (uintptr_t)val, 0, 0, 0, 0);
	return ++*val;
}

static long rvss_dec_long(volatile long *val)
{
	rvss_record(RVSS_DEC, (uintptr_t)val, 0, 0, 0, 0);
	return --*val;
}

void oracle_start_raw_video(video_t *v, const struct video_scale_info *conversion, uint32_t frame_rate_divisor,
			    void (*callback)(void *param, struct video_data *frame), void *param);
void oracle_stop_raw_video(video_t *v, void (*callback)(void *param, struct video_data *frame), void *param);

#define start_raw_video oracle_start_raw_video
#define stop_raw_video oracle_stop_raw_video
#define get_mix_for_video oracle_rvss_get_mix
#define video_output_connect2 oracle_rvss_connect
#define video_output_disconnect2 oracle_rvss_disconnect
#define os_atomic_inc_long rvss_inc_long
#define os_atomic_dec_long rvss_dec_long
#include "libobs/obs-raw-video-start-stop.c.h"
#undef os_atomic_dec_long
#undef os_atomic_inc_long
#undef video_output_disconnect2
#undef video_output_connect2
#undef get_mix_for_video
#undef stop_raw_video
#undef start_raw_video

#include "raw_video_start_stop_fields.inc"

/* The shim's count moves: recorded like the original's, then the real
 * adapters move the count. */
void oracle_rvss_raise(struct obs_core_video_mix *mix);
void oracle_rvss_raise(struct obs_core_video_mix *mix)
{
	rvss_record(RVSS_INC, (uintptr_t)&mix->raw_active, 0, 0, 0, 0);
	obs_raw_video_raw_active_inc(mix);
}

void oracle_rvss_lower(struct obs_core_video_mix *mix);
void oracle_rvss_lower(struct obs_core_video_mix *mix)
{
	rvss_record(RVSS_DEC, (uintptr_t)&mix->raw_active, 0, 0, 0, 0);
	obs_raw_video_raw_active_dec(mix);
}

/* Copies the log out: the count of calls (may exceed RVSS_LOG_MAX), and up
 * to max rows of six words each: kind and up to five arguments. */
size_t oracle_rvss_log(uintptr_t *out, size_t max);
size_t oracle_rvss_log(uintptr_t *out, size_t max)
{
	size_t n = rvss_count < RVSS_LOG_MAX ? rvss_count : RVSS_LOG_MAX;
	for (size_t i = 0; i < n && i < max; i++)
		for (size_t w = 0; w < RVSS_WORDS; w++)
			out[i * RVSS_WORDS + w] = rvss_log[i][w];
	return rvss_count;
}
