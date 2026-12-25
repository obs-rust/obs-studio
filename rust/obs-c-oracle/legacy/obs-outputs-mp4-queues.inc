/* The packet queues and sample tables of the original plugins/obs-outputs/mp4-mux.c.h, verbatim (#7692).
 * outputs-mp4-queues-c-reference.c.h includes it, for the C backend and for the differential oracle. */

static inline int64_t packet_pts_usec(struct encoder_packet *packet)
{
	return packet->pts * 1000000 / packet->timebase_den;
}

static inline struct encoder_packet *get_pkt_at(struct deque *dq, size_t idx)
{
	return deque_data(dq, idx * sizeof(struct encoder_packet));
}

static inline uint64_t get_longest_track_duration(struct mp4_mux *mux)
{
	uint64_t dur = 0;

	for (size_t i = 0; i < mux->tracks.num; i++) {
		struct mp4_track *track = &mux->tracks.array[i];
		uint64_t track_dur = util_mul_div64(track->duration, 1000, track->timebase_den);

		if (track_dur > dur)
			dur = track_dur;
	}

	return dur;
}

/* The duration of a packet that no other follows: as long as the one before it,
 * or one frame if it is the track's first. */
static uint32_t last_packet_duration(const struct mp4_track *track, const struct encoder_packet *pkt)
{
	if (track->fragment_samples.num)
		return track->fragment_samples.array[track->fragment_samples.num - 1].duration;
	/* The deltas of PCM are those of its samples, not of its packets. */
	if (track->sample_size)
		return (uint32_t)(pkt->size / track->sample_size);
	if (track->deltas.num)
		return track->deltas.array[track->deltas.num - 1].delta;
	if (track->type == TRACK_AUDIO)
		return (uint32_t)obs_encoder_get_frame_size(track->encoder);
	return track->timebase_num;
}

static void process_packets(struct mp4_mux *mux, struct mp4_track *track, uint64_t *mdat_size)
{
	size_t count = track->packets.size / sizeof(struct encoder_packet);

	if (!count)
		return;

	/* Unless it is the final flush, only iterate up to penultimate packet so we can determine duration for all
	 * processed packets. */
	const bool final_flush = mux->next_frag_pts == 0;
	const size_t end_offset = final_flush ? 0 : 1;

	for (size_t i = 0; i < count - end_offset; i++) {
		struct encoder_packet *pkt = get_pkt_at(&track->packets, i);

		if (!final_flush && packet_pts_usec(pkt) >= mux->next_frag_pts)
			break;

		uint32_t duration;
		if (i < count - 1) {
			/* If a next packet is available: Duration is just distance between current and next DTS. */
			struct encoder_packet *next = get_pkt_at(&track->packets, i + 1);
			duration = (uint32_t)(next->dts - pkt->dts);
		} else {
			/* The last packet of the final flush */
			duration = last_packet_duration(track, pkt);
		}

		uint32_t sample_count = 1;
		uint32_t size = (uint32_t)pkt->size;
		int32_t offset = (int32_t)(pkt->pts - pkt->dts);

		/* When using negative CTS, subtract DTS-PTS offset. */
		if (track->type == TRACK_VIDEO && mux->flags & MP4_USE_NEGATIVE_CTS) {
			if (!track->offsets.num)
				track->dts_offset = offset;

			offset -= track->dts_offset;
		}

		/* Create temporary sample information for moof */
		struct fragment_sample *smp = da_push_back_new(track->fragment_samples);
		smp->size = size;
		smp->offset = offset;
		smp->duration = duration;

		*mdat_size += size;

		/* Update global sample information for full moov */
		track->duration += duration;

		if (track->sample_size) {
			/* Adjust duration/count for fixed sample size */
			sample_count = size / track->sample_size;
			duration = 1;
		}

		if (!track->samples)
			track->first_pts = pkt->pts;

		track->samples += sample_count;

		/* If delta (duration) matche sprevious, increment counter,
		 * otherwise create a new entry. */
		if (track->deltas.num == 0 || track->deltas.array[track->deltas.num - 1].delta != duration) {
			struct sample_delta *new = da_push_back_new(track->deltas);
			new->delta = duration;
			new->count = sample_count;
		} else {
			track->deltas.array[track->deltas.num - 1].count += sample_count;
		}

		if (!track->sample_size)
			da_push_back(track->sample_sizes, &size);

		if (track->type != TRACK_VIDEO)
			continue;

		if (pkt->keyframe)
			da_push_back(track->sync_samples, &track->samples);

		/* Only require ctts box if offset is non-zero */
		if (offset && !track->needs_ctts)
			track->needs_ctts = true;

		/* If dts-pts offset matche sprevious, increment counter,
		 * otherwise create a new entry. */
		if (track->offsets.num == 0 || track->offsets.array[track->offsets.num - 1].offset != offset) {
			struct sample_offset *new = da_push_back_new(track->offsets);
			new->offset = offset;
			new->count = 1;
		} else {
			track->offsets.array[track->offsets.num - 1].count += 1;
		}
	}
}

static inline void track_insert_packet(struct mp4_track *track, struct encoder_packet *pkt)
{
	int64_t pts_usec = packet_pts_usec(pkt);
	if (pts_usec > track->last_pts_usec)
		track->last_pts_usec = pts_usec;

	deque_push_back(&track->packets, pkt, sizeof(struct encoder_packet));
}
