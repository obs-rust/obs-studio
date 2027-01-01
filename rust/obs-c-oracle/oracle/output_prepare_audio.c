/* Tier 3 (#6729): the unchanged prepare_audio() of
 * libobs/obs-output-prepare-audio.c.h, renamed oracle_prepare_audio(), on
 * the C decisions of oracle/output_raw_audio.c and
 * oracle/output_raw_audio_trim.c, against the Rust export
 * obs_output_prepare_audio().
 *
 * Both run over the same real-layout struct obs_output and packets. The
 * export reaches the output through the production adapter
 * (libobs/obs-output-prepare-audio-fields.c.h, compiled here under its own
 * names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of the pause mutex's lock and unlock:
 * the pause record holds a decoy last_video_ts outside its lock, the lock
 * stand-in puts the real one in and the unlock stand-in logs the output's
 * video_start_ts and puts the decoy back. A read of last_video_ts before
 * the lock or a write of video_start_ts after the unlock changes the run.
 * Each run gives the result, the new packet field by field (or that it was
 * not written), the output's video_start_ts afterwards and the lock log.
 * Planted mutants of the original run through the same fixture.
 *
 * The plane addresses are never dereferenced; both sides move them by the
 * same byte counts. Callers keep the sample rate above 0 (the trim oracle
 * divides by it).
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include "pause_record.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define OPA_TLS __declspec(thread)
#else
#define OPA_TLS _Thread_local
#endif

#define OPA_LOG_MAX 8

static const uint64_t opa_decoy = 0x5a5a5a5a5a5a5a5aULL;

enum opa_op {
	OPA_LOCK = 1,
	OPA_UNLOCK,
};

/* One call as the Rust test scripts it. */
struct opa_input {
	uint64_t video_start_ts;
	uint64_t last_video_ts;
	uint64_t timestamp;
	uint64_t sample_rate;
	uint64_t audio_size;
	uint64_t planes;
	uint32_t flags;
	uint32_t frames;
};

struct opa_entry {
	uint32_t op;
	uint32_t depth;
	uint64_t video_start_ts;
};

/* One run, field by field (no padding is compared). */
struct opa_run {
	uint8_t kept;
	uint8_t written;
	uint8_t pad[2];
	uint32_t frames;
	uint64_t timestamp;
	uint64_t data[MAX_AV_PLANES];
	uint64_t video_start_ts;
	uint32_t depth;
	uint32_t log_count;
	struct opa_entry log[OPA_LOG_MAX];
};

struct opa_fixture {
	struct obs_output output;
	uint64_t last_video_ts;
	uint32_t depth;
	struct opa_run *run;
};

static OPA_TLS struct opa_fixture *current;

static void opa_record(uint32_t op)
{
	struct opa_fixture *f = current;
	struct opa_run *run = f->run;
	if (run->log_count < OPA_LOG_MAX) {
		struct opa_entry *e = &run->log[run->log_count];
		e->op = op;
		e->depth = f->depth;
		e->video_start_ts = f->output.video_start_ts;
	}
	run->log_count++;
}

static int opa_lock(pthread_mutex_t *mutex)
{
	struct opa_fixture *f = current;
	if (mutex != &f->output.pause.mutex)
		abort();
	f->depth++;
	opa_record(OPA_LOCK);
	f->output.pause.last_video_ts = f->last_video_ts;
	return 0;
}

static int opa_unlock(pthread_mutex_t *mutex)
{
	struct opa_fixture *f = current;
	if (mutex != &f->output.pause.mutex)
		abort();
	f->depth--;
	opa_record(OPA_UNLOCK);
	f->output.pause.last_video_ts = opa_decoy;
	return 0;
}

/* The C decisions the original calls. */
bool oracle_obs_output_raw_audio_passthrough(uint32_t flags);
bool oracle_obs_output_raw_audio_video_unset(uint64_t video_start_ts);
bool oracle_obs_output_raw_audio_before_video(uint64_t timestamp, uint64_t video_start_ts);
bool oracle_obs_output_raw_audio_ends_before(uint64_t timestamp, uint64_t duration_ns, uint64_t video_start_ts);
uint64_t oracle_obs_output_raw_audio_cut_ns(uint64_t video_start_ts, uint64_t timestamp);
uint64_t oracle_obs_output_raw_audio_cut_ts(uint64_t timestamp, uint64_t cut_ns);
size_t oracle_obs_output_raw_audio_cut_bytes(size_t audio_size, uint64_t cut_frames);
uint32_t oracle_obs_output_raw_audio_cut_frames(uint32_t frames, uint64_t cut_frames);
uint64_t oracle_obs_output_raw_audio_trim_duration(uint32_t frames, size_t sample_rate);
uint64_t oracle_obs_output_raw_audio_trim_frames(uint64_t cut_ns, size_t sample_rate);

