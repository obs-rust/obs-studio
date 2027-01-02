/* Tier 3 (#6282): the unchanged obs_encoder_start() of
 * libobs/obs-encoder-start.c.h, renamed oracle_obs_encoder_start(), against
 * the Rust export.
 *
 * Both run on the same real-layout encoder, through the same recording
 * stand-ins for the validity checks (obs_object_valid(), whose debug line
 * names the function and the parameter), the mutexes,
 * pause_reset(), add_connection() and the plugin's
 * request_keyframe(); the export reaches them through the production adapter
 * (libobs/obs-encoder-start-fields.c.h, compiled here under its own names,
 * the one definition of each step in the oracle library) and pushes onto the
 * encoder's real callback list through its owner, which locks through the same
 * recorder (oracle/encoder_callbacks.c). The original asks the C decisions of
 * oracle/encoder_lifecycle.c and oracle/encoder_audio_start.c. Each stand-in
 * call is logged with its arguments and the encoder's callback count, paused
 * flag, packet time count and pts at that moment; after the call the log
 * gets the encoder's callbacks and fields. Planted mutants of the original
 * run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_callbacks.h"
#include "encoder_init_lock.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ESTART_TLS __declspec(thread)
#else
#define ESTART_TLS _Thread_local
#endif

#define ESTART_LOG_MAX 32
#define ESTART_CALLBACKS 4

enum estart_op {
	OP_VALID = 1,
	OP_LOCK,
	OP_UNLOCK,
	OP_PAUSE_RESET,
	OP_CONNECT,
	OP_INITIALIZE,
	OP_KEYFRAME,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct estart_script {
	uint8_t encoder_null;
	uint8_t callback_null;
	uint8_t data_null;
	uint8_t media_null;
	/* The encoder's callbacks before the call (at most 3), callback i
	 * with parameter i. */
	uint8_t callbacks;
	/* The parameter started (3: one that is not in the list yet). */
	uint8_t target;
	/* info.type: 0 audio, 1 video, anything else as is. */
	int32_t type;
	uint8_t keyframe;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 2 its init mutex, 3 its
 * callbacks mutex, 4 its paused flag, 5 its pause data, 6 its plugin data,
 * 8 the packet callback, 10 + i parameter i, 99 anything else. */
struct estart_entry {
	unsigned op;
	unsigned a;
	int64_t b;
	int64_t c;
	int64_t state;
};

struct estart_log {
	unsigned count;
	struct estart_entry entries[ESTART_LOG_MAX];
};

struct estart_run {
	struct estart_log *log;
	struct obs_encoder *encoder;
	char data;
	char media;
	char params[ESTART_CALLBACKS];
	struct encoder_callback list[ESTART_CALLBACKS];
	struct encoder_packet_time times[2];
};

static ESTART_TLS struct estart_run *current_run;

static void estart_packet(void *param, struct encoder_packet *packet, struct encoder_packet_time *frame_time)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(frame_time);
}

static unsigned which(const volatile void *ptr)
{
	struct estart_run *run = current_run;
	union {
		void *obj;
		encoded_callback_t fn;
	} packet = {.fn = estart_packet};

	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	if (ptr == &run->encoder->init_mutex)
		return 2;
	if (ptr == &run->encoder->callbacks_mutex)
		return 3;
	if (ptr == &run->encoder->paused)
		return 4;
	if (ptr == &run->encoder->pause)
		return 5;
	if (ptr == &run->data)
		return 6;
	if (ptr == packet.obj)
		return 8;
	for (unsigned i = 0; i < ESTART_CALLBACKS; i++) {
		if (ptr == &run->params[i])
			return 10 + i;
	}
	return 99;
}

static int64_t encoder_state(void)
{
	struct obs_encoder *encoder = current_run->encoder;
	return (int64_t)encoder->callbacks.num * 1000000 + (encoder->paused ? 100000 : 0) +
	       (int64_t)encoder->encoder_packet_times.num * 1000 + encoder->cur_pts;
}

static void record(unsigned op, const volatile void *a, int64_t b, int64_t c)
{
	struct estart_log *log = current_run->log;
	if (log->count < ESTART_LOG_MAX) {
		struct estart_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = b;
		e->c = c;
		e->state = encoder_state();
	}
	log->count++;
}

/* The stand-ins both sides call. */
bool estart_object_valid(const void *obj, const char *f, const char *t);
int estart_lock(pthread_mutex_t *mutex);
int estart_unlock(pthread_mutex_t *mutex);
void estart_pause_reset(struct pause_data *pause);

/* As obs_object_valid(): the debug line's function and parameter names are
 * logged. */
bool estart_object_valid(const void *obj, const char *f, const char *t)
{
	int64_t name = strcmp(f, "obs_encoder_start") == 0 ? 1 : 0;
	int64_t param = strcmp(t, "encoder") == 0 ? 1 : strcmp(t, "new_packet_obj.obj") == 0 ? 2 : 0;
	record(OP_VALID, obj, name, param);
	return obj != NULL;
}

