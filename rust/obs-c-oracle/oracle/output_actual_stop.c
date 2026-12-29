/* Tier 3 (#6256): the unchanged obs_output_actual_stop() of
 * libobs/obs-output-actual-stop.c.h, renamed oracle_*, against the Rust
 * shim.
 *
 * Both run on the same real-layout output with a real stopping event and
 * reconnect stop event: forced or not, a stop in progress or not,
 * reconnecting with or without its thread, active, data active, a delay
 * active or capturing, a packet delivered or not, with or without plugin
 * data, any flags, "starting", caption tracks (each with queued captions)
 * in any of the video slots and a keyframe group tracking, and a plugin
 * stop that may deactivate the output, end its data, signal the stopping
 * event or leave a stop code. The shim reaches it through the production
 * adapter (libobs/obs-output-actual-stop-fields.c.h, compiled here under its
 * own names, the one definition of each step in the oracle library).
 * active(), reconnecting(), stopping(), delay_active(), delay_capturing()
 * and data_active() are obs-output.c.h's, copied. The original's plan and
 * encoded test are the C oracle_obs_output_stop_* of oracle/output_stop.c,
 * so the whole original is C.
 *
 * Recording stand-ins shared by both: obs_output_pause(),
 * obs_output_reconnect_thread_wait_current(),
 * obs_output_end_data_capture(), the plugin's stop (with its timestamp and
 * plugin data), signal_stop(), and each caption mutex lock and unlock (with
 * the slot): each records the output's state as it sees it. After the call
 * the log gets the state, each track's queue and the keyframe count.
 * Planted mutants of the original run through the same probe. No
 * intentional differences.
 *
 * The one-stop-at-a-time guard (#6491): a script may start with a stop
 * already running (stop_state running), and the plugin's stop may stop the
 * output again from inside it, forced or not, as another thread's stop that
 * comes in while this one runs. The log's state has both guard bits. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define AT_TLS __declspec(thread)
#else
#define AT_TLS _Thread_local
#endif

#define AT_LOG_MAX 64

enum at_op {
	OP_PAUSE = 1,
	OP_JOIN,
	OP_END_CAPTURE,
	OP_PLUGIN_STOP,
	OP_SIGNAL_STOP,
	OP_LOCK,
	OP_UNLOCK,
	OP_STATE,
	OP_TRACK,
	OP_WAIT,
	OP_WAIT_RECONNECT,
};

/* The plugin's stop, as the script asks: bits of plugin_does. */
#define DOES_DEACTIVATE (1u << 0)
#define DOES_END_DATA (1u << 1)
#define DOES_SIGNAL_STOPPING (1u << 2)
#define DOES_SET_CODE (1u << 3)
/* On its first call: the output is force-stopped, or stopped, again (#6491). */
#define DOES_NESTED_FORCE (1u << 4)
#define DOES_NESTED_STOP (1u << 5)

/* The call as the Rust test passes it. */
struct at_script {
	uint8_t force;
	uint8_t in_progress;
	uint8_t reconnecting;
	uint8_t reconnect_thread;
	uint8_t active;
	uint8_t data_active;
	uint8_t delay_active;
	uint8_t delay_capturing;
	uint8_t delivered_packet;
	uint8_t data;
	uint8_t starting;
	uint8_t plugin_does;
	/* A stop is already running (#6491). */
	uint8_t busy;
	/* #8296: bit 0 a video encoder, bit 1 an audio encoder (each in the
	 * last slot), bit 2 the interleaver got audio. */
	uint8_t encoders;
	/* Bit i: video slot i has a caption track; bit i + 16: it has nothing
	 * queued (only its tail). */
	uint32_t tracks;
	uint32_t flags;
	int32_t stop_code;
	uint32_t keyframes;
	uint64_t ts;
};

struct at_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct at_log {
	unsigned count;
	struct at_entry entries[AT_LOG_MAX];
};

typedef void (*stop_fn)(obs_output_t *output, bool force, uint64_t ts);

struct at_run {
	struct at_log *log;
	const struct at_script *script;
	struct obs_output *output;
	/* The stop under test, for the plugin's nested stop. */
	stop_fn stop;
	bool nested;
};

