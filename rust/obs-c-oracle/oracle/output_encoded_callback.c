/* Tier 3 (#6740): the unchanged default_encoded_callback() of
 * libobs/obs-output-encoded-callback.c.h, renamed
 * oracle_default_encoded_callback(), against the Rust export
 * obs_output_encoded_callback().
 *
 * Both run over the same real-layout struct obs_output and encoder packet.
 * The export reaches them through the production adapter
 * (libobs/obs-output-encoded-callback-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of data_active(), get_encoder_index(),
 * obs_output_profiler_begin() and _end(), the plugin's encoded_packet and
 * obs_encoder_packet_release(); each logs whether it got the output's own
 * record (output, profiler counters, plugin data, packet), its scalar
 * argument, and the packet's track_idx, the output's delivered_packet and
 * total_frames when it ran. Each run gives the log and the packet and
 * output state afterwards. Planted mutants of the original run through
 * the same fixture.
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
#define OEC_TLS __declspec(thread)
#else
#define OEC_TLS _Thread_local
#endif

#define OEC_LOG_MAX 10

enum oec_op {
	OEC_DATA_ACTIVE = 1,
	OEC_TRACK_INDEX,
	OEC_PROFILER_BEGIN,
	OEC_ENCODED_PACKET,
	OEC_PROFILER_END,
	OEC_RELEASE,
};

/* One call as the Rust test scripts it. */
struct oec_input {
	uint64_t start;
	uint64_t delay_ns;
	int64_t total_frames;
	uint64_t track_index;
	uint64_t initial_track_idx;
	uint8_t active;
	uint8_t video;
	uint8_t delivered;
	uint8_t pad[5];
};

/* One logged step. `ok` is 1 when the step got the output's own record
 * (output, profiler counters, plugin data, packet), `arg` its scalar
 * argument (start), and the rest the state when it ran. */
struct oec_entry {
	uint32_t op;
	uint32_t ok;
	uint64_t arg;
	uint64_t track_idx;
	int64_t total_frames;
	uint32_t delivered;
	uint32_t pad;
};

struct oec_run {
	uint64_t track_idx;
	int64_t total_frames;
	uint32_t delivered;
	uint32_t log_count;
	struct oec_entry log[OEC_LOG_MAX];
};

struct oec_fixture {
	struct obs_output output;
	struct encoder_packet packet;
	const struct oec_input *in;
	struct oec_run *run;
};
static OEC_TLS struct oec_fixture *current;
static int oec_data_marker;

static void oec_record(uint32_t op, bool ok, uint64_t arg)
{
	struct oec_fixture *f = current;
	struct oec_run *run = f->run;
	if (run->log_count < OEC_LOG_MAX) {
		struct oec_entry *e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1 : 0;
		e->arg = arg;
		e->track_idx = (uint64_t)f->packet.track_idx;
		e->total_frames = (int64_t)f->output.total_frames;
		e->delivered = f->output.delivered_packet ? 1 : 0;
	}
	run->log_count++;
}

static size_t oec_get_encoder_index(const struct obs_output *output, struct encoder_packet *packet)
{
	struct oec_fixture *f = current;
	oec_record(OEC_TRACK_INDEX, output == &f->output && packet == &f->packet, 0);
	return (size_t)f->in->track_index;
}

static uint64_t oec_profiler_begin(void)
{
	oec_record(OEC_PROFILER_BEGIN, true, 0);
	return current->in->start;
}

static void oec_profiler_end(struct obs_output_profiler_counters *counters, uint64_t start)
{
	struct oec_fixture *f = current;
	oec_record(OEC_PROFILER_END, counters == &f->output.profiler, start);
}

static void oec_encoded_packet(void *data, struct encoder_packet *packet)
{
	struct oec_fixture *f = current;
	oec_record(OEC_ENCODED_PACKET, data == &oec_data_marker && packet == &f->packet, 0);
}

static void oec_packet_release(struct encoder_packet *packet)
{
	struct oec_fixture *f = current;
	oec_record(OEC_RELEASE, packet == &f->packet, 0);
}

/* data_active() of obs-output.c.h, which the adapter and the original
 * declare and call. */
static inline bool data_active(struct obs_output *output)
{
	struct oec_fixture *f = current;
	oec_record(OEC_DATA_ACTIVE, output == &f->output, 0);
	return f->in->active != 0;
}

#define get_encoder_index oec_get_encoder_index
#define obs_output_profiler_begin oec_profiler_begin
#define obs_output_profiler_end oec_profiler_end
#define obs_encoder_packet_release oec_packet_release

