/* Original obs_video_query_idle_frame_state() and the real-named adapters of
 * obs-video-query-idle-frame-state-fields.c.h on one recording fixture core
 * (#7439): a core data with a valid flag, a display list (four displays
 * linked in a case-given order) and the two callback counts. Under cargo
 * test these adapters are the only definitions of their real names, so the
 * Rust shim reaches this fixture.
 *
 * Both sides reach the core through `obs` (here the armed fixture) and the
 * two mutexes and obs_display_enabled() through recorders, so a run's trace
 * names each lock (D displays, C callbacks), unlock (d, c) and enabled read
 * (e<i>). A lock taken while the other is held, an unlock of a mutex that is
 * not held, and an enabled read outside displays_mutex add '!'. The probe
 * runs the original and a candidate on the same case and reports, instead
 * of aborting, any difference, so mutants are observable.
 *
 * One fixture per run (heap, thread-local): tests run in parallel threads. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define QI_DISPLAYS 4
#define QI_TRACE 128
#define QI_SAW_NULL 2

/* One run's starting state, mirrored by the Rust `QiCase`. */
struct qi_case {
	bool valid;
	/* Displays linked from first_display, in this order (display codes). */
	uint8_t order[QI_DISPLAYS];
	uint8_t count;
	/* Bit i: display i is enabled. */
	uint8_t enabled;
	/* *saw_display before the call: 0 false, 1 true, QI_SAW_NULL for NULL. */
	uint8_t saw;
	uint32_t draw_callbacks;
	uint32_t rendered_callbacks;
};

/* What the candidate returns, mirrored by the Rust `QiState`. */
typedef struct obs_video_idle_frame_state (*qi_query_fn)(bool *saw_display);

/* One run's outcome, mirrored by the Rust `QiResult`. */
struct qi_result {
	char trace[QI_TRACE];
	struct obs_video_idle_frame_state state;
	/* *saw_display after the call, coded as in qi_case. */
	uint8_t saw;
	/* Nothing in the core or the displays changed and no lock is held. */
	bool untouched;
};

struct qi_fixture {
	struct obs_core core;
	struct obs_display displays[QI_DISPLAYS];
	bool displays_locked;
	bool callbacks_locked;
	char trace[QI_TRACE];
	size_t trace_len;
};

static _Thread_local struct qi_fixture *qi_current;
static _Thread_local struct qi_fixture *qi_before;
static _Thread_local struct qi_fixture *qi_spare;

/* The core every access reaches: the armed fixture during a run, a zeroed
 * spare for any other call. */
static struct qi_fixture *qi_fixture(void)
{
	if (qi_current)
		return qi_current;
	if (!qi_spare)
		qi_spare = calloc(1, sizeof(*qi_spare));
	return qi_spare;
}

static struct obs_core *qi_core(void)
{
	return &qi_fixture()->core;
}

static void qi_put(char value)
{
	struct qi_fixture *f = qi_fixture();
	if (f->trace_len + 1 < sizeof(f->trace)) {
		f->trace[f->trace_len++] = value;
		f->trace[f->trace_len] = '\0';
	}
}

static int qi_lock(pthread_mutex_t *mutex)
{
	struct qi_fixture *f = qi_fixture();
	bool nested = f->displays_locked || f->callbacks_locked;
	if (mutex == &f->core.data.displays_mutex) {
		f->displays_locked = true;
		qi_put('D');
	} else if (mutex == &f->core.data.draw_callbacks_mutex) {
		f->callbacks_locked = true;
		qi_put('C');
	} else {
		qi_put('?');
	}
	if (nested)
		qi_put('!');
	return 0;
}

static int qi_unlock(pthread_mutex_t *mutex)
{
	struct qi_fixture *f = qi_fixture();
	if (mutex == &f->core.data.displays_mutex && f->displays_locked) {
		f->displays_locked = false;
		qi_put('d');
	} else if (mutex == &f->core.data.draw_callbacks_mutex && f->callbacks_locked) {
		f->callbacks_locked = false;
		qi_put('c');
	} else {
		qi_put('!');
	}
	return 0;
}