static AT_TLS struct at_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct at_log *log = current_run->log;
	if (log->count < AT_LOG_MAX) {
		struct at_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

/* The output's state as a stand-in sees it: the stop code, then the flags
 * as bits, then the keyframe count. */
static int64_t state_of(struct obs_output *output)
{
	int64_t bits = (int64_t)os_atomic_load_bool(&output->starting) |
		       (int64_t)os_atomic_load_bool(&output->active) << 1 |
		       (int64_t)os_atomic_load_bool(&output->data_active) << 2 |
		       (int64_t)os_atomic_load_bool(&output->delay_active) << 3 |
		       (int64_t)os_atomic_load_bool(&output->delay_capturing) << 4 |
		       (int64_t)os_atomic_load_bool(&output->reconnecting) << 5 |
		       (int64_t)(os_event_try(output->stopping_event) == 0) << 6 |
		       (int64_t)(os_event_try(output->reconnect_stop_event) == 0) << 7 |
		       (int64_t)((os_atomic_load_long(&output->stop_state) & OBS_OUTPUT_STOP_RUNNING) != 0) << 8 |
		       (int64_t)((os_atomic_load_long(&output->stop_state) & OBS_OUTPUT_STOP_FORCED_PENDING) != 0) << 9;
	uint64_t code = (uint32_t)output->stop_code;
	uint64_t frames = (uint16_t)output->keyframe_group_tracking.num;
	return (int64_t)((code << 32) | ((uint64_t)bits << 16) | frames);
}

/* The unity-local helpers of obs-output.c.h, copied. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->reconnecting);
}

static inline bool stopping(const struct obs_output *output)
{
	return os_event_try(output->stopping_event) == EAGAIN;
}

static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

static inline bool delay_capturing(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_capturing);
}

static inline bool data_active(struct obs_output *output)
{
	return os_atomic_load_bool(&output->data_active);
}

/* signal_stop(), recorded for both sides. */
static inline void signal_stop(struct obs_output *output)
{
	record(OP_SIGNAL_STOP, output == current_run->output, state_of(output));
}

/* join_end_data_capture_thread() (#7577), recorded for both sides: no
 * end-capture thread runs here, so it only marks where the join ran. */
static inline void join_end_data_capture_thread(struct obs_output *output)
{
	record(OP_JOIN, 1, state_of(output));
}

/* obs_output_pause(), recorded for both sides. */
static bool at_pause(obs_output_t *output, bool pause)
{
	record(OP_PAUSE, (int64_t)pause | (int64_t)(output == current_run->output) << 1, state_of(output));
	return true;
}

/* obs_output_end_data_capture(), recorded for both sides; it ends the data,
 * so a later read shows where it ran. */
static void at_end_data_capture(obs_output_t *output)
{
	record(OP_END_CAPTURE, output == current_run->output, state_of(output));
	os_atomic_set_bool(&output->data_active, false);
}

/* The plugin's stop, recorded for both sides; it does what the script
 * asks. */
static void at_plugin_stop(void *data, uint64_t ts)
{
	struct obs_output *output = current_run->output;
	unsigned does = current_run->script->plugin_does;
	/* Only ever called with the run's plugin data. */
	if (data != current_run)
		abort();
	record(OP_PLUGIN_STOP, (int64_t)ts, state_of(output));
	if (does & DOES_DEACTIVATE)
		os_atomic_set_bool(&output->active, false);
	if (does & DOES_END_DATA)
		os_atomic_set_bool(&output->data_active, false);
	if (does & DOES_SIGNAL_STOPPING)
		os_event_signal(output->stopping_event);
	if (does & DOES_SET_CODE)
		output->stop_code = OBS_OUTPUT_DISCONNECTED;
	if ((does & (DOES_NESTED_FORCE | DOES_NESTED_STOP)) && !current_run->nested) {
		current_run->nested = true;
		current_run->stop(output, (does & DOES_NESTED_FORCE) != 0, 0x77);
		record(OP_PLUGIN_STOP, -1, state_of(output));
	}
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

/* The wait for the reconnect thread and the caption mutexes, recorded for
 * both sides. */
static void at_wait_reconnect(obs_output_t *output)
{
	record(OP_WAIT_RECONNECT, output == current_run->output, state_of(current_run->output));
}

static int at_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, track_slot(mutex), state_of(current_run->output));
	return pthread_mutex_lock(mutex);
}

static int at_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, track_slot(mutex), 0);
	return pthread_mutex_unlock(mutex);
}

/* os_sleep_ms() in obs_output_shutdown_stop()'s wait for a running stop
 * (#7577), recorded for both sides. No other thread runs here: the running
 * stop the script set up ends while it waits, leaving the state clear. */
static void at_wait(uint32_t ms)
{
	record(OP_WAIT, ms, state_of(current_run->output));
	os_atomic_set_long(&current_run->output->stop_state, 0);
}

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name outside the copies. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define obs_output_reconnect_thread_wait_current at_wait_reconnect
#define pthread_mutex_lock(mutex) at_lock(mutex)
#define pthread_mutex_unlock(mutex) at_unlock(mutex)
#define obs_output_pause(output, pause) at_pause(output, pause)
#define obs_output_end_data_capture(output) at_end_data_capture(output)
#define os_sleep_ms(ms) at_wait(ms)

