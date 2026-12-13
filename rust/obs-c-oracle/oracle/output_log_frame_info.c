/* Tier 3 (#6716): the unchanged log_frame_info() of
 * libobs/obs-output-log-frame-info.c.h, renamed oracle_log_frame_info(), on
 * the C stop statistics of oracle/output_stop_stats.c, against the Rust
 * export obs_output_log_frame_info().
 *
 * Both run over the same real-layout struct obs_output with a name, its
 * starting counts and total_frames set from a script. The export reaches
 * them through the production adapter
 * (libobs/obs-output-log-frame-info-fields.c.h, compiled here under its own
 * names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of obs_video_stats_frame_counts() and
 * obs_output_get_frames_dropped(), and blog() records every line's level
 * and full text. The output's starting counts and total_frames hold decoys
 * until the counters are read, so reading them first shows. Planted mutants
 * of the original run through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define LF_TLS __declspec(thread)
#else
#define LF_TLS _Thread_local
#endif

#define LF_LOG_MAX 12
#define LF_TEXT 256

enum lf_op {
	OP_COUNTS = 1,
	OP_DROPPED,
	OP_LINE,
};

/* One call as the Rust test scripts it. */
struct lf_script {
	uint32_t drawn_now;
	uint32_t lagged_now;
	uint32_t starting_drawn;
	uint32_t starting_lagged;
	int32_t dropped;
	int32_t total;
};

struct lf_entry {
	unsigned op;
	int level;
	char text[LF_TEXT];
};

struct lf_log {
	unsigned count;
	struct lf_entry entries[LF_LOG_MAX];
};

struct lf_run {
	struct lf_log *log;
	const struct lf_script *script;
	struct obs_output *output;
	struct obs_core *core;
};

static LF_TLS struct lf_run *current_run;

static const uint32_t decoy = 0x5a5a5a5aU;

/* The core whose video counters the original names: the counter stand-in
 * only compares the stats address, so it is never read or written. */
static struct obs_core lf_core;

static struct lf_entry *next_entry(unsigned op)
{
	struct lf_log *log = current_run->log;
	struct lf_entry *e = NULL;
	if (log->count < LF_LOG_MAX) {
		e = &log->entries[log->count];
		e->op = op;
	}
	log->count++;
	return e;
}

/* obs_video_stats_frame_counts(), recorded with whether it was given the
 * core video's stats. The output's counts get their real values here. */
static void lf_frame_counts(const struct obs_video_stats *stats, uint32_t *total, uint32_t *lagged)
{
	const struct lf_script *s = current_run->script;
	struct obs_output *output = current_run->output;
	struct lf_entry *e = next_entry(OP_COUNTS);
	if (e)
		snprintf(e->text, sizeof(e->text), "%d", stats == &lf_core.video.stats);
	output->starting_drawn_count = s->starting_drawn;
	output->starting_lagged_count = s->starting_lagged;
	os_atomic_set_long(&output->total_frames, s->total);
	*total = s->drawn_now;
	*lagged = s->lagged_now;
}

/* obs_output_get_frames_dropped(), recorded. */
static int lf_frames_dropped(const obs_output_t *output)
{
	struct lf_entry *e = next_entry(OP_DROPPED);
	if (e)
		snprintf(e->text, sizeof(e->text), "%d", output == current_run->output);
	return current_run->script->dropped;
}

/* blog(), recorded: the level and the full text. The calls in this file
 * reach it by name, so the process log handler is never swapped. */
#if defined(__GNUC__) || defined(__clang__)
static void lf_blog(int level, const char *format, ...) __attribute__((format(printf, 2, 3)));
#endif
static void lf_blog(int level, const char *format, ...)
{
	struct lf_entry *e = next_entry(OP_LINE);
	if (e) {
		va_list args;
		va_start(args, format);
		e->level = level;
		vsnprintf(e->text, sizeof(e->text), format, args);
		va_end(args);
	}
}

/* The C stop statistics the original calls (oracle/output_stop_stats.c,
 * whose define renames the struct's tag with the function; same layout). */
struct obs_output_stop_stats oracle_obs_output_stop_stats(uint32_t total_frames, uint32_t lagged_frames,
							  uint32_t starting_drawn, uint32_t starting_lagged,
							  int dropped, int total);

#undef blog
#undef obs_output_get_frames_dropped
#undef obs_video_stats_frame_counts
#define obs_video_stats_frame_counts(stats, total, lagged) lf_frame_counts(stats, total, lagged)
#define obs_output_get_frames_dropped(output) lf_frames_dropped(output)
#define obs (current_run->core)
#define blog lf_blog

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-output-log-frame-info-fields.c.h"

/* The original, on the C stop statistics. */
#define obs_output_stop_stats(...) oracle_obs_output_stop_stats(__VA_ARGS__)
#define log_frame_info oracle_log_frame_info
#include "libobs/obs-output-log-frame-info.c.h"
#undef log_frame_info

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool dropped_first;
	bool drop_before_lag;
	bool attempted_prints_done;
	bool drawn_attempted_prints_lagged;
	bool skip_stopping;
	bool unsigned_dropped;
	bool percentage_points;
};

static LF_TLS const struct mutant_shape *current_shape;

