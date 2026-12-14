/* Tier 3 (#6812): the unchanged start_raw_audio() and stop_raw_audio() of
 * libobs/obs-output-start-stop-raw-audio.c.h, renamed
 * oracle_start_raw_audio() and oracle_stop_raw_audio(), against the Rust
 * exports obs_output_start_raw_audio() and obs_output_stop_raw_audio().
 *
 * Both run over the same real-layout struct obs_output and a real-layout
 * core whose monitoring mix is set or NULL. The exports reach them through
 * the production adapter (libobs/obs-output-start-stop-raw-audio-fields.c.h,
 * compiled here under its own names, the one definition of each adapter in
 * the oracle library). Recording stand-ins take the place of
 * audio_output_connect(), audio_output_disconnect() and the monitoring
 * mix's connect and disconnect; each logs its mix and whether it got the
 * output's own records: its audio, the conversion get_audio_conversion()
 * gives, the group's callback and the output itself, or the core's
 * monitoring mix. get_first_mixer() and get_audio_conversion() are the
 * group's own bodies, and obs_output_raw_audio_mix_on() and
 * obs_output_first_mixer() the real ones. Each run gives the log. Planted
 * mutants of the original run through the same fixture.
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
#define SSR_TLS __declspec(thread)
#else
#define SSR_TLS _Thread_local
#endif

#define SSR_LOG_MAX 16

enum ssr_op {
	SSR_CONNECT = 1,
	SSR_DISCONNECT,
	SSR_MONITORING_CONNECT,
	SSR_MONITORING_DISCONNECT,
};

/* One call as the Rust test scripts it. */
struct ssr_input {
	uint64_t mixer_mask;
	uint8_t raw_audio2;
	uint8_t raw_audio;
	uint8_t raw_audio_monitoring;
	uint8_t monitoring_mix;
	uint8_t conversion_set;
	uint8_t stop;
	uint8_t pad[2];
};

/* One logged call. `ok` is 1 when it got the output's own records; `arg`
 * the mix (0 for the monitoring mix). */
struct ssr_entry {
	uint32_t op;
	uint32_t ok;
	uint64_t arg;
};

struct ssr_run {
	uint32_t log_count;
	uint32_t pad;
	struct ssr_entry log[SSR_LOG_MAX];
};

struct ssr_fixture {
	struct obs_output output;
	struct obs_core core;
	struct ssr_run *run;
};
static SSR_TLS struct ssr_fixture *current;
static SSR_TLS struct obs_core *ssr_obs;
static int ssr_audio_marker;
static int ssr_monitoring_marker;

static void ssr_record(uint32_t op, bool ok, uint64_t arg)
{
	struct ssr_run *run = current->run;
	if (run->log_count < SSR_LOG_MAX) {
		struct ssr_entry *e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1 : 0;
		e->arg = arg;
	}
	run->log_count++;
}

/* The group's callbacks, whose addresses the connects pass. Never called. */
static void default_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(mix_idx);
	UNUSED_PARAMETER(in);
	abort();
}

static void raw_audio_monitoring_callback(void *param, struct audio_data *in)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(in);
	abort();
}

/* get_first_mixer() and get_audio_conversion() of obs-output.c.h. */
static inline size_t get_first_mixer(const obs_output_t *output)
{
	return obs_output_first_mixer(output->mixer_mask);
}

static inline struct audio_convert_info *get_audio_conversion(struct obs_output *output)
{
	return output->audio_conversion_set ? &output->audio_conversion : NULL;
}

static bool ssr_output_ok(audio_t *audio, void *param)
{
	struct ssr_fixture *f = current;
	return audio == (audio_t *)&ssr_audio_marker && audio == f->output.audio && param == &f->output;
}

static bool ssr_audio_output_connect(audio_t *audio, size_t mix_idx, const struct audio_convert_info *conversion,
				     audio_output_callback_t callback, void *param)
{
	struct ssr_fixture *f = current;
	const struct audio_convert_info *want = f->output.audio_conversion_set ? &f->output.audio_conversion : NULL;
	ssr_record(SSR_CONNECT,
		   ssr_output_ok(audio, param) && conversion == want && callback == default_raw_audio_callback,
		   mix_idx);
	return true;
}