/* The production adapter, renamed at_real_*: the real names below run it
 * for this oracle's output. */
#define obs_output_actual_stop_entry_stopping at_real_stopping
#define obs_output_actual_stop_entry_unpause at_real_unpause
#define obs_output_actual_stop_entry_reset_stopping at_real_reset_stopping
#define obs_output_actual_stop_entry_reconnecting at_real_reconnecting
#define obs_output_actual_stop_entry_delay_active at_real_delay_active
#define obs_output_actual_stop_entry_signal_reconnect_stop at_real_signal_reconnect_stop
#define obs_output_actual_stop_entry_active at_real_active
#define obs_output_actual_stop_entry_data_active at_real_data_active
#define obs_output_actual_stop_entry_delay_capturing at_real_delay_capturing
#define obs_output_actual_stop_entry_delivered_packet at_real_delivered_packet
#define obs_output_actual_stop_entry_waits_for_video at_real_waits_for_video
#define obs_output_actual_stop_entry_flags at_real_flags
#define obs_output_actual_stop_entry_has_data at_real_has_data
#define obs_output_actual_stop_entry_clear_delay_active at_real_clear_delay_active
#define obs_output_actual_stop_entry_clear_delay_capturing at_real_clear_delay_capturing
#define obs_output_actual_stop_entry_set_stop_success at_real_set_stop_success
#define obs_output_actual_stop_entry_end_data_capture at_real_end_data_capture
#define obs_output_actual_stop_entry_signal_stopping at_real_signal_stopping
#define obs_output_actual_stop_entry_plugin_stop at_real_plugin_stop
#define obs_output_actual_stop_entry_signal_stop at_real_signal_stop
#define obs_output_actual_stop_entry_clear_starting at_real_clear_starting
#define obs_output_actual_stop_entry_has_caption_track at_real_has_caption_track
#define obs_output_actual_stop_entry_free_captions at_real_free_captions
#define obs_output_actual_stop_entry_clear_keyframe_tracking at_real_clear_keyframe_tracking
#define obs_output_actual_stop_entry_join_end_data_capture at_real_join_end_data_capture
#include "libobs/obs-output-actual-stop-fields.c.h"
#undef obs_output_actual_stop_entry_join_end_data_capture
#undef obs_output_actual_stop_entry_clear_keyframe_tracking
#undef obs_output_actual_stop_entry_free_captions
#undef obs_output_actual_stop_entry_has_caption_track
#undef obs_output_actual_stop_entry_clear_starting
#undef obs_output_actual_stop_entry_signal_stop
#undef obs_output_actual_stop_entry_plugin_stop
#undef obs_output_actual_stop_entry_signal_stopping
#undef obs_output_actual_stop_entry_end_data_capture
#undef obs_output_actual_stop_entry_set_stop_success
#undef obs_output_actual_stop_entry_clear_delay_capturing
#undef obs_output_actual_stop_entry_clear_delay_active
#undef obs_output_actual_stop_entry_has_data
#undef obs_output_actual_stop_entry_flags
#undef obs_output_actual_stop_entry_waits_for_video
#undef obs_output_actual_stop_entry_delivered_packet
#undef obs_output_actual_stop_entry_delay_capturing
#undef obs_output_actual_stop_entry_data_active
#undef obs_output_actual_stop_entry_active
#undef obs_output_actual_stop_entry_signal_reconnect_stop
#undef obs_output_actual_stop_entry_delay_active
#undef obs_output_actual_stop_entry_reconnecting
#undef obs_output_actual_stop_entry_reset_stopping
#undef obs_output_actual_stop_entry_unpause
#undef obs_output_actual_stop_entry_stopping

/* The adapter under its real names, the one definition in the test binary.
 * The delay parity (tests/output/delay_parity.rs) also calls
 * obs_output_actual_stop(), from the original delay and from the Rust delay
 * shim, on test outputs of its own layout: an output that is not this
 * oracle's run is one of those, and its whole stop is the delay parity's
 * recording stand-in, which it registers here. Such an output reads as not
 * stopping, not reconnecting, with plugin data and a delay active and
 * capturing, so the plan ends the delay first exactly when the stop is
 * forced and then always runs the plugin's stop: the delay end marks the
 * stop forced, and the plugin's stop hands the stand-in the output, that
 * mark and the timestamp. Nothing of the output is touched. */
typedef void (*foreign_stop_fn)(void *output, bool force, uint64_t ts);
static foreign_stop_fn foreign_stop;
static AT_TLS bool foreign_forced;

void oracle_output_actual_stop_set_foreign(foreign_stop_fn stop);
void oracle_output_actual_stop_set_foreign(foreign_stop_fn stop)
{
	foreign_stop = stop;
}

