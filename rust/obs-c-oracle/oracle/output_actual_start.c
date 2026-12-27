/* Tier 3 (#6252, #8092): the unchanged obs_output_actual_start() and
 * obs_output_actual_start_checked() of libobs/obs-output-actual-start.c.h,
 * renamed oracle_*, against the Rust shim.
 *
 * Both run on the same real-layout output: with or without plugin data, a
 * plugin start that succeeds or fails, with or without an old last error,
 * any stop code and restart reference count, initial `starting` and
 * `delay_active` bits, and caption tracks (each with queued data, a
 * timestamp and a last timestamp) in any of the video slots. The shim
 * reaches it through the production adapter
 * (libobs/obs-output-actual-start-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). The
 * original's restart gate is the C oracle_obs_output_start_drop_restart_ref()
 * of oracle/output_start.c, so the whole original is C.
 *
 * Recording stand-ins shared by both: the stopping event wait, the plugin's
 * start (with the stop code, last error, starting flag, plugin data and
 * restart count it sees), the frame counts (whose stats argument is dropped,
 * so the core global is never read; they write a fixed baseline), each
 * caption mutex lock and unlock (with the slot, the restart count and the
 * starting flag at the lock), the video reset lock and unlock, and every log
 * line (the checked start's already-starting warning). After the call the
 * log gets the result, the stop code, starting, the last error, the restart
 * count, the frame baseline and each track's timestamps and queued bytes.
 * Planted mutants of the original run through the same probe. No intentional
 * differences. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define AS_TLS __declspec(thread)
#else
#define AS_TLS _Thread_local
#endif

#define AS_LOG_MAX 64

enum as_op {
	OP_WAIT = 1,
	OP_START,
	OP_FRAMES,
	OP_LOCK,
	OP_UNLOCK,
	OP_RESULT,
	OP_STATE,
	OP_BASELINE,
	OP_TRACK,
	OP_RESET_LOCK,
	OP_RESET_UNLOCK,
	OP_LOG,
};

/* The call as the Rust test passes it. */
struct as_script {
	uint8_t data;
	uint8_t success;
	uint8_t last_error;
	/* Bit 0: initially starting; bit 1: initially delay active. */
	uint8_t spare;
	/* Bit i: video slot i has a caption track. */
	uint32_t tracks;
	int32_t stop_code;
	int32_t restart_refs;
};

struct as_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct as_log {
	unsigned count;
	struct as_entry entries[AS_LOG_MAX];
};

struct as_run {
	struct as_log *log;
	struct obs_output *output;
	bool success;
};

static AS_TLS struct as_run *current_run;

/* RED diagnostic for #8103: simulate another parity probe swapping the
 * process-wide log handler while this probe's handler is installed. */
static bool as_clobber_next_handler;
static unsigned as_first_diff_expected_op;
static unsigned as_first_diff_actual_op;

static void as_diagnostic_other_handler(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)format;
	(void)args;
	(void)param;
}

static void as_maybe_clobber_handler(void)
{
	if (as_clobber_next_handler) {
		as_clobber_next_handler = false;
		base_set_log_handler(as_diagnostic_other_handler, NULL);
	}
}

static void record(unsigned op, int64_t a, int64_t b)
{
	struct as_log *log = current_run->log;
	if (log->count < AS_LOG_MAX) {
		struct as_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

static int64_t starting_now(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->starting) ? 1 : 0;
}

/* os_event_wait(output->stopping_event), recorded for both sides. */
static int as_event_wait(os_event_t *event)
{
	const struct obs_output *output = current_run->output;
	record(OP_WAIT, output->stop_code, starting_now(output));
	as_maybe_clobber_handler();
	return os_event_wait(event);
}

/* info.start, recorded for both sides. */
static bool as_plugin_start(void *data)
{
	const struct obs_output *output = current_run->output;
	int64_t seen = (int64_t)output->stop_code * 8 + (output->last_error_message ? 4 : 0) +
		       starting_now(output) * 2 + (data == current_run ? 1 : 0);
	record(OP_START, seen, os_atomic_load_long(&output->delay_restart_refs));
	return current_run->success;
}

/* obs_video_stats_frame_counts(), recorded for both sides: the baseline is
 * fixed, and the stats argument is dropped. */
static void as_frame_counts(uint32_t *drawn, uint32_t *lagged)
{
	record(OP_FRAMES, starting_now(current_run->output), 0);
	*drawn = 120;
	*lagged = 7;
}

static int64_t track_slot(pthread_mutex_t *mutex)
{
	const struct obs_output *output = current_run->output;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (output->caption_tracks[i] && &output->caption_tracks[i]->caption_mutex == mutex)
			return (int64_t)i;
	}
	return -1;
}

