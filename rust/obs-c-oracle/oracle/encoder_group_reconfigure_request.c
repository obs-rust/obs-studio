/* Tier 3 (#6704): the unchanged handle_encoder_group_reconfigure_request() of
 * libobs/obs-encoder-group-reconfigure-request.c.h, renamed
 * oracle_handle_encoder_group_reconfigure_request(), against the Rust
 * export.
 *
 * Both run over the same real-layout struct obs_encoder and struct
 * obs_encoder_group (or none). The export reaches them through the
 * production adapter (libobs/obs-encoder-group-reconfigure-request-fields.c.h,
 * compiled here under its own names, the one definition of each adapter in
 * the oracle library); the original asks the C decision of
 * oracle/encoder_group_reconfig.c, the export the Rust one. Recording
 * stand-ins take the place of the group mutex's lock and unlock and of the
 * group reconfigure copies (group_reconfig_get() and group_reconfig_set()).
 *
 * Every field the function reads or writes under the mutex holds a decoy
 * outside it: the lock stand-in puts the script's values in, the unlock
 * stand-in logs them and puts the decoys back. A read before the lock or a
 * write after the unlock changes the log. After the call the log gets the
 * fields again. Planted mutants of the original run through the same
 * probe. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_group.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define GR_TLS __declspec(thread)
#else
#define GR_TLS _Thread_local
#endif

#define GR_LOG_MAX 16

enum gr_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_GET,
	OP_SET,
	OP_RESULT,
};

/* One call as the Rust test scripts it. */
struct gr_script {
	uint64_t request;
	int64_t next_pts;
	uint64_t last;
	uint64_t last_handled;
	int64_t cur_pts;
	uint64_t encoders;
	uint32_t updated;
	uint32_t reconfigured;
	uint32_t started;
	uint32_t lcm;
	uint32_t timebase_num;
	uint32_t divisor;
	uint8_t again;
	uint8_t has_group;
	uint8_t requested;
	uint8_t pad[5];
};

struct gr_entry {
	unsigned op;
	int64_t v[6];
};

struct gr_log {
	unsigned count;
	struct gr_entry entries[GR_LOG_MAX];
};

struct gr_run {
	struct gr_log *log;
	const struct gr_script *script;
	struct obs_encoder *encoder;
	struct obs_encoder_group *group;
	int locks;
};

static GR_TLS struct gr_run *current_run;

static void record(unsigned op, const int64_t v[6])
{
	struct gr_log *log = current_run->log;
	if (log->count < GR_LOG_MAX) {
		struct gr_entry *e = &log->entries[log->count];
		e->op = op;
		memcpy(e->v, v, sizeof(e->v));
	}
	log->count++;
}

/* The script's values (real) or their decoys in every field read or written
 * under the mutex. */
static void put_fields(bool real)
{
	const struct gr_script *s = current_run->script;
	struct obs_encoder *e = current_run->encoder;
	struct obs_encoder_group *g = current_run->group;
	uint64_t x = real ? 0 : 0x5a5a5a5a5a5a5a5aULL;
	uint32_t x32 = (uint32_t)x;

	g->reconfigure_request = s->request ^ x;
	g->next_pts = (int64_t)((uint64_t)s->next_pts ^ x);
	g->encoders_updated_next_pts = s->updated ^ x32;
	g->encoders_reconfigured = s->reconfigured ^ x32;
	g->reconfigure_again = real ? s->again != 0 : s->again == 0;
	g->encoders.num = (size_t)(s->encoders ^ x);
	g->num_encoders_started = s->started ^ x32;
	g->frame_rate_divisors_lcm = s->lcm ^ x32;
	e->last_reconfigure_request = s->last ^ x;
	e->last_handled_reconfigure_request = s->last_handled ^ x;
	e->cur_pts = (int64_t)((uint64_t)s->cur_pts ^ x);
	e->timebase_num = s->timebase_num ^ x32;
	e->frame_rate_divisor = s->divisor ^ x32;
}

/* The fields the function writes. */
static void record_fields(unsigned op)
{
	const struct obs_encoder *e = current_run->encoder;
	const struct obs_encoder_group *g = current_run->group;
	int64_t v[6] = {
		(int64_t)g->reconfigure_request,
		g->next_pts,
		(int64_t)((uint64_t)g->encoders_updated_next_pts << 32 | g->encoders_reconfigured),
		(int64_t)g->reconfigure_again | (int64_t)e->reconfigure_requested << 1 |
			(int64_t)current_run->locks << 2,
		(int64_t)e->last_reconfigure_request,
		(int64_t)e->last_handled_reconfigure_request,
	};
	record(op, v);
}

