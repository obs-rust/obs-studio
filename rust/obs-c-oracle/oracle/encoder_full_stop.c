/* Tier 3 (#6293): the unchanged full_stop() of
 * libobs/obs-encoder-full-stop.c.h, renamed oracle_full_stop(), against the
 * Rust export.
 *
 * Both run on the same real-layout encoder and outputs, through the same
 * recording stand-ins for gpu_encode_available(), the failure flag's atomic
 * store, the mutexes, obs_output_active(), obs_output_force_stop(), each
 * output's packet callback and remove_connection(); the export reaches them through the production adapter
 * (libobs/obs-encoder-full-stop-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library), and frees the
 * callback list through its owner, which locks through the same recorder
 * (oracle/encoder_callbacks.c). Each
 * stand-in call is logged with its arguments and the encoder's output count,
 * callback count and failure flag at that moment; after the call the log gets
 * the encoder's output list, callbacks and flag. Planted mutants of the
 * original run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_callbacks.h"
#include "encoder_outputs_owner.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define FS_TLS __declspec(thread)
#else
#define FS_TLS _Thread_local
#endif

#define FS_LOG_MAX 48
#define FS_OUTPUTS 4

enum fs_op {
	OP_GPU = 1,
	OP_FLAG,
	OP_LOCK,
	OP_UNLOCK,
	OP_ACTIVE,
	OP_FORCE_STOP,
	OP_PACKET,
	OP_REMOVE,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct fs_script {
	uint8_t encoder_null;
	/* gpu_encode_available() answers true. */
	uint8_t gpu;
	/* The encoder's outputs before the call (at most 3), output i first. */
	uint8_t outputs;
	/* Bit i: output i is active. */
	uint8_t active;
	/* What a force stop does besides logging: 0 nothing, 1 the stopped
	 * output leaves the encoder's list, 2 the first one appends output 3
	 * (active). */
	uint8_t change;
	/* The encoder's callbacks before the call. */
	uint8_t callbacks;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 2 its outputs mutex, 3
 * its callbacks mutex, 10 + i output i, 20 + i its interleaved mutex, 30 + i
 * its plugin data, 99 anything else. */
struct fs_entry {
	unsigned op;
	unsigned a;
	int64_t b;
	int64_t state;
};

struct fs_log {
	unsigned count;
	struct fs_entry entries[FS_LOG_MAX];
};

struct fs_run {
	struct fs_log *log;
	struct obs_encoder *encoder;
	struct obs_output *outputs[FS_OUTPUTS];
	char data[FS_OUTPUTS];
	struct obs_output *list[FS_OUTPUTS + 1];
	const struct fs_script *script;
	bool appended;
};

static FS_TLS struct fs_run *current_run;

static unsigned which(const void *ptr)
{
	struct fs_run *run = current_run;

	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	if (ptr == &run->encoder->outputs_mutex)
		return 2;
	if (ptr == &run->encoder->callbacks_mutex)
		return 3;
	for (unsigned i = 0; i < FS_OUTPUTS; i++) {
		if (ptr == run->outputs[i])
			return 10 + i;
		if (ptr == &run->outputs[i]->interleaved_mutex)
			return 20 + i;
		if (ptr == &run->data[i])
			return 30 + i;
	}
	return 99;
}

static int64_t encoder_state(void)
{
	struct obs_encoder *encoder = current_run->encoder;
	return (int64_t)encoder->outputs.num * 1000 + (int64_t)encoder->callbacks.num * 10 +
	       (encoder->gpu_encode_failed ? 1 : 0);
}

static void record(unsigned op, const void *a, int64_t b)
{
	struct fs_log *log = current_run->log;
	if (log->count < FS_LOG_MAX) {
		struct fs_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = b;
		e->state = encoder_state();
	}
	log->count++;
}

/* The stand-ins both sides call. */
int fs_lock(pthread_mutex_t *mutex);
int fs_unlock(pthread_mutex_t *mutex);
bool fs_output_active(const obs_output_t *output);
void fs_force_stop(obs_output_t *output);

static inline bool fs_gpu(const struct obs_encoder *encoder)
{
	record(OP_GPU, encoder, 0);
	return current_run->script->gpu != 0;
}

static inline void fs_set_bool(volatile bool *ptr, bool val)
{
	struct obs_encoder *encoder = current_run->encoder;
	/* the encoder for its own flag, NULL for any other */
	record(OP_FLAG, ptr == &encoder->gpu_encode_failed ? encoder : NULL, val);
	*ptr = val;
}

