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

/* obs_view_remove()'s first step (#6487, #7015): detach every output and
 * every encoder that holds one of the view's video_t, on the caller's
 * thread, while the mixes are still listed and alive. The graphics thread
 * frees a view-less mix later; clearing output->video there raced the
 * caller's reads of it, and an encoder kept the freed pointer, or the child
 * its frame rate divisor made of it (#7707). The
 * mutexes are taken one after the other, never nested. */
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

		pthread_mutex_lock(&obs->data.encoders_mutex);
		for (struct obs_encoder *encoder = obs->data.first_encoder; encoder;
		     encoder = (struct obs_encoder *)encoder->context.next) {
			for (size_t i = 0; i < videos.num; i++) {
				if (encoder->media == videos.array[i]) {
					encoder->media = NULL;
					/* The divisor's child of that video_t, which
					 * obs_encoder_video() returns first. */
					if (encoder->fps_override) {
						video_output_free_frame_rate_divisor(encoder->fps_override);
						encoder->fps_override = NULL;
					}
					break;
				}
			}
		}
		pthread_mutex_unlock(&obs->data.encoders_mutex);
	}

	da_free(videos);
}
