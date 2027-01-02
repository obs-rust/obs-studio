/* Test-only oracle: the original libobs/obs-encoder-set-group.c.h compiled
 * unmodified, its reference pair bound to two recording fixture groups and
 * encoders, plus the production field adapter over the real private layout.
 * The probe runs the original and a candidate on the same case and compares
 * the returned value, the encoder's group and reference count, both groups'
 * membership and order, and every captured log line (level and text), so a
 * mutant is observable instead of aborting. The interleave and
 * encoder-group-num-started fixtures keep their own thread-local state; this
 * one serves only obs_encoder_set_group parity. */
#define _NO_CRT_STDIO_INLINE
#include "obs-internal.h"
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define OSG_MAX_ENCODERS 4
#define OSG_MAX_GROUPS 3
#define OSG_MAX_LOGS 8
#define OSG_LOG_SIZE 256
#define OSG_NAME_SIZE 64

struct osg_config {
	int encoders;
	int groups;
	int group_of[OSG_MAX_ENCODERS];
	bool active[OSG_MAX_ENCODERS];
	long refs[OSG_MAX_ENCODERS];
	uint32_t started[OSG_MAX_GROUPS];
	const char *names[OSG_MAX_ENCODERS];
};

struct osg_snapshot {
	bool result;
	int encoder_group[OSG_MAX_ENCODERS];
	long refs[OSG_MAX_ENCODERS];
	int group_count[OSG_MAX_GROUPS];
	int group_members[OSG_MAX_GROUPS][OSG_MAX_ENCODERS];
	unsigned log_count;
	int log_level[OSG_MAX_LOGS];
	char log_text[OSG_MAX_LOGS][OSG_LOG_SIZE];
};

struct osg_encoder {
	struct obs_encoder encoder;
	struct obs_weak_object control;
};

struct osg_fixture {
	struct osg_encoder encoders[OSG_MAX_ENCODERS];
	struct obs_encoder_group groups[OSG_MAX_GROUPS];
	/* The group darrays borrow this fixture storage: no allocation, so the
	 * non-owning capacity below never grows and nothing leaks at exit. */
	struct obs_encoder *members[OSG_MAX_GROUPS][OSG_MAX_ENCODERS * 2];
	char names[OSG_MAX_ENCODERS][OSG_NAME_SIZE];
	struct osg_snapshot last;
	unsigned log_count;
	int log_level[OSG_MAX_LOGS];
	char log_text[OSG_MAX_LOGS][OSG_LOG_SIZE];
};

#include <stdlib.h>

/* Keep per-thread storage behind a single TLS pointer so .tbss does not cut
 * into glibc's 2 MiB test thread stacks. */
#ifdef _MSC_VER
static __declspec(thread) struct osg_config osg_config;
static __declspec(thread) struct osg_fixture *osg_fixture_ptr;
static __declspec(thread) bool osg_built;
#else
static _Thread_local struct osg_config osg_config;
static _Thread_local struct osg_fixture *osg_fixture_ptr;
static _Thread_local bool osg_built;
#endif

static struct osg_fixture *osg_state(void)
{
	if (!osg_fixture_ptr)
		osg_fixture_ptr = calloc(1, sizeof(*osg_fixture_ptr));
	return osg_fixture_ptr;
}

#define osg_fixture (*osg_state())

typedef bool (*osg_fn)(obs_encoder_t *encoder, obs_encoder_group_t *group);

static obs_encoder_t *osg_encoder_get_ref(obs_encoder_t *encoder);
static void osg_encoder_release(obs_encoder_t *encoder);
bool oracle_obs_encoder_set_group(obs_encoder_t *encoder, obs_encoder_group_t *group);

#define obs_encoder_release osg_encoder_release
#define obs_encoder_get_ref osg_encoder_get_ref
#define obs_encoder_set_group oracle_obs_encoder_set_group
#include "encoder_set_group_fields.inc"
#include "encoder-set-group.inc"
#undef obs_encoder_set_group
#undef obs_encoder_get_ref
#undef obs_encoder_release

