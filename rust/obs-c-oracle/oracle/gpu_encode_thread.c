/* Original thread of a mix's GPU encode loop (#7707): the pthread_t and
 * started flag the mix held, as a handle, renamed
 * oracle_obs_gpu_encode_thread_*, over the oracle's own bmem and the host's
 * pthread_create()/pthread_join(). The Tier 3 probe starts and joins the
 * same bodies through it and through the Rust entries and compares what
 * the bodies saw and when each join returned. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"

struct gpu_encode_thread_handle *oracle_obs_gpu_encode_thread_start(gpu_encode_thread_fn fn, void *param);
void oracle_obs_gpu_encode_thread_join(struct gpu_encode_thread_handle *thread);

#define obs_gpu_encode_thread_start oracle_obs_gpu_encode_thread_start
#define obs_gpu_encode_thread_join oracle_obs_gpu_encode_thread_join
#include "gpu-encode-thread.inc"
#undef obs_gpu_encode_thread_start
#undef obs_gpu_encode_thread_join
