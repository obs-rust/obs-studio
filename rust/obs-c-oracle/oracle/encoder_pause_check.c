/* Tier 3 (#6670): the unchanged pause_reset(), video_pause_check() and
 * audio_pause_check() of libobs/obs-encoder-pause-check.c.h, renamed
 * oracle_*, against the Rust exports.
 *
 * Both run on a real struct pause_data and struct audio_data through the
 * same recording stand-ins for pthread_mutex_lock() and
 * pthread_mutex_unlock(); the exports reach the record and the buffer
 * through the production adapter (libobs/obs-encoder-pause-check-fields.c.h,
 * compiled here under its own names, the one definition of each adapter in
 * the oracle library). The original asks the decisions under their real
 * names, which are the Rust exports of obs-output (encoder_pause), as in
 * hybrid libobs before this port, so the comparison holds the orchestration
 * alone; the decisions' own differences are compared in
 * encoder_pause_parity.rs.
 *
 * The record holds scrambled times until the lock: the lock stand-in puts
 * the probe's times in, so a read before the lock sees the scrambled ones.
 * The unlock stand-in snapshots the record and the buffer, then scrambles
 * the record again, so a read or write of the record after the unlock shows.
 * No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include "pause_record.h"
#include <string.h>

#if defined(_MSC_VER)
#define EPC_TLS __declspec(thread)
#else
#define EPC_TLS _Thread_local
#endif

/* One probe, as the Rust test passes it; every field 64 bits. */
struct epc_probe {
	/* In: the record's times, the buffer's frames and timestamp, and a
	 * bit per set plane. Out: the record and buffer at the unlock. */
	uint64_t last_video_ts;
	uint64_t ts_start;
	uint64_t ts_end;
	uint64_t ts_offset;
	uint64_t frames;
	uint64_t timestamp;
	uint64_t planes;
	/* Out: each plane's move from where it started (0 for NULL). */
	uint64_t moved[MAX_AV_PLANES];
	/* Out: the buffer after the call, as above. */
	uint64_t final_frames;
	uint64_t final_timestamp;
	uint64_t final_planes;
	uint64_t final_moved[MAX_AV_PLANES];
	/* Out: lock and unlock calls, whether one came out of order or on
	 * another mutex, and the result. */
	uint64_t locks;
	uint64_t unlocks;
	uint64_t misuse;
	uint64_t result;
};

static EPC_TLS struct pause_data *epc_pause;
static EPC_TLS struct audio_data *epc_data;
static EPC_TLS struct epc_probe *epc_current;
static EPC_TLS uint8_t *epc_start[MAX_AV_PLANES];

#define EPC_SCRAMBLE 0x5a5a5a5a5a5a5a5aULL

static void epc_scramble(struct pause_data *pause)
{
	pause->last_video_ts = EPC_SCRAMBLE ^ 1;
	pause->ts_start = EPC_SCRAMBLE ^ 2;
	pause->ts_end = EPC_SCRAMBLE ^ 3;
	pause->ts_offset = EPC_SCRAMBLE ^ 4;
}

static void epc_buffer(const struct audio_data *data, uint64_t *frames, uint64_t *timestamp, uint64_t *planes,
		       uint64_t *moved)
{
	*frames = data->frames;
	*timestamp = data->timestamp;
	*planes = 0;
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		moved[i] = 0;
		if (data->data[i]) {
			*planes |= 1ULL << i;
			moved[i] = (uint64_t)((uintptr_t)data->data[i] - (uintptr_t)epc_start[i]);
		}
	}
}

int epc_lock(pthread_mutex_t *mutex);
int epc_unlock(pthread_mutex_t *mutex);

int epc_lock(pthread_mutex_t *mutex)
{
	struct epc_probe *p = epc_current;
	if (mutex != &epc_pause->mutex || p->locks != p->unlocks)
		p->misuse = 1;
	p->locks++;
	epc_pause->last_video_ts = p->last_video_ts;
	epc_pause->ts_start = p->ts_start;
	epc_pause->ts_end = p->ts_end;
	epc_pause->ts_offset = p->ts_offset;
	return 0;
}

