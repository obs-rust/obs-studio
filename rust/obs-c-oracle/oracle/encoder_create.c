/* Tier 3 (#6612): the unchanged obs_video_encoder_create(),
 * obs_audio_encoder_create() and create_encoder() of
 * libobs/obs-encoder-create.c.h, renamed oracle_*, against the Rust exports.
 *
 * Both run against the same stand-ins: a registered video or audio type or
 * an unknown id, deprecated or not, an init that succeeds or fails, NULL or
 * set id, name, settings and hotkey data, and a range of mixer indexes. The
 * exports reach them through the production adapter
 * (libobs/obs-encoder-create-fields.c.h, compiled here under its own names,
 * the one definition of each step in the oracle library). Every call that
 * leaves the unit is a recording stand-in shared by both sides: the type
 * lookup, the allocation, the id copy, the shared init (with every argument
 * and the encoder's state at that moment), the failure path's destroy, the
 * module lookup, the serial, the control block (with its object and
 * destroy) and the list insertion (with the list). Each log line goes
 * through a recording log handler, with its level and formatted text. After
 * the call the log gets the returned pointer and the encoder's fields.
 * Planted mutants of the original run through the same probe. Nothing is
 * really freed or listed: the stand-ins only record, and the probe frees its
 * own allocations. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define EC_TLS __declspec(thread)
#else
#define EC_TLS _Thread_local
#endif

#define EC_LOG_MAX 32

enum ec_op {
	OP_LOG = 1,
	OP_FIND,
	OP_ALLOC,
	OP_STRDUP,
	OP_INIT,
	OP_INIT_STATE,
	OP_DESTROY,
	OP_MODULE,
	OP_SERIAL,
	OP_CONTROL,
	OP_INSERT,
	OP_STATE,
};

/* The call as the Rust test passes it. */
struct ec_script {
	uint8_t registered;
	/* The registered type: 0 audio, 1 video. */
	uint8_t info_type;
	/* 0: no caps; 1: deprecated; 2: other caps; 3: deprecated and others. */
	uint8_t caps;
	uint8_t init_fails;
	/* 0: the video constructor; 1: the audio one. */
	uint8_t audio;
	uint8_t settings;
	uint8_t hotkey;
	/* Bit 0: a NULL id; bit 1: a NULL name. */
	uint8_t nulls;
	uint64_t mixer_idx;
};

struct ec_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct ec_log {
	unsigned count;
	struct ec_entry entries[EC_LOG_MAX];
};

struct ec_run {
	struct ec_log *log;
	const struct ec_script *script;
	struct obs_encoder_info info;
	struct obs_encoder *encoder;
	char *id_copy;
	bool listed;
	bool control;
};

static EC_TLS struct ec_run *current_run;

static const char ec_id[] = "ec_encoder";
static const char ec_name[] = "ec %s name";
static char ec_settings;
static char ec_hotkey;
static char ec_module;
static struct obs_core ec_core;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct ec_log *log = current_run->log;
	if (log->count < EC_LOG_MAX) {
		struct ec_entry *e = &log->entries[log->count];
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
static void ec_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void ec_log_handler(int level, const char *format, va_list args, void *param)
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
	if (base && p >= base && p < base + sizeof(struct obs_encoder))
		return (int64_t)(p - base);
	return -1;
}

static bool is_encoder(const void *p)
{
	return p && p == (const void *)current_run->encoder;
}

static int64_t id_kind(const char *id)
{
	return id == NULL                                           ? 0
	       : id == ec_id                                        ? 1
	       : current_run->id_copy && id == current_run->id_copy ? 2
								    : 3;
}

/* The encoder's info as a number: the id, the type, the create callback. */
static int64_t info_state(const struct obs_encoder_info *info)
{
	return id_kind(info->id) | (int64_t)info->type << 4 | (int64_t)(info->caps & 0xff) << 8 |
	       (int64_t)(info->get_name == current_run->info.get_name && info->get_name) << 16;
}

static struct obs_encoder_info *ec_find_encoder(const char *id)
{
	record(OP_FIND, id == ec_id, 0);
	return current_run->script->registered ? &current_run->info : NULL;
}

static void *ec_bzalloc(size_t size)
{
	record(OP_ALLOC, size == sizeof(struct obs_encoder), 0);
	current_run->encoder = calloc(1, size);
	if (!current_run->encoder)
		abort();
	return current_run->encoder;
}

