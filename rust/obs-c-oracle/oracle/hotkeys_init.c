/* Original obs_init_hotkeys() / stop_hotkeys() / obs_free_hotkeys() (#6536),
 * renamed oracle_*, and the real-named adapters of
 * obs-core-hotkeys-init-fields.c.h (under cargo test the only definitions
 * of their names), on one recording fixture core: a real struct obs_core
 * filled with 0x5a, with marker pointers for the signals, the two events
 * and every string the free releases. Both sides reach the same recording
 * stand-ins for every call the original makes: bstrdup (the text) and
 * bfree (which string), the recursive mutex init and destroy (which
 * mutex), the platform init and free (which hotkey state), os_event_init
 * (which slot, the type), os_event_wait, os_event_signal and
 * os_event_destroy (which event), pthread_create (the thread slot, no
 * attributes, the hotkey thread, the ready event as its argument),
 * pthread_join (the core's thread, a result slot), obs_hotkeys_free,
 * obs_hotkey_name_map_free, the background clear (which state) and
 * da_free (which array). No thread runs: the stand-ins only record.
 *
 * The probe runs the original and a candidate from the same core and
 * reports, instead of aborting, any difference in the result, the step log
 * or the bytes of the whole core afterwards, so mutants are observable.
 * Excluded: a dead core (the original reads it unchecked). The real
 * thread, events and platform layer are the unchanged Tier 2 (the startup,
 * shutdown and hotkey tests). No intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define HKI_EVENTS 40
#define HKI_TEXT 32
#define HKI_COPIES 8
#define HKI_MARKS 9

/* One call, field by field (never compared as bytes). */
struct hki_event {
	char kind;
	int32_t a;
	int32_t b;
	char text[HKI_TEXT];
};

struct hki_log {
	size_t count;
	struct hki_event events[HKI_EVENTS];
};

/* What the stand-ins answer. */
struct hki_answers {
	bool mutex;
	bool platform;
	bool stop_event;
	bool ready_event;
	bool thread;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct obs_core *hki_obs;
static _Thread_local struct hki_log hki_log;
static _Thread_local struct hki_answers hki_answers;
static _Thread_local char hki_copies[HKI_COPIES][HKI_TEXT];
static _Thread_local size_t hki_ncopies;

/* Non-NULL handles, only compared. */
static char hki_signals_storage;
static char hki_stop_storage;
static char hki_ready_storage;
/* mute, unmute, push_to_mute, push_to_talk, sceneitem_show,
 * sceneitem_hide, monitor_on, monitor_off, background.error. */
static char hki_marks[HKI_MARKS];
#define HKI_SIGNALS ((signal_handler_t *)&hki_signals_storage)
#define HKI_STOP ((os_event_t *)&hki_stop_storage)
#define HKI_READY ((os_event_t *)&hki_ready_storage)

static void hki_copy(char *dst, size_t size, const char *src)
{
	size_t i = 0;
	if (src)
		for (; i + 1 < size && src[i]; i++)
			dst[i] = src[i];
	dst[i] = '\0';
}

static struct hki_event *hki_push(char kind)
{
	static _Thread_local struct hki_event overflow;
	if (hki_log.count >= HKI_EVENTS) {
		hki_log.count++;
		return &overflow;
	}
	struct hki_event *e = &hki_log.events[hki_log.count++];
	memset(e, 0, sizeof(*e));
	e->kind = kind;
	return e;
}

static int32_t hki_is_core(const struct obs_core_hotkeys *hotkeys)
{
	return hotkeys == &hki_obs->hotkeys;
}

/* 1 the stop marker, 2 the ready marker, 0 NULL, -1 any other. */
static int32_t hki_event_id(const os_event_t *event)
{
	return event == HKI_STOP ? 1 : event == HKI_READY ? 2 : event == NULL ? 0 : -1;
}

static int hki_mutex_init_recursive(pthread_mutex_t *mutex)
{
	hki_push('r')->a = mutex == &hki_obs->hotkeys.mutex;
	return hki_answers.mutex ? 0 : -1;
}

static int hki_mutex_destroy(pthread_mutex_t *mutex)
{
	hki_push('d')->a = mutex == &hki_obs->hotkeys.mutex;
	return 0;
}

static bool hki_platform_init(struct obs_core_hotkeys *hotkeys)
{
	hki_push('p')->a = hki_is_core(hotkeys);
	return hki_answers.platform;
}

static void hki_platform_free(struct obs_core_hotkeys *hotkeys)
{
	hki_push('P')->a = hki_is_core(hotkeys);
}

/* a: 1 the stop slot, 2 the ready slot, 0 any other; b: a manual event. */
static int hki_event_init(os_event_t **event, enum os_event_type type)
{
	struct obs_core_hotkeys *hotkeys = &hki_obs->hotkeys;
	struct hki_event *e = hki_push('e');
	bool ok = false;

	e->b = type == OS_EVENT_TYPE_MANUAL;
	if (event == &hotkeys->stop_event) {
		e->a = 1;
		ok = hki_answers.stop_event;
		if (ok)
			*event = HKI_STOP;
	} else if (event == &hotkeys->ready_event) {
		e->a = 2;
		ok = hki_answers.ready_event;
		if (ok)
			*event = HKI_READY;
	}
	return ok ? 0 : -1;
}

static int hki_event_wait(os_event_t *event)
{
	hki_push('w')->a = hki_event_id(event);
	return 0;
}

static int hki_event_signal(os_event_t *event)
{
	hki_push('S')->a = hki_event_id(event);
	return 0;
}

static void hki_event_destroy(os_event_t *event)
{
	hki_push('D')->a = hki_event_id(event);
}

static void *hki_thread(void *param)
{
	return param;
}

static int hki_pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*start)(void *), void *arg)
{
	struct hki_event *e = hki_push('t');
	e->a = thread == &hki_obs->hotkeys.hotkey_thread;
	e->b = attr == NULL && start == hki_thread && arg == (void *)HKI_READY;
	return hki_answers.thread ? 0 : -1;
}

