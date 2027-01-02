/* Original job dispatch of one frame of the GPU encode thread (#7707),
 * renamed oracle_obs_gpu_encode_dispatch, with the key gate it calls taken
 * from the original too. The Tier 3 probe runs the same frames through it
 * and through the Rust entry and compares the calls and the keys. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"

uint64_t oracle_obs_gpu_encode_dispatch(const struct gpu_encode_dispatch *dispatch);
uint64_t oracle_obs_encoder_gpu_gates_next_key(size_t lock_count, size_t num_encoders, uint64_t next_key);

#define obs_gpu_encode_dispatch oracle_obs_gpu_encode_dispatch
#define obs_encoder_gpu_gates_next_key oracle_obs_encoder_gpu_gates_next_key
#include "gpu-encode-dispatch.inc"
#undef obs_encoder_gpu_gates_next_key
#undef obs_gpu_encode_dispatch