static char *ec_bstrdup(const char *str)
{
	record(OP_STRDUP, str == ec_id, 0);
	size_t len = strlen(str);
	current_run->id_copy = calloc(1, len + 1);
	if (!current_run->id_copy)
		abort();
	memcpy(current_run->id_copy, str, len);
	return current_run->id_copy;
}

/* init_encoder(), static in obs-encoder-init-fields.c.h: the original's and
 * the adapter's forward declarations both resolve to this one. */
static bool init_encoder(struct obs_encoder *encoder, const char *name, obs_data_t *settings, obs_data_t *hotkey_data)
{
	const struct ec_script *s = current_run->script;
	int64_t args = (int64_t)is_encoder(encoder) | (int64_t)(name == ec_name) << 1 |
		       (int64_t)(settings == (s->settings ? (obs_data_t *)&ec_settings : NULL)) << 2 |
		       (int64_t)(hotkey_data == (s->hotkey ? (obs_data_t *)&ec_hotkey : NULL)) << 3;
	record(OP_INIT, args, (int64_t)encoder->mixer_idx);
	record(OP_INIT_STATE, info_state(&encoder->info) | (int64_t)encoder->owns_info_id << 20,
	       info_state(&encoder->orig_info) | (int64_t)current_run->listed << 20);
	return !s->init_fails;
}

static void ec_destroy(obs_encoder_t *encoder)
{
	record(OP_DESTROY, is_encoder(encoder), 0);
}

static obs_module_t *ec_get_module(const char *id)
{
	record(OP_MODULE, id == current_run->info.id, 0);
	return (obs_module_t *)&ec_module;
}

static long ec_inc_long(volatile long *val)
{
	(void)val;
	record(OP_SERIAL, current_run->control, current_run->listed);
	return 41;
}

static void ec_init_control(struct obs_context_data *context, void *object, obs_destroy_cb destroy)
{
	record(OP_CONTROL, offset_of(context), is_encoder(object) | (destroy == (obs_destroy_cb)ec_destroy ? 2 : 0));
	current_run->control = true;
}

static void ec_context_insert(struct obs_context_data *context, pthread_mutex_t *mutex, void *first)
{
	record(OP_INSERT, offset_of(context),
	       (mutex == &ec_core.data.encoders_mutex) | (first == (void *)&ec_core.data.first_encoder ? 2 : 0));
	current_run->listed = true;
}

#define find_encoder ec_find_encoder
#define bzalloc ec_bzalloc
#define bstrdup ec_bstrdup
#define obs_encoder_destroy ec_destroy
#define obs_encoder_get_module ec_get_module
#define os_atomic_inc_long ec_inc_long
#define obs_context_init_control ec_init_control
#define obs_context_data_insert ec_context_insert
#define obs (&ec_core)

/* The production adapter the Rust exports call, under its real names. */
#include "libobs/obs-encoder-create-fields.c.h"

/* The original. */
#define create_encoder oracle_create_encoder
#define obs_video_encoder_create oracle_obs_video_encoder_create
#define obs_audio_encoder_create oracle_obs_audio_encoder_create
struct obs_encoder *oracle_create_encoder(const char *id, enum obs_encoder_type type, const char *name,
					  obs_data_t *settings, size_t mixer_idx, obs_data_t *hotkey_data);
obs_encoder_t *oracle_obs_video_encoder_create(const char *id, const char *name, obs_data_t *settings,
					       obs_data_t *hotkey_data);
obs_encoder_t *oracle_obs_audio_encoder_create(const char *id, const char *name, obs_data_t *settings,
					       size_t mixer_idx, obs_data_t *hotkey_data);
#include "libobs/obs-encoder-create.c.h"
#undef obs_audio_encoder_create
#undef obs_video_encoder_create
#undef create_encoder

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool name_unchecked;
	bool type_unchecked;
	bool alloc_before_find;
	bool mixer_dropped;
	bool video_takes_mixer;
	bool not_found_silent;
	bool unknown_borrows_id;
	bool unknown_keeps_type;
	bool orig_not_copied;
	bool init_failure_kept;
	bool failure_not_destroyed;
	bool no_owner;
	bool serial_after_insert;
	bool no_control;
	bool divisor_for_audio;
	bool created_after_deprecated;
	bool deprecated_ignored;
};

