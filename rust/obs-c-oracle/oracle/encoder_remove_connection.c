/* Tier 3 (#6296): the unchanged remove_connection() of
 * libobs/obs-encoder-remove-connection.c.h, renamed
 * oracle_remove_connection(), against the Rust export.
 *
 * Both run on the same real-layout encoder and group, through the same
 * recording stand-ins for audio_output_disconnect(), gpu_encode_available(),
 * stop_gpu_encode(), stop_raw_video(), receive_audio() and receive_video()
 * (by address), the group mutex, the reconfigure copies,
 * obs_encoder_shutdown() and the active flag's atomic store; the export
 * reaches them through the production adapter
 * (libobs/obs-encoder-remove-connection-fields.c.h, compiled here under its
 * own names, the one definition of each step in the oracle library). The
 * original asks the C decisions of oracle/encoder_bind.c,
 * oracle/encoder_lifecycle.c and oracle/encoder_group_reconfig.c. Each
 * stand-in call is logged with its arguments and the encoder's and group's
 * fields at that moment; after the call the log gets those fields again.
 * Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_group.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define RC_TLS __declspec(thread)
#else
#define RC_TLS _Thread_local
#endif

#define RC_LOG_MAX 24

enum rc_op {
	OP_DISCONNECT_AUDIO = 1,
	OP_GPU,
	OP_STOP_GPU,
	OP_STOP_RAW,
	OP_LOCK,
	OP_UNLOCK,
	OP_RECONFIG_GET,
	OP_RECONFIG_SET,
	OP_SHUTDOWN,
	OP_SET_BOOL,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct rc_script {
	/* info.type: 0 audio, 1 video, anything else unknown. */
	uint8_t type;
	/* gpu_encode_available() answers true. */
	uint8_t gpu;
	/* The encoder is in a group. */
	uint8_t group;
	/* The shutdown argument. */
	uint8_t shutdown;
	/* The group's num_encoders_started before the call. */
	uint32_t started;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 2 its media, 3 the group,
 * 4 its mutex, 5 the encoder's active flag, 6 receive_audio, 7
 * receive_video, 99 anything else. */
struct rc_entry {
	unsigned op;
	unsigned a;
	int64_t b;
	int64_t c;
	/* initialized, active, the group's started count, start timestamp,
	 * LCM and reconfigure fields at that moment. */
	int64_t encoder_state;
	int64_t group_started;
	int64_t group_state;
};

struct rc_log {
	unsigned count;
	struct rc_entry entries[RC_LOG_MAX];
};

struct rc_run {
	struct rc_log *log;
	struct obs_encoder *encoder;
	struct obs_encoder_group *group;
	char media;
	const struct rc_script *script;
};

static RC_TLS struct rc_run *current_run;

static void rc_receive_audio(void *param, size_t mix_idx, struct audio_data *in)
{
	(void)param;
	(void)mix_idx;
	(void)in;
}

static void rc_receive_video(void *param, struct video_data *frame)
{
	(void)param;
	(void)frame;
}

static unsigned which(const void *ptr)
{
	struct rc_run *run = current_run;

	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	if (ptr == &run->media)
		return 2;
	if (ptr == run->group)
		return 3;
	if (ptr == &run->group->mutex)
		return 4;
	if (ptr == &run->encoder->active)
		return 5;
	return 99;
}

static void record_idx(unsigned op, unsigned a, int64_t b, int64_t c)
{
	struct rc_run *run = current_run;
	struct rc_log *log = run->log;
	if (log->count < RC_LOG_MAX) {
		struct rc_entry *e = &log->entries[log->count];
		const struct obs_encoder_group *g = run->group;
		e->op = op;
		e->a = a;
		e->b = b;
		e->c = c;
		e->encoder_state = (run->encoder->initialized ? 1 : 0) + (run->encoder->active ? 2 : 0);
		e->group_started = g->num_encoders_started;
		e->group_state = (int64_t)g->start_timestamp * 1000003 + (int64_t)g->frame_rate_divisors_lcm * 10007 +
				 (int64_t)g->reconfigure_request * 1009 + g->next_pts * 101 +
				 (int64_t)g->encoders_updated_next_pts * 11 + (int64_t)g->encoders_reconfigured * 3 +
				 (g->reconfigure_again ? 1 : 0);
	}
	log->count++;
}

static void record(unsigned op, const void *a, int64_t b, int64_t c)
{
	record_idx(op, which(a), b, c);
}

static int64_t rc_audio_callback_id(void (*callback)(void *param, size_t mix_idx, struct audio_data *data))
{
	return callback == rc_receive_audio ? 6 : 99;
}

static int64_t rc_video_callback_id(void (*callback)(void *param, struct video_data *frame))
{
	return callback == rc_receive_video ? 7 : 99;
}

/* The stand-ins both sides call. */
static void rc_disconnect_audio(audio_t *audio, size_t mix_idx,
				void (*callback)(void *param, size_t mix_idx, struct audio_data *data), void *param)
{
	record(OP_DISCONNECT_AUDIO, audio, (int64_t)mix_idx, rc_audio_callback_id(callback) * 100 + which(param));
}

