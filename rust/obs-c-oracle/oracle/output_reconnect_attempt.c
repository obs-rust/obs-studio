/* Tier 3 (#6928): the unchanged output_reconnect() of
 * libobs/obs-output-reconnect-attempt.c.h, renamed oracle_output_reconnect,
 * against the Rust export obs_output_reconnect_attempt().
 *
 * Both run over the same real-layout struct obs_output with scripted
 * reconnect settings, retries, delay, stop event, delay_active and
 * pthread_create() result. The export reaches it through the production
 * adapter (libobs/obs-output-reconnect-attempt-fields.c.h, compiled here
 * under its own names, the one definition of each adapter in the oracle
 * library); the original runs the C arithmetic of oracle/output_reconnect.c.
 * Recording stand-ins take the place of os_event_try(), os_event_reset(),
 * os_atomic_set_bool(), obs_output_end_data_capture(), pthread_create(),
 * blog() and signal_reconnect(). Each logs its arguments (whether the event,
 * the flag, the thread slot, the thread function and the output are the
 * fixture's own; the log line's level, format, name and delay) and the
 * output's reconnect state when it ran: reconnecting, delay_active,
 * reconnect_thread_active, the retries, the delay and the stop code. A
 * thread that starts grows the delay at once, as its next attempt can when
 * it fails fast (#7014): the line and the signal must still carry the delay
 * read before. Each run gives the log and that state afterwards. Planted mutants of the
 * original run through the same fixture.
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <errno.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ORA_TLS __declspec(thread)
#else
#define ORA_TLS _Thread_local
#endif

#define ORA_LOG_MAX 16
/* What a racing attempt adds to the delay once the thread exists. */
#define ORA_RACING_GROW 1000u

enum ora_op {
	ORA_EVENT_TRY = 1,
	ORA_EVENT_RESET,
	ORA_SET_RECONNECTING,
	ORA_SET_DELAY_ACTIVE,
	ORA_END_DATA_CAPTURE,
	ORA_CREATE_THREAD,
	ORA_LOG_FAILED,
	ORA_LOG_RECONNECTING,
	ORA_SIGNAL,
};

/* One run as the Rust test scripts it. */
struct ora_input {
	uint32_t was_reconnecting;
	uint32_t stop_requested; /* os_event_try() answers 0 (set), else EAGAIN */
	int32_t retry_sec;
	int32_t retry_max;
	float retry_exp;
	int32_t retries;
	uint32_t cur_msec;
	uint32_t delay_active;
	int32_t create_ret; /* what pthread_create() returns */
	int32_t stop_code;  /* the stop code before the run */
};

/* One logged step. `ok`: the arguments are the fixture's own (the event, the
 * flag, the thread slot, attributes NULL, reconnect_thread, the output,
 * LOG_WARNING or LOG_INFO with the original's format and the output's
 * name). `arg`: SET_*, the value stored; LOG_RECONNECTING, the logged delay
 * in milliseconds. The rest: the output's state when the step ran. */
struct ora_entry {
	uint32_t op;
	uint32_t ok;
	uint32_t arg;
	uint32_t reconnecting;
	uint32_t delay_active;
	uint32_t thread_active;
	int32_t retries;
	uint32_t cur_msec;
	int32_t stop_code;
	uint32_t pad;
};

struct ora_run {
	uint32_t log_count;
	uint32_t reconnecting;
	uint32_t delay_active;
	uint32_t thread_active;
	int32_t retries;
	uint32_t cur_msec;
	int32_t stop_code;
	uint32_t pad;
	struct ora_entry log[ORA_LOG_MAX];
};

struct ora_fixture {
	struct obs_output output;
	struct ora_run *run;
	int event_try;
	int create_ret;
};
static ORA_TLS struct ora_fixture *current;

static char ora_event_marker;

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
		e->delay_active = os_atomic_load_bool(&o->delay_active) ? 1u : 0u;
		e->thread_active = o->reconnect_thread_active ? 1u : 0u;
		e->retries = o->reconnect_retries;
		e->cur_msec = o->reconnect_retry_cur_msec;
		e->stop_code = o->stop_code;
	}
	run->log_count++;
}

