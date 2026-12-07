/* Tier 3 (#6268): the unchanged obs_output_create() of
 * libobs/obs-output-create.c.h, renamed oracle_*, against the Rust export.
 *
 * Both run against the same stand-ins: a registered type or an unknown id,
 * an encoded or raw type, with or without get_defaults, a plugin create
 * that gives data or NULL, NULL or set settings and hotkey data, and each
 * of the seven init steps failing (four mutexes, the stopping event, the
 * context, the reconnect event). The export reaches them through the
 * production adapter (libobs/obs-output-create-fields.c.h, compiled here
 * under its own names, the one definition of each step in the oracle
 * library). flag_encoded() is obs-output.c.h's, copied. Every call that
 * leaves the unit is a recording stand-in shared by both sides: the type
 * lookup, the allocation, every mutex and event init (with its field), the
 * context init (with every argument), the signal table (hashed), the event
 * signal, the id copy, the module lookup, core video and audio, the
 * defaults (with the settings), rand_float(), the control block (with its
 * object and destroy), the serial, the list insertion (with the list), the
 * plugin's create (with its settings and the output's state at that
 * moment) and the failure path's destroy. Each log line goes through a
 * recording log handler, with its level and formatted text. After the call
 * the log gets the returned pointer and the output's fields. Planted
 * mutants of the original run through the same probe. Nothing is really
 * freed or listed: the stand-ins only record, and the probe frees its own
 * allocations. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define OC_TLS __declspec(thread)
#else
#define OC_TLS _Thread_local
#endif

#define OC_LOG_MAX 64

enum oc_op {
	OP_LOG = 1,
	OP_FIND,
	OP_ALLOC,
	OP_MUTEX_INIT,
	OP_EVENT_INIT,
	OP_CONTEXT_INIT,
	OP_SIGNALS,
	OP_EVENT_SIGNAL,
	OP_STRDUP,
	OP_MODULE,
	OP_VIDEO,
	OP_AUDIO,
	OP_DEFAULTS,
	OP_RAND,
	OP_CONTROL,
	OP_SERIAL,
	OP_INSERT,
	OP_CREATE,
	OP_DESTROY,
	OP_STATE,
};

/* Which init step fails (0: none). */
enum oc_fail {
	FAIL_NONE,
	FAIL_INTERLEAVED,
	FAIL_DELAY,
	FAIL_PAUSE,
	FAIL_PKT_CALLBACKS,
	FAIL_STOPPING,
	FAIL_CONTEXT,
	FAIL_RECONNECT,
};

/* The call as the Rust test passes it. */
struct oc_script {
	uint8_t registered;
	uint8_t encoded;
	uint8_t defaults;
	uint8_t data;
	uint8_t fail;
	uint8_t settings;
	uint8_t hotkey;
	uint8_t spare;
	uint32_t rand_bits;
	uint32_t spare2;
};

struct oc_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct oc_log {
	unsigned count;
	struct oc_entry entries[OC_LOG_MAX];
};

struct oc_run {
	struct oc_log *log;
	const struct oc_script *script;
	struct obs_output_info info;
	struct obs_output *output;
	char *id_copy;
	unsigned mutex_inits;
	bool listed;
	bool control;
};

static OC_TLS struct oc_run *current_run;

static const char oc_id[] = "oc_output";
static const char oc_name[] = "oc %s name";
static char oc_settings;
static char oc_hotkey;
static char oc_context_settings;
static char oc_signals;
static char oc_stopping_event;
static char oc_reconnect_event;
static char oc_module;
static char oc_video;
static char oc_audio;
static char oc_plugin_data;
static struct obs_core oc_core;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct oc_log *log = current_run->log;
	if (log->count < OC_LOG_MAX) {
		struct oc_entry *e = &log->entries[log->count];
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
static void oc_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void oc_log_handler(int level, const char *format, va_list args, void *param)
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
	if (base && p >= base && p < base + sizeof(struct obs_output))
		return (int64_t)(p - base);
	return -1;
}

static bool is_output(const void *p)
{
	return p && p == (const void *)current_run->output;
}