/* The original and the adapter, their mutex calls the stand-ins. */
/* windows-gnu builds the oracle with -Dpthread_*=oracle_pthread_*. */
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock opa_lock
#define pthread_mutex_unlock opa_unlock

/* The production adapter the Rust export calls, under its real names. Its
 * inline forwarder names the export and is never used here. */
#include "libobs/obs-output-prepare-audio-fields.c.h"

/* The original, on the C decisions. */
#define obs_output_raw_audio_passthrough oracle_obs_output_raw_audio_passthrough
#define obs_output_raw_audio_video_unset oracle_obs_output_raw_audio_video_unset
#define obs_output_raw_audio_before_video oracle_obs_output_raw_audio_before_video
#define obs_output_raw_audio_ends_before oracle_obs_output_raw_audio_ends_before
#define obs_output_raw_audio_cut_ns oracle_obs_output_raw_audio_cut_ns
#define obs_output_raw_audio_cut_ts oracle_obs_output_raw_audio_cut_ts
#define obs_output_raw_audio_cut_bytes oracle_obs_output_raw_audio_cut_bytes
#define obs_output_raw_audio_cut_frames oracle_obs_output_raw_audio_cut_frames
#define obs_output_raw_audio_trim_duration oracle_obs_output_raw_audio_trim_duration
#define obs_output_raw_audio_trim_frames oracle_obs_output_raw_audio_trim_frames
#define prepare_audio oracle_prepare_audio
#include "libobs/obs-output-prepare-audio.c.h"
#undef prepare_audio

/* Planted mutants of the original, each one change. */
struct opa_shape {
	bool ignore_flags;
	bool read_before_lock;
	bool write_after_unlock;
	bool no_recheck;
	bool copy_before_recheck;
	bool ends_before_strict;
	bool extra_plane;
	bool keep_timestamp;
	bool keep_frames;
	bool fill_always;
	bool cut_from_new_after_move;
};

static OPA_TLS const struct opa_shape *current_shape;

static bool opa_mutant(struct obs_output *output, const struct audio_data *old, struct audio_data *new)
{
	const struct opa_shape *m = current_shape;
	if (!m->ignore_flags && obs_output_raw_audio_passthrough(output->info.flags)) {
		*new = *old;
		return true;
	}

	if (m->fill_always || obs_output_raw_audio_video_unset(output->video_start_ts)) {
		if (m->read_before_lock) {
			uint64_t last = output->pause.last_video_ts;
			pthread_mutex_lock(&output->pause.mutex);
			output->video_start_ts = last;
			pthread_mutex_unlock(&output->pause.mutex);
		} else if (m->write_after_unlock) {
			pthread_mutex_lock(&output->pause.mutex);
			uint64_t last = output->pause.last_video_ts;
			pthread_mutex_unlock(&output->pause.mutex);
			output->video_start_ts = last;
		} else {
			pthread_mutex_lock(&output->pause.mutex);
			output->video_start_ts = output->pause.last_video_ts;
			pthread_mutex_unlock(&output->pause.mutex);
		}
	}

	if (m->copy_before_recheck)
		*new = *old;

	if (!m->no_recheck && obs_output_raw_audio_video_unset(output->video_start_ts))
		return false;

	*new = *old;

	if (obs_output_raw_audio_before_video(old->timestamp, output->video_start_ts)) {
		uint64_t duration = obs_output_raw_audio_trim_duration(old->frames, output->sample_rate);
		uint64_t cutoff;

		if (m->ends_before_strict
			    ? old->timestamp + duration < output->video_start_ts
			    : obs_output_raw_audio_ends_before(old->timestamp, duration, output->video_start_ts))
			return false;

		if (!m->keep_timestamp) {
			cutoff = obs_output_raw_audio_cut_ns(output->video_start_ts, old->timestamp);
			new->timestamp = obs_output_raw_audio_cut_ts(new->timestamp, cutoff);
		}
		cutoff = obs_output_raw_audio_cut_ns(output->video_start_ts,
						     m->cut_from_new_after_move ? new->timestamp : old->timestamp);

		cutoff = obs_output_raw_audio_trim_frames(cutoff, output->sample_rate);

		size_t planes = output->planes + (m->extra_plane ? 1 : 0);
		for (size_t i = 0; i < planes && i < MAX_AV_PLANES; i++)
			new->data[i] += obs_output_raw_audio_cut_bytes(output->audio_size, cutoff);
		if (!m->keep_frames)
			new->frames = obs_output_raw_audio_cut_frames(new->frames, cutoff);
	}

	return true;
}