/* The caption mutexes, recorded for both sides. */
static int as_lock(pthread_mutex_t *mutex)
{
	const struct obs_output *output = current_run->output;
	record(OP_LOCK, track_slot(mutex),
	       (int64_t)os_atomic_load_long(&output->delay_restart_refs) * 2 + starting_now(output));
	return pthread_mutex_lock(mutex);
}

static int64_t as_text_hash(const char *text)
{
	uint64_t hash = UINT64_C(1469598103934665603);
	for (; *text; text++) {
		hash ^= (unsigned char)*text;
		hash *= UINT64_C(1099511628211);
	}
	return (int64_t)(hash >> 1);
}

#if defined(__GNUC__) || defined(__clang__)
static void as_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void as_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	if (current_run)
		record(OP_LOG, level, as_text_hash(text));
}

/* obs_output_actual_start_entry_delay_active() and the starting gate are
 * adapter steps now; the oracle's unity-local delay_active() is the same
 * load the production unity group uses. */
static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}
static int as_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, track_slot(mutex), 0);
	return pthread_mutex_unlock(mutex);
}

void oracle_output_actual_start_reset_lock(void);
void oracle_output_actual_start_reset_unlock(void);

/* obs_video_reset_lock/unlock(), recorded for both sides. The delay parity
 * calls the exported wrappers with no oracle run; nothing is recorded. */
void oracle_output_actual_start_reset_lock(void)
{
	if (current_run)
		record(OP_RESET_LOCK, 0, 0);
}

void oracle_output_actual_start_reset_unlock(void)
{
	if (current_run)
		record(OP_RESET_UNLOCK, 0, 0);
}

/* The build renames os_event_wait to the oracle's own; wrap that. */
#undef os_event_wait
#define obs_output_actual_start_entry_starting as_real_starting
#define obs_output_actual_start_entry_delay_active as_real_delay_active
#define obs_output_actual_start_entry_warn_already_starting as_real_warn_already_starting
#define os_event_wait(event) as_event_wait(event)
#define obs_video_stats_frame_counts(stats, drawn, lagged) as_frame_counts(drawn, lagged)
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock(mutex) as_lock(mutex)
#define pthread_mutex_unlock(mutex) as_unlock(mutex)
#define obs_video_reset_lock oracle_output_actual_start_reset_lock
#define obs_video_reset_unlock oracle_output_actual_start_reset_unlock

/* The production adapter, renamed as_real_*: the real names below run it
 * for this oracle's output. */
