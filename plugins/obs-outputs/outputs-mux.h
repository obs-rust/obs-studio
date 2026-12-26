/* The packet writers of obs-outputs the Rust port owns (#7692). The hybrid
 * build links rust/obs-outputs-plugin for these; the C backend links the C
 * reference (outputs-mux-c-reference.c.h). They only turn values into bytes:
 * the libobs queries, the allocation and the file I/O stay in their callers.
 *
 * Every function returns the size of what it writes, and writes it only if
 * `capacity` is at least that. `out` may be NULL if `capacity` is 0. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* What a tag adds to its packet's data at most. */
#define OBS_OUTPUTS_FLV_TAG_OVERHEAD 32

/* What a tag needs of a struct encoder_packet. */
struct obs_outputs_flv_packet {
	const uint8_t *data; /* `size` bytes, or NULL */
	size_t size;
	int64_t pts;
	int64_t dts;
	int32_t timebase_den; /* not 0 */
	int32_t dts_offset;   /* milliseconds, taken off the packet's time */
	bool video;           /* else audio */
	bool keyframe;
};

/* PACKETTYPE_* and AUDIO_PACKETTYPE_* of enhanced FLV */
#define OBS_OUTPUTS_FLV_SEQUENCE_START 0
#define OBS_OUTPUTS_FLV_FRAMES 1
#define OBS_OUTPUTS_FLV_SEQUENCE_END 2

/* The FLV version 1 tag of an H.264 or AAC packet. 0 for an empty packet. */
size_t obs_outputs_flv_tag(const struct obs_outputs_flv_packet *packet, bool is_header, uint8_t *out, size_t capacity);

/* The enhanced FLV tag of a packet; a `track` above 0 makes it a multitrack
 * tag. `codec` is an enum video_id_t or audio_id_t (flv-mux.h). An empty audio
 * packet has no tag (0); an empty video packet does. */
size_t obs_outputs_flv_tag_ex(const struct obs_outputs_flv_packet *packet, uint32_t codec, uint32_t kind, size_t track,
			      uint8_t *out, size_t capacity);

struct obs_outputs_flv_color {
	int32_t bits_per_raw_sample;
	int32_t transfer;
	int32_t space;
	int32_t min_luminance;
	int32_t max_luminance; /* 0: no mastering display */
	uint8_t primaries;
};

/* The enhanced FLV metadata tag of a video track. */
size_t obs_outputs_flv_color_metadata(uint32_t codec, const struct obs_outputs_flv_color *color, size_t track,
				      uint8_t *out, size_t capacity);

struct obs_outputs_flv_meta {
	double width;
	double height;
	double video_codec_id;
	double video_bitrate;
	double frame_rate;
	double audio_bitrate;
	double audio_sample_rate;
	size_t audio_channels;
	const char *encoder;
};

/* The onMetaData tag, after the FLV file header if `write_header`. */
size_t obs_outputs_flv_meta_data(const struct obs_outputs_flv_meta *meta, bool write_header, uint8_t *out,
				 size_t capacity);

/* Where the duration and file size are in a file that starts with
 * obs_outputs_flv_meta_data(), and what replaces them when it ends. */
#define OBS_OUTPUTS_FLV_FILE_INFO_OFFSET 58
size_t obs_outputs_flv_file_info(int64_t duration_ms, int64_t size, uint8_t *out, size_t capacity);

/* What an HEVC or AV1 header adds to its input at most. */
#define OBS_OUTPUTS_CODEC_HEADER_OVERHEAD 40

/* The HEVC decoder configuration record (hvcC) of the parameter sets and SEI
 * in Annex B `data`. Data without a start code is copied. `*has_header` is
 * false if there is no record: nothing is written then, and the result is not
 * its size but what obs_parse_hevc_header() returns in that case. */
size_t obs_outputs_hevc_header(const uint8_t *data, size_t size, uint8_t *out, size_t capacity, bool *has_header);

/* The AV1 codec configuration record (av1C) of the OBUs in `data`. Data that
 * is a record already is copied. 0 if there is no record. */
size_t obs_outputs_av1_header(const uint8_t *data, size_t size, uint8_t *out, size_t capacity);

/* The OBUs of an AV1 packet that an output keeps, at most `size` bytes. Raises
 * `*keyframe` and `*priority` to what its frames say, also if `out` is too
 * small. */
size_t obs_outputs_av1_packet(const uint8_t *data, size_t size, bool *keyframe, int32_t *priority, uint8_t *out,
			      size_t capacity);

/* ---- MP4 and MOV (mp4-mux.c.h) ---- */