bool obs_output_actual_stop_entry_stopping(const obs_output_t *output);
void obs_output_actual_stop_entry_unpause(obs_output_t *output);
void obs_output_actual_stop_entry_reset_stopping(obs_output_t *output);
bool obs_output_actual_stop_entry_reconnecting(const obs_output_t *output);
bool obs_output_actual_stop_entry_delay_active(const obs_output_t *output);
void obs_output_actual_stop_entry_signal_reconnect_stop(obs_output_t *output);
bool obs_output_actual_stop_entry_active(const obs_output_t *output);
bool obs_output_actual_stop_entry_data_active(obs_output_t *output);
bool obs_output_actual_stop_entry_delay_capturing(const obs_output_t *output);
bool obs_output_actual_stop_entry_delivered_packet(obs_output_t *output);
bool obs_output_actual_stop_entry_waits_for_video(obs_output_t *output);
uint32_t obs_output_actual_stop_entry_flags(const obs_output_t *output);
bool obs_output_actual_stop_entry_has_data(const obs_output_t *output);
void obs_output_actual_stop_entry_clear_delay_active(obs_output_t *output);
void obs_output_actual_stop_entry_clear_delay_capturing(obs_output_t *output);
void obs_output_actual_stop_entry_set_stop_success(obs_output_t *output);
void obs_output_actual_stop_entry_end_data_capture(obs_output_t *output);
void obs_output_actual_stop_entry_signal_stopping(obs_output_t *output);
void obs_output_actual_stop_entry_plugin_stop(obs_output_t *output, uint64_t ts);
void obs_output_actual_stop_entry_signal_stop(obs_output_t *output);
void obs_output_actual_stop_entry_clear_starting(obs_output_t *output);
bool obs_output_actual_stop_entry_has_caption_track(const obs_output_t *output, size_t idx);
void obs_output_actual_stop_entry_free_captions(obs_output_t *output, size_t idx);
void obs_output_actual_stop_entry_clear_keyframe_tracking(obs_output_t *output);
void obs_output_actual_stop_entry_join_end_data_capture(obs_output_t *output);

static bool own(const obs_output_t *output)
{
	return current_run && output == current_run->output;
}

/* The thread owner's fields (#7705): this oracle's output has its real ones,
 * with no state, so the guard is the C word stop_state. Every other output of
 * the parity tests gets a set of its own per call: the delay parity's has
 * another layout and runs every stop once, and the create and destroy
 * parities have no stop and no thread. */
#define obs_output_threads_fields(output, fields) at_real_threads_fields(output, fields)
#include "libobs/obs-output-threads-fields.c.h"
#undef obs_output_threads_fields

void obs_output_threads_fields(obs_output_t *output, struct obs_output_threads_fields *fields);
void obs_output_threads_fields(obs_output_t *output, struct obs_output_threads_fields *fields)
{
	static AT_TLS struct {
		void *state;
		volatile long stop_state;
		volatile long threads_running;
		volatile bool thread_active;
		pthread_t reconnect_thread;
	} foreign;

	if (own(output)) {
		at_real_threads_fields(output, fields);
		return;
	}
	memset((void *)&foreign, 0, sizeof(foreign));
	fields->state = &foreign.state;
	fields->stop_state = &foreign.stop_state;
	fields->threads_running = &foreign.threads_running;
	fields->thread_active = &foreign.thread_active;
	fields->reconnect_thread = &foreign.reconnect_thread;
}

bool obs_output_actual_stop_entry_stopping(const obs_output_t *output)
{
	if (!own(output)) {
		foreign_forced = false;
		return false;
	}
	return at_real_stopping(output);
}

void obs_output_actual_stop_entry_unpause(obs_output_t *output)
{
	if (own(output))
		at_real_unpause(output);
}

void obs_output_actual_stop_entry_reset_stopping(obs_output_t *output)
{
	if (own(output))
		at_real_reset_stopping(output);
}

bool obs_output_actual_stop_entry_reconnecting(const obs_output_t *output)
{
	return own(output) && at_real_reconnecting(output);
}

bool obs_output_actual_stop_entry_delay_active(const obs_output_t *output)
{
	return !own(output) || at_real_delay_active(output);
}

void obs_output_actual_stop_entry_signal_reconnect_stop(obs_output_t *output)
{
	if (own(output))
		at_real_signal_reconnect_stop(output);
}

bool obs_output_actual_stop_entry_active(const obs_output_t *output)
{
	return own(output) && at_real_active(output);
}

bool obs_output_actual_stop_entry_data_active(obs_output_t *output)
{
	return own(output) && at_real_data_active(output);
}

bool obs_output_actual_stop_entry_delay_capturing(const obs_output_t *output)
{
	return !own(output) || at_real_delay_capturing(output);
}

