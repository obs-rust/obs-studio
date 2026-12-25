/* Tier 3 (#6265): the unchanged obs_output_destroy() of
 * libobs/obs-output-destroy.c.h, renamed oracle_*, against the Rust export.
 *
 * Both run on the same real-layout output: NULL or not, valid or not,
 * active or not, waiting to reconnect or not, with or without a service, plugin data, an owned type id
 * and a last error, and each video and audio slot and caption track empty
 * or set. The export reaches it through the production adapter
 * (libobs/obs-output-destroy-fields.c.h, compiled here under its own names,
 * the one definition of each step in the oracle library). active() is
 * obs-output.c.h's, copied. Every call that leaves the unit is a recording
 * stand-in shared by both sides: the list removal, obs_output_actual_stop()
 * (with its force flag and timestamp), the sleep of the wait for a stop
 * still running elsewhere (#6678; it ends that stop: the script's
 * stop_state clears), the event wait, the end-capture
 * join, the plugin's destroy (with where the service points and the list
 * state at that moment), free_packets(), each encoder's output removal and
 * release (with the slot), each caption track's destroy, and every free
 * with the field it is given. The "destroyed" line goes through a
 * recording log handler, with its level and formatted text. After the call
 * the log gets where the service points. Planted mutants of the original
 * run through the same probe. Nothing is really freed: the stand-ins only
 * record, and the probe frees its own allocations. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define OD_TLS __declspec(thread)
#else
#define OD_TLS _Thread_local
#endif

#define OD_LOG_MAX 96

enum od_op {
	OP_LOG = 1,
	OP_REMOVE,
	OP_STOP,
	OP_WAIT,
	OP_JOIN,
	OP_PLUGIN_DESTROY,
	OP_FREE_PACKETS,
	OP_ENCODER_REMOVE,
	OP_ENCODER_RELEASE,
	OP_TRACK_DESTROY,
	OP_DARRAY_FREE,
	OP_RAW_AUDIO,
	OP_EVENT_DESTROY,
	OP_MUTEX_DESTROY,
	OP_CONTEXT_FREE,
	OP_DEQUE_FREE,
	OP_BFREE,
	OP_STATE,
	OP_SLEEP,
};

/* The call as the Rust test passes it. Bit i of a mask is slot i. */
struct od_script {
	uint8_t null;
	uint8_t valid;
	uint8_t active;
	uint8_t service;
	uint8_t data;
	uint8_t owns_id;
	uint8_t error;
	uint8_t reconnecting;
	uint16_t video;
	uint16_t audio;
	uint16_t tracks;
	uint8_t stop_running;
	uint8_t spare;
};

struct od_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct od_log {
	unsigned count;
	struct od_entry entries[OD_LOG_MAX];
};

struct od_run {
	struct od_log *log;
	struct obs_output *output;
	struct obs_service *service;
	struct obs_encoder *encoders[MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS];
	char *id;
	char *error;
	bool listed;
};

static OD_TLS struct od_run *current_run;

/* Distinct stand-ins for the two events: never waited on for real. */
static char od_stopping_event;
static char od_reconnect_event;
static char od_plugin_data;
static char od_track;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct od_log *log = current_run->log;
	if (log->count < OD_LOG_MAX) {
		struct od_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

static int64_t text_hash(const char *text)
{
	uint64_t hash = UINT64_C(1469598103934665603);
	for (; *text; text++) {
		hash ^= (unsigned char)*text;
		hash *= UINT64_C(1099511628211);
	}
	return (int64_t)(hash >> 1);
}

#if defined(__GNUC__) || defined(__clang__)
static void od_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void od_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	if (current_run)
		record(OP_LOG, level, text_hash(text));
}

/* Where a pointer lies in the output, or -1. */
static int64_t offset_of(const void *field)
{
	const char *base = (const char *)current_run->output;
	const char *p = (const char *)field;
	if (p >= base && p < base + sizeof(struct obs_output))
		return (int64_t)(p - base);
	return -1;
}

