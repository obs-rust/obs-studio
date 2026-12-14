/* Tier 3 (#6757): the unchanged default_raw_audio_callback() of
 * libobs/obs-output-raw-audio-callback.c.h, renamed
 * oracle_default_raw_audio_callback(), against the Rust export
 * obs_output_raw_audio_callback().
 *
 * Both run over the same real-layout struct obs_output, with real per-mix
 * plane deques, the real block scratch and a real pause mutex, and the
 * same packet. The export reaches them through the production adapter
 * (libobs/obs-output-raw-audio-callback-fields.c.h, compiled here under
 * its own names, the one definition of each adapter in the oracle
 * library). Recording stand-ins take the place of data_active(),
 * prepare_audio() (which copies the packet and moves its timestamp, so a
 * body reading `in` where the C reads `out` shows), audio_pause_check()
 * (which can shorten the packet, so a body reading the frames before the
 * check shows), obs_output_profiler_begin() and _end() and the plugin's
 * raw_audio and raw_audio2. Each logs whether it got the output's own
 * records; a delivery logs the mix, frames, timestamp, the frame count when
 * it ran, whether every plane points at the output's scratch, the pause
 * mutex is free and the profiler bracket open, and a hash of the bytes of
 * every plane. Each run gives the log, the audio start, the frame count
 * and the bytes left in each plane of the mix afterwards. Planted mutants
 * of the original run through the same fixture.
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define OAC_TLS __declspec(thread)
#else
#define OAC_TLS _Thread_local
#endif

#define OAC_LOG_MAX 40
#define OAC_MAX_FRAMES 2048
#define OAC_MAX_SIZE 4

enum oac_op {
	OAC_DATA_ACTIVE = 1,
	OAC_PREPARE,
	OAC_PAUSE_CHECK,
	OAC_PROFILER_BEGIN,
	OAC_RAW_AUDIO,
	OAC_RAW_AUDIO2,
	OAC_PROFILER_END,
};

/* One call as the Rust test scripts it. */
struct oac_input {
	uint64_t packet_ts;
	uint64_t prep_shift;
	uint64_t audio_start_ts;
	uint64_t total_audio_frames;
	uint64_t ts_offset;
	uint64_t sample_rate;
	uint64_t start;
	uint32_t mix_idx;
	uint32_t planes;
	uint32_t audio_size;
	uint32_t frames;
	uint32_t prebuffered;
	uint32_t pause_cut;
	uint8_t active;
	uint8_t prepare_ok;
	uint8_t paused;
	uint8_t raw2;
	uint8_t pad[4];
};

/* One logged step. `ok` is 1 when the step got the output's own records
 * (and, for a delivery, the scratch planes, a free pause mutex and an open
 * profiler bracket); `arg` its scalar argument; for a delivery `mix`,
 * `frames`, `ts`, `total` (the frame count when it ran) and `hash` (of the
 * bytes of every plane). */
struct oac_entry {
	uint32_t op;
	uint32_t ok;
	uint64_t arg;
	uint64_t ts;
	uint64_t total;
	uint64_t hash;
	uint64_t mix;
	uint32_t frames;
	uint32_t pad;
};

struct oac_run {
	uint64_t audio_start_ts;
	uint64_t total_audio_frames;
	uint64_t left[MAX_AV_PLANES];
	uint64_t left_hash;
	uint32_t log_count;
	uint32_t pad;
	struct oac_entry log[OAC_LOG_MAX];
};

struct oac_fixture {
	struct obs_output output;
	struct audio_data in;
	uint8_t data[MAX_AV_PLANES][OAC_MAX_FRAMES * OAC_MAX_SIZE];
	const struct oac_input *cfg;
	struct oac_run *run;
	bool in_bracket;
};
static OAC_TLS struct oac_fixture *current;
static int oac_data_marker;

static uint64_t oac_hash(uint64_t h, const uint8_t *p, size_t n)
{
	for (size_t i = 0; i < n; i++) {
		h ^= p[i];
		h *= 1099511628211ULL;
	}
	return h;
}