bool obs_output_actual_stop_entry_delivered_packet(obs_output_t *output)
{
	return own(output) && at_real_delivered_packet(output);
}

bool obs_output_actual_stop_entry_waits_for_video(obs_output_t *output)
{
	return own(output) && at_real_waits_for_video(output);
}

uint32_t obs_output_actual_stop_entry_flags(const obs_output_t *output)
{
	return own(output) ? at_real_flags(output) : 0;
}

bool obs_output_actual_stop_entry_has_data(const obs_output_t *output)
{
	return !own(output) || at_real_has_data(output);
}

void obs_output_actual_stop_entry_clear_delay_active(obs_output_t *output)
{
	if (own(output))
		at_real_clear_delay_active(output);
	else
		foreign_forced = true;
}

void obs_output_actual_stop_entry_clear_delay_capturing(obs_output_t *output)
{
	if (own(output))
		at_real_clear_delay_capturing(output);
}

void obs_output_actual_stop_entry_set_stop_success(obs_output_t *output)
{
	if (own(output))
		at_real_set_stop_success(output);
}

void obs_output_actual_stop_entry_end_data_capture(obs_output_t *output)
{
	if (own(output))
		at_real_end_data_capture(output);
}

void obs_output_actual_stop_entry_signal_stopping(obs_output_t *output)
{
	if (own(output))
		at_real_signal_stopping(output);
}

void obs_output_actual_stop_entry_plugin_stop(obs_output_t *output, uint64_t ts)
{
	if (!own(output)) {
		if (!foreign_stop)
			abort();
		foreign_stop(output, foreign_forced, ts);
		return;
	}
	at_real_plugin_stop(output, ts);
}

void obs_output_actual_stop_entry_signal_stop(obs_output_t *output)
{
	if (own(output))
		at_real_signal_stop(output);
}

void obs_output_actual_stop_entry_clear_starting(obs_output_t *output)
{
	if (own(output))
		at_real_clear_starting(output);
}

bool obs_output_actual_stop_entry_has_caption_track(const obs_output_t *output, size_t idx)
{
	return own(output) && at_real_has_caption_track(output, idx);
}

void obs_output_actual_stop_entry_free_captions(obs_output_t *output, size_t idx)
{
	if (own(output))
		at_real_free_captions(output, idx);
}

void obs_output_actual_stop_entry_clear_keyframe_tracking(obs_output_t *output)
{
	if (own(output))
		at_real_clear_keyframe_tracking(output);
}

void obs_output_actual_stop_entry_join_end_data_capture(obs_output_t *output)
{
	if (own(output))
		at_real_join_end_data_capture(output);
}

/* The original, with the C plan and encoded test of oracle/output_stop.c. */
bool oracle_obs_output_stop_encoded(uint32_t flags);
struct obs_output_stop_plan oracle_obs_output_stop_plan(bool stopping, bool force, bool active, bool data_active,
							bool delay_active, bool delay_capturing, bool delivered_packet,
							bool was_reconnecting, bool stop_encoded,
							bool has_context_data);
void oracle_obs_output_actual_stop(obs_output_t *output, bool force, uint64_t ts);
void oracle_obs_output_shutdown_stop(obs_output_t *output);
#define obs_output_actual_stop oracle_obs_output_actual_stop
#define obs_output_shutdown_stop oracle_obs_output_shutdown_stop
#define obs_output_stop_encoded(flags) oracle_obs_output_stop_encoded(flags)
#define obs_output_stop_plan(...) oracle_obs_output_stop_plan(__VA_ARGS__)
#include "libobs/obs-output-actual-stop.c.h"
#undef obs_output_stop_plan
#undef obs_output_stop_encoded
#undef obs_output_shutdown_stop
#undef obs_output_actual_stop

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_refusal;
	bool no_unpause;
	bool no_reset_stopping;
	bool reconnect_ignores_delay;
	bool no_reconnect_signal;
	bool no_reconnect_wait;
	bool no_delay_capture_end;
	bool always_call_stop;
	bool no_second_plan;
	bool no_end_capture;
	bool finish_keeps_code;
	bool no_clear_starting;
	bool clear_starting_first;
	bool no_keyframe_clear;
	bool skip_last_slot;
	/* #6491's guard */
	bool no_guard;
	bool drop_deferred;
	bool deferred_keeps_ts;
	bool deferred_ignores_stopping;
	bool deferred_ignores_active;
	/* #7577: the reset before the reconnect thread's join */
	bool reset_before_reconnect;
	/* #8296 */
	bool never_waits_for_video;
	bool forced_waits_for_video;
};

static AT_TLS const struct mutant_shape *current_shape;