/* Which encoder: its index in the run, or -1. */
static int64_t encoder_index(const struct obs_encoder *encoder)
{
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS; i++)
		if (current_run->encoders[i] == encoder)
			return (int64_t)i;
	return -1;
}

/* 0: the service points nowhere, 1: at the output, 2: no service. */
static int64_t service_state(void)
{
	if (!current_run->service)
		return 2;
	return current_run->service->output == current_run->output ? 1 : 0;
}

static void od_context_remove(struct obs_context_data *context)
{
	record(OP_REMOVE, offset_of(context), 0);
	current_run->listed = false;
}

static void od_actual_stop(obs_output_t *output, bool force, uint64_t ts)
{
	record(OP_STOP, (output == current_run->output) | (force ? 2 : 0), (int64_t)ts);
}

/* One sleep while a stop of the output runs elsewhere: that stop ends. */
static void od_sleep_ms(uint32_t ms)
{
	record(OP_SLEEP, ms, os_atomic_load_long(&current_run->output->stop_state) != 0);
	os_atomic_set_long(&current_run->output->stop_state, 0);
}

static void od_event_wait(os_event_t *event)
{
	record(OP_WAIT, event == (os_event_t *)&od_stopping_event, 0);
}

static void od_plugin_destroy(void *data)
{
	record(OP_PLUGIN_DESTROY, (data == &od_plugin_data) | (current_run->listed ? 2 : 0), service_state());
}

static void od_free_packets(obs_output_t *output)
{
	record(OP_FREE_PACKETS, output == current_run->output, 0);
}

static void od_encoder_remove_output(obs_encoder_t *encoder, obs_output_t *output)
{
	record(OP_ENCODER_REMOVE, encoder_index(encoder), output == current_run->output);
}

static void od_encoder_release(obs_encoder_t *encoder)
{
	record(OP_ENCODER_RELEASE, encoder_index(encoder), 0);
}

static void od_darray_free(struct darray *da)
{
	record(OP_DARRAY_FREE, offset_of(da), 0);
}

static void od_event_destroy(os_event_t *event)
{
	int64_t which = event == (os_event_t *)&od_stopping_event    ? 1
			: event == (os_event_t *)&od_reconnect_event ? 2
								     : 0;
	record(OP_EVENT_DESTROY, which, 0);
}

static int od_mutex_destroy(pthread_mutex_t *mutex)
{
	record(OP_MUTEX_DESTROY, offset_of(mutex), 0);
	return 0;
}

static void od_context_free(struct obs_context_data *context)
{
	record(OP_CONTEXT_FREE, offset_of(context), 0);
}

static void od_deque_free(struct deque *dq)
{
	record(OP_DEQUE_FREE, offset_of(dq), 0);
}

/* 1: the type id, 2: the last error, 3: the output, 0: anything else. */
static void od_bfree(void *ptr)
{
	int64_t which = ptr && ptr == current_run->id      ? 1
			: ptr && ptr == current_run->error ? 2
			: ptr == current_run->output       ? 3
							   : 0;
	record(OP_BFREE, which, 0);
}

/* The unity-local helpers of obs-output.c.h: active() and reconnecting()
 * copied, the others recorded. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->reconnecting);
}

static inline void join_end_data_capture_thread(struct obs_output *output)
{
	record(OP_JOIN, output == current_run->output, 0);
}

static inline void clear_raw_audio_buffers(obs_output_t *output)
{
	record(OP_RAW_AUDIO, output == current_run->output, 0);
}

static void destroy_caption_track(struct caption_track_data **ctrack_ptr)
{
	record(OP_TRACK_DESTROY, offset_of(ctrack_ptr), *ctrack_ptr == (struct caption_track_data *)&od_track);
}

/* The wait for reconnect threads still running against the output (#7015),
 * which both sides call right after the wait for a stop: no probe starts a
 * reconnect thread, so it returns at once and records nothing (the
 * test_output_reconnect_route cmocka case pins the wait itself). The oracle
 * library's real definition is the reconnect-thread probe's, built over
 * that probe's pthread stand-ins. */
