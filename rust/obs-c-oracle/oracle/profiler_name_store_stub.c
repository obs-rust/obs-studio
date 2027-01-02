/* Test-only fallback for the public profiler name store accessor. obs-core
 * exports the real Rust shim, so this definition lives in its own archive
 * member: a link that already has the shim (obs-tests-core) never pulls it,
 * while the media-io unit tests, which link this oracle without obs-core,
 * resolve the FFI call from here. Strong on Windows for #291. Weak
 * elsewhere: a backend that emits obs-core as one object (Forge,
 * 0xtlt/forge#1911) can pull this member before that object arrives, and
 * the real shim must then win instead of colliding. */
#include <stddef.h>

typedef struct profiler_name_store profiler_name_store_t;

#ifdef _WIN32
#define ORACLE_FALLBACK
#else
#define ORACLE_FALLBACK __attribute__((weak))
#endif

ORACLE_FALLBACK profiler_name_store_t *obs_get_profiler_name_store(void);

profiler_name_store_t *obs_get_profiler_name_store(void)
{
	return NULL;
}