static void finish(const struct mutant_shape *m, obs_output_t *output)
{
	if (!m->finish_keeps_code)
		output->stop_code = OBS_OUTPUT_SUCCESS;
	signal_stop(output);
	os_event_signal(output->stopping_event);
}

static void mutant_stop_once(obs_output_t *output, bool force, uint64_t ts)
{
	const struct mutant_shape *m = current_shape;
	const bool was_stopping = stopping(output);
	bool was_reconnecting = false;
	struct obs_output_stop_plan plan;

	if (was_stopping && !force && !m->no_refusal)
		return;

	if (m->clear_starting_first)
		os_atomic_set_bool(&output->starting, false);

	if (!m->no_unpause)
		obs_output_pause(output, false);

	if (m->reset_before_reconnect && !m->no_reset_stopping && !was_stopping)
		os_event_reset(output->stopping_event);

	was_reconnecting = reconnecting(output) && (m->reconnect_ignores_delay || !delay_active(output));
	if (reconnecting(output)) {
		if (!m->no_reconnect_signal)
			os_event_signal(output->reconnect_stop_event);
		if (!m->no_reconnect_wait)
			obs_output_reconnect_thread_wait_current(output);
	}

	if (!m->reset_before_reconnect && !m->no_reset_stopping && !was_stopping)
		os_event_reset(output->stopping_event);

	/* A mutant past the refusal asks without it. */
	plan = oracle_obs_output_stop_plan(was_stopping && !m->no_refusal, force, active(output), data_active(output),
					   delay_active(output), m->always_call_stop ? true : delay_capturing(output),
					   os_atomic_load_bool(&output->delivered_packet), was_reconnecting,
					   oracle_obs_output_stop_encoded(output->info.flags),
					   output->context.data != NULL);

	if (plan.end_delay) {
		os_atomic_set_bool(&output->delay_active, false);
		os_atomic_set_bool(&output->delay_capturing, false);
		output->stop_code = OBS_OUTPUT_SUCCESS;
		if (!m->no_delay_capture_end)
			obs_output_end_data_capture(output);
		os_event_signal(output->stopping_event);
	}

	if (output->context.data && plan.call_stop) {
		output->info.stop(output->context.data, ts);

		if (!m->no_second_plan)
			plan = oracle_obs_output_stop_plan(stopping(output), true, active(output), data_active(output),
							   delay_active(output), true,
							   os_atomic_load_bool(&output->delivered_packet),
							   was_reconnecting,
							   oracle_obs_output_stop_encoded(output->info.flags), true);

		if (plan.end_capture && !m->no_end_capture &&
		    ((force && !m->forced_waits_for_video) || m->never_waits_for_video ||
		     !obs_output_actual_stop_entry_waits_for_video(output)))
			obs_output_end_data_capture(output);

		if (plan.reconnect_finish)
			finish(m, output);
	} else if (plan.reconnect_finish) {
		finish(m, output);
	}

	if (!m->no_clear_starting && !m->clear_starting_first)
		os_atomic_set_bool(&output->starting, false);

	size_t slots = m->skip_last_slot ? MAX_OUTPUT_VIDEO_ENCODERS - 1 : MAX_OUTPUT_VIDEO_ENCODERS;
	for (size_t i = 0; i < slots; i++) {
		struct caption_track_data *ctrack = output->caption_tracks[i];
		if (!ctrack)
			continue;
		pthread_mutex_lock(&ctrack->caption_mutex);
		while (ctrack->caption_head) {
			ctrack->caption_tail = ctrack->caption_head->next;
			bfree(ctrack->caption_head);
			ctrack->caption_head = ctrack->caption_tail;
		}
		pthread_mutex_unlock(&ctrack->caption_mutex);
	}

	if (!m->no_keyframe_clear)
		da_clear(output->keyframe_group_tracking);
}

static bool mutant_stop_end(obs_output_t *output)
{
	long state = os_atomic_load_long(&output->stop_state);
	for (;;) {
		long next = (state & OBS_OUTPUT_STOP_FORCED_PENDING) ? OBS_OUTPUT_STOP_RUNNING : 0;
		if (os_atomic_compare_exchange_long(&output->stop_state, &state, next))
			return next != 0;
	}
}

static void mutant_actual_stop(obs_output_t *output, bool force, uint64_t ts)
{
	const struct mutant_shape *m = current_shape;

	if (m->no_guard) {
		mutant_stop_once(output, force, ts);
		return;
	}
	if (os_atomic_compare_swap_long(&output->stop_state, 0, OBS_OUTPUT_STOP_RUNNING)) {
		mutant_stop_once(output, force, ts);
	} else {
		if (!force || m->drop_deferred)
			return;
		if (os_atomic_exchange_long(&output->stop_state,
					    OBS_OUTPUT_STOP_RUNNING | OBS_OUTPUT_STOP_FORCED_PENDING) != 0)
			return;
	}

	while (mutant_stop_end(output))
		if (m->deferred_ignores_stopping || stopping(output) || (!m->deferred_ignores_active && active(output)))
			mutant_stop_once(output, true, m->deferred_keeps_ts ? ts : 0);
}

