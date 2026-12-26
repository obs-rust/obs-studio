#include "plugins/obs-outputs/build/obs-outputs-mp4-c-reference.pch.h"

/* The C backend's outputs-mux.h for the packet queues of an MP4 file: the
 * original code of mp4-mux.c.h (#7692) on its own struct mp4_mux. The original
 * write_packets() is in three parts here, because the caller does the writing.
 *
 * The differential oracle uses the same file. */

struct obs_outputs_mp4_queues {
	struct mp4_mux mux;
	obs_outputs_mp4_release_t release;
	void *release_param;
};

/* All that the original asks an encoder for, so this number stands for it. */
static uint32_t mp4_c_frame_size(const obs_encoder_t *enc)
{
	return (uint32_t)(uintptr_t)enc;
}

#define obs_encoder_get_frame_size mp4_c_frame_size
#include "rust/obs-c-oracle/legacy/obs-outputs-mp4-queues.inc"
#undef obs_encoder_get_frame_size

static struct mp4_track *mp4_c_queue(const struct obs_outputs_mp4_queues *queues, size_t track)
{
	if (track == OBS_OUTPUTS_MP4_CHAPTERS)
		return queues->mux.chapter_track;
	return track < queues->mux.tracks.num ? &queues->mux.tracks.array[track] : NULL;
}

struct obs_outputs_mp4_queues *obs_outputs_mp4_queues_create(bool negative_cts, obs_outputs_mp4_release_t release,
							     void *release_param)
{
	struct obs_outputs_mp4_queues *queues = bzalloc(sizeof(*queues));

	queues->mux.flags = (enum mp4_mux_flags)(negative_cts ? MP4_USE_NEGATIVE_CTS : 0);
	queues->release = release;
	queues->release_param = release_param;
	return queues;
}

static void mp4_c_free_queue(struct obs_outputs_mp4_queues *queues, struct mp4_track *track)
{
	while (track->packets.size) {
		struct encoder_packet pkt;
		deque_pop_front(&track->packets, &pkt, sizeof(struct encoder_packet));
		queues->release(queues->release_param, pkt.data);
	}
	deque_free(&track->packets);

	da_free(track->sample_sizes);
	da_free(track->chunks);
	da_free(track->deltas);
	da_free(track->offsets);
	da_free(track->sync_samples);
	da_free(track->fragment_samples);
}

void obs_outputs_mp4_queues_destroy(struct obs_outputs_mp4_queues *queues)
{
	if (!queues)
		return;

	for (size_t i = 0; i < queues->mux.tracks.num; i++)
		mp4_c_free_queue(queues, &queues->mux.tracks.array[i]);
	if (queues->mux.chapter_track)
		mp4_c_free_queue(queues, queues->mux.chapter_track);

	bfree(queues->mux.chapter_track);
	da_free(queues->mux.tracks);
	bfree(queues);
}

size_t obs_outputs_mp4_queues_add_track(struct obs_outputs_mp4_queues *queues,
					const struct obs_outputs_mp4_track_info *info)
{
	const bool chapters = info->type == TRACK_CHAPTERS;
	struct mp4_track *track;

	if (chapters)
		track = queues->mux.chapter_track = bzalloc(sizeof(struct mp4_track));
	else
		track = da_push_back_new(queues->mux.tracks);

	track->type = (enum mp4_track_type)info->type;
	track->codec = (enum mp4_codec)info->codec;
	track->track_id = (uint8_t)info->track_id;
	track->timebase_num = info->timebase_num;
	track->timebase_den = info->timebase_den;
	track->timescale = info->timescale;
	track->sample_size = info->sample_size;
	track->encoder = (obs_encoder_t *)(uintptr_t)info->frame_size;
	return chapters ? OBS_OUTPUTS_MP4_CHAPTERS : queues->mux.tracks.num - 1;
}

bool obs_outputs_mp4_queues_push(struct obs_outputs_mp4_queues *queues, size_t track,
				 const struct obs_outputs_mp4_packet *packet)
{
	struct mp4_track *queue = mp4_c_queue(queues, track);
	struct encoder_packet pkt = {
		.data = packet->data,
		.size = packet->size,
		.pts = packet->pts,
		.dts = packet->dts,
		.timebase_den = packet->timebase_den,
		.keyframe = packet->keyframe,
	};

	if (!queue) {
		queues->release(queues->release_param, packet->data);
		return false;
	}
	track_insert_packet(queue, &pkt);
	return true;
}

size_t obs_outputs_mp4_queues_queued(const struct obs_outputs_mp4_queues *queues, size_t track)
{
	const struct mp4_track *queue = mp4_c_queue(queues, track);

	return queue ? queue->packets.size / sizeof(struct encoder_packet) : 0;
}

bool obs_outputs_mp4_queues_ready(const struct obs_outputs_mp4_queues *queues, int64_t next_frag_pts)
{
	bool fragment_ready = next_frag_pts > 0;

	for (size_t i = 0; i < queues->mux.tracks.num; i++) {
		const struct mp4_track *tmp = &queues->mux.tracks.array[i];

		fragment_ready = fragment_ready && tmp->last_pts_usec >= next_frag_pts;
	}
	return fragment_ready;
}

