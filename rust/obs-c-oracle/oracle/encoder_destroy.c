/* Tier 3 (#6271): the unchanged obs_encoder_destroy() of
 * libobs/obs-encoder-destroy.c.h, renamed oracle_*, against the Rust export.
 *
 * Both run on the same real-layout encoder: NULL or not, with or without
 * plugin data, an owned type id, a last error and a frame rate divisor
 * override, listing zero to four outputs, and with a removal that shrinks
 * the list or not (the C re-reads its length each time). The export
 * reaches it through the production adapter
 * (libobs/obs-encoder-destroy-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). Every
 * call that leaves the unit is a recording stand-in shared by both sides:
 * the outputs mutex's lock and unlock, each output's removal (with the
 * output, the encoder, the mutex state and the list's length), the group
 * change (with the encoder and the group), free_audio_buffers(), the
 * plugin's destroy (with the list's length, the group and the core list
 * state at that moment), every darray, mutex and context free with its
 * field, the frame rate divisor free and every bfree. The "destroyed" line
 * goes through a recording log handler, with its level and formatted text.
 * After the call the log gets the mutex, group and list state. Planted
 * mutants of the original run through the same probe. Nothing is really
 * freed: the stand-ins only record, and the probe frees its own
 * allocations. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_outputs_owner.h"
#include "encoder_fps_override.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ED_TLS __declspec(thread)
#else
#define ED_TLS _Thread_local
#endif

#define ED_LOG_MAX 64
#define ED_OUTPUTS_MAX 4

enum ed_op {
	OP_LOG = 1,
	OP_LOCK,
	OP_UNLOCK,
	OP_REMOVE,
	OP_GROUP,
	OP_AUDIO,
	OP_PLUGIN_DESTROY,
	OP_DARRAY_FREE,
	OP_MUTEX_DESTROY,
	OP_CONTEXT_FREE,
	OP_FPS_FREE,
	OP_BFREE,
	OP_STATE,
};

/* The call as the Rust test passes it. */
struct ed_script {
	uint8_t null;
	uint8_t data;
	uint8_t owns_id;
	uint8_t error;
	uint8_t fps;
	uint8_t outputs;
	uint8_t shrink;
	uint8_t grouped;
};

struct ed_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct ed_log {
	unsigned count;
	struct ed_entry entries[ED_LOG_MAX];
};

struct ed_run {
	struct ed_log *log;
	struct obs_encoder *encoder;
	struct obs_output *outputs[ED_OUTPUTS_MAX];
	bool shrink;
	char *id;
	char *error;
	bool locked;
	bool grouped;
	bool listed;
};

static ED_TLS struct ed_run *current_run;

static char ed_plugin_data;
static char ed_group;
static char ed_fps;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct ed_log *log = current_run->log;
	if (log->count < ED_LOG_MAX) {
		struct ed_entry *e = &log->entries[log->count];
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
static void ed_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void ed_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	if (current_run)
		record(OP_LOG, level, text_hash(text));
}

/* Where a pointer lies in the encoder, or -1. */
static int64_t offset_of(const void *field)
{
	const char *base = (const char *)current_run->encoder;
	const char *p = (const char *)field;
	if (p >= base && p < base + sizeof(struct obs_encoder))
		return (int64_t)(p - base);
	return -1;
}

/* Which output: its index in the run, or -1. */
static int64_t output_index(const struct obs_output *output)
{
	for (size_t i = 0; i < ED_OUTPUTS_MAX; i++)
		if (current_run->outputs[i] == output)
			return (int64_t)i;
	return -1;
}

/* Bit 0: locked, bit 1: grouped, bit 2: on the core list. */
static int64_t state_bits(void)
{
	return (current_run->locked ? 1 : 0) | (current_run->grouped ? 2 : 0) | (current_run->listed ? 4 : 0);
}

static int ed_mutex_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, offset_of(mutex), 0);
	current_run->locked = true;
	return 0;
}