#undef os_sleep_ms
#undef obs_output_end_data_capture
#undef obs_output_pause
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#undef obs_output_reconnect_thread_wait_current
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

#define AT_MUTANTS 23

static const struct mutant_shape shapes[AT_MUTANTS] = {
	{.no_refusal = true},
	{.no_unpause = true},
	{.no_reset_stopping = true},
	{.reconnect_ignores_delay = true},
	{.no_reconnect_signal = true},
	{.no_reconnect_wait = true},
	{.no_delay_capture_end = true},
	{.always_call_stop = true},
	{.no_second_plan = true},
	{.no_end_capture = true},
	{.finish_keeps_code = true},
	{.no_clear_starting = true},
	{.clear_starting_first = true},
	{.no_keyframe_clear = true},
	{.skip_last_slot = true},
	{.no_guard = true},
	{.drop_deferred = true},
	{.deferred_keeps_ts = true},
	{.deferred_ignores_stopping = true},
	{.deferred_ignores_active = true},
	{.reset_before_reconnect = true},
	{.never_waits_for_video = true},
	{.forced_waits_for_video = true},
};

static struct caption_text *new_caption(double duration)
{
	struct caption_text *caption = bzalloc(sizeof(*caption) + 1);
	caption->display_duration = duration;
	return caption;
}

static void run(struct at_log *log, stop_fn stop, const struct at_script *s)
{
	struct at_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->log = log;
	state->script = s;
	state->stop = stop;
	current_run = state;

	struct obs_output *output = state->output;
	output->info.flags = s->flags;
	output->info.stop = at_plugin_stop;
	output->context.data = s->data ? (void *)state : NULL;
	output->stop_code = s->stop_code;
	output->reconnect_thread_active = s->reconnect_thread != 0;
	if (os_event_init(&output->stopping_event, OS_EVENT_TYPE_MANUAL) != 0)
		abort();
	if (os_event_init(&output->reconnect_stop_event, OS_EVENT_TYPE_MANUAL) != 0)
		abort();
	if (!s->in_progress)
		os_event_signal(output->stopping_event);
	os_atomic_set_bool(&output->starting, s->starting != 0);
	os_atomic_set_bool(&output->reconnecting, s->reconnecting != 0);
	os_atomic_set_bool(&output->active, s->active != 0);
	os_atomic_set_bool(&output->data_active, s->data_active != 0);
	os_atomic_set_bool(&output->delay_active, s->delay_active != 0);
	os_atomic_set_bool(&output->delay_capturing, s->delay_capturing != 0);
	os_atomic_set_bool(&output->delivered_packet, s->delivered_packet != 0);
	/* Only looked at, never followed. */
	if (s->encoders & 1u)
		output->video_encoders[MAX_OUTPUT_VIDEO_ENCODERS - 1] = (obs_encoder_t *)state;
	if (s->encoders & 2u)
		output->audio_encoders[MAX_OUTPUT_AUDIO_ENCODERS - 1] = (obs_encoder_t *)state;
	output->received_audio = (s->encoders & 4u) != 0;
	if (pthread_mutex_init(&output->interleaved_mutex, NULL) != 0)
		abort();
	os_atomic_set_long(&output->stop_state, s->busy ? OBS_OUTPUT_STOP_RUNNING : 0);
	for (uint32_t i = 0; i < s->keyframes; i++) {
		struct keyframe_group_data *group = da_push_back_new(output->keyframe_group_tracking);
		group->group_id = i + 1;
	}

	struct caption_track_data *tracks = calloc(MAX_OUTPUT_VIDEO_ENCODERS, sizeof(*tracks));
	if (!tracks)
		abort();
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (!(s->tracks & (1u << i)))
			continue;
		struct caption_track_data *track = &tracks[i];
		if (pthread_mutex_init(&track->caption_mutex, NULL) != 0)
			abort();
		track->caption_tail = new_caption(2.0);
		if (!(s->tracks & (1u << (i + 16)))) {
			track->caption_head = new_caption(1.0);
			track->caption_head->next = track->caption_tail;
		}
		output->caption_tracks[i] = track;
	}

	stop(output, s->force != 0, s->ts);

	record(OP_STATE, (int64_t)output->reconnect_thread_active, state_of(output));
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		struct caption_track_data *track = output->caption_tracks[i];
		if (!track)
			continue;
		int64_t queued = 0;
		for (struct caption_text *c = track->caption_head; c; c = c->next)
			queued++;
		record(OP_TRACK, (int64_t)i, queued * 4 + (track->caption_tail ? 2 : 0));
		/* An empty queue keeps its tail; free whatever is left. */
		if (track->caption_head) {
			while (track->caption_head) {
				struct caption_text *next = track->caption_head->next;
				bfree(track->caption_head);
				track->caption_head = next;
			}
		} else if (track->caption_tail) {
			bfree(track->caption_tail);
		}
		pthread_mutex_destroy(&track->caption_mutex);
	}

	current_run = NULL;
	free(tracks);
	da_free(output->keyframe_group_tracking);
	pthread_mutex_destroy(&output->interleaved_mutex);
	os_event_destroy(output->reconnect_stop_event);
	os_event_destroy(output->stopping_event);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct at_log *x, const struct at_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < AT_LOG_MAX ? x->count : AT_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct at_entry *a = &x->entries[i];
		const struct at_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Leaves out the entries of `op`. */
