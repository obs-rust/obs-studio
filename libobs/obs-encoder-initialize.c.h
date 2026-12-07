#include "libobs/build/libobs.pch.h"

/* obs_encoder_initialize(), its body and the thread-local reroute admission
 * flag that obs_encoder_create_rerouted() reads (#6285). The helpers it calls
 * are defined later in the core-output unity group. */
#define encoder_active(encoder) os_atomic_load_bool(&encoder->active)

static inline bool gpu_encode_available(const struct obs_encoder *encoder);
static void maybe_set_up_gpu_rescale(struct obs_encoder *encoder);

static THREAD_LOCAL bool can_reroute = false;

static inline bool obs_encoder_initialize_internal(obs_encoder_t *encoder)
{
	if (!encoder->media) {
		blog(LOG_ERROR, "obs_encoder_initialize_internal: encoder '%s' has no media set",
		     encoder->context.name);
		return false;
	}

	if (encoder_active(encoder))
		return true;
	if (encoder->initialized)
		return true;

	obs_encoder_shutdown(encoder);

	maybe_set_up_gpu_rescale(encoder);

	if (encoder->orig_info.create) {
		can_reroute = true;
		encoder->info = encoder->orig_info;
		encoder->context.data = encoder->orig_info.create(encoder->context.settings, encoder);
		can_reroute = false;
	}
	if (!encoder->context.data)
		return false;

	/* A texture-only encoder has no CPU encode callback. It is expected to
	 * reroute to a CPU encoder from create() when the video it is attached
	 * to does not produce NV12/P010 textures; if it did not, raw frames
	 * would reach do_encode() and call a NULL encode. Refuse to start. */
	if (encoder->info.type == OBS_ENCODER_VIDEO && !encoder->info.encode && !gpu_encode_available(encoder)) {
		const struct video_output_info *voi = video_output_get_info(encoder->media);
		const char *format = voi ? get_video_format_name(voi->format) : "unknown";

		blog(LOG_ERROR,
		     "Encoder '%s' (%s) can only encode GPU textures, which are not "
		     "available for video format %s",
		     encoder->context.name, encoder->info.id, format);
		obs_encoder_shutdown(encoder);

		struct dstr msg = {0};
		dstr_printf(&msg,
			    "The selected encoder can only encode GPU textures, which are not available "
			    "for the %s color format. Use the NV12 or P010 color format, or a different encoder.",
			    format);
		obs_encoder_set_last_error(encoder, msg.array);
		dstr_free(&msg);
		return false;
	}

	if (encoder->orig_info.type == OBS_ENCODER_AUDIO)
		intitialize_audio_encoder(encoder);

	encoder->initialized = true;
	return true;
}

/* Keep the creation-thread admission state private to the initializer. */
bool obs_encoder_reroute_allowed(void)
{
	return can_reroute;
}

bool obs_encoder_initialize(obs_encoder_t *encoder)
{
	bool success;

	if (!encoder)
		return false;

	pthread_mutex_lock(&encoder->init_mutex);
	success = obs_encoder_initialize_internal(encoder);
	pthread_mutex_unlock(&encoder->init_mutex);

	return success;
}

#undef encoder_active
