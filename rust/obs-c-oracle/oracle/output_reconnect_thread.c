/* Tier 3 (#6944): the unchanged reconnect_thread() and
 * reconnect_wait_capture_end() of libobs/obs-output-reconnect-thread.c.h,
 * renamed oracle_reconnect_thread and oracle_reconnect_wait_capture_end,
 * against the Rust export obs_output_reconnect_thread_run().
 *
 * Both run on the calling thread over the same real-layout struct
 * obs_output with a scripted stop event, capture end, thread identity and
 * retry delay. The export reaches it through the production adapter
 * (libobs/obs-output-reconnect-thread-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of os_event_timedwait(),
 * os_event_try(), data_capture_ending(), obs_output_actual_start(),
 * os_atomic_set_bool(), pthread_self(), pthread_equal() and
 * pthread_detach(). Each logs its arguments (whether the event, the flag,
 * the output and the two thread ids are the fixture's own; the wait in
 * milliseconds; the value stored) and the output's reconnecting and
 * reconnect_thread_active when it ran, so the plain store that clears
 * reconnect_thread_active shows in the next step's entry and the state
 * afterwards. Each run gives the log and that state
 * afterwards. Planted mutants of the original run through the same fixture.
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <errno.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ORA_TLS __declspec(thread)
#else
#define ORA_TLS _Thread_local
#endif

#define ORA_LOG_MAX 24
#define ORA_WAITS 6

enum ora_op {
	ORA_WAIT = 1,
	ORA_CAPTURE_ENDING,
	ORA_START,
	ORA_EVENT_TRY,
	ORA_SET_RECONNECTING,
	ORA_EQUAL,
	ORA_DETACH,
};

/* What a scripted os_event_timedwait() answers. */
enum ora_wait {
	ORA_SIGNALLED = 0, /* 0: the event is set */
	ORA_TIMED_OUT = 1, /* ETIMEDOUT */
	ORA_FAILED = 2,    /* EINVAL */
};

/* One run as the Rust test scripts it. */
struct ora_input {
	uint32_t cur_msec;
	uint32_t waits[ORA_WAITS]; /* each wait's answer, in order; then set */
	uint32_t ending;           /* data_capture_ending() true this many times */
	uint32_t stop_requested;   /* os_event_try() answers 0 (set), else EAGAIN */
	uint32_t is_current;       /* pthread_equal()'s answer */
	uint32_t reconnecting;     /* the flags before the run */
	uint32_t thread_active;
};

/* One logged step. `ok`: the arguments are the fixture's own. `arg`: WAIT,
 * the milliseconds; SET_RECONNECTING, the value stored. The rest: the
 * output's flags when the step ran. */
struct ora_entry {
	uint32_t op;
	uint32_t ok;
	uint32_t arg;
	uint32_t reconnecting;
	uint32_t thread_active;
};

struct ora_run {
	uint32_t log_count;
	uint32_t reconnecting;
	uint32_t thread_active;
	struct ora_entry log[ORA_LOG_MAX];
};

struct ora_fixture {
	struct obs_output output;
	struct ora_run *run;
	const struct ora_input *cfg;
	uint32_t waits_done;
	uint32_t ending_done;
	pthread_t self;
};
static ORA_TLS struct ora_fixture *current;

static char ora_event_marker;

/* The thread ids: output->reconnect_thread and what pthread_self() answers
 * are told apart by their first pointer-sized bytes (a pointer, an integer
 * or w32-pthreads' {void *p; unsigned x}), so padding never counts. */
static void ora_thread_id(pthread_t *id, unsigned char fill)
{
	memset(id, fill, sizeof(*id));
}

static bool ora_thread_is(pthread_t id, unsigned char fill)
{
	unsigned char want[sizeof(void *)];
	memset(want, fill, sizeof(want));
	return memcmp(&id, want, sizeof(want)) == 0;
}

#define ORA_THREAD_FILL 0xA5
#define ORA_SELF_FILL 0x5A

static void ora_next(uint32_t op, bool ok, uint32_t arg)
{
	struct ora_fixture *f = current;
	struct ora_run *run = f->run;
	struct obs_output *o = &f->output;
	if (run->log_count < ORA_LOG_MAX) {
		struct ora_entry *e = &run->log[run->log_count];
		e->op = op;
		e->ok = ok ? 1u : 0u;
		e->arg = arg;
		e->reconnecting = os_atomic_load_bool(&o->reconnecting) ? 1u : 0u;
		e->thread_active = o->reconnect_thread_active ? 1u : 0u;
	}
	run->log_count++;
}