static struct oac_entry *oac_record(uint32_t op, bool ok, uint64_t arg)
{
	struct oac_fixture *f = current;
	struct oac_run *run = f->run;
	struct oac_entry *e = NULL;
	if (run->log_count < OAC_LOG_MAX) {
		e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1 : 0;
		e->arg = arg;
		e->total = (uint64_t)f->output.total_audio_frames;
	}
	run->log_count++;
	return e;
}

/* data_active() of obs-output.c.h, which the adapter and the original
 * declare and call. */
static inline bool data_active(struct obs_output *output)
{
	struct oac_fixture *f = current;
	oac_record(OAC_DATA_ACTIVE, output == &f->output, 0);
	return f->cfg->active != 0;
}

/* prepare_audio() of obs-output-prepare-audio.c.h: copies the packet and
 * moves its timestamp. */
static inline bool prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new)
{
	struct oac_fixture *f = current;
	oac_record(OAC_PREPARE, output == &f->output && old == &f->in, 0);
	if (!f->cfg->prepare_ok)
		return false;
	*new = *old;
	new->timestamp += f->cfg->prep_shift;
	return true;
}

static bool oac_pause_check(struct pause_data *pause, struct audio_data *data, size_t sample_rate, size_t sample_bytes)
{
	struct oac_fixture *f = current;
	struct oac_entry *e = oac_record(OAC_PAUSE_CHECK,
					 pause == &f->output.pause && sample_rate == f->output.sample_rate &&
						 sample_bytes == f->output.audio_size,
					 data->timestamp);
	if (e)
		e->frames = data->frames;
	if (f->cfg->pause_cut <= data->frames)
		data->frames -= f->cfg->pause_cut;
	return f->cfg->paused != 0;
}

static uint64_t oac_profiler_begin(void)
{
	struct oac_fixture *f = current;
	oac_record(OAC_PROFILER_BEGIN, !f->in_bracket, 0);
	f->in_bracket = true;
	return f->cfg->start;
}

static void oac_profiler_end(struct obs_output_profiler_counters *counters, uint64_t start)
{
	struct oac_fixture *f = current;
	oac_record(OAC_PROFILER_END, counters == &f->output.profiler && f->in_bracket, start);
	f->in_bracket = false;
}

static void oac_deliver(uint32_t op, void *data, size_t mix_idx, struct audio_data *out)
{
	struct oac_fixture *f = current;
	struct obs_output *output = &f->output;
	bool ok = data == &oac_data_marker && f->in_bracket;
	uint64_t hash = 14695981039346656037ULL;

	if (pthread_mutex_trylock(&output->pause.mutex) == 0)
		pthread_mutex_unlock(&output->pause.mutex);
	else
		ok = false;

	for (size_t i = 0; i < output->planes; i++) {
		if (out->data[i] != (uint8_t *)output->audio_data[i])
			ok = false;
		else
			hash = oac_hash(hash, out->data[i], (size_t)out->frames * output->audio_size);
	}

	struct oac_entry *e = oac_record(op, ok, 0);
	if (e) {
		e->ts = out->timestamp;
		e->frames = out->frames;
		e->mix = mix_idx;
		e->hash = hash;
	}
}

static void oac_raw_audio(void *data, struct audio_data *frames)
{
	oac_deliver(OAC_RAW_AUDIO, data, SIZE_MAX, frames);
}

static void oac_raw_audio2(void *data, size_t idx, struct audio_data *frames)
{
	oac_deliver(OAC_RAW_AUDIO2, data, idx, frames);
}

#define audio_pause_check oac_pause_check
#define obs_output_profiler_begin oac_profiler_begin
#define obs_output_profiler_end oac_profiler_end

/* The production adapter the Rust export calls, under its real names. Its
 * inline forwarder names the export and is never used here. */
#include "libobs/obs-output-raw-audio-callback-fields.c.h"

/* The original. */
#define default_raw_audio_callback oracle_default_raw_audio_callback
#include "libobs/obs-output-raw-audio-callback.c.h"
#undef default_raw_audio_callback

/* Planted mutants of the original, each one change. */
struct oac_shape {
	bool ignore_active;
	bool ignore_prepare;
	bool ignore_pause;
	bool always_set_start;
	bool start_from_in;
	bool pop_at_equal;
	bool no_ts_offset;
	bool count_after_call;
	bool raw_audio_only;
	bool end_before_call;
	bool push_plane0_only;
	bool frames_before_pause;
};