static void drop(struct at_log *log, unsigned op)
{
	unsigned kept = 0;
	unsigned count = log->count < AT_LOG_MAX ? log->count : AT_LOG_MAX;
	for (unsigned i = 0; i < count; i++)
		if (log->entries[i].op != op)
			log->entries[kept++] = log->entries[i];
	log->count -= count - kept;
}

/* The original against the Rust, whose two waits are the thread owner's
 * (#7705, tests/output/output_threads.rs) and call no stand-in: the wait for
 * the reconnect thread is left out of the original's log. So is the shutdown
 * stop's wait for a running stop, which on this one thread only the original
 * can come out of: the Rust starts where that wait ends, with no stop
 * running. */
static unsigned compare_rust(stop_fn expected, stop_fn actual, const struct at_script *s, bool waits_for_stop)
{
	struct at_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	struct at_script rust = *s;
	if (waits_for_stop)
		rust.busy = 0;
	run(&logs[0], expected, s);
	run(&logs[1], actual, &rust);
	unsigned result = 0;
	if (logs[0].count > AT_LOG_MAX || logs[1].count > AT_LOG_MAX)
		result |= 2;
	drop(&logs[0], OP_WAIT_RECONNECT);
	if (waits_for_stop)
		drop(&logs[0], OP_WAIT);
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(stop_fn expected, stop_fn actual, const struct at_script *s)
{
	struct at_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > AT_LOG_MAX || logs[1].count > AT_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_actual_stop_probe(stop_fn actual, const struct at_script *script);
unsigned oracle_output_actual_stop_mutants(void);
unsigned oracle_output_actual_stop_mutant_probe(unsigned index, const struct at_script *script);
size_t oracle_output_actual_stop_script_size(void);
unsigned oracle_output_actual_stop_slots(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_actual_stop_script_size(void)
{
	return sizeof(struct at_script);
}

unsigned oracle_output_actual_stop_slots(void)
{
	return MAX_OUTPUT_VIDEO_ENCODERS;
}

/* The original against the Rust shim. */
unsigned oracle_output_actual_stop_probe(stop_fn actual, const struct at_script *script)
{
	return compare_rust(oracle_obs_output_actual_stop, actual, script, false);
}

unsigned oracle_output_actual_stop_mutants(void)
{
	return AT_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_output_actual_stop_mutant_probe(unsigned index, const struct at_script *script)
{
	if (index >= AT_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_actual_stop, mutant_actual_stop, script);
	current_shape = NULL;
	return result;
}

/* obs_output_shutdown_stop() (#7577) on the probe's call shape: the script's
 * force and timestamp do not reach it. */
static void oracle_shutdown_as_stop(obs_output_t *output, bool force, uint64_t ts)
{
	(void)force;
	(void)ts;
	oracle_obs_output_shutdown_stop(output);
}

/* The forced stop obs_shutdown() gave before #7577's review: no look under
 * the guard. */
static void unchecked_shutdown_as_stop(obs_output_t *output, bool force, uint64_t ts)
{
	(void)force;
	(void)ts;
	oracle_obs_output_actual_stop(output, true, 0);
}

unsigned oracle_output_shutdown_stop_probe(stop_fn actual, const struct at_script *script);
unsigned oracle_output_shutdown_stop_unchecked_probe(const struct at_script *script);

/* The original against the Rust shim, the actual side wrapped the same way. */
unsigned oracle_output_shutdown_stop_probe(stop_fn actual, const struct at_script *script)
{
	return compare_rust(oracle_shutdown_as_stop, actual, script, true);
}

/* The original against a forced stop that does not look; bit 0 when they
 * differ. */
unsigned oracle_output_shutdown_stop_unchecked_probe(const struct at_script *script)
{
	return compare(oracle_shutdown_as_stop, unchecked_shutdown_as_stop, script);
}