static const struct obs_output_info *oc_find_output(const char *id)
{
	record(OP_FIND, id == oc_id, 0);
	return current_run->script->registered ? &current_run->info : NULL;
}

static void *oc_bzalloc(size_t size)
{
	record(OP_ALLOC, size == sizeof(struct obs_output), 0);
	current_run->output = calloc(1, size);
	if (!current_run->output)
		abort();
	return current_run->output;
}

static int oc_mutex_init(pthread_mutex_t *mutex, const pthread_mutexattr_t *attr)
{
	record(OP_MUTEX_INIT, offset_of(mutex), attr == NULL);
	current_run->mutex_inits++;
	return current_run->mutex_inits == current_run->script->fail ? -1 : 0;
}

static int oc_event_init(os_event_t **event, enum os_event_type type)
{
	struct obs_output *output = current_run->output;
	bool reconnect = event == &output->reconnect_stop_event;
	record(OP_EVENT_INIT, offset_of(event), type);
	if (current_run->script->fail == (reconnect ? FAIL_RECONNECT : FAIL_STOPPING))
		return -1;
	*event = (os_event_t *)(reconnect ? &oc_reconnect_event : &oc_stopping_event);
	return 0;
}

static int oc_event_signal(os_event_t *event)
{
	int64_t which = event == (os_event_t *)&oc_stopping_event    ? 1
			: event == (os_event_t *)&oc_reconnect_event ? 2
								     : 0;
	record(OP_EVENT_SIGNAL, which, 0);
	return 0;
}

static bool oc_context_data_init(struct obs_context_data *context, enum obs_obj_type type, obs_data_t *settings,
				 const char *name, const char *uuid, obs_data_t *hotkey_data, bool private)
{
	const struct oc_script *s = current_run->script;
	int64_t args = (int64_t)type | (int64_t)(settings == (s->settings ? (obs_data_t *)&oc_settings : NULL)) << 8 |
		       (int64_t)(name == oc_name) << 9 | (int64_t)(uuid == NULL) << 10 |
		       (int64_t)(hotkey_data == (s->hotkey ? (obs_data_t *)&oc_hotkey : NULL)) << 11 |
		       (int64_t)private << 12;
	record(OP_CONTEXT_INIT, offset_of(context), args);
	if (s->fail == FAIL_CONTEXT)
		return false;
	context->settings = (obs_data_t *)&oc_context_settings;
	context->signals = (signal_handler_t *)&oc_signals;
	return true;
}

static bool oc_add_array(signal_handler_t *handler, const char **signal_decls)
{
	uint64_t hash = 0;
	for (size_t i = 0; signal_decls[i]; i++)
		hash = hash * 31 + (uint64_t)text_hash(signal_decls[i]) + i;
	record(OP_SIGNALS, handler == (signal_handler_t *)&oc_signals, (int64_t)(hash >> 1));
	return true;
}

static char *oc_bstrdup(const char *str)
{
	record(OP_STRDUP, str == oc_id, 0);
	size_t len = strlen(str);
	current_run->id_copy = calloc(1, len + 1);
	if (!current_run->id_copy)
		abort();
	memcpy(current_run->id_copy, str, len);
	return current_run->id_copy;
}

static obs_module_t *oc_get_module(const char *id)
{
	record(OP_MODULE, id == current_run->info.id, 0);
	return (obs_module_t *)&oc_module;
}

static video_t *oc_get_video(void)
{
	record(OP_VIDEO, 0, 0);
	return (video_t *)&oc_video;
}

static audio_t *oc_get_audio(void)
{
	record(OP_AUDIO, 0, 0);
	return (audio_t *)&oc_audio;
}

static void oc_get_defaults(obs_data_t *settings)
{
	record(OP_DEFAULTS, settings == (obs_data_t *)&oc_context_settings, 0);
}

static float oc_rand_float(int positive_only)
{
	record(OP_RAND, positive_only, 0);
	float value;
	memcpy(&value, &current_run->script->rand_bits, sizeof(value));
	return value;
}

