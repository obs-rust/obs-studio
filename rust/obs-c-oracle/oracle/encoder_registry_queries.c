/* Real-header fixture and unchanged C query definitions. Both sides look
 * the type up with the Rust find_encoder (#6661), which reads this thread's
 * encoder registry through the production adapter of oracle/info_lookup.c. */
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <string.h>

enum obs_encoder_type oracle_obs_get_encoder_type(const char *id);
uint32_t oracle_obs_get_encoder_caps(const char *id);
struct obs_core *oracle_encoder_registry_exchange_core(struct obs_core *core);
void oracle_encoder_info_lookup_reset(void);
size_t oracle_encoder_info_lookup_started(void);

/* The original queries look types up with the original find_encoder() (oracle/info_lookup.c). */
struct obs_encoder_info *oracle_find_encoder(const char *id);
#define find_encoder oracle_find_encoder
#define obs_get_encoder_type oracle_obs_get_encoder_type
#define obs_get_encoder_caps oracle_obs_get_encoder_caps
#include "libobs/obs-encoder-registry-queries.c.h"
#undef find_encoder
#undef obs_get_encoder_type
#undef obs_get_encoder_caps
#include "encoder_registry_query_fields.inc"

typedef enum obs_encoder_type (*registry_type_query)(const char *);
typedef uint32_t (*registry_caps_query)(const char *);

bool oracle_encoder_registry_check(const char *const *ids, const int *kinds, const uint32_t *caps, size_t count,
				   const char *needle, registry_type_query get_type, registry_caps_query get_caps);
bool oracle_encoder_registry_check(const char *const *ids, const int *kinds, const uint32_t *caps, size_t count,
				   const char *needle, registry_type_query get_type, registry_caps_query get_caps)
{
	struct obs_core core = {0};
	struct obs_core before_core;
	struct obs_encoder_info entries[8] = {0};
	struct obs_encoder_info before[8];
	if (count > 8)
		return false;
	for (size_t i = 0; i < count; ++i) {
		entries[i].id = ids[i];
		entries[i].type = (enum obs_encoder_type)kinds[i];
		entries[i].caps = caps[i];
		entries[i].codec = "untouched codec";
		entries[i].type_data = &entries[i];
	}
	core.encoder_types.array = entries;
	core.encoder_types.num = count;
	core.encoder_types.capacity = 8;
	memcpy(before, entries, sizeof(entries));
	memcpy(&before_core, &core, sizeof(core));
	struct obs_core *previous = oracle_encoder_registry_exchange_core(&core);
	/* One lookup per query, seen as it reads the registry: a NULL ID reads
	 * nothing (#6661). The asked ID no longer crosses to the oracle (the Rust
	 * lookup reads it itself); the answers below are compared with the
	 * original queries instead. */
	const size_t lookups = needle ? 1 : 0;
	oracle_encoder_info_lookup_reset();
	enum obs_encoder_type type = get_type(needle);
	bool valid = oracle_encoder_info_lookup_started() == lookups;
	oracle_encoder_info_lookup_reset();
	uint32_t bits = get_caps(needle);
	valid = valid && oracle_encoder_info_lookup_started() == lookups;
	valid = valid && type == oracle_obs_get_encoder_type(needle) && bits == oracle_obs_get_encoder_caps(needle);
	for (size_t i = 0; i < count; ++i) {
		struct obs_encoder_registry_query_fields fields = obs_encoder_registry_query_fields(&entries[i]);
		valid = valid && fields.kind == &entries[i].type && fields.caps == &entries[i].caps;
	}
	valid = valid && memcmp(entries, before, sizeof(entries)) == 0 &&
		memcmp(&core, &before_core, sizeof(core)) == 0;
	oracle_encoder_registry_exchange_core(previous);
	return valid;
}

void oracle_encoder_registry_layout(size_t *layout);
void oracle_encoder_registry_layout(size_t *layout)
{
	layout[0] = sizeof(struct obs_encoder_registry_query_fields);
	layout[1] = _Alignof(struct obs_encoder_registry_query_fields);
	layout[2] = offsetof(struct obs_encoder_registry_query_fields, kind);
	layout[3] = offsetof(struct obs_encoder_registry_query_fields, caps);
	layout[4] = sizeof(enum obs_encoder_type);
	layout[5] = _Alignof(enum obs_encoder_type);
	layout[6] = OBS_ENCODER_AUDIO;
	layout[7] = OBS_ENCODER_VIDEO;
	layout[8] = OBS_ENCODER_CAP_DYN_BITRATE;
}
