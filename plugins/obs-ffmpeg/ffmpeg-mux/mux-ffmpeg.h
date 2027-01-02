/* What the Rust helper (rust/obs-mux-helper, #7693) needs from FFmpeg and the
 * C library. Private to this executable, not an API: each function is one step
 * of the original helper, so the FFmpeg layouts and the C runtime's FILE stay
 * in C while Rust decides the steps. The structs and constants are mirrored in
 * rust/obs-mux-helper-plugin/src/ffi.rs. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct obs_mux_video {
	const char *codec;
	int32_t bit_rate;
	int32_t width;
	int32_t height;
	int32_t color_primaries;
	int32_t color_trc;
	int32_t colorspace;
	int32_t color_range;
	int32_t chroma_sample_location;
	int32_t max_luminance;
	int32_t fps_num;
	int32_t fps_den;
	int32_t codec_tag;
};

struct obs_mux_audio {
	const char *codec;
	const char *name;
	int32_t bit_rate;
	int32_t sample_rate;
	int32_t frame_size;
	int32_t initial_padding;
	int32_t channels;
};

struct obs_mux_packet {
	int64_t pts;
	int64_t dts;
	int32_t stream;
	int32_t size;
	int32_t time_base_num;
	int32_t time_base_den;
	bool keyframe;
};

/* One file of an HLS stream. */
struct obs_mux_file {
	const char *url;
	const char *method;
	/* NULL: none. */
	const char *user_agent;
	const uint8_t *data;
	size_t size;
};

/* An FFmpeg error is negative and never one of these. */
#define OBS_MUX_NO_MUXER 1
#define OBS_MUX_NO_PACKET 1
/* From the functions that add a stream. */
#define OBS_MUX_NO_DESCRIPTOR -1
#define OBS_MUX_NO_ENCODER -2
#define OBS_MUX_NO_STREAM -3

struct AVBufferRef;
struct AVDictionary;
struct AVFormatContext;

typedef int (*obs_mux_write_t)(void *opaque, const uint8_t *data, int size);
typedef int64_t (*obs_mux_seek_t)(void *opaque, int64_t offset, int whence);
/* Waits until everything written is in the file. */
typedef bool (*obs_mux_sync_t)(void *opaque);
/* Sends one file. `file` is only valid during the call. */
typedef void (*obs_mux_upload_t)(void *opaque, const struct obs_mux_file *file);

void obs_mux_stdio_init(void);
void obs_mux_print(bool error, const char *text, size_t size);
/* Room for `size` bytes with the terminator. */
void obs_mux_error_text(int error, char *text, size_t size);
/* FFmpeg's messages: only a build with ENABLE_FFMPEG_MUX_DEBUG prints them. */
void obs_mux_log_init(const char *stream_key);
void obs_mux_network_init(void);

int obs_mux_output_new(bool mpegts, const char *file, struct AVFormatContext **output);
/* Closes a network connection too. */
void obs_mux_output_free(struct AVFormatContext *output, bool network);
bool obs_mux_output_needs_file(const struct AVFormatContext *output);
int obs_mux_output_add_video(struct AVFormatContext *output, const struct obs_mux_video *video,
			     const uint8_t *extradata, int extradata_size);
int obs_mux_output_add_audio(struct AVFormatContext *output, const struct obs_mux_audio *audio,
			     const uint8_t *extradata, int extradata_size);
bool obs_mux_output_set_writer(struct AVFormatContext *output, void *opaque, obs_mux_write_t write, obs_mux_seek_t seek,
			       obs_mux_sync_t sync);
/* For a muxer that opens its files itself, at HTTP addresses: each file is
 * written to memory, and goes to `upload` when the muxer closes it. */
void obs_mux_output_set_uploader(struct AVFormatContext *output, void *opaque, obs_mux_upload_t upload);
int obs_mux_output_open_network(struct AVFormatContext *output, const char *url);
/* Takes and frees `settings`, which may be NULL. */
int obs_mux_output_write_header(struct AVFormatContext *output, struct AVDictionary *settings);
int obs_mux_output_write_packet(struct AVFormatContext *output, struct AVBufferRef *buffer,
				const struct obs_mux_packet *packet);
/* Writes the packets FFmpeg still holds. The trailer would do it too, but
 * return the first error of either. */
int obs_mux_output_write_held(struct AVFormatContext *output);
int obs_mux_output_write_trailer(struct AVFormatContext *output);

/* A connection that the next file uses again. NULL without memory. */
void *obs_mux_http_new(void);
void obs_mux_http_free(void *http);
/* Sends `file` and waits for the answer, `limit_ms` in all. On failure, `reason`
 * gets a text without the address. */
bool obs_mux_http_send(void *http, const struct obs_mux_file *file, int32_t limit_ms, char *reason, size_t reason_size);

int obs_mux_settings_parse(const char *text, struct AVDictionary **settings);
/* The entry after `previous` (NULL: the first), or NULL. */
const void *obs_mux_settings_next(const struct AVDictionary *settings, const void *previous, const char **key,
				  const char **value);
void obs_mux_settings_free(struct AVDictionary *settings);

/* `size` zero bytes. */
struct AVBufferRef *obs_mux_buffer_new(size_t size);
void obs_mux_buffer_free(struct AVBufferRef *buffer);
size_t obs_mux_buffer_size(const struct AVBufferRef *buffer);
/* NULL while there is another reference. */
uint8_t *obs_mux_buffer_data(struct AVBufferRef *buffer);

/* A `FILE *`. On failure, `reason` gets the system's error text. */
void *obs_mux_file_create(const char *path, char *reason, size_t reason_size);
void obs_mux_file_seek(void *file, int64_t offset);
bool obs_mux_file_write(void *file, const uint8_t *data, size_t size, char *reason, size_t reason_size);
bool obs_mux_file_flush(void *file, char *reason, size_t reason_size);
/* Closes `file` also when it fails. */
bool obs_mux_file_close(void *file, char *reason, size_t reason_size);