static int ora_event_try(os_event_t *event)
{
	ora_next(ORA_EVENT_TRY, event == (os_event_t *)&ora_event_marker, 0);
	return current->event_try;
}

static int ora_event_reset(os_event_t *event)
{
	ora_next(ORA_EVENT_RESET, event == (os_event_t *)&ora_event_marker, 0);
	return 0;
}

static void ora_set_bool(volatile bool *ptr, bool val)
{
	struct obs_output *o = &current->output;
	/* reconnect_thread_active is atomic (#7014) but stays a plain step of
	 * the state each entry records, not a call of its own. */
	if (ptr == &o->reconnect_thread_active) {
		*ptr = val;
		return;
	}
	if (ptr == &o->reconnecting)
		ora_next(ORA_SET_RECONNECTING, true, val ? 1u : 0u);
	else if (ptr == &o->delay_active)
		ora_next(ORA_SET_DELAY_ACTIVE, true, val ? 1u : 0u);
	else
		ora_next(ORA_SET_RECONNECTING, false, val ? 1u : 0u);
	*ptr = val;
}

static void ora_end_data_capture(obs_output_t *output)
{
	ora_next(ORA_END_DATA_CAPTURE, output == &current->output, 0);
}

/* The thread function: a marker, never run. */
static void *reconnect_thread(void *param)
{
	UNUSED_PARAMETER(param);
	abort();
}

static int ora_pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*start)(void *), void *arg)
{
	struct obs_output *o = &current->output;
	bool ok = thread == &o->reconnect_thread && attr == NULL && start == reconnect_thread && arg == o;
	ora_next(ORA_CREATE_THREAD, ok, 0);
	/* The started thread's next attempt, failed fast, grows the delay
	 * (#7014). */
	if (current->create_ret == 0)
		o->reconnect_retry_cur_msec += ORA_RACING_GROW;
	return current->create_ret;
}

static const char ora_failed_format[] = "Failed to create reconnect thread";
static const char ora_reconnecting_format[] = "Output '%s': Reconnecting in %.02f seconds..";

static void ora_blog(int level, const char *format, ...)
{
	if (strcmp(format, ora_failed_format) == 0) {
		ora_next(ORA_LOG_FAILED, level == LOG_WARNING, 0);
		return;
	}
	va_list args;
	va_start(args, format);
	const char *name = va_arg(args, const char *);
	double seconds = va_arg(args, double);
	va_end(args);
	bool ok = level == LOG_INFO && strcmp(format, ora_reconnecting_format) == 0 &&
		  name == current->output.context.name;
	/* The delay the line shows, back in milliseconds: the original logs
	 * (double)(float)(msec / 1000.0). */
	ora_next(ORA_LOG_RECONNECTING, ok, (uint32_t)(seconds * 1000.0 + 0.5));
}

static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

static inline void signal_reconnect(struct obs_output *output, uint32_t msec)
{
	ora_next(ORA_SIGNAL, output == &current->output, msec);
}

#undef os_event_try
#define os_event_try ora_event_try
#undef os_event_reset
#define os_event_reset ora_event_reset
#define os_atomic_set_bool ora_set_bool
#define obs_output_end_data_capture ora_end_data_capture
#undef pthread_create
#define pthread_create ora_pthread_create
#define blog ora_blog

/* What the thread's Rust owner does (#7705), over the stand-in. */
bool oracle_output_reconnect_attempt_start_thread(struct obs_output *output);
bool oracle_output_reconnect_attempt_start_thread(struct obs_output *output)
{
	output->reconnect_thread_active = true;
	bool started = pthread_create(&output->reconnect_thread, NULL, reconnect_thread, output) == 0;
	if (!started)
		output->reconnect_thread_active = false;
	return started;
}

/* The production adapter the Rust export calls, under its real names. Its
 * forwarder names the export and is never used here. */
#include "libobs/obs-output-reconnect-attempt-fields.c.h"