static int ora_event_timedwait(os_event_t *event, unsigned long milliseconds)
{
	struct ora_fixture *f = current;
	ora_next(ORA_WAIT, event == (os_event_t *)&ora_event_marker, (uint32_t)milliseconds);
	uint32_t answer = f->waits_done < ORA_WAITS ? f->cfg->waits[f->waits_done] : ORA_SIGNALLED;
	f->waits_done++;
	switch (answer) {
	case ORA_TIMED_OUT:
		return ETIMEDOUT;
	case ORA_FAILED:
		return EINVAL;
	default:
		return 0;
	}
}

static int ora_event_try(os_event_t *event)
{
	ora_next(ORA_EVENT_TRY, event == (os_event_t *)&ora_event_marker, 0);
	return current->cfg->stop_requested ? 0 : EAGAIN;
}

static inline bool data_capture_ending(const struct obs_output *output)
{
	struct ora_fixture *f = current;
	ora_next(ORA_CAPTURE_ENDING, output == &f->output, 0);
	if (f->ending_done < f->cfg->ending) {
		f->ending_done++;
		return true;
	}
	return false;
}

static bool ora_actual_start(obs_output_t *output)
{
	ora_next(ORA_START, output == &current->output, 0);
	return true;
}

static void ora_set_bool(volatile bool *ptr, bool val)
{
	/* reconnect_thread_active is atomic (#7014) but stays a plain step of
	 * the state each entry records, not a call of its own. */
	if (ptr == &current->output.reconnect_thread_active) {
		*ptr = val;
		return;
	}
	ora_next(ORA_SET_RECONNECTING, ptr == &current->output.reconnecting, val ? 1u : 0u);
	*ptr = val;
}

static pthread_t ora_pthread_self(void)
{
	return current->self;
}

static int ora_pthread_equal(pthread_t a, pthread_t b)
{
	ora_next(ORA_EQUAL, ora_thread_is(a, ORA_THREAD_FILL) && ora_thread_is(b, ORA_SELF_FILL), 0);
	return current->cfg->is_current ? 1 : 0;
}

static int ora_pthread_detach(pthread_t thread)
{
	ora_next(ORA_DETACH, ora_thread_is(thread, ORA_SELF_FILL), 0);
	return 0;
}

#undef os_event_timedwait
#define os_event_timedwait ora_event_timedwait
#undef os_event_try
#define os_event_try ora_event_try
#define obs_output_actual_start ora_actual_start
#define os_atomic_set_bool ora_set_bool
#undef pthread_self
#define pthread_self ora_pthread_self
#undef pthread_equal
#define pthread_equal ora_pthread_equal
#undef pthread_detach
#define pthread_detach ora_pthread_detach

/* The production adapter the Rust export calls, under its real names. Its
 * start routine names the export and is never used here. */
#define reconnect_thread(param) ora_fields_reconnect_thread(param)
#include "libobs/obs-output-reconnect-thread-fields.c.h"
#undef reconnect_thread

/* The original. */
#define reconnect_wait_capture_end oracle_reconnect_wait_capture_end
#define reconnect_thread(param) oracle_reconnect_thread(param)
#include "libobs/obs-output-reconnect-thread.c.h"
#undef reconnect_thread
#undef reconnect_wait_capture_end

/* Planted mutants of the original, each one change. */
struct ora_shape {
	bool start_on_stop;        /* starts when the delay wait was cut short */
	bool no_capture_wait;      /* starts without waiting for the capture end (#6685) */
	bool capture_ignores_stop; /* a stop during the capture wait does not stop it */
	bool capture_step_100;     /* the capture wait steps 100 ms */
	bool start_after_stop;     /* starts even when the capture wait saw a stop */
	bool stop_keeps;           /* a stop leaves reconnecting set */
	bool clear_always;         /* clears the flag for another thread too (#6503) */
	bool never_clear;          /* never clears the flag */
	bool detach_unless_stop;   /* leaves itself to a stop's join (#7653) */
	bool detach_first;         /* detaches before the flag is cleared */
	bool stop_checked_first;   /* reads the stop before the start */
};

static ORA_TLS const struct ora_shape *current_shape;