uint64_t obs_outputs_mp4_queues_duration(const struct obs_outputs_mp4_queues *queues)
{
	return get_longest_track_duration((struct mp4_mux *)(uintptr_t)&queues->mux);
}

uint64_t obs_outputs_mp4_queues_collect(struct obs_outputs_mp4_queues *queues, size_t track, int64_t next_frag_pts)
{
	struct mp4_track *queue = mp4_c_queue(queues, track);
	uint64_t mdat_size = 0;

	queues->mux.next_frag_pts = next_frag_pts;
	if (queue)
		process_packets(&queues->mux, queue, &mdat_size);
	return mdat_size;
}

void obs_outputs_mp4_queues_describe(const struct obs_outputs_mp4_queues *queues, size_t track,
				     struct obs_outputs_mp4_track *out)
{
	const struct mp4_track *queue = mp4_c_queue(queues, track);

	if (!queue)
		return;

	out->type = (int32_t)queue->type;
	out->codec = (int32_t)queue->codec;
	out->track_id = queue->track_id;
	out->timebase_den = queue->timebase_den;
	out->timescale = queue->timescale;
	out->sample_size = queue->sample_size;
	out->samples = queue->samples;
	out->duration = queue->duration;
	out->first_pts = queue->first_pts;
	out->needs_ctts = queue->needs_ctts;

#define TABLE(da) ((struct obs_outputs_mp4_table){(da).array, (da).num})
	out->sample_sizes = TABLE(queue->sample_sizes);
	out->chunks = TABLE(queue->chunks);
	out->deltas = TABLE(queue->deltas);
	out->offsets = TABLE(queue->offsets);
	out->sync_samples = TABLE(queue->sync_samples);
	out->fragment_samples = TABLE(queue->fragment_samples);
#undef TABLE

	if (queue->offsets.num) {
		out->first_offset = queue->offsets.array[0].offset;
	} else if (queue->packets.size) {
		/* If no offset data exists yet (i.e. when writing the
		 * incomplete moov in a fragmented file) use the raw
		 * data from the current queued packets instead. */
		struct encoder_packet pkt;
		deque_peek_front((struct deque *)(uintptr_t)&queue->packets, &pkt, sizeof(pkt));
		out->first_offset = pkt.pts - pkt.dts;
	}
}

bool obs_outputs_mp4_queues_begin_chunk(struct obs_outputs_mp4_queues *queues, size_t track, int64_t pos)
{
	struct mp4_track *queue = mp4_c_queue(queues, track);

	if (!queue || !queue->packets.size || !queue->fragment_samples.num)
		return false;

	struct chunk *chk = da_push_back_new(queue->chunks);
	chk->offset = (uint64_t)pos;
	chk->samples = (uint32_t)queue->fragment_samples.num;
	return true;
}

bool obs_outputs_mp4_queues_take(struct obs_outputs_mp4_queues *queues, size_t track,
				 struct obs_outputs_mp4_packet *packet)
{
	struct mp4_track *queue = mp4_c_queue(queues, track);
	struct encoder_packet pkt;

	if (!queue || !queue->chunks.num || !queue->packets.size)
		return false;
	/* mdat_offset is of no use to a queue: it counts the chunk's packets. */
	if (queue->mdat_offset == queue->fragment_samples.num)
		return false;

	queue->mdat_offset++;
	deque_pop_front(&queue->packets, &pkt, sizeof(struct encoder_packet));
	*packet = (struct obs_outputs_mp4_packet){
		.data = pkt.data,
		.size = pkt.size,
		.pts = pkt.pts,
		.dts = pkt.dts,
		.timebase_den = pkt.timebase_den,
		.keyframe = pkt.keyframe,
	};
	return true;
}

void obs_outputs_mp4_queues_end_chunk(struct obs_outputs_mp4_queues *queues, size_t track, int64_t pos)
{
	struct mp4_track *queue = mp4_c_queue(queues, track);

	if (!queue || !queue->chunks.num)
		return;

	struct chunk *chk = &queue->chunks.array[queue->chunks.num - 1];
	chk->size = (uint32_t)((uint64_t)pos - chk->offset);

	/* Fixup sample count for fixed-size codecs */
	if (queue->sample_size)
		chk->samples = chk->size / queue->sample_size;

	da_clear(queue->fragment_samples);
	queue->mdat_offset = 0;
}

/* The original writes these numbers and names one by one. */
static size_t mp4_c_put(uint8_t *out, size_t at, uint64_t value, size_t bytes)
{
	for (size_t i = 0; i < bytes; i++)
		out[at + i] = (uint8_t)(value >> (8 * (bytes - 1 - i)));
	return at + bytes;
}

size_t obs_outputs_mp4_placeholder(bool mov, uint8_t *out)
{
	size_t at = mp4_c_put(out, 0, 16, 4);

	memcpy(out + at, mov ? "wide" : "free", 4);
	return mp4_c_put(out, at + 4, 0, 8);
}

size_t obs_outputs_mp4_mdat_header(uint64_t size, uint64_t large_size, uint8_t *out)
{
	const bool large = size > UINT32_MAX;
	size_t at = mp4_c_put(out, 0, large ? 1 : (uint32_t)size, 4);

	memcpy(out + at, "mdat", 4);
	at += 4;
	return large ? mp4_c_put(out, at, large_size, 8) : at;
}
