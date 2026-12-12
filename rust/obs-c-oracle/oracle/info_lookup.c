/* The encoder and output type registries of the oracle's tests, the
 * production registry adapter over them, and the original find_encoder()
 * and find_output() (#6661).
 *
 * Each test thread installs its own encoder and output core
 * (oracle_encoder_registry_exchange_core, oracle_output_type_exchange_core;
 * none by default). The Rust find_encoder and find_output read them through
 * the production adapter (libobs/obs-output-info-lookup-fields.c.h, compiled
 * here once, under its real names, the one definition of each adapter in
 * the oracle library); the originals, renamed oracle_*, read the same cores
 * directly. The encoder adapter counts the lookups that start on this
 * thread for oracle/encoder_registry_queries.c. */
#include "libobs/build/libobs.pch.h"
#include <string.h>

#if defined(_MSC_VER)
#define IL_TLS __declspec(thread)
#else
#define IL_TLS _Thread_local
#endif

static IL_TLS struct obs_core *info_lookup_encoder_core;
static IL_TLS struct obs_core *info_lookup_output_core;

/* Install `core` (NULL: none) as this thread's encoder registry; returns the
 * previous one. */
struct obs_core *oracle_encoder_registry_exchange_core(struct obs_core *core);
struct obs_core *oracle_encoder_registry_exchange_core(struct obs_core *core)
{
	struct obs_core *previous = info_lookup_encoder_core;
	info_lookup_encoder_core = core;
	return previous;
}

/* Install `core` (NULL: none) as this thread's output registry; returns the
 * previous one. */
struct obs_core *oracle_output_type_exchange_core(struct obs_core *core);
struct obs_core *oracle_output_type_exchange_core(struct obs_core *core)
{
	struct obs_core *previous = info_lookup_output_core;
	info_lookup_output_core = core;
	return previous;
}

/* The production adapter, under renamed names, once over each registry. */
size_t info_lookup_real_encoder_count(void);
struct obs_encoder_info *info_lookup_real_encoder_entry(size_t index);
const char *info_lookup_real_encoder_id(const struct obs_encoder_info *info);
size_t info_lookup_unused_output_count(void);
const struct obs_output_info *info_lookup_unused_output_entry(size_t index);
const char *info_lookup_unused_output_id(const struct obs_output_info *info);
#define obs info_lookup_encoder_core
#define obs_encoder_info_lookup_count info_lookup_real_encoder_count
#define obs_encoder_info_lookup_entry info_lookup_real_encoder_entry
#define obs_encoder_info_lookup_id info_lookup_real_encoder_id
#define obs_output_info_lookup_count info_lookup_unused_output_count
#define obs_output_info_lookup_entry info_lookup_unused_output_entry
#define obs_output_info_lookup_id info_lookup_unused_output_id
#include "libobs/obs-output-info-lookup-fields.c.h"
#undef obs_output_info_lookup_id
#undef obs_output_info_lookup_entry
#undef obs_output_info_lookup_count
#undef obs_encoder_info_lookup_id
#undef obs_encoder_info_lookup_entry
#undef obs_encoder_info_lookup_count
#undef obs

size_t info_lookup_unused_encoder_count(void);
struct obs_encoder_info *info_lookup_unused_encoder_entry(size_t index);
const char *info_lookup_unused_encoder_id(const struct obs_encoder_info *info);
#define obs info_lookup_output_core
#define obs_encoder_info_lookup_count info_lookup_unused_encoder_count
#define obs_encoder_info_lookup_entry info_lookup_unused_encoder_entry
#define obs_encoder_info_lookup_id info_lookup_unused_encoder_id
#include "libobs/obs-output-info-lookup-fields.c.h"
#undef obs_encoder_info_lookup_id
#undef obs_encoder_info_lookup_entry
#undef obs_encoder_info_lookup_count
#undef obs

/* Encoder lookups are seen as they start: a lookup reads the count first,
 * and again after each entry's ID, so a count read that does not follow an
 * ID read starts one (a NULL asked ID reads nothing and is not seen). */
enum info_lookup_read { IL_READ_NONE, IL_READ_COUNT, IL_READ_ENTRY, IL_READ_ID };
static IL_TLS enum info_lookup_read info_lookup_encoder_last;
static IL_TLS size_t info_lookup_encoder_started;