/* The fixture core's thread handle, compared by its bytes. */
static int hki_pthread_join(pthread_t thread, void **value)
{
	struct hki_event *e = hki_push('j');
	e->a = memcmp(&thread, &hki_obs->hotkeys.hotkey_thread, sizeof(thread)) == 0;
	e->b = value != NULL;
	return 0;
}

static void hki_hotkeys_free(void)
{
	hki_push('F');
}

static void hki_name_map_free(void)
{
	hki_push('n');
}

static void hki_background_clear(struct obs_hotkeys_background *background)
{
	hki_push('c')->a = background == &hki_obs->hotkeys.background;
}

/* 1 the background shortcuts, 0 any other. */
static void hki_da_free(struct darray *da)
{
	hki_push('a')->a = da == &hki_obs->hotkeys.background.shortcuts.da;
}

static char *hki_bstrdup(const char *str)
{
	hki_copy(hki_push('s')->text, HKI_TEXT, str);
	if (hki_ncopies >= HKI_COPIES)
		return NULL;
	char *copy = hki_copies[hki_ncopies++];
	hki_copy(copy, HKI_TEXT, str);
	return copy;
}

/* 1 + n the n-th marker, 20 + n the n-th copy, 0 NULL, -1 any other. */
static void hki_bfree(void *ptr)
{
	int32_t which = ptr ? -1 : 0;
	for (size_t i = 0; i < HKI_MARKS; i++)
		if (ptr == &hki_marks[i])
			which = 1 + (int32_t)i;
	for (size_t i = 0; i < HKI_COPIES; i++)
		if (ptr == hki_copies[i])
			which = 20 + (int32_t)i;
	hki_push('f')->a = which;
}

bool oracle_obs_init_hotkeys(void);
void oracle_stop_hotkeys(void);
void oracle_obs_free_hotkeys(void);

/* The command line renames the os_event and (mingw, w32-pthreads) pthread
 * functions: keep those names outside the copies. */
#pragma push_macro("os_event_init")
#pragma push_macro("os_event_wait")
#pragma push_macro("os_event_signal")
#pragma push_macro("os_event_destroy")
#pragma push_macro("pthread_create")
#pragma push_macro("pthread_join")
#pragma push_macro("pthread_mutex_destroy")
#pragma push_macro("da_free")
#undef os_event_init
#undef os_event_wait
#undef os_event_signal
#undef os_event_destroy
#undef pthread_create
#undef pthread_join
#undef pthread_mutex_destroy
#undef da_free
#define obs hki_obs
#define pthread_mutex_init_recursive hki_mutex_init_recursive
#define pthread_mutex_destroy hki_mutex_destroy
#define obs_hotkeys_platform_init hki_platform_init
#define obs_hotkeys_platform_free hki_platform_free
#define os_event_init hki_event_init
#define os_event_wait hki_event_wait
#define os_event_signal hki_event_signal
#define os_event_destroy hki_event_destroy
#define obs_hotkey_thread hki_thread
#define pthread_create hki_pthread_create
#define pthread_join hki_pthread_join
#define obs_hotkeys_free hki_hotkeys_free
#define obs_hotkey_name_map_free hki_name_map_free
#define obs_hotkeys_background_clear_shortcuts hki_background_clear
#define da_free(v) hki_da_free(&(v).da)
#define bstrdup hki_bstrdup
#define bfree hki_bfree
#define obs_init_hotkeys oracle_obs_init_hotkeys
#define stop_hotkeys oracle_stop_hotkeys
#define obs_free_hotkeys oracle_obs_free_hotkeys
#include "libobs/obs-core-hotkeys-init.c.h"
#undef obs_free_hotkeys
#undef stop_hotkeys
#undef obs_init_hotkeys
#include "core_hotkeys_init_fields.inc"
#undef bfree
#undef bstrdup
#undef da_free
#undef obs_hotkeys_background_clear_shortcuts
#undef obs_hotkey_name_map_free
#undef obs_hotkeys_free
#undef pthread_join
#undef pthread_create
#undef obs_hotkey_thread
#undef os_event_destroy
#undef os_event_signal
#undef os_event_wait
#undef os_event_init
#undef obs_hotkeys_platform_free
#undef obs_hotkeys_platform_init
#undef pthread_mutex_destroy
#undef pthread_mutex_init_recursive
#undef obs
#pragma pop_macro("da_free")
#pragma pop_macro("pthread_mutex_destroy")
#pragma pop_macro("pthread_join")
#pragma pop_macro("pthread_create")
#pragma pop_macro("os_event_destroy")
#pragma pop_macro("os_event_signal")
#pragma pop_macro("os_event_wait")
#pragma pop_macro("os_event_init")

