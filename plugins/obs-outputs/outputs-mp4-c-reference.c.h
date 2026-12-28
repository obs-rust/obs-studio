#include "plugins/obs-outputs/build/obs-outputs-mp4-c-reference.pch.h"

/* The C backend's outputs-mux.h for MP4: the original box writers of
 * mp4-mux.c.h (#7692), verbatim. Their struct mp4_mux gets the described tables,
 * and what they ask libobs for comes from the description: a track stands for
 * its encoder, the encoder's settings, and its audio and video output.
 *
 * The differential oracle uses the same file. */

static const struct obs_outputs_mp4_track *mp4_c_track(const void *handle)
{
	return handle;
}

static bool mp4_c_extra_data(const obs_encoder_t *enc, uint8_t **data, size_t *size)
{
	const struct obs_outputs_mp4_track *track = mp4_c_track(enc);

	if (track->has_config) {
		*data = (uint8_t *)(uintptr_t)track->config;
		*size = track->config_size;
	}
	return track->has_config;
}

/* The described config is parsed already. */
static size_t mp4_c_parse_header(uint8_t **header, const uint8_t *data, size_t size)
{
	if (data && size)
		*header = bmemdup(data, size);
	return size;
}

static obs_data_t *mp4_c_settings(const obs_encoder_t *enc)
{
	const struct obs_outputs_mp4_track *track = mp4_c_track(enc);
	const bool has_settings = track->settings || track->bitrate || track->codec == MP4_CODEC_PRORES;

	return has_settings ? (obs_data_t *)(uintptr_t)enc : NULL;
}

static int64_t mp4_c_get_int(const obs_data_t *settings, const char *name)
{
	const struct obs_outputs_mp4_track *track = mp4_c_track(settings);

	/* the original multiplies the bitrate */
	return strcmp(name, "bitrate") == 0 ? track->bitrate / 1000 : track->prores_tag;
}

static void mp4_c_colour_information(const obs_encoder_t *enc, uint16_t *pri, uint16_t *trc, uint16_t *spc,
				     uint8_t *full_range)
{
	const struct obs_outputs_mp4_track *track = mp4_c_track(enc);

	*pri = track->primaries;
	*trc = track->transfer;
	*spc = track->matrix;
	*full_range = track->full_range;
}

/* The original asks only whether this is HDR. */
static const struct video_output_info *mp4_c_video_info(const video_t *video, struct video_output_info *info)
{
	info->colorspace = mp4_c_track(video)->hdr ? VIDEO_CS_2100_PQ : VIDEO_CS_709;
	return info;
}

static const struct audio_output_info *mp4_c_audio_info(const audio_t *audio, struct audio_output_info *info)
{
	info->speakers = (enum speaker_layout)mp4_c_track(audio)->speakers;
	return info;
}

/* The metadata has one item, the program. */
struct mp4_c_item {
	const char *text;
	bool is_program;
};

static void mp4_c_warn(const struct obs_outputs_mp4_movie *movie, const char *format, ...)
{
	static const struct {
		const char *start;
		enum obs_outputs_mp4_warning warning;
		bool has_value;
	} warnings[] = {
		{"Duration", OBS_OUTPUTS_MP4_DURATION_TOO_LARGE, false},
		{"Sample rate", OBS_OUTPUTS_MP4_SAMPLE_RATE_TOO_HIGH, false},
		{"No ISO", OBS_OUTPUTS_MP4_NO_ISO_LAYOUT, true},
		{"No valid", OBS_OUTPUTS_MP4_NO_MOV_LAYOUT, false},
		{"Track", OBS_OUTPUTS_MP4_TOO_MANY_SAMPLES, true},
	};
	va_list args;

	va_start(args, format);
	for (size_t i = 0; i < sizeof(warnings) / sizeof(warnings[0]); i++) {
		if (movie->warn && strncmp(format, warnings[i].start, strlen(warnings[i].start)) == 0)
			movie->warn(movie->warn_param, (int32_t)warnings[i].warning,
				    warnings[i].has_value ? va_arg(args, uint32_t) : 0);
	}
	va_end(args);
}

/* obs_output_t stands for the movie. */
static const struct obs_outputs_mp4_movie *mp4_c_movie(const struct mp4_mux *mux)
{
	return (const void *)mux->output;
}

