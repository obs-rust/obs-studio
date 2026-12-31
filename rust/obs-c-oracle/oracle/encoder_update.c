/* Tier 3 (#6329): the unchanged obs_encoder_update() of
 * libobs/obs-encoder-update.c.h, renamed oracle_obs_encoder_update(),
 * against the Rust export.
 *
 * Both run on the same real-layout encoder and group, with real obs_data
 * settings (both merge through the same obs_data_apply()), through the same
 * recording stand-ins for the group mutex, the reconfigure copies and the
 * plugin's update callback; the export reaches them through the production
 * adapter (libobs/obs-encoder-update-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). The
 * original asks the C decision of oracle/encoder_group_reconfig.c. Each
 * stand-in call is logged with its arguments and the encoder's and group's
 * fields at that moment; after the call the log gets those fields again. A
 * callback may update the same encoder again through the function under
 * test. Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_group.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define EU_TLS __declspec(thread)
#else
#define EU_TLS _Thread_local
#endif

#define EU_LOG_MAX 40

enum eu_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_RECONFIG_GET,
	OP_RECONFIG_SET,
	OP_CALLBACK,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct eu_script {
	/* context.data is set. */
	uint8_t data;
	/* info.update is set. */
	uint8_t update;
	/* The active flag. */
	uint8_t active;
	/* The encoder is in a group. */
	uint8_t group;
	/* reconfigure_requested before the call. */
	uint8_t requested;
	/* The callback updates the encoder again, once, with bitrate 3000. */
	uint8_t reenter;
	/* The incoming settings are NULL. */
	uint8_t null_settings;
	/* The group's reconfigure_again. */
	uint8_t again;
	/* The incoming settings' bitrate. */
	int64_t bitrate;
	/* The group's encoders.num. */
	uint64_t encoders;
	/* The encoder's last_handled_reconfigure_request. */
	uint64_t last_handled;
	/* The group's reconfigure_request. */
	uint64_t request;
	/* The group's encoders_updated_next_pts and encoders_reconfigured. */
	uint32_t updated;
	uint32_t reconfigured;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 2 the group, 3 its
 * mutex, 4 the plugin data, 5 the stored settings, 99 anything else. */
struct eu_entry {
	unsigned op;
	unsigned a;
	int64_t b;
	int64_t c;
	/* reconfigure_requested and active, the stored bitrate and the group's
	 * reconfigure fields at that moment. */
	int64_t encoder_state;
	int64_t bitrate;
	int64_t group_state;
};

struct eu_log {
	unsigned count;
	struct eu_entry entries[EU_LOG_MAX];
};

typedef void (*update_fn)(obs_encoder_t *encoder, obs_data_t *settings);

struct eu_run {
	struct eu_log *log;
	struct obs_encoder *encoder;
	struct obs_encoder_group *group;
	char plugin_data;
	const struct eu_script *script;
	update_fn update;
	bool reentered;
};

static EU_TLS struct eu_run *current_run;

static unsigned which(const void *ptr)
{
	struct eu_run *run = current_run;

	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	if (ptr == run->group)
		return 2;
	if (ptr == &run->group->mutex)
		return 3;
	if (ptr == &run->plugin_data)
		return 4;
	if (ptr == run->encoder->context.settings)
		return 5;
	return 99;
}

static void record_idx(unsigned op, unsigned a, int64_t b, int64_t c)
{
	struct eu_run *run = current_run;
	struct eu_log *log = run->log;
	if (log->count < EU_LOG_MAX) {
		struct eu_entry *e = &log->entries[log->count];
		const struct obs_encoder_group *g = run->group;
		e->op = op;
		e->a = a;
		e->b = b;
		e->c = c;
		e->encoder_state = (run->encoder->reconfigure_requested ? 1 : 0) + (run->encoder->active ? 2 : 0);
		e->bitrate = obs_data_get_int(run->encoder->context.settings, "bitrate");
		e->group_state = (int64_t)g->reconfigure_request * 1009 + g->next_pts * 101 +
				 (int64_t)g->encoders_updated_next_pts * 11 + (int64_t)g->encoders_reconfigured * 3 +
				 (g->reconfigure_again ? 1 : 0);
	}
	log->count++;
}

static void record(unsigned op, const void *a, int64_t b, int64_t c)
{
	record_idx(op, which(a), b, c);
}

/* The stand-ins both sides call. */
static int eu_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex, 0, 0);
	return 0;
}

static int eu_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex, 0, 0);
	return 0;
}

static inline struct obs_encoder_group_reconfig eu_reconfig_get(const struct obs_encoder_group *group)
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