static EC_TLS const struct mutant_shape *current_shape;

static struct obs_encoder *mutant_engine(const char *id, enum obs_encoder_type type, const char *name,
					 obs_data_t *settings, size_t mixer_idx, obs_data_t *hotkey_data)
{
	const struct mutant_shape *m = current_shape;
	struct obs_encoder *encoder;
	struct obs_encoder_info *ei = NULL;

	if (!m->alloc_before_find) {
		ei = find_encoder(id);
		if (ei && ei->type != type && !m->type_unchecked)
			return NULL;
	}

	encoder = bzalloc(sizeof(struct obs_encoder));
	if (m->alloc_before_find) {
		ei = find_encoder(id);
		if (ei && ei->type != type && !m->type_unchecked)
			return NULL;
	}
	encoder->mixer_idx = m->mixer_dropped ? 0 : mixer_idx;

	if (!ei) {
		if (!m->not_found_silent)
			blog(LOG_ERROR, "Encoder ID '%s' not found", id);

		encoder->info.id = m->unknown_borrows_id ? id : bstrdup(id);
		if (!m->unknown_keeps_type)
			encoder->info.type = type;
		encoder->owns_info_id = !m->unknown_borrows_id;
		if (!m->orig_not_copied)
			encoder->orig_info = encoder->info;
	} else {
		encoder->info = *ei;
		if (!m->orig_not_copied)
			encoder->orig_info = *ei;
	}

	if (!init_encoder(encoder, name, settings, hotkey_data) && !m->init_failure_kept) {
		blog(LOG_ERROR, "creating encoder '%s' (%s) failed", name, id);
		if (!m->failure_not_destroyed)
			obs_encoder_destroy(encoder);
		return NULL;
	}

	if (ei && !m->no_owner)
		encoder->context.owner = obs_encoder_get_module(ei->id);

	static volatile long mutant_serials = 0;
	if (!m->serial_after_insert)
		encoder->profiler_serial = (uint64_t)(unsigned long)os_atomic_inc_long(&mutant_serials);

	if (!m->no_control)
		obs_context_init_control(&encoder->context, encoder, (obs_destroy_cb)obs_encoder_destroy);
	obs_context_data_insert(&encoder->context, &obs->data.encoders_mutex, &obs->data.first_encoder);
	if (m->serial_after_insert)
		encoder->profiler_serial = (uint64_t)(unsigned long)os_atomic_inc_long(&mutant_serials);

	if (type == OBS_ENCODER_VIDEO || m->divisor_for_audio)
		encoder->frame_rate_divisor = 1;

	if (!m->created_after_deprecated)
		blog(LOG_DEBUG, "encoder '%s' (%s) created", name, id);

	if (ei && ei->caps & OBS_ENCODER_CAP_DEPRECATED && !m->deprecated_ignored)
		blog(LOG_WARNING, "Encoder ID '%s' is deprecated and may be removed in a future version.", id);

	if (m->created_after_deprecated)
		blog(LOG_DEBUG, "encoder '%s' (%s) created", name, id);

	return encoder;
}

static obs_encoder_t *mutant_video(const char *id, const char *name, obs_data_t *settings, obs_data_t *hotkey_data)
{
	if ((!name && !current_shape->name_unchecked) || !id)
		return NULL;
	return mutant_engine(id, OBS_ENCODER_VIDEO, name, settings, current_shape->video_takes_mixer ? 7 : 0,
			     hotkey_data);
}

static obs_encoder_t *mutant_audio(const char *id, const char *name, obs_data_t *settings, size_t mixer_idx,
				   obs_data_t *hotkey_data)
{
	if ((!name && !current_shape->name_unchecked) || !id)
		return NULL;
	return mutant_engine(id, OBS_ENCODER_AUDIO, name, settings, mixer_idx, hotkey_data);
}

#undef obs
#undef obs_context_data_insert
#undef obs_context_init_control
#undef os_atomic_inc_long
#undef obs_encoder_get_module
#undef obs_encoder_destroy
#undef bstrdup
#undef bzalloc
#undef find_encoder

#define EC_MUTANTS 17