typedef bool (*hki_init_fn)(void);
typedef void (*hki_void_fn)(void);

struct hki_setup {
	uint32_t op;
	struct hki_answers answers;
	bool thread_initialized;
};

struct hki_run {
	bool result;
	struct hki_log log;
};

/* Runs `init` (op 0) or `other` (stop, op 1; free, op 2) on a fresh
 * fixture core and leaves the core in hki_obs. */
static void hki_run(hki_init_fn init, hki_void_fn other, const struct hki_setup *s, struct hki_run *run)
{
	memset(hki_obs, 0x5a, sizeof(*hki_obs));
	memset(&hki_log, 0, sizeof(hki_log));
	memset(hki_copies, 0, sizeof(hki_copies));
	hki_ncopies = 0;
	hki_answers = s->answers;

	hki_obs->signals = HKI_SIGNALS;
	struct obs_core_hotkeys *hotkeys = &hki_obs->hotkeys;
	hotkeys->hotkey_thread_initialized = s->thread_initialized;
	hotkeys->stop_event = HKI_STOP;
	hotkeys->ready_event = HKI_READY;
	hotkeys->mute = &hki_marks[0];
	hotkeys->unmute = &hki_marks[1];
	hotkeys->push_to_mute = &hki_marks[2];
	hotkeys->push_to_talk = &hki_marks[3];
	hotkeys->sceneitem_show = &hki_marks[4];
	hotkeys->sceneitem_hide = &hki_marks[5];
	hotkeys->monitor_on = &hki_marks[6];
	hotkeys->monitor_off = &hki_marks[7];
	hotkeys->background.error = &hki_marks[8];

	memset(run, 0, sizeof(*run));
	if (s->op == 0)
		run->result = init();
	else
		other();
	memcpy(&run->log, &hki_log, sizeof(hki_log));
}

static bool hki_same_event(const struct hki_event *x, const struct hki_event *y)
{
	return x->kind == y->kind && x->a == y->a && x->b == y->b && strcmp(x->text, y->text) == 0;
}

/* 0: the candidate matches the original. Else 1: init results differ,
 * 2: step logs differ (count, order, kinds, arguments, texts), 4: the core's
 * bytes differ afterwards, 8: a log overflowed, 16: no fixture core.
 * *original receives the original's result and *steps its step count. */
unsigned oracle_hotkeys_init_probe(uint32_t op, hki_init_fn init, hki_void_fn other, bool mutex, bool platform,
				   bool stop_event, bool ready_event, bool thread, bool thread_initialized,
				   bool *original, uint32_t *steps);
unsigned oracle_hotkeys_init_probe(uint32_t op, hki_init_fn init, hki_void_fn other, bool mutex, bool platform,
				   bool stop_event, bool ready_event, bool thread, bool thread_initialized,
				   bool *original, uint32_t *steps)
{
	const struct hki_setup s = {
		.op = op,
		.answers =
			{
				.mutex = mutex,
				.platform = platform,
				.stop_event = stop_event,
				.ready_event = ready_event,
				.thread = thread,
			},
		.thread_initialized = thread_initialized,
	};
	const hki_void_fn c_other = op == 1 ? oracle_stop_hotkeys : oracle_obs_free_hotkeys;
	struct hki_run c_run;
	struct hki_run rust_run;
	unsigned diff = 0;

	if (!hki_obs)
		hki_obs = malloc(sizeof(*hki_obs));
	struct obs_core *c_core = malloc(sizeof(*c_core));
	if (!hki_obs || !c_core) {
		free(c_core);
		return 16;
	}

	hki_run(oracle_obs_init_hotkeys, c_other, &s, &c_run);
	memcpy(c_core, hki_obs, sizeof(*c_core));
	hki_run(init, other, &s, &rust_run);

	*original = c_run.result;
	*steps = (uint32_t)c_run.log.count;
	if (c_run.result != rust_run.result)
		diff |= 1;
	if (c_run.log.count != rust_run.log.count)
		diff |= 2;
	for (size_t i = 0; i < c_run.log.count && i < rust_run.log.count && i < HKI_EVENTS; i++)
		if (!hki_same_event(&c_run.log.events[i], &rust_run.log.events[i]))
			diff |= 2;
	if (memcmp(c_core, hki_obs, sizeof(*c_core)) != 0)
		diff |= 4;
	if (c_run.log.count > HKI_EVENTS || rust_run.log.count > HKI_EVENTS)
		diff |= 8;
	free(c_core);
	return diff;
}