#define obs_output_actual_start_entry_wait_stopping as_real_wait_stopping
#define obs_output_actual_start_entry_clear_stop_code as_real_clear_stop_code
#define obs_output_actual_start_entry_has_last_error as_real_has_last_error
#define obs_output_actual_start_entry_free_last_error as_real_free_last_error
#define obs_output_actual_start_entry_set_starting as_real_set_starting
#define obs_output_actual_start_entry_has_data as_real_has_data
#define obs_output_actual_start_entry_plugin_start as_real_plugin_start
#define obs_output_actual_start_entry_frame_baseline as_real_frame_baseline
#define obs_output_actual_start_entry_restart_refs as_real_restart_refs
#define obs_output_actual_start_entry_drop_restart_ref as_real_drop_restart_ref
#define obs_output_actual_start_entry_has_caption_track as_real_has_caption_track
#define obs_output_actual_start_entry_reset_caption_track as_real_reset_caption_track
#define obs_output_actual_start_entry_reset_lock as_real_reset_lock
#define obs_output_actual_start_entry_reset_unlock as_real_reset_unlock
#include "libobs/obs-output-actual-start-fields.c.h"
#undef obs_output_actual_start_entry_warn_already_starting
#undef obs_output_actual_start_entry_delay_active
#undef obs_output_actual_start_entry_starting
#undef obs_output_actual_start_entry_reset_unlock
#undef obs_output_actual_start_entry_reset_lock
#undef obs_output_actual_start_entry_reset_caption_track
#undef obs_output_actual_start_entry_has_caption_track
#undef obs_output_actual_start_entry_drop_restart_ref
#undef obs_output_actual_start_entry_restart_refs
#undef obs_output_actual_start_entry_frame_baseline
#undef obs_output_actual_start_entry_plugin_start
#undef obs_output_actual_start_entry_has_data
#undef obs_output_actual_start_entry_set_starting
#undef obs_output_actual_start_entry_free_last_error
#undef obs_output_actual_start_entry_has_last_error
#undef obs_output_actual_start_entry_clear_stop_code
#undef obs_output_actual_start_entry_wait_stopping

/* The adapter under its real names, the one definition in the test binary.
 * The delay parity (tests/output/delay_parity.rs) also calls
 * obs_output_actual_start(), from the original delay and from the Rust
 * delay shim, on test outputs of its own layout: an output that is not this
 * oracle's run is one of those, and its whole start is the delay parity's
 * recording stand-in, which it registers here, reached as the plugin's start
 * (plugin data, no old error, no restart reference, no caption track). */
typedef bool (*foreign_start_fn)(void *output);
static foreign_start_fn foreign_start;

void oracle_output_actual_start_set_foreign(foreign_start_fn start);
void oracle_output_actual_start_set_foreign(foreign_start_fn start)
{
	foreign_start = start;
}

void obs_output_actual_start_entry_wait_stopping(obs_output_t *output);
void obs_output_actual_start_entry_clear_stop_code(obs_output_t *output);
bool obs_output_actual_start_entry_has_last_error(const obs_output_t *output);
void obs_output_actual_start_entry_free_last_error(obs_output_t *output);
void obs_output_actual_start_entry_set_starting(obs_output_t *output, bool starting);
bool obs_output_actual_start_entry_has_data(const obs_output_t *output);
bool obs_output_actual_start_entry_plugin_start(obs_output_t *output);
void obs_output_actual_start_entry_frame_baseline(obs_output_t *output);
long obs_output_actual_start_entry_restart_refs(obs_output_t *output);
void obs_output_actual_start_entry_drop_restart_ref(obs_output_t *output);
bool obs_output_actual_start_entry_has_caption_track(const obs_output_t *output, size_t idx);
void obs_output_actual_start_entry_reset_caption_track(obs_output_t *output, size_t idx);
void obs_output_actual_start_entry_reset_lock(void);
bool obs_output_actual_start_entry_starting(const obs_output_t *output);
bool obs_output_actual_start_entry_delay_active(const obs_output_t *output);
void obs_output_actual_start_entry_warn_already_starting(const obs_output_t *output);
void obs_output_actual_start_entry_reset_unlock(void);

static bool own(const obs_output_t *output)
{
	return current_run && output == current_run->output;
}

void obs_output_actual_start_entry_wait_stopping(obs_output_t *output)
{
	if (own(output))
		as_real_wait_stopping(output);
}

void obs_output_actual_start_entry_clear_stop_code(obs_output_t *output)
{
	if (own(output))
		as_real_clear_stop_code(output);
}

bool obs_output_actual_start_entry_has_last_error(const obs_output_t *output)
{
	return own(output) && as_real_has_last_error(output);
}

