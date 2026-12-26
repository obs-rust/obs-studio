/******************************************************************************
    Copyright (C) 2024 by Dennis Sädtler <dennis@obsproject.com>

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

#include "plugins/obs-outputs/build/obs-outputs-mp4-mux.pch.h"

/*
 * (Mostly) compliant MP4 muxer for fun and profit.
 * Based on ISO/IEC 14496-12 and FFmpeg's libavformat/movenc.c ([L]GPL)
 *
 * Specification section numbers are noted where applicable.
 * Standard identifier is included if not referring to ISO/IEC 14496-12.
 */

#define do_log(level, format, ...)                                                          \
	blog(level, "[%s muxer: '%s'] " format, mux->flavor == FLAVOR_MOV ? "mov" : "mp4", \
	     obs_output_get_name(mux->output), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

/* ========================================================================== */
/* Boxes: Rust turns this description into bytes in the hybrid build          */
/* (rust/obs-outputs, #7692), the original C in the C backend.                */

#define MAX_TRACKS (MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS)

struct mp4_description {
	struct obs_outputs_mp4_movie movie;
	struct obs_outputs_mp4_track tracks[MAX_TRACKS];
	struct obs_outputs_mp4_track chapters;

	/* What the tracks point to */
	uint8_t *configs[MAX_TRACKS];
	obs_data_t *settings[MAX_TRACKS];
	struct dstr tool;
};

static void mp4_warn(void *param, int32_t warning, uint32_t value)
{
	struct mp4_mux *mux = param;

	switch ((enum obs_outputs_mp4_warning)warning) {
	case OBS_OUTPUTS_MP4_DURATION_TOO_LARGE:
		/* QTFF does not specify how to handle 32-bit overflow for duration/timestamps. */
		warn("Duration too large for MOV, this file may be unplayable in QuickTime!");
		break;
	case OBS_OUTPUTS_MP4_SAMPLE_RATE_TOO_HIGH:
		warn("Sample rate too high for MP4, file may not play back correctly.");
		break;
	case OBS_OUTPUTS_MP4_NO_ISO_LAYOUT:
		warn("No ISO layout available for speaker layout %d, "
		     "this may not be supported by all applications!",
		     (int)value);
		break;
	case OBS_OUTPUTS_MP4_NO_MOV_LAYOUT:
		warn("No valid speaker layout found, not writing chan box. File may not play back correctly!");
		break;
	case OBS_OUTPUTS_MP4_TOO_MANY_SAMPLES:
		/* This should only ever happen when recording > 24 hours of
		 * 48 kHz PCM audio or 828 days of 60 FPS video. */
		warn("Track %u has too many samples, its duration may not be "
		     "read correctly. Remuxing the file to another format such "
		     "as MKV may be required.",
		     value);
		break;
	}
}

#define TABLE(da) ((struct obs_outputs_mp4_table){(da).array, (da).num})

/* The times and tables, all that a moof needs. */
static void describe_samples(struct obs_outputs_mp4_track *out, struct mp4_track *track)
{
	out->type = (int32_t)track->type;
	out->codec = (int32_t)track->codec;
	out->track_id = track->track_id;
	out->timebase_den = track->timebase_den;
	out->timescale = track->timescale;
	out->sample_size = track->sample_size;
	out->samples = track->samples;
	out->duration = track->duration;
	out->first_pts = track->first_pts;
	out->needs_ctts = track->needs_ctts;

	out->sample_sizes = TABLE(track->sample_sizes);
	out->chunks = TABLE(track->chunks);
	out->deltas = TABLE(track->deltas);
	out->offsets = TABLE(track->offsets);
	out->sync_samples = TABLE(track->sync_samples);
	out->fragment_samples = TABLE(track->fragment_samples);

	if (track->offsets.num) {
		out->first_offset = track->offsets.array[0].offset;
	} else if (track->packets.size) {
		/* If no offset data exists yet (i.e. when writing the
		 * incomplete moov in a fragmented file) use the raw
		 * data from the current queued packets instead. */
		struct encoder_packet pkt;
		deque_peek_front(&track->packets, &pkt, sizeof(pkt));
		out->first_offset = pkt.pts - pkt.dts;
	}
}

#undef TABLE

static void describe_picture(struct obs_outputs_mp4_track *out, obs_encoder_t *enc)
{
	const struct video_output_info *info = video_output_get_info(obs_encoder_video(enc));
	uint8_t full_range = 0;

	out->width = obs_encoder_get_width(enc);
	out->height = obs_encoder_get_height(enc);
	get_colour_information(enc, &out->primaries, &out->transfer, &out->matrix, &full_range);
	out->full_range = full_range;
	out->hdr = info->colorspace == VIDEO_CS_2100_PQ || info->colorspace == VIDEO_CS_2100_HLG;
	if (out->hdr)
		out->hdr_peak = obs_get_video_hdr_nominal_peak_level();
}

static void describe_sound(struct obs_outputs_mp4_track *out, obs_encoder_t *enc)
{
	audio_t *audio = obs_encoder_audio(enc);

	out->channels = (uint32_t)audio_output_get_channels(audio);
	out->speakers = (int32_t)audio_output_get_info(audio)->speakers;
	out->sample_rate = audio_output_get_sample_rate(audio);
	out->frame_size = (uint32_t)obs_encoder_get_frame_size(enc);
}

/* Records without a parameter set, for an encoder whose header data is
 * unusable. ffmpeg refuses the whole file, with its other tracks, if an H.264 or
 * HEVC track has no box or an empty one. The profile is unknown (0), and the
 * length of a unit has 4 bytes, as in every packet. */
static const uint8_t avc_without_sets[] = {1, 0, 0, 0, 0xff, 0xe0, 0};
static const uint8_t hevc_without_sets[] = {1, 0,    0, 0,    0,    0,    0,    0, 0, 0, 0, 0,
					    0, 0xf0, 0, 0xfc, 0xfc, 0xf8, 0xf8, 0, 0, 3, 0};

/* The contents of the codec's configuration box. Returns what to free. */
static uint8_t *describe_config(struct mp4_mux *mux, struct obs_outputs_mp4_track *out, struct mp4_track *track)
{
	uint8_t *extra_data;
	uint8_t *header = NULL;
	size_t size, reported;

	if (track->codec == MP4_CODEC_PRORES)
		return NULL;
	out->has_config = obs_encoder_get_extra_data(track->encoder, &extra_data, &size);
	if (!out->has_config)
		return NULL;
	reported = size;

	if (track->codec == MP4_CODEC_H264) {
		size = obs_parse_avc_header(&header, extra_data, size);
#ifdef ENABLE_HEVC
	} else if (track->codec == MP4_CODEC_HEVC) {
		size = obs_parse_hevc_header(&header, extra_data, size);
#endif
	} else if (track->codec == MP4_CODEC_AV1) {
		size = obs_parse_av1_header(&header, extra_data, size);
	} else {
		out->config = extra_data;
		out->config_size = size;
		return NULL;
	}
	/* The other tracks stay as they are, and AV1 packets can do without a
	 * box (#7862). */
	if (!header && reported) {
		out->has_config = track->codec != MP4_CODEC_AV1;
		if (track->codec == MP4_CODEC_H264) {
			out->config = avc_without_sets;
			out->config_size = sizeof(avc_without_sets);
		} else {
			out->config = hevc_without_sets;
			out->config_size = sizeof(hevc_without_sets);
		}
		if (!track->header_error_logged)
			do_log(LOG_ERROR, "No usable header in the %zu bytes of header data of video track %u",
			       reported, out->track_id);
		track->header_error_logged = true;
		return NULL;
	}
	out->config = header;
	out->config_size = size;
	return header;
}

/* What only a moov has: the encoder's part. */
static void describe_encoder(struct mp4_mux *mux, struct mp4_description *d, size_t idx, bool write_encoder_info)
{
	struct mp4_track *track = &mux->tracks.array[idx];
	struct obs_outputs_mp4_track *out = &d->tracks[idx];
	obs_encoder_t *enc = track->encoder;

	if (track->type == TRACK_VIDEO)
		describe_picture(out, enc);
	else
		describe_sound(out, enc);
	d->configs[idx] = describe_config(mux, out, track);

	out->name = obs_encoder_get_name(enc);
	out->encoder_id = obs_encoder_get_id(enc);

	if (!write_encoder_info && track->codec != MP4_CODEC_AAC && track->codec != MP4_CODEC_PRORES)
		return;
	obs_data_t *settings = d->settings[idx] = obs_encoder_get_settings(enc);
	if (!settings)
		return;
	/* The codec tag varies for ProRes depending on configuration. */
	if (track->codec == MP4_CODEC_PRORES)
		out->prores_tag = (uint32_t)obs_data_get_int(settings, "codec_type");
	if (track->codec == MP4_CODEC_AAC)
		out->bitrate = (uint32_t)(obs_data_get_int(settings, "bitrate") * 1000);
	if (write_encoder_info)
		out->settings = obs_data_get_json_with_defaults(settings);
}

static void mp4_describe(struct mp4_description *d, struct mp4_mux *mux)
{
	assert(mux->tracks.num <= MAX_TRACKS);
	memset(d, 0, sizeof(*d));

	for (size_t i = 0; i < mux->tracks.num; i++)
		describe_samples(&d->tracks[i], &mux->tracks.array[i]);

	d->movie = (struct obs_outputs_mp4_movie){
		.mov = mux->flavor == FLAVOR_MOV,
		.use_mdta = mux->flags & MP4_USE_MDTA_KEY_VALUE,
		.write_encoder_info = mux->flags & MP4_WRITE_ENCODER_INFO,
		.negative_cts = mux->flags & MP4_USE_NEGATIVE_CTS,
		.creation_time = mux->creation_time,
		.next_track_id = mux->track_ctr + 1,
		.fragments_written = mux->fragments_written,
		.tracks = d->tracks,
		.num_tracks = mux->tracks.num,
		.warn = mp4_warn,
		.warn_param = mux,
	};
}

static void mp4_describe_encoders(struct mp4_description *d, struct mp4_mux *mux)
{
	for (size_t i = 0; i < mux->tracks.num; i++)
		describe_encoder(mux, d, i, d->movie.write_encoder_info);

	if (mux->chapter_track) {
		describe_samples(&d->chapters, mux->chapter_track);
		/* 0 x 0, because the chapter track has no encoder */
		d->chapters.width = obs_encoder_get_width(mux->chapter_track->encoder);
		d->chapters.height = obs_encoder_get_height(mux->chapter_track->encoder);
		d->movie.chapters = &d->chapters;
	}

	dstr_printf(&d->tool, "OBS Studio (%s)", obs_get_version_string());
	d->movie.tool = d->tool.array;
}

static void mp4_description_free(struct mp4_description *d)
{
	for (size_t i = 0; i < MAX_TRACKS; i++) {
		bfree(d->configs[i]);
		obs_data_release(d->settings[i]);
	}
	dstr_free(&d->tool);
}

static void mp4_write_ftyp(struct mp4_mux *mux, bool fragmented)
{
	struct mp4_description d;
	uint8_t box[OBS_OUTPUTS_MP4_FTYP_SIZE];

	mp4_describe(&d, mux);
	size_t size = obs_outputs_mp4_ftyp(&d.movie, fragmented, box, sizeof(box));
	assert(size <= sizeof(box));
	s_write(mux->serializer, box, size);
}

/// 8.1.2 Free Space Box
static void mp4_write_free(struct mp4_mux *mux)
{
	struct serializer *s = mux->serializer;

	/* Write a 16-byte free box, so it can be replaced with a 64-bit size
	 * box header (u32 + char[4] + u64) */
	s_wb32(s, 16);
	s_write(s, mux->flavor == FLAVOR_MOV ? "wide" : "free", 4);
	s_wb64(s, 0);
}

enum mp4_box {
	MP4_BOX_FRAGMENTED_MOOV,
	MP4_BOX_MOOV,
	MP4_BOX_MOOF,
};

/* Appends a box to the array behind `s`. The contents go straight into the
 * array, which gets `estimate` bytes for them, or more if they need it. */
static void mp4_write_large_box(struct serializer *s, struct array_output_data *aod, enum mp4_box box,
				const struct obs_outputs_mp4_movie *movie, int64_t moof_start, size_t estimate)
{
	const int64_t start = serializer_get_pos(s);
	size_t size;

	da_reserve(aod->bytes, aod->bytes.num + 8 + estimate);
	s_wb32(s, 0); // size
	s_write(s, box == MP4_BOX_MOOF ? "moof" : "moov", 4);

	for (;;) {
		uint8_t *out = aod->bytes.array + aod->bytes.num;
		const size_t room = aod->bytes.capacity - aod->bytes.num;

		if (box == MP4_BOX_MOOF)
			size = obs_outputs_mp4_moof(movie, (uint64_t)moof_start, out, room);
		else
			size = obs_outputs_mp4_moov(movie, box == MP4_BOX_FRAGMENTED_MOOV, out, room);
		if (size <= room)
			break;
		da_reserve(aod->bytes, aod->bytes.num + size + size / 8);
	}
	aod->bytes.num += size;

	serializer_seek(s, start, SERIALIZE_SEEK_START);
	s_wb32(s, (uint32_t)(aod->bytes.num - (size_t)start));
	aod->cur_pos = aod->bytes.num;
}

/* Size of the full moov box, rounded up: the tables that grow with the
 * recording, and room for the boxes that do not. The buffer still grows if
 * those are larger, for example because of long encoder settings. */
static size_t mp4_estimate_track_size(const struct mp4_track *track)
{
	size_t size = 8192;

	size += track->sample_sizes.num * 4;  // stsz
	size += track->chunks.num * (8 + 12); // co64, stsc
	size += track->deltas.num * 8;        // stts
	size += track->offsets.num * 8;       // ctts
	size += track->sync_samples.num * 4;  // stss

	return size;
}

static size_t mp4_estimate_moov_size(const struct mp4_mux *mux)
{
	size_t size = 8192;

	for (size_t i = 0; i < mux->tracks.num; i++)
		size += mp4_estimate_track_size(&mux->tracks.array[i]);
	if (mux->chapter_track)
		size += mp4_estimate_track_size(mux->chapter_track);

	return size;
}

/// Movie Box (8.2.1)
static void mp4_write_moov(struct mp4_mux *mux, struct serializer *s, struct array_output_data *aod, bool fragmented)
{
	struct mp4_description d;

	mp4_describe(&d, mux);
	mp4_describe_encoders(&d, mux);
	mp4_write_large_box(s, aod, fragmented ? MP4_BOX_FRAGMENTED_MOOV : MP4_BOX_MOOV, &d.movie, 0,
			    mp4_estimate_moov_size(mux));
	mp4_description_free(&d);
}

/// 8.8.4 Movie Fragment Box
static void mp4_write_moof(struct mp4_mux *mux, struct serializer *s, struct array_output_data *aod, int64_t moof_start)
{
	struct mp4_description d;

	mp4_describe(&d, mux);
	mp4_write_large_box(s, aod, MP4_BOX_MOOF, &d.movie, moof_start, 0);
}

/* ========================================================================== */
/* Chapter packets                                                            */

static void mp4_create_chapter_pkt(struct encoder_packet *pkt, int64_t dts_usec, const char *name)
{
	int64_t dts = dts_usec / 1000; // chapter track uses a ms timebase

	pkt->pts = dts;
	pkt->dts = dts;
	pkt->dts_usec = dts_usec;
	pkt->timebase_num = 1;
	pkt->timebase_den = 1000;

	/* Serialize with data with ref count */
	struct serializer s;
	struct array_output_data ao;
	array_output_serializer_init(&s, &ao);

	size_t len = min_size(strlen(name), UINT16_MAX);
	long refs = 1;

	/* encoder_packet refs */
	s_write(&s, &refs, sizeof(refs));
	/* actual packet data */
	s_wb16(&s, (uint16_t)len);
	s_write(&s, name, len);
	s_write(&s, &CHAPTER_PKT_FOOTER, sizeof(CHAPTER_PKT_FOOTER));

	pkt->data = (void *)(ao.bytes.array + sizeof(long));
	pkt->size = ao.bytes.num - sizeof(long);
}

/* ========================================================================== */
/* Encoder packet processing and fragment writer                              */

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

/* Write track data to file */
static void write_packets(struct mp4_mux *mux, struct mp4_track *track)
{
	struct serializer *s = mux->serializer;

	size_t count = track->packets.size / sizeof(struct encoder_packet);
	if (!count || !track->fragment_samples.num)
		return;

	struct chunk *chk = da_push_back_new(track->chunks);
	chk->offset = (uint64_t)serializer_get_pos(s);
	chk->samples = (uint32_t)track->fragment_samples.num;

	for (size_t i = 0; i < track->fragment_samples.num; i++) {
		struct encoder_packet pkt;
		deque_pop_front(&track->packets, &pkt, sizeof(struct encoder_packet));
		s_write(s, pkt.data, pkt.size);
		obs_encoder_packet_release(&pkt);
	}

	chk->size = (uint32_t)((uint64_t)serializer_get_pos(s) - chk->offset);

	/* Fixup sample count for fixed-size codecs */
	if (track->sample_size)
		chk->samples = chk->size / track->sample_size;

	da_clear(track->fragment_samples);
}

static void mp4_flush_fragment(struct mp4_mux *mux)
{
	struct serializer *s = mux->serializer;

	// Write file header if not already done
	if (!mux->fragments_written) {
		mp4_write_ftyp(mux, true);
		/* Placeholder to write mdat header during soft-remux */
		mux->placeholder_offset = (uint64_t)serializer_get_pos(s);
		mp4_write_free(mux);
	}

	// Array output as temporary buffer to avoid sending seeks to disk
	struct array_output_data *aod = &mux->fragment_buffer;
	array_output_serializer_reset(aod);

	// Write initial incomplete moov (because fragmentation)
	if (!mux->fragments_written) {
		mp4_write_moov(mux, &mux->fragment_serializer, aod, true);
		s_write(s, aod->bytes.array, aod->bytes.num);
		array_output_serializer_reset(aod);
	}

	mux->fragments_written++;

	/* --------------------------------------------------------- */
	/* Analyse packets and create fragment moof.                 */

	uint64_t mdat_size = 8;

	for (size_t idx = 0; idx < mux->tracks.num; idx++) {
		struct mp4_track *track = &mux->tracks.array[idx];
		process_packets(mux, track, &mdat_size);
	}

	if (!mux->next_frag_pts && mux->chapter_track) {
		// Create dummy chapter marker at the end so duration is correct
		uint64_t duration = get_longest_track_duration(mux);
		struct encoder_packet pkt;
		mp4_create_chapter_pkt(&pkt, (int64_t)duration * 1000, "Dummy");
		deque_push_back(&mux->chapter_track->packets, &pkt, sizeof(struct encoder_packet));

		process_packets(mux, mux->chapter_track, &mdat_size);
	}

	mp4_write_moof(mux, &mux->fragment_serializer, aod, serializer_get_pos(s));

	s_write(s, aod->bytes.array, aod->bytes.num);

	/* --------------------------------------------------------- */
	/* Write audio and video samples (in chunks). Also update    */
	/* global chunk and sample information for final moov.       */

	if (mdat_size > UINT32_MAX) {
		s_wb32(s, 1);
		s_write(s, "mdat", 4);
		s_wb64(s, mdat_size + 8);
	} else {
		s_wb32(s, (uint32_t)mdat_size);
		s_write(s, "mdat", 4);
	}

	for (size_t i = 0; i < mux->tracks.num; i++) {
		struct mp4_track *track = &mux->tracks.array[i];
		write_packets(mux, track);
	}

	/* Only write chapter packets on final flush. */
	if (!mux->next_frag_pts && mux->chapter_track)
		write_packets(mux, mux->chapter_track);

	mux->next_frag_pts = 0;
}

/* ========================================================================== */
/* Track object functions                                                     */

static inline void track_insert_packet(struct mp4_track *track, struct encoder_packet *pkt)
{
	int64_t pts_usec = packet_pts_usec(pkt);
	if (pts_usec > track->last_pts_usec)
		track->last_pts_usec = pts_usec;

	deque_push_back(&track->packets, pkt, sizeof(struct encoder_packet));
}

static inline uint32_t get_sample_size(struct mp4_track *track)
{
	audio_t *audio = obs_encoder_audio(track->encoder);
	if (!audio)
		return 0;

	const struct audio_output_info *info = audio_output_get_info(audio);
	uint32_t channels = get_audio_channels(info->speakers);

	switch (track->codec) {
	case MP4_CODEC_PCM_F32:
		return channels * 4; // 4 bytes per sample (32-bit)
	case MP4_CODEC_PCM_I24:
		return channels * 3; // 3 bytes per sample (24-bit)
	case MP4_CODEC_PCM_I16:
		return channels * 2; // 2 bytes per sample (16-bit)
	default:
		return 0;
	}
}

static inline enum mp4_codec get_codec(obs_encoder_t *enc)
{
	const char *codec = obs_encoder_get_codec(enc);

	if (strcmp(codec, "h264") == 0)
		return MP4_CODEC_H264;
#ifdef ENABLE_HEVC
	if (strcmp(codec, "hevc") == 0)
		return MP4_CODEC_HEVC;
#endif
	if (strcmp(codec, "av1") == 0)
		return MP4_CODEC_AV1;
	if (strcmp(codec, "prores") == 0)
		return MP4_CODEC_PRORES;
	if (strcmp(codec, "aac") == 0)
		return MP4_CODEC_AAC;
	if (strcmp(codec, "opus") == 0)
		return MP4_CODEC_OPUS;
	if (strcmp(codec, "flac") == 0)
		return MP4_CODEC_FLAC;
	if (strcmp(codec, "alac") == 0)
		return MP4_CODEC_ALAC;
	if (strcmp(codec, "pcm_s16le") == 0)
		return MP4_CODEC_PCM_I16;
	if (strcmp(codec, "pcm_s24le") == 0)
		return MP4_CODEC_PCM_I24;
	if (strcmp(codec, "pcm_f32le") == 0)
		return MP4_CODEC_PCM_F32;

	return MP4_CODEC_UNKNOWN;
}

static inline void add_track(struct mp4_mux *mux, obs_encoder_t *enc)
{
	struct mp4_track *track = da_push_back_new(mux->tracks);

	track->type = obs_encoder_get_type(enc) == OBS_ENCODER_VIDEO ? TRACK_VIDEO : TRACK_AUDIO;
	track->encoder = obs_encoder_get_ref(enc);
	track->codec = get_codec(enc);
	track->track_id = ++mux->track_ctr;

	/* Set timebase/timescale */
	if (track->type == TRACK_VIDEO) {
		video_t *video = obs_encoder_video(enc);
		const struct video_output_info *info = video_output_get_info(video);
		track->timebase_num = info->fps_den;
		track->timebase_den = info->fps_num;

		track->timescale = track->timebase_den;
	} else {
		uint32_t sample_rate = obs_encoder_get_sample_rate(enc);
		/* Opus is always 48 kHz */
		if (track->codec == MP4_CODEC_OPUS)
			sample_rate = 48000;
		track->timebase_num = 1;
		track->timebase_den = sample_rate;
		track->timescale = sample_rate;
	}

	/* Set sample size (if fixed) */
	if (track->type == TRACK_AUDIO)
		track->sample_size = get_sample_size(track);
}

static inline void add_chapter_track(struct mp4_mux *mux)
{
	mux->chapter_track = bzalloc(sizeof(struct mp4_track));
	mux->chapter_track->type = TRACK_CHAPTERS;
	mux->chapter_track->codec = MP4_CODEC_TEXT;
	mux->chapter_track->timescale = 1000;
	mux->chapter_track->timebase_num = 1;
	mux->chapter_track->timebase_den = 1000;
	mux->chapter_track->track_id = ++mux->track_ctr;
}

static inline void mp4_free_packets(struct deque *dq)
{
	size_t num = dq->size / sizeof(struct encoder_packet);

	for (size_t i = 0; i < num; i++) {
		struct encoder_packet pkt;
		deque_pop_front(dq, &pkt, sizeof(struct encoder_packet));
		obs_encoder_packet_release(&pkt);
	}
}

static inline void free_track(struct mp4_track *track)
{
	if (!track)
		return;

	obs_encoder_release(track->encoder);

	mp4_free_packets(&track->packets);
	deque_free(&track->packets);

	da_free(track->sample_sizes);
	da_free(track->chunks);
	da_free(track->deltas);
	da_free(track->offsets);
	da_free(track->sync_samples);
	da_free(track->fragment_samples);
}

/* ===========================================================================*/
/* API */

struct mp4_mux *mp4_mux_create(obs_output_t *output, struct serializer *serializer, enum mp4_mux_flags flags,
			       enum mp4_flavor flavor)
{
	struct mp4_mux *mux = bzalloc(sizeof(struct mp4_mux));

	mux->output = output;
	mux->serializer = serializer;
	mux->flags = flags;
	mux->flavor = flavor;
	array_output_serializer_init(&mux->fragment_serializer, &mux->fragment_buffer);
	/* Timestamp is based on 1904 rather than 1970. */
	mux->creation_time = (uint64_t)time(NULL) + 0x7C25B080;

	if (flavor == FLAVOR_MOV && mux->creation_time > UINT32_MAX) {
		/* This will only happen in 2040 but better safe than sorry! */
		warn("Creation time too large for MOV, setting to 0 (unset).");
		mux->creation_time = 0;
	}

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		obs_encoder_t *enc = obs_output_get_video_encoder2(output, i);
		if (!enc)
			continue;
		add_track(mux, enc);
	}

	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		obs_encoder_t *enc = obs_output_get_audio_encoder(output, i);
		if (!enc)
			continue;
		add_track(mux, enc);
	}

	return mux;
}

