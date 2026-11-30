/* The original public source constructors (obs-source-public-constructors.c.h)
 * and the real fields adapter of their Rust port, both over one recording
 * stand-in of obs_source_create_internal_entry(). The handles are never read,
 * so any value is passed through as it came. These doubles exist only in the
 * oracle test archive, never in libobs. */
#include "libobs/build/libobs.pch.h"
#include <string.h>

struct spc_record {
	unsigned calls;
	const char *id;
	const char *name;
	const char *uuid;
	obs_data_t *settings;
	obs_data_t *hotkey_data;
	bool private;
	uint32_t last_obs_ver;
	obs_canvas_t *canvas;
	obs_source_t *result;
};
/* Another oracle whose Rust path reaches a constructor (canvas_scene.c, by
 * obs_source_create_canvas()) answers through a hook while it runs. */
typedef obs_source_t *(*oracle_spc_hook_fn)(const char *id, const char *name, const char *uuid, obs_data_t *settings,
					    obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver,
					    obs_canvas_t *canvas);
#if defined(_MSC_VER)
static __declspec(thread) struct spc_record *spc_current;
static __declspec(thread) struct spc_record spc_storage;
static __declspec(thread) oracle_spc_hook_fn spc_hook;
#else
static _Thread_local struct spc_record *spc_current;
static _Thread_local struct spc_record spc_storage;
static _Thread_local oracle_spc_hook_fn spc_hook;
#endif

/* Set (or clear, with NULL) this thread's hook. */
void oracle_spc_set_hook(oracle_spc_hook_fn hook);
void oracle_spc_set_hook(oracle_spc_hook_fn hook)
{
	spc_hook = hook;
}

obs_source_t *oracle_spc_entry(const char *id, const char *name, const char *uuid, obs_data_t *settings,
			       obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver, obs_canvas_t *canvas);
obs_source_t *oracle_spc_entry(const char *id, const char *name, const char *uuid, obs_data_t *settings,
			       obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver, obs_canvas_t *canvas)
{
	struct spc_record *r = spc_current;
	if (!r && spc_hook)
		return spc_hook(id, name, uuid, settings, hotkey_data, private, last_obs_ver, canvas);
	/* Callers that only link the constructors (the scene serialization
	 * shim's standalone category) get no source, as no type is registered. */
	if (!r)
		return NULL;
	r->calls++;
	r->id = id;
	r->name = name;
	r->uuid = uuid;
	r->settings = settings;
	r->hotkey_data = hotkey_data;
	r->private = private;
	r->last_obs_ver = last_obs_ver;
	r->canvas = canvas;
	return r->result;
}

obs_source_t *oracle_obs_source_create(const char *id, const char *name, obs_data_t *settings, obs_data_t *hotkey_data);
obs_source_t *oracle_obs_source_create_private(const char *id, const char *name, obs_data_t *settings);
obs_source_t *oracle_obs_source_create_canvas(obs_canvas_t *canvas, const char *id, const char *name,
					      obs_data_t *settings, obs_data_t *hotkey_data);
obs_source_t *oracle_obs_source_create_private_with_canvas(obs_canvas_t *canvas, const char *id, const char *name,
							   obs_data_t *settings);
obs_source_t *oracle_obs_source_create_set_last_ver(obs_canvas_t *canvas, const char *id, const char *name,
						    const char *uuid, obs_data_t *settings, obs_data_t *hotkey_data,
						    uint32_t last_obs_ver, bool is_private);

#define obs_source_create_internal_entry oracle_spc_entry
#define obs_source_create oracle_obs_source_create
#define obs_source_create_private oracle_obs_source_create_private
#define obs_source_create_canvas oracle_obs_source_create_canvas
#define obs_source_create_private_with_canvas oracle_obs_source_create_private_with_canvas
#define obs_source_create_set_last_ver oracle_obs_source_create_set_last_ver
#include "source-public-constructors.inc"
#undef obs_source_create_set_last_ver
#undef obs_source_create_private_with_canvas
#undef obs_source_create_canvas
#undef obs_source_create_private
#undef obs_source_create
/* The real adapter, obs_source_public_constructors_create_internal(), that
 * the Rust exports call. */
#include "source-public-constructors-fields.inc"
#undef obs_source_create_internal_entry

/* Start recording one constructor call; it will return `result`. */
void oracle_spc_begin(obs_source_t *result);
void oracle_spc_begin(obs_source_t *result)
{
	memset(&spc_storage, 0, sizeof(spc_storage));
	spc_storage.result = result;
	spc_current = &spc_storage;
}

/* Stop recording; the number of entry calls, and the last call's arguments. */
unsigned oracle_spc_end(const char **id, const char **name, const char **uuid, obs_data_t **settings,
			obs_data_t **hotkey_data, bool *private, uint32_t *last_obs_ver, obs_canvas_t **canvas);
unsigned oracle_spc_end(const char **id, const char **name, const char **uuid, obs_data_t **settings,
			obs_data_t **hotkey_data, bool *private, uint32_t *last_obs_ver, obs_canvas_t **canvas)
{
	*id = spc_storage.id;
	*name = spc_storage.name;
	*uuid = spc_storage.uuid;
	*settings = spc_storage.settings;
	*hotkey_data = spc_storage.hotkey_data;
	*private = spc_storage.private;
	*last_obs_ver = spc_storage.last_obs_ver;
	*canvas = spc_storage.canvas;
	spc_current = NULL;
	return spc_storage.calls;
}

/* The adapter itself, for the parity test's mutants. */
obs_source_t *oracle_spc_adapter(const char *id, const char *name, const char *uuid, obs_data_t *settings,
				 obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver, obs_canvas_t *canvas);
obs_source_t *oracle_spc_adapter(const char *id, const char *name, const char *uuid, obs_data_t *settings,
				 obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver, obs_canvas_t *canvas)
{
	return obs_source_public_constructors_create_internal(id, name, uuid, settings, hotkey_data, private,
							      last_obs_ver, canvas);
}