int fs_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex, 0);
	return 0;
}

int fs_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex, 0);
	return 0;
}

bool fs_output_active(const obs_output_t *output)
{
	unsigned idx = which(output) - 10;
	bool active = idx < FS_OUTPUTS && (idx == 3 || (current_run->script->active >> idx) & 1);
	record(OP_ACTIVE, output, active);
	return active;
}

void fs_force_stop(obs_output_t *output)
{
	struct fs_run *run = current_run;
	struct obs_encoder *encoder = run->encoder;
	record(OP_FORCE_STOP, output, 0);
	if (run->script->change == 1) {
		for (size_t i = 0; i < encoder->outputs.num; i++) {
			if (encoder->outputs.array[i] == output) {
				memmove(&encoder->outputs.array[i], &encoder->outputs.array[i + 1],
					(encoder->outputs.num - i - 1) * sizeof(*encoder->outputs.array));
				encoder->outputs.num--;
				break;
			}
		}
	} else if (run->script->change == 2 && !run->appended) {
		run->appended = true;
		encoder->outputs.array[encoder->outputs.num++] = run->outputs[3];
	}
}

/* Each output's info.encoded_packet. */
static void fs_packet(void *data, struct encoder_packet *packet)
{
	record(OP_PACKET, data, packet ? 1 : 0);
}

static void fs_remove_connection(struct obs_encoder *encoder, bool shutdown)
{
	record(OP_REMOVE, encoder, shutdown);
}

/* The production adapter the Rust export calls, under its real names. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef os_atomic_set_bool
#define pthread_mutex_lock fs_lock
#define pthread_mutex_unlock fs_unlock
#define gpu_encode_available fs_gpu
#define remove_connection fs_remove_connection
#define os_atomic_set_bool fs_set_bool
#define obs_output_active fs_output_active
#define obs_output_force_stop fs_force_stop
#include "libobs/obs-encoder-full-stop-fields.c.h"

/* The original. */
#define full_stop oracle_full_stop
#include "libobs/obs-encoder-full-stop.c.h"
#undef full_stop

/* The Rust owner of the output list locks through the same recorder. */
static const struct oracle_encoder_outputs_hooks outputs_hooks = {fs_lock, fs_unlock, NULL};

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_flag;
	bool flag_after_outputs;
	bool stop_inactive;
	bool break_on_inactive;
	bool packet_before_stop;
	bool packet_unlocked;
	bool gpu_goes_on;
	bool raw_returns;
	bool free_unlocked;
	bool remove_with_shutdown;
	bool remove_before_free;
	bool count_cached;
	bool outputs_unlocked_late;
	bool free_after_outputs;
};

static FS_TLS const struct mutant_shape *current_shape;

static void mutant_free(struct obs_encoder *encoder, const struct mutant_shape *m)
{
	if (m->remove_before_free)
		fs_remove_connection(encoder, m->remove_with_shutdown);
	if (!m->free_unlocked)
		fs_lock(&encoder->callbacks_mutex);
	da_free(encoder->callbacks);
	if (!m->free_unlocked)
		fs_unlock(&encoder->callbacks_mutex);
}

static void mutant_full_stop(struct obs_encoder *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (!encoder)
		return;

	bool gpu_encode = fs_gpu(encoder);
	if (gpu_encode && !m->no_flag && !m->flag_after_outputs)
		fs_set_bool(&encoder->gpu_encode_failed, true);

	bool frees = !gpu_encode || m->gpu_goes_on;
	if (frees && !m->free_after_outputs && !m->raw_returns)
		mutant_free(encoder, m);

	fs_lock(&encoder->outputs_mutex);
	size_t count = encoder->outputs.num;
	for (size_t i = 0; i < (m->count_cached ? count : encoder->outputs.num); i++) {
		struct obs_output *output = encoder->outputs.array[i];
		if (!fs_output_active(output) && !m->stop_inactive) {
			if (m->break_on_inactive)
				break;
			continue;
		}
		if (m->packet_before_stop) {
			fs_lock(&output->interleaved_mutex);
			output->info.encoded_packet(output->context.data, NULL);
			fs_unlock(&output->interleaved_mutex);
			fs_force_stop(output);
			continue;
		}
		fs_force_stop(output);
		if (!m->packet_unlocked)
			fs_lock(&output->interleaved_mutex);
		output->info.encoded_packet(output->context.data, NULL);
		if (!m->packet_unlocked)
			fs_unlock(&output->interleaved_mutex);
	}
	if (!m->outputs_unlocked_late)
		fs_unlock(&encoder->outputs_mutex);

	if (gpu_encode && m->flag_after_outputs)
		fs_set_bool(&encoder->gpu_encode_failed, true);

	if ((gpu_encode && !m->gpu_goes_on) || m->raw_returns) {
		if (m->outputs_unlocked_late)
			fs_unlock(&encoder->outputs_mutex);
		return;
	}

	/* The order before #6381: the callbacks went after the outputs. */
	if (m->free_after_outputs)
		mutant_free(encoder, m);
	if (!m->remove_before_free)
		fs_remove_connection(encoder, m->remove_with_shutdown);
	if (m->outputs_unlocked_late)
		fs_unlock(&encoder->outputs_mutex);
}