/* The fixture's strong-reference pair, matching obs_weak_ref_get_ref() and
 * obs_ref_release(): a live borrowed encoder starts at 0, one get_ref adds
 * one, and a release that reaches -1 ends it. The encoder storage itself is
 * the fixture's, so the release never frees it. */
static obs_encoder_t *osg_encoder_get_ref(obs_encoder_t *encoder)
{
	if (!encoder || encoder->context.control->ref.refs < 0)
		return NULL;
	encoder->context.control->ref.refs++;
	return encoder;
}

static void osg_encoder_release(obs_encoder_t *encoder)
{
	if (!encoder)
		return;
	encoder->context.control->ref.refs--;
}

static int osg_clamp(int value, int low, int high)
{
	if (value < low)
		return low;
	if (value > high)
		return high;
	return value;
}

static void osg_destroy(void)
{
	if (!osg_built)
		return;
	for (int group = 0; group < osg_config.groups; group++)
		pthread_mutex_destroy(&osg_fixture.groups[group].mutex);
	osg_built = false;
}

static int osg_encoder_index(const struct obs_encoder *encoder)
{
	for (int index = 0; index < osg_config.encoders; index++) {
		if (&osg_fixture.encoders[index].encoder == encoder)
			return index;
	}
	return -1;
}

static int osg_group_index(const struct obs_encoder_group *group)
{
	for (int index = 0; index < osg_config.groups; index++) {
		if (&osg_fixture.groups[index] == group)
			return index;
	}
	return -1;
}

static void osg_set_name(int index, const char *name)
{
	struct obs_encoder *encoder = &osg_fixture.encoders[index].encoder;
	if (!name) {
		encoder->context.name = NULL;
		return;
	}
	size_t length = strlen(name);
	if (length >= OSG_NAME_SIZE)
		length = OSG_NAME_SIZE - 1;
	memcpy(osg_fixture.names[index], name, length);
	osg_fixture.names[index][length] = '\0';
	encoder->context.name = osg_fixture.names[index];
}

static void osg_build(void)
{
	osg_destroy();
	memset(&osg_fixture, 0, sizeof(osg_fixture));

	for (int group = 0; group < osg_config.groups; group++) {
		struct obs_encoder_group *entry = &osg_fixture.groups[group];
		pthread_mutex_init(&entry->mutex, NULL);
		entry->num_encoders_started = osg_config.started[group];
		entry->encoders.array = osg_fixture.members[group];
		entry->encoders.capacity = OSG_MAX_ENCODERS * 2;
	}
	for (int index = 0; index < osg_config.encoders; index++) {
		struct osg_encoder *entry = &osg_fixture.encoders[index];
		struct obs_encoder *encoder = &entry->encoder;
		os_atomic_set_bool(&encoder->active, osg_config.active[index]);
		osg_set_name(index, osg_config.names[index]);
		entry->control.ref.refs = osg_config.refs[index];
		entry->control.object = &encoder->context;
		encoder->context.control = &entry->control;
		const int group = osg_config.group_of[index];
		encoder->encoder_group = group >= 0 ? &osg_fixture.groups[group] : NULL;
	}
	for (int group = 0; group < osg_config.groups; group++) {
		for (int index = 0; index < osg_config.encoders; index++) {
			if (osg_config.group_of[index] != group)
				continue;
			struct obs_encoder *encoder = &osg_fixture.encoders[index].encoder;
			osg_fixture.groups[group].encoders.array[osg_fixture.groups[group].encoders.num++] = encoder;
		}
	}
	osg_built = true;
}

