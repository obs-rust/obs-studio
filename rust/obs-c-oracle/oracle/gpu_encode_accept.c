/* Tier 3 (#7706): the block of gpu_encode_thread() that decides which encoders take a
 * frame (libobs/obs-gpu-encode-accept.c.h), renamed oracle_obs_gpu_encode_accept(),
 * against the Rust export.
 *
 * Both run over the same real-layout encoder: its failed flag, a group (or none) and
 * its start timestamp, start_ts, first_received, up to three paired encoders behind
 * weak references, the divisor and its counter, a requested settings update and a
 * timebase. The export reaches them through the production adapter
 * (libobs/obs-gpu-encode-accept-fields.c.h, compiled here under its own names) and the
 * owners. The decisions on plain values are the C originals. Recording stand-ins take
 * the place of the group mutex, the paired references, video_pause_check(),
 * handle_encoder_group_reconfigure_request() (which can ask for the update), the
 * settings profiler and the plugin's update(), each with the counter, start_ts and the
 * requested flag at that moment. After the call the log gets the result, the packet's
 * timebase, the encoder's fields and the references still held. Planted mutants of the
 * original run through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_group.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define GA_TLS __declspec(thread)
#else
#define GA_TLS _Thread_local
#endif

#define GA_LOG_MAX 48
#define GA_PAIRED_MAX 3

enum ga_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_GET,
	OP_RELEASE,
	OP_PAUSE,
	OP_RECONFIGURE,
	OP_BEGIN,
	OP_UPDATE,
	OP_END,
	OP_RESULT,
	OP_TIMEBASE,
	OP_FIELDS,
};

/* One call as the Rust test scripts it. */
struct ga_script {
	uint64_t timestamp;
	uint64_t start_ts;
	uint64_t group_start;
	uint64_t first_raw_ts[GA_PAIRED_MAX];
	uint32_t timebase_num;
	uint32_t timebase_den;
	uint32_t divisor;
	uint32_t counter;
	uint8_t failed;
	uint8_t has_group;
	uint8_t first_received;
	uint8_t paired_num;
	/* Bit i: paired encoder i is alive. */
	uint8_t alive;
	/* Bit i: paired encoder i has received its first frame. */
	uint8_t paired_received;
	uint8_t pause;
	/* Bit 0: an update is requested; bit 1: the group reconfigure requests one. */
	uint8_t reconfigure;
};

struct ga_entry {
	unsigned op;
	int64_t v[4];
};

struct ga_log {
	unsigned count;
	struct ga_entry entries[GA_LOG_MAX];
};

struct ga_run {
	struct ga_log *log;
	const struct ga_script *script;
	struct obs_encoder *encoder;
	struct obs_encoder_group *group;
	struct obs_encoder *paired[GA_PAIRED_MAX];
	struct obs_weak_encoder weak[GA_PAIRED_MAX];
	int held;
};

static GA_TLS struct ga_run *current_run;

static void record(unsigned op, int64_t a, int64_t b, int64_t c, int64_t d)
{
	struct ga_log *log = current_run->log;
	if (log->count < GA_LOG_MAX) {
		struct ga_entry *e = &log->entries[log->count];
		e->op = op;
		e->v[0] = a;
		e->v[1] = b;
		e->v[2] = c;
		e->v[3] = d;
	}
	log->count++;
}

/* Which encoder: 0 the run's, 1 + i paired encoder i, -1 another. */
static int64_t which_encoder(const struct obs_encoder *e)
{
	if (e == current_run->encoder)
		return 0;
	for (int i = 0; i < GA_PAIRED_MAX; i++)
		if (e && e == current_run->paired[i])
			return 1 + i;
	return -1;
}

static int ga_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex == &current_run->group->mutex, 0, 0, 0);
	return 0;
}

static int ga_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex == &current_run->group->mutex, 0, 0, 0);
	return 0;
}

static bool ga_load_bool(const volatile bool *flag)
{
	bool value = *flag;
	return value;
}

static bool ga_set_bool(volatile bool *flag, bool value)
{
	bool old = *flag;
	*flag = value;
	return old;
}

static obs_encoder_t *ga_get_encoder(obs_weak_encoder_t *weak)
{
	struct ga_run *run = current_run;
	for (int i = 0; i < GA_PAIRED_MAX; i++) {
		if (weak == &run->weak[i]) {
			bool alive = (run->script->alive >> i) & 1;
			record(OP_GET, i, alive, 0, 0);
			if (!alive)
				return NULL;
			run->held++;
			return run->paired[i];
		}
	}
	record(OP_GET, -1, 0, 0, 0);
	return NULL;
}

static void ga_release(obs_encoder_t *encoder)
{
	current_run->held--;
	record(OP_RELEASE, which_encoder(encoder), 0, 0, 0);
}