/* Forget the encoder lookups seen on this thread. */
void oracle_encoder_info_lookup_reset(void);
void oracle_encoder_info_lookup_reset(void)
{
	info_lookup_encoder_last = IL_READ_NONE;
	info_lookup_encoder_started = 0;
}

/* How many encoder lookups started on this thread since the last reset. */
size_t oracle_encoder_info_lookup_started(void);
size_t oracle_encoder_info_lookup_started(void)
{
	return info_lookup_encoder_started;
}

size_t obs_encoder_info_lookup_count(void);
struct obs_encoder_info *obs_encoder_info_lookup_entry(size_t index);
const char *obs_encoder_info_lookup_id(const struct obs_encoder_info *info);

size_t obs_encoder_info_lookup_count(void)
{
	if (info_lookup_encoder_last != IL_READ_ID)
		++info_lookup_encoder_started;
	info_lookup_encoder_last = IL_READ_COUNT;
	return info_lookup_real_encoder_count();
}

struct obs_encoder_info *obs_encoder_info_lookup_entry(size_t index)
{
	info_lookup_encoder_last = IL_READ_ENTRY;
	return info_lookup_real_encoder_entry(index);
}

const char *obs_encoder_info_lookup_id(const struct obs_encoder_info *info)
{
	info_lookup_encoder_last = IL_READ_ID;
	return info_lookup_real_encoder_id(info);
}

/* The originals, renamed, over the same thread-local cores. */
struct obs_encoder_info *oracle_find_encoder(const char *id);
const struct obs_output_info *oracle_find_output(const char *id);
#define obs info_lookup_encoder_core
#define find_encoder oracle_find_encoder
#include "libobs/obs-encoder-info-lookup.c.h"
#undef find_encoder
#undef obs
#define obs info_lookup_output_core
#define find_output oracle_find_output
#include "libobs/obs-output-info-lookup.c.h"
#undef find_output
#undef obs

#define INFO_LOOKUP_MAX 32

typedef struct obs_encoder_info *(*encoder_lookup_fn)(const char *);
typedef const struct obs_output_info *(*output_lookup_fn)(const char *);

/* Register `ids` (none NULL) as this thread's encoder types, then look `id`
 * up with the production find_encoder (`lookup`) and the original C.
 * Writes each found index (or -1) and returns whether the registry and core
 * are unchanged and both found the same entry address. `id` may be NULL
 * only when `num` is 0: the original crashes on it otherwise. */
bool oracle_encoder_info_lookup_check(const char *const *ids, size_t num, const char *id, encoder_lookup_fn lookup,
				      ptrdiff_t *rust_index, ptrdiff_t *c_index);
bool oracle_encoder_info_lookup_check(const char *const *ids, size_t num, const char *id, encoder_lookup_fn lookup,
				      ptrdiff_t *rust_index, ptrdiff_t *c_index)
{
	struct obs_encoder_info types[INFO_LOOKUP_MAX] = {0};
	struct obs_encoder_info before[INFO_LOOKUP_MAX];
	struct obs_core core = {0};
	struct obs_core before_core;
	if (num > INFO_LOOKUP_MAX || (id == NULL && num != 0))
		return false;
	for (size_t i = 0; i < num; i++) {
		if (!ids[i])
			return false;
		types[i].id = ids[i];
		types[i].caps = (uint32_t)i;
	}
	core.encoder_types.array = num ? types : NULL;
	core.encoder_types.num = num;
	core.encoder_types.capacity = INFO_LOOKUP_MAX;
	memcpy(before, types, sizeof(types));
	memcpy(&before_core, &core, sizeof(core));
	struct obs_core *previous = oracle_encoder_registry_exchange_core(&core);

	struct obs_encoder_info *rust = lookup(id);
	struct obs_encoder_info *c = oracle_find_encoder(id);
	*rust_index = rust ? rust - types : -1;
	*c_index = c ? c - types : -1;
	bool same = rust == c && memcmp(before, types, sizeof(types)) == 0 &&
		    memcmp(&before_core, &core, sizeof(core)) == 0;
	oracle_encoder_registry_exchange_core(previous);
	return same;
}

/* As above, over this thread's output types with the production find_output.
 * A NULL `id` is compared whatever the registry: the original returns NULL
 * for it before the loop. */
