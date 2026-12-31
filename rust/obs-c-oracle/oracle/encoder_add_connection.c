/* Tier 3 (#6307): the unchanged add_connection() of
 * libobs/obs-encoder-add-connection.c.h, renamed oracle_add_connection(),
 * against the Rust export.
 *
 * Both run on the same real-layout encoder and group, through the same
 * recording stand-ins for get_audio_info(), audio_output_connect(),
 * get_video_info(), gpu_encode_available(), start_gpu_encode(),
 * start_raw_video(), receive_audio() and receive_video() (by address), the
 * group mutex, add_ready_encoder_group() and the active flag's atomic store;
 * the export reaches them through the production adapter
 * (libobs/obs-encoder-add-connection-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). The
 * original asks the C decisions of oracle/encoder_bind.c,
 * oracle/encoder_lifecycle.c and oracle/encoder_group_reconfig.c. Each
 * stand-in call is logged with its arguments (the info structs passed, field
 * by field) and the encoder's and group's fields at that moment; after the
 * call the log gets those fields again. Planted mutants of the original run
 * through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_group.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define AC_TLS __declspec(thread)
#else
#define AC_TLS _Thread_local
#endif

#define AC_LOG_MAX 24

enum ac_op {
	OP_AUDIO_INFO = 1,
	OP_CONNECT_AUDIO,
	OP_VIDEO_INFO,
	OP_GPU,
	OP_START_GPU,
	OP_START_RAW,
	OP_LOCK,
	OP_UNLOCK,
	OP_READY,
	OP_SET_BOOL,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct ac_script {
	/* info.type: 0 audio, 1 video, anything else unknown. */
	uint8_t type;
	/* gpu_encode_available() answers true. */
	uint8_t gpu;
	/* The encoder is in a group. */
	uint8_t group;
	uint8_t pad;
	/* The group's num_encoders_started and frame_rate_divisors_lcm before
	 * the call, its encoders.num, and the encoder's frame_rate_divisor. */
	uint32_t started;
	uint32_t lcm;
	uint32_t encoders;
	uint32_t divisor;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 2 its media, 3 the group,
 * 4 its mutex, 5 the encoder's active flag, 6 receive_audio, 7
 * receive_video, 99 anything else. */
struct ac_entry {
	unsigned op;
	unsigned a;
	int64_t b;
	int64_t c;
	/* active, the group's started count, LCM and encoder count at that
	 * moment. */
	int64_t encoder_state;
	int64_t group_started;
	int64_t group_state;
};

struct ac_log {
	unsigned count;
	struct ac_entry entries[AC_LOG_MAX];
};

struct ac_run {
	struct ac_log *log;
	struct obs_encoder *encoder;
	struct obs_encoder_group *group;
	char media;
	const struct ac_script *script;
};

static AC_TLS struct ac_run *current_run;

static void ac_receive_audio(void *param, size_t mix_idx, struct audio_data *in)
{
	(void)param;
	(void)mix_idx;
	(void)in;
}

static void ac_receive_video(void *param, struct video_data *frame)
{
	(void)param;
	(void)frame;
}

static unsigned which(const void *ptr)
{
	struct ac_run *run = current_run;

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
	struct ac_run *run = current_run;
	struct ac_log *log = run->log;
	if (log->count < AC_LOG_MAX) {
		struct ac_entry *e = &log->entries[log->count];
		const struct obs_encoder_group *g = run->group;
		e->op = op;
		e->a = a;
		e->b = b;
		e->c = c;
		e->encoder_state = run->encoder->active ? 1 : 0;
		e->group_started = g->num_encoders_started;
		e->group_state = (int64_t)g->frame_rate_divisors_lcm * 100003 + (int64_t)g->encoders.num;
	}
	log->count++;
}

static void record(unsigned op, const void *a, int64_t b, int64_t c)
{
	record_idx(op, which(a), b, c);
}

static int64_t ac_audio_callback_id(void (*callback)(void *param, size_t mix_idx, struct audio_data *data))
{
	return callback == ac_receive_audio ? 6 : 99;
}

static int64_t ac_video_callback_id(void (*callback)(void *param, struct video_data *frame))
{
	return callback == ac_receive_video ? 7 : 99;
}

static int64_t audio_info_id(const struct audio_convert_info *info)
{
	return (int64_t)info->samples_per_sec * 1000 + (int64_t)info->format * 100 + (int64_t)info->speakers * 10 +
	       (info->allow_clipping ? 1 : 0);
}

static int64_t video_info_id(const struct video_scale_info *info)
{
	return (int64_t)info->format * 100000000000LL + (int64_t)info->width * 10000000 + (int64_t)info->height * 1000 +
	       (int64_t)info->range * 10 + (int64_t)info->colorspace;
}

/* The stand-ins both sides call. The info getters log what they were given
 * (the original zeroes it) and fill it as a plugin would. */