/* The encoder's fields that the block changes. */
static void record_at(unsigned op, int64_t a)
{
	const struct obs_encoder *e = current_run->encoder;
	record(op, a, e->frame_rate_divisor_counter, (int64_t)e->start_ts, e->reconfigure_requested);
}

static bool ga_pause_check(struct pause_data *pause, uint64_t timestamp)
{
	record_at(OP_PAUSE, (pause == &current_run->encoder->pause) | (timestamp == current_run->script->timestamp)
									      << 1);
	return current_run->script->pause != 0;
}

static void ga_reconfigure(obs_encoder_t *encoder)
{
	record_at(OP_RECONFIGURE, which_encoder(encoder));
	if (current_run->script->reconfigure & 2)
		encoder->reconfigure_requested = true;
}

static uint64_t ga_settings_begin(void)
{
	record_at(OP_BEGIN, 0);
	return 77;
}

static void ga_settings_end(const obs_encoder_t *encoder, int kind, uint64_t start)
{
	record_at(OP_END, which_encoder(encoder) | (int64_t)kind << 8 | (int64_t)(start == 77) << 16);
}

static bool ga_update(void *data, obs_data_t *settings)
{
	record_at(OP_UPDATE, (data == current_run) | (settings == (obs_data_t *)current_run->group) << 1);
	return true;
}

/* The original and the adapter, their calls the stand-ins. */
/* windows-gnu builds the oracle with -Dpthread_*=oracle_pthread_*. */
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock ga_lock
#define pthread_mutex_unlock ga_unlock
#define os_atomic_load_bool ga_load_bool
#define os_atomic_set_bool ga_set_bool
#define obs_weak_encoder_get_encoder ga_get_encoder
#define obs_encoder_release ga_release
#define video_pause_check ga_pause_check
#define handle_encoder_group_reconfigure_request ga_reconfigure
#define obs_settings_profiler_begin ga_settings_begin
#define obs_encoder_settings_profiler_end ga_settings_end
#define obs_encoder_audio_start_group_ready oracle_obs_encoder_audio_start_group_ready
#define obs_encoder_audio_start_paired_late oracle_obs_encoder_audio_start_paired_late
#define obs_encoder_gpu_gates_divisor_inc oracle_obs_encoder_gpu_gates_divisor_inc
#define obs_encoder_gpu_gates_divisor_wrap oracle_obs_encoder_gpu_gates_divisor_wrap
#define obs_encoder_gpu_gates_divisor_skip oracle_obs_encoder_gpu_gates_divisor_skip
#define obs_encoder_packet_ts_timebase oracle_obs_encoder_packet_ts_timebase

bool oracle_obs_encoder_audio_start_group_ready(uint64_t group_start, uint64_t timestamp);
bool oracle_obs_encoder_audio_start_paired_late(uint64_t first_raw_ts, uint64_t timestamp);
uint32_t oracle_obs_encoder_gpu_gates_divisor_inc(uint32_t counter);
bool oracle_obs_encoder_gpu_gates_divisor_wrap(uint32_t counter, uint32_t frame_rate_divisor);
bool oracle_obs_encoder_gpu_gates_divisor_skip(uint32_t skip);
struct obs_encoder_packet_timebase oracle_obs_encoder_packet_ts_timebase(uint32_t timebase_num, uint32_t timebase_den,
									 uint32_t frame_rate_divisor);

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-gpu-encode-accept-fields.c.h"

bool oracle_obs_gpu_encode_accept(obs_encoder_t *encoder, uint64_t timestamp,
				  struct obs_encoder_packet_timebase *packet_timebase);
#define obs_gpu_encode_accept oracle_obs_gpu_encode_accept
#include "libobs/obs-gpu-encode-accept.c.h"
#undef obs_gpu_encode_accept

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool ignore_failed;
	bool no_group_wait;
	bool group_wait_when_started;
	bool keep_lock_on_wait;
	bool gone_paired_waits;
	bool no_release_on_wait;
	bool no_late_check;
	bool walk_when_received;
	bool no_pause_check;
	bool count_before_pause;
	bool no_wrap;
	bool never_skip;
	bool no_group_reconfigure;
	bool keep_reconfigure;
	bool no_update;
	bool update_before_group;
	bool start_ts_always;
	bool no_start_ts_set;
	bool no_divisor_in_timebase;
	bool timebase_when_skipped;
};

static GA_TLS const struct mutant_shape *current_shape;

static bool mutant_gpu_encode_accept(obs_encoder_t *encoder, uint64_t timestamp,
				     struct obs_encoder_packet_timebase *packet_timebase)
{
	const struct mutant_shape *m = current_shape;
	uint32_t skip = 0;

	obs_weak_encoder_t **paired = encoder->paired_encoders.array;
	size_t num_paired = encoder->paired_encoders.num;

