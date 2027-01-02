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

/* One job of the GPU encode thread, moved out of obs-video-gpu-encode.c.h (#7706):
 * obs_gpu_encode_run_job() encodes the frame tf with one encoder, and
 * obs_gpu_encode_send_off() hands on its packet and steps the encoder's pts. */

static const char *gpu_encode_frame_name = "gpu_encode_frame";

void obs_gpu_encode_send_off(obs_encoder_t *encoder, struct encoder_packet *pkt,
			     const struct gpu_encode_job_state *state)
{
	send_off_encoder_packet(encoder, state->success, state->received, pkt);
	encoder->cur_pts =
		obs_encoder_audio_start_video_pts(encoder->cur_pts, encoder->timebase_num, encoder->frame_rate_divisor);
}

void obs_gpu_encode_run_job(obs_encoder_t *encoder, const struct obs_tex_frame *tf, struct encoder_packet *pkt,
			    struct gpu_encode_job_state *state, struct gpu_encode_sync *sync, size_t job_index)
{
	uint64_t next_key = state->expected_next_key;
	bool received = false;
	bool success = false;

	/* Get the frame encode request timestamp. This
	 * needs to be read just before the encode request.
	 */
	uint64_t fer_ts = os_gettime_ns();

	profile_start(gpu_encode_frame_name);
	const uint64_t profiler_start = obs_encoder_profiler_begin();
	if (encoder->info.encode_texture2) {
		struct encoder_texture tex = {0};

		tex.handle = tf->handle;
		tex.tex[0] = tf->tex;
		tex.tex[1] = tf->tex_uv;
		tex.tex[2] = NULL;
		success = encoder->info.encode_texture2(encoder->context.data, &tex, encoder->cur_pts, state->lock_key,
							&next_key, pkt, &received);
	} else {
		success = encoder->info.encode_texture(encoder->context.data, tf->handle, encoder->cur_pts,
						       state->lock_key, &next_key, pkt, &received);
	}
	obs_encoder_profiler_end(encoder, profiler_start);
	profile_end(gpu_encode_frame_name);

	/* Read before the key is advanced below. A packet received by the same
	 * call is an older frame's. */
	const bool discarded = success && next_key == state->lock_key;

	/* On keyed-mutex hosts (shared handle valid, sync given), if an encoder
	 * returns without advancing the keyed mutex while a downstream encoder
	 * waits on expected_next_key (= lock_key + 1), wait for predecessors to
	 * finish their encode calls and advance the keyed mutex so downstream
	 * encoders cannot deadlock. */
	if (sync) {
		if (next_key != state->expected_next_key && state->has_successor) {
			obs_gpu_encode_sync_wait_predecessor(sync, job_index);

			struct obs_tex_frame advance = *tf;
			advance.lock_key = state->lock_key;
			obs_enter_graphics();
			obs_host_tex_frame_acquire(&advance);
			obs_host_tex_frame_release(&advance);
			obs_leave_graphics();
			next_key = state->expected_next_key;
		}

		obs_gpu_encode_sync_done(sync, job_index);
	}

	state->actual_next_key = next_key;
	state->success = success;
	state->received = received;

	/* Generate and enqueue the frame timing metrics, namely
	 * the CTS (composition time), FER (frame encode request), FERC
	 * (frame encode request complete) and current PTS. PTS is used to
	 * associate the frame timing data with the encode packet. A discarded
	 * input never gets a packet, so its entry would never be removed. */
	if (!discarded && obs_encoder_gpu_gates_record_timing(tf->timestamp)) {
		struct encoder_packet_time *ept = da_push_back_new(encoder->encoder_packet_times);
		// Get the frame encode request complete timestamp
		if (success) {
			ept->ferc = os_gettime_ns();
		} else {
			// Encode had error, set ferc to 0
			ept->ferc = 0;
		}

		ept->pts = encoder->cur_pts;
		ept->cts = tf->timestamp;
		ept->fer = fer_ts;
	}

	/* Disjoint outputs and successful interleaved AV outputs deliver in
	 * parallel. Shared non-interleaved outputs (default_encoded_callback
	 * has no mutex) and failures on a shared output (full_stop writes
	 * output->stop_code) run sequentially on gpu_encode_thread after join. */
	bool defer_send_off = state->shares_non_interleaved_output || (!success && state->shares_output);
	if (!defer_send_off) {
		obs_gpu_encode_send_off(encoder, pkt, state);
		state->send_off_done = true;
	}
}
