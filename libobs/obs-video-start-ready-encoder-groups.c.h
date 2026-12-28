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

/* video_sleep()'s drain of the encoder groups add_ready_encoder_group()
 * queued: start each group whose last member just started on the frame
 * video-io renders next (frame_time), then empty the list. */
void obs_video_start_ready_encoder_groups(struct obs_core_video *video, uint64_t frame_time)
{
	pthread_mutex_lock(&video->encoder_group_mutex);
	for (size_t i = 0; i < video->ready_encoder_groups.num; i++) {
		obs_encoder_t *encoder = obs_weak_encoder_get_encoder(video->ready_encoder_groups.array[i]);
		obs_weak_encoder_release(video->ready_encoder_groups.array[i]);
		if (!encoder)
			continue;

		if (encoder->encoder_group) {
			struct obs_encoder_group *group = encoder->encoder_group;
			DARRAY(obs_encoder_t *) align = {0};
			uint64_t start_timestamp = 0;

			pthread_mutex_lock(&group->mutex);
			if (obs_video_pacing_group_starts(group->num_encoders_started, group->encoders.num,
							  group->start_timestamp)) {
				group->start_timestamp = frame_time;
				start_timestamp = group->start_timestamp;

				/* The start frame is the next one video-io renders. Align
				 * every member's divisor phase with it, but take the
				 * references here and do the work below: aligning takes
				 * video-io's input mutex, and the video thread holds that
				 * mutex while receive_video() takes this group mutex. */
				for (size_t j = 0; j < group->encoders.num; j++) {
					obs_encoder_t *member = group->encoders.array[j];
					obs_encoder_get_ref(member);
					da_push_back(align, &member);
				}
			}
			pthread_mutex_unlock(&group->mutex);

			for (size_t j = 0; j < align.num; j++) {
				obs_encoder_align_frame_rate_divisor(align.array[j], start_timestamp);
				obs_encoder_release(align.array[j]);
			}
			da_free(align);
		}
		obs_encoder_release(encoder);
	}
	da_clear(video->ready_encoder_groups);
	pthread_mutex_unlock(&video->encoder_group_mutex);
}