static void ssr_audio_output_disconnect(audio_t *audio, size_t mix_idx, audio_output_callback_t callback, void *param)
{
	ssr_record(SSR_DISCONNECT, ssr_output_ok(audio, param) && callback == default_raw_audio_callback, mix_idx);
}

static bool ssr_monitoring_connect(struct monitoring_mix_data *mix, monitoring_mix_output_callback_t callback,
				   void *param)
{
	struct ssr_fixture *f = current;
	ssr_record(SSR_MONITORING_CONNECT,
		   mix == (struct monitoring_mix_data *)&ssr_monitoring_marker &&
			   callback == raw_audio_monitoring_callback && param == &f->output,
		   0);
	return true;
}

static void ssr_monitoring_disconnect(struct monitoring_mix_data *mix, monitoring_mix_output_callback_t callback,
				      void *param)
{
	struct ssr_fixture *f = current;
	ssr_record(SSR_MONITORING_DISCONNECT,
		   mix == (struct monitoring_mix_data *)&ssr_monitoring_marker &&
			   callback == raw_audio_monitoring_callback && param == &f->output,
		   0);
}

static void ssr_raw_audio(void *data, struct audio_data *frames)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(frames);
	abort();
}

static void ssr_raw_audio2(void *data, size_t idx, struct audio_data *frames)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(idx);
	UNUSED_PARAMETER(frames);
	abort();
}

#define obs ssr_obs
#define audio_output_connect ssr_audio_output_connect
#define audio_output_disconnect ssr_audio_output_disconnect
#define monitoring_mix_output_connect ssr_monitoring_connect
#define monitoring_mix_output_disconnect ssr_monitoring_disconnect

/* The production adapter the Rust exports call, under its real names. Its
 * inline forwarders name the exports and are never used here. */
#include "libobs/obs-output-start-stop-raw-audio-fields.c.h"

/* The originals. */
#define start_raw_audio oracle_start_raw_audio
#define stop_raw_audio oracle_stop_raw_audio
#include "libobs/obs-output-start-stop-raw-audio.c.h"
#undef stop_raw_audio
#undef start_raw_audio

/* Planted mutants of the originals, each one change. */
struct ssr_shape {
	bool skip_last_mix;
	bool past_last_mix;
	bool raw_audio_mix_zero;
	bool raw_audio_first;
	bool both_branches;
	bool ignore_monitoring_mix;
	bool ignore_raw_audio_monitoring;
	bool no_conversion;
	bool monitoring_first;
	bool stop_connects;
};

static SSR_TLS const struct ssr_shape *current_shape;

static void ssr_mutant_monitoring(obs_output_t *output, bool stop)
{
	const struct ssr_shape *m = current_shape;
	if ((m->ignore_raw_audio_monitoring || output->info.raw_audio_monitoring) &&
	    (m->ignore_monitoring_mix || obs->audio.monitoring_mix)) {
		if (stop)
			monitoring_mix_output_disconnect(obs->audio.monitoring_mix, raw_audio_monitoring_callback,
							 output);
		else
			monitoring_mix_output_connect(obs->audio.monitoring_mix, raw_audio_monitoring_callback, output);
	}
}

static void ssr_mutant_link(obs_output_t *output, size_t idx, bool stop)
{
	const struct ssr_shape *m = current_shape;
	if (stop && !m->stop_connects)
		audio_output_disconnect(output->audio, idx, default_raw_audio_callback, output);
	else
		audio_output_connect(output->audio, idx, m->no_conversion ? NULL : get_audio_conversion(output),
				     default_raw_audio_callback, output);
}