static void oc_destroy(obs_output_t *output)
{
	record(OP_DESTROY, is_output(output), 0);
}

static void oc_init_control(struct obs_context_data *context, void *object, obs_destroy_cb destroy)
{
	record(OP_CONTROL, offset_of(context), is_output(object) | (destroy == (obs_destroy_cb)oc_destroy ? 2 : 0));
	current_run->control = true;
}

static long oc_inc_long(volatile long *val)
{
	(void)val;
	record(OP_SERIAL, 0, 0);
	return 41;
}

static void oc_context_insert(struct obs_context_data *context, pthread_mutex_t *mutex, void *first)
{
	record(OP_INSERT, offset_of(context),
	       (mutex == &oc_core.data.outputs_mutex) | (first == (void *)&oc_core.data.first_output ? 2 : 0));
	current_run->listed = true;
}

static void *oc_plugin_create(obs_data_t *settings, obs_output_t *output)
{
	int64_t state = is_output(output) | (output->valid ? 2 : 0) | (current_run->listed ? 4 : 0) |
			(current_run->control ? 8 : 0) | (output->info.create == oc_plugin_create ? 16 : 0);
	record(OP_CREATE, settings == (obs_data_t *)&oc_context_settings, state);
	return current_run->script->data ? &oc_plugin_data : NULL;
}

/* obs-output.c.h's, copied. */
static inline bool flag_encoded(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
}

/* The build maps os_event_* (and, for the w32-pthreads targets, pthread_*)
 * to oracle_* on the command line. */
#undef os_event_init
#undef os_event_signal
#undef pthread_mutex_init
#define find_output oc_find_output
#define bzalloc oc_bzalloc
#define pthread_mutex_init oc_mutex_init
#define os_event_init oc_event_init
#define os_event_signal oc_event_signal
#define obs_context_data_init oc_context_data_init
#define signal_handler_add_array oc_add_array
#define bstrdup oc_bstrdup
#define obs_output_get_module oc_get_module
#define obs_get_video oc_get_video
#define obs_get_audio oc_get_audio
#define rand_float oc_rand_float
#define obs_output_destroy oc_destroy
#define obs_context_init_control oc_init_control
#define os_atomic_inc_long oc_inc_long
#define obs_context_data_insert oc_context_insert
#define obs (&oc_core)

/* The production adapter the Rust export calls, under its real names. Its
 * signal table is renamed out of the original's way. */
#define output_signals oc_adapter_output_signals
#include "libobs/obs-output-create-fields.c.h"
#undef output_signals

/* The original. */
obs_output_t *oracle_obs_output_create(const char *id, const char *name, obs_data_t *settings, obs_data_t *hotkey_data);
#define obs_output_create oracle_obs_output_create
#include "libobs/obs-output-create.c.h"
#undef obs_output_create

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool alloc_before_find;
	bool mutexes_swapped;
	bool context_failure_ignored;
	bool no_signal;
	bool not_found_keeps_id;
	bool no_owner;
	bool media_ignores_flag;
	bool audio_before_video;
	bool no_defaults;
	bool reconnect_failure_kept;
	bool not_valid;
	bool serial_after_insert;
	bool plugin_before_insert;
	bool no_failed_line;
	bool created_before_failed;
	bool signal_before_context;
};

static OC_TLS const struct mutant_shape *current_shape;

#define RECONNECT_RETRY_BASE_EXP 1.5f