/* The production adapter the Rust export calls, under its real names. Its
 * inline forwarder names the export and is never used here. */
#include "libobs/obs-output-encoded-callback-fields.c.h"

/* The original. */
#define default_encoded_callback oracle_default_encoded_callback
#include "libobs/obs-output-encoded-callback.c.h"
#undef default_encoded_callback

/* Planted mutants of the original, each one change. */
struct oec_shape {
	bool ignore_active;
	bool no_track_index;
	bool track_after_call;
	bool flag_after_call;
	bool no_flag;
	bool count_audio;
	bool release_only_active;
	bool release_first;
	bool end_with_zero;
	bool count_before_call;
};

static OEC_TLS const struct oec_shape *current_shape;

static void oec_mutant(void *param, struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	UNUSED_PARAMETER(packet_time);
	const struct oec_shape *m = current_shape;
	struct obs_output *output = param;

	if (m->release_first && output->active_delay_ns)
		obs_encoder_packet_release(packet);

	if (m->ignore_active || data_active(output)) {
		if (!m->no_track_index && !m->track_after_call)
			packet->track_idx = get_encoder_index(output, packet);
		if (!m->no_flag && !m->flag_after_call)
			os_atomic_set_bool(&output->delivered_packet, true);
		if (m->count_before_call && packet->type == OBS_ENCODER_VIDEO)
			os_atomic_inc_long(&output->total_frames);

		const uint64_t profiler_start = obs_output_profiler_begin();
		output->info.encoded_packet(output->context.data, packet);
		obs_output_profiler_end(&output->profiler, m->end_with_zero ? 0 : profiler_start);

		if (m->track_after_call)
			packet->track_idx = get_encoder_index(output, packet);
		if (m->flag_after_call)
			os_atomic_set_bool(&output->delivered_packet, true);

		if (!m->count_before_call && (m->count_audio || packet->type == OBS_ENCODER_VIDEO))
			os_atomic_inc_long(&output->total_frames);

		if (m->release_only_active && output->active_delay_ns)
			obs_encoder_packet_release(packet);
	}

	if (!m->release_only_active && !m->release_first && output->active_delay_ns)
		obs_encoder_packet_release(packet);
}

static const struct oec_shape shapes[] = {
	{.ignore_active = true}, {.no_track_index = true},    {.track_after_call = true},    {.flag_after_call = true},
	{.no_flag = true},       {.count_audio = true},       {.release_only_active = true}, {.release_first = true},
	{.end_with_zero = true}, {.count_before_call = true},
};

#define OEC_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*oec_fn)(void *param, struct encoder_packet *packet, struct encoder_packet_time *packet_time);

static void oec_run(oec_fn fn, const struct oec_input *in, struct oec_run *run)
{
	struct oec_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->in = in;
	f->run = run;
	f->output.context.name = "encoded output";
	f->output.context.data = &oec_data_marker;
	f->output.info.encoded_packet = oec_encoded_packet;
	f->output.total_frames = (long)in->total_frames;
	f->output.delivered_packet = in->delivered != 0;
	f->output.active_delay_ns = in->delay_ns;
	f->packet.type = in->video ? OBS_ENCODER_VIDEO : OBS_ENCODER_AUDIO;
	f->packet.track_idx = (size_t)in->initial_track_idx;

	current = f;
	fn(&f->output, &f->packet, NULL);
	current = NULL;

	run->track_idx = (uint64_t)f->packet.track_idx;
	run->total_frames = (int64_t)f->output.total_frames;
	run->delivered = f->output.delivered_packet ? 1 : 0;
	free(f);
}

void oracle_output_encoded_callback_layout(size_t *out);
void oracle_output_encoded_callback_run(oec_fn fn, const struct oec_input *in, struct oec_run *run);
unsigned oracle_output_encoded_callback_mutants(void);
void oracle_output_encoded_callback_mutant_run(unsigned index, const struct oec_input *in, struct oec_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_encoded_callback_layout(size_t *out)
{
	out[0] = sizeof(struct oec_input);
	out[1] = sizeof(struct oec_run);
	out[2] = sizeof(size_t);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_encoded_callback_run(oec_fn fn, const struct oec_input *in, struct oec_run *run)
{
	oec_run(fn ? fn : oracle_default_encoded_callback, in, run);
}

unsigned oracle_output_encoded_callback_mutants(void)
{
	return (unsigned)OEC_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_encoded_callback_mutant_run(unsigned index, const struct oec_input *in, struct oec_run *run)
{
	if (index >= OEC_MUTANTS)
		abort();
	current_shape = &shapes[index];
	oec_run(oec_mutant, in, run);
	current_shape = NULL;
}