/* The original, with the C arithmetic of oracle/output_reconnect.c. */
uint32_t oracle_obs_output_reconnect_first_delay(int retry_sec);
bool oracle_obs_output_reconnect_give_up(int retries, int retry_max);
bool oracle_obs_output_reconnect_grows(int retries);
uint32_t oracle_obs_output_reconnect_next_delay(uint32_t cur_msec, float exp);
#define obs_output_reconnect_first_delay oracle_obs_output_reconnect_first_delay
#define obs_output_reconnect_give_up oracle_obs_output_reconnect_give_up
#define obs_output_reconnect_grows oracle_obs_output_reconnect_grows
#define obs_output_reconnect_next_delay oracle_obs_output_reconnect_next_delay
#define output_reconnect oracle_output_reconnect
#include "libobs/obs-output-reconnect-attempt.c.h"
#undef output_reconnect

/* Planted mutants of the original, each one change. */
struct ora_shape {
	bool stop_ignored;        /* a stop asked while reconnecting not seen */
	bool stop_keeps;          /* that stop leaves reconnecting set */
	bool first_keeps_retries; /* a first attempt keeps the old retries */
	bool give_up_keeps_delay; /* giving up leaves delay_active set */
	bool give_up_no_end;      /* giving up does not end the capture */
	bool give_up_no_code;     /* giving up keeps the old stop code */
	bool no_event_reset;      /* a first attempt keeps the stop event */
	bool grows_first;         /* the first attempt's delay grows too */
	bool no_increment;        /* the retries never go up */
	bool flag_after_create;   /* reconnect_thread_active set after the create (#6503) */
	bool failed_keeps;        /* a failed create leaves reconnecting set */
	bool failed_keeps_flag;   /* a failed create leaves the thread flag set */
	bool signal_first;        /* "reconnect" before the log line */
	bool signal_on_failure;   /* "reconnect" sent after a failed create */
	bool late_read;           /* the delay read after the create (#7014) */
};

static ORA_TLS const struct ora_shape *current_shape;

static void ora_mutant(struct obs_output *output, bool was_reconnecting)
{
	const struct ora_shape *m = current_shape;
	uint32_t msec;
	int ret;

	if (was_reconnecting && !m->stop_ignored && os_event_try(output->reconnect_stop_event) != EAGAIN) {
		if (!m->stop_keeps)
			os_atomic_set_bool(&output->reconnecting, false);
		return;
	}

	if (!was_reconnecting) {
		output->reconnect_retry_cur_msec = obs_output_reconnect_first_delay(output->reconnect_retry_sec);
		if (!m->first_keeps_retries)
			output->reconnect_retries = 0;
	}

	if (obs_output_reconnect_give_up(output->reconnect_retries, output->reconnect_retry_max)) {
		if (!m->give_up_no_code)
			output->stop_code = OBS_OUTPUT_DISCONNECTED;
		os_atomic_set_bool(&output->reconnecting, false);
		if (!m->give_up_keeps_delay && delay_active(output))
			os_atomic_set_bool(&output->delay_active, false);
		if (!m->give_up_no_end)
			obs_output_end_data_capture(output);
		return;
	}

	if (!was_reconnecting) {
		os_atomic_set_bool(&output->reconnecting, true);
		if (!m->no_event_reset)
			os_event_reset(output->reconnect_stop_event);
	}

	if (m->grows_first || obs_output_reconnect_grows(output->reconnect_retries)) {
		output->reconnect_retry_cur_msec =
			obs_output_reconnect_next_delay(output->reconnect_retry_cur_msec, output->reconnect_retry_exp);
	}

	if (!m->no_increment)
		output->reconnect_retries++;

	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	msec = output->reconnect_retry_cur_msec;
	if (!m->flag_after_create)
		output->reconnect_thread_active = true;
	ret = pthread_create(&output->reconnect_thread, NULL, &reconnect_thread, output);
	if (m->flag_after_create)
		output->reconnect_thread_active = true;
	if (m->late_read)
		msec = output->reconnect_retry_cur_msec;
	if (ret != 0) {
		blog(LOG_WARNING, "Failed to create reconnect thread");
		if (!m->failed_keeps_flag)
			output->reconnect_thread_active = false;
		if (!m->failed_keeps)
			os_atomic_set_bool(&output->reconnecting, false);
		if (m->signal_on_failure)
			signal_reconnect(output, msec);
	} else {
		if (m->signal_first)
			signal_reconnect(output, msec);
		blog(LOG_INFO, "Output '%s': Reconnecting in %.02f seconds..", output->context.name,
		     (double)(float)(msec / 1000.0));
		if (!m->signal_first)
			signal_reconnect(output, msec);
	}
}