void obs_output_actual_start_entry_free_last_error(obs_output_t *output)
{
	if (own(output))
		as_real_free_last_error(output);
}

void obs_output_actual_start_entry_set_starting(obs_output_t *output, bool starting)
{
	if (own(output))
		as_real_set_starting(output, starting);
}

bool obs_output_actual_start_entry_has_data(const obs_output_t *output)
{
	return !own(output) || as_real_has_data(output);
}

bool obs_output_actual_start_entry_plugin_start(obs_output_t *output)
{
	if (!own(output)) {
		if (!foreign_start)
			abort();
		return foreign_start(output);
	}
	return as_real_plugin_start(output);
}

void obs_output_actual_start_entry_frame_baseline(obs_output_t *output)
{
	if (own(output))
		as_real_frame_baseline(output);
}

long obs_output_actual_start_entry_restart_refs(obs_output_t *output)
{
	return own(output) ? as_real_restart_refs(output) : 0;
}

void obs_output_actual_start_entry_drop_restart_ref(obs_output_t *output)
{
	if (own(output))
		as_real_drop_restart_ref(output);
}

bool obs_output_actual_start_entry_has_caption_track(const obs_output_t *output, size_t idx)
{
	return own(output) && as_real_has_caption_track(output, idx);
}

void obs_output_actual_start_entry_reset_caption_track(obs_output_t *output, size_t idx)
{
	if (own(output))
		as_real_reset_caption_track(output, idx);
}

void obs_output_actual_start_entry_reset_lock(void)
{
	oracle_output_actual_start_reset_lock();
}

void obs_output_actual_start_entry_reset_unlock(void)
{
	oracle_output_actual_start_reset_unlock();
}
bool obs_output_actual_start_entry_starting(const obs_output_t *output)
{
	return own(output) && as_real_starting(output);
}

bool obs_output_actual_start_entry_delay_active(const obs_output_t *output)
{
	return own(output) && as_real_delay_active(output);
}

void obs_output_actual_start_entry_warn_already_starting(const obs_output_t *output)
{
	if (own(output))
		as_real_warn_already_starting(output);
}

/* The original, with the C gate of oracle/output_start.c. */
bool oracle_obs_output_start_drop_restart_ref(long delay_restart_refs);
bool oracle_obs_output_actual_start(obs_output_t *output);
bool oracle_obs_output_actual_start_checked(obs_output_t *output);
#define obs_output_actual_start oracle_obs_output_actual_start
#define obs_output_actual_start_checked oracle_obs_output_actual_start_checked
#define obs_output_start_drop_restart_ref oracle_obs_output_start_drop_restart_ref
#include "libobs/obs-output-actual-start.c.h"
#undef obs_output_start_drop_restart_ref
#undef obs_output_actual_start_checked
#undef obs_output_actual_start

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_wait;
	bool keep_stop_code;
	bool keep_last_error;
	bool no_starting;
	bool starting_after_plugin;
	bool start_without_data;
	bool baseline_always;
	bool failed_keeps_starting;
	bool no_ref_drop;
	bool ref_drop_on_success;
	bool skip_last_track;
	bool captions_before_plugin;
	bool keep_caption_timestamp;
};

static AS_TLS const struct mutant_shape *current_shape;

static void mutant_captions(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;
	size_t slots = m->skip_last_track ? MAX_OUTPUT_VIDEO_ENCODERS - 1 : MAX_OUTPUT_VIDEO_ENCODERS;
	for (size_t i = 0; i < slots; i++) {
		struct caption_track_data *ctrack = output->caption_tracks[i];
		if (!ctrack)
			continue;
		pthread_mutex_lock(&ctrack->caption_mutex);
		if (!m->keep_caption_timestamp)
			ctrack->caption_timestamp = 0;
		deque_free(&ctrack->caption_data);
		deque_init(&ctrack->caption_data);
		pthread_mutex_unlock(&ctrack->caption_mutex);
	}
}

