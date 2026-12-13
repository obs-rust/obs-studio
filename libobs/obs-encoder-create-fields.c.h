#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_video_encoder_create(), obs_audio_encoder_create()
 * and their engine create_encoder() (#6612). The Rust core runs them in the
 * original's order and decides which run; C keeps the type lookup, the
 * allocation, the info copies, the shared init, the logs, the module lookup,
 * the profiler serial, the control block, the list insertion and the
 * failure path's destroy, so no layout is mirrored. The C reference's
 * original (libobs.ported-encoder-create) reaches the unity-local
 * init_encoder() of obs-encoder-init-fields.c.h through
 * obs_encoder_create_entry_init(). Hidden in libobs: not EXPORT. */

/* Defined by obs-encoder-init-fields.c.h in the same core-output unity group. */
static bool init_encoder(struct obs_encoder *encoder, const char *name, obs_data_t *settings, obs_data_t *hotkey_data);

const struct obs_encoder_info *obs_encoder_create_entry_find(const char *id);
int obs_encoder_create_entry_info_type(const struct obs_encoder_info *info);
uint32_t obs_encoder_create_entry_info_caps(const struct obs_encoder_info *info);
obs_encoder_t *obs_encoder_create_entry_alloc(size_t mixer_idx);
void obs_encoder_create_entry_log_not_found(const char *id);
void obs_encoder_create_entry_own_id(obs_encoder_t *encoder, const char *id, int type);
void obs_encoder_create_entry_copy_info(obs_encoder_t *encoder, const struct obs_encoder_info *info);
bool obs_encoder_create_entry_init(obs_encoder_t *encoder, const char *name, obs_data_t *settings,
				   obs_data_t *hotkey_data);
void obs_encoder_create_entry_log_create_failed(const char *name, const char *id);
void obs_encoder_create_entry_destroy(obs_encoder_t *encoder);
void obs_encoder_create_entry_set_owner(obs_encoder_t *encoder, const struct obs_encoder_info *info);
void obs_encoder_create_entry_assign_serial(obs_encoder_t *encoder);
void obs_encoder_create_entry_init_control(obs_encoder_t *encoder);
void obs_encoder_create_entry_insert(obs_encoder_t *encoder);
void obs_encoder_create_entry_set_frame_rate_divisor(obs_encoder_t *encoder);
void obs_encoder_create_entry_log_created(const char *name, const char *id);
void obs_encoder_create_entry_log_deprecated(const char *id);

const struct obs_encoder_info *obs_encoder_create_entry_find(const char *id)
{
	return find_encoder(id);
}

int obs_encoder_create_entry_info_type(const struct obs_encoder_info *info)
{
	return (int)info->type;
}

uint32_t obs_encoder_create_entry_info_caps(const struct obs_encoder_info *info)
{
	return info->caps;
}

obs_encoder_t *obs_encoder_create_entry_alloc(size_t mixer_idx)
{
	struct obs_encoder *encoder = bzalloc(sizeof(struct obs_encoder));
	encoder->mixer_idx = mixer_idx;
	return encoder;
}

void obs_encoder_create_entry_log_not_found(const char *id)
{
	blog(LOG_ERROR, "Encoder ID '%s' not found", id);
}

void obs_encoder_create_entry_own_id(obs_encoder_t *encoder, const char *id, int type)
{
	encoder->info.id = bstrdup(id);
	encoder->info.type = (enum obs_encoder_type)type;
	encoder->owns_info_id = true;
	encoder->orig_info = encoder->info;
}

void obs_encoder_create_entry_copy_info(obs_encoder_t *encoder, const struct obs_encoder_info *info)
{
	encoder->info = *info;
	encoder->orig_info = *info;
}

bool obs_encoder_create_entry_init(obs_encoder_t *encoder, const char *name, obs_data_t *settings,
				   obs_data_t *hotkey_data)
{
	return init_encoder(encoder, name, settings, hotkey_data);
}

void obs_encoder_create_entry_log_create_failed(const char *name, const char *id)
{
	blog(LOG_ERROR, "creating encoder '%s' (%s) failed", name, id);
}

void obs_encoder_create_entry_destroy(obs_encoder_t *encoder)
{
	obs_encoder_destroy(encoder);
}

void obs_encoder_create_entry_set_owner(obs_encoder_t *encoder, const struct obs_encoder_info *info)
{
	/* The created type's module: a later reroute keeps it (#5879). */
	encoder->context.owner = obs_encoder_get_module(info->id);
}

void obs_encoder_create_entry_assign_serial(obs_encoder_t *encoder)
{
	/* The source profiler knows an encoder by its serial number, not its
	 * address, which a new encoder can reuse (#6046). */
	static volatile long encoder_serials = 0;
	encoder->profiler_serial = (uint64_t)(unsigned long)os_atomic_inc_long(&encoder_serials);
}

void obs_encoder_create_entry_init_control(obs_encoder_t *encoder)
{
	obs_context_init_control(&encoder->context, encoder, (obs_destroy_cb)obs_encoder_destroy);
}

void obs_encoder_create_entry_insert(obs_encoder_t *encoder)
{
	obs_context_data_insert(&encoder->context, &obs->data.encoders_mutex, &obs->data.first_encoder);
}

void obs_encoder_create_entry_set_frame_rate_divisor(obs_encoder_t *encoder)
{
	encoder->frame_rate_divisor = 1;
}

void obs_encoder_create_entry_log_created(const char *name, const char *id)
{
	blog(LOG_DEBUG, "encoder '%s' (%s) created", name, id);
}

void obs_encoder_create_entry_log_deprecated(const char *id)
{
	blog(LOG_WARNING, "Encoder ID '%s' is deprecated and may be removed in a future version.", id);
}
