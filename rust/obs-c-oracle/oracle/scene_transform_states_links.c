/* Test-only link stand-in: obs_get_source_by_uuid()
 * under libobs's own name, for the test
 * binaries that link the obs-scene shims without libobs.
 * obs_sceneitem_get_info2() and obs_sceneitem_set_info2() are the obs-scene
 * shims themselves now (rust/obs-scene/src/ffi/item_info_getters.rs and
 * item_set_info2.rs).
 *
 * The transform snapshot/restore shims
 * (rust/obs-scene/src/ffi/transform_states.rs) export
 * obs_scene_save_transform_states() and obs_scene_load_transform_states(),
 * whose host calls name it. The MSVC, MinGW and macOS linkers want every
 * symbol an object names resolved, used or not, so obs-tests-core needs a
 * definition; libobs has the real ones.
 *
 * The tests never reach it: they run the shims with a Host of their own,
 * and the parity tests use the oracle's sts_ collaborators
 * (oracle/scene_transform_states.c). */

#include "obs.h"

/* Weak outside Windows: where the real Rust export is also linked it must win,
 * even when the backend emits its whole crate as one object and this member was
 * pulled first (Forge, 0xtlt/forge#1911). */
#ifdef _WIN32
#define ORACLE_FALLBACK
#else
#define ORACLE_FALLBACK __attribute__((weak))
#endif

ORACLE_FALLBACK obs_source_t *obs_get_source_by_uuid(const char *uuid)
{
	UNUSED_PARAMETER(uuid);
	return NULL;
}