/* "OBS Studio (version)" without what the original puts around the version */
static const char *mp4_c_version(const struct mp4_mux *mux, char *version, size_t size)
{
	const char *tool = mp4_c_movie(mux)->tool;
	const size_t before = strlen("OBS Studio (");
	size_t len = strlen(tool);

	assert(len > before);
	len -= before + 1;
	if (len >= size)
		len = size - 1;
	memcpy(version, tool + before, len);
	version[len] = 0;
	return version;
}

#define warn(...) mp4_c_warn(mp4_c_movie(mux), __VA_ARGS__)
#define get_colour_information mp4_c_colour_information
#define obs_encoder_get_width(enc) (mp4_c_track(enc)->width)
#define obs_encoder_get_height(enc) (mp4_c_track(enc)->height)
#define obs_encoder_get_name(enc) (mp4_c_track(enc)->name)
#define obs_encoder_get_id(enc) (mp4_c_track(enc)->encoder_id)
#define obs_encoder_get_frame_size(enc) ((size_t)mp4_c_track(enc)->frame_size)
#define obs_encoder_get_extra_data mp4_c_extra_data
#define obs_encoder_get_settings mp4_c_settings
#define obs_encoder_video(enc) ((video_t *)(enc))
#define obs_encoder_audio(enc) ((audio_t *)(enc))
#define obs_parse_avc_header mp4_c_parse_header
#define obs_parse_hevc_header mp4_c_parse_header
#define obs_parse_av1_header mp4_c_parse_header
#define video_output_get_info(video) mp4_c_video_info((video), &(struct video_output_info){0})
#define audio_output_get_info(audio) mp4_c_audio_info((audio), &(struct audio_output_info){0})
#define audio_output_get_channels(audio) ((size_t)mp4_c_track(audio)->channels)
#define audio_output_get_sample_rate(audio) (mp4_c_track(audio)->sample_rate)
#define obs_get_video_hdr_nominal_peak_level() (mp4_c_track(enc)->hdr_peak)
#define obs_get_version_string() mp4_c_version(mux, (char[1024]){0}, 1024)
#define obs_data_get_int mp4_c_get_int
#define obs_data_get_json_with_defaults(settings) (mp4_c_track(settings)->settings)
#define obs_data_release(data) ((void)(data))
#define obs_data_create() ((obs_data_t *)&(struct mp4_c_item){0})
#define obs_data_set_string(data, name, value) (((struct mp4_c_item *)(data))->text = (value))
#define obs_data_first(data) ((obs_data_item_t *)(data))
#define obs_data_item_next(item) (*(item) = NULL)
#define obs_data_item_get_name(item) ((void)(item), "tool")
#define obs_data_item_get_string(item) (((struct mp4_c_item *)(item))->text)

#include "rust/obs-c-oracle/legacy/obs-outputs-mp4-boxes.inc"

#undef warn
#undef get_colour_information
#undef obs_encoder_get_width
#undef obs_encoder_get_height
#undef obs_encoder_get_name
#undef obs_encoder_get_id
#undef obs_encoder_get_frame_size
#undef obs_encoder_get_extra_data
#undef obs_encoder_get_settings
#undef obs_encoder_video
#undef obs_encoder_audio
#undef obs_parse_avc_header
#undef obs_parse_hevc_header
#undef obs_parse_av1_header
#undef video_output_get_info
#undef audio_output_get_info
#undef audio_output_get_channels
#undef audio_output_get_sample_rate
#undef obs_get_video_hdr_nominal_peak_level
#undef obs_get_version_string
#undef obs_data_get_int
#undef obs_data_get_json_with_defaults
#undef obs_data_release
#undef obs_data_create
#undef obs_data_set_string
#undef obs_data_first
#undef obs_data_item_next
#undef obs_data_item_get_name
#undef obs_data_item_get_string

/* A described array as a darray that nothing grows or frees */
#define BORROW(da_, table)                                      \
	do {                                                    \
		(da_).da.array = (void *)(uintptr_t)(table).array; \
		(da_).num = (da_).capacity = (table).num;       \
	} while (false)

