/* Tier 3 (#6774): the unchanged reset_raw_output() of
 * libobs/obs-output-reset-raw-output.c.h, renamed
 * oracle_reset_raw_output(), against the Rust export
 * obs_output_reset_raw_output().
 *
 * Both run over the same real-layout struct obs_output. The export reaches
 * it through the production adapter
 * (libobs/obs-output-reset-raw-output-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library).
 * The fill rule is the C reference's (oracle_obs_encoder_size_audio_defaults
 * of oracle/encoder_size.c) for the original; get_audio_planes() and
 * get_audio_size() are the real inline helpers for both. Recording
 * stand-ins take the place of clear_raw_audio_buffers(),
 * audio_output_get_info() and pause_reset(); each logs whether it got the
 * output's own record (output, mix, pause) and the output's sample_rate,
 * planes, audio_size, total_audio_frames and start timestamps when it ran.
 * Each run gives the log and those fields afterwards. Planted mutants of
 * the original run through the same fixture.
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
#define ORR_TLS __declspec(thread)
#else
#define ORR_TLS _Thread_local
#endif

#define ORR_LOG_MAX 8

enum orr_op {
	ORR_CLEAR = 1,
	ORR_MIX_INFO,
	ORR_PAUSE_RESET,
};

/* One call as the Rust test scripts it. */
struct orr_input {
	uint64_t sample_rate;
	uint64_t planes;
	uint64_t audio_size;
	uint64_t total_audio_frames;
	uint64_t audio_start_ts;
	uint64_t video_start_ts;
	uint32_t mix_rate;
	int32_t mix_format;
	int32_t mix_speakers;
	uint32_t conv_rate;
	int32_t conv_format;
	int32_t conv_speakers;
	uint8_t has_audio;
	uint8_t conversion_set;
	uint8_t pad[6];
};

/* The output's fields the function writes. */
struct orr_fields {
	uint64_t sample_rate;
	uint64_t planes;
	uint64_t audio_size;
	uint64_t total_audio_frames;
	uint64_t audio_start_ts;
	uint64_t video_start_ts;
};

/* One logged step: `ok` is 1 when the step got the output's own record
 * (output, mix, pause), and `at` the fields when it ran. */
struct orr_entry {
	uint32_t op;
	uint32_t ok;
	struct orr_fields at;
};

struct orr_run {
	struct orr_fields out;
	uint32_t log_count;
	uint32_t pad;
	struct orr_entry log[ORR_LOG_MAX];
};

struct orr_fixture {
	struct obs_output output;
	struct audio_output_info aoi;
	const struct orr_input *in;
	struct orr_run *run;
};
static ORR_TLS struct orr_fixture *current;
static int orr_mix_marker;

static void orr_fields_of(const struct obs_output *output, struct orr_fields *f)
{
	f->sample_rate = (uint64_t)output->sample_rate;
	f->planes = (uint64_t)output->planes;
	f->audio_size = (uint64_t)output->audio_size;
	f->total_audio_frames = (uint64_t)output->total_audio_frames;
	f->audio_start_ts = output->audio_start_ts;
	f->video_start_ts = output->video_start_ts;
}

static void orr_record(uint32_t op, bool ok)
{
	struct orr_fixture *f = current;
	struct orr_run *run = f->run;
	if (run->log_count < ORR_LOG_MAX) {
		struct orr_entry *e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1 : 0;
		orr_fields_of(&f->output, &e->at);
	}
	run->log_count++;
}

static const struct audio_output_info *orr_audio_output_get_info(const audio_t *audio)
{
	struct orr_fixture *f = current;
	orr_record(ORR_MIX_INFO, (const void *)audio == (const void *)&orr_mix_marker);
	return &f->aoi;
}

static void orr_pause_reset(struct pause_data *pause)
{
	struct orr_fixture *f = current;
	orr_record(ORR_PAUSE_RESET, pause == &f->output.pause);
}

/* clear_raw_audio_buffers() of obs-output.c.h, which the adapter and the
 * original declare and call. */
static inline void clear_raw_audio_buffers(obs_output_t *output)
{
	struct orr_fixture *f = current;
	orr_record(ORR_CLEAR, output == &f->output);
}

/* The C reference's fill rule, from oracle/encoder_size.c. */
struct obs_encoder_audio_fill oracle_obs_encoder_size_audio_defaults(const struct obs_encoder_audio_fill *info,
								     const struct obs_encoder_audio_fill *mix);

#define audio_output_get_info orr_audio_output_get_info
#define pause_reset orr_pause_reset

/* The production adapter the Rust export calls, under its real names. Its
 * forwarder names the export and is never used here. */
#include "libobs/obs-output-reset-raw-output-fields.c.h"

/* The original. */
#define obs_encoder_size_audio_defaults oracle_obs_encoder_size_audio_defaults
#define reset_raw_output oracle_reset_raw_output
#include "libobs/obs-output-reset-raw-output.c.h"
#undef reset_raw_output

/* Planted mutants of the original, each one change. */
struct orr_shape {
	bool no_clear;
	bool clear_last;
	bool ignore_conversion;
	bool conversion_whole;
	bool planes_from_mix;
	bool rate_from_mix;
	bool keep_total_frames;
	bool keep_video_start;
	bool pause_first;
	bool timestamps_only_with_audio;
	bool no_pause_reset;
};