static inline bool rc_gpu(const struct obs_encoder *encoder)
{
	record(OP_GPU, encoder, 0, 0);
	return current_run->script->gpu != 0;
}

static void rc_stop_gpu(obs_encoder_t *encoder)
{
	record(OP_STOP_GPU, encoder, 0, 0);
}

static void rc_stop_raw(video_t *video, void (*callback)(void *param, struct video_data *frame), void *param)
{
	record(OP_STOP_RAW, video, 0, rc_video_callback_id(callback) * 100 + which(param));
}

static int rc_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex, 0, 0);
	return 0;
}

static int rc_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex, 0, 0);
	return 0;
}

static inline struct obs_encoder_group_reconfig rc_reconfig_get(const struct obs_encoder_group *group)
{
	struct obs_encoder_group_reconfig reconfig;
	record(OP_RECONFIG_GET, group, 0, 0);
	reconfig.reconfigure_request = group->reconfigure_request;
	reconfig.next_pts = group->next_pts;
	reconfig.encoders_updated_next_pts = group->encoders_updated_next_pts;
	reconfig.encoders_reconfigured = group->encoders_reconfigured;
	reconfig.reconfigure_again = group->reconfigure_again;
	return reconfig;
}

static inline void rc_reconfig_set(struct obs_encoder_group *group, const struct obs_encoder_group_reconfig *reconfig)
{
	record(OP_RECONFIG_SET, group,
	       (int64_t)reconfig->reconfigure_request * 1009 + reconfig->next_pts * 101 +
		       (int64_t)reconfig->encoders_updated_next_pts * 11,
	       (int64_t)reconfig->encoders_reconfigured * 3 + (reconfig->reconfigure_again ? 1 : 0));
	group->reconfigure_request = reconfig->reconfigure_request;
	group->next_pts = reconfig->next_pts;
	group->encoders_updated_next_pts = reconfig->encoders_updated_next_pts;
	group->encoders_reconfigured = reconfig->encoders_reconfigured;
	group->reconfigure_again = reconfig->reconfigure_again;
}

static void rc_shutdown(obs_encoder_t *encoder)
{
	record(OP_SHUTDOWN, encoder, 0, 0);
}

static inline void rc_set_bool(volatile bool *ptr, bool val)
{
	record_idx(OP_SET_BOOL, ptr == &current_run->encoder->active ? 5u : 99u, val, 0);
	*ptr = val;
}

/* The production adapter the Rust export calls, under its real names. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef os_atomic_set_bool
#define pthread_mutex_lock rc_lock
#define pthread_mutex_unlock rc_unlock
#define os_atomic_set_bool rc_set_bool
#define audio_output_disconnect rc_disconnect_audio
#define gpu_encode_available rc_gpu
#define stop_gpu_encode rc_stop_gpu
#define stop_raw_video rc_stop_raw
#define receive_audio rc_receive_audio
#define receive_video rc_receive_video
#define group_reconfig_get rc_reconfig_get
#define group_reconfig_set rc_reconfig_set
#define obs_encoder_shutdown rc_shutdown
#include "libobs/obs-encoder-remove-connection-fields.c.h"

/* The original, on the C decisions. */
bool oracle_obs_encoder_bind_not_audio(int type);
uint32_t oracle_obs_encoder_lifecycle_started_dec(uint32_t started);
bool oracle_obs_encoder_lifecycle_group_idle(uint32_t started);
void oracle_obs_encoder_group_reconfig_reset(struct obs_encoder_group_reconfig *group);
#define obs_encoder_bind_not_audio oracle_obs_encoder_bind_not_audio
#define obs_encoder_lifecycle_started_dec oracle_obs_encoder_lifecycle_started_dec
#define obs_encoder_lifecycle_group_idle oracle_obs_encoder_lifecycle_group_idle
#define obs_encoder_group_reconfig_reset oracle_obs_encoder_group_reconfig_reset
void oracle_remove_connection(struct obs_encoder *encoder, bool shutdown);
#define remove_connection oracle_remove_connection
#include "libobs/obs-encoder-remove-connection.c.h"
#undef remove_connection

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool audio_as_video;
	bool gpu_ignored;
	bool gpu_inverted;
	bool count_not_stored;
	bool reset_always;
	bool no_timestamp_reset;
	bool no_lcm_reset;
	bool no_reconfig_set;
	bool group_unlocked;
	bool shutdown_always;
	bool shutdown_never;
	bool initialized_kept;
	bool active_kept;
	bool shutdown_after_uninit;
	bool group_first;
};

static RC_TLS const struct mutant_shape *current_shape;

static void mutant_group(struct obs_encoder *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (!encoder->encoder_group)
		return;
	struct obs_encoder_group *group = encoder->encoder_group;
	if (!m->group_unlocked)
		rc_lock(&group->mutex);
	uint32_t started = oracle_obs_encoder_lifecycle_started_dec(group->num_encoders_started);
	if (!m->count_not_stored)
		group->num_encoders_started = started;
	if (m->reset_always || oracle_obs_encoder_lifecycle_group_idle(started)) {
		if (!m->no_timestamp_reset)
			group->start_timestamp = 0;
		if (!m->no_lcm_reset)
			group->frame_rate_divisors_lcm = 1;

		struct obs_encoder_group_reconfig reconfig = rc_reconfig_get(group);
		oracle_obs_encoder_group_reconfig_reset(&reconfig);
		if (!m->no_reconfig_set)
			rc_reconfig_set(group, &reconfig);
	}
	if (!m->group_unlocked)
		rc_unlock(&group->mutex);
}