	if (!m->ignore_failed && os_atomic_load_bool(&encoder->gpu_encode_failed))
		return false;

	if (!m->no_group_wait && encoder->encoder_group && (m->group_wait_when_started || !encoder->start_ts)) {
		struct obs_encoder_group *group = encoder->encoder_group;
		bool ready = false;
		pthread_mutex_lock(&group->mutex);
		ready = obs_encoder_audio_start_group_ready(group->start_timestamp, timestamp);
		if (!(m->keep_lock_on_wait && !ready))
			pthread_mutex_unlock(&group->mutex);
		if (!ready)
			return false;
	}

	if ((m->walk_when_received || !os_atomic_load_bool(&encoder->first_received)) && num_paired) {
		bool wait_for_audio = false;

		for (size_t idx = 0; !wait_for_audio && idx < num_paired; idx++) {
			obs_encoder_t *enc = obs_weak_encoder_get_encoder(paired[idx]);
			if (!enc) {
				wait_for_audio = m->gone_paired_waits;
				continue;
			}

			if (!os_atomic_load_bool(&enc->first_received) ||
			    (!m->no_late_check && obs_encoder_audio_start_paired_late(enc->first_raw_ts, timestamp))) {
				wait_for_audio = true;
			}

			if (!(m->no_release_on_wait && wait_for_audio))
				obs_encoder_release(enc);
		}

		if (wait_for_audio)
			return false;
	}

	if (m->count_before_pause)
		encoder->frame_rate_divisor_counter++;
	if (!m->no_pause_check && video_pause_check(&encoder->pause, timestamp))
		return false;
	if (m->count_before_pause)
		encoder->frame_rate_divisor_counter--;

	// an explicit counter is used instead of remainder calculation
	// to allow multiple encoders started at the same time to start on
	// the same frame
	skip = encoder->frame_rate_divisor_counter;
	encoder->frame_rate_divisor_counter = obs_encoder_gpu_gates_divisor_inc(skip);
	if (!m->no_wrap &&
	    obs_encoder_gpu_gates_divisor_wrap(encoder->frame_rate_divisor_counter, encoder->frame_rate_divisor))
		encoder->frame_rate_divisor_counter = 0;
	if (!m->never_skip && obs_encoder_gpu_gates_divisor_skip(skip)) {
		if (m->timebase_when_skipped)
			packet_timebase->num = 5;
		return false;
	}

	if (!m->no_group_reconfigure && !m->update_before_group)
		handle_encoder_group_reconfigure_request(encoder);

	if (!m->no_update && encoder->reconfigure_requested) {
		if (!m->keep_reconfigure)
			encoder->reconfigure_requested = false;
		/* Timed for the source profiler (#6085), outside
		 * the encode time */
		const uint64_t start = obs_settings_profiler_begin();
		encoder->info.update(encoder->context.data, encoder->context.settings);
		obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
	}

	if (m->update_before_group)
		handle_encoder_group_reconfigure_request(encoder);

	if (m->start_ts_always || !encoder->start_ts) {
		encoder->start_ts = timestamp;
		if (!m->no_start_ts_set)
			os_atomic_set_bool(&encoder->start_ts_set, true);
	}

	*packet_timebase = obs_encoder_packet_ts_timebase(encoder->timebase_num, encoder->timebase_den,
							  m->no_divisor_in_timebase ? 1 : encoder->frame_rate_divisor);
	return true;
}

#undef obs_encoder_packet_ts_timebase
#undef obs_encoder_gpu_gates_divisor_skip
#undef obs_encoder_gpu_gates_divisor_wrap
#undef obs_encoder_gpu_gates_divisor_inc
#undef obs_encoder_audio_start_paired_late
#undef obs_encoder_audio_start_group_ready
#undef obs_encoder_settings_profiler_end
#undef obs_settings_profiler_begin
#undef handle_encoder_group_reconfigure_request
#undef video_pause_check
#undef obs_encoder_release
#undef obs_weak_encoder_get_encoder
#undef os_atomic_set_bool
#undef os_atomic_load_bool
#undef pthread_mutex_unlock
#undef pthread_mutex_lock

#define GA_MUTANTS 20

static const struct mutant_shape shapes[GA_MUTANTS] = {
	{.ignore_failed = true},
	{.no_group_wait = true},
	{.group_wait_when_started = true},
	{.keep_lock_on_wait = true},
	{.gone_paired_waits = true},
	{.no_release_on_wait = true},
	{.no_late_check = true},
	{.walk_when_received = true},
	{.no_pause_check = true},
	{.count_before_pause = true},
	{.no_wrap = true},
	{.never_skip = true},
	{.no_group_reconfigure = true},
	{.keep_reconfigure = true},
	{.no_update = true},
	{.update_before_group = true},
	{.start_ts_always = true},
	{.no_start_ts_set = true},
	{.no_divisor_in_timebase = true},
	{.timebase_when_skipped = true},
};

