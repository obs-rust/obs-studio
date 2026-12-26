/* The registries of sources (#7702) for the fixtures of the source oracles.
 *
 * The hybrid keeps the sources in obs-core and not in obs->data.sources and
 * public_sources. A fixture still fills the hash tables of its core for the
 * original C. For the Rust run it calls oracle_source_registry_use(), and
 * oracle_source_registry_sync() after each change of its tables. The adapters
 * of the registry (obs_context_registry_slot() and the others) then use that
 * core on this thread. They take no lock and trace nothing.
 *
 * obs-c-oracle does not link obs-core, so the test hands the calls in. */
#pragma once

#include "obs-internal.h"

struct oracle_source_registry_ops {
	void (*insert)(bool public_only, struct obs_context_data *context, const char *key);
	void (*remove)(bool public_only, struct obs_context_data *context);
	bool (*contains)(bool public_only, const struct obs_context_data *context);
	struct obs_context_data *(*find)(bool public_only, const char *key);
	struct obs_context_data *(*walk)(bool public_only, uint64_t *place);
	/* The list of one canvas. */
	void (*canvas_insert)(obs_canvas_t *canvas, obs_source_t *source);
	void (*canvas_remove)(obs_canvas_t *canvas, obs_source_t *source);
	obs_source_t *(*canvas_walk)(obs_canvas_t *canvas, uint64_t *place);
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
/* obs_source_registry_walk() of the C reference, over the hash tables of the
 * core in use. */
struct obs_context_data *oracle_source_registry_original_walk(bool public_only, uint64_t *place);

/* The same for the list of one canvas, which needs no core in use: make its
 * registry list what canvas->sources lists, and take every source out. The
 * sources need a name of their own. */
void oracle_canvas_sources_sync(obs_canvas_t *canvas);
void oracle_canvas_sources_end(obs_canvas_t *canvas);
