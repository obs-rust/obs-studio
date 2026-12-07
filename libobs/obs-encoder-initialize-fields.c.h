#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_initialize() (#6285). The Rust core runs
 * them in the original's order and decides which run; C keeps the init
 * mutex, the log lines, the shutdown, the GPU rescale setup, the plugin's
 * create, the GPU texture check, the last error and the audio buffers, so no
 * layout is mirrored. The thread-local reroute admission flag the create
 * runs under is hybrid-only C (obs-encoder-initialize-reroute.c.h), as the
 * C reference keeps the original's. Hidden in libobs: not EXPORT. The
 * helpers it calls are defined later in the core-output unity group. */
static inline bool gpu_encode_available(const struct obs_encoder *encoder);
static void maybe_set_up_gpu_rescale(struct obs_encoder *encoder);

void obs_encoder_initialize_entry_lock_init(obs_encoder_t *encoder);
bool obs_encoder_initialize_entry_has_media(const obs_encoder_t *encoder);
void obs_encoder_initialize_entry_log_no_media(const obs_encoder_t *encoder);
bool obs_encoder_initialize_entry_active(const obs_encoder_t *encoder);
bool obs_encoder_initialize_entry_initialized(const obs_encoder_t *encoder);
void obs_encoder_initialize_entry_shutdown(obs_encoder_t *encoder);
void obs_encoder_initialize_entry_gpu_rescale(obs_encoder_t *encoder);
bool obs_encoder_initialize_entry_has_create(const obs_encoder_t *encoder);
void obs_encoder_initialize_entry_restore_info(obs_encoder_t *encoder);
void obs_encoder_initialize_entry_plugin_create(obs_encoder_t *encoder);
bool obs_encoder_initialize_entry_has_data(const obs_encoder_t *encoder);
int obs_encoder_initialize_entry_type(const obs_encoder_t *encoder);
bool obs_encoder_initialize_entry_has_encode(const obs_encoder_t *encoder);
bool obs_encoder_initialize_entry_gpu_encode_available(const obs_encoder_t *encoder);
const char *obs_encoder_initialize_entry_format_name(const obs_encoder_t *encoder);
void obs_encoder_initialize_entry_log_texture_only(const obs_encoder_t *encoder, const char *format);
void obs_encoder_initialize_entry_texture_only_error(obs_encoder_t *encoder, const char *format);
int obs_encoder_initialize_entry_orig_type(const obs_encoder_t *encoder);
void obs_encoder_initialize_entry_init_audio(obs_encoder_t *encoder);
void obs_encoder_initialize_entry_set_initialized(obs_encoder_t *encoder);
void obs_encoder_initialize_entry_unlock_init(obs_encoder_t *encoder);

void obs_encoder_initialize_entry_lock_init(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->init_mutex);
}

bool obs_encoder_initialize_entry_has_media(const obs_encoder_t *encoder)
{
	return encoder->media != NULL;
}

void obs_encoder_initialize_entry_log_no_media(const obs_encoder_t *encoder)
{
	blog(LOG_ERROR, "obs_encoder_initialize_internal: encoder '%s' has no media set", encoder->context.name);
}

bool obs_encoder_initialize_entry_active(const obs_encoder_t *encoder)
{
	return os_atomic_load_bool(&encoder->active);
}

bool obs_encoder_initialize_entry_initialized(const obs_encoder_t *encoder)
{
	return encoder->initialized;
}

void obs_encoder_initialize_entry_shutdown(obs_encoder_t *encoder)
{
	obs_encoder_shutdown(encoder);
}

void obs_encoder_initialize_entry_gpu_rescale(obs_encoder_t *encoder)
{
	maybe_set_up_gpu_rescale(encoder);
}

bool obs_encoder_initialize_entry_has_create(const obs_encoder_t *encoder)
{
	return encoder->orig_info.create != NULL;
}

void obs_encoder_initialize_entry_restore_info(obs_encoder_t *encoder)
{
	encoder->info = encoder->orig_info;
}

void obs_encoder_initialize_entry_plugin_create(obs_encoder_t *encoder)
{
	encoder->context.data = encoder->orig_info.create(encoder->context.settings, encoder);
}

bool obs_encoder_initialize_entry_has_data(const obs_encoder_t *encoder)
{
	return encoder->context.data != NULL;
}

int obs_encoder_initialize_entry_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

bool obs_encoder_initialize_entry_has_encode(const obs_encoder_t *encoder)
{
	return encoder->info.encode != NULL;
}

bool obs_encoder_initialize_entry_gpu_encode_available(const obs_encoder_t *encoder)
{
	return gpu_encode_available(encoder);
}

/* Read once, before the refusal's shutdown, which can give the encoder back
 * its original video. */
const char *obs_encoder_initialize_entry_format_name(const obs_encoder_t *encoder)
{
	const struct video_output_info *voi = video_output_get_info(encoder->media);
	return voi ? get_video_format_name(voi->format) : "unknown";
}

void obs_encoder_initialize_entry_log_texture_only(const obs_encoder_t *encoder, const char *format)
{
	blog(LOG_ERROR,
	     "Encoder '%s' (%s) can only encode GPU textures, which are not "
	     "available for video format %s",
	     encoder->context.name, encoder->info.id, format);
}

void obs_encoder_initialize_entry_texture_only_error(obs_encoder_t *encoder, const char *format)
{
	struct dstr msg = {0};
	dstr_printf(&msg,
		    "The selected encoder can only encode GPU textures, which are not available "
		    "for the %s color format. Use the NV12 or P010 color format, or a different encoder.",
		    format);
	obs_encoder_set_last_error(encoder, msg.array);
	dstr_free(&msg);
}

int obs_encoder_initialize_entry_orig_type(const obs_encoder_t *encoder)
{
	return (int)encoder->orig_info.type;
}

void obs_encoder_initialize_entry_init_audio(obs_encoder_t *encoder)
{
	intitialize_audio_encoder(encoder);
}

void obs_encoder_initialize_entry_set_initialized(obs_encoder_t *encoder)
{
	encoder->initialized = true;
}

void obs_encoder_initialize_entry_unlock_init(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->init_mutex);
}
