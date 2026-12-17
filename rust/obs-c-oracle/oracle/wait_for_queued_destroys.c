/* Original obs_wait_for_queued_destroys() (#7101) and its recording queue
 * doubles on one fixture core. Under cargo test the unmodified
 * libobs/obs-wait-for-queued-destroys.c.h is compiled reading the fixture's
 * struct obs_core and calling the doubles instead of os_task_queue_inside()
 * and os_task_queue_wait(). Every core read, inside check and wait is traced,
 * with the queue handle each call was given; the probe runs the original and
 * a candidate on the same fixture and reports, instead of aborting, any
 * difference in the trace or the number of waits, a call given another queue
 * or a wait past the script, so mutants are observable.
 *
 * The fixture holds one real struct obs_core whose destruction_task_thread is
 * a sentinel handle (the fixture core's address, never dereferenced); the
 * doubles only compare against it. The trace alphabet is 'o' for each core
 * read, 'i' for os_task_queue_inside() and 'w' for os_task_queue_wait().
 * Inside answers the scripted flag; each wait pops the next scripted answer.
 * The script always ends in false: an empty script, or one ending in true,
 * gets a final false. Once the script is spent every wait answers false and
 * the probe reports an overrun, so a candidate that waits past the script is
 * reported rather than given more work.
 *
 * Excluded: an uninitialized core, a NULL destruction_task_thread and a
 * concurrent queue change, outside the original's contract; the real queue
 * stays Tier 2. No intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <string.h>

#define WFQD_WAITS 32
#define WFQD_TRACE 160

static _Thread_local struct obs_core wfqd_core;
static _Thread_local os_task_queue_t *wfqd_queue;
static _Thread_local bool wfqd_inside_answer;
static _Thread_local bool wfqd_waits[WFQD_WAITS];
static _Thread_local size_t wfqd_wait_count;
static _Thread_local size_t wfqd_wait_next;
static _Thread_local size_t wfqd_wait_calls;
static _Thread_local bool wfqd_bad_queue;
static _Thread_local bool wfqd_overrun;
static _Thread_local char wfqd_trace[WFQD_TRACE];
static _Thread_local size_t wfqd_trace_len;

static void wfqd_event(char value)
{
	if (wfqd_trace_len + 1 < sizeof(wfqd_trace)) {
		wfqd_trace[wfqd_trace_len++] = value;
		wfqd_trace[wfqd_trace_len] = '\0';
	}
}

/* 'o' reads the core. */
static struct obs_core *wfqd_read_core(void)
{
	wfqd_event('o');
	return &wfqd_core;
}

/* 'i' asks os_task_queue_inside(); a handle other than the sentinel sets
 * bad_queue, which the probe reports instead of putting it in the trace. */
static bool wfqd_inside(os_task_queue_t *queue)
{
	wfqd_event('i');
	if (queue != wfqd_queue)
		wfqd_bad_queue = true;
	return wfqd_inside_answer;
}

/* 'w' asks os_task_queue_wait(): the next scripted answer, or false once the
 * script is spent (the wait limit) and an overrun for the probe. */
static bool wfqd_wait(os_task_queue_t *queue)
{
	wfqd_event('w');
	if (queue != wfqd_queue)
		wfqd_bad_queue = true;
	wfqd_wait_calls++;
	if (wfqd_wait_next >= wfqd_wait_count) {
		wfqd_overrun = true;
		return false;
	}
	return wfqd_waits[wfqd_wait_next++];
}

void oracle_obs_wait_for_queued_destroys(void);

/* os_task_queue_inside and os_task_queue_wait are not renamed on the command
 * line (unlike the w32-pthreads names), so plain defines suffice. */
#define obs wfqd_read_core()
#define os_task_queue_inside wfqd_inside
#define os_task_queue_wait wfqd_wait
#define obs_wait_for_queued_destroys oracle_obs_wait_for_queued_destroys
#include "libobs/obs-wait-for-queued-destroys.c.h"
#undef obs_wait_for_queued_destroys
#undef os_task_queue_wait
#undef os_task_queue_inside
#undef obs

typedef void (*wfqd_fn)(void);

struct wfqd_result {
	char trace[WFQD_TRACE];
	size_t waits;
	bool clean;
};

/* Arms the fixture: a zeroed core whose destruction_task_thread is the
 * fixture's sentinel handle, the inside answer and the wait script, completed
 * with a final false when it is empty or ends in true. False when the script
 * is too long to hold. */