int epc_unlock(pthread_mutex_t *mutex)
{
	struct epc_probe *p = epc_current;
	if (mutex != &epc_pause->mutex || p->locks != p->unlocks + 1)
		p->misuse = 1;
	p->unlocks++;
	p->last_video_ts = epc_pause->last_video_ts;
	p->ts_start = epc_pause->ts_start;
	p->ts_end = epc_pause->ts_end;
	p->ts_offset = epc_pause->ts_offset;
	if (epc_data)
		epc_buffer(epc_data, &p->frames, &p->timestamp, &p->planes, p->moved);
	epc_scramble(epc_pause);
	return 0;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock epc_lock
#define pthread_mutex_unlock epc_unlock

/* The production adapter the Rust exports call, under its real names. */
#include "libobs/obs-encoder-pause-check-fields.c.h"

/* The originals, renamed. */
void oracle_pause_reset(struct pause_data *pause);
bool oracle_video_pause_check(struct pause_data *pause, uint64_t timestamp);
bool oracle_audio_pause_check(struct pause_data *pause, struct audio_data *data, size_t sample_rate,
			      size_t sample_bytes);
#define pause_reset oracle_pause_reset
#define video_pause_check oracle_video_pause_check
#define audio_pause_check oracle_audio_pause_check
#include "libobs/obs-encoder-pause-check.c.h"
#undef audio_pause_check
#undef video_pause_check
#undef pause_reset

#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef void (*epc_reset_fn)(struct pause_data *pause);
typedef bool (*epc_video_fn)(struct pause_data *pause, uint64_t timestamp);
typedef bool (*epc_audio_fn)(struct pause_data *pause, struct audio_data *data, size_t sample_rate,
			     size_t sample_bytes);

/* The Rust owner of the pause record locks through the same recorder. */
static const struct oracle_pause_record_hooks pause_hooks = {epc_lock, epc_unlock};

/* Planes point into one array, plane i at 0x100 * i. */
static uint8_t epc_samples[MAX_AV_PLANES * 0x100];

/* Run `reset` (op 0), `video` (op 1, frame `ts`) or `audio` (op 2) once on
 * a record and buffer built from `probe`, and write what the unlock saw and
 * the buffer after the call back into `probe`. An audio probe with a pause
 * on (`ts_start` not 0) must have a `sample_rate` that is not 0: both sides
 * trap on it. */
void oracle_encoder_pause_check_probe(uint32_t op, struct epc_probe *probe, uint64_t ts, uint64_t sample_rate,
				      uint64_t sample_bytes, epc_reset_fn reset, epc_video_fn video,
				      epc_audio_fn audio);
void oracle_encoder_pause_check_probe(uint32_t op, struct epc_probe *probe, uint64_t ts, uint64_t sample_rate,
				      uint64_t sample_bytes, epc_reset_fn reset, epc_video_fn video, epc_audio_fn audio)
{
	struct pause_data pause;
	struct audio_data data;
	memset(&pause, 0, sizeof(pause));
	memset(&data, 0, sizeof(data));
	epc_scramble(&pause);
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		epc_start[i] = epc_samples + 0x100 * i;
		if (probe->planes & (1ULL << i))
			data.data[i] = epc_start[i];
	}
	data.frames = (uint32_t)probe->frames;
	data.timestamp = probe->timestamp;
	memset(probe->moved, 0, sizeof(probe->moved));
	probe->locks = 0;
	probe->unlocks = 0;
	probe->misuse = 0;
	probe->result = 0;

	epc_pause = &pause;
	epc_data = op == 2 ? &data : NULL;
	epc_current = probe;
	oracle_pause_record_set(&pause_hooks);
	switch (op) {
	case 0:
		reset(&pause);
		break;
	case 1:
		probe->result = video(&pause, ts);
		break;
	default:
		probe->result = audio(&pause, &data, (size_t)sample_rate, (size_t)sample_bytes);
		break;
	}
	epc_buffer(&data, &probe->final_frames, &probe->final_timestamp, &probe->final_planes, probe->final_moved);
	epc_pause = NULL;
	epc_data = NULL;
	epc_current = NULL;
	oracle_pause_record_set(NULL);
}

/* MAX_AV_PLANES as the C sees it. */
size_t oracle_encoder_pause_check_max_planes(void);
size_t oracle_encoder_pause_check_max_planes(void)
{
	return MAX_AV_PLANES;
}
