/* Original keyed-mutex hand-off of the GPU encode thread's parallel jobs
 * (#6573, #7707), renamed oracle_obs_gpu_encode_sync_*, over real pthreads
 * and the oracle's own bmem and darray. The Tier 3 probe runs the same jobs
 * through it and through the Rust entries and compares the order in which
 * they got past their waits. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"

struct gpu_encode_sync *oracle_obs_gpu_encode_sync_create(void);
void oracle_obs_gpu_encode_sync_begin(struct gpu_encode_sync *sync, size_t jobs);
void oracle_obs_gpu_encode_sync_wait_predecessor(struct gpu_encode_sync *sync, size_t job_index);
void oracle_obs_gpu_encode_sync_done(struct gpu_encode_sync *sync, size_t job_index);
void oracle_obs_gpu_encode_sync_destroy(struct gpu_encode_sync *sync);

#define obs_gpu_encode_sync_create oracle_obs_gpu_encode_sync_create
#define obs_gpu_encode_sync_begin oracle_obs_gpu_encode_sync_begin
#define obs_gpu_encode_sync_wait_predecessor oracle_obs_gpu_encode_sync_wait_predecessor
#define obs_gpu_encode_sync_done oracle_obs_gpu_encode_sync_done
#define obs_gpu_encode_sync_destroy oracle_obs_gpu_encode_sync_destroy
#include "gpu-encode-sync.inc"
#undef obs_gpu_encode_sync_create
#undef obs_gpu_encode_sync_begin
#undef obs_gpu_encode_sync_wait_predecessor
#undef obs_gpu_encode_sync_done
#undef obs_gpu_encode_sync_destroy