static bool wfqd_arm(bool inside, const bool *waits, size_t wait_count)
{
	size_t count = wait_count;

	if (count > WFQD_WAITS || (count == WFQD_WAITS && waits[count - 1]))
		return false;
	memset(&wfqd_core, 0, sizeof(wfqd_core));
	wfqd_queue = (os_task_queue_t *)&wfqd_core;
	wfqd_core.destruction_task_thread = wfqd_queue;
	for (size_t i = 0; i < count; i++)
		wfqd_waits[i] = waits[i];
	if (count == 0 || wfqd_waits[count - 1])
		wfqd_waits[count++] = false;
	wfqd_inside_answer = inside;
	wfqd_wait_count = count;
	wfqd_wait_next = 0;
	wfqd_wait_calls = 0;
	wfqd_bad_queue = false;
	wfqd_overrun = false;
	wfqd_trace_len = 0;
	wfqd_trace[0] = '\0';
	return true;
}

static bool wfqd_run(wfqd_fn entry, bool inside, const bool *waits, size_t wait_count, struct wfqd_result *out)
{
	if (!wfqd_arm(inside, waits, wait_count))
		return false;
	entry();
	memcpy(out->trace, wfqd_trace, sizeof(out->trace));
	out->waits = wfqd_wait_calls;
	out->clean = !wfqd_bad_queue && !wfqd_overrun;
	return true;
}

/* No stdio here: an oracle member defining the UCRT stdio inlines can be
 * pulled into unrelated Windows test links. */
static void wfqd_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

/* 0: match. 1: the traces differ, 2: the wait counts differ, 4: the candidate
 * or the original gave a double another queue or asked past the script.
 * 0x100: the script is too long for the fixture (or cannot end in false).
 * `trace` receives the candidate's trace, NUL-terminated and truncated to
 * trace_size. */
unsigned oracle_wait_for_queued_destroys_probe(wfqd_fn candidate, bool inside, const bool *waits, size_t wait_count,
					       char *trace, size_t trace_size);
unsigned oracle_wait_for_queued_destroys_probe(wfqd_fn candidate, bool inside, const bool *waits, size_t wait_count,
					       char *trace, size_t trace_size)
{
	static _Thread_local struct wfqd_result original, actual;
	unsigned diff = 0;

	if (!wfqd_run(oracle_obs_wait_for_queued_destroys, inside, waits, wait_count, &original) ||
	    !wfqd_run(candidate, inside, waits, wait_count, &actual)) {
		wfqd_copy(trace, trace_size, "");
		return 0x100;
	}
	wfqd_copy(trace, trace_size, actual.trace);
	if (strcmp(original.trace, actual.trace) != 0)
		diff |= 1;
	if (original.waits != actual.waits)
		diff |= 2;
	if (!original.clean || !actual.clean)
		diff |= 4;
	return diff;
}

/* The original's wait count and trace, for the characterization checks. If
 * the script is too long for the fixture, the count is 0 and the trace
 * empty. */
size_t oracle_wait_for_queued_destroys_original(bool inside, const bool *waits, size_t wait_count, char *trace,
						size_t trace_size);
size_t oracle_wait_for_queued_destroys_original(bool inside, const bool *waits, size_t wait_count, char *trace,
						size_t trace_size)
{
	static _Thread_local struct wfqd_result result;

	if (!wfqd_run(oracle_obs_wait_for_queued_destroys, inside, waits, wait_count, &result)) {
		wfqd_copy(trace, trace_size, "");
		return 0;
	}
	wfqd_copy(trace, trace_size, result.trace);
	return result.waits;
}

/* The Rust host's three steps, through the same recording doubles as the
 * original: the core read returns obs->destruction_task_thread. */
void *oracle_wait_for_queued_destroys_queue(void);
void *oracle_wait_for_queued_destroys_queue(void)
{
	return (void *)wfqd_read_core()->destruction_task_thread;
}

bool oracle_wait_for_queued_destroys_inside(void *queue);
bool oracle_wait_for_queued_destroys_inside(void *queue)
{
	return wfqd_inside((os_task_queue_t *)queue);
}

bool oracle_wait_for_queued_destroys_wait(void *queue);
bool oracle_wait_for_queued_destroys_wait(void *queue)
{
	return wfqd_wait((os_task_queue_t *)queue);
}
