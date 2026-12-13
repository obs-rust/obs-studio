/* Tier 3 (#6734): the unchanged default_raw_video_callback() of
 * libobs/obs-output-raw-video-callback.c.h, renamed
 * oracle_default_raw_video_callback(), against the Rust export
 * obs_output_raw_video_callback().
 *
 * Both run over the same real-layout struct obs_output and frame. The
 * export reaches them through the production adapter
 * (libobs/obs-output-raw-video-callback-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of video_pause_check(), data_active(),
 * obs_output_profiler_begin() and _end() and the plugin's raw_video; each
 * logs its arguments (pause record, timestamp, data, frame, profiler
 * counters, start) and the output's total_frames when it runs. Each run
 * gives the log and total_frames afterwards. Planted mutants of the
 * original run through the same fixture.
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
#define ORV_TLS __declspec(thread)
#else
#define ORV_TLS _Thread_local
#endif

#define ORV_LOG_MAX 8

enum orv_op {
	ORV_PAUSE_CHECK = 1,
	ORV_DATA_ACTIVE,
	ORV_PROFILER_BEGIN,
	ORV_RAW_VIDEO,
	ORV_PROFILER_END,
};

/* One call as the Rust test scripts it. */
struct orv_input {
	uint64_t timestamp;
	uint64_t start;
	int64_t total_frames;
	uint8_t paused;
	uint8_t active;
	uint8_t pad[6];
};

/* One logged step. `ok` is 1 when the step got the output's own record
 * (pause, profiler counters, plugin data, frame), `arg` its scalar
 * argument (timestamp, start), `total_frames` the count when it ran. */
struct orv_entry {
	uint32_t op;
	uint32_t ok;
	uint64_t arg;
	int64_t total_frames;
};

struct orv_run {
	int64_t total_frames;
	uint32_t log_count;
	uint32_t pad;
	struct orv_entry log[ORV_LOG_MAX];
};

struct orv_fixture {
	struct obs_output output;
	struct video_data frame;
	const struct orv_input *in;
	struct orv_run *run;
};
static ORV_TLS struct orv_fixture *current;
static int orv_data_marker;

static void orv_record(uint32_t op, bool ok, uint64_t arg)
{
	struct orv_fixture *f = current;
	struct orv_run *run = f->run;
	if (run->log_count < ORV_LOG_MAX) {
		struct orv_entry *e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1 : 0;
		e->arg = arg;
		e->total_frames = (int64_t)f->output.total_frames;
	}
	run->log_count++;
}

static bool orv_pause_check(struct pause_data *pause, uint64_t timestamp)
{
	struct orv_fixture *f = current;
	orv_record(ORV_PAUSE_CHECK, pause == &f->output.pause, timestamp);
	return f->in->paused != 0;
}

static uint64_t orv_profiler_begin(void)
{
	orv_record(ORV_PROFILER_BEGIN, true, 0);
	return current->in->start;
}

static void orv_profiler_end(struct obs_output_profiler_counters *counters, uint64_t start)
{
	struct orv_fixture *f = current;
	orv_record(ORV_PROFILER_END, counters == &f->output.profiler, start);
}

static void orv_raw_video(void *data, struct video_data *frame)
{
	struct orv_fixture *f = current;
	orv_record(ORV_RAW_VIDEO, data == &orv_data_marker && frame == &f->frame, 0);
}

/* data_active() of obs-output.c.h, which the adapter and the original
 * declare and call. */
static inline bool data_active(struct obs_output *output)
{
	struct orv_fixture *f = current;
	orv_record(ORV_DATA_ACTIVE, output == &f->output, 0);
	return f->in->active != 0;
}

#define video_pause_check orv_pause_check
#define obs_output_profiler_begin orv_profiler_begin
#define obs_output_profiler_end orv_profiler_end

/* The production adapter the Rust export calls, under its real names. Its
 * inline forwarder names the export and is never used here. */
#include "libobs/obs-output-raw-video-callback-fields.c.h"

/* The original. */
#define default_raw_video_callback oracle_default_raw_video_callback
#include "libobs/obs-output-raw-video-callback.c.h"
#undef default_raw_video_callback

/* Planted mutants of the original, each one change. */
struct orv_shape {
	bool ignore_pause;
	bool ignore_active;
	bool count_only_active;
	bool count_first;
	bool end_before_call;
	bool end_with_zero;
	bool no_profiler;
	bool zero_timestamp;
};

static ORV_TLS const struct orv_shape *current_shape;

static void orv_mutant(void *param, struct video_data *frame)
{
	const struct orv_shape *m = current_shape;
	struct obs_output *output = param;

	if (m->count_first)
		os_atomic_inc_long(&output->total_frames);

	if (video_pause_check(&output->pause, m->zero_timestamp ? 0 : frame->timestamp) && !m->ignore_pause)
		return;

	if (m->ignore_active || data_active(output)) {
		if (m->no_profiler) {
			output->info.raw_video(output->context.data, frame);
		} else {
			const uint64_t profiler_start = obs_output_profiler_begin();
			if (m->end_before_call)
				obs_output_profiler_end(&output->profiler, profiler_start);
			output->info.raw_video(output->context.data, frame);
			if (!m->end_before_call)
				obs_output_profiler_end(&output->profiler, m->end_with_zero ? 0 : profiler_start);
		}
		if (m->count_only_active)
			os_atomic_inc_long(&output->total_frames);
	}
	if (!m->count_only_active && !m->count_first)
		os_atomic_inc_long(&output->total_frames);
}

static const struct orv_shape shapes[] = {
	{.ignore_pause = true},    {.ignore_active = true}, {.count_only_active = true}, {.count_first = true},
	{.end_before_call = true}, {.end_with_zero = true}, {.no_profiler = true},       {.zero_timestamp = true},
};

#define ORV_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*orv_fn)(void *param, struct video_data *frame);

static void orv_run(orv_fn fn, const struct orv_input *in, struct orv_run *run)
{
	struct orv_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->in = in;
	f->run = run;
	f->output.context.name = "raw-video output";
	f->output.context.data = &orv_data_marker;
	f->output.info.raw_video = orv_raw_video;
	f->output.total_frames = (long)in->total_frames;
	f->frame.timestamp = in->timestamp;

	current = f;
	fn(&f->output, &f->frame);
	current = NULL;

	run->total_frames = (int64_t)f->output.total_frames;
	free(f);
}

void oracle_output_raw_video_callback_layout(size_t *out);
void oracle_output_raw_video_callback_run(orv_fn fn, const struct orv_input *in, struct orv_run *run);
unsigned oracle_output_raw_video_callback_mutants(void);
void oracle_output_raw_video_callback_mutant_run(unsigned index, const struct orv_input *in, struct orv_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_raw_video_callback_layout(size_t *out)
{
	out[0] = sizeof(struct orv_input);
	out[1] = sizeof(struct orv_run);
	out[2] = sizeof(long);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_raw_video_callback_run(orv_fn fn, const struct orv_input *in, struct orv_run *run)
{
	orv_run(fn ? fn : oracle_default_raw_video_callback, in, run);
}

unsigned oracle_output_raw_video_callback_mutants(void)
{
	return (unsigned)ORV_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_raw_video_callback_mutant_run(unsigned index, const struct orv_input *in, struct orv_run *run)
{
	if (index >= ORV_MUTANTS)
		abort();
	current_shape = &shapes[index];
	orv_run(orv_mutant, in, run);
	current_shape = NULL;
}