#undef obs_output_reconnect_next_delay
#undef obs_output_reconnect_grows
#undef obs_output_reconnect_give_up
#undef obs_output_reconnect_first_delay
#undef blog
#undef pthread_create
#undef obs_output_end_data_capture
#undef os_atomic_set_bool
#undef os_event_reset
#undef os_event_try

static const struct ora_shape shapes[] = {
	{.stop_ignored = true},        {.stop_keeps = true},        {.first_keeps_retries = true},
	{.give_up_keeps_delay = true}, {.give_up_no_end = true},    {.give_up_no_code = true},
	{.no_event_reset = true},      {.grows_first = true},       {.no_increment = true},
	{.flag_after_create = true},   {.failed_keeps = true},      {.failed_keeps_flag = true},
	{.signal_first = true},        {.signal_on_failure = true}, {.late_read = true},
};

#define ORA_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef void (*ora_reconnect_fn)(struct obs_output *output, bool was_reconnecting);

static void ora_run_one(ora_reconnect_fn fn, const struct ora_input *cfg, struct ora_run *run)
{
	struct ora_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;
	f->event_try = cfg->stop_requested ? 0 : EAGAIN;
	f->create_ret = cfg->create_ret;
	f->output.context.name = "reconnecting output";
	f->output.reconnect_stop_event = (os_event_t *)&ora_event_marker;
	f->output.reconnect_retry_sec = cfg->retry_sec;
	f->output.reconnect_retry_max = cfg->retry_max;
	f->output.reconnect_retry_exp = cfg->retry_exp;
	f->output.reconnect_retries = cfg->retries;
	f->output.reconnect_retry_cur_msec = cfg->cur_msec;
	f->output.stop_code = cfg->stop_code;
	f->output.reconnecting = cfg->was_reconnecting != 0;
	f->output.delay_active = cfg->delay_active != 0;

	current = f;
	fn(&f->output, cfg->was_reconnecting != 0);
	current = NULL;

	run->reconnecting = os_atomic_load_bool(&f->output.reconnecting) ? 1u : 0u;
	run->delay_active = os_atomic_load_bool(&f->output.delay_active) ? 1u : 0u;
	run->thread_active = f->output.reconnect_thread_active ? 1u : 0u;
	run->retries = f->output.reconnect_retries;
	run->cur_msec = f->output.reconnect_retry_cur_msec;
	run->stop_code = f->output.stop_code;
	free(f);
}

void oracle_output_reconnect_attempt_layout(size_t *out);
void oracle_output_reconnect_attempt_run(ora_reconnect_fn fn, const struct ora_input *cfg, struct ora_run *run);
unsigned oracle_output_reconnect_attempt_mutants(void);
void oracle_output_reconnect_attempt_mutant_run(unsigned index, const struct ora_input *cfg, struct ora_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_reconnect_attempt_layout(size_t *out)
{
	out[0] = sizeof(struct ora_input);
	out[1] = sizeof(struct ora_entry);
	out[2] = sizeof(struct ora_run);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_reconnect_attempt_run(ora_reconnect_fn fn, const struct ora_input *cfg, struct ora_run *run)
{
	ora_run_one(fn ? fn : oracle_output_reconnect, cfg, run);
}

unsigned oracle_output_reconnect_attempt_mutants(void)
{
	return (unsigned)ORA_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_reconnect_attempt_mutant_run(unsigned index, const struct ora_input *cfg, struct ora_run *run)
{
	if (index >= ORA_MUTANTS)
		abort();
	current_shape = &shapes[index];
	ora_run_one(ora_mutant, cfg, run);
	current_shape = NULL;
}
