/* Tier 3 (#6825): the unchanged stop_params_init(), signal_stop_params() and
 * signal_stop() of libobs/obs-output-stop-signal.c.h, renamed oracle_*,
 * against the Rust exports obs_output_stop_params_init(),
 * obs_output_signal_stop_params() and obs_output_stop_signal().
 *
 * Both run over the same real-layout struct obs_output with a scripted
 * last error and stop code. The exports reach it through the production
 * adapter (libobs/obs-output-stop-signal-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of dup_last_error() (a fresh copy of
 * the output's error, or NULL), of bfree() on that copy, of
 * signal_handler_signal() and of calldata_free(). The signal's stand-in logs
 * the calldata as a "stop" handler receives it: its name and handler,
 * "last_error" (whether it is the error's text), "code", whether "output" is
 * the output itself, and whether the calldata holds exactly "last_error",
 * "code" then "output" with those values. Each run gives the log. Planted
 * mutants of the originals run through the same fixture.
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
#define OSS_TLS __declspec(thread)
#else
#define OSS_TLS _Thread_local
#endif

#define OSS_LOG_MAX 8

enum oss_op {
	OSS_DUP = 1,
	OSS_FREE_ERROR,
	OSS_SIGNAL,
	OSS_FREE_PARAMS,
	OSS_SNAPSHOT,
};

/* How a run calls the functions under test. */
enum oss_mode {
	OSS_SIGNAL_STOP,      /* signal_stop(output) */
	OSS_INIT_THEN_SIGNAL, /* stop_params_init(), then signal_stop_params() */
	OSS_INIT_ONLY,        /* stop_params_init(), then a snapshot */
};

/* One run as the Rust test scripts it. */
struct oss_input {
	const char *error; /* the output's last error, NULL for none */
	int32_t stop_code;
	uint32_t mode;
};

/* One logged step. `ok`: DUP 1; FREE_ERROR, the pointer freed is the last
 * copy DUP returned; SIGNAL, the name is "stop" and the handler the
 * output's own; FREE_PARAMS, the calldata freed is the one signalled;
 * SNAPSHOT 1. The rest are read from the calldata of a SIGNAL or SNAPSHOT. */
struct oss_entry {
	uint32_t op;
	uint32_t ok;
	int64_t code;
	uint32_t has_code;
	uint32_t has_error;   /* "last_error" is set (NULL counts) */
	uint32_t error_match; /* "last_error" is the error's text, or NULL for none */
	uint32_t output_ok;   /* "output" is the output itself */
	uint32_t layout_ok;   /* exactly "last_error", "code", "output" */
	uint32_t pad;
};

struct oss_run {
	uint32_t log_count;
	uint32_t pad;
	struct oss_entry log[OSS_LOG_MAX];
};

struct oss_fixture {
	struct obs_output output;
	const char *error;
	char *copy;
	const struct calldata *signalled;
	struct oss_run *run;
};
static OSS_TLS struct oss_fixture *current;
static int oss_handler_marker;

static struct oss_entry *oss_next(uint32_t op, bool ok)
{
	struct oss_run *run = current->run;
	struct oss_entry *e = NULL;
	if (run->log_count < OSS_LOG_MAX) {
		e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1 : 0;
	}
	run->log_count++;
	return e;
}

/* The calldata as a "stop" handler receives it. */
static void oss_read(struct oss_entry *e, const calldata_t *data)
{
	struct oss_fixture *f = current;
	long long code = 0;
	const char *error = NULL;
	struct calldata expected;

	e->has_code = calldata_get_int(data, "code", &code) ? 1 : 0;
	e->code = (int64_t)code;
	e->has_error = calldata_get_string(data, "last_error", &error) ? 1 : 0;
	e->error_match = (f->error ? (error && strcmp(error, f->error) == 0) : !error) ? 1u : 0u;
	e->output_ok = calldata_ptr(data, "output") == &f->output ? 1u : 0u;

	calldata_init(&expected);
	calldata_set_string(&expected, "last_error", f->error);
	calldata_set_int(&expected, "code", f->output.stop_code);
	calldata_set_ptr(&expected, "output", &f->output);
	bool same = data->size == expected.size && memcmp(data->stack, expected.stack, expected.size) == 0;
	e->layout_ok = same ? 1u : 0u;
	calldata_free(&expected);
}

