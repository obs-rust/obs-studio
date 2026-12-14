/* Tier 3 (#6792): the unchanged raw_audio_monitoring_callback() of
 * libobs/obs-output-raw-audio-monitoring-callback.c.h, renamed
 * oracle_raw_audio_monitoring_callback(), against the Rust export
 * obs_output_raw_audio_monitoring_callback().
 *
 * Both run over the same real-layout struct obs_output and packet (or a
 * NULL packet). The export reaches them through the production adapter
 * (libobs/obs-output-raw-audio-monitoring-callback-fields.c.h, compiled
 * here under its own names, the one definition of each adapter in the
 * oracle library). Recording stand-ins take the place of data_active() and
 * the plugin's raw_audio_monitoring; each logs whether it got the output's
 * own records (output, plugin data, the caller's packet, its frames and
 * timestamp unchanged) and the packet's frame count. Each run gives the
 * log. Planted mutants of the original run through the same fixture.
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
#define ORM_TLS __declspec(thread)
#else
#define ORM_TLS _Thread_local
#endif

#define ORM_LOG_MAX 8

enum orm_op {
	ORM_DATA_ACTIVE = 1,
	ORM_RAW_AUDIO_MONITORING,
};

/* One call as the Rust test scripts it. */
struct orm_input {
	uint64_t timestamp;
	uint32_t frames;
	uint8_t has_packet;
	uint8_t active;
	uint8_t pad[2];
};

/* One logged step. `ok` is 1 when the step got the output's own records
 * (and, for the plugin call, the caller's packet with its frames and
 * timestamp unchanged); `arg` the packet's frame count when it ran. */
struct orm_entry {
	uint32_t op;
	uint32_t ok;
	uint64_t arg;
};

struct orm_run {
	uint32_t log_count;
	uint32_t pad;
	struct orm_entry log[ORM_LOG_MAX];
};

struct orm_fixture {
	struct obs_output output;
	struct audio_data in;
	const struct orm_input *cfg;
	struct orm_run *run;
};
static ORM_TLS struct orm_fixture *current;
static int orm_data_marker;
static uint8_t orm_plane[4];

static void orm_record(uint32_t op, bool ok, uint64_t arg)
{
	struct orm_run *run = current->run;
	if (run->log_count < ORM_LOG_MAX) {
		struct orm_entry *e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1 : 0;
		e->arg = arg;
	}
	run->log_count++;
}

static void orm_raw_audio_monitoring(void *data, struct audio_data *in)
{
	struct orm_fixture *f = current;
	bool ok = data == &orm_data_marker && in == &f->in && in->frames == f->cfg->frames &&
		  in->timestamp == f->cfg->timestamp && in->data[0] == orm_plane;
	orm_record(ORM_RAW_AUDIO_MONITORING, ok, in ? in->frames : 0);
}

/* data_active() of obs-output.c.h, which the adapter and the original
 * declare and call. */
static inline bool data_active(struct obs_output *output)
{
	struct orm_fixture *f = current;
	orm_record(ORM_DATA_ACTIVE, output == &f->output, f->cfg->frames);
	return f->cfg->active != 0;
}

/* The production adapter the Rust export calls, under its real names. Its
 * inline forwarder names the export and is never used here. */
#include "libobs/obs-output-raw-audio-monitoring-callback-fields.c.h"

/* The original. */
#define raw_audio_monitoring_callback oracle_raw_audio_monitoring_callback
#include "libobs/obs-output-raw-audio-monitoring-callback.c.h"
#undef raw_audio_monitoring_callback

/* Planted mutants of the original, each one change. */
struct orm_shape {
	bool ignore_empty;
	bool ignore_active;
	bool active_first;
	bool drop_single;
	bool copy_packet;
	bool pass_output;
	bool deliver_twice;
};

static ORM_TLS const struct orm_shape *current_shape;

static void orm_mutant(void *param, struct audio_data *in)
{
	const struct orm_shape *m = current_shape;
	struct obs_output *output = param;

	if (!in)
		return;
	if (m->active_first) {
		if (!data_active(output) || in->frames == 0)
			return;
	} else {
		if ((!m->ignore_empty && in->frames == 0) || (m->drop_single && in->frames <= 1))
			return;
		if (!m->ignore_active && !data_active(output))
			return;
	}

	struct audio_data copy = *in;
	output->info.raw_audio_monitoring(m->pass_output ? (void *)output : output->context.data,
					  m->copy_packet ? &copy : in);
	if (m->deliver_twice)
		output->info.raw_audio_monitoring(output->context.data, in);
}

static const struct orm_shape shapes[] = {
	{.ignore_empty = true}, {.ignore_active = true}, {.active_first = true},  {.drop_single = true},
	{.copy_packet = true},  {.pass_output = true},   {.deliver_twice = true},
};

#define ORM_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*orm_fn)(void *param, struct audio_data *in);

static void orm_run(orm_fn fn, const struct orm_input *cfg, struct orm_run *run)
{
	struct orm_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->cfg = cfg;
	f->run = run;
	f->output.context.name = "raw-audio-monitoring output";
	f->output.context.data = &orm_data_marker;
	f->output.info.raw_audio_monitoring = orm_raw_audio_monitoring;
	f->in.data[0] = orm_plane;
	f->in.frames = cfg->frames;
	f->in.timestamp = cfg->timestamp;

	current = f;
	fn(&f->output, cfg->has_packet ? &f->in : NULL);
	current = NULL;

	free(f);
}

void oracle_output_raw_audio_monitoring_callback_layout(size_t *out);
void oracle_output_raw_audio_monitoring_callback_run(orm_fn fn, const struct orm_input *cfg, struct orm_run *run);
unsigned oracle_output_raw_audio_monitoring_callback_mutants(void);
void oracle_output_raw_audio_monitoring_callback_mutant_run(unsigned index, const struct orm_input *cfg,
							    struct orm_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_raw_audio_monitoring_callback_layout(size_t *out)
{
	out[0] = sizeof(struct orm_input);
	out[1] = sizeof(struct orm_run);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_raw_audio_monitoring_callback_run(orm_fn fn, const struct orm_input *cfg, struct orm_run *run)
{
	orm_run(fn ? fn : oracle_raw_audio_monitoring_callback, cfg, run);
}

unsigned oracle_output_raw_audio_monitoring_callback_mutants(void)
{
	return (unsigned)ORM_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_raw_audio_monitoring_callback_mutant_run(unsigned index, const struct orm_input *cfg,
							    struct orm_run *run)
{
	if (index >= ORM_MUTANTS)
		abort();
	current_shape = &shapes[index];
	orm_run(orm_mutant, cfg, run);
	current_shape = NULL;
}
