#include "libobs/build/libobs.pch.h"

/* Rust rejects NULL before reading the C-owned context. */
obs_weak_source_t *obs_source_get_weak_control(const obs_source_t *source);
obs_weak_source_t *obs_source_get_weak_control(const obs_source_t *source)
{
	return (obs_weak_source_t *)source->context.control;
}

/* Narrow real primitive: do not pull the source runtime into static fixtures. */
void obs_source_get_weak_addref(obs_weak_source_t *weak);
void obs_source_get_weak_addref(obs_weak_source_t *weak)
{
	if (weak)
		obs_weak_ref_addref(&weak->ref);
}