static void od_reconnect_thread_wait_running(obs_output_t *output)
{
	UNUSED_PARAMETER(output);
}

/* The build maps os_event_* (and, for the w32-pthreads targets, pthread_*)
 * to oracle_* on the command line. */
#define obs_output_reconnect_thread_wait_running od_reconnect_thread_wait_running
#undef os_event_wait
#undef os_event_destroy
#undef pthread_mutex_destroy
#define obs_context_data_remove od_context_remove
#define obs_output_actual_stop od_actual_stop
#define os_event_wait od_event_wait
#define os_sleep_ms od_sleep_ms
#define free_packets od_free_packets
#define obs_encoder_remove_output od_encoder_remove_output
#define obs_encoder_release od_encoder_release
#define darray_free od_darray_free
#define os_event_destroy od_event_destroy
#define pthread_mutex_destroy od_mutex_destroy
#define obs_context_data_free od_context_free
#define deque_free od_deque_free
#define bfree od_bfree

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-output-destroy-fields.c.h"

/* The original. */
void oracle_obs_output_destroy(obs_output_t *output);
#define obs_output_destroy oracle_obs_output_destroy
#include "libobs/obs-output-destroy.c.h"
#undef obs_output_destroy

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool null_runs;
	bool log_before_remove;
	bool stop_ignores_valid;
	bool stop_ignores_active;
	bool stop_ignores_reconnecting;
	bool stop_not_forced;
	bool stop_ts_one;
	bool no_stop_done_wait;
	bool stop_done_wait_after_wait;
	bool stop_done_wait_only_after_stop;
	bool no_wait;
	bool no_join;
	bool join_before_wait;
	bool destroy_before_unlink;
	bool destroy_without_data;
	bool release_before_remove;
	bool no_release;
	bool video_skips_last;
	bool audio_skips_slot_zero;
	bool tracks_after_audio;
	bool frees_owned_id_always;
	bool keeps_last_error;
	bool output_before_context;
	bool packets_before_destroy;
	bool remove_before_stop_skipped;
};

static OD_TLS const struct mutant_shape *current_shape;