static char *oss_dup_last_error(struct obs_output *output)
{
	UNUSED_PARAMETER(output);
	struct oss_fixture *f = current;
	f->copy = f->error ? bstrdup(f->error) : NULL;
	oss_next(OSS_DUP, true);
	return f->copy;
}

static void oss_bfree(void *ptr)
{
	oss_next(OSS_FREE_ERROR, ptr == current->copy);
	bfree(ptr);
}

static void oss_signal(signal_handler_t *handler, const char *signal, calldata_t *data)
{
	struct oss_fixture *f = current;
	bool ok = signal && strcmp(signal, "stop") == 0 && handler == (signal_handler_t *)&oss_handler_marker;
	struct oss_entry *e = oss_next(OSS_SIGNAL, ok);
	if (e)
		oss_read(e, data);
	f->signalled = data;
}

static void oss_calldata_free(struct calldata *data)
{
	oss_next(OSS_FREE_PARAMS, data == current->signalled);
	calldata_free(data);
}

/* The calldata freed without a record: a planted mutant's missing free that
 * the fixture still cleans up. */
static void oss_quiet_free(struct calldata *data)
{
	calldata_free(data);
}

static void oss_quiet_bfree(void *ptr)
{
	bfree(ptr);
}

#define dup_last_error oss_dup_last_error
#define bfree oss_bfree
#define signal_handler_signal oss_signal
#define calldata_free oss_calldata_free

/* The production adapter the Rust exports call, under its real names. Its
 * inline forwarders name the exports and are never used here. */
#include "libobs/obs-output-stop-signal-fields.c.h"

/* The originals. */
#define stop_params_init oracle_stop_params_init
#define signal_stop_params oracle_signal_stop_params
#define signal_stop oracle_signal_stop
#include "libobs/obs-output-stop-signal.c.h"
#undef signal_stop
#undef signal_stop_params
#undef stop_params_init

/* Planted mutants of the originals, each one change. */
struct oss_shape {
	bool borrow;         /* the output's own error, no copy */
	bool no_free_error;  /* the copy never freed (quietly freed here) */
	bool code_first;     /* "code" before "last_error" */
	bool output_first;   /* "output" before the rest */
	bool code_zero;      /* "code" 0 */
	bool code_short;     /* stop_code cut to int16_t */
	bool null_output;    /* "output" NULL */
	bool wrong_name;     /* "stopping" */
	bool send_twice;     /* signalled twice */
	bool no_free_params; /* the calldata never freed (quietly freed here) */
};

static OSS_TLS const struct oss_shape *current_shape;

static void oss_mutant_init(struct obs_output *output, struct calldata *params)
{
	const struct oss_shape *m = current_shape;
	char *last_error = m->borrow ? output->last_error_message : dup_last_error(output);
	long long code = output->stop_code;
	if (m->code_zero)
		code = 0;
	else if (m->code_short)
		code = (int16_t)output->stop_code;
	struct obs_output *out = m->null_output ? NULL : output;

	calldata_init(params);
	if (m->output_first)
		calldata_set_ptr(params, "output", out);
	if (m->code_first)
		calldata_set_int(params, "code", code);
	calldata_set_string(params, "last_error", last_error);
	if (!m->borrow) {
		if (m->no_free_error)
			oss_quiet_bfree(last_error);
		else
			bfree(last_error);
	}
	if (!m->code_first)
		calldata_set_int(params, "code", code);
	if (!m->output_first)
		calldata_set_ptr(params, "output", out);
}