static int gr_lock(pthread_mutex_t *mutex)
{
	struct gr_run *run = current_run;
	int64_t v[6] = {mutex == &run->group->mutex, run->locks, 0, 0, 0, 0};
	record(OP_LOCK, v);
	run->locks++;
	put_fields(true);
	return 0;
}

static int gr_unlock(pthread_mutex_t *mutex)
{
	struct gr_run *run = current_run;
	run->locks--;
	record_fields(OP_UNLOCK);
	int64_t v[6] = {mutex == &run->group->mutex, run->locks, 0, 0, 0, 0};
	record(OP_UNLOCK, v);
	put_fields(false);
	run->encoder->reconfigure_requested = false;
	return 0;
}

static inline struct obs_encoder_group_reconfig gr_reconfig_get(const struct obs_encoder_group *group)
{
	struct obs_encoder_group_reconfig reconfig;
	int64_t v[6] = {group == current_run->group, current_run->locks, 0, 0, 0, 0};
	record(OP_GET, v);
	reconfig.reconfigure_request = group->reconfigure_request;
	reconfig.next_pts = group->next_pts;
	reconfig.encoders_updated_next_pts = group->encoders_updated_next_pts;
	reconfig.encoders_reconfigured = group->encoders_reconfigured;
	reconfig.reconfigure_again = group->reconfigure_again;
	return reconfig;
}

static inline void gr_reconfig_set(struct obs_encoder_group *group, const struct obs_encoder_group_reconfig *reconfig)
{
	int64_t v[6] = {
		group == current_run->group,
		current_run->locks,
		(int64_t)reconfig->reconfigure_request,
		reconfig->next_pts,
		(int64_t)((uint64_t)reconfig->encoders_updated_next_pts << 32 | reconfig->encoders_reconfigured),
		reconfig->reconfigure_again,
	};
	record(OP_SET, v);
	group->reconfigure_request = reconfig->reconfigure_request;
	group->next_pts = reconfig->next_pts;
	group->encoders_updated_next_pts = reconfig->encoders_updated_next_pts;
	group->encoders_reconfigured = reconfig->encoders_reconfigured;
	group->reconfigure_again = reconfig->reconfigure_again;
}

/* The original and the adapter, their calls the stand-ins. */
/* windows-gnu builds the oracle with -Dpthread_*=oracle_pthread_*. */
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock gr_lock
#define pthread_mutex_unlock gr_unlock
#define group_reconfig_get gr_reconfig_get
#define group_reconfig_set gr_reconfig_set

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-group-reconfigure-request-fields.c.h"

/* The original, on the C decision. */
bool oracle_obs_encoder_group_reconfig_frame(struct obs_encoder_group_reconfig *group, size_t num_encoders,
					     uint32_t num_encoders_started, uint32_t frame_rate_divisors_lcm,
					     struct obs_encoder_reconfig *encoder, int64_t cur_pts,
					     uint32_t timebase_num, uint32_t frame_rate_divisor);
#define obs_encoder_group_reconfig_frame oracle_obs_encoder_group_reconfig_frame
void oracle_handle_encoder_group_reconfigure_request(obs_encoder_t *encoder);
#define handle_encoder_group_reconfigure_request oracle_handle_encoder_group_reconfigure_request
#include "libobs/obs-encoder-group-reconfigure-request.c.h"
#undef handle_encoder_group_reconfigure_request

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool get_before_lock;
	bool set_after_unlock;
	bool set_before_frame;
	bool no_request;
	bool request_always;
	bool no_last_write;
	bool no_handled_write;
	bool no_group_write;
	bool started_for_encoders;
	bool divisor_for_lcm;
	bool timebase_one;
	bool no_unlock;
};

static GR_TLS const struct mutant_shape *current_shape;

