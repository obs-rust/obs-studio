/* Test-only fallback for the public profiler name store accessor. obs-core
 * exports the real Rust shim, so this definition lives in its own archive
 * member: a link that already has the shim (obs-tests-core) never pulls it,
 * while the media-io unit tests, which link this oracle without obs-core,
 * resolve the FFI call from here. Strong on Windows for #291; on Unix a
 * strong archive member is pulled only by the reference that needs it. */
#include <stddef.h>

typedef struct profiler_name_store profiler_name_store_t;

profiler_name_store_t *obs_get_profiler_name_store(void);

profiler_name_store_t *obs_get_profiler_name_store(void)
{
	return NULL;
}