static inline void ac_audio_info(const struct obs_encoder *encoder, struct audio_convert_info *info)
{
	record(OP_AUDIO_INFO, encoder, audio_info_id(info), 0);
	info->samples_per_sec = 48000;
	info->format = AUDIO_FORMAT_FLOAT_PLANAR;
	info->speakers = SPEAKERS_STEREO;
	info->allow_clipping = true;
}

static bool ac_connect_audio(audio_t *audio, size_t mix_idx, const struct audio_convert_info *conversion,
			     void (*callback)(void *param, size_t mix_idx, struct audio_data *data), void *param)
{
	record(OP_CONNECT_AUDIO, audio, (int64_t)mix_idx * 100000000 + audio_info_id(conversion),
	       ac_audio_callback_id(callback) * 100 + which(param));
	return true;
}

static inline void ac_video_info(struct obs_encoder *encoder, struct video_scale_info *info)
{
	record(OP_VIDEO_INFO, encoder, video_info_id(info), 0);
	info->format = VIDEO_FORMAT_NV12;
	info->width = 1280;
	info->height = 720;
	info->range = VIDEO_RANGE_PARTIAL;
	info->colorspace = VIDEO_CS_709;
}

static inline bool ac_gpu(const struct obs_encoder *encoder)
{
	record(OP_GPU, encoder, 0, 0);
	return current_run->script->gpu != 0;
}

static bool ac_start_gpu(obs_encoder_t *encoder)
{
	record(OP_START_GPU, encoder, 0, 0);
	return true;
}

static void ac_start_raw(video_t *video, const struct video_scale_info *conversion, uint32_t frame_rate_divisor,
			 void (*callback)(void *param, struct video_data *frame), void *param)
{
	record(OP_START_RAW, video, video_info_id(conversion),
	       (int64_t)frame_rate_divisor * 10000 + ac_video_callback_id(callback) * 100 + which(param));
}

static int ac_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex, 0, 0);
	return 0;
}

static int ac_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex, 0, 0);
	return 0;
}

static void ac_ready(obs_encoder_t *encoder)
{
	record(OP_READY, encoder, 0, 0);
}

static inline void ac_set_bool(volatile bool *ptr, bool val)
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
#define pthread_mutex_lock ac_lock
#define pthread_mutex_unlock ac_unlock
#define os_atomic_set_bool ac_set_bool
#define get_audio_info ac_audio_info
#define get_video_info ac_video_info
#define audio_output_connect ac_connect_audio
#define gpu_encode_available ac_gpu
#define start_gpu_encode ac_start_gpu
#define start_raw_video ac_start_raw
#define receive_audio ac_receive_audio
#define receive_video ac_receive_video
#define add_ready_encoder_group ac_ready
#include "libobs/obs-encoder-add-connection-fields.c.h"

/* The original, on the C decisions. */
bool oracle_obs_encoder_bind_not_audio(int type);
bool oracle_obs_encoder_lifecycle_lcm_unset(uint32_t lcm);
uint32_t oracle_obs_encoder_lifecycle_started_inc(uint32_t started);
bool oracle_obs_encoder_lifecycle_group_ready(uint32_t started, size_t num_encoders);
uint32_t oracle_obs_encoder_group_reconfig_lcm(uint32_t lcm, uint32_t frame_rate_divisor);
#define obs_encoder_bind_not_audio oracle_obs_encoder_bind_not_audio
#define obs_encoder_lifecycle_lcm_unset oracle_obs_encoder_lifecycle_lcm_unset
#define obs_encoder_lifecycle_started_inc oracle_obs_encoder_lifecycle_started_inc
#define obs_encoder_lifecycle_group_ready oracle_obs_encoder_lifecycle_group_ready
#define obs_encoder_group_reconfig_lcm oracle_obs_encoder_group_reconfig_lcm
void oracle_add_connection(struct obs_encoder *encoder);
#define add_connection oracle_add_connection
#include "libobs/obs-encoder-add-connection.c.h"
#undef add_connection

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool audio_as_video;
	bool gpu_ignored;
	bool gpu_inverted;
	bool info_after_gpu;
	bool lcm_unset_two;
	bool lcm_not_taken;
	bool lcm_of_divisor_only;
	bool count_not_stored;
	bool ready_always;
	bool ready_never;
	bool ready_under_lock;
	bool group_unlocked;
	bool active_kept;
	bool active_first;
	bool group_first;
};

static AC_TLS const struct mutant_shape *current_shape;

