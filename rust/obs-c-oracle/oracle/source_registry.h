/* The registries of sources and canvases (#7702) for the fixtures of the source
 * oracles.
 *
 * The hybrid keeps them in obs-core and not in obs->data.sources, public_sources,
 * canvases and named_canvases. A fixture still fills the hash tables of its core for the
 * original C. For the Rust run it calls oracle_source_registry_use(), and
 * oracle_source_registry_sync() after each change of its tables. The adapters
 * of the registry (obs_context_registry_slot() and the others) then use that
 * core on this thread. They take no lock and trace nothing.
 *
 * obs-c-oracle does not link obs-core, so the test hands the calls in. */
#pragma once

#include "obs-internal.h"

/* The tables. The first two are also `public_only`, false and true. */
enum oracle_registry {
	ORACLE_SOURCES,
	ORACLE_PUBLIC_SOURCES,
	ORACLE_CANVASES,
	ORACLE_NAMED_CANVASES,
	ORACLE_REGISTRIES,
};

struct oracle_source_registry_ops {
	void (*insert)(int registry, struct obs_context_data *context, const char *key);
	void (*remove)(int registry, struct obs_context_data *context);
	bool (*contains)(int registry, const struct obs_context_data *context);
	struct obs_context_data *(*find)(int registry, const char *key);
	struct obs_context_data *(*walk)(int registry, uint64_t *place);
	/* `registry` is the address of canvas->sources_registry. */
	void (*canvas_insert)(void **registry, struct obs_context_data *context, const char *key);
	void (*canvas_remove)(void **registry, struct obs_context_data *context);
	struct obs_context_data *(*canvas_first)(void **registry);
};

/* The calls, the same for every thread. */
void oracle_source_registry_set_ops(const struct oracle_source_registry_ops *ops);
const struct oracle_source_registry_ops *oracle_source_registry_ops(void);
/* Route this thread's adapters to core; NULL ends that. */
void oracle_source_registry_use(struct obs_core *core);
/* Make the registries list what the hash tables of the core list. */
void oracle_source_registry_sync(void);
/* Take every source out, and end the use. */
void oracle_source_registry_end(void);
size_t oracle_source_registry_count(bool public_only);
/* The same for one canvas: list in its registry what the hash links of its
 * table list, and empty the registry again. */
void oracle_canvas_registry_fill(struct obs_canvas *canvas);
void oracle_canvas_registry_end(struct obs_canvas *canvas);
/* obs_source_registry_walk() of the C reference, over the hash tables of the
 * core in use. */
struct obs_context_data *oracle_source_registry_original_walk(bool public_only, uint64_t *place);
/* obs_canvas_list_walk() of the C reference, likewise. */
struct obs_context_data *oracle_canvas_list_original_walk(bool named_only, uint64_t *place);
