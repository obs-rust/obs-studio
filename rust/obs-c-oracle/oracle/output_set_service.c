/* Tier 3 (#6210): the unchanged obs_output_set_service() of
 * libobs/obs-output-set-service.c.h, renamed oracle_*, against the Rust
 * export.
 *
 * Both run on the same real-layout outputs and services: the target output,
 * two other outputs and two services, with any service link on each output,
 * any output link on each service, and either service active or not. The
 * export reaches them through the production adapter
 * (libobs/obs-output-set-service-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). active()
 * and log_flag_service() are obs-output.c.h's, copied, so both sides log the
 * same. Every log line goes through a recording log handler, with its level
 * and formatted text; after the call the log gets every link. Planted
 * mutants of the original run through the same probe. No intentional
 * differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SS_TLS __declspec(thread)
#else
#define SS_TLS _Thread_local
#endif

#define SS_LOG_MAX 8
#define SS_OUTPUTS 3
#define SS_SERVICES 2

enum ss_op {
	OP_LOG = 1,
	OP_LINKS,
};

/* The call as the Rust test passes it. Links and arguments as indexes: 0
 * NULL, 1 to 3 output 1 to 3 (output 1 is the target), 1 to 2 service 1 to
 * 2. */
struct ss_script {
	uint8_t null;
	uint8_t active;
	uint8_t service;
	/* Bit i: service i + 1 is active. */
	uint8_t service_active;
	/* Each output's service and each service's output before the call. */
	uint8_t output_service[SS_OUTPUTS];
	uint8_t service_output[SS_SERVICES];
	uint32_t flags;
};

struct ss_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct ss_log {
	unsigned count;
	struct ss_entry entries[SS_LOG_MAX];
};

struct ss_run {
	struct ss_log *log;
	struct obs_output *outputs[SS_OUTPUTS];
	struct obs_service *services[SS_SERVICES];
};

static SS_TLS struct ss_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct ss_log *log = current_run->log;
	if (log->count < SS_LOG_MAX) {
		struct ss_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

/* 0 NULL, i + 1 output or service i, 99 anything else. */
static int64_t output_index(const struct obs_output *output)
{
	if (!output)
		return 0;
	for (unsigned i = 0; i < SS_OUTPUTS; i++) {
		if (output == current_run->outputs[i])
			return i + 1;
	}
	return 99;
}

static int64_t service_index(const struct obs_service *service)
{
	if (!service)
		return 0;
	for (unsigned i = 0; i < SS_SERVICES; i++) {
		if (service == current_run->services[i])
			return i + 1;
	}
	return 99;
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
static void ss_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void ss_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	/* The original is renamed oracle_*, so its __func__ is too: drop the
	 * prefix to compare the name the C logs in libobs. */
	char *found;
	while ((found = strstr(text, "oracle_")) != NULL)
		memmove(found, found + 7, strlen(found + 7) + 1);
	if (current_run)
		record(OP_LOG, level, text_hash(text));
}

/* The unity-local helpers of obs-output.c.h, copied. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool flag_service(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_SERVICE) != 0;
}

static inline bool log_flag_service(const struct obs_output *output, const char *func_name)
{
	bool ret = flag_service(output);
	if (!ret)
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a non-service output", output->context.name,
		     func_name);
	return ret;
}

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-output-set-service-fields.c.h"

/* The original. */
void oracle_obs_output_set_service(obs_output_t *output, obs_service_t *service);
#define obs_output_set_service oracle_obs_output_set_service
#include "libobs/obs-output-set-service.c.h"
#undef obs_output_set_service

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool active_first;
	bool null_clears;
	bool ignore_service_active;
	bool no_detach;
	bool store_before_detach;
	bool no_reverse_link;
	bool clear_old_reverse;
};

static SS_TLS const struct mutant_shape *current_shape;