static void mutant_group(struct obs_encoder *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (!encoder->encoder_group)
		return;
	struct obs_encoder_group *group = encoder->encoder_group;
	if (!m->group_unlocked)
		ac_lock(&group->mutex);
	/* An unset LCM must stay out of lcm() (C's gcd() divides by it), so
	 * the mutant sets it wrong rather than not at all. */
	if (oracle_obs_encoder_lifecycle_lcm_unset(group->frame_rate_divisors_lcm))
		group->frame_rate_divisors_lcm = m->lcm_unset_two ? 2 : 1;
	if (m->lcm_of_divisor_only)
		group->frame_rate_divisors_lcm = encoder->frame_rate_divisor;
	else if (!m->lcm_not_taken)
		group->frame_rate_divisors_lcm = oracle_obs_encoder_group_reconfig_lcm(group->frame_rate_divisors_lcm,
										       encoder->frame_rate_divisor);

	uint32_t started = oracle_obs_encoder_lifecycle_started_inc(group->num_encoders_started);
	if (!m->count_not_stored)
		group->num_encoders_started = started;
	bool ready = m->ready_always  ? true
		     : m->ready_never ? false
				      : oracle_obs_encoder_lifecycle_group_ready(started, group->encoders.num);
	if (ready && m->ready_under_lock)
		ac_ready(encoder);
	if (!m->group_unlocked)
		ac_unlock(&group->mutex);
	if (ready && !m->ready_under_lock)
		ac_ready(encoder);
}

static void mutant_add_connection(struct obs_encoder *encoder)
{
	const struct mutant_shape *m = current_shape;

	if (m->active_first)
		ac_set_bool(&encoder->active, true);
	if (m->group_first)
		mutant_group(encoder);

	bool audio = !oracle_obs_encoder_bind_not_audio((int)encoder->info.type);
	if (m->audio_as_video)
		audio = !audio;
	if (audio) {
		struct audio_convert_info audio_info = {0};
		ac_audio_info(encoder, &audio_info);
		ac_connect_audio(encoder->media, encoder->mixer_idx, &audio_info, ac_receive_audio, encoder);
	} else {
		struct video_scale_info info = {0};
		if (!m->info_after_gpu)
			ac_video_info(encoder, &info);
		bool gpu = m->gpu_ignored ? false : ac_gpu(encoder);
		if (m->info_after_gpu)
			ac_video_info(encoder, &info);
		if (m->gpu_inverted)
			gpu = !gpu;
		if (gpu)
			ac_start_gpu(encoder);
		else
			ac_start_raw(encoder->media, &info, encoder->frame_rate_divisor, ac_receive_video, encoder);
	}

	if (!m->group_first)
		mutant_group(encoder);

	if (!m->active_kept && !m->active_first)
		ac_set_bool(&encoder->active, true);
}

#define AC_MUTANTS 15

static const struct mutant_shape shapes[AC_MUTANTS] = {
	{.audio_as_video = true}, {.gpu_ignored = true},   {.gpu_inverted = true},        {.info_after_gpu = true},
	{.lcm_unset_two = true},  {.lcm_not_taken = true}, {.lcm_of_divisor_only = true}, {.count_not_stored = true},
	{.ready_always = true},   {.ready_never = true},   {.ready_under_lock = true},    {.group_unlocked = true},
	{.active_kept = true},    {.active_first = true},  {.group_first = true},
};

typedef void (*add_fn)(struct obs_encoder *encoder);

/* The Rust owner of a group's members locks through the same recorder. */
static const struct oracle_encoder_group_hooks group_hooks = {ac_lock, ac_unlock};

static void run(struct ac_log *log, add_fn add, const struct ac_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct obs_encoder_group *group = calloc(1, sizeof(*group));
	struct ac_run *state = calloc(1, sizeof(*state));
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
	encoder->frame_rate_divisor = s->divisor;
	encoder->active = false;
	encoder->encoder_group = s->group ? group : NULL;

	group->num_encoders_started = s->started;
	group->frame_rate_divisors_lcm = s->lcm;
	/* Only the count is read; the array stays NULL. */
	group->encoders.num = s->encoders;

	add(encoder);

	record(OP_FIELDS, encoder->encoder_group, 0, 0);

	group->encoders.num = 0;
	oracle_encoder_group_set(NULL);
	current_run = NULL;
	free(state);
	free(group);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ac_log *x, const struct ac_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < AC_LOG_MAX ? x->count : AC_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ac_entry *a = &x->entries[i];
		const struct ac_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c ||
		    a->encoder_state != b->encoder_state || a->group_started != b->group_started ||
		    a->group_state != b->group_state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(add_fn expected, add_fn actual, const struct ac_script *s)
{
	struct ac_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > AC_LOG_MAX || logs[1].count > AC_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_add_connection_probe(add_fn add, const struct ac_script *script);
unsigned oracle_encoder_add_connection_mutants(void);
unsigned oracle_encoder_add_connection_mutant_probe(unsigned index, const struct ac_script *script);
size_t oracle_encoder_add_connection_script_size(void);

/* The original against `add`, the Rust export. */
unsigned oracle_encoder_add_connection_probe(add_fn add, const struct ac_script *script)
{
	return compare(oracle_add_connection, add, script);
}

unsigned oracle_encoder_add_connection_mutants(void)
{
	return AC_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_add_connection_mutant_probe(unsigned index, const struct ac_script *script)
{
	if (index >= AC_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_add_connection, mutant_add_connection, script);
	current_shape = NULL;
	return result;
}

size_t oracle_encoder_add_connection_script_size(void)
{
	return sizeof(struct ac_script);
}

#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