static ORR_TLS const struct orr_shape *current_shape;

static void orr_mutant(obs_output_t *output)
{
	const struct orr_shape *m = current_shape;

	if (!m->no_clear && !m->clear_last)
		clear_raw_audio_buffers(output);

	if (m->pause_first)
		pause_reset(&output->pause);

	if (output->audio) {
		const struct audio_output_info *aoi = audio_output_get_info(output->audio);
		struct audio_convert_info conv = output->audio_conversion;
		struct audio_convert_info info = {
			aoi->samples_per_sec,
			aoi->format,
			aoi->speakers,
		};

		if (output->audio_conversion_set && !m->ignore_conversion) {
			if (m->conversion_whole) {
				info = conv;
			} else {
				const struct obs_encoder_audio_fill set = {
					.format = (int)conv.format,
					.samples_per_sec = conv.samples_per_sec,
					.speakers = (int)conv.speakers,
				};
				const struct obs_encoder_audio_fill mix = {
					.format = (int)info.format,
					.samples_per_sec = info.samples_per_sec,
					.speakers = (int)info.speakers,
				};
				const struct obs_encoder_audio_fill out = obs_encoder_size_audio_defaults(&set, &mix);
				info.samples_per_sec = out.samples_per_sec;
				info.format = (enum audio_format)out.format;
				info.speakers = (enum speaker_layout)out.speakers;
			}
		}

		output->sample_rate = m->rate_from_mix ? aoi->samples_per_sec : info.samples_per_sec;
		output->planes = m->planes_from_mix ? get_audio_planes(aoi->format, aoi->speakers)
						    : get_audio_planes(info.format, info.speakers);
		if (!m->keep_total_frames)
			output->total_audio_frames = 0;
		output->audio_size = get_audio_size(info.format, info.speakers, 1);

		if (m->timestamps_only_with_audio) {
			output->audio_start_ts = 0;
			output->video_start_ts = 0;
		}
	}

	if (!m->timestamps_only_with_audio) {
		output->audio_start_ts = 0;
		if (!m->keep_video_start)
			output->video_start_ts = 0;
	}

	if (!m->pause_first && !m->no_pause_reset)
		pause_reset(&output->pause);

	if (m->clear_last)
		clear_raw_audio_buffers(output);
}

static const struct orr_shape shapes[] = {
	{.no_clear = true},          {.clear_last = true},
	{.ignore_conversion = true}, {.conversion_whole = true},
	{.planes_from_mix = true},   {.rate_from_mix = true},
	{.keep_total_frames = true}, {.keep_video_start = true},
	{.pause_first = true},       {.timestamps_only_with_audio = true},
	{.no_pause_reset = true},
};

#define ORR_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*orr_fn)(obs_output_t *output);

static void orr_run(orr_fn fn, const struct orr_input *in, struct orr_run *run)
{
	struct orr_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->in = in;
	f->run = run;
	f->output.context.name = "raw output";
	f->output.audio = in->has_audio ? (audio_t *)&orr_mix_marker : NULL;
	f->output.audio_conversion_set = in->conversion_set != 0;
	f->output.audio_conversion.samples_per_sec = in->conv_rate;
	f->output.audio_conversion.format = (enum audio_format)in->conv_format;
	f->output.audio_conversion.speakers = (enum speaker_layout)in->conv_speakers;
	f->output.sample_rate = (size_t)in->sample_rate;
	f->output.planes = (size_t)in->planes;
	f->output.audio_size = (size_t)in->audio_size;
	f->output.total_audio_frames = (size_t)in->total_audio_frames;
	f->output.audio_start_ts = in->audio_start_ts;
	f->output.video_start_ts = in->video_start_ts;
	f->aoi.samples_per_sec = in->mix_rate;
	f->aoi.format = (enum audio_format)in->mix_format;
	f->aoi.speakers = (enum speaker_layout)in->mix_speakers;

	current = f;
	fn(&f->output);
	current = NULL;

	orr_fields_of(&f->output, &run->out);
	free(f);
}

void oracle_output_reset_raw_output_layout(size_t *out);
void oracle_output_reset_raw_output_run(orr_fn fn, const struct orr_input *in, struct orr_run *run);
unsigned oracle_output_reset_raw_output_mutants(void);
void oracle_output_reset_raw_output_mutant_run(unsigned index, const struct orr_input *in, struct orr_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_reset_raw_output_layout(size_t *out)
{
	out[0] = sizeof(struct orr_input);
	out[1] = sizeof(struct orr_run);
	out[2] = sizeof(enum audio_format);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_reset_raw_output_run(orr_fn fn, const struct orr_input *in, struct orr_run *run)
{
	orr_run(fn ? fn : oracle_reset_raw_output, in, run);
}

unsigned oracle_output_reset_raw_output_mutants(void)
{
	return (unsigned)ORR_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_reset_raw_output_mutant_run(unsigned index, const struct orr_input *in, struct orr_run *run)
{
	if (index >= ORR_MUTANTS)
		abort();
	current_shape = &shapes[index];
	orr_run(orr_mutant, in, run);
	current_shape = NULL;
}