static void mutant_destroy(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;
	if (!output && !m->null_runs)
		return;
	if (!output) {
		/* NULL runs as far as the list removal of a NULL context. */
		record(OP_REMOVE, -1, 0);
		return;
	}

	if (m->log_before_remove)
		blog(LOG_DEBUG, "output '%s' destroyed", output->context.name);
	if (!m->remove_before_stop_skipped)
		obs_context_data_remove(&output->context);
	if (!m->log_before_remove)
		blog(LOG_DEBUG, "output '%s' destroyed", output->context.name);

	bool running = (!m->stop_ignores_active && active(output)) ||
		       (!m->stop_ignores_reconnecting && reconnecting(output));
	bool should_stop = (m->stop_ignores_valid || output->valid) && running;
	if (should_stop)
		obs_output_actual_stop(output, !m->stop_not_forced, m->stop_ts_one ? 1 : 0);

	bool stop_done_wait = !m->no_stop_done_wait && !m->stop_done_wait_after_wait &&
			      (!m->stop_done_wait_only_after_stop || should_stop);
	if (stop_done_wait)
		while (os_atomic_load_long(&output->stop_state))
			os_sleep_ms(1);

	if (m->join_before_wait) {
		join_end_data_capture_thread(output);
		os_event_wait(output->stopping_event);
	} else {
		if (!m->no_wait)
			os_event_wait(output->stopping_event);
		if (m->stop_done_wait_after_wait)
			while (os_atomic_load_long(&output->stop_state))
				os_sleep_ms(1);
		if (!m->no_join)
			join_end_data_capture_thread(output);
	}

	if (m->packets_before_destroy)
		free_packets(output);

	if (m->destroy_before_unlink) {
		if (output->context.data)
			output->info.destroy(output->context.data);
		if (output->service)
			output->service->output = NULL;
	} else {
		if (output->service)
			output->service->output = NULL;
		if (output->context.data || m->destroy_without_data)
			output->info.destroy(output->context.data);
	}

	if (!m->packets_before_destroy)
		free_packets(output);

	size_t video_count = m->video_skips_last ? MAX_OUTPUT_VIDEO_ENCODERS - 1 : MAX_OUTPUT_VIDEO_ENCODERS;
	for (size_t i = 0; i < video_count; i++) {
		if (output->video_encoders[i]) {
			if (m->release_before_remove) {
				obs_encoder_release(output->video_encoders[i]);
				obs_encoder_remove_output(output->video_encoders[i], output);
			} else {
				obs_encoder_remove_output(output->video_encoders[i], output);
				if (!m->no_release)
					obs_encoder_release(output->video_encoders[i]);
			}
		}
		if (!m->tracks_after_audio && output->caption_tracks[i])
			destroy_caption_track(&output->caption_tracks[i]);
	}

	for (size_t i = m->audio_skips_slot_zero ? 1 : 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (output->audio_encoders[i]) {
			obs_encoder_remove_output(output->audio_encoders[i], output);
			obs_encoder_release(output->audio_encoders[i]);
		}
	}

	if (m->tracks_after_audio)
		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
			if (output->caption_tracks[i])
				destroy_caption_track(&output->caption_tracks[i]);

	da_free(output->keyframe_group_tracking);
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		da_free(output->encoder_packet_times[i]);
	da_free(output->pkt_callbacks);
	clear_raw_audio_buffers(output);

	os_event_destroy(output->stopping_event);
	pthread_mutex_destroy(&output->pause.mutex);
	pthread_mutex_destroy(&output->interleaved_mutex);
	pthread_mutex_destroy(&output->delay_mutex);
	pthread_mutex_destroy(&output->pkt_callbacks_mutex);
	os_event_destroy(output->reconnect_stop_event);
	if (m->output_before_context)
		bfree(output);
	obs_context_data_free(&output->context);
	deque_free(&output->delay_data);
	if (output->owns_info_id || m->frees_owned_id_always)
		bfree((void *)(uintptr_t)output->info.id);
	if (output->last_error_message && !m->keeps_last_error)
		bfree(output->last_error_message);
	if (!m->output_before_context)
		bfree(output);
}

#undef bfree
#undef deque_free
#undef obs_context_data_free
#undef pthread_mutex_destroy
#undef os_event_destroy
#undef darray_free
#undef obs_encoder_release
#undef obs_encoder_remove_output
#undef free_packets
#undef os_sleep_ms
#undef os_event_wait
#undef obs_output_actual_stop
#undef obs_context_data_remove

#define OD_MUTANTS 25

static const struct mutant_shape shapes[OD_MUTANTS] = {
	{.null_runs = true},
	{.log_before_remove = true},
	{.stop_ignores_valid = true},
	{.stop_ignores_active = true},
	{.stop_ignores_reconnecting = true},
	{.stop_not_forced = true},
	{.stop_ts_one = true},
	{.no_stop_done_wait = true},
	{.stop_done_wait_after_wait = true},
	{.stop_done_wait_only_after_stop = true},
	{.no_wait = true},
	{.no_join = true},
	{.join_before_wait = true},
	{.destroy_before_unlink = true},
	{.destroy_without_data = true},
	{.release_before_remove = true},
	{.no_release = true},
	{.video_skips_last = true},
	{.audio_skips_slot_zero = true},
	{.tracks_after_audio = true},
	{.frees_owned_id_always = true},
	{.keeps_last_error = true},
	{.output_before_context = true},
	{.packets_before_destroy = true},
	{.remove_before_stop_skipped = true},
};