static void mutant_set_service(obs_output_t *output, obs_service_t *service)
{
	const struct mutant_shape *m = current_shape;
	const char *func = "obs_output_set_service";

	if (!obs_output_valid(output, func))
		return;
	if (m->active_first && active(output))
		return;
	if (!log_flag_service(output, func) || active(output))
		return;
	if (!service) {
		if (m->null_clears)
			output->service = NULL;
		return;
	}
	if (!m->ignore_service_active && service->active)
		return;

	if (m->store_before_detach) {
		output->service = service;
		if (service->output)
			service->output->service = NULL;
		service->output = output;
		return;
	}
	if (!m->no_detach && service->output)
		service->output->service = NULL;
	if (m->clear_old_reverse && output->service && output->service != service)
		output->service->output = NULL;

	output->service = service;
	if (!m->no_reverse_link)
		service->output = output;
}

#define SS_MUTANTS 7

static const struct mutant_shape shapes[SS_MUTANTS] = {
	{.active_first = true},        {.null_clears = true},     {.ignore_service_active = true}, {.no_detach = true},
	{.store_before_detach = true}, {.no_reverse_link = true}, {.clear_old_reverse = true},
};

typedef void (*set_fn)(obs_output_t *output, obs_service_t *service);

static void run(struct ss_log *log, set_fn fn, const struct ss_script *s)
{
	struct ss_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	for (unsigned i = 0; i < SS_OUTPUTS; i++) {
		state->outputs[i] = calloc(1, sizeof(struct obs_output));
		if (!state->outputs[i])
			abort();
		state->outputs[i]->context.name = i == 0 ? "out-%s" : "other";
		state->outputs[i]->info.flags = OBS_OUTPUT_SERVICE;
	}
	for (unsigned i = 0; i < SS_SERVICES; i++) {
		state->services[i] = calloc(1, sizeof(struct obs_service));
		if (!state->services[i])
			abort();
		state->services[i]->active = (s->service_active & (1u << i)) != 0;
	}
	state->log = log;
	current_run = state;

	struct obs_output *target = state->outputs[0];
	target->info.flags = s->flags;
	os_atomic_set_bool(&target->active, s->active != 0);
	for (unsigned i = 0; i < SS_OUTPUTS; i++) {
		uint8_t link = s->output_service[i];
		state->outputs[i]->service = link && link <= SS_SERVICES ? state->services[link - 1] : NULL;
	}
	for (unsigned i = 0; i < SS_SERVICES; i++) {
		uint8_t link = s->service_output[i];
		state->services[i]->output = link && link <= SS_OUTPUTS ? state->outputs[link - 1] : NULL;
	}
	obs_service_t *service = s->service && s->service <= SS_SERVICES ? state->services[s->service - 1] : NULL;

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(ss_log_handler, NULL);
	fn(s->null ? NULL : target, service);
	base_set_log_handler(saved_handler, saved_param);

	int64_t outputs = 0, services = 0;
	for (unsigned i = 0; i < SS_OUTPUTS; i++)
		outputs = outputs * 100 + service_index(state->outputs[i]->service);
	for (unsigned i = 0; i < SS_SERVICES; i++)
		services = services * 100 + output_index(state->services[i]->output);
	record(OP_LINKS, outputs, services);

	current_run = NULL;
	for (unsigned i = 0; i < SS_OUTPUTS; i++)
		free(state->outputs[i]);
	for (unsigned i = 0; i < SS_SERVICES; i++)
		free(state->services[i]);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ss_log *x, const struct ss_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SS_LOG_MAX ? x->count : SS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ss_entry *a = &x->entries[i];
		const struct ss_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(set_fn expected, set_fn actual, const struct ss_script *s)
{
	struct ss_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SS_LOG_MAX || logs[1].count > SS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_set_service_probe(set_fn actual, const struct ss_script *script);
unsigned oracle_output_set_service_mutants(void);
unsigned oracle_output_set_service_mutant_probe(unsigned index, const struct ss_script *script);

/* The original against the Rust export. */
unsigned oracle_output_set_service_probe(set_fn actual, const struct ss_script *script)
{
	return compare(oracle_obs_output_set_service, actual, script);
}

unsigned oracle_output_set_service_mutants(void)
{
	return SS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_set_service_mutant_probe(unsigned index, const struct ss_script *script)
{
	if (index >= SS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_set_service, mutant_set_service, script);
	current_shape = NULL;
	return result;
}