static int ed_mutex_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, offset_of(mutex), 0);
	current_run->locked = false;
	return 0;
}

static void ed_remove_encoder(struct obs_output *output, struct obs_encoder *encoder)
{
	struct obs_encoder *enc = current_run->encoder;
	record(OP_REMOVE, output_index(output) | (encoder == enc ? 0x100 : 0),
	       (int64_t)enc->outputs.num | (current_run->locked ? 0x100 : 0));
	if (current_run->shrink && enc->outputs.num > 0)
		enc->outputs.num--;
}

static bool ed_set_group(obs_encoder_t *encoder, obs_encoder_group_t *group)
{
	record(OP_GROUP, encoder == current_run->encoder,
	       group == NULL                               ? 0
	       : group == (obs_encoder_group_t *)&ed_group ? 1
							   : 2);
	if (!group)
		current_run->grouped = false;
	return true;
}

static void ed_plugin_destroy(void *data)
{
	record(OP_PLUGIN_DESTROY, (data == &ed_plugin_data) | (int64_t)current_run->encoder->outputs.num << 1,
	       state_bits());
}

static void ed_darray_free(struct darray *da)
{
	record(OP_DARRAY_FREE, offset_of(da), 0);
}

static int ed_mutex_destroy(pthread_mutex_t *mutex)
{
	record(OP_MUTEX_DESTROY, offset_of(mutex), 0);
	return 0;
}

static void ed_context_free(struct obs_context_data *context)
{
	record(OP_CONTEXT_FREE, offset_of(context), 0);
	current_run->listed = false;
}

static void ed_fps_free(video_t *video)
{
	record(OP_FPS_FREE, video == (video_t *)&ed_fps, 0);
}

/* 1: the type id, 2: the last error, 3: the encoder, 0: anything else. */
static void ed_bfree(void *ptr)
{
	int64_t which = ptr && ptr == current_run->id      ? 1
			: ptr && ptr == current_run->error ? 2
			: ptr == current_run->encoder      ? 3
							   : 0;
	record(OP_BFREE, which, 0);
}

/* The unity-local helper of obs-encoder-audio-buffers-fields.c.h,
 * recorded. */
static inline void free_audio_buffers(struct obs_encoder *encoder)
{
	record(OP_AUDIO, encoder == current_run->encoder, state_bits());
}

/* The build maps pthread_* to oracle_* on the command line for the
 * w32-pthreads targets. */
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef pthread_mutex_destroy
#define pthread_mutex_lock ed_mutex_lock
#define pthread_mutex_unlock ed_mutex_unlock
#define obs_output_remove_encoder_internal ed_remove_encoder
#define obs_encoder_set_group ed_set_group
#define darray_free ed_darray_free
#define pthread_mutex_destroy ed_mutex_destroy
#define obs_context_data_free ed_context_free
#define video_output_free_frame_rate_divisor ed_fps_free
#define bfree ed_bfree

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-destroy-fields.c.h"

/* The original. */
void oracle_obs_encoder_destroy(obs_encoder_t *encoder);
#define obs_encoder_destroy oracle_obs_encoder_destroy
#include "libobs/obs-encoder-destroy.c.h"
#undef obs_encoder_destroy

/* The Rust owner of the output list locks through the same recorder. */
static const struct oracle_encoder_outputs_hooks outputs_hooks = {ed_mutex_lock, ed_mutex_unlock, NULL};

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool null_runs;
	bool log_before_outputs;
	bool no_lock;
	bool unlock_before_free;
	bool skips_last_output;
	bool reads_count_once;
	bool keeps_outputs;
	bool group_before_log;
	bool group_after_destroy;
	bool audio_after_destroy;
	bool destroy_without_data;
	bool context_before_destroy;
	bool keeps_roi;
	bool keeps_last_error_mutex;
	bool frees_owned_id_always;
	bool keeps_last_error;
	bool keeps_fps_override;
	bool encoder_before_context;
};

