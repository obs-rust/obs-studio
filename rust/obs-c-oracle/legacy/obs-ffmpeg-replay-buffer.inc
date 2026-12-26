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

/* The bookkeeping of the original replay buffer in
 * plugins/obs-ffmpeg/obs-ffmpeg-mux.c.h (#7693), verbatim. The bodies of
 * replay_buffer_push() and replay_buffer_snapshot() are the parts of
 * replay_buffer_data() and replay_buffer_save() that touch the packets. */

static inline void replay_buffer_clear(struct ffmpeg_muxer *stream)
{
	while (stream->packets.size > 0) {
		struct encoder_packet pkt;
		deque_pop_front(&stream->packets, &pkt, sizeof(pkt));
		obs_encoder_packet_release(&pkt);
	}

	deque_free(&stream->packets);
	stream->cur_size = 0;
	stream->cur_time = 0;
	stream->max_size = 0;
	stream->max_time = 0;
	stream->save_ts = 0;
	stream->keyframes = 0;
}

static bool purge_front(struct ffmpeg_muxer *stream)
{
	struct encoder_packet pkt;
	bool keyframe;

	if (!stream->packets.size)
		return false;

	deque_pop_front(&stream->packets, &pkt, sizeof(pkt));

	keyframe = pkt.type == OBS_ENCODER_VIDEO && pkt.keyframe;

	if (keyframe)
		stream->keyframes--;

	if (!stream->packets.size) {
		stream->cur_size = 0;
		stream->cur_time = 0;
	} else {
		struct encoder_packet first;
		deque_peek_front(&stream->packets, &first, sizeof(first));
		stream->cur_time = first.dts_usec;
		stream->cur_size -= (int64_t)pkt.size;
	}

	obs_encoder_packet_release(&pkt);
	return keyframe;
}

static inline void purge(struct ffmpeg_muxer *stream)
{
	if (purge_front(stream)) {
		struct encoder_packet pkt;

		for (;;) {
			if (!stream->packets.size)
				return;
			deque_peek_front(&stream->packets, &pkt, sizeof(pkt));
			if (pkt.type == OBS_ENCODER_VIDEO && pkt.keyframe)
				return;

			purge_front(stream);
		}
	}
}

static inline void replay_buffer_purge(struct ffmpeg_muxer *stream, struct encoder_packet *pkt)
{
	if (stream->max_size) {
		if (!stream->packets.size || stream->keyframes <= 2)
			return;

		while ((stream->cur_size + (int64_t)pkt->size) > stream->max_size)
			purge(stream);
	}

	if (!stream->packets.size || stream->keyframes <= 2)
		return;

	while ((pkt->dts_usec - stream->cur_time) > stream->max_time)
		purge(stream);
}

static void replay_buffer_push(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	struct encoder_packet pkt;

	obs_encoder_packet_ref(&pkt, packet);
	replay_buffer_purge(stream, &pkt);

	if (!stream->packets.size)
		stream->cur_time = pkt.dts_usec;
	stream->cur_size += (int64_t)pkt.size;

	deque_push_back(&stream->packets, packet, sizeof(*packet));

	if (packet->type == OBS_ENCODER_VIDEO && packet->keyframe)
		stream->keyframes++;
}

static void insert_packet(mux_packets_t *packets, struct encoder_packet *packet, int64_t video_offset,
			  int64_t *audio_offsets, int64_t video_pts_offset, int64_t *audio_dts_offsets)
{
	struct encoder_packet pkt;

	obs_encoder_packet_ref(&pkt, packet);

	if (pkt.type == OBS_ENCODER_VIDEO) {
		pkt.dts_usec -= video_offset;
		pkt.dts -= video_pts_offset;
		pkt.pts -= video_pts_offset;
	} else {
		pkt.dts_usec -= audio_offsets[pkt.track_idx];
		pkt.dts -= audio_dts_offsets[pkt.track_idx];
		pkt.pts -= audio_dts_offsets[pkt.track_idx];
	}

	/* O(1) append; the mux thread sorts the snapshot (#6574). */
	da_push_back(*packets, &pkt);
}

