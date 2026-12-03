/* Original output type enumeration with protocol, its production field
 * adapter, and a probe that runs the original and a candidate over one
 * thread-local real core.
 *
 * The original file is the extracted body of
 * libobs/obs-output-enum-types-with-protocol.c.h; the two symbols it calls
 * are renamed, so the registered-protocol gate is the oracle's original
 * check over the same fixture, bound by
 * oracle_output_protocol_registry_bind(). */
#include "obs-internal.h"
#include <stdbool.h>
#include <stddef.h>
#include <string.h>

#define OETP_MAX_OUTPUTS 16
#define OETP_MAX_CALLS 128
#define OETP_MAX_ID 64

#if defined(_MSC_VER)
static __declspec(thread) struct obs_core *output_enum_types_with_protocol_core;
static __declspec(thread) struct obs_output_info oetp_types[OETP_MAX_OUTPUTS];
#else
static _Thread_local struct obs_core *output_enum_types_with_protocol_core;
static _Thread_local struct obs_output_info oetp_types[OETP_MAX_OUTPUTS];
#endif

void oracle_output_protocol_registry_bind(struct obs_core *core);
bool oracle_obs_is_output_protocol_registered(const char *protocol);
/* The extract defines this under the renamed symbol: declare it first, as
 * obs.h declares the original (-Wmissing-prototypes is an error on macOS). */
void oracle_obs_enum_output_types_with_protocol(const char *protocol, void *data,
						bool (*enum_cb)(void *data, const char *id));

#define obs output_enum_types_with_protocol_core
#define obs_enum_output_types_with_protocol oracle_obs_enum_output_types_with_protocol
#define obs_is_output_protocol_registered oracle_obs_is_output_protocol_registered
#include "output-enum-types-with-protocol.inc"
#undef obs_is_output_protocol_registered
#undef obs_enum_output_types_with_protocol
#undef obs

static const struct obs_core *output_enum_types_with_protocol_current_core(void)
{
	return output_enum_types_with_protocol_core;
}

#define obs_core_texture_activity_core output_enum_types_with_protocol_current_core
#include "output_enum_types_with_protocol_fields.inc"
#undef obs_core_texture_activity_core

struct oracle_enum_output {
	const char *id;
	const char *protocols;
	uint32_t flags;
};

typedef void (*output_enum_types_with_protocol_fn)(const char *protocol, void *data,
						   bool (*enum_cb)(void *, const char *));

struct oetp_log {
	void *data;
	const char *ids[OETP_MAX_CALLS];
	unsigned char bytes[OETP_MAX_CALLS][OETP_MAX_ID];
	size_t lengths[OETP_MAX_CALLS];
	size_t num;
	size_t stop_after;
	bool data_ok;
	bool overflow;
	const struct oracle_enum_output *reentry;
	struct obs_output_info *types;
	size_t *types_num;
	bool reentered;
};

static bool oetp_record(void *data, const char *id)
{
	struct oetp_log *log = data;
	if (data != (void *)log)
		log->data_ok = false;
	if (log->num >= OETP_MAX_CALLS) {
		log->overflow = true;
		return false;
	}
	log->ids[log->num] = id;
	size_t length = 0;
	if (!id) {
		log->data_ok = false;
	} else {
		while (length + 1 < OETP_MAX_ID && id[length])
			length++;
		memcpy(log->bytes[log->num], id, length);
	}
	log->lengths[log->num] = length;
	log->num++;
	if (log->reentry && !log->reentered) {
		log->reentered = true;
		if (*log->types_num < OETP_MAX_OUTPUTS) {
			struct obs_output_info *slot = &log->types[*log->types_num];
			memset(slot, 0, sizeof(*slot));
			slot->id = log->reentry->id;
			slot->protocols = log->reentry->protocols;
			slot->flags = log->reentry->flags;
			(*log->types_num)++;
		}
	}
	return log->stop_after == 0 || log->num < log->stop_after;
}

