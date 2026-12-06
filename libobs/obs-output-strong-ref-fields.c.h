#include "libobs/build/libobs.pch.h"

/* Private projections for the Rust obs_output_release() and
 * obs_output_get_ref() (#6216). The context control and its strong count stay
 * C-owned; no layout crosses the seam. The static inline obs_ref_release() in
 * obs-internal.h can only be called from C, so it is exposed here with its
 * exact semantics. obs_output_destroy() is C, and the shim reaches it and
 * obs_weak_output_release() through here too, leaving this translation unit
 * the only owner of those references for standalone Rust-static consumers.
 * Callers reject NULL before calling any of these. */
obs_weak_output_t *obs_output_strong_ref_control(obs_output_t *output);
obs_weak_output_t *obs_output_strong_ref_control(obs_output_t *output)
{
	return (obs_weak_output_t *)output->context.control;
}

bool obs_output_strong_ref_release_strong(obs_weak_output_t *weak);
bool obs_output_strong_ref_release_strong(obs_weak_output_t *weak)
{
	return obs_ref_release(&weak->ref);
}

void obs_output_strong_ref_destroy(obs_output_t *output);
void obs_output_strong_ref_destroy(obs_output_t *output)
{
	obs_output_destroy(output);
}

void obs_output_strong_ref_release_weak(obs_weak_output_t *weak);
void obs_output_strong_ref_release_weak(obs_weak_output_t *weak)
{
	obs_weak_output_release(weak);
}

obs_output_t *obs_output_strong_ref_get_output(obs_weak_output_t *weak);
obs_output_t *obs_output_strong_ref_get_output(obs_weak_output_t *weak)
{
	return obs_weak_output_get_output(weak);
}