static bool qi_enabled(obs_display_t *display)
{
	struct qi_fixture *f = qi_fixture();
	ptrdiff_t index = display - f->displays;
	qi_put('e');
	qi_put(index >= 0 && index < QI_DISPLAYS ? (char)('0' + index) : '?');
	if (!f->displays_locked)
		qi_put('!');
	return display->enabled;
}

/* The original, renamed, and the adapters, compiled over the fixture's `obs`,
 * locks and enabled recorder: the mingw build renames pthread_mutex_lock on
 * the command line, so push_macro keeps that name for the rest of the file. */
struct obs_video_idle_frame_state oracle_obs_video_query_idle_frame_state(bool *saw_display);

#pragma push_macro("pthread_mutex_lock")
#undef pthread_mutex_lock
#define pthread_mutex_lock qi_lock
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_unlock
#define pthread_mutex_unlock qi_unlock
#define obs_display_enabled qi_enabled
#define obs qi_core()
#define obs_video_query_idle_frame_state oracle_obs_video_query_idle_frame_state
#include "libobs/obs-video-query-idle-frame-state.c.h"
#undef obs_video_query_idle_frame_state
#include "video_query_idle_frame_state_fields.inc"
#undef obs
#undef obs_display_enabled
#undef pthread_mutex_unlock
#pragma pop_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_lock")

/* Arms a fresh fixture for one run; closes any run left open. */
static void qi_arm(const struct qi_case *c)
{
	if (qi_current) {
		free(qi_before);
		free(qi_current);
		qi_current = NULL;
	}
	struct qi_fixture *f = calloc(1, sizeof(*f));
	qi_before = malloc(sizeof(*qi_before));

	f->core.data.valid = c->valid;
	for (size_t i = 0; i < QI_DISPLAYS; i++)
		f->displays[i].enabled = (c->enabled >> i) & 1;
	uint8_t count = c->count > QI_DISPLAYS ? QI_DISPLAYS : c->count;
	for (uint8_t i = 0; i < count; i++) {
		struct obs_display *display = &f->displays[c->order[i] % QI_DISPLAYS];
		display->next = i + 1 < count ? &f->displays[c->order[i + 1] % QI_DISPLAYS] : NULL;
	}
	f->core.data.first_display = count ? &f->displays[c->order[0] % QI_DISPLAYS] : NULL;
	/* Only the counts are read; the storage is never dereferenced. */
	f->core.data.draw_callbacks.num = c->draw_callbacks;
	f->core.data.rendered_callbacks.num = c->rendered_callbacks;

	memcpy(qi_before, f, sizeof(*qi_before));
	qi_current = f;
}

static void qi_run(qi_query_fn query, const struct qi_case *c, struct qi_result *out)
{
	memset(out, 0, sizeof(*out));
	qi_arm(c);
	bool saw = c->saw == 1;
	out->state = query(c->saw == QI_SAW_NULL ? NULL : &saw);

	struct qi_fixture *f = qi_current;
	memcpy(out->trace, f->trace, sizeof(out->trace));
	out->saw = c->saw == QI_SAW_NULL ? QI_SAW_NULL : (uint8_t)saw;
	bool unlocked = !f->displays_locked && !f->callbacks_locked;
	/* The trace and lock flags are the recorders'; every other byte must
	 * match the armed fixture. */
	memcpy(f->trace, qi_before->trace, sizeof(f->trace));
	f->trace_len = qi_before->trace_len;
	f->displays_locked = qi_before->displays_locked;
	f->callbacks_locked = qi_before->callbacks_locked;
	out->untouched = unlocked && memcmp(qi_before, f, sizeof(*f)) == 0;
	free(qi_before);
	free(f);
	qi_before = NULL;
	qi_current = NULL;
}

/* Runs the original and `candidate` on `c`; 0 when they match, else 1 trace,
 * 2 state, 4 saw_display, 8 stray write or held lock (either side). */