static bool mutant_actual_start(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;
	bool success = false;

	if (!m->no_wait)
		os_event_wait(output->stopping_event);
	if (!m->keep_stop_code)
		output->stop_code = 0;
	if (!m->keep_last_error && output->last_error_message) {
		bfree(output->last_error_message);
		output->last_error_message = NULL;
	}

	if (m->captions_before_plugin)
		mutant_captions(output);

	obs_video_reset_lock();
	if (!m->no_starting && !m->starting_after_plugin)
		os_atomic_set_bool(&output->starting, true);
	obs_video_reset_unlock();

	if (m->start_without_data || output->context.data)
		success = output->info.start(output->context.data);

	obs_video_reset_lock();
	if (!m->no_starting && m->starting_after_plugin)
		os_atomic_set_bool(&output->starting, true);
	if (success || m->baseline_always)
		obs_video_stats_frame_counts(&obs->video.stats, &output->starting_drawn_count,
					     &output->starting_lagged_count);
	if (!success && !m->failed_keeps_starting)
		os_atomic_set_bool(&output->starting, false);
	obs_video_reset_unlock();

	if (!m->no_ref_drop && (!m->ref_drop_on_success || success) &&
	    oracle_obs_output_start_drop_restart_ref(os_atomic_load_long(&output->delay_restart_refs)))
		os_atomic_dec_long(&output->delay_restart_refs);

	if (!m->captions_before_plugin)
		mutant_captions(output);

	return success;
}

#undef obs_video_reset_unlock
#undef obs_video_reset_lock

#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
#undef obs_video_stats_frame_counts
#undef os_event_wait
#define os_event_wait oracle_os_event_wait

#define AS_MUTANTS 13

static const struct mutant_shape shapes[AS_MUTANTS] = {
	{.no_wait = true},
	{.keep_stop_code = true},
	{.keep_last_error = true},
	{.no_starting = true},
	{.starting_after_plugin = true},
	{.start_without_data = true},
	{.baseline_always = true},
	{.failed_keeps_starting = true},
	{.no_ref_drop = true},
	{.ref_drop_on_success = true},
	{.skip_last_track = true},
	{.captions_before_plugin = true},
	{.keep_caption_timestamp = true},
};

typedef bool (*start_fn)(obs_output_t *output);

