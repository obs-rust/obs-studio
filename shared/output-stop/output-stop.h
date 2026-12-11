/******************************************************************************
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

#pragma once

/* Where an encoded output stops writing once it has been asked to stop
 * (obsproject/obs-studio#14320). Header-only: the FFmpeg muxer, HLS and
 * MPEG-TS outputs (obs-ffmpeg) and the Hybrid MP4/MOV, FLV and RTMP outputs
 * (obs-outputs) share it.
 *
 * The outputs used to stop at the first packet whose decoding timestamp
 * (sys_dts_usec) reached the stop time. Packets arrive in decoding order,
 * and an encoder writes a B-frame after the P-frame it is shown before
 * (display order P3 B4 B5 P6 is written P3 P6 B4 B5). When the stop time
 * fell between P6 and a B-frame in written order, P6 was kept and the
 * B-frames shown before it were dropped, so the file ended with a gap of
 * one frame per dropped B-frame.
 *
 * Packets decoded before the stop time are still all written. From the
 * stop time on, a video packet shown before the newest frame already written
 * on its track (a trailing B-frame) is written too; audio is skipped while
 * the output carries video; any other packet ends the output. Without
 * B-frames that is the first packet at or past the stop time, as before.
 * A forced stop (stop time 0) still ends at the next packet. */

#include <obs.h>
#include <string.h>

struct output_stop {
	bool have_video[MAX_OUTPUT_VIDEO_ENCODERS];
	/* the newest presentation time written on each video track */
	int64_t last_video_pts[MAX_OUTPUT_VIDEO_ENCODERS];
};

enum output_stop_action {
	OUTPUT_STOP_WRITE, /* write the packet */
	OUTPUT_STOP_SKIP,  /* drop the packet, keep going */
	OUTPUT_STOP_END,   /* drop the packet and stop the output */
};

/* At each start of the output. */
static inline void output_stop_reset(struct output_stop *stop)
{
	memset(stop, 0, sizeof(*stop));
}

/* For each packet the output goes on to write. */
static inline void output_stop_written(struct output_stop *stop, const struct encoder_packet *packet)
{
	size_t idx = packet->track_idx;

	if (packet->type != OBS_ENCODER_VIDEO || idx >= MAX_OUTPUT_VIDEO_ENCODERS)
		return;
	if (!stop->have_video[idx] || packet->pts > stop->last_video_pts[idx]) {
		stop->last_video_pts[idx] = packet->pts;
		stop->have_video[idx] = true;
	}
}

/* While the output is stopping: what to do with `packet`, for a stop time
 * of `stop_ts` microseconds on the sys_dts_usec clock. */
static inline enum output_stop_action output_stop_check(const struct output_stop *stop,
							const struct encoder_packet *packet, int64_t stop_ts)
{
	if (packet->sys_dts_usec < stop_ts)
		return OUTPUT_STOP_WRITE;
	/* a forced stop (stop time 0) ends at once: the encoders may already
	 * have stopped, so no later packet would end it */
	if (stop_ts <= 0)
		return OUTPUT_STOP_END;

	if (packet->type == OBS_ENCODER_VIDEO) {
		size_t idx = packet->track_idx;
		if (idx < MAX_OUTPUT_VIDEO_ENCODERS && stop->have_video[idx] && packet->pts < stop->last_video_pts[idx])
			return OUTPUT_STOP_WRITE;
		return OUTPUT_STOP_END;
	}

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (stop->have_video[i])
			return OUTPUT_STOP_SKIP;
	}
	return OUTPUT_STOP_END;
}