static inline void eu_reconfig_set(struct obs_encoder_group *group, const struct obs_encoder_group_reconfig *reconfig)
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

static bool eu_callback(void *data, obs_data_t *settings)
{
	struct eu_run *run = current_run;
	record(OP_CALLBACK, data, which(settings), obs_data_get_int(settings, "bitrate"));
	if (run->script->reenter && !run->reentered) {
		run->reentered = true;
		obs_data_t *nested = obs_data_create();
		obs_data_set_int(nested, "bitrate", 3000);
		run->update(run->encoder, nested);
		obs_data_release(nested);
	}
	/* obs_encoder_update ignores the result. */
	return false;
}

/* The production adapter the Rust export calls, under its real names. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock eu_lock
#define pthread_mutex_unlock eu_unlock
#define group_reconfig_get eu_reconfig_get
#define group_reconfig_set eu_reconfig_set
#include "libobs/obs-encoder-update-fields.c.h"

/* The original, on the C decision. */
void oracle_obs_encoder_group_reconfig_update(struct obs_encoder_group_reconfig *group, size_t num_encoders,
					      uint64_t last_handled_reconfigure_request);
#define obs_encoder_group_reconfig_update oracle_obs_encoder_group_reconfig_update
void oracle_obs_encoder_update(obs_encoder_t *encoder, obs_data_t *settings);
#define obs_encoder_update oracle_obs_encoder_update
#include "libobs/obs-encoder-update.c.h"
#undef obs_encoder_update

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_apply;
	bool data_ignored;
	bool update_ignored;
	bool active_ignored;
	bool active_inverted;
	bool ungrouped_not_requested;
	bool group_requested;
	bool group_unlocked;
	bool no_reconfig_set;
	bool encoders_off_by_one;
	bool last_handled_zero;
	bool apply_after_callback;
};

static EU_TLS const struct mutant_shape *current_shape;

static void mutant_update(obs_encoder_t *encoder, obs_data_t *settings)
{
	const struct mutant_shape *m = current_shape;
	if (!encoder)
		return;
	if (!m->no_apply && !m->apply_after_callback)
		obs_data_apply(encoder->context.settings, settings);
	if (!m->data_ignored && !encoder->context.data)
		return;
	if (!m->update_ignored && !encoder->info.update)
		return;

	bool active = m->active_ignored ? false : os_atomic_load_bool(&encoder->active);
	if (m->active_inverted)
		active = !active;
	if (!active) {
		if (encoder->info.update)
			encoder->info.update(encoder->context.data, encoder->context.settings);
		if (m->apply_after_callback)
			obs_data_apply(encoder->context.settings, settings);
		return;
	}
	if (m->apply_after_callback)
		obs_data_apply(encoder->context.settings, settings);

	if (!encoder->encoder_group) {
		if (!m->ungrouped_not_requested)
			encoder->reconfigure_requested = true;
		return;
	}
	if (m->group_requested)
		encoder->reconfigure_requested = true;

	struct obs_encoder_group *group = encoder->encoder_group;
	if (!m->group_unlocked)
		eu_lock(&group->mutex);
	struct obs_encoder_group_reconfig reconfig = eu_reconfig_get(group);
	size_t num = group->encoders.num + (m->encoders_off_by_one ? 1 : 0);
	uint64_t last = m->last_handled_zero ? 0 : encoder->last_handled_reconfigure_request;
	oracle_obs_encoder_group_reconfig_update(&reconfig, num, last);
	if (!m->no_reconfig_set)
		eu_reconfig_set(group, &reconfig);
	if (!m->group_unlocked)
		eu_unlock(&group->mutex);
}

#define EU_MUTANTS 12

static const struct mutant_shape shapes[EU_MUTANTS] = {
	{.no_apply = true},          {.data_ignored = true},
	{.update_ignored = true},    {.active_ignored = true},
	{.active_inverted = true},   {.ungrouped_not_requested = true},
	{.group_requested = true},   {.group_unlocked = true},
	{.no_reconfig_set = true},   {.encoders_off_by_one = true},
	{.last_handled_zero = true}, {.apply_after_callback = true},
};

/* The Rust owner of a group's members locks through the same recorder. */
static const struct oracle_encoder_group_hooks group_hooks = {eu_lock, eu_unlock};