int estart_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex, 0, 0);
	return 0;
}

int estart_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex, 0, 0);
	return 0;
}

void estart_pause_reset(struct pause_data *pause)
{
	record(OP_PAUSE_RESET, pause, 0, 0);
}

/* As get_callback_idx() of obs-encoder.c.h. */
static inline size_t estart_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param)
{
	for (size_t i = 0; i < encoder->callbacks.num; i++) {
		struct encoder_callback *cb = encoder->callbacks.array + i;

		if (cb->new_packet == new_packet && cb->param == param) {
			return i;
		}
	}
	return DARRAY_INVALID;
}

static void estart_add_connection(struct obs_encoder *encoder)
{
	record(OP_CONNECT, encoder, 0, 0);
}

/* Only the export gets here, for an encoder without plugin data: the original
 * leaves that one alone (#8375). */
static bool estart_initialize(struct obs_encoder *encoder)
{
	record(OP_INITIALIZE, encoder, 0, 0);
	return false;
}

static void estart_request_keyframe(void *data)
{
	record(OP_KEYFRAME, data, 0, 0);
}

/* The production adapter the Rust export calls, under its real names. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock estart_lock
#define pthread_mutex_unlock estart_unlock
#define obs_object_valid estart_object_valid
#define pause_reset estart_pause_reset
#define get_callback_idx estart_callback_idx
#define add_connection estart_add_connection
#define obs_encoder_initialize estart_initialize
#include "libobs/obs-encoder-start-fields.c.h"

/* The original, on the C decisions. */
bool oracle_obs_encoder_lifecycle_first(size_t num_callbacks);
bool oracle_obs_encoder_lifecycle_found(size_t idx);
bool oracle_obs_encoder_audio_start_not_video(int encoder_type);
#define obs_encoder_lifecycle_first oracle_obs_encoder_lifecycle_first
#define obs_encoder_lifecycle_found oracle_obs_encoder_lifecycle_found
#define obs_encoder_audio_start_not_video oracle_obs_encoder_audio_start_not_video
#define obs_encoder_start oracle_obs_encoder_start
void oracle_obs_encoder_start(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);
#include "libobs/obs-encoder-start.c.h"
#undef obs_encoder_start

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool checks_swapped;
	bool skip_callback_check;
	bool media_unchecked;
	bool first_after_add;
	bool push_when_found;
	bool reset_under_callbacks;
	bool no_unpause;
	bool no_pause_reset;
	bool keep_packet_times;
	bool keep_pts;
	bool connect_before_reset;
	bool keyframe_when_not_added;
	bool keyframe_for_any_type;
	bool keyframe_on_first;
	bool init_unlocked_early;
};

static ESTART_TLS const struct mutant_shape *current_shape;

static void mutant_start(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	const struct mutant_shape *m = current_shape;
	union {
		void *obj;
		encoded_callback_t fn;
	} new_packet_obj = {.fn = new_packet};

	if (m->checks_swapped) {
		if (!obs_ptr_valid(new_packet_obj.obj, "obs_encoder_start"))
			return;
		if (!obs_encoder_valid(encoder, "obs_encoder_start"))
			return;
	} else {
		if (!obs_encoder_valid(encoder, "obs_encoder_start"))
			return;
		if (!m->skip_callback_check && !obs_ptr_valid(new_packet_obj.obj, "obs_encoder_start"))
			return;
	}

	estart_lock(&encoder->init_mutex);

	if (!encoder->context.data || (!m->media_unchecked && !encoder->media)) {
		estart_unlock(&encoder->init_mutex);
		return;
	}

	struct encoder_callback cb = {false, new_packet, param};
	estart_lock(&encoder->callbacks_mutex);
	bool first = false;
	if (!m->first_after_add)
		first = encoder->callbacks.num == 0;
	size_t idx = estart_callback_idx(encoder, new_packet, param);
	bool added = idx == DARRAY_INVALID || m->push_when_found;
	if (added)
		da_push_back(encoder->callbacks, &cb);
	if (m->first_after_add)
		first = encoder->callbacks.num == 1;

	if (!m->reset_under_callbacks)
		estart_unlock(&encoder->callbacks_mutex);

	if (first) {
		if (m->connect_before_reset)
			estart_add_connection(encoder);
		if (!m->no_unpause)
			os_atomic_set_bool(&encoder->paused, false);
		if (!m->no_pause_reset)
			estart_pause_reset(&encoder->pause);
		if (!m->keep_packet_times)
			encoder->encoder_packet_times.num = 0;
		if (!m->keep_pts)
			encoder->cur_pts = 0;
		if (!m->connect_before_reset)
			estart_add_connection(encoder);
		if (m->keyframe_on_first && encoder->info.request_keyframe)
			encoder->info.request_keyframe(encoder->context.data);
	} else if ((added || m->keyframe_when_not_added) &&
		   (m->keyframe_for_any_type || encoder->info.type == OBS_ENCODER_VIDEO) &&
		   encoder->info.request_keyframe) {
		if (m->init_unlocked_early)
			estart_unlock(&encoder->init_mutex);
		encoder->info.request_keyframe(encoder->context.data);
		if (m->init_unlocked_early) {
			if (m->reset_under_callbacks)
				estart_unlock(&encoder->callbacks_mutex);
			return;
		}
	}

	if (m->reset_under_callbacks)
		estart_unlock(&encoder->callbacks_mutex);
	estart_unlock(&encoder->init_mutex);
}