#if defined(__GNUC__) || defined(__clang__)
static void osg_capture(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void osg_capture(int level, const char *format, va_list args, void *param)
{
	(void)param;
	const unsigned index = osg_fixture.log_count++;
	if (index < OSG_MAX_LOGS) {
		osg_fixture.log_level[index] = level;
		vsnprintf(osg_fixture.log_text[index], OSG_LOG_SIZE, format, args);
	}
}

static void osg_snapshot(bool result, struct osg_snapshot *out)
{
	memset(out, 0, sizeof(*out));
	out->result = result;
	for (int index = 0; index < osg_config.encoders; index++) {
		const struct obs_encoder *encoder = &osg_fixture.encoders[index].encoder;
		out->encoder_group[index] = osg_group_index(encoder->encoder_group);
		out->refs[index] = encoder->context.control->ref.refs;
	}
	for (int group = 0; group < osg_config.groups; group++) {
		const struct obs_encoder_group *entry = &osg_fixture.groups[group];
		size_t count = entry->encoders.num;
		if (count > OSG_MAX_ENCODERS)
			count = OSG_MAX_ENCODERS;
		out->group_count[group] = (int)count;
		for (size_t member = 0; member < count; member++)
			out->group_members[group][(int)member] = osg_encoder_index(entry->encoders.array[member]);
	}
	unsigned logs = osg_fixture.log_count;
	if (logs > OSG_MAX_LOGS)
		logs = OSG_MAX_LOGS;
	out->log_count = logs;
	for (unsigned line = 0; line < logs; line++) {
		out->log_level[line] = osg_fixture.log_level[line];
		memcpy(out->log_text[line], osg_fixture.log_text[line], OSG_LOG_SIZE);
	}
}

static void osg_run(bool original, osg_fn candidate, int encoder_index, int group_index, struct osg_snapshot *out)
{
	osg_build();
	struct obs_encoder *encoder = encoder_index >= 0 ? &osg_fixture.encoders[encoder_index].encoder : NULL;
	struct obs_encoder_group *group = group_index >= 0 ? &osg_fixture.groups[group_index] : NULL;
	log_handler_t old_handler;
	void *old_param;
	base_get_log_handler(&old_handler, &old_param);
	base_set_log_handler(osg_capture, NULL);
	const bool result = original ? oracle_obs_encoder_set_group(encoder, group) : candidate(encoder, group);
	base_set_log_handler(old_handler, old_param);
	osg_snapshot(result, out);
}

void oracle_encoder_set_group_reset(int encoders, int groups, const int *group_of, const bool *active, const long *refs,
				    const uint32_t *started, const char *const *names);
void oracle_encoder_set_group_reset(int encoders, int groups, const int *group_of, const bool *active, const long *refs,
				    const uint32_t *started, const char *const *names)
{
	osg_destroy();
	osg_config.encoders = osg_clamp(encoders, 0, OSG_MAX_ENCODERS);
	osg_config.groups = osg_clamp(groups, 0, OSG_MAX_GROUPS);
	for (int index = 0; index < OSG_MAX_ENCODERS; index++) {
		int group = group_of ? group_of[index] : -1;
		osg_config.group_of[index] = osg_clamp(group, -1, osg_config.groups - 1);
		osg_config.active[index] = active && active[index];
		osg_config.refs[index] = refs ? refs[index] : 0;
		osg_config.names[index] = names ? names[index] : NULL;
	}
	for (int group = 0; group < OSG_MAX_GROUPS; group++)
		osg_config.started[group] = started ? started[group] : 0;
}

void oracle_encoder_set_group_original(int encoder_index, int group_index);
void oracle_encoder_set_group_original(int encoder_index, int group_index)
{
	osg_run(true, NULL, encoder_index, group_index, &osg_fixture.last);
}

void oracle_encoder_set_group_candidate(osg_fn candidate, int encoder_index, int group_index);
void oracle_encoder_set_group_candidate(osg_fn candidate, int encoder_index, int group_index)
{
	osg_run(false, candidate, encoder_index, group_index, &osg_fixture.last);
}

unsigned oracle_encoder_set_group_probe(osg_fn candidate, int encoder_index, int group_index);
unsigned oracle_encoder_set_group_probe(osg_fn candidate, int encoder_index, int group_index)
{
	if (!candidate)
		return 0x100;
	struct osg_snapshot original, actual;
	osg_run(true, NULL, encoder_index, group_index, &original);
	osg_run(false, candidate, encoder_index, group_index, &actual);
	osg_fixture.last = actual;

	unsigned diff = 0;
	if (original.result != actual.result)
		diff |= 1;
	for (int index = 0; index < osg_config.encoders; index++) {
		if (original.encoder_group[index] != actual.encoder_group[index])
			diff |= 2;
		if (original.refs[index] != actual.refs[index])
			diff |= 4;
	}
	for (int group = 0; group < osg_config.groups; group++) {
		if (original.group_count[group] != actual.group_count[group])
			diff |= 8;
		for (int member = 0; member < OSG_MAX_ENCODERS; member++) {
			if (original.group_members[group][member] != actual.group_members[group][member])
				diff |= 16;
		}
	}
	if (original.log_count != actual.log_count)
		diff |= 32;
	for (unsigned line = 0; line < original.log_count && line < actual.log_count; line++) {
		if (original.log_level[line] != actual.log_level[line] ||
		    strcmp(original.log_text[line], actual.log_text[line]) != 0)
			diff |= 32;
	}
	return diff;
}

bool oracle_encoder_set_group_last_result(void);
bool oracle_encoder_set_group_last_result(void)
{
	return osg_fixture.last.result;
}

int oracle_encoder_set_group_last_encoder_group(int encoder);
int oracle_encoder_set_group_last_encoder_group(int encoder)
{
	if (encoder < 0 || encoder >= osg_config.encoders)
		return -2;
	return osg_fixture.last.encoder_group[encoder];
}

long oracle_encoder_set_group_last_refs(int encoder);
long oracle_encoder_set_group_last_refs(int encoder)
{
	if (encoder < 0 || encoder >= osg_config.encoders)
		return -2;
	return osg_fixture.last.refs[encoder];
}

int oracle_encoder_set_group_last_group_count(int group);
int oracle_encoder_set_group_last_group_count(int group)
{
	if (group < 0 || group >= osg_config.groups)
		return -1;
	return osg_fixture.last.group_count[group];
}

int oracle_encoder_set_group_last_group_member(int group, int index);
int oracle_encoder_set_group_last_group_member(int group, int index)
{
	if (group < 0 || group >= osg_config.groups || index < 0 || index >= OSG_MAX_ENCODERS)
		return -2;
	return osg_fixture.last.group_members[group][index];
}

unsigned oracle_encoder_set_group_last_log_count(void);
unsigned oracle_encoder_set_group_last_log_count(void)
{
	return osg_fixture.last.log_count;
}

int oracle_encoder_set_group_last_log_level(unsigned index);
int oracle_encoder_set_group_last_log_level(unsigned index)
{
	return index < osg_fixture.last.log_count ? osg_fixture.last.log_level[index] : -1;
}

const char *oracle_encoder_set_group_last_log_text(unsigned index);
const char *oracle_encoder_set_group_last_log_text(unsigned index)
{
	return index < osg_fixture.last.log_count ? osg_fixture.last.log_text[index] : "";
}

/* A mutant's second membership of the same encoder. */
void oracle_encoder_set_group_push_again(obs_encoder_group_t *group, obs_encoder_t *encoder);
void oracle_encoder_set_group_push_again(obs_encoder_group_t *group, obs_encoder_t *encoder)
{
	da_push_back(group->encoders, &encoder);
}

/* Where the real header puts the fields the adapter and the original touch. */
void oracle_encoder_set_group_layout(size_t *out);
void oracle_encoder_set_group_layout(size_t *out)
{
	out[0] = offsetof(struct obs_encoder_group, mutex);
	out[1] = offsetof(struct obs_encoder_group, encoders);
	out[2] = offsetof(struct obs_encoder_group, num_encoders_started);
	out[3] = offsetof(struct obs_encoder, encoder_group);
	out[4] = sizeof(((struct obs_encoder *)0)->context.control->ref.refs);
	out[5] = sizeof(((struct obs_encoder *)0)->active);
}
