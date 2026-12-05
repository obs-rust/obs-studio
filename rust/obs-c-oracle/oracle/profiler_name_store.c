/* The production field adapter over a test-owned core, so the obs-core shim
 * links in cargo tests. This stand-in names only name_store; it is not a
 * layout oracle. Tier 2 exercises the adapter with the real private header
 * and the real core. */
#include <stddef.h>

typedef struct profiler_name_store profiler_name_store_t;

struct obs_core {
	profiler_name_store_t *name_store;
};
static struct obs_core profiler_name_store_core;
static struct obs_core *obs = &profiler_name_store_core;

profiler_name_store_t *const *obs_core_profiler_name_store_field(void);

#include "context_profiler_name_store_fields.inc"

void oracle_profiler_name_store_set(profiler_name_store_t *store);
void oracle_profiler_name_store_set(profiler_name_store_t *store)
{
	profiler_name_store_core.name_store = store;
}