static obs_output_t *mutant_create(const char *id, const char *name, obs_data_t *settings, obs_data_t *hotkey_data)
{
	const struct mutant_shape *m = current_shape;
	const struct obs_output_info *info = NULL;
	struct obs_output *output;

	if (!m->alloc_before_find)
		info = find_output(id);
	output = bzalloc(sizeof(struct obs_output));
	if (m->alloc_before_find)
		info = find_output(id);
	pthread_mutex_init_value(&output->interleaved_mutex);
	pthread_mutex_init_value(&output->delay_mutex);
	pthread_mutex_init_value(&output->pause.mutex);
	pthread_mutex_init_value(&output->pkt_callbacks_mutex);

	if (m->mutexes_swapped) {
		if (pthread_mutex_init(&output->delay_mutex, NULL) != 0)
			goto fail;
		if (pthread_mutex_init(&output->interleaved_mutex, NULL) != 0)
			goto fail;
	} else {
		if (pthread_mutex_init(&output->interleaved_mutex, NULL) != 0)
			goto fail;
		if (pthread_mutex_init(&output->delay_mutex, NULL) != 0)
			goto fail;
	}
	if (pthread_mutex_init(&output->pause.mutex, NULL) != 0)
		goto fail;
	if (pthread_mutex_init(&output->pkt_callbacks_mutex, NULL) != 0)
		goto fail;
	if (os_event_init(&output->stopping_event, OS_EVENT_TYPE_MANUAL) != 0)
		goto fail;
	if (m->signal_before_context)
		os_event_signal(output->stopping_event);
	if (!init_output_handlers(output, name, settings, hotkey_data) && !m->context_failure_ignored)
		goto fail;

	if (!m->no_signal && !m->signal_before_context)
		os_event_signal(output->stopping_event);

	if (!info) {
		blog(LOG_ERROR, "Output ID '%s' not found", id);
		output->info.id = m->not_found_keeps_id ? id : bstrdup(id);
		output->owns_info_id = !m->not_found_keeps_id;
	} else {
		output->info = *info;
		if (!m->no_owner)
			output->context.owner = obs_output_get_module(info->id);
	}
	if (m->media_ignores_flag || !flag_encoded(output)) {
		if (m->audio_before_video) {
			output->audio = obs_get_audio();
			output->video = obs_get_video();
		} else {
			output->video = obs_get_video();
			output->audio = obs_get_audio();
		}
	}
	if (output->info.get_defaults && !m->no_defaults)
		output->info.get_defaults(output->context.settings);

	if (os_event_init(&output->reconnect_stop_event, OS_EVENT_TYPE_MANUAL) != 0 && !m->reconnect_failure_kept)
		goto fail;

	output->reconnect_retry_sec = 2;
	output->reconnect_retry_max = 20;
	output->reconnect_retry_exp = RECONNECT_RETRY_BASE_EXP + (rand_float(0) * 0.05f);
	output->valid = !m->not_valid;

	obs_context_init_control(&output->context, output, (obs_destroy_cb)obs_output_destroy);
	static volatile long mutant_serials = 0;
	if (!m->serial_after_insert)
		output->profiler_serial = (uint64_t)(unsigned long)os_atomic_inc_long(&mutant_serials);

	if (info && m->plugin_before_insert)
		output->context.data = info->create(output->context.settings, output);

	obs_context_data_insert(&output->context, &obs->data.outputs_mutex, &obs->data.first_output);
	if (m->serial_after_insert)
		output->profiler_serial = (uint64_t)(unsigned long)os_atomic_inc_long(&mutant_serials);

	if (info && !m->plugin_before_insert)
		output->context.data = info->create(output->context.settings, output);
	if (m->created_before_failed)
		blog(LOG_DEBUG, "output '%s' (%s) created", name, id);
	if (!output->context.data && !m->no_failed_line)
		blog(LOG_ERROR, "Failed to create output '%s'!", name);

	if (!m->created_before_failed)
		blog(LOG_DEBUG, "output '%s' (%s) created", name, id);
	return output;

fail:
	obs_output_destroy(output);
	return NULL;
}

#undef RECONNECT_RETRY_BASE_EXP
#undef obs
#undef obs_context_data_insert
#undef os_atomic_inc_long
#undef obs_context_init_control
#undef obs_output_destroy
#undef rand_float
#undef obs_get_audio
#undef obs_get_video
#undef obs_output_get_module
#undef bstrdup
#undef signal_handler_add_array
#undef obs_context_data_init
#undef os_event_signal
#undef os_event_init
#undef pthread_mutex_init
#undef bzalloc
#undef find_output

#define OC_MUTANTS 16