static void run(struct as_log *log, start_fn fn, const struct as_script *s)
{
	struct as_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->log = log;
	state->success = s->success != 0;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.data = s->data ? (void *)state : NULL;
	output->context.name = "as-out";
	os_atomic_set_bool(&output->starting, (s->spare & 1) != 0);
	os_atomic_set_bool(&output->delay_active, (s->spare & 2) != 0);
	output->info.start = as_plugin_start;
	output->stop_code = s->stop_code;
	output->last_error_message = s->last_error ? bstrdup("old error") : NULL;
	output->starting_drawn_count = 3;
	output->starting_lagged_count = 1;
	os_atomic_set_long(&output->delay_restart_refs, s->restart_refs);
	if (os_event_init(&output->stopping_event, OS_EVENT_TYPE_MANUAL) != 0)
		abort();
	os_event_signal(output->stopping_event);

	static const uint8_t queued[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (!(s->tracks & (1u << i)))
			continue;
		struct caption_track_data *track = bzalloc(sizeof(*track));
		if (pthread_mutex_init(&track->caption_mutex, NULL) != 0)
			abort();
		track->caption_timestamp = 3.5;
		track->last_caption_timestamp = 2.25;
		deque_push_back(&track->caption_data, queued, sizeof(queued));
		output->caption_tracks[i] = track;
	}

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(as_log_handler, NULL);
	as_maybe_clobber_handler();
	bool result = fn(output);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_RESULT, result, output->stop_code);
	record(OP_STATE, starting_now(output) + (output->last_error_message ? 2 : 0),
	       os_atomic_load_long(&output->delay_restart_refs));
	record(OP_BASELINE, output->starting_drawn_count, output->starting_lagged_count);
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		struct caption_track_data *track = output->caption_tracks[i];
		if (!track)
			continue;
		bool free_now = pthread_mutex_trylock(&track->caption_mutex) == 0;
		if (free_now)
			pthread_mutex_unlock(&track->caption_mutex);
		record(OP_TRACK, (int64_t)i * 1000 + (int64_t)(track->caption_timestamp * 100) + (free_now ? 500 : 0),
		       (int64_t)track->caption_data.size * 1000 + (int64_t)(track->last_caption_timestamp * 100));
		deque_free(&track->caption_data);
		pthread_mutex_destroy(&track->caption_mutex);
		bfree(track);
	}

	current_run = NULL;
	bfree(output->last_error_message);
	os_event_destroy(output->stopping_event);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct as_log *x, const struct as_log *y)
{
	unsigned min_count = x->count < y->count ? x->count : y->count;
	if (min_count > AS_LOG_MAX)
		min_count = AS_LOG_MAX;
	for (unsigned i = 0; i < min_count; i++) {
		const struct as_entry *a = &x->entries[i];
		const struct as_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b) {
			as_first_diff_expected_op = a->op;
			as_first_diff_actual_op = b->op;
			return false;
		}
	}
	if (x->count != y->count) {
		unsigned i = min_count;
		if (i < AS_LOG_MAX) {
			if (x->count > y->count)
				as_first_diff_expected_op = x->entries[i].op;
			else
				as_first_diff_actual_op = y->entries[i].op;
		}
		return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(start_fn expected, start_fn actual, const struct as_script *s)
{
	struct as_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	as_first_diff_expected_op = 0;
	as_first_diff_actual_op = 0;
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > AS_LOG_MAX || logs[1].count > AS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_actual_start_probe(start_fn actual, const struct as_script *script);
unsigned oracle_output_actual_start_checked_probe(start_fn actual, const struct as_script *script);
unsigned oracle_output_actual_start_mutants(void);
unsigned oracle_output_actual_start_mutant_probe(unsigned index, const struct as_script *script);
size_t oracle_output_actual_start_script_size(void);
unsigned oracle_output_actual_start_slots(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_actual_start_script_size(void)
{
	return sizeof(struct as_script);
}

/* MAX_OUTPUT_VIDEO_ENCODERS, so the Rust grid covers every slot. */
unsigned oracle_output_actual_start_slots(void)
{
	return MAX_OUTPUT_VIDEO_ENCODERS;
}

/* The original against the Rust shim. */
unsigned oracle_output_actual_start_probe(start_fn actual, const struct as_script *script)
{
	return compare(oracle_obs_output_actual_start, actual, script);
}

/* The original checked start against the Rust shim. */
unsigned oracle_output_actual_start_checked_probe(start_fn actual, const struct as_script *script)
{
	return compare(oracle_obs_output_actual_start_checked, actual, script);
}

unsigned oracle_output_actual_start_mutants(void)
{
	return AS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_actual_start_mutant_probe(unsigned index, const struct as_script *script)
{
	if (index >= AS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_actual_start, mutant_actual_start, script);
	current_shape = NULL;
	return result;
}

/* RED diagnostic for #8103: first differing operation and OP_LOG value. */
unsigned oracle_output_actual_start_first_diff_expected_op(void);
unsigned oracle_output_actual_start_first_diff_expected_op(void)
{
	return as_first_diff_expected_op;
}

unsigned oracle_output_actual_start_first_diff_actual_op(void);
unsigned oracle_output_actual_start_first_diff_actual_op(void)
{
	return as_first_diff_actual_op;
}

unsigned oracle_output_actual_start_op_log(void);
unsigned oracle_output_actual_start_op_log(void)
{
	return OP_LOG;
}

void oracle_output_actual_start_clobber_next_handler(void);
void oracle_output_actual_start_clobber_next_handler(void)
{
	as_clobber_next_handler = true;
}