static void oetp_build(const struct oracle_enum_output *outputs, size_t count)
{
	for (size_t i = 0; i < OETP_MAX_OUTPUTS; i++) {
		memset(&oetp_types[i], 0, sizeof(oetp_types[i]));
		if (i < count) {
			oetp_types[i].id = outputs[i].id;
			oetp_types[i].protocols = outputs[i].protocols;
			oetp_types[i].flags = outputs[i].flags;
		}
	}
}

static bool oetp_run(output_enum_types_with_protocol_fn fn, const char *protocol,
		     const struct oracle_enum_output *outputs, size_t output_count,
		     const struct oracle_enum_output *reentry, char **registered, size_t registered_count,
		     size_t stop_after, struct oetp_log *log, unsigned char *after, size_t *after_num)
{
	struct obs_core core;
	memset(&core, 0, sizeof(core));
	oetp_build(outputs, output_count);
	core.output_types.array = oetp_types;
	core.output_types.num = output_count;
	core.output_types.capacity = OETP_MAX_OUTPUTS;
	core.data.protocols.array = registered;
	core.data.protocols.num = registered_count;
	core.data.protocols.capacity = registered_count;

	memset(log, 0, sizeof(*log));
	log->data_ok = true;
	log->stop_after = stop_after;
	log->reentry = reentry;
	log->types = oetp_types;
	log->types_num = &core.output_types.num;

	output_enum_types_with_protocol_core = &core;
	oracle_output_protocol_registry_bind(&core);
	fn(protocol, log, oetp_record);
	output_enum_types_with_protocol_core = NULL;
	oracle_output_protocol_registry_bind(NULL);

	memcpy(after, oetp_types, sizeof(oetp_types));
	*after_num = core.output_types.num;
	return log->data_ok && !log->overflow;
}

bool oracle_output_enum_types_with_protocol_check(output_enum_types_with_protocol_fn candidate, const char *protocol,
						  const struct oracle_enum_output *outputs, size_t output_count,
						  const struct oracle_enum_output *reentry, char **registered,
						  size_t registered_count, size_t stop_after, const char **observed,
						  size_t observed_capacity, size_t *observed_num);
bool oracle_output_enum_types_with_protocol_check(output_enum_types_with_protocol_fn candidate, const char *protocol,
						  const struct oracle_enum_output *outputs, size_t output_count,
						  const struct oracle_enum_output *reentry, char **registered,
						  size_t registered_count, size_t stop_after, const char **observed,
						  size_t observed_capacity, size_t *observed_num)
{
	unsigned char original_after[sizeof(oetp_types)];
	unsigned char candidate_after[sizeof(oetp_types)];
	struct oetp_log original, tested;
	size_t original_num = 0, tested_num = 0;

	if (!candidate || !protocol || output_count > OETP_MAX_OUTPUTS || (output_count && !outputs) ||
	    (registered_count && !registered))
		return false;
	if (!oetp_run(oracle_obs_enum_output_types_with_protocol, protocol, outputs, output_count, reentry, registered,
		      registered_count, stop_after, &original, original_after, &original_num))
		return false;
	if (!oetp_run(candidate, protocol, outputs, output_count, reentry, registered, registered_count, stop_after,
		      &tested, candidate_after, &tested_num))
		return false;
	if (original.num != tested.num)
		return false;
	for (size_t i = 0; i < original.num; i++) {
		/* The id is borrowed from the fixture, so both sides must read the
		 * same pointer, not a copy. */
		if (original.ids[i] != tested.ids[i] || original.lengths[i] != tested.lengths[i] ||
		    memcmp(original.bytes[i], tested.bytes[i], original.lengths[i]) != 0)
			return false;
	}
	/* The callback's registrations included: the fixtures are byte for byte
	 * the same after both calls. */
	if (original_num != tested_num || memcmp(original_after, candidate_after, sizeof(original_after)) != 0)
		return false;
	if (observed) {
		if (observed_capacity < original.num)
			return false;
		memcpy(observed, original.ids, original.num * sizeof(original.ids[0]));
	}
	if (observed_num)
		*observed_num = original.num;
	return true;
}