bool oracle_output_info_lookup_check(const char *const *ids, size_t num, const char *id, output_lookup_fn lookup,
				     ptrdiff_t *rust_index, ptrdiff_t *c_index);
bool oracle_output_info_lookup_check(const char *const *ids, size_t num, const char *id, output_lookup_fn lookup,
				     ptrdiff_t *rust_index, ptrdiff_t *c_index)
{
	struct obs_output_info types[INFO_LOOKUP_MAX] = {0};
	struct obs_output_info before[INFO_LOOKUP_MAX];
	struct obs_core core = {0};
	struct obs_core before_core;
	if (num > INFO_LOOKUP_MAX)
		return false;
	for (size_t i = 0; i < num; i++) {
		if (!ids[i])
			return false;
		types[i].id = ids[i];
		types[i].flags = (uint32_t)i;
	}
	core.output_types.array = num ? types : NULL;
	core.output_types.num = num;
	core.output_types.capacity = INFO_LOOKUP_MAX;
	memcpy(before, types, sizeof(types));
	memcpy(&before_core, &core, sizeof(core));
	struct obs_core *previous = oracle_output_type_exchange_core(&core);

	const struct obs_output_info *rust = lookup(id);
	const struct obs_output_info *c = oracle_find_output(id);
	*rust_index = rust ? rust - types : -1;
	*c_index = c ? c - types : -1;
	bool same = rust == c && memcmp(before, types, sizeof(types)) == 0 &&
		    memcmp(&before_core, &core, sizeof(core)) == 0;
	oracle_output_type_exchange_core(previous);
	return same;
}

/* With nothing registered neither original reads the asked ID (strcmp is
 * inside the loop), and find_output() reads no core for a NULL ID: every
 * side takes an unreadable pointer and finds nothing, and both find_output
 * sides find nothing for NULL with no core installed. */
bool oracle_info_lookup_unread_id(encoder_lookup_fn encoder, output_lookup_fn output);
bool oracle_info_lookup_unread_id(encoder_lookup_fn encoder, output_lookup_fn output)
{
	const char *unreadable = (const char *)(uintptr_t)1;
	struct obs_core empty = {0};
	struct obs_core *previous_encoder = oracle_encoder_registry_exchange_core(&empty);
	struct obs_core *previous_output = oracle_output_type_exchange_core(&empty);
	bool ok = encoder(unreadable) == NULL && oracle_find_encoder(unreadable) == NULL &&
		  output(unreadable) == NULL && oracle_find_output(unreadable) == NULL;
	oracle_output_type_exchange_core(NULL);
	ok = ok && output(NULL) == NULL && oracle_find_output(NULL) == NULL;
	oracle_encoder_registry_exchange_core(previous_encoder);
	oracle_output_type_exchange_core(previous_output);
	return ok;
}

/* The intentional differences, production side only: with a registered NULL
 * ID first, the empty ID finds nothing and "a" finds the second entry, and
 * a NULL asked encoder ID finds nothing and reads no core (none is
 * installed for it). The originals are not called: they would crash in
 * strcmp. */
bool oracle_info_lookup_null_ids(encoder_lookup_fn encoder, output_lookup_fn output);
bool oracle_info_lookup_null_ids(encoder_lookup_fn encoder, output_lookup_fn output)
{
	struct obs_encoder_info encoders[2] = {{.id = NULL}, {.id = "a"}};
	struct obs_output_info outputs[2] = {{.id = NULL}, {.id = "a"}};
	struct obs_core core = {0};
	core.encoder_types.array = encoders;
	core.encoder_types.num = 2;
	core.encoder_types.capacity = 2;
	core.output_types.array = outputs;
	core.output_types.num = 2;
	core.output_types.capacity = 2;
	struct obs_core *previous_encoder = oracle_encoder_registry_exchange_core(&core);
	struct obs_core *previous_output = oracle_output_type_exchange_core(&core);
	bool ok = encoder("") == NULL && encoder("a") == &encoders[1] && encoder(NULL) == NULL && output("") == NULL &&
		  output("a") == &outputs[1] && output(NULL) == NULL;
	oracle_encoder_registry_exchange_core(NULL);
	ok = ok && encoder(NULL) == NULL;
	oracle_encoder_registry_exchange_core(previous_encoder);
	oracle_output_type_exchange_core(previous_output);
	return ok;
}