/* An array of the muxer, or NULL and 0. */
struct obs_outputs_mp4_table {
	const void *array;
	size_t num;
};

/* What the boxes say about a track. Every pointer stays valid during the call. */
struct obs_outputs_mp4_track {
	int32_t type;  /* enum mp4_track_type, not TRACK_UNKNOWN */
	int32_t codec; /* enum mp4_codec */
	uint32_t track_id;
	uint32_t timebase_den;
	uint32_t timescale;
	uint32_t sample_size; /* of every sample, or 0 */
	uint64_t samples;
	uint64_t duration;
	int64_t first_pts;
	int64_t first_offset; /* composition offset of the first sample */
	bool needs_ctts;

	struct obs_outputs_mp4_table sample_sizes;     /* uint32_t */
	struct obs_outputs_mp4_table chunks;           /* struct chunk */
	struct obs_outputs_mp4_table deltas;           /* struct sample_delta */
	struct obs_outputs_mp4_table offsets;          /* struct sample_offset */
	struct obs_outputs_mp4_table sync_samples;     /* uint32_t */
	struct obs_outputs_mp4_table fragment_samples; /* struct fragment_sample */

	/* Only obs_outputs_mp4_moov() reads the rest. Video: */
	uint32_t width;
	uint32_t height;
	uint16_t primaries;
	uint16_t transfer;
	uint16_t matrix;
	bool full_range;
	bool hdr;
	float hdr_peak;      /* nits, if hdr */
	uint32_t prores_tag; /* four characters, the first in the high byte */

	/* Audio: */
	uint32_t channels;
	int32_t speakers;     /* enum speaker_layout */
	uint32_t sample_rate; /* of the audio output */
	uint32_t frame_size;
	uint32_t bitrate; /* bit/s */

	/* The contents of avcC, hvcC or av1C, or an audio encoder's extra data.
	 * With a NULL config, the box still announces config_size, so the C side
	 * never leaves it NULL for an unusable header (#7862). */
	bool has_config;
	const uint8_t *config;
	size_t config_size;

	/* or NULL */
	const char *name;
	const char *encoder_id;
	const char *settings; /* JSON */
};

enum obs_outputs_mp4_warning {
	OBS_OUTPUTS_MP4_DURATION_TOO_LARGE,
	OBS_OUTPUTS_MP4_SAMPLE_RATE_TOO_HIGH,
	OBS_OUTPUTS_MP4_NO_ISO_LAYOUT, /* value: enum speaker_layout */
	OBS_OUTPUTS_MP4_NO_MOV_LAYOUT,
	OBS_OUTPUTS_MP4_TOO_MANY_SAMPLES, /* value: track_id */
};

typedef void (*obs_outputs_mp4_warn_t)(void *param, int32_t warning, uint32_t value);

struct obs_outputs_mp4_movie {
	bool mov;                /* FLAVOR_MOV, else FLAVOR_MP4 */
	bool use_mdta;           /* MP4_USE_MDTA_KEY_VALUE */
	bool write_encoder_info; /* MP4_WRITE_ENCODER_INFO */
	bool negative_cts;       /* MP4_USE_NEGATIVE_CTS */
	uint64_t creation_time;
	uint32_t next_track_id;
	uint32_t fragments_written;
	const char *tool; /* program and version */
	const struct obs_outputs_mp4_track *tracks;
	size_t num_tracks;
	const struct obs_outputs_mp4_track *chapters; /* or NULL */
	obs_outputs_mp4_warn_t warn;                  /* or NULL */
	void *warn_param;
};

/* These write as much as fits and return the size of all of it. If that is more
 * than `capacity`, the bytes are of no use and nothing was warned about. */

/* The whole file type box, at most OBS_OUTPUTS_MP4_FTYP_SIZE bytes. */
#define OBS_OUTPUTS_MP4_FTYP_SIZE 64
size_t obs_outputs_mp4_ftyp(const struct obs_outputs_mp4_movie *movie, bool fragmented, uint8_t *out, size_t capacity);

/* What follows the 8-byte header of the movie box. A `fragmented` one precedes
 * the samples and has empty tables. */
size_t obs_outputs_mp4_moov(const struct obs_outputs_mp4_movie *movie, bool fragmented, uint8_t *out, size_t capacity);

/* What follows the 8-byte header of a movie fragment box at `moof_start` in the
 * file, for the fragment_samples of the tracks. */
size_t obs_outputs_mp4_moof(const struct obs_outputs_mp4_movie *movie, uint64_t moof_start, uint8_t *out,
			    size_t capacity);

#ifdef __cplusplus
}
#endif