static void mp4_c_borrow_track(struct mp4_track *out, const struct obs_outputs_mp4_track *track,
			       struct encoder_packet *first)
{
	out->type = (enum mp4_track_type)track->type;
	out->codec = (enum mp4_codec)track->codec;
	out->track_id = (uint8_t)track->track_id;
	out->samples = track->samples;
	out->duration = track->duration;
	out->encoder = (obs_encoder_t *)(uintptr_t)track;
	out->timebase_den = track->timebase_den;
	out->timescale = track->timescale;
	out->first_pts = track->first_pts;
	out->sample_size = track->sample_size;
	out->needs_ctts = track->needs_ctts;
	BORROW(out->sample_sizes, track->sample_sizes);
	BORROW(out->chunks, track->chunks);
	BORROW(out->deltas, track->deltas);
	BORROW(out->offsets, track->offsets);
	BORROW(out->sync_samples, track->sync_samples);
	BORROW(out->fragment_samples, track->fragment_samples);

	if (!track->offsets.num) {
		first->pts = track->first_offset;
		out->packets.data = first;
		out->packets.size = out->packets.capacity = sizeof(*first);
	}
}

#undef BORROW

enum mp4_c_box {
	MP4_C_FTYP,
	MP4_C_MOOV,
	MP4_C_MOOF,
};

static size_t mp4_c_write(const struct obs_outputs_mp4_movie *movie, enum mp4_c_box box, bool fragmented,
			  uint64_t moof_start, uint8_t *out, size_t capacity)
{
	const size_t header = box == MP4_C_FTYP ? 0 : 8;
	struct serializer s;
	struct array_output_data data;
	struct mp4_mux mux = {
		.output = (obs_output_t *)(uintptr_t)movie,
		.serializer = &s,
		.flavor = movie->mov ? FLAVOR_MOV : FLAVOR_MP4,
		.flags = (enum mp4_mux_flags)((movie->use_mdta ? MP4_USE_MDTA_KEY_VALUE : 0) |
					      (movie->write_encoder_info ? MP4_WRITE_ENCODER_INFO : 0) |
					      (movie->negative_cts ? MP4_USE_NEGATIVE_CTS : 0)),
		.fragments_written = movie->fragments_written,
		.creation_time = movie->creation_time,
		.track_ctr = (uint8_t)(movie->next_track_id - 1),
	};
	struct encoder_packet *first = bzalloc(sizeof(*first) * (movie->num_tracks + 1));
	struct mp4_track chapters = {0};

	da_resize(mux.tracks, movie->num_tracks);
	for (size_t i = 0; i < movie->num_tracks; i++) {
		memset(&mux.tracks.array[i], 0, sizeof(mux.tracks.array[i]));
		mp4_c_borrow_track(&mux.tracks.array[i], &movie->tracks[i], &first[i]);
	}
	if (movie->chapters) {
		mp4_c_borrow_track(&chapters, movie->chapters, &first[movie->num_tracks]);
		mux.chapter_track = &chapters;
	}

	array_output_serializer_init(&s, &data);
	if (box == MP4_C_FTYP)
		mp4_write_ftyp(&mux, fragmented);
	else if (box == MP4_C_MOOV)
		mp4_write_moov(&mux, fragmented);
	else
		mp4_write_moof(&mux, (int64_t)moof_start);

	const size_t size = data.bytes.num - header;
	if (size && size <= capacity)
		memcpy(out, data.bytes.array + header, size);
	array_output_serializer_free(&data);
	da_free(mux.tracks);
	bfree(first);
	return size;
}

size_t obs_outputs_mp4_ftyp(const struct obs_outputs_mp4_movie *movie, bool fragmented, uint8_t *out, size_t capacity)
{
	return mp4_c_write(movie, MP4_C_FTYP, fragmented, 0, out, capacity);
}

size_t obs_outputs_mp4_moov(const struct obs_outputs_mp4_movie *movie, bool fragmented, uint8_t *out, size_t capacity)
{
	return mp4_c_write(movie, MP4_C_MOOV, fragmented, 0, out, capacity);
}

size_t obs_outputs_mp4_moof(const struct obs_outputs_mp4_movie *movie, uint64_t moof_start, uint8_t *out,
			    size_t capacity)
{
	return mp4_c_write(movie, MP4_C_MOOF, false, moof_start, out, capacity);
}