static ED_TLS const struct mutant_shape *current_shape;

static void mutant_destroy(obs_encoder_t *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (!encoder && !m->null_runs)
		return;
	if (!encoder) {
		/* NULL runs as far as the outputs mutex of a NULL encoder. */
		record(OP_LOCK, -1, 0);
		return;
	}

	if (m->log_before_outputs)
		blog(LOG_DEBUG, "encoder '%s' destroyed", encoder->context.name);
	if (!m->no_lock)
		pthread_mutex_lock(&encoder->outputs_mutex);
	size_t count = encoder->outputs.num;
	if (m->skips_last_output && count > 0)
		count--;
	for (size_t i = 0; i < (m->reads_count_once || m->skips_last_output ? count : encoder->outputs.num); i++) {
		struct obs_output *output = encoder->outputs.array[i];
		obs_output_remove_encoder_internal(output, encoder);
	}
	if (m->unlock_before_free) {
		pthread_mutex_unlock(&encoder->outputs_mutex);
		da_free(encoder->outputs);
	} else {
		if (!m->keeps_outputs)
			da_free(encoder->outputs);
		if (!m->no_lock)
			pthread_mutex_unlock(&encoder->outputs_mutex);
	}

	if (m->group_before_log)
		obs_encoder_set_group(encoder, NULL);
	if (!m->log_before_outputs)
		blog(LOG_DEBUG, "encoder '%s' destroyed", encoder->context.name);
	if (!m->group_before_log && !m->group_after_destroy)
		obs_encoder_set_group(encoder, NULL);

	if (!m->audio_after_destroy)
		free_audio_buffers(encoder);

	if (m->context_before_destroy)
		obs_context_data_free(&encoder->context);
	if (encoder->context.data || m->destroy_without_data)
		encoder->info.destroy(encoder->context.data);
	if (m->group_after_destroy)
		obs_encoder_set_group(encoder, NULL);
	if (m->audio_after_destroy)
		free_audio_buffers(encoder);
	da_free(encoder->callbacks);
	if (!m->keeps_roi)
		da_free(encoder->roi);
	da_free(encoder->encoder_packet_times);
	pthread_mutex_destroy(&encoder->init_mutex);
	pthread_mutex_destroy(&encoder->callbacks_mutex);
	pthread_mutex_destroy(&encoder->outputs_mutex);
	pthread_mutex_destroy(&encoder->pause.mutex);
	pthread_mutex_destroy(&encoder->roi_mutex);
	if (!m->keeps_last_error_mutex)
		pthread_mutex_destroy(&encoder->last_error_mutex);
	if (m->encoder_before_context)
		bfree(encoder);
	if (!m->context_before_destroy)
		obs_context_data_free(&encoder->context);
	if (encoder->owns_info_id || m->frees_owned_id_always)
		bfree((void *)(uintptr_t)encoder->info.id);
	if (encoder->last_error_message && !m->keeps_last_error)
		bfree(encoder->last_error_message);
	if (encoder->fps_override && !m->keeps_fps_override)
		video_output_free_frame_rate_divisor(encoder->fps_override);
	if (!m->encoder_before_context)
		bfree(encoder);
}

#undef bfree
#undef video_output_free_frame_rate_divisor
#undef obs_context_data_free
#undef pthread_mutex_destroy
#undef darray_free
#undef obs_encoder_set_group
#undef obs_output_remove_encoder_internal
#undef pthread_mutex_unlock
#undef pthread_mutex_lock

#define ED_MUTANTS 18

static const struct mutant_shape shapes[ED_MUTANTS] = {
	{.null_runs = true},           {.log_before_outputs = true},     {.no_lock = true},
	{.unlock_before_free = true},  {.skips_last_output = true},      {.reads_count_once = true},
	{.keeps_outputs = true},       {.group_before_log = true},       {.group_after_destroy = true},
	{.audio_after_destroy = true}, {.destroy_without_data = true},   {.context_before_destroy = true},
	{.keeps_roi = true},           {.keeps_last_error_mutex = true}, {.frees_owned_id_always = true},
	{.keeps_last_error = true},    {.keeps_fps_override = true},     {.encoder_before_context = true},
};

