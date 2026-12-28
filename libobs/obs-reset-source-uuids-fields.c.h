#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_reset_source_uuids() (#5520): the sources
 * mutex, and the replacement of one context's uuid, which keeps the old one. */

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

void obs_reset_source_uuids_keep_uuid(struct obs_context_data *ctx);
void obs_reset_source_uuids_keep_uuid(struct obs_context_data *ctx)
{
	obs_context_keep_uuid(ctx);
}

const char *obs_reset_source_uuids_new_uuid(struct obs_context_data *ctx);
const char *obs_reset_source_uuids_new_uuid(struct obs_context_data *ctx)
{
	ctx->uuid = os_generate_uuid();
	return ctx->uuid;
}
