#include "libobs/obs-video-reset-repoint.h"

/* Remembers every mix's video_t (and its canvas) before obs_reset_video()
 * frees them, so outputs holding one can be moved to the new mixes. */
void collect_mix_videos(struct freed_video **out, size_t *out_num)
{
	DARRAY(struct freed_video) freed;
	da_init(freed);

	pthread_mutex_lock(&obs->video.mixes_mutex);
	for (size_t i = 0; i < obs->video.mixes.num; i++) {
		struct obs_core_video_mix *mix = obs->video.mixes.array[i];
		if (mix && mix->video) {
			struct freed_video entry = {mix->video, NULL};
			da_push_back(freed, &entry);
		}
	}
	pthread_mutex_unlock(&obs->video.mixes_mutex);

	/* Walk the canvases the way obs_free_canvas_mixes() and
	 * restore_canvases() do: those are the canvases that get a new mix. */
	pthread_mutex_lock(&obs->data.canvases_mutex);
	struct obs_context_data *ctx, *tmp;
	HASH_ITER (hh, (struct obs_context_data *)obs->data.canvases, ctx, tmp) {
		obs_canvas_t *canvas = (obs_canvas_t *)ctx;
		if (!canvas->mix)
			continue;
		for (size_t i = 0; i < freed.num; i++) {
			if (freed.array[i].video == canvas->mix->video) {
				freed.array[i].canvas = obs_canvas_get_ref(canvas);
				break;
			}
		}
	}
	pthread_mutex_unlock(&obs->data.canvases_mutex);

	*out = freed.array;
	*out_num = freed.num;
}

/* Raw outputs store obs_get_video() (or a canvas's video) when they are
 * created or set up. Point every output that held a freed video_t at the new
 * mix of the same canvas, or at nothing when that mix is gone (a view), so
 * they never use the freed one. Active outputs block the reset, so only
 * inactive outputs are affected. */
void repoint_outputs(struct freed_video *freed, size_t num)
{
	if (!num)
		return;

	pthread_mutex_lock(&obs->data.outputs_mutex);
	for (struct obs_output *output = obs->data.first_output; output;
	     output = (struct obs_output *)output->context.next) {
		if (!output->video)
			continue;
		for (size_t i = 0; i < num; i++) {
			if (output->video == freed[i].video) {
				output->video = freed[i].canvas ? obs_canvas_get_video(freed[i].canvas) : NULL;
				break;
			}
		}
	}
	pthread_mutex_unlock(&obs->data.outputs_mutex);
}

/* Video encoders keep the video_t they were given with obs_encoder_set_video()
 * (or obs_canvas_get_video()). Before the mixes are freed, unbind every
 * inactive encoder that holds one of them, shutting down one that an output
 * initialized and never started (obsproject/obs-studio#12213); after the reset,
 * bind it to the new mix of the same canvas, as repoint_outputs() does for raw
 * outputs, or to nothing when that mix is gone (a view). */
void unbind_encoders(const struct freed_video *freed, size_t num, struct unbound_encoder **out, size_t *out_num)
{
	DARRAY(obs_encoder_t *) encoders;
	DARRAY(struct unbound_encoder) unbound;
	DARRAY(video_t *) videos;
	da_init(encoders);
	da_init(unbound);
	da_init(videos);

	for (size_t i = 0; i < num; i++)
		da_push_back(videos, &freed[i].video);

	/* Shut encoders down outside the list lock: an encoder's destroy can
	 * take other locks. */
	pthread_mutex_lock(&obs->data.encoders_mutex);
	for (struct obs_encoder *encoder = obs->data.first_encoder; encoder;
	     encoder = (struct obs_encoder *)encoder->context.next) {
		if (encoder->info.type != OBS_ENCODER_VIDEO)
			continue;
		obs_encoder_t *ref = obs_encoder_get_ref(encoder);
		if (ref)
			da_push_back(encoders, &ref);
	}
	pthread_mutex_unlock(&obs->data.encoders_mutex);

	for (size_t i = 0; i < encoders.num; i++) {
		obs_encoder_t *encoder = encoders.array[i];
		video_t *video = num ? obs_encoder_unbind_video(encoder, videos.array, videos.num) : NULL;
		if (!video) {
			obs_encoder_release(encoder);
			continue;
		}
		struct unbound_encoder entry = {encoder, NULL};
		for (size_t j = 0; j < num; j++) {
			if (freed[j].video == video) {
				entry.canvas = freed[j].canvas;
				break;
			}
		}
		da_push_back(unbound, &entry);
	}

	da_free(encoders);
	da_free(videos);
	*out = unbound.array;
	*out_num = unbound.num;
}

/* The canvas references belong to the freed list, which is released after
 * this. */
void rebind_encoders(struct unbound_encoder *unbound, size_t num)
{
	for (size_t i = 0; i < num; i++) {
		obs_canvas_t *canvas = unbound[i].canvas;
		obs_encoder_rebind_video(unbound[i].encoder, canvas ? obs_canvas_get_video(canvas) : NULL);
		obs_encoder_release(unbound[i].encoder);
	}
	bfree(unbound);
}

/* An output that is starting (a stream still connecting), reconnecting or
 * delaying has its encoders initialized for the current video and uses it as
 * soon as it connects, although no encoder is active yet. */
bool outputs_starting(void)
{
	bool starting = false;

	pthread_mutex_lock(&obs->data.outputs_mutex);
	for (struct obs_output *output = obs->data.first_output; output && !starting;
	     output = (struct obs_output *)output->context.next)
		starting = obs_output_starting(output);
	pthread_mutex_unlock(&obs->data.outputs_mutex);

	return starting;
}

void release_freed_videos(struct freed_video *freed, size_t num)
{
	for (size_t i = 0; i < num; i++)
		obs_canvas_release(freed[i].canvas);
	bfree(freed);
}