unsigned oracle_video_query_idle_frame_state_probe(qi_query_fn candidate, const struct qi_case *c);
unsigned oracle_video_query_idle_frame_state_probe(qi_query_fn candidate, const struct qi_case *c)
{
	struct qi_result want, got;
	qi_run(oracle_obs_video_query_idle_frame_state, c, &want);
	qi_run(candidate, c, &got);
	unsigned diff = 0;
	if (strcmp(want.trace, got.trace) != 0)
		diff |= 1;
	if (want.state.display_managed != got.state.display_managed ||
	    want.state.enabled_displays != got.state.enabled_displays ||
	    want.state.draw_callbacks != got.state.draw_callbacks ||
	    want.state.rendered_callbacks != got.state.rendered_callbacks)
		diff |= 2;
	if (want.saw != got.saw)
		diff |= 4;
	if (!want.untouched || !got.untouched)
		diff |= 8;
	return diff;
}

/* Runs the original on `c`. */
void oracle_video_query_idle_frame_state_original(const struct qi_case *c, struct qi_result *out);
void oracle_video_query_idle_frame_state_original(const struct qi_case *c, struct qi_result *out)
{
	qi_run(oracle_obs_video_query_idle_frame_state, c, out);
}

/* The adapters reach the armed fixture's real fields. */
bool oracle_video_query_idle_frame_state_adapters(void);
bool oracle_video_query_idle_frame_state_adapters(void)
{
	const struct qi_case c = {
		.valid = true,
		.order = {2, 0, 1},
		.count = 3,
		.enabled = 0x4,
		.saw = 0,
		.draw_callbacks = 5,
		.rendered_callbacks = 7,
	};
	qi_arm(&c);
	struct qi_fixture *f = qi_current;
	bool ok = obs_video_query_idle_frame_state_valid();
	ok = ok && obs_video_query_idle_frame_state_first_display() == &f->displays[2];
	ok = ok && obs_video_query_idle_frame_state_next_display(&f->displays[2]) == &f->displays[0];
	ok = ok && obs_video_query_idle_frame_state_next_display(&f->displays[1]) == NULL;
	obs_video_query_idle_frame_state_displays_lock();
	ok = ok && f->displays_locked;
	ok = ok && obs_video_query_idle_frame_state_display_enabled(&f->displays[2]);
	ok = ok && !obs_video_query_idle_frame_state_display_enabled(&f->displays[0]);
	obs_video_query_idle_frame_state_displays_unlock();
	ok = ok && !f->displays_locked;
	obs_video_query_idle_frame_state_callbacks_lock();
	ok = ok && f->callbacks_locked;
	ok = ok && obs_video_query_idle_frame_state_draw_callbacks() == 5;
	ok = ok && obs_video_query_idle_frame_state_rendered_callbacks() == 7;
	obs_video_query_idle_frame_state_callbacks_unlock();
	ok = ok && !f->callbacks_locked;
	ok = ok && strcmp(f->trace, "De2e0dCc") == 0;
	f->core.data.valid = false;
	ok = ok && !obs_video_query_idle_frame_state_valid();
	free(qi_before);
	free(f);
	qi_before = NULL;
	qi_current = NULL;
	return ok;
}

/* In the order of rust/obs-c-oracle/src/video_query_idle_frame_state.rs. */
enum {
	QI_LAYOUT_COUNT = 6,
};

size_t oracle_video_query_idle_frame_state_layout(size_t which);
size_t oracle_video_query_idle_frame_state_layout(size_t which)
{
	const size_t values[QI_LAYOUT_COUNT] = {
		sizeof(struct obs_video_idle_frame_state),
		_Alignof(struct obs_video_idle_frame_state),
		offsetof(struct obs_video_idle_frame_state, display_managed),
		offsetof(struct obs_video_idle_frame_state, enabled_displays),
		offsetof(struct obs_video_idle_frame_state, draw_callbacks),
		offsetof(struct obs_video_idle_frame_state, rendered_callbacks),
	};
	return which < QI_LAYOUT_COUNT ? values[which] : (size_t)-1;
}
