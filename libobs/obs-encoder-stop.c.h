#include "libobs/build/libobs.pch.h"

/* obs_encoder_stop(), which an output's end of data capture calls for each of
 * its encoders (#6277). remove_connection() and get_callback_idx() stay in
 * obs-encoder.c.h, later in the unit. */
static void remove_connection(struct obs_encoder *encoder, bool shutdown);
static inline size_t get_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param);
void obs_encoder_group_actually_destroy(obs_encoder_group_t *group);

void obs_encoder_stop(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	bool last = false;
	size_t idx;

	if (!obs_encoder_valid(encoder, "obs_encoder_stop"))
		return;
	union {
		void *obj;
		encoded_callback_t fn;
	} new_packet_obj = {.fn = new_packet};

	if (!obs_ptr_valid(new_packet_obj.obj, "obs_encoder_stop"))
		return;

	pthread_mutex_lock(&encoder->init_mutex);
	pthread_mutex_lock(&encoder->callbacks_mutex);

	idx = get_callback_idx(encoder, new_packet, param);
	if (obs_encoder_lifecycle_found(idx)) {
		da_erase(encoder->callbacks, idx);
		last = obs_encoder_lifecycle_last(encoder->callbacks.num);
	}

	pthread_mutex_unlock(&encoder->callbacks_mutex);

	if (last) {
		remove_connection(encoder, true);
		pthread_mutex_unlock(&encoder->init_mutex);

		struct obs_encoder_group *group = encoder->encoder_group;

		/* Destroying the group all the way back here prevents a race
		 * where destruction of the group can prematurely destroy the
		 * encoder within internal functions. This is the point where it
		 * is safe to destroy the group, even if the encoder is then
		 * also destroyed. */
		if (group) {
			pthread_mutex_lock(&group->mutex);
			if (group->destroy_on_stop && obs_encoder_lifecycle_group_idle(group->num_encoders_started))
				obs_encoder_group_actually_destroy(group);
			else
				pthread_mutex_unlock(&group->mutex);
		}

		/* init_mutex already unlocked */
		return;
	}

	pthread_mutex_unlock(&encoder->init_mutex);
}
