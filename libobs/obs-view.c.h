/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

/* struct obs_view's shared side of the views (#1933, #6149). The view
 * functions moved to obs-view-api.c, which the Rust port (obs-core's view
 * module) replaces. struct obs_view stays here, embedded in struct
 * obs_canvas. The mutex, the video mixes list and the appended state slot are
 * shared by both builds; the channel and type accessors are the C reference's
 * obs-view-state.c and, in the hybrid, Rust exports over ViewState. Each
 * helper does one step on the struct and nothing else. */

size_t obs_view_struct_size(void)
{
	return sizeof(struct obs_view);
}

bool obs_view_mutex_init(struct obs_view *view)
{
	pthread_mutex_init_value(&view->channels_mutex);
	return pthread_mutex_init(&view->channels_mutex, NULL) == 0;
}

void obs_view_mutex_destroy(struct obs_view *view)
{
	pthread_mutex_destroy(&view->channels_mutex);
}

void obs_view_lock(struct obs_view *view)
{
	pthread_mutex_lock(&view->channels_mutex);
}

void obs_view_unlock(struct obs_view *view)
{
	pthread_mutex_unlock(&view->channels_mutex);
}

/* The appended state slot. The hybrid stores a Box<ViewState> here; the C
 * reference leaves it NULL and keeps its own channels and type fields. */
void **obs_view_state_ref(struct obs_view *view)
{
	return &view->state;
}

bool obs_view_source_removed(const obs_source_t *source)
{
	return os_atomic_load_bool(&source->removed);
}

struct obs_video_info *obs_view_main_mix_info(void)
{
	if (!obs->data.main_canvas->mix)
		return NULL;
	return &obs->data.main_canvas->mix->ovi;
}

video_t *obs_view_mix_add(struct obs_view *view, struct obs_video_info *ovi)
{
	struct obs_core_video_mix *mix = obs_create_video_mix(ovi);
	if (!mix) {
		return NULL;
	}
	mix->view = view;

	pthread_mutex_lock(&obs->video.mixes_mutex);
	da_push_back(obs->video.mixes, &mix);
	pthread_mutex_unlock(&obs->video.mixes_mutex);

	return mix->video;
}

void obs_view_mixes_lock(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
}

void obs_view_mixes_unlock(void)
{
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

size_t obs_view_mix_count(void)
{
	return obs->video.mixes.num;
}

struct obs_view *obs_view_mix_view(size_t i)
{
	return obs->video.mixes.array[i]->view;
}

void obs_view_mix_clear_view(size_t i)
{
	obs->video.mixes.array[i]->view = NULL;
}

/* obs_view_remove()'s first step (#6487, #7015): detach every output that
 * holds one of the view's video_t, on the caller's thread, while the mixes
 * are still listed and alive. The graphics thread frees a view-less mix
 * later; clearing output->video there raced the caller's reads of it. The
 * two mutexes are taken one after the other, never nested. */
void obs_view_detach_outputs(struct obs_view *view)
{
	DARRAY(video_t *) videos;
	da_init(videos);

	pthread_mutex_lock(&obs->video.mixes_mutex);
	for (size_t i = 0; i < obs->video.mixes.num; i++) {
		struct obs_core_video_mix *mix = obs->video.mixes.array[i];
		if (mix->view == view && mix->video)
			da_push_back(videos, &mix->video);
	}
	pthread_mutex_unlock(&obs->video.mixes_mutex);

	if (videos.num > 0) {
		pthread_mutex_lock(&obs->data.outputs_mutex);
		for (struct obs_output *output = obs->data.first_output; output;
		     output = (struct obs_output *)output->context.next) {
			for (size_t i = 0; i < videos.num; i++) {
				if (output->video == videos.array[i]) {
					output->video = NULL;
					break;
				}
			}
		}
		pthread_mutex_unlock(&obs->data.outputs_mutex);
	}

	da_free(videos);
}

struct obs_video_info *obs_view_mix_info(size_t i)
{
	return &obs->video.mixes.array[i]->ovi;
}