void mp4_mux_destroy(struct mp4_mux *mux)
{
	for (size_t i = 0; i < mux->tracks.num; i++)
		free_track(&mux->tracks.array[i]);

	free_track(mux->chapter_track);
	bfree(mux->chapter_track);
	da_free(mux->tracks);
	array_output_serializer_free(&mux->fragment_buffer);
	bfree(mux);
}

bool mp4_mux_submit_packet(struct mp4_mux *mux, struct encoder_packet *pkt)
{
	struct mp4_track *track = NULL;
	/* Every branch below fills this except one: a video packet whose track
	 * codec matches no parse arm. Zero-init keeps that path well defined
	 * (MSVC reports C4701 at /W4 because it cannot prove a branch ran). */
	struct encoder_packet parsed_packet = {0};
	enum obs_encoder_type type = pkt->type;
	bool fragment_ready = mux->next_frag_pts > 0;

	for (size_t i = 0; i < mux->tracks.num; i++) {
		struct mp4_track *tmp = &mux->tracks.array[i];

		fragment_ready = fragment_ready && tmp->last_pts_usec >= mux->next_frag_pts;

		if (tmp->encoder == pkt->encoder)
			track = tmp;
	}

	if (!track) {
		warn("Could not find track for packet of type %s with "
		     "track id %zu!",
		     type == OBS_ENCODER_VIDEO ? "video" : "audio", pkt->track_idx);
		return false;
	}

	/* If all tracks have caught up to the keyframe we want to fragment on,
	 * flush the current fragment to disk. */
	if (fragment_ready)
		mp4_flush_fragment(mux);

	if (type == OBS_ENCODER_AUDIO) {
		obs_encoder_packet_ref(&parsed_packet, pkt);
	} else {
		if (track->codec == MP4_CODEC_H264)
			obs_parse_avc_packet(&parsed_packet, pkt);
#ifdef ENABLE_HEVC
		else if (track->codec == MP4_CODEC_HEVC)
			obs_parse_hevc_packet(&parsed_packet, pkt);
#endif
		else if (track->codec == MP4_CODEC_AV1)
			obs_parse_av1_packet(&parsed_packet, pkt);
		else if (track->codec == MP4_CODEC_PRORES)
			obs_encoder_packet_ref(&parsed_packet, pkt);

		/* Set fragmentation PTS if packet is keyframe and PTS > 0 */
		if (parsed_packet.keyframe && parsed_packet.pts > 0) {
			mux->next_frag_pts = packet_pts_usec(&parsed_packet);
		}
	}

	track_insert_packet(track, &parsed_packet);

	return true;
}