static void oss_mutant_signal_params(struct obs_output *output, struct calldata *params)
{
	const struct oss_shape *m = current_shape;
	signal_handler_signal(output->context.signals, m->wrong_name ? "stopping" : "stop", params);
	if (m->send_twice)
		signal_handler_signal(output->context.signals, "stop", params);
	if (m->no_free_params)
		oss_quiet_free(params);
	else
		calldata_free(params);
}

static void oss_mutant_signal_stop(struct obs_output *output)
{
	struct calldata params;
	oss_mutant_init(output, &params);
	oss_mutant_signal_params(output, &params);
}

#undef calldata_free
#undef signal_handler_signal
#undef bfree
#undef dup_last_error

static const struct oss_shape shapes[] = {
	{.borrow = true},     {.no_free_error = true},  {.code_first = true},  {.output_first = true},
	{.code_zero = true},  {.code_short = true},     {.null_output = true}, {.wrong_name = true},
	{.send_twice = true}, {.no_free_params = true},
};

#define OSS_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*oss_params_fn)(struct obs_output *output, struct calldata *params);
typedef void (*oss_stop_fn)(struct obs_output *output);

/* The three functions under test. */
struct oss_fns {
	oss_params_fn init;
	oss_params_fn signal_params;
	oss_stop_fn signal_stop;
};

static const struct oss_fns oss_originals = {
	oracle_stop_params_init,
	oracle_signal_stop_params,
	oracle_signal_stop,
};

static const struct oss_fns oss_mutants = {
	oss_mutant_init,
	oss_mutant_signal_params,
	oss_mutant_signal_stop,
};

static void oss_run_one(const struct oss_fns *fns, const struct oss_input *cfg, struct oss_run *run)
{
	if (cfg->mode > OSS_INIT_ONLY)
		abort();
	struct oss_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->error = cfg->error;
	f->output.context.name = "stopping output";
	f->output.context.signals = (signal_handler_t *)&oss_handler_marker;
	f->output.stop_code = cfg->stop_code;
	f->output.last_error_message = cfg->error ? bstrdup(cfg->error) : NULL;

	current = f;
	if (cfg->mode == OSS_SIGNAL_STOP) {
		fns->signal_stop(&f->output);
	} else {
		struct calldata params;
		memset(&params, 0, sizeof(params));
		fns->init(&f->output, &params);
		if (cfg->mode == OSS_INIT_THEN_SIGNAL) {
			fns->signal_params(&f->output, &params);
		} else {
			struct oss_entry *e = oss_next(OSS_SNAPSHOT, true);
			if (e)
				oss_read(e, &params);
			calldata_free(&params);
		}
	}
	current = NULL;

	bfree(f->output.last_error_message);
	free(f);
}

void oracle_output_stop_signal_layout(size_t *out);
void oracle_output_stop_signal_run(const struct oss_fns *fns, const struct oss_input *cfg, struct oss_run *run);
unsigned oracle_output_stop_signal_mutants(void);
void oracle_output_stop_signal_mutant_run(unsigned index, const struct oss_input *cfg, struct oss_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_stop_signal_layout(size_t *out)
{
	out[0] = sizeof(struct oss_input);
	out[1] = sizeof(struct oss_entry);
	out[2] = sizeof(struct oss_run);
	out[3] = sizeof(struct oss_fns);
	out[4] = sizeof(struct calldata);
}

/* One run of `fns` (NULL: the originals). */
void oracle_output_stop_signal_run(const struct oss_fns *fns, const struct oss_input *cfg, struct oss_run *run)
{
	oss_run_one(fns ? fns : &oss_originals, cfg, run);
}

unsigned oracle_output_stop_signal_mutants(void)
{
	return (unsigned)OSS_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_stop_signal_mutant_run(unsigned index, const struct oss_input *cfg, struct oss_run *run)
{
	if (index >= OSS_MUTANTS)
		abort();
	current_shape = &shapes[index];
	oss_run_one(&oss_mutants, cfg, run);
	current_shape = NULL;
}
