#include "libobs/build/libobs.pch.h"

/* Private projections for the Rust obs_encoder_release(), obs_encoder_get_ref()
 * and obs_weak_encoder_get_encoder(). The context control, the weak control's
 * counts and its stored encoder stay C-owned; no layout crosses the seam. The
 * static inline count helpers in obs-internal.h can only be called from C, so
 * they are exposed here with their exact semantics. The destroy and weak-release
 * globals are C for now, so the Rust shim calls them through here too, leaving
 * this translation unit the only owner of those production symbols.
 * Callers reject NULL before calling any of these. */
obs_weak_encoder_t *obs_encoder_refcounts_control(obs_encoder_t *encoder);
obs_weak_encoder_t *obs_encoder_refcounts_control(obs_encoder_t *encoder)
{
	return (obs_weak_encoder_t *)encoder->context.control;
}

bool obs_encoder_refcounts_release_strong(obs_weak_encoder_t *weak);
bool obs_encoder_refcounts_release_strong(obs_weak_encoder_t *weak)
{
	return obs_ref_release(&weak->ref);
}

bool obs_encoder_refcounts_get_ref(obs_weak_encoder_t *weak);
bool obs_encoder_refcounts_get_ref(obs_weak_encoder_t *weak)
{
	return obs_weak_ref_get_ref(&weak->ref);
}

obs_encoder_t *obs_encoder_refcounts_encoder(obs_weak_encoder_t *weak);
obs_encoder_t *obs_encoder_refcounts_encoder(obs_weak_encoder_t *weak)
{
	return weak->encoder;
}

void obs_encoder_refcounts_destroy(obs_encoder_t *encoder);
void obs_encoder_refcounts_destroy(obs_encoder_t *encoder)
{
	obs_encoder_destroy(encoder);
}

void obs_encoder_refcounts_release_weak(obs_weak_encoder_t *weak);
void obs_encoder_refcounts_release_weak(obs_weak_encoder_t *weak)
{
	obs_weak_encoder_release(weak);
}