static OAC_TLS const struct oac_shape *current_shape;

static void oac_mutant(void *param, size_t mix_idx, struct audio_data *in)
{
	const struct oac_shape *m = current_shape;
	struct obs_output *output = param;
	struct audio_data out;
	size_t frame_size_bytes;
	uint32_t prepared_frames;

	if (!data_active(output) && !m->ignore_active)
		return;

	if (!prepare_audio(output, in, &out)) {
		if (!m->ignore_prepare)
			return;
		/* a dropped packet goes on as it came */
		out = *in;
	}
	prepared_frames = out.frames;
	if (audio_pause_check(&output->pause, &out, output->sample_rate, output->audio_size) && !m->ignore_pause)
		return;
	if (m->frames_before_pause)
		out.frames = prepared_frames;
	if (m->always_set_start || obs_output_raw_audio_start_unset(output->audio_start_ts))
		output->audio_start_ts = m->start_from_in ? in->timestamp : out.timestamp;

	frame_size_bytes = obs_output_raw_audio_block_bytes(output->audio_size);

	for (size_t i = 0; i < (m->push_plane0_only ? 1 : output->planes); i++)
		deque_push_back(&output->audio_buffer[mix_idx][i], out.data[i],
				obs_output_raw_audio_push_bytes(out.frames, output->audio_size));

	while (m->pop_at_equal
		       ? output->audio_buffer[mix_idx][0].size >= frame_size_bytes
		       : obs_output_raw_audio_can_pop(output->audio_buffer[mix_idx][0].size, frame_size_bytes)) {
		for (size_t i = 0; i < output->planes; i++) {
			size_t have = output->audio_buffer[mix_idx][i].size;
			deque_pop_front(&output->audio_buffer[mix_idx][i], output->audio_data[i],
					have < frame_size_bytes ? have : frame_size_bytes);
			out.data[i] = (uint8_t *)output->audio_data[i];
		}

		out.frames = AUDIO_OUTPUT_FRAMES;
		if (!m->count_after_call)
			out.timestamp = obs_output_raw_audio_block_ts(output->audio_start_ts,
								      audio_frames_to_ns(output->sample_rate,
											 output->total_audio_frames));

		if (!m->no_ts_offset) {
			pthread_mutex_lock(&output->pause.mutex);
			if (!m->count_after_call)
				out.timestamp = obs_output_raw_audio_paused_ts(out.timestamp, output->pause.ts_offset);
			pthread_mutex_unlock(&output->pause.mutex);
		}

		if (m->count_after_call)
			out.timestamp = obs_output_raw_audio_paused_ts(
				obs_output_raw_audio_block_ts(output->audio_start_ts,
							      audio_frames_to_ns(output->sample_rate,
										 output->total_audio_frames)),
				output->pause.ts_offset);
		else
			output->total_audio_frames = obs_output_raw_audio_next_frames(output->total_audio_frames);

		const uint64_t profiler_start = obs_output_profiler_begin();
		if (m->end_before_call)
			obs_output_profiler_end(&output->profiler, profiler_start);
		if (output->info.raw_audio2 && !m->raw_audio_only)
			output->info.raw_audio2(output->context.data, mix_idx, &out);
		else
			output->info.raw_audio(output->context.data, &out);
		if (!m->end_before_call)
			obs_output_profiler_end(&output->profiler, profiler_start);
		if (m->count_after_call)
			output->total_audio_frames = obs_output_raw_audio_next_frames(output->total_audio_frames);
	}
}

static const struct oac_shape shapes[] = {
	{.ignore_active = true},  {.ignore_prepare = true},  {.ignore_pause = true},     {.always_set_start = true},
	{.start_from_in = true},  {.pop_at_equal = true},    {.no_ts_offset = true},     {.count_after_call = true},
	{.raw_audio_only = true}, {.end_before_call = true}, {.push_plane0_only = true}, {.frames_before_pause = true},
};

#define OAC_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*oac_fn)(void *param, size_t mix_idx, struct audio_data *in);