static bool ora_mutant_wait_capture_end(struct obs_output *output)
{
	const struct ora_shape *m = current_shape;
	while (data_capture_ending(output)) {
		if (os_event_timedwait(output->reconnect_stop_event, m->capture_step_100 ? 100 : 10) != ETIMEDOUT &&
		    !m->capture_ignores_stop)
			return false;
	}
	return true;
}

static void ora_mutant(struct obs_output *output)
{
	const struct ora_shape *m = current_shape;
	bool stopped = false;

	if (m->stop_checked_first)
		stopped = os_event_try(output->reconnect_stop_event) != EAGAIN;

	bool timed_out = os_event_timedwait(output->reconnect_stop_event, output->reconnect_retry_cur_msec) ==
			 ETIMEDOUT;
	if (timed_out || m->start_on_stop) {
		bool ended = m->no_capture_wait ? true : ora_mutant_wait_capture_end(output);
		if (ended || m->start_after_stop)
			obs_output_actual_start(output);
	}

	if (!m->stop_checked_first)
		stopped = os_event_try(output->reconnect_stop_event) != EAGAIN;
	if (stopped && !m->stop_keeps)
		os_atomic_set_bool(&output->reconnecting, false);

	if (m->detach_first)
		pthread_detach(pthread_self());

	if (m->clear_always)
		output->reconnect_thread_active = false;
	else if (!m->never_clear && pthread_equal(output->reconnect_thread, pthread_self()))
		output->reconnect_thread_active = false;

	if (!m->detach_first && (!stopped || !m->detach_unless_stop))
		pthread_detach(pthread_self());
}

#undef pthread_detach
#undef pthread_equal
#undef pthread_self
#undef os_atomic_set_bool
#undef obs_output_actual_start
#undef os_event_try
#undef os_event_timedwait

static const struct ora_shape shapes[] = {
	{.start_on_stop = true},    {.no_capture_wait = true},    {.capture_ignores_stop = true},
	{.capture_step_100 = true}, {.start_after_stop = true},   {.stop_keeps = true},
	{.clear_always = true},     {.never_clear = true},        {.detach_unless_stop = true},
	{.detach_first = true},     {.stop_checked_first = true},
};

#define ORA_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*ora_thread_fn)(struct obs_output *output);

static void ora_original(struct obs_output *output)
{
	oracle_reconnect_thread(output);
}

static void ora_run_one(ora_thread_fn fn, const struct ora_input *cfg, struct ora_run *run)
{
	struct ora_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->cfg = cfg;
	ora_thread_id(&f->self, ORA_SELF_FILL);
	ora_thread_id(&f->output.reconnect_thread, ORA_THREAD_FILL);
	f->output.context.name = "reconnecting output";
	f->output.reconnect_stop_event = (os_event_t *)&ora_event_marker;
	f->output.reconnect_retry_cur_msec = cfg->cur_msec;
	f->output.reconnecting = cfg->reconnecting != 0;
	f->output.reconnect_thread_active = cfg->thread_active != 0;

	current = f;
	fn(&f->output);
	current = NULL;

	run->reconnecting = os_atomic_load_bool(&f->output.reconnecting) ? 1u : 0u;
	run->thread_active = f->output.reconnect_thread_active ? 1u : 0u;
	free(f);
}

void oracle_output_reconnect_thread_layout(size_t *out);
void oracle_output_reconnect_thread_run(ora_thread_fn fn, const struct ora_input *cfg, struct ora_run *run);
unsigned oracle_output_reconnect_thread_mutants(void);
void oracle_output_reconnect_thread_mutant_run(unsigned index, const struct ora_input *cfg, struct ora_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_reconnect_thread_layout(size_t *out)
{
	out[0] = sizeof(struct ora_input);
	out[1] = sizeof(struct ora_entry);
	out[2] = sizeof(struct ora_run);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_reconnect_thread_run(ora_thread_fn fn, const struct ora_input *cfg, struct ora_run *run)
{
	ora_run_one(fn ? fn : ora_original, cfg, run);
}

unsigned oracle_output_reconnect_thread_mutants(void)
{
	return (unsigned)ORA_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_reconnect_thread_mutant_run(unsigned index, const struct ora_input *cfg, struct ora_run *run)
{
	if (index >= ORA_MUTANTS)
		abort();
	current_shape = &shapes[index];
	ora_run_one(ora_mutant, cfg, run);
	current_shape = NULL;
}