static void run(struct eu_log *log, update_fn update, const struct eu_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct obs_encoder_group *group = calloc(1, sizeof(*group));
	struct eu_run *state = calloc(1, sizeof(*state));
	if (!encoder || !group || !state)
		abort();
	state->log = log;
	state->encoder = encoder;
	state->group = group;
	state->script = s;
	state->update = update;
	current_run = state;
	oracle_encoder_group_set(&group_hooks);

	encoder->context.settings = obs_data_create();
	obs_data_set_int(encoder->context.settings, "bitrate", 1000);
	obs_data_set_string(encoder->context.settings, "retained", "original");
	encoder->context.data = s->data ? &state->plugin_data : NULL;
	encoder->info.update = s->update ? eu_callback : NULL;
	encoder->active = s->active != 0;
	encoder->encoder_group = s->group ? group : NULL;
	encoder->reconfigure_requested = s->requested != 0;
	encoder->last_handled_reconfigure_request = s->last_handled;

	group->encoders.num = (size_t)s->encoders;
	group->reconfigure_request = s->request;
	group->next_pts = 456;
	group->encoders_updated_next_pts = s->updated;
	group->encoders_reconfigured = s->reconfigured;
	group->reconfigure_again = s->again != 0;

	obs_data_t *incoming = NULL;
	if (!s->null_settings) {
		incoming = obs_data_create();
		obs_data_set_int(incoming, "bitrate", s->bitrate);
		obs_data_set_string(incoming, "added", "new");
	}

	update(encoder, incoming);

	record(OP_FIELDS, encoder->encoder_group,
	       strcmp(obs_data_get_string(encoder->context.settings, "retained"), "original") == 0,
	       strcmp(obs_data_get_string(encoder->context.settings, "added"), "new") == 0);

	obs_data_release(incoming);
	obs_data_release(encoder->context.settings);
	oracle_encoder_group_set(NULL);
	current_run = NULL;
	free(state);
	free(group);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct eu_log *x, const struct eu_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < EU_LOG_MAX ? x->count : EU_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct eu_entry *a = &x->entries[i];
		const struct eu_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c ||
		    a->encoder_state != b->encoder_state || a->bitrate != b->bitrate ||
		    a->group_state != b->group_state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(update_fn expected, update_fn actual, const struct eu_script *s)
{
	struct eu_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > EU_LOG_MAX || logs[1].count > EU_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_update_probe(update_fn update, const struct eu_script *script);
unsigned oracle_encoder_update_mutants(void);
unsigned oracle_encoder_update_mutant_probe(unsigned index, const struct eu_script *script);
size_t oracle_encoder_update_script_size(void);

/* The original against `update`, the Rust export. */
unsigned oracle_encoder_update_probe(update_fn update, const struct eu_script *script)
{
	return compare(oracle_obs_encoder_update, update, script);
}

unsigned oracle_encoder_update_mutants(void)
{
	return EU_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_update_mutant_probe(unsigned index, const struct eu_script *script)
{
	if (index >= EU_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_update, mutant_update, script);
	current_shape = NULL;
	return result;
}

size_t oracle_encoder_update_script_size(void)
{
	return sizeof(struct eu_script);
}

#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* The NULL encoder's log line, from both. */
struct eu_capture {
	unsigned count;
	int level;
	char message[256];
};
#if defined(__GNUC__) || defined(__clang__)
static void eu_log_capture(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void eu_log_capture(int level, const char *format, va_list args, void *param)
{
	struct eu_capture *log = param;
	log->count++;
	log->level = level;
	vsnprintf(log->message, sizeof(log->message), format, args);
}

typedef void (*eu_get_log)(log_handler_t *, void **);
typedef void (*eu_set_log)(log_handler_t, void *);
bool oracle_encoder_update_logs(update_fn update, eu_get_log get_log, eu_set_log set_log);
bool oracle_encoder_update_logs(update_fn update, eu_get_log get_log, eu_set_log set_log)
{
	log_handler_t old_handler;
	void *old_param;
	get_log(&old_handler, &old_param);
	struct eu_capture r = {0}, c = {0};
	obs_data_t *incoming = obs_data_create();
	set_log(eu_log_capture, &r);
	update(NULL, incoming);
	update(NULL, NULL);
	set_log(eu_log_capture, &c);
	oracle_obs_encoder_update(NULL, incoming);
	oracle_obs_encoder_update(NULL, NULL);
	set_log(old_handler, old_param);
	obs_data_release(incoming);
	return r.count == 2 && c.count == 2 && r.level == LOG_DEBUG && c.level == LOG_DEBUG &&
	       strcmp(r.message, "obs_encoder_update: Null 'encoder' parameter") == 0 &&
	       strcmp(r.message, c.message) == 0;
}