static void mutant_handle(obs_encoder_t *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (!encoder->encoder_group)
		return;

	struct obs_encoder_group *group = encoder->encoder_group;
	struct obs_encoder_group_reconfig reconfig = {0};
	if (m->get_before_lock)
		reconfig = group_reconfig_get(group);
	pthread_mutex_lock(&group->mutex);
	if (!m->get_before_lock)
		reconfig = group_reconfig_get(group);
	struct obs_encoder_reconfig encoder_reconfig = {
		.last_reconfigure_request = encoder->last_reconfigure_request,
		.last_handled_reconfigure_request = encoder->last_handled_reconfigure_request,
	};
	if (m->set_before_frame)
		group_reconfig_set(group, &reconfig);
	bool apply = obs_encoder_group_reconfig_frame(
		&reconfig, m->started_for_encoders ? group->num_encoders_started : group->encoders.num,
		group->num_encoders_started,
		m->divisor_for_lcm ? encoder->frame_rate_divisor : group->frame_rate_divisors_lcm, &encoder_reconfig,
		encoder->cur_pts, m->timebase_one ? 1 : encoder->timebase_num, encoder->frame_rate_divisor);
	if ((apply && !m->no_request) || m->request_always)
		encoder->reconfigure_requested = true;
	if (!m->no_last_write)
		encoder->last_reconfigure_request = encoder_reconfig.last_reconfigure_request;
	if (!m->no_handled_write)
		encoder->last_handled_reconfigure_request = encoder_reconfig.last_handled_reconfigure_request;
	if (!m->no_group_write && !m->set_after_unlock && !m->set_before_frame)
		group_reconfig_set(group, &reconfig);
	if (!m->no_unlock)
		pthread_mutex_unlock(&group->mutex);
	if (m->set_after_unlock)
		group_reconfig_set(group, &reconfig);
}

#undef obs_encoder_group_reconfig_frame
#undef group_reconfig_set
#undef group_reconfig_get
#undef pthread_mutex_unlock
#undef pthread_mutex_lock

#define GR_MUTANTS 12

static const struct mutant_shape shapes[GR_MUTANTS] = {
	{.get_before_lock = true},  {.set_after_unlock = true}, {.set_before_frame = true},
	{.no_request = true},       {.request_always = true},   {.no_last_write = true},
	{.no_handled_write = true}, {.no_group_write = true},   {.started_for_encoders = true},
	{.divisor_for_lcm = true},  {.timebase_one = true},     {.no_unlock = true},
};

typedef void (*handle_fn)(obs_encoder_t *encoder);

/* The Rust owner of a group's members locks through the same recorder. */
static const struct oracle_encoder_group_hooks group_hooks = {gr_lock, gr_unlock};

static void run_script(struct gr_log *log, handle_fn fn, const struct gr_script *s)
{
	struct gr_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->encoder = calloc(1, sizeof(struct obs_encoder));
	run->group = calloc(1, sizeof(struct obs_encoder_group));
	if (!run->encoder || !run->group)
		abort();

	struct obs_encoder *e = run->encoder;
	e->encoder_group = s->has_group ? run->group : NULL;
	current_run = run;
	oracle_encoder_group_set(&group_hooks);
	put_fields(false);
	e->reconfigure_requested = s->requested != 0;

	fn(e);

	record_fields(OP_RESULT);
	oracle_encoder_group_set(NULL);
	current_run = NULL;

	run->group->encoders.num = 0;
	free(run->group);
	free(run->encoder);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct gr_log *x, const struct gr_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < GR_LOG_MAX ? x->count : GR_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct gr_entry *a = &x->entries[i];
		const struct gr_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 6; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(handle_fn expected, handle_fn actual, const struct gr_script *s)
{
	struct gr_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > GR_LOG_MAX || logs[1].count > GR_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_group_reconfigure_request_probe(handle_fn actual, const struct gr_script *script);
unsigned oracle_encoder_group_reconfigure_request_mutants(void);
unsigned oracle_encoder_group_reconfigure_request_mutant_probe(unsigned index, const struct gr_script *script);
size_t oracle_encoder_group_reconfigure_request_script_size(void);
unsigned oracle_encoder_group_reconfigure_request_log(handle_fn fn, const struct gr_script *script,
						      int64_t out[GR_LOG_MAX][7]);

size_t oracle_encoder_group_reconfigure_request_script_size(void)
{
	return sizeof(struct gr_script);
}

/* The original against the Rust export. */
unsigned oracle_encoder_group_reconfigure_request_probe(handle_fn actual, const struct gr_script *script)
{
	return compare(oracle_handle_encoder_group_reconfigure_request, actual, script);
}

/* One run's log (op, then its six values), for the Rust test to read; the
 * entry count. fn NULL runs the original. */
unsigned oracle_encoder_group_reconfigure_request_log(handle_fn fn, const struct gr_script *script,
						      int64_t out[GR_LOG_MAX][7])
{
	struct gr_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, fn ? fn : oracle_handle_encoder_group_reconfigure_request, script);
	unsigned count = log->count < GR_LOG_MAX ? log->count : GR_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 6; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

unsigned oracle_encoder_group_reconfigure_request_mutants(void)
{
	return GR_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_encoder_group_reconfigure_request_mutant_probe(unsigned index, const struct gr_script *script)
{
	if (index >= GR_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_handle_encoder_group_reconfigure_request, mutant_handle, script);
	current_shape = NULL;
	return result;
}
