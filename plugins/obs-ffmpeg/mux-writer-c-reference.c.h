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
#include "plugins/obs-ffmpeg/build/obs-ffmpeg-mux-writer-c-reference.pch.h"

/* The C backend's mux-writer.h: the original replay buffer of
 * obs-ffmpeg-mux.c.h (#7693), verbatim. The differential oracle uses the same
 * file. It still never returns for a packet that is past a limit on its own
 * (#8028), which the Rust port fixes. */

typedef DARRAY(struct encoder_packet) mux_packets_t;

/* What the original uses of its struct ffmpeg_muxer. */
struct ffmpeg_muxer {
	struct deque packets;
	mux_packets_t mux_packets;
	int64_t cur_size;
	int64_t cur_time;
	int64_t max_size;
	int64_t max_time;
	int64_t save_ts;
	int keyframes;
};

#define replay_buffer_sort_packets mux_writer_c_sort_packets
void replay_buffer_sort_packets(mux_packets_t *packets);
#include "rust/obs-c-oracle/legacy/obs-ffmpeg-replay-buffer.inc"

struct obs_mux_replay {
	struct ffmpeg_muxer stream;
};

obs_mux_replay_t *obs_mux_replay_create(void)
{
	return bzalloc(sizeof(obs_mux_replay_t));
}

void obs_mux_replay_destroy(obs_mux_replay_t *replay)
{
	if (replay)
		replay_buffer_clear(&replay->stream);
	bfree(replay);
}

void obs_mux_replay_start(obs_mux_replay_t *replay, int64_t max_size, int64_t max_time)
{
	replay_buffer_clear(&replay->stream);
	replay->stream.max_size = max_size;
	replay->stream.max_time = max_time;
}

void obs_mux_replay_push(obs_mux_replay_t *replay, struct encoder_packet *packet)
{
	replay_buffer_push(&replay->stream, packet);
}

size_t obs_mux_replay_count(const obs_mux_replay_t *replay)
{
	return replay->stream.packets.size / sizeof(struct encoder_packet);
}

size_t obs_mux_replay_snapshot(const obs_mux_replay_t *replay, struct encoder_packet *out, size_t capacity)
{
	/* The original appends to its own array; the packets stay as they are. */
	struct ffmpeg_muxer stream = replay->stream;
	replay_buffer_snapshot(&stream);

	size_t count = 0;
	for (size_t i = 0; i < stream.mux_packets.num; i++) {
		if (i < capacity)
			out[count++] = stream.mux_packets.array[i];
		else
			obs_encoder_packet_release(&stream.mux_packets.array[i]);
	}
	da_free(stream.mux_packets);
	return count;
}

void obs_mux_replay_clear(obs_mux_replay_t *replay)
{
	replay_buffer_clear(&replay->stream);
}

void obs_mux_replay_sort(struct encoder_packet *packets, size_t num)
{
	mux_packets_t array = {0};
	array.array = packets;
	array.num = array.capacity = num;
	replay_buffer_sort_packets(&array);
}

#undef replay_buffer_sort_packets