static void replay_buffer_snapshot(struct ffmpeg_muxer *stream)
{
	const size_t size = sizeof(struct encoder_packet);
	size_t num_packets = stream->packets.size / size;

	da_reserve(stream->mux_packets, num_packets);

	/* ---------------------------- */
	/* reorder packets */

	bool found_video = false;
	bool found_audio[MAX_AUDIO_MIXES] = {0};
	int64_t video_offset = 0;
	int64_t video_pts_offset = 0;
	int64_t audio_offsets[MAX_AUDIO_MIXES] = {0};
	int64_t audio_dts_offsets[MAX_AUDIO_MIXES] = {0};

	for (size_t i = 0; i < num_packets; i++) {
		struct encoder_packet *pkt;
		pkt = deque_data(&stream->packets, i * size);

		if (pkt->type == OBS_ENCODER_VIDEO) {
			if (!found_video) {
				video_pts_offset = pkt->pts;
				video_offset = video_pts_offset * 1000000 / pkt->timebase_den;
				found_video = true;
			}
		} else {
			if (!found_audio[pkt->track_idx]) {
				found_audio[pkt->track_idx] = true;
				audio_offsets[pkt->track_idx] = pkt->dts_usec;
				audio_dts_offsets[pkt->track_idx] = pkt->dts;
			}
		}

		insert_packet(&stream->mux_packets, pkt, video_offset, audio_offsets, video_pts_offset,
			      audio_dts_offsets);
	}
}

/* Reverses a[lo..hi), hi > lo. */
static void replay_sort_reverse(struct encoder_packet *a, size_t lo, size_t hi)
{
	for (size_t i = lo, j = hi - 1; i < j; i++, j--) {
		struct encoder_packet tmp = a[i];
		a[i] = a[j];
		a[j] = tmp;
	}
}

/* Whether dts_usec never decreases over a[0..num). */
static bool replay_sort_in_order(const struct encoder_packet *a, size_t num)
{
	for (size_t i = 1; i < num; i++) {
		if (a[i].dts_usec < a[i - 1].dts_usec)
			return false;
	}
	return true;
}

/* Orders a replay snapshot by dts_usec in O(N log N), giving the order the
 * old per-packet insertion sort gave: equal timestamps end up in reverse
 * arrival order. Reversing first and then merge sorting stably keeps that.
 *
 * Interleaved encoder output is almost always in order already: then each
 * run of equal timestamps is reversed in place, with no scratch copy of the
 * packets and no merge pass (#6672). */
void replay_buffer_sort_packets(mux_packets_t *packets)
{
	size_t num = packets->num;
	if (num < 2)
		return;

	struct encoder_packet *a = packets->array;
	if (replay_sort_in_order(a, num)) {
		for (size_t lo = 0; lo < num;) {
			size_t hi = lo + 1;
			while (hi < num && a[hi].dts_usec == a[lo].dts_usec)
				hi++;
			replay_sort_reverse(a, lo, hi);
			lo = hi;
		}
		return;
	}

	replay_sort_reverse(a, 0, num);

	struct encoder_packet *buf = bmalloc(num * sizeof(*buf));
	struct encoder_packet *src = a;
	struct encoder_packet *dst = buf;

	for (size_t width = 1; width < num; width *= 2) {
		for (size_t lo = 0; lo < num; lo += 2 * width) {
			size_t mid = lo + width < num ? lo + width : num;
			size_t hi = lo + 2 * width < num ? lo + 2 * width : num;
			size_t i = lo, j = mid, k = lo;
			while (i < mid && j < hi)
				dst[k++] = (src[j].dts_usec < src[i].dts_usec) ? src[j++] : src[i++];
			while (i < mid)
				dst[k++] = src[i++];
			while (j < hi)
				dst[k++] = src[j++];
		}
		struct encoder_packet *tmp = src;
		src = dst;
		dst = tmp;
	}

	if (src != a)
		memcpy(a, src, num * sizeof(*a));
	bfree(buf);
}