typedef bool (*gpu_encode_accept_fn)(obs_encoder_t *encoder, uint64_t timestamp,
				     struct obs_encoder_packet_timebase *packet_timebase);

/* The Rust owner of a group's members locks through the same recorder. */
static const struct oracle_encoder_group_hooks group_hooks = {ga_lock, ga_unlock};

static void run_script(struct ga_log *log, gpu_encode_accept_fn fn, const struct ga_script *s)
{
	struct ga_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->encoder = calloc(1, sizeof(struct obs_encoder));
	run->group = calloc(1, sizeof(struct obs_encoder_group));
	if (!run->encoder || !run->group)
		abort();
	for (int i = 0; i < GA_PAIRED_MAX; i++) {
		run->paired[i] = calloc(1, sizeof(struct obs_encoder));
		if (!run->paired[i])
			abort();
		run->paired[i]->first_received = (s->paired_received >> i) & 1;
		run->paired[i]->first_raw_ts = s->first_raw_ts[i];
	}

	struct obs_encoder *e = run->encoder;
	run->group->start_timestamp = s->group_start;
	e->encoder_group = s->has_group ? run->group : NULL;
	e->start_ts = s->start_ts;
	e->start_ts_set = s->start_ts != 0;
	e->first_received = s->first_received != 0;
	e->gpu_encode_failed = s->failed != 0;
	e->frame_rate_divisor_counter = s->counter;
	e->reconfigure_requested = (s->reconfigure & 1) != 0;
	e->info.update = ga_update;
	e->context.data = run;
	/* Only compared, never used. */
	e->context.settings = (obs_data_t *)run->group;
	e->timebase_den = s->timebase_den;
	e->timebase_num = s->timebase_num;
	e->frame_rate_divisor = s->divisor;
	da_init(e->paired_encoders);
	unsigned paired = s->paired_num < GA_PAIRED_MAX ? s->paired_num : GA_PAIRED_MAX;
	for (unsigned i = 0; i < paired; i++) {
		struct obs_weak_encoder *weak = &run->weak[i];
		da_push_back(e->paired_encoders, &weak);
	}

	struct obs_encoder_packet_timebase timebase = {-7, -9};
	current_run = run;
	oracle_encoder_group_set(&group_hooks);
	bool taken = fn(e, s->timestamp, &timebase);

	record(OP_RESULT, taken, run->held, e->start_ts_set, e->gpu_encode_failed);
	record(OP_TIMEBASE, timebase.num, timebase.den, 0, 0);
	record_at(OP_FIELDS, 0);
	oracle_encoder_group_set(NULL);
	current_run = NULL;

	da_free(e->paired_encoders);
	for (int i = 0; i < GA_PAIRED_MAX; i++)
		free(run->paired[i]);
	free(run->group);
	free(run->encoder);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ga_log *x, const struct ga_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < GA_LOG_MAX ? x->count : GA_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ga_entry *a = &x->entries[i];
		const struct ga_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 4; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(gpu_encode_accept_fn expected, gpu_encode_accept_fn actual, const struct ga_script *s)
{
	struct ga_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > GA_LOG_MAX || logs[1].count > GA_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_gpu_encode_accept_probe(gpu_encode_accept_fn actual, const struct ga_script *script);
unsigned oracle_gpu_encode_accept_mutants(void);
unsigned oracle_gpu_encode_accept_mutant_probe(unsigned index, const struct ga_script *script);
size_t oracle_gpu_encode_accept_script_size(void);
unsigned oracle_gpu_encode_accept_log(gpu_encode_accept_fn fn, const struct ga_script *script,
				      int64_t out[GA_LOG_MAX][5]);

size_t oracle_gpu_encode_accept_script_size(void)
{
	return sizeof(struct ga_script);
}

/* The original against the Rust export. */
unsigned oracle_gpu_encode_accept_probe(gpu_encode_accept_fn actual, const struct ga_script *script)
{
	return compare(oracle_obs_gpu_encode_accept, actual, script);
}

/* One run's log (op, then its four values), for the Rust test to read; the
 * entry count. fn NULL runs the original. */
unsigned oracle_gpu_encode_accept_log(gpu_encode_accept_fn fn, const struct ga_script *script,
				      int64_t out[GA_LOG_MAX][5])
{
	struct ga_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, fn ? fn : oracle_obs_gpu_encode_accept, script);
	unsigned count = log->count < GA_LOG_MAX ? log->count : GA_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 4; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

unsigned oracle_gpu_encode_accept_mutants(void)
{
	return GA_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_gpu_encode_accept_mutant_probe(unsigned index, const struct ga_script *script)
{
	if (index >= GA_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_gpu_encode_accept, mutant_gpu_encode_accept, script);
	current_shape = NULL;
	return result;
}