static void oac_run(oac_fn fn, const struct oac_input *cfg, struct oac_run *run)
{
	struct oac_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	if (cfg->planes > MAX_AV_PLANES || cfg->audio_size > OAC_MAX_SIZE || cfg->frames > OAC_MAX_FRAMES ||
	    cfg->mix_idx >= MAX_AUDIO_MIXES || cfg->prebuffered > OAC_MAX_FRAMES * OAC_MAX_SIZE)
		abort();
	memset(run, 0, sizeof(*run));
	f->cfg = cfg;
	f->run = run;

	struct obs_output *output = &f->output;
	if (pthread_mutex_init(&output->pause.mutex, NULL) != 0)
		abort();
	output->context.name = "raw-audio output";
	output->context.data = &oac_data_marker;
	output->info.raw_audio = oac_raw_audio;
	output->info.raw_audio2 = cfg->raw2 ? oac_raw_audio2 : NULL;
	output->planes = cfg->planes;
	output->audio_size = cfg->audio_size;
	output->sample_rate = (size_t)cfg->sample_rate;
	output->audio_start_ts = cfg->audio_start_ts;
	output->total_audio_frames = (size_t)cfg->total_audio_frames;
	output->pause.ts_offset = cfg->ts_offset;

	for (size_t p = 0; p < MAX_AV_PLANES; p++) {
		for (size_t j = 0; j < sizeof(f->data[p]); j++)
			f->data[p][j] = (uint8_t)(p * 37 + j * 11 + 1);
		f->in.data[p] = f->data[p];
	}
	f->in.frames = cfg->frames;
	f->in.timestamp = cfg->packet_ts;

	/* What earlier packets left in each plane of the mix. */
	for (size_t p = 0; p < cfg->planes; p++) {
		uint8_t old[OAC_MAX_FRAMES * OAC_MAX_SIZE];
		for (size_t j = 0; j < cfg->prebuffered; j++)
			old[j] = (uint8_t)(0xA0 + p + j * 3);
		deque_push_back(&output->audio_buffer[cfg->mix_idx][p], old, cfg->prebuffered);
	}

	current = f;
	fn(output, cfg->mix_idx, &f->in);
	current = NULL;

	run->audio_start_ts = output->audio_start_ts;
	run->total_audio_frames = (uint64_t)output->total_audio_frames;
	run->left_hash = 14695981039346656037ULL;
	for (size_t m = 0; m < MAX_AUDIO_MIXES; m++) {
		for (size_t p = 0; p < MAX_AV_PLANES; p++) {
			struct deque *dq = &output->audio_buffer[m][p];
			if (m == cfg->mix_idx)
				run->left[p] = dq->size;
			else if (dq->size)
				run->left_hash ^= 0xBAD;
			while (dq->size) {
				uint8_t b;
				deque_pop_front(dq, &b, 1);
				run->left_hash = oac_hash(run->left_hash, &b, 1);
			}
			deque_free(dq);
		}
	}
	pthread_mutex_destroy(&output->pause.mutex);
	free(f);
}

void oracle_output_raw_audio_callback_layout(size_t *out);
void oracle_output_raw_audio_callback_run(oac_fn fn, const struct oac_input *in, struct oac_run *run);
unsigned oracle_output_raw_audio_callback_mutants(void);
void oracle_output_raw_audio_callback_mutant_run(unsigned index, const struct oac_input *in, struct oac_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_raw_audio_callback_layout(size_t *out)
{
	out[0] = sizeof(struct oac_input);
	out[1] = sizeof(struct oac_run);
	out[2] = sizeof(struct audio_data);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_raw_audio_callback_run(oac_fn fn, const struct oac_input *in, struct oac_run *run)
{
	oac_run(fn ? fn : oracle_default_raw_audio_callback, in, run);
}

unsigned oracle_output_raw_audio_callback_mutants(void)
{
	return (unsigned)OAC_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_raw_audio_callback_mutant_run(unsigned index, const struct oac_input *in, struct oac_run *run)
{
	if (index >= OAC_MUTANTS)
		abort();
	current_shape = &shapes[index];
	oac_run(oac_mutant, in, run);
	current_shape = NULL;
}