#define ESTART_MUTANTS 15

static const struct mutant_shape shapes[ESTART_MUTANTS] = {
	{.checks_swapped = true},
	{.skip_callback_check = true},
	{.media_unchecked = true},
	{.first_after_add = true},
	{.push_when_found = true},
	{.reset_under_callbacks = true},
	{.no_unpause = true},
	{.no_pause_reset = true},
	{.keep_packet_times = true},
	{.keep_pts = true},
	{.connect_before_reset = true},
	{.keyframe_when_not_added = true},
	{.keyframe_for_any_type = true},
	{.keyframe_on_first = true},
	{.init_unlocked_early = true},
};

typedef void (*start_fn)(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);

/* The Rust owner of the callback list locks through the same recorder. */
static const struct oracle_encoder_callbacks_hooks callbacks_hooks = {estart_lock, estart_unlock};

/* The Rust guard of init_mutex locks through the same recorder. */
static const struct oracle_encoder_init_lock_hooks init_hooks = {estart_lock, estart_unlock, NULL};

static void run(struct estart_log *log, start_fn start, const struct estart_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct estart_run *state = calloc(1, sizeof(*state));
	if (!encoder || !state)
		abort();
	state->log = log;
	state->encoder = encoder;
	current_run = state;
	oracle_encoder_callbacks_set(&callbacks_hooks);
	oracle_encoder_init_lock_set(&init_hooks);

	unsigned count = s->callbacks < ESTART_CALLBACKS ? s->callbacks : ESTART_CALLBACKS - 1;
	for (unsigned i = 0; i < count; i++) {
		state->list[i].new_packet = estart_packet;
		state->list[i].param = &state->params[i];
	}
	encoder->callbacks.array = state->list;
	encoder->callbacks.num = count;
	encoder->callbacks.capacity = ESTART_CALLBACKS;
	encoder->encoder_packet_times.array = state->times;
	encoder->encoder_packet_times.num = 2;
	encoder->encoder_packet_times.capacity = 2;
	encoder->paused = true;
	encoder->cur_pts = 7;
	encoder->context.data = s->data_null ? NULL : &state->data;
	encoder->media = s->media_null ? NULL : &state->media;
	encoder->info.type = (enum obs_encoder_type)s->type;
	encoder->info.request_keyframe = s->keyframe ? estart_request_keyframe : NULL;

	unsigned target = s->target < ESTART_CALLBACKS ? s->target : ESTART_CALLBACKS - 1;
	start(s->encoder_null ? NULL : encoder, s->callback_null ? NULL : estart_packet, &state->params[target]);

	int64_t params = 0;
	bool flags_ok = true;
	for (size_t i = 0; i < encoder->callbacks.num; i++) {
		params = params * 10 + which(encoder->callbacks.array[i].param) - 9;
		if (encoder->callbacks.array[i].sent_first_packet ||
		    encoder->callbacks.array[i].new_packet != estart_packet)
			flags_ok = false;
	}
	record(OP_FIELDS, encoder->callbacks.array == state->list ? encoder : NULL, params, flags_ok);

	oracle_encoder_callbacks_set(NULL);
	oracle_encoder_init_lock_set(NULL);
	current_run = NULL;
	if (encoder->callbacks.array != state->list)
		abort();
	free(state);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct estart_log *x, const struct estart_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < ESTART_LOG_MAX ? x->count : ESTART_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct estart_entry *a = &x->entries[i];
		const struct estart_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->state != b->state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(start_fn expected, start_fn actual, const struct estart_script *s)
{
	struct estart_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > ESTART_LOG_MAX || logs[1].count > ESTART_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_start_probe(start_fn start, const struct estart_script *script);
unsigned oracle_encoder_start_mutants(void);
unsigned oracle_encoder_start_mutant_probe(unsigned index, const struct estart_script *script);

/* The original against `start`, the Rust export. */
unsigned oracle_encoder_start_probe(start_fn start, const struct estart_script *script)
{
	return compare(oracle_obs_encoder_start, start, script);
}

unsigned oracle_encoder_start_mutants(void)
{
	return ESTART_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_start_mutant_probe(unsigned index, const struct estart_script *script)
{
	if (index >= ESTART_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_start, mutant_start, script);
	current_shape = NULL;
	return result;
}

#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
