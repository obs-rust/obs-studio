/* Tier 3 (#6797): the unchanged signal_reconnect() of
 * libobs/obs-output-signal-reconnect.c.h, renamed oracle_signal_reconnect(),
 * against the Rust export obs_output_signal_reconnect().
 *
 * Both run over the same real-layout struct obs_output and get a scripted
 * delay; the output's own reconnect_retry_cur_msec holds a different one,
 * which neither may read: output_reconnect() passes the delay it read before
 * the reconnect thread could grow it (#7014). The export reaches it through the production
 * adapter (libobs/obs-output-signal-reconnect-fields.c.h, compiled here under
 * its own names, the one definition of each adapter in the oracle library).
 * A recording stand-in takes the place of signal_handler_signal(): it logs
 * each signal as a handler receives it, its name, whether it came on the
 * output's own handler, the calldata's "timeout_sec" and whether its
 * "output" is the output itself, whether the calldata is a fixed one of 128
 * bytes, and whether its bytes are exactly "timeout_sec" then "output" (as a
 * calldata built that way holds them). Each run gives the log. Planted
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
#define OSR_TLS __declspec(thread)
#else
#define OSR_TLS _Thread_local
#endif

#define OSR_LOG_MAX 4

/* One logged signal. */
struct osr_entry {
	int64_t timeout_sec;
	uint32_t name_ok;     /* the name is "reconnect" */
	uint32_t handler_ok;  /* sent on output->context.signals */
	uint32_t output_ok;   /* "output" is the output itself */
	uint32_t has_timeout; /* "timeout_sec" is set */
	uint32_t fixed_ok;    /* a fixed calldata of 128 bytes */
	uint32_t layout_ok;   /* "timeout_sec" then "output", nothing else */
};

struct osr_run {
	uint32_t log_count;
	uint32_t pad;
	struct osr_entry log[OSR_LOG_MAX];
};

struct osr_fixture {
	struct obs_output output;
	struct osr_run *run;
};
static OSR_TLS struct osr_fixture *current;
static int osr_handler_marker;

/* signal_handler_signal() as the adapter and the original call it. */
static void osr_signal(signal_handler_t *handler, const char *signal, calldata_t *data)
{
	struct osr_fixture *f = current;
	struct osr_run *run = f->run;

	if (run->log_count < OSR_LOG_MAX) {
		struct osr_entry *e = &run->log[run->log_count];
		long long timeout = 0;
		uint8_t stack[128];
		struct calldata expected;

		e->has_timeout = calldata_get_int(data, "timeout_sec", &timeout) ? 1 : 0;
		e->timeout_sec = (int64_t)timeout;
		e->name_ok = signal && strcmp(signal, "reconnect") == 0;
		e->handler_ok = handler == (signal_handler_t *)&osr_handler_marker;
		e->output_ok = calldata_ptr(data, "output") == &f->output;
		e->fixed_ok = data->fixed && data->capacity == sizeof(stack);

		calldata_init_fixed(&expected, stack, sizeof(stack));
		calldata_set_int(&expected, "timeout_sec", timeout);
		calldata_set_ptr(&expected, "output", &f->output);
		e->layout_ok = data->size == expected.size && memcmp(data->stack, expected.stack, expected.size) == 0;
	}
	run->log_count++;
}

#define signal_handler_signal osr_signal

/* The production adapter the Rust export calls, under its real names. Its
 * inline forwarder names the export and is never used here. */
#include "libobs/obs-output-signal-reconnect-fields.c.h"

/* The original. */
#define signal_reconnect oracle_signal_reconnect
#include "libobs/obs-output-signal-reconnect.c.h"
#undef signal_reconnect

/* Planted mutants of the original, each one change. */
struct osr_shape {
	bool msec;          /* the delay in ms, not seconds */
	bool round_up;      /* (msec + 999) / 1000 */
	bool rounded;       /* msec / 1000.0 rounded to nearest */
	bool wrong_name;    /* "reconnect_success" */
	bool no_output;     /* "output" left out */
	bool null_output;   /* "output" set to NULL */
	bool ptr_first;     /* "output" before "timeout_sec" */
	bool heap_calldata; /* a growable calldata */
	bool send_twice;    /* signalled twice */
	bool signed_wrap;   /* the delay read as int32_t */
	bool field;         /* the output's delay, not the one passed (#7014) */
};

static OSR_TLS const struct osr_shape *current_shape;

static void osr_mutant(struct obs_output *output, uint32_t msec)
{
	const struct osr_shape *m = current_shape;
	struct calldata params = {0};
	uint8_t stack[128];
	if (m->field)
		msec = output->reconnect_retry_cur_msec;
	long long timeout = msec / 1000;

	if (m->msec)
		timeout = msec;
	else if (m->round_up)
		timeout = ((long long)msec + 999) / 1000;
	else if (m->rounded)
		timeout = (long long)(msec / 1000.0 + 0.5);
	else if (m->signed_wrap)
		timeout = (int32_t)msec / 1000;

	if (!m->heap_calldata)
		calldata_init_fixed(&params, stack, sizeof(stack));
	if (m->ptr_first)
		calldata_set_ptr(&params, "output", output);
	calldata_set_int(&params, "timeout_sec", timeout);
	if (!m->no_output && !m->ptr_first)
		calldata_set_ptr(&params, "output", m->null_output ? NULL : output);
	signal_handler_signal(output->context.signals, m->wrong_name ? "reconnect_success" : "reconnect", &params);
	if (m->send_twice)
		signal_handler_signal(output->context.signals, "reconnect", &params);
	if (m->heap_calldata)
		calldata_free(&params);
}

static const struct osr_shape shapes[] = {
	{.msec = true},       {.round_up = true},    {.rounded = true},   {.wrong_name = true},
	{.no_output = true},  {.null_output = true}, {.ptr_first = true}, {.heap_calldata = true},
	{.send_twice = true}, {.signed_wrap = true}, {.field = true},
};

#define OSR_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*osr_fn)(struct obs_output *output, uint32_t msec);

static void osr_original(struct obs_output *output, uint32_t msec)
{
	oracle_signal_reconnect(output, msec);
}

static void osr_run_one(osr_fn fn, uint32_t msec, struct osr_run *run)
{
	struct osr_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->output.context.name = "reconnecting output";
	f->output.context.signals = (signal_handler_t *)&osr_handler_marker;
	/* the delay a racing attempt grew it to, never the one to send */
	f->output.reconnect_retry_cur_msec = ~msec;

	current = f;
	fn(&f->output, msec);
	current = NULL;

	free(f);
}

void oracle_output_signal_reconnect_layout(size_t *out);
void oracle_output_signal_reconnect_run(osr_fn fn, uint32_t msec, struct osr_run *run);
unsigned oracle_output_signal_reconnect_mutants(void);
void oracle_output_signal_reconnect_mutant_run(unsigned index, uint32_t msec, struct osr_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_signal_reconnect_layout(size_t *out)
{
	out[0] = sizeof(struct osr_entry);
	out[1] = sizeof(struct osr_run);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_signal_reconnect_run(osr_fn fn, uint32_t msec, struct osr_run *run)
{
	osr_run_one(fn ? fn : osr_original, msec, run);
}

unsigned oracle_output_signal_reconnect_mutants(void)
{
	return (unsigned)OSR_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_signal_reconnect_mutant_run(unsigned index, uint32_t msec, struct osr_run *run)
{
	if (index >= OSR_MUTANTS)
		abort();
	current_shape = &shapes[index];
	osr_run_one(osr_mutant, msec, run);
	current_shape = NULL;
}
