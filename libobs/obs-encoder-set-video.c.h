#include "libobs/build/libobs.pch.h"

/* obs_encoder_set_video() and encoder_set_video(), which it ends in and
 * which obs-encoder.c.h's video mix and rebinding paths call too (#6153). */
#define encoder_active(encoder) os_atomic_load_bool(&encoder->active)

void encoder_set_video(obs_encoder_t *encoder, video_t *video);

void obs_encoder_set_video(obs_encoder_t *encoder, video_t *video)
{

	if (!obs_encoder_valid(encoder, "obs_encoder_set_video"))
		return;
	if (obs_encoder_audio_start_not_video((int)encoder->info.type)) {
		blog(LOG_WARNING,
		     "obs_encoder_set_video: "
		     "encoder '%s' is not a video encoder",
		     obs_encoder_get_name(encoder));
		return;
	}
	if (encoder_active(encoder)) {
		blog(LOG_WARNING,
		     "encoder '%s': Cannot apply a new video_t "
		     "object while the encoder is active",
		     obs_encoder_get_name(encoder));
		return;
	}
	if (encoder->initialized) {
		blog(LOG_WARNING,
		     "encoder '%s': Cannot apply a new video_t object "
		     "after the encoder has been initialized",
		     obs_encoder_get_name(encoder));
		return;
	}

	encoder_set_video(encoder, video);
}

void encoder_set_video(obs_encoder_t *encoder, video_t *video)
{
	const struct video_output_info *voi;
	struct obs_encoder_bind_timebase timebase;

	if (encoder->fps_override) {
		video_output_free_frame_rate_divisor(encoder->fps_override);
		encoder->fps_override = NULL;
	}

	if (video) {
		voi = video_output_get_info(video);
		encoder->media = video;
		timebase = obs_encoder_bind_video_timebase(true, voi->fps_num, voi->fps_den);
		encoder->timebase_num = timebase.num;
		encoder->timebase_den = timebase.den;

		if (obs_encoder_bind_divisor_override(encoder->frame_rate_divisor)) {
			encoder->fps_override =
				video_output_create_with_frame_rate_divisor(video, encoder->frame_rate_divisor);
		}
	} else {
		encoder->media = NULL;
		timebase = obs_encoder_bind_video_timebase(false, 0, 0);
		encoder->timebase_num = timebase.num;
		encoder->timebase_den = timebase.den;
	}
}

#undef encoder_active
