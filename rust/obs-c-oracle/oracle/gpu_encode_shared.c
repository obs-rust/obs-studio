/* Original shared-output marking of the GPU encode thread's parallel jobs
 * (#7707), renamed oracle_obs_gpu_encode_mark_shared. The Tier 3 probe runs
 * the same refs through it and through the Rust entry and compares the
 * flags. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"

void oracle_obs_gpu_encode_mark_shared(struct gpu_encode_output_ref *refs, size_t num_refs);

#define obs_gpu_encode_mark_shared oracle_obs_gpu_encode_mark_shared
#include "gpu-encode-shared.inc"
#undef obs_gpu_encode_mark_shared