typedef void (*destroy_fn)(obs_output_t *output);

static void run(struct od_log *log, destroy_fn fn, const struct od_script *s)
{
	struct od_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		state->encoders[i] = calloc(1, sizeof(struct obs_encoder));
		if (!state->encoders[i])
			abort();
	}
	state->log = log;
	state->listed = true;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	output->valid = s->valid != 0;
	os_atomic_set_bool(&output->active, s->active != 0);
	os_atomic_set_bool(&output->reconnecting, s->reconnecting != 0);
	os_atomic_set_long(&output->stop_state, s->stop_running ? OBS_OUTPUT_STOP_RUNNING : 0);
	output->stopping_event = (os_event_t *)&od_stopping_event;
	output->reconnect_stop_event = (os_event_t *)&od_reconnect_event;
	output->info.destroy = od_plugin_destroy;
	output->context.data = s->data ? &od_plugin_data : NULL;
	if (s->service) {
		state->service = calloc(1, sizeof(struct obs_service));
		if (!state->service)
			abort();
		state->service->output = output;
		output->service = state->service;
	}
	state->id = calloc(1, 8);
	if (!state->id)
		abort();
	output->info.id = state->id;
	output->owns_info_id = s->owns_id != 0;
	if (s->error) {
		state->error = calloc(1, 8);
		if (!state->error)
			abort();
		output->last_error_message = state->error;
	}
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (s->video & (1u << i))
			output->video_encoders[i] = state->encoders[i];
		if (s->tracks & (1u << i))
			output->caption_tracks[i] = (struct caption_track_data *)&od_track;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		if (s->audio & (1u << i))
			output->audio_encoders[i] = state->encoders[MAX_OUTPUT_VIDEO_ENCODERS + i];

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(od_log_handler, NULL);
	fn(s->null ? NULL : output);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_STATE, service_state(), state->listed);

	current_run = NULL;
	free(state->error);
	free(state->id);
	free(state->service);
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS; i++)
		free(state->encoders[i]);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct od_log *x, const struct od_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < OD_LOG_MAX ? x->count : OD_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct od_entry *a = &x->entries[i];
		const struct od_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Leaves out the sleeps of the wait for a running stop. */
static void drop_sleeps(struct od_log *log)
{
	unsigned kept = 0;
	unsigned count = log->count < OD_LOG_MAX ? log->count : OD_LOG_MAX;
	for (unsigned i = 0; i < count; i++)
		if (log->entries[i].op != OP_SLEEP)
			log->entries[kept++] = log->entries[i];
	log->count -= count - kept;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. `rust`: the wait for a
 * running stop is the Rust thread owner's (#7705), which sees no stop of this
 * oracle's output and calls no stand-in. */
static unsigned compare(destroy_fn expected, destroy_fn actual, const struct od_script *s, bool rust)
{
	struct od_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > OD_LOG_MAX || logs[1].count > OD_LOG_MAX)
		result |= 2;
	if (rust)
		drop_sleeps(&logs[0]);
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_destroy_probe(destroy_fn actual, const struct od_script *script);
unsigned oracle_output_destroy_mutants(void);
unsigned oracle_output_destroy_mutant_probe(unsigned index, const struct od_script *script);
size_t oracle_output_destroy_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_destroy_script_size(void)
{
	return sizeof(struct od_script);
}

/* The original against the Rust export `actual`. */
unsigned oracle_output_destroy_probe(destroy_fn actual, const struct od_script *script)
{
	return compare(oracle_obs_output_destroy, actual, script, true);
}

unsigned oracle_output_destroy_mutants(void)
{
	return OD_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_destroy_mutant_probe(unsigned index, const struct od_script *script)
{
	if (index >= OD_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_destroy, mutant_destroy, script, false);
	current_shape = NULL;
	return result;
}
