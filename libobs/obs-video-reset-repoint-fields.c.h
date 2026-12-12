#include "libobs/build/libobs.pch.h"
#include "libobs/obs-video-reset-repoint.h"

/* Private adapters for the Rust obs_reset_video() helpers of
 * obs-video-reset-repoint.c.h. The core's mix list, canvas hash, output and
 * encoder lists, their mutexes, and the two records stay in C; Rust decides
 * when each is read, written or added to. Locking is the shim's, in the
 * original's order, and every list is read under the lock that owns it. */
void obs_video_reset_repoint_mixes_lock(void);
void obs_video_reset_repoint_mixes_lock(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
}

void obs_video_reset_repoint_mixes_unlock(void);
void obs_video_reset_repoint_mixes_unlock(void)
{
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

size_t obs_video_reset_repoint_mixes_count(void);
size_t obs_video_reset_repoint_mixes_count(void)
{
	return obs->video.mixes.num;
}

/* A NULL mix, or one without a video, answers NULL: the original skips it. */
video_t *obs_video_reset_repoint_mix_video(size_t index);
video_t *obs_video_reset_repoint_mix_video(size_t index)
{
	struct obs_core_video_mix *mix = obs->video.mixes.array[index];
	return mix ? mix->video : NULL;
}

void obs_video_reset_repoint_canvases_lock(void);
void obs_video_reset_repoint_canvases_lock(void)
{
	pthread_mutex_lock(&obs->data.canvases_mutex);
}

void obs_video_reset_repoint_canvases_unlock(void);
void obs_video_reset_repoint_canvases_unlock(void)
{
	pthread_mutex_unlock(&obs->data.canvases_mutex);
}

void *obs_video_reset_repoint_canvas_first(void);
void *obs_video_reset_repoint_canvas_first(void)
{
	return obs->data.canvases;
}

void *obs_video_reset_repoint_canvas_next(void *canvas);
void *obs_video_reset_repoint_canvas_next(void *canvas)
{
	return ((struct obs_context_data *)canvas)->hh.next;
}

/* A canvas without a mix answers NULL: the original skips it. */
video_t *obs_video_reset_repoint_canvas_mix_video(void *canvas);
video_t *obs_video_reset_repoint_canvas_mix_video(void *canvas)
{
	struct obs_canvas *entry = canvas;
	return entry->mix ? entry->mix->video : NULL;
}

void obs_video_reset_repoint_outputs_lock(void);
void obs_video_reset_repoint_outputs_lock(void)
{
	pthread_mutex_lock(&obs->data.outputs_mutex);
}

void obs_video_reset_repoint_outputs_unlock(void);
void obs_video_reset_repoint_outputs_unlock(void)
{
	pthread_mutex_unlock(&obs->data.outputs_mutex);
}

void *obs_video_reset_repoint_output_first(void);
void *obs_video_reset_repoint_output_first(void)
{
	return obs->data.first_output;
}

void *obs_video_reset_repoint_output_next(void *output);
void *obs_video_reset_repoint_output_next(void *output)
{
	return ((struct obs_output *)output)->context.next;
}

video_t *obs_video_reset_repoint_output_video(void *output);
video_t *obs_video_reset_repoint_output_video(void *output)
{
	return ((struct obs_output *)output)->video;
}

void obs_video_reset_repoint_output_set_video(void *output, video_t *video);
void obs_video_reset_repoint_output_set_video(void *output, video_t *video)
{
	((struct obs_output *)output)->video = video;
}

void obs_video_reset_repoint_encoders_lock(void);
void obs_video_reset_repoint_encoders_lock(void)
{
	pthread_mutex_lock(&obs->data.encoders_mutex);
}

void obs_video_reset_repoint_encoders_unlock(void);
void obs_video_reset_repoint_encoders_unlock(void)
{
	pthread_mutex_unlock(&obs->data.encoders_mutex);
}

void *obs_video_reset_repoint_encoder_first(void);
void *obs_video_reset_repoint_encoder_first(void)
{
	return obs->data.first_encoder;
}

void *obs_video_reset_repoint_encoder_next(void *encoder);
void *obs_video_reset_repoint_encoder_next(void *encoder)
{
	return ((struct obs_encoder *)encoder)->context.next;
}

bool obs_video_reset_repoint_encoder_is_video(void *encoder);
bool obs_video_reset_repoint_encoder_is_video(void *encoder)
{
	return ((struct obs_encoder *)encoder)->info.type == OBS_ENCODER_VIDEO;
}

/* The two records are bmalloc'd arrays, as the C's DARRAYs were, so the
 * caller frees them with bfree(). */
struct freed_video *obs_video_reset_repoint_freed_alloc(size_t num);
struct freed_video *obs_video_reset_repoint_freed_alloc(size_t num)
{
	return num ? bmalloc(sizeof(struct freed_video) * num) : NULL;
}

void obs_video_reset_repoint_freed_set(struct freed_video *freed, size_t index, video_t *video, obs_canvas_t *canvas);
void obs_video_reset_repoint_freed_set(struct freed_video *freed, size_t index, video_t *video, obs_canvas_t *canvas)
{
	freed[index].video = video;
	freed[index].canvas = canvas;
}

void obs_video_reset_repoint_freed_free(struct freed_video *freed);
void obs_video_reset_repoint_freed_free(struct freed_video *freed)
{
	bfree(freed);
}

video_t *obs_video_reset_repoint_freed_video(const struct freed_video *freed, size_t index);
video_t *obs_video_reset_repoint_freed_video(const struct freed_video *freed, size_t index)
{
	return freed[index].video;
}

obs_canvas_t *obs_video_reset_repoint_freed_canvas(const struct freed_video *freed, size_t index);
obs_canvas_t *obs_video_reset_repoint_freed_canvas(const struct freed_video *freed, size_t index)
{
	return freed[index].canvas;
}

struct unbound_encoder *obs_video_reset_repoint_unbound_alloc(size_t num);
struct unbound_encoder *obs_video_reset_repoint_unbound_alloc(size_t num)
{
	return num ? bmalloc(sizeof(struct unbound_encoder) * num) : NULL;
}

void obs_video_reset_repoint_unbound_set(struct unbound_encoder *unbound, size_t index, obs_encoder_t *encoder,
					 obs_canvas_t *canvas);
void obs_video_reset_repoint_unbound_set(struct unbound_encoder *unbound, size_t index, obs_encoder_t *encoder,
					 obs_canvas_t *canvas)
{
	unbound[index].encoder = encoder;
	unbound[index].canvas = canvas;
}

obs_encoder_t *obs_video_reset_repoint_unbound_encoder(const struct unbound_encoder *unbound, size_t index);
obs_encoder_t *obs_video_reset_repoint_unbound_encoder(const struct unbound_encoder *unbound, size_t index)
{
	return unbound[index].encoder;
}

obs_canvas_t *obs_video_reset_repoint_unbound_canvas(const struct unbound_encoder *unbound, size_t index);
obs_canvas_t *obs_video_reset_repoint_unbound_canvas(const struct unbound_encoder *unbound, size_t index)
{
	return unbound[index].canvas;
}

void obs_video_reset_repoint_unbound_free(struct unbound_encoder *unbound);
void obs_video_reset_repoint_unbound_free(struct unbound_encoder *unbound)
{
	bfree(unbound);
}
