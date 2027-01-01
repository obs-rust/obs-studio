/* Original teardown gate of a mix's GPU encoders (#7707): the lifecycle
 * mutex, the teardown condition, the tearing-down flag and the stop-waiter
 * count the mix held, renamed oracle_obs_gpu_encode_gate_*, over the oracle's
 * own bmem and threading. The Tier 3 probe runs the same steps through it and
 * through the Rust entries and compares which calls have returned, and with
 * what. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"

struct gpu_encode_gate *oracle_obs_gpu_encode_gate_create(void);
void oracle_obs_gpu_encode_gate_destroy(struct gpu_encode_gate *gate);
void oracle_obs_gpu_encode_gate_lock(struct gpu_encode_gate *gate);
void oracle_obs_gpu_encode_gate_unlock(struct gpu_encode_gate *gate);
bool oracle_obs_gpu_encode_gate_wait(struct gpu_encode_gate *gate);
bool oracle_obs_gpu_encode_gate_wake(struct gpu_encode_gate *gate);
bool oracle_obs_gpu_encode_gate_tearing_down(struct gpu_encode_gate *gate);
void oracle_obs_gpu_encode_gate_set_tearing_down(struct gpu_encode_gate *gate, bool tearing_down);
void oracle_obs_gpu_encode_gate_add_waiter(struct gpu_encode_gate *gate);
bool oracle_obs_gpu_encode_gate_remove_waiter(struct gpu_encode_gate *gate);
bool oracle_obs_gpu_encode_gate_has_waiters(struct gpu_encode_gate *gate);

#define obs_gpu_encode_gate_create oracle_obs_gpu_encode_gate_create
#define obs_gpu_encode_gate_destroy oracle_obs_gpu_encode_gate_destroy
#define obs_gpu_encode_gate_lock oracle_obs_gpu_encode_gate_lock
#define obs_gpu_encode_gate_unlock oracle_obs_gpu_encode_gate_unlock
#define obs_gpu_encode_gate_wait oracle_obs_gpu_encode_gate_wait
#define obs_gpu_encode_gate_wake oracle_obs_gpu_encode_gate_wake
#define obs_gpu_encode_gate_tearing_down oracle_obs_gpu_encode_gate_tearing_down
#define obs_gpu_encode_gate_set_tearing_down oracle_obs_gpu_encode_gate_set_tearing_down
#define obs_gpu_encode_gate_add_waiter oracle_obs_gpu_encode_gate_add_waiter
#define obs_gpu_encode_gate_remove_waiter oracle_obs_gpu_encode_gate_remove_waiter
#define obs_gpu_encode_gate_has_waiters oracle_obs_gpu_encode_gate_has_waiters
#include "gpu-encode-gate.inc"
#undef obs_gpu_encode_gate_create
#undef obs_gpu_encode_gate_destroy
#undef obs_gpu_encode_gate_lock
#undef obs_gpu_encode_gate_unlock
#undef obs_gpu_encode_gate_wait
#undef obs_gpu_encode_gate_wake
#undef obs_gpu_encode_gate_tearing_down
#undef obs_gpu_encode_gate_set_tearing_down
#undef obs_gpu_encode_gate_add_waiter
#undef obs_gpu_encode_gate_remove_waiter
#undef obs_gpu_encode_gate_has_waiters
