/* Original worker pool of the GPU encode thread (#6573, #7707), renamed
 * oracle_obs_gpu_encode_pool_*, over the oracle's own threading helpers
 * (os_sem_*, os_set_thread_name) and real pthreads. The Tier 3 probe runs
 * the same recording job through it and through the Rust entries and
 * compares which thread ran each index of each run. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"

struct gpu_encode_pool *oracle_obs_gpu_encode_pool_create(void);
bool oracle_obs_gpu_encode_pool_ensure(struct gpu_encode_pool *pool, size_t needed);
void oracle_obs_gpu_encode_pool_run(struct gpu_encode_pool *pool, size_t count, gpu_encode_pool_job_t job, void *param);
void oracle_obs_gpu_encode_pool_destroy(struct gpu_encode_pool *pool);

#define obs_gpu_encode_pool_create oracle_obs_gpu_encode_pool_create
#define obs_gpu_encode_pool_ensure oracle_obs_gpu_encode_pool_ensure
#define obs_gpu_encode_pool_run oracle_obs_gpu_encode_pool_run
#define obs_gpu_encode_pool_destroy oracle_obs_gpu_encode_pool_destroy
#include "gpu-encode-pool.inc"
#undef obs_gpu_encode_pool_create
#undef obs_gpu_encode_pool_ensure
#undef obs_gpu_encode_pool_run
#undef obs_gpu_encode_pool_destroy