static void mutant_remove_connection(struct obs_encoder *encoder, bool shutdown)
{
	const struct mutant_shape *m = current_shape;

	if (m->group_first)
		mutant_group(encoder);

	bool audio = !oracle_obs_encoder_bind_not_audio((int)encoder->info.type);
	if (m->audio_as_video)
		audio = !audio;
	if (audio) {
		rc_disconnect_audio(encoder->media, encoder->mixer_idx, rc_receive_audio, encoder);
	} else {
		bool gpu = m->gpu_ignored ? false : rc_gpu(encoder);
		if (m->gpu_inverted)
			gpu = !gpu;
		if (gpu)
			rc_stop_gpu(encoder);
		else
			rc_stop_raw(encoder->media, rc_receive_video, encoder);
	}

	if (!m->group_first)
		mutant_group(encoder);

	bool do_shutdown = m->shutdown_always ? true : m->shutdown_never ? false : shutdown;
	if (do_shutdown && !m->shutdown_after_uninit)
		rc_shutdown(encoder);
	if (!m->initialized_kept)
		encoder->initialized = false;
	if (do_shutdown && m->shutdown_after_uninit)
		rc_shutdown(encoder);

	if (!m->active_kept)
		rc_set_bool(&encoder->active, false);
}

#define RC_MUTANTS 15

static const struct mutant_shape shapes[RC_MUTANTS] = {
	{.audio_as_video = true}, {.gpu_ignored = true},           {.gpu_inverted = true},   {.count_not_stored = true},
	{.reset_always = true},   {.no_timestamp_reset = true},    {.no_lcm_reset = true},   {.no_reconfig_set = true},
	{.group_unlocked = true}, {.shutdown_always = true},       {.shutdown_never = true}, {.initialized_kept = true},
	{.active_kept = true},    {.shutdown_after_uninit = true}, {.group_first = true},
};

typedef void (*remove_fn)(struct obs_encoder *encoder, bool shutdown);

/* The Rust owner of a group's members locks through the same recorder. */
static const struct oracle_encoder_group_hooks group_hooks = {rc_lock, rc_unlock};

static void run(struct rc_log *log, remove_fn remove, const struct rc_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct obs_encoder_group *group = calloc(1, sizeof(*group));
	struct rc_run *state = calloc(1, sizeof(*state));
	if (!encoder || !group || !state)
		abort();
	state->log = log;
	state->encoder = encoder;
	state->group = group;
	state->script = s;
	current_run = state;
	oracle_encoder_group_set(&group_hooks);

	encoder->info.type = (enum obs_encoder_type)s->type;
	encoder->media = &state->media;
	encoder->mixer_idx = 3;
	encoder->initialized = true;
	encoder->active = true;
	encoder->encoder_group = s->group ? group : NULL;

	group->num_encoders_started = s->started;
	group->start_timestamp = 5000;
	group->frame_rate_divisors_lcm = 6;
	group->reconfigure_request = 7;
	group->next_pts = 1200;
	group->encoders_updated_next_pts = 2;
	group->encoders_reconfigured = 1;
	group->reconfigure_again = true;

	remove(encoder, s->shutdown != 0);

	record(OP_FIELDS, encoder->encoder_group, 0, 0);

	oracle_encoder_group_set(NULL);
	current_run = NULL;
	free(state);
	free(group);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct rc_log *x, const struct rc_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < RC_LOG_MAX ? x->count : RC_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct rc_entry *a = &x->entries[i];
		const struct rc_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c ||
		    a->encoder_state != b->encoder_state || a->group_started != b->group_started ||
		    a->group_state != b->group_state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(remove_fn expected, remove_fn actual, const struct rc_script *s)
{
	struct rc_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > RC_LOG_MAX || logs[1].count > RC_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_remove_connection_probe(remove_fn remove, const struct rc_script *script);
unsigned oracle_encoder_remove_connection_mutants(void);
unsigned oracle_encoder_remove_connection_mutant_probe(unsigned index, const struct rc_script *script);
size_t oracle_encoder_remove_connection_script_size(void);

/* The original against `remove`, the Rust export. */
unsigned oracle_encoder_remove_connection_probe(remove_fn remove, const struct rc_script *script)
{
	return compare(oracle_remove_connection, remove, script);
}

unsigned oracle_encoder_remove_connection_mutants(void)
{
	return RC_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_remove_connection_mutant_probe(unsigned index, const struct rc_script *script)
{
	if (index >= RC_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_remove_connection, mutant_remove_connection, script);
	current_shape = NULL;
	return result;
}

size_t oracle_encoder_remove_connection_script_size(void)
{
	return sizeof(struct rc_script);
}

#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