typedef void (*destroy_fn)(obs_encoder_t *encoder);

static void run(struct ed_log *log, destroy_fn fn, const struct ed_script *s)
{
	struct ed_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->encoder = calloc(1, sizeof(struct obs_encoder));
	if (!state->encoder)
		abort();
	for (size_t i = 0; i < ED_OUTPUTS_MAX; i++) {
		state->outputs[i] = calloc(1, sizeof(struct obs_output));
		if (!state->outputs[i])
			abort();
	}
	state->log = log;
	state->listed = true;
	state->grouped = s->grouped != 0;
	state->shrink = s->shrink != 0;
	current_run = state;

	struct obs_encoder *encoder = state->encoder;
	encoder->context.name = "enc-%s";
	encoder->info.destroy = ed_plugin_destroy;
	encoder->context.data = s->data ? &ed_plugin_data : NULL;
	if (s->grouped)
		encoder->encoder_group = (obs_encoder_group_t *)&ed_group;
	size_t outputs = s->outputs < ED_OUTPUTS_MAX ? s->outputs : ED_OUTPUTS_MAX;
	struct obs_output **array = calloc(ED_OUTPUTS_MAX, sizeof(*array));
	if (!array)
		abort();
	for (size_t i = 0; i < ED_OUTPUTS_MAX; i++)
		array[i] = state->outputs[i];
	encoder->outputs.array = array;
	encoder->outputs.num = outputs;
	encoder->outputs.capacity = ED_OUTPUTS_MAX;
	state->id = calloc(1, 8);
	if (!state->id)
		abort();
	encoder->info.id = state->id;
	encoder->owns_info_id = s->owns_id != 0;
	if (s->error) {
		state->error = calloc(1, 8);
		if (!state->error)
			abort();
		encoder->last_error_message = state->error;
	}
	if (s->fps)
		encoder->fps_override = (video_t *)&ed_fps;

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(ed_log_handler, NULL);
	oracle_encoder_outputs_set(&outputs_hooks);
	oracle_encoder_fps_override_set_calls(NULL, ed_fps_free);
	fn(s->null ? NULL : encoder);
	oracle_encoder_fps_override_set_calls(NULL, NULL);
	oracle_encoder_outputs_set(NULL);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_STATE, state_bits(), 0);

	current_run = NULL;
	free(array);
	free(state->error);
	free(state->id);
	for (size_t i = 0; i < ED_OUTPUTS_MAX; i++)
		free(state->outputs[i]);
	free(state->encoder);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ed_log *x, const struct ed_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < ED_LOG_MAX ? x->count : ED_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ed_entry *a = &x->entries[i];
		const struct ed_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(destroy_fn expected, destroy_fn actual, const struct ed_script *s)
{
	struct ed_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > ED_LOG_MAX || logs[1].count > ED_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_destroy_probe(destroy_fn actual, const struct ed_script *script);
unsigned oracle_encoder_destroy_mutants(void);
unsigned oracle_encoder_destroy_mutant_probe(unsigned index, const struct ed_script *script);
size_t oracle_encoder_destroy_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_encoder_destroy_script_size(void)
{
	return sizeof(struct ed_script);
}

/* The original against the Rust export `actual`. */
unsigned oracle_encoder_destroy_probe(destroy_fn actual, const struct ed_script *script)
{
	return compare(oracle_obs_encoder_destroy, actual, script);
}

unsigned oracle_encoder_destroy_mutants(void)
{
	return ED_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_destroy_mutant_probe(unsigned index, const struct ed_script *script)
{
	if (index >= ED_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_destroy, mutant_destroy, script);
	current_shape = NULL;
	return result;
}
