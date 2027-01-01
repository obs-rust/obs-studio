/* Original signals of a mix's GPU encode thread (#7707): the semaphore, the
 * stop flag and the manual inactive event the mix held, renamed
 * oracle_obs_gpu_encode_signal_*, over the oracle's own bmem and threading.
 * The Tier 3 probe runs the same steps through it and through the Rust
 * entries and compares which waits have returned, and with what. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"

struct gpu_encode_signal *oracle_obs_gpu_encode_signal_create(void);
void oracle_obs_gpu_encode_signal_destroy(struct gpu_encode_signal *signal);
void oracle_obs_gpu_encode_signal_post(struct gpu_encode_signal *signal);
bool oracle_obs_gpu_encode_signal_wait(struct gpu_encode_signal *signal);
void oracle_obs_gpu_encode_signal_stop(struct gpu_encode_signal *signal);
void oracle_obs_gpu_encode_signal_busy(struct gpu_encode_signal *signal);
void oracle_obs_gpu_encode_signal_idle(struct gpu_encode_signal *signal);
void oracle_obs_gpu_encode_signal_wait_idle(struct gpu_encode_signal *signal);

#define obs_gpu_encode_signal_create oracle_obs_gpu_encode_signal_create
#define obs_gpu_encode_signal_destroy oracle_obs_gpu_encode_signal_destroy
#define obs_gpu_encode_signal_post oracle_obs_gpu_encode_signal_post
#define obs_gpu_encode_signal_wait oracle_obs_gpu_encode_signal_wait
#define obs_gpu_encode_signal_stop oracle_obs_gpu_encode_signal_stop
#define obs_gpu_encode_signal_busy oracle_obs_gpu_encode_signal_busy
#define obs_gpu_encode_signal_idle oracle_obs_gpu_encode_signal_idle
#define obs_gpu_encode_signal_wait_idle oracle_obs_gpu_encode_signal_wait_idle
#include "gpu-encode-signal.inc"
#undef obs_gpu_encode_signal_create
#undef obs_gpu_encode_signal_destroy
#undef obs_gpu_encode_signal_post
#undef obs_gpu_encode_signal_wait
#undef obs_gpu_encode_signal_stop
#undef obs_gpu_encode_signal_busy
#undef obs_gpu_encode_signal_idle
#undef obs_gpu_encode_signal_wait_idle