static const struct opa_shape shapes[] = {
	{.ignore_flags = true}, {.read_before_lock = true},        {.write_after_unlock = true},
	{.no_recheck = true},   {.copy_before_recheck = true},     {.ends_before_strict = true},
	{.extra_plane = true},  {.keep_timestamp = true},          {.keep_frames = true},
	{.fill_always = true},  {.cut_from_new_after_move = true},
};

#define OPA_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef bool (*opa_fn)(struct obs_output *output, const struct audio_data *old, struct audio_data *new);

/* Plane i of a packet: an address never dereferenced. */
static uint8_t *opa_plane(size_t i)
{
	return (uint8_t *)(uintptr_t)(0x10000000u + i * 0x100000u);
}

static void opa_sentinel(struct audio_data *packet)
{
	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		packet->data[i] = (uint8_t *)(uintptr_t)0xdead;
	packet->frames = 0xdead;
	packet->timestamp = 0xdeadbeef;
}

static bool opa_is_sentinel(const struct audio_data *packet)
{
	struct audio_data s;
	opa_sentinel(&s);
	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		if (packet->data[i] != s.data[i])
			return false;
	return packet->frames == s.frames && packet->timestamp == s.timestamp;
}

/* The Rust owner of the pause record locks through the same recorder. */
static const struct oracle_pause_record_hooks pause_hooks = {opa_lock, opa_unlock};

static void opa_run(opa_fn fn, const struct opa_input *in, struct opa_run *run)
{
	struct opa_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->output.context.name = "prepare-audio output";
	f->output.info.flags = in->flags;
	f->output.video_start_ts = in->video_start_ts;
	f->output.pause.last_video_ts = opa_decoy;
	f->last_video_ts = in->last_video_ts;
	f->output.sample_rate = (size_t)in->sample_rate;
	f->output.audio_size = (size_t)in->audio_size;
	f->output.planes = (size_t)in->planes;

	struct audio_data old;
	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		old.data[i] = opa_plane(i);
	old.frames = in->frames;
	old.timestamp = in->timestamp;
	struct audio_data new;
	opa_sentinel(&new);

	current = f;
	oracle_pause_record_set(&pause_hooks);
	bool kept = fn(&f->output, &old, &new);
	current = NULL;
	oracle_pause_record_set(NULL);

	run->kept = kept ? 1 : 0;
	run->written = opa_is_sentinel(&new) ? 0 : 1;
	run->frames = new.frames;
	run->timestamp = new.timestamp;
	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		run->data[i] = (uint64_t)(uintptr_t)new.data[i];
	run->video_start_ts = f->output.video_start_ts;
	run->depth = f->depth;
	free(f);
}

static bool original_body(struct obs_output *output, const struct audio_data *old, struct audio_data *new)
{
	return oracle_prepare_audio(output, old, new);
}

void oracle_output_prepare_audio_layout(size_t *out);
void oracle_output_prepare_audio_run(opa_fn fn, const struct opa_input *in, struct opa_run *run);
unsigned oracle_output_prepare_audio_mutants(void);
void oracle_output_prepare_audio_mutant_run(unsigned index, const struct opa_input *in, struct opa_run *run);

/* struct audio_data as the C sees it, and the sizes the Rust mirrors. */
void oracle_output_prepare_audio_layout(size_t *out)
{
	out[0] = sizeof(struct audio_data);
	out[1] = _Alignof(struct audio_data);
	out[2] = offsetof(struct audio_data, data);
	out[3] = offsetof(struct audio_data, frames);
	out[4] = offsetof(struct audio_data, timestamp);
	out[5] = MAX_AV_PLANES;
	out[6] = OBS_OUTPUT_VIDEO;
	out[7] = sizeof(struct opa_input);
	out[8] = sizeof(struct opa_run);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_prepare_audio_run(opa_fn fn, const struct opa_input *in, struct opa_run *run)
{
	opa_run(fn ? fn : original_body, in, run);
}

unsigned oracle_output_prepare_audio_mutants(void)
{
	return (unsigned)OPA_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_prepare_audio_mutant_run(unsigned index, const struct opa_input *in, struct opa_run *run)
{
	if (index >= OPA_MUTANTS)
		abort();
	current_shape = &shapes[index];
	opa_run(opa_mutant, in, run);
	current_shape = NULL;
}
