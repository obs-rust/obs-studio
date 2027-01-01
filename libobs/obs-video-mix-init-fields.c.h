#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_create_video_mix() (#7097): the mix's
 * fields, the local video_output_info and the six log lines stay C while the
 * order, the gates and the unwind labels are the Rust safe core's
 * (obs-core::video_mix_init). The C reference (obs-video-mix-init.c.h) keeps
 * the original order. The mix lock, the render textures, the graphics context, the
 * mix's close and free reuse the adapters of obs-video-free-fields.c.h; the
 * teardown gate is Rust's (#7707). */

void obs_video_mix_init_mark_gpu_encoder_mutex(struct obs_core_video_mix *video);
void obs_video_mix_init_mark_gpu_encoder_mutex(struct obs_core_video_mix *video)
{
	pthread_mutex_init_value(&video->gpu_encoder_mutex);
}

void obs_video_mix_init_copy_ovi(struct obs_core_video_mix *video, const struct obs_video_info *ovi);
void obs_video_mix_init_copy_ovi(struct obs_core_video_mix *video, const struct obs_video_info *ovi)
{
	video->ovi = *ovi;
}

void obs_video_mix_init_share_main_fps(struct obs_core_video_mix *video);
void obs_video_mix_init_share_main_fps(struct obs_core_video_mix *video)
{
	if (obs->data.main_canvas->mix) {
		struct obs_video_info main_ovi = obs->data.main_canvas->mix->ovi;
		video->ovi.fps_num = main_ovi.fps_num;
		video->ovi.fps_den = main_ovi.fps_den;
	}
}

bool obs_video_mix_init_set_gpu_conversion(struct obs_core_video_mix *video, const struct obs_video_info *ovi);
bool obs_video_mix_init_set_gpu_conversion(struct obs_core_video_mix *video, const struct obs_video_info *ovi)
{
	video->gpu_conversion = ovi->gpu_conversion;
	return video->gpu_conversion;
}

void obs_video_mix_init_clear_activity(struct obs_core_video_mix *video);
void obs_video_mix_init_clear_activity(struct obs_core_video_mix *video)
{
	video->gpu_was_active = false;
	video->raw_was_active = false;
	video->was_active = false;
}

int obs_video_mix_init_open_video_output(struct obs_core_video_mix *video, struct video_output_info *info);
int obs_video_mix_init_open_video_output(struct obs_core_video_mix *video, struct video_output_info *info)
{
	return video_output_open(&video->video, info);
}

bool obs_video_mix_init_gpu_encoder_mutex_init(struct obs_core_video_mix *video);
bool obs_video_mix_init_gpu_encoder_mutex_init(struct obs_core_video_mix *video)
{
	return pthread_mutex_init(&video->gpu_encoder_mutex, NULL) == 0;
}

bool obs_video_mix_init_gpu_encode_gate_create(struct obs_core_video_mix *video);
bool obs_video_mix_init_gpu_encode_gate_create(struct obs_core_video_mix *video)
{
	video->gpu_encode_gate = obs_gpu_encode_gate_create();
	return video->gpu_encode_gate != NULL;
}

void obs_video_mix_init_destroy_gpu_encode_gate(struct obs_core_video_mix *video);
void obs_video_mix_init_destroy_gpu_encode_gate(struct obs_core_video_mix *video)
{
	obs_gpu_encode_gate_destroy(video->gpu_encode_gate);
	video->gpu_encode_gate = NULL;
}

void obs_video_mix_init_destroy_gpu_encoder_mutex(struct obs_core_video_mix *video);
void obs_video_mix_init_destroy_gpu_encoder_mutex(struct obs_core_video_mix *video)
{
	pthread_mutex_destroy(&video->gpu_encoder_mutex);
}

void obs_video_mix_init_log_invalid_video_parameters(void);
void obs_video_mix_init_log_invalid_video_parameters(void)
{
	blog(LOG_ERROR, "Invalid video parameters specified");
}

void obs_video_mix_init_log_video_output_open_failed(void);
void obs_video_mix_init_log_video_output_open_failed(void)
{
	blog(LOG_ERROR, "Could not open video output");
}

void obs_video_mix_init_log_gpu_encoder_mutex_failed(void);
void obs_video_mix_init_log_gpu_encoder_mutex_failed(void)
{
	blog(LOG_ERROR, "Could not initialize GPU encoder mutex");
}

void obs_video_mix_init_log_gpu_encode_gate_failed(void);
void obs_video_mix_init_log_gpu_encode_gate_failed(void)
{
	blog(LOG_ERROR, "Could not initialize GPU encoder teardown gate");
}

void obs_video_mix_init_log_gpu_conversion_textures_failed(void);
void obs_video_mix_init_log_gpu_conversion_textures_failed(void)
{
	blog(LOG_ERROR, "Could not initialize GPU video conversion textures");
}

void obs_video_mix_init_log_video_mix_textures_failed(void);
void obs_video_mix_init_log_video_mix_textures_failed(void)
{
	blog(LOG_ERROR, "Could not initialize video mix textures");
}

struct obs_core_video_mix *obs_video_mix_init_alloc_mix(void);
struct obs_core_video_mix *obs_video_mix_init_alloc_mix(void)
{
	return bzalloc(sizeof(struct obs_core_video_mix));
}