static void mutant_log_frame_info(struct obs_output *output)
{
	const struct mutant_shape *m = current_shape;
	struct obs_core_video *video = &obs->video;
	uint32_t total_frames = 0, lagged_frames = 0;
	int dropped = 0;
	if (m->dropped_first)
		dropped = obs_output_get_frames_dropped(output);
	obs_video_stats_frame_counts(&video->stats, &total_frames, &lagged_frames);
	uint32_t starting_drawn = output->starting_drawn_count;
	uint32_t starting_lagged = output->starting_lagged_count;
	if (!m->dropped_first)
		dropped = obs_output_get_frames_dropped(output);
	int total = (int)os_atomic_load_long(&output->total_frames);

	struct obs_output_stop_stats stats =
		obs_output_stop_stats(total_frames, lagged_frames, starting_drawn, starting_lagged, dropped, total);

	if (!m->skip_stopping)
		blog(LOG_INFO, "Output '%s': stopping", output->context.name);
	if (!stats.output_attempted)
		blog(LOG_INFO, "Output '%s': Total frames output: %d", output->context.name, stats.frames_output);
	else
		blog(LOG_INFO, "Output '%s': Total frames output: %d (%d attempted)", output->context.name,
		     stats.frames_output, m->attempted_prints_done ? stats.frames_output : total);

	if (!stats.drawn_attempted)
		blog(LOG_INFO, "Output '%s': Total drawn frames: %" PRIu32, output->context.name, stats.frames_drawn);
	else
		blog(LOG_INFO, "Output '%s': Total drawn frames: %" PRIu32 " (%" PRIu32 " attempted)",
		     output->context.name, stats.frames_drawn,
		     m->drawn_attempted_prints_lagged ? stats.lagged : stats.drawn);

	double pl = m->percentage_points ? stats.percentage_lagged / 100.0 : stats.percentage_lagged;
	if (m->drop_before_lag && stats.drop_line)
		blog(LOG_INFO,
		     "Output '%s': Number of dropped frames due to insufficient bandwidth/connection stalls: %d (%0.1f%%)",
		     output->context.name, dropped, stats.percentage_dropped);
	if (stats.lag_line)
		blog(LOG_INFO,
		     "Output '%s': Number of lagged frames due to rendering lag/stalls: %" PRIu32 " (%0.1f%%)",
		     output->context.name, stats.lagged, pl);
	if (!m->drop_before_lag && stats.drop_line) {
		if (m->unsigned_dropped)
			blog(LOG_INFO,
			     "Output '%s': Number of dropped frames due to insufficient bandwidth/connection stalls: %u (%0.1f%%)",
			     output->context.name, (unsigned)dropped, stats.percentage_dropped);
		else
			blog(LOG_INFO,
			     "Output '%s': Number of dropped frames due to insufficient bandwidth/connection stalls: %d (%0.1f%%)",
			     output->context.name, dropped, stats.percentage_dropped);
	}
}

static const struct mutant_shape shapes[] = {
	{.dropped_first = true},         {.drop_before_lag = true},
	{.attempted_prints_done = true}, {.drawn_attempted_prints_lagged = true},
	{.skip_stopping = true},         {.unsigned_dropped = true},
	{.percentage_points = true},
};

#define LF_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*body_fn)(void *output);

static void original_body(void *output)
{
	oracle_log_frame_info(output);
}

static void mutant_body(void *output)
{
	mutant_log_frame_info(output);
}

static void run_script(struct lf_log *log, body_fn fn, const struct lf_script *s)
{
	struct lf_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->output = calloc(1, sizeof(struct obs_output));
	run->core = &lf_core;
	if (!run->output)
		abort();
	struct obs_output *output = run->output;
	output->context.name = "rec %s 'x'";
	output->starting_drawn_count = decoy;
	output->starting_lagged_count = decoy;
	os_atomic_set_long(&output->total_frames, (long)decoy);

	current_run = run;
	fn(output);
	current_run = NULL;

	free(run->output);
	free(run);
}

static bool logs_equal(const struct lf_log *x, const struct lf_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < LF_LOG_MAX ? x->count : LF_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct lf_entry *a = &x->entries[i];
		const struct lf_entry *b = &y->entries[i];
		if (a->op != b->op || a->level != b->level || strcmp(a->text, b->text) != 0)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(body_fn expected, body_fn actual, const struct lf_script *s)
{
	struct lf_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > LF_LOG_MAX || logs[1].count > LF_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

size_t oracle_output_log_frame_info_script_size(void);
unsigned oracle_output_log_frame_info_probe(body_fn actual, const struct lf_script *script);
unsigned oracle_output_log_frame_info_mutants(void);
unsigned oracle_output_log_frame_info_mutant_probe(unsigned index, const struct lf_script *script);
unsigned oracle_output_log_frame_info_log(body_fn fn, const struct lf_script *script, unsigned index, unsigned *op,
					  int *level, char text[LF_TEXT]);

size_t oracle_output_log_frame_info_script_size(void)
{
	return sizeof(struct lf_script);
}

/* The original against the Rust export. */
unsigned oracle_output_log_frame_info_probe(body_fn actual, const struct lf_script *script)
{
	return compare(original_body, actual, script);
}

/* Entry `index` of one run's log (op, level, text), for the Rust test to
 * read; the entry count. fn NULL runs the original. */
unsigned oracle_output_log_frame_info_log(body_fn fn, const struct lf_script *script, unsigned index, unsigned *op,
					  int *level, char text[LF_TEXT])
{
	struct lf_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, fn ? fn : original_body, script);
	unsigned total = log->count;
	if (index < total && index < LF_LOG_MAX) {
		*op = log->entries[index].op;
		*level = log->entries[index].level;
		memcpy(text, log->entries[index].text, LF_TEXT);
	}
	free(log);
	return total;
}

unsigned oracle_output_log_frame_info_mutants(void)
{
	return (unsigned)LF_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_output_log_frame_info_mutant_probe(unsigned index, const struct lf_script *script)
{
	if (index >= LF_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(original_body, mutant_body, script);
	current_shape = NULL;
	return result;
}