static const struct mutant_shape shapes[OC_MUTANTS] = {
	{.alloc_before_find = true},
	{.mutexes_swapped = true},
	{.context_failure_ignored = true},
	{.no_signal = true},
	{.not_found_keeps_id = true},
	{.no_owner = true},
	{.media_ignores_flag = true},
	{.audio_before_video = true},
	{.no_defaults = true},
	{.reconnect_failure_kept = true},
	{.not_valid = true},
	{.serial_after_insert = true},
	{.plugin_before_insert = true},
	{.no_failed_line = true},
	{.created_before_failed = true},
	{.signal_before_context = true},
};

typedef obs_output_t *(*create_fn)(const char *id, const char *name, obs_data_t *settings, obs_data_t *hotkey_data);

static int64_t pointer_kind(const void *p, const void *expected)
{
	return p == NULL ? 0 : p == expected ? 1 : 2;
}

static void run(struct oc_log *log, create_fn fn, const struct oc_script *s)
{
	struct oc_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->log = log;
	state->script = s;
	state->info.id = oc_id;
	state->info.flags = s->encoded ? OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO : OBS_OUTPUT_AV;
	state->info.create = oc_plugin_create;
	state->info.get_defaults = s->defaults ? oc_get_defaults : NULL;
	current_run = state;

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(oc_log_handler, NULL);
	obs_output_t *returned = fn(oc_id, oc_name, s->settings ? (obs_data_t *)&oc_settings : NULL,
				    s->hotkey ? (obs_data_t *)&oc_hotkey : NULL);
	base_set_log_handler(saved_handler, saved_param);

	struct obs_output *output = state->output;
	record(OP_STATE, returned == NULL ? 0 : is_output(returned) ? 1 : 2, state->listed);
	if (output) {
		int64_t id_kind = output->info.id == NULL                               ? 0
				  : output->info.id == oc_id                            ? 1
				  : state->id_copy && output->info.id == state->id_copy ? 2
											: 3;
		record(OP_STATE, id_kind, output->owns_info_id);
		record(OP_STATE, output->info.create == oc_plugin_create, (int64_t)output->info.flags);
		int64_t defaults_kind = output->info.get_defaults == NULL              ? 0
					: output->info.get_defaults == oc_get_defaults ? 1
										       : 2;
		record(OP_STATE, defaults_kind, pointer_kind(output->context.owner, &oc_module));
		record(OP_STATE, pointer_kind(output->video, &oc_video), pointer_kind(output->audio, &oc_audio));
		uint32_t exp_bits;
		memcpy(&exp_bits, &output->reconnect_retry_exp, sizeof(exp_bits));
		record(OP_STATE, (int64_t)output->reconnect_retry_sec << 32 | (uint32_t)output->reconnect_retry_max,
		       exp_bits);
		record(OP_STATE, output->valid, (int64_t)output->profiler_serial);
		record(OP_STATE, pointer_kind(output->context.data, &oc_plugin_data),
		       pointer_kind(output->stopping_event, &oc_stopping_event) |
			       pointer_kind(output->reconnect_stop_event, &oc_reconnect_event) << 2);
	}

	current_run = NULL;
	free(state->id_copy);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct oc_log *x, const struct oc_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < OC_LOG_MAX ? x->count : OC_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct oc_entry *a = &x->entries[i];
		const struct oc_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(create_fn expected, create_fn actual, const struct oc_script *s)
{
	struct oc_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > OC_LOG_MAX || logs[1].count > OC_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_create_probe(create_fn actual, const struct oc_script *script);
unsigned oracle_output_create_mutants(void);
unsigned oracle_output_create_mutant_probe(unsigned index, const struct oc_script *script);
size_t oracle_output_create_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_create_script_size(void)
{
	return sizeof(struct oc_script);
}

/* The original against the Rust export `actual`. */
unsigned oracle_output_create_probe(create_fn actual, const struct oc_script *script)
{
	return compare(oracle_obs_output_create, actual, script);
}

unsigned oracle_output_create_mutants(void)
{
	return OC_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_create_mutant_probe(unsigned index, const struct oc_script *script)
{
	if (index >= OC_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_create, mutant_create, script);
	current_shape = NULL;
	return result;
}