bool mp4_mux_add_chapter(struct mp4_mux *mux, int64_t dts_usec, const char *name)
{
	if (dts_usec < 0)
		return false;
	if (!mux->chapter_track)
		add_chapter_track(mux);

	/* To work correctly there needs to be a chapter at PTS 0,
	 * create that here if necessary. */
	if (dts_usec > 0 && mux->chapter_track->packets.size == 0) {
		mp4_mux_add_chapter(mux, 0, obs_module_text("MP4Output.StartChapter"));
	}

	/* Create packets that will be muxed on final flush */
	struct encoder_packet pkt;
	mp4_create_chapter_pkt(&pkt, dts_usec, name);
	track_insert_packet(mux->chapter_track, &pkt);

	return true;
}

bool mp4_mux_finalise(struct mp4_mux *mux)
{
	struct serializer *s = mux->serializer;

	/* Flush remaining audio/video samples as final fragment. */
	info("Flushing final fragment...");

	/* Set target PTS to zero to indicate that we want to flush all
	 * the remaining packets */
	mux->next_frag_pts = 0;
	mp4_flush_fragment(mux);

	info("Number of fragments: %u", mux->fragments_written);

	if (mux->flags & MP4_SKIP_FINALISATION) {
		warn("Skipping finalization!");
		return true;
	}

	int64_t data_end = serializer_get_pos(s);

	/* ---------------------------------------- */
	/* Write full moov box                      */

	/* Use array serializer for moov data as this will do a lot
	 * of seeks to write size values of variable-size boxes. */
	struct serializer fs;
	struct array_output_data ao;
	array_output_serializer_init(&fs, &ao);

	mp4_write_moov(mux, &fs, &ao, false);
	s_write(s, ao.bytes.array, ao.bytes.num);
	info("Full moov size: %zu KiB", ao.bytes.num / 1024);

	array_output_serializer_free(&ao);

	/* ---------------------------------------- */
	/* Overwrite file header (ftyp + free/moov) */

	serializer_seek(s, 0, SERIALIZE_SEEK_START);
	mp4_write_ftyp(mux, false);

	size_t data_size = (size_t)data_end - (size_t)mux->placeholder_offset;
	serializer_seek(s, (int64_t)mux->placeholder_offset, SERIALIZE_SEEK_START);

	/* If data is more than 4 GiB the mdat header becomes 16 bytes, hence
	 * why we create a 16-byte placeholder "free" box at the start. */
	if (data_size > UINT32_MAX) {
		s_wb32(s, 1); // 1 = use "largesize" field instead
		s_write(s, "mdat", 4);
		s_wb64(s, data_size); // largesize (64-bit)
	} else {
		s_wb32(s, (uint32_t)data_size);
		s_write(s, "mdat", 4);
	}

	info("Final mdat size: %zu KiB", data_size / 1024);
	return true;
}

/* File-local macros: keep them out of the next source of a unity build. */
#undef do_log
#undef MAX_TRACKS

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef warn
#undef info
