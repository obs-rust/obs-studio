#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_reset_source_uuids() (#5520): the sources
 * mutex, and the replacement of one context's uuid. */

void obs_reset_source_uuids_lock(void);
void obs_reset_source_uuids_lock(void)
{
	pthread_mutex_lock(&obs->data.sources_mutex);
}

void obs_reset_source_uuids_unlock(void);
void obs_reset_source_uuids_unlock(void)
{
	pthread_mutex_unlock(&obs->data.sources_mutex);
}

/* The old uuid stays valid until the context is freed, as a replaced name does:
 * another thread may still read it (#8020). */
void obs_reset_source_uuids_retire_uuid(struct obs_context_data *ctx);
void obs_reset_source_uuids_retire_uuid(struct obs_context_data *ctx)
{
	char *uuid = (char *)(uintptr_t)ctx->uuid;

	pthread_mutex_lock(&ctx->rename_cache_mutex);
	da_push_back(ctx->rename_cache, &uuid);
	pthread_mutex_unlock(&ctx->rename_cache_mutex);
}

const char *obs_reset_source_uuids_new_uuid(struct obs_context_data *ctx);
const char *obs_reset_source_uuids_new_uuid(struct obs_context_data *ctx)
{
	ctx->uuid = os_generate_uuid();
	return ctx->uuid;
}