static void ssr_mutant(obs_output_t *output, bool stop)
{
	const struct ssr_shape *m = current_shape;
	int mixes = MAX_AUDIO_MIXES - (m->skip_last_mix ? 1 : 0) + (m->past_last_mix ? 2 : 0);

	if (m->monitoring_first)
		ssr_mutant_monitoring(output, stop);

	bool done = false;
	if (m->raw_audio_first && output->info.raw_audio) {
		ssr_mutant_link(output, get_first_mixer(output), stop);
		done = true;
	}
	if (!done && output->info.raw_audio2) {
		for (int idx = 0; idx < mixes; idx++) {
			if (obs_output_raw_audio_mix_on(output->mixer_mask, (size_t)idx))
				ssr_mutant_link(output, (size_t)idx, stop);
		}
		done = !m->both_branches;
	}
	if (!done && !m->raw_audio_first && output->info.raw_audio)
		ssr_mutant_link(output, m->raw_audio_mix_zero ? 0 : get_first_mixer(output), stop);

	if (!m->monitoring_first)
		ssr_mutant_monitoring(output, stop);
}

static void ssr_mutant_start(obs_output_t *output)
{
	ssr_mutant(output, false);
}

static void ssr_mutant_stop(obs_output_t *output)
{
	ssr_mutant(output, true);
}

#undef monitoring_mix_output_disconnect
#undef monitoring_mix_output_connect
#undef audio_output_disconnect
#undef audio_output_connect
#undef obs

static const struct ssr_shape shapes[] = {
	{.skip_last_mix = true},
	{.past_last_mix = true},
	{.raw_audio_mix_zero = true},
	{.raw_audio_first = true},
	{.both_branches = true},
	{.ignore_monitoring_mix = true},
	{.ignore_raw_audio_monitoring = true},
	{.no_conversion = true},
	{.monitoring_first = true},
	{.stop_connects = true},
};

#define SSR_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*ssr_fn)(struct obs_output *output);

static void ssr_run_one(ssr_fn start, ssr_fn stop, const struct ssr_input *cfg, struct ssr_run *run)
{
	struct ssr_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->output.context.name = "raw-audio output";
	f->output.audio = (audio_t *)&ssr_audio_marker;
	f->output.mixer_mask = (size_t)cfg->mixer_mask;
	f->output.audio_conversion_set = cfg->conversion_set != 0;
	f->output.audio_conversion.samples_per_sec = 48000;
	f->output.info.raw_audio2 = cfg->raw_audio2 ? ssr_raw_audio2 : NULL;
	f->output.info.raw_audio = cfg->raw_audio ? ssr_raw_audio : NULL;
	f->output.info.raw_audio_monitoring = cfg->raw_audio_monitoring ? raw_audio_monitoring_callback : NULL;
	f->core.audio.monitoring_mix = cfg->monitoring_mix ? (struct monitoring_mix_data *)&ssr_monitoring_marker
							   : NULL;

	current = f;
	ssr_obs = &f->core;
	(cfg->stop ? stop : start)(&f->output);
	ssr_obs = NULL;
	current = NULL;

	free(f);
}

void oracle_output_start_stop_raw_audio_layout(size_t *out);
void oracle_output_start_stop_raw_audio_run(ssr_fn start, ssr_fn stop, const struct ssr_input *cfg,
					    struct ssr_run *run);
unsigned oracle_output_start_stop_raw_audio_mutants(void);
void oracle_output_start_stop_raw_audio_mutant_run(unsigned index, const struct ssr_input *cfg, struct ssr_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_start_stop_raw_audio_layout(size_t *out)
{
	out[0] = sizeof(struct ssr_input);
	out[1] = sizeof(struct ssr_run);
}

/* One run of `start` or `stop` (NULL: the originals). */
void oracle_output_start_stop_raw_audio_run(ssr_fn start, ssr_fn stop, const struct ssr_input *cfg, struct ssr_run *run)
{
	ssr_run_one(start ? start : oracle_start_raw_audio, stop ? stop : oracle_stop_raw_audio, cfg, run);
}

unsigned oracle_output_start_stop_raw_audio_mutants(void)
{
	return (unsigned)SSR_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_start_stop_raw_audio_mutant_run(unsigned index, const struct ssr_input *cfg, struct ssr_run *run)
{
	if (index >= SSR_MUTANTS)
		abort();
	current_shape = &shapes[index];
	ssr_run_one(ssr_mutant_start, ssr_mutant_stop, cfg, run);
	current_shape = NULL;
}
