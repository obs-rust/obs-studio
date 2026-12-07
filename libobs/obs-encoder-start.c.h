#include "libobs/build/libobs.pch.h"

/* obs_encoder_start() and its body, which an output's begin data capture calls
 * for each of its encoders (#6282). add_connection() and get_callback_idx()
 * stay in obs-encoder.c.h, later in the unit. */
static void add_connection(struct obs_encoder *encoder);
static inline size_t get_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param);

static inline void obs_encoder_start_internal(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	struct encoder_callback cb = {false, new_packet, param};
	bool first = false;

	if (!encoder->context.data || !encoder->media)
		return;

	pthread_mutex_lock(&encoder->callbacks_mutex);

	first = obs_encoder_lifecycle_first(encoder->callbacks.num);

	size_t idx = get_callback_idx(encoder, new_packet, param);
	bool added = !obs_encoder_lifecycle_found(idx);
	if (added)
		da_push_back(encoder->callbacks, &cb);

	pthread_mutex_unlock(&encoder->callbacks_mutex);

	if (first) {
		os_atomic_set_bool(&encoder->paused, false);
		pause_reset(&encoder->pause);

		/* do_encode() appends without a lock on the delivering thread, so
		 * this array can only be reset while the encoder is disconnected.
		 * The PTS restarts here, so no old entry may match it. */
		encoder->encoder_packet_times.num = 0;
		encoder->cur_pts = 0;
		add_connection(encoder);
	} else if (added && !obs_encoder_audio_start_not_video((int)encoder->info.type) &&
		   encoder->info.request_keyframe) {
		/* The new output gets no packet before a keyframe (see
		 * send_first_video_packet), and the running encoder's next
		 * scheduled one can be many seconds away. */
		encoder->info.request_keyframe(encoder->context.data);
	}
}

void obs_encoder_start(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	if (!obs_encoder_valid(encoder, "obs_encoder_start"))
		return;
	union {
		void *obj;
		encoded_callback_t fn;
	} new_packet_obj = {.fn = new_packet};

	if (!obs_ptr_valid(new_packet_obj.obj, "obs_encoder_start"))
		return;

	pthread_mutex_lock(&encoder->init_mutex);
	obs_encoder_start_internal(encoder, new_packet, param);
	pthread_mutex_unlock(&encoder->init_mutex);
}