#define FS_MUTANTS 14

static const struct mutant_shape shapes[FS_MUTANTS] = {
	{.no_flag = true},
	{.flag_after_outputs = true},
	{.stop_inactive = true},
	{.break_on_inactive = true},
	{.packet_before_stop = true},
	{.packet_unlocked = true},
	{.gpu_goes_on = true},
	{.raw_returns = true},
	{.free_unlocked = true},
	{.remove_with_shutdown = true},
	{.remove_before_free = true},
	{.count_cached = true},
	{.outputs_unlocked_late = true},
	{.free_after_outputs = true},
};

typedef void (*full_stop_fn)(struct obs_encoder *encoder);

/* The Rust owner of the callback list locks through the same recorder. */
static const struct oracle_encoder_callbacks_hooks callbacks_hooks = {fs_lock, fs_unlock};

static void run(struct fs_log *log, full_stop_fn stop, const struct fs_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct fs_run *state = calloc(1, sizeof(*state));
	if (!encoder || !state)
		abort();
	for (unsigned i = 0; i < FS_OUTPUTS; i++) {
		state->outputs[i] = calloc(1, sizeof(*state->outputs[i]));
		if (!state->outputs[i])
			abort();
		state->outputs[i]->info.encoded_packet = fs_packet;
		state->outputs[i]->context.data = &state->data[i];
	}
	state->log = log;
	state->encoder = encoder;
	state->script = s;
	current_run = state;
	oracle_encoder_callbacks_set(&callbacks_hooks);
	oracle_encoder_outputs_set(&outputs_hooks);

	unsigned count = s->outputs < FS_OUTPUTS ? s->outputs : FS_OUTPUTS - 1;
	for (unsigned i = 0; i < count; i++)
		state->list[i] = state->outputs[i];
	encoder->outputs.array = state->list;
	encoder->outputs.num = count;
	encoder->outputs.capacity = FS_OUTPUTS + 1;

	unsigned callbacks = s->callbacks < 2 ? s->callbacks : 2;
	da_resize(encoder->callbacks, callbacks);

	stop(s->encoder_null ? NULL : encoder);

	int64_t list = 0;
	for (size_t i = 0; i < encoder->outputs.num; i++)
		list = list * 10 + which(encoder->outputs.array[i]) - 9;
	record(OP_FIELDS, encoder->callbacks.array, list);

	oracle_encoder_callbacks_set(NULL);
	oracle_encoder_outputs_set(NULL);
	current_run = NULL;
	for (unsigned i = 0; i < FS_OUTPUTS; i++)
		free(state->outputs[i]);
	free(state);
	da_free(encoder->callbacks);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct fs_log *x, const struct fs_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < FS_LOG_MAX ? x->count : FS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct fs_entry *a = &x->entries[i];
		const struct fs_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->state != b->state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(full_stop_fn expected, full_stop_fn actual, const struct fs_script *s)
{
	struct fs_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > FS_LOG_MAX || logs[1].count > FS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_full_stop_probe(full_stop_fn stop, const struct fs_script *script);
unsigned oracle_encoder_full_stop_mutants(void);
unsigned oracle_encoder_full_stop_mutant_probe(unsigned index, const struct fs_script *script);
size_t oracle_encoder_full_stop_script_size(void);

/* The original against `stop`, the Rust export. */
unsigned oracle_encoder_full_stop_probe(full_stop_fn stop, const struct fs_script *script)
{
	return compare(oracle_full_stop, stop, script);
}

unsigned oracle_encoder_full_stop_mutants(void)
{
	return FS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_full_stop_mutant_probe(unsigned index, const struct fs_script *script)
{
	if (index >= FS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_full_stop, mutant_full_stop, script);
	current_shape = NULL;
	return result;
}

size_t oracle_encoder_full_stop_script_size(void)
{
	return sizeof(struct fs_script);
}

#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