static const struct mutant_shape shapes[EC_MUTANTS] = {
	{.name_unchecked = true},
	{.type_unchecked = true},
	{.alloc_before_find = true},
	{.mixer_dropped = true},
	{.video_takes_mixer = true},
	{.not_found_silent = true},
	{.unknown_borrows_id = true},
	{.unknown_keeps_type = true},
	{.orig_not_copied = true},
	{.init_failure_kept = true},
	{.failure_not_destroyed = true},
	{.no_owner = true},
	{.serial_after_insert = true},
	{.no_control = true},
	{.divisor_for_audio = true},
	{.created_after_deprecated = true},
	{.deprecated_ignored = true},
};

typedef obs_encoder_t *(*video_fn)(const char *id, const char *name, obs_data_t *settings, obs_data_t *hotkey_data);
typedef obs_encoder_t *(*audio_fn)(const char *id, const char *name, obs_data_t *settings, size_t mixer_idx,
				   obs_data_t *hotkey_data);

static const char *ec_type_name(void *type_data)
{
	(void)type_data;
	return "ec";
}

static int64_t pointer_kind(const void *p, const void *expected)
{
	return p == NULL ? 0 : p == expected ? 1 : 2;
}

static void run(struct ec_log *log, video_fn video, audio_fn audio, const struct ec_script *s)
{
	struct ec_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->log = log;
	state->script = s;
	state->info.id = ec_id;
	state->info.type = s->info_type ? OBS_ENCODER_VIDEO : OBS_ENCODER_AUDIO;
	state->info.caps = (s->caps & 1 ? OBS_ENCODER_CAP_DEPRECATED : 0) |
			   (s->caps & 2 ? OBS_ENCODER_CAP_ROI | OBS_ENCODER_CAP_SCALING : 0);
	state->info.get_name = ec_type_name;
	current_run = state;

	const char *id = s->nulls & 1 ? NULL : ec_id;
	const char *name = s->nulls & 2 ? NULL : ec_name;
	obs_data_t *settings = s->settings ? (obs_data_t *)&ec_settings : NULL;
	obs_data_t *hotkey = s->hotkey ? (obs_data_t *)&ec_hotkey : NULL;

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(ec_log_handler, NULL);
	obs_encoder_t *returned = s->audio ? audio(id, name, settings, (size_t)s->mixer_idx, hotkey)
					   : video(id, name, settings, hotkey);
	base_set_log_handler(saved_handler, saved_param);

	struct obs_encoder *encoder = state->encoder;
	record(OP_STATE, returned == NULL ? 0 : is_encoder(returned) ? 1 : 2, state->listed);
	if (encoder) {
		record(OP_STATE, info_state(&encoder->info) | (int64_t)encoder->owns_info_id << 20,
		       info_state(&encoder->orig_info));
		record(OP_STATE, (int64_t)encoder->mixer_idx, encoder->frame_rate_divisor);
		record(OP_STATE, pointer_kind(encoder->context.owner, &ec_module), (int64_t)encoder->profiler_serial);
	}

	current_run = NULL;
	free(state->id_copy);
	free(state->encoder);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ec_log *x, const struct ec_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < EC_LOG_MAX ? x->count : EC_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ec_entry *a = &x->entries[i];
		const struct ec_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(video_fn expected_video, audio_fn expected_audio, video_fn actual_video,
			audio_fn actual_audio, const struct ec_script *s)
{
	struct ec_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected_video, expected_audio, s);
	run(&logs[1], actual_video, actual_audio, s);
	unsigned result = 0;
	if (logs[0].count > EC_LOG_MAX || logs[1].count > EC_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_create_probe(video_fn video, audio_fn audio, const struct ec_script *script);
unsigned oracle_encoder_create_mutants(void);
unsigned oracle_encoder_create_mutant_probe(unsigned index, const struct ec_script *script);
size_t oracle_encoder_create_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_encoder_create_script_size(void)
{
	return sizeof(struct ec_script);
}

/* The original against the Rust exports. */
unsigned oracle_encoder_create_probe(video_fn video, audio_fn audio, const struct ec_script *script)
{
	return compare(oracle_obs_video_encoder_create, oracle_obs_audio_encoder_create, video, audio, script);
}

unsigned oracle_encoder_create_mutants(void)
{
	return EC_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_create_mutant_probe(unsigned index, const struct ec_script *script)
{
	if (index >= EC_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_video_encoder_create, oracle_obs_audio_encoder_create, mutant_video,
				  mutant_audio, script);
	current_shape = NULL;
	return result;
}
