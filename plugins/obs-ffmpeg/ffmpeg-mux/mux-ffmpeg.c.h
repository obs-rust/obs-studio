/*
 * Copyright (c) 2023 Lain Bailey <lain@obsproject.com>
 *
 * Permission to use, copy, modify, and distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
 * WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
 * MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
 * ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
 * WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
 * ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
 * OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
 */

#include "plugins/obs-ffmpeg/ffmpeg-mux/build/ffmpeg-mux-adapter.pch.h"

/* The adapter mux-ffmpeg.h describes. The original helper is ffmpeg-mux.c.h,
 * which the C backend and the C reference of the parity test compile. */

#define AVIO_BUFFER_SIZE 65536

/* host.rs repeats them. */
_Static_assert(AVERROR_INVALIDDATA == -0x41444e49, "INVALID_DATA");
_Static_assert(AVERROR(EINVAL) == -22, "INVALID_ARGUMENT");
_Static_assert(AV_INPUT_BUFFER_PADDING_SIZE == 64, "PADDING");
_Static_assert(SEEK_SET == 0 && SEEK_CUR == 1 && AVSEEK_FORCE == 0x20000, "whence");

/* ------------------------------------------------------------------------- */

void obs_mux_stdio_init(void)
{
	setvbuf(stderr, NULL, _IONBF, 0);
}

void obs_mux_print(bool error, const char *text, size_t size)
{
	fwrite(text, 1, size, error ? stderr : stdout);
}

void obs_mux_error_text(int error, char *text, size_t size)
{
	av_strerror(error, text, size);
}

#ifdef ENABLE_FFMPEG_MUX_DEBUG
#define ANSI_COLOR_RED "\x1b[0;91m"
#define ANSI_COLOR_MAGENTA "\x1b[0;95m"
#define ANSI_COLOR_RESET "\x1b[0m"

/* One argument of the process, so it is never freed. */
static char *log_stream_key;

static void log_ffmpeg(void *param, int level, const char *format, va_list args)
{
	char out_buffer[4096];
	struct dstr out = {0};

	UNUSED_PARAMETER(param);
	vsnprintf(out_buffer, sizeof(out_buffer), format, args);
	dstr_copy(&out, out_buffer);
	if (log_stream_key && *log_stream_key)
		dstr_replace(&out, log_stream_key, "{stream_key}");

	switch (level) {
	case AV_LOG_INFO:
		fprintf(stdout, "info: [ffmpeg_muxer] %s", out.array);
		fflush(stdout);
		break;

	case AV_LOG_WARNING:
		fprintf(stdout, "%swarning: [ffmpeg_muxer] %s%s", ANSI_COLOR_MAGENTA, out.array, ANSI_COLOR_RESET);
		fflush(stdout);
		break;

	case AV_LOG_ERROR:
		fprintf(stderr, "%serror: [ffmpeg_muxer] %s%s", ANSI_COLOR_RED, out.array, ANSI_COLOR_RESET);
		fflush(stderr);
	}

	dstr_free(&out);
}
#else
static void log_ffmpeg(void *param, int level, const char *format, va_list args)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(level);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(args);
}
#endif

void obs_mux_log_init(const char *stream_key)
{
#ifdef ENABLE_FFMPEG_MUX_DEBUG
	if (!log_stream_key)
		log_stream_key = bstrdup(stream_key);
#else
	UNUSED_PARAMETER(stream_key);
#endif
	av_log_set_callback(log_ffmpeg);
}

void obs_mux_network_init(void)
{
	avformat_network_init();
}

/* ------------------------------------------------------------------------- */

int obs_mux_output_new(bool mpegts, const char *file, struct AVFormatContext **output)
{
	const AVOutputFormat *format = mpegts ? av_guess_format("mpegts", NULL, "video/M2PT")
					      : av_guess_format(NULL, file, NULL);
	*output = NULL;
	if (!format)
		return OBS_MUX_NO_MUXER;

#ifdef ENABLE_FFMPEG_MUX_DEBUG
	printf("info: Output format name and long_name: %s, %s\n", format->name ? format->name : "unknown",
	       format->long_name ? format->long_name : "unknown");
#endif

	const int ret = avformat_alloc_output_context2(output, format, NULL, file);
	return ret < 0 ? ret : 0;
}

/* FFmpeg's own io_open and io_close2, the caller's sync, and what it syncs: the output that
 * is open now. */
static int (*open_file)(AVFormatContext *, AVIOContext **, const char *, int, AVDictionary **);
static int (*close_file)(AVFormatContext *, AVIOContext *);
static obs_mux_sync_t sync_writer;
static AVIOContext *synced;

/* A file of an HLS stream that the muxer has open. */
struct open_upload {
	struct open_upload *next;
	AVIOContext *pb;
	char *url;
	char *method;
	char *user_agent;
};

static struct open_upload *open_uploads;
static obs_mux_upload_t send_upload;
static void *send_upload_opaque;

static void free_upload(struct open_upload *upload)
{
	av_free(upload->url);
	av_free(upload->method);
	av_free(upload->user_agent);
	av_free(upload);
}

/* FFmpeg's strings are in its own memory, and a copy of NULL is NULL. */
static char *copy_option(AVDictionary **options, const char *key)
{
	const AVDictionaryEntry *entry = options ? av_dict_get(*options, key, NULL, 0) : NULL;
	return entry ? av_strdup(entry->value) : NULL;
}

static int open_upload(AVFormatContext *output, AVIOContext **pb, const char *url, int flags, AVDictionary **options)
{
	if (!(flags & AVIO_FLAG_WRITE) || strncmp(url, "http", 4) != 0)
		return open_file(output, pb, url, flags, options);

	struct open_upload *upload = av_mallocz(sizeof(*upload));
	if (!upload)
		return AVERROR(ENOMEM);

	upload->url = av_strdup(url);
	upload->method = copy_option(options, "method");
	upload->user_agent = copy_option(options, "user_agent");
	const int ret = upload->url ? avio_open_dyn_buf(&upload->pb) : AVERROR(ENOMEM);
	if (ret < 0) {
		free_upload(upload);
		return ret;
	}

	upload->next = open_uploads;
	open_uploads = upload;
	*pb = upload->pb;
	return 0;
}

/* Always succeeds: after an error the muxer would send the file again, in the
 * time of the next one. */
static int close_upload(AVFormatContext *output, AVIOContext *pb)
{
	struct open_upload **link = &open_uploads;
	while (*link && (*link)->pb != pb)
		link = &(*link)->next;

	struct open_upload *const upload = *link;
	if (!upload)
		return close_file(output, pb);
	*link = upload->next;

	uint8_t *data = NULL;
	const int size = avio_close_dyn_buf(pb, &data);
	const struct obs_mux_file file = {
		.url = upload->url,
		.method = upload->method ? upload->method : "PUT",
		.user_agent = upload->user_agent,
		.data = data,
		.size = size > 0 ? (size_t)size : 0,
	};
	send_upload(send_upload_opaque, &file);
	av_free(data);
	free_upload(upload);
	return 0;
}

void obs_mux_output_set_uploader(struct AVFormatContext *output, void *opaque, obs_mux_upload_t upload)
{
	open_file = output->io_open;
	close_file = output->io_close2;
	send_upload = upload;
	send_upload_opaque = opaque;
	output->io_open = open_upload;
	output->io_close2 = close_upload;
}

void obs_mux_output_free(struct AVFormatContext *output, bool network)
{
	if (output->pb && !(output->oformat->flags & AVFMT_NOFILE)) {
		if (network) {
			avio_close(output->pb);
		} else {
			if (output->pb == synced)
				synced = NULL;
			av_free(output->pb->buffer);
			avio_context_free(&output->pb);
		}
	}
	avformat_free_context(output);
}

bool obs_mux_output_needs_file(const struct AVFormatContext *output)
{
	return !(output->oformat->flags & AVFMT_NOFILE);
}

/* A new stream with its parameters' context, which the caller frees with
 * avcodec_free_context(). */
static AVStream *new_stream(struct AVFormatContext *output, enum AVMediaType type, enum AVCodecID id,
			    const uint8_t *extradata, int extradata_size, AVCodecContext **p_context)
{
	AVCodecContext *context = avcodec_alloc_context3(NULL);
	if (!context)
		return NULL;

	context->codec_type = type;
	context->codec_id = id;
	if (extradata_size > 0) {
		context->extradata = av_mallocz((size_t)extradata_size + AV_INPUT_BUFFER_PADDING_SIZE);
		if (!context->extradata) {
			avcodec_free_context(&context);
			return NULL;
		}
		memcpy(context->extradata, extradata, (size_t)extradata_size);
		context->extradata_size = extradata_size;
	}
	if (output->oformat->flags & AVFMT_GLOBALHEADER)
		context->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;

	AVStream *stream = avformat_new_stream(output, NULL);
	if (!stream) {
		avcodec_free_context(&context);
		return NULL;
	}

	stream->id = (int)(output->nb_streams - 1);
	*p_context = context;
	return stream;
}

static void add_hdr_metadata(AVCodecParameters *params, int max_luminance)
{
	size_t content_size;
	AVContentLightMetadata *const content = av_content_light_metadata_alloc(&content_size);
	if (content) {
		content->MaxCLL = (unsigned int)max_luminance;
		content->MaxFALL = (unsigned int)max_luminance;
		if (!av_packet_side_data_add(&params->coded_side_data, &params->nb_coded_side_data,
					     AV_PKT_DATA_CONTENT_LIGHT_LEVEL, content, content_size, 0))
			av_free(content);
	}

	AVMasteringDisplayMetadata *const mastering = av_mastering_display_metadata_alloc();
	if (mastering) {
		mastering->display_primaries[0][0] = av_make_q(17, 25);
		mastering->display_primaries[0][1] = av_make_q(8, 25);
		mastering->display_primaries[1][0] = av_make_q(53, 200);
		mastering->display_primaries[1][1] = av_make_q(69, 100);
		mastering->display_primaries[2][0] = av_make_q(3, 20);
		mastering->display_primaries[2][1] = av_make_q(3, 50);
		mastering->white_point[0] = av_make_q(3127, 10000);
		mastering->white_point[1] = av_make_q(329, 1000);
		mastering->min_luminance = av_make_q(0, 1);
		mastering->max_luminance = av_make_q(max_luminance, 1);
		mastering->has_primaries = 1;
		mastering->has_luminance = 1;
		if (!av_packet_side_data_add(&params->coded_side_data, &params->nb_coded_side_data,
					     AV_PKT_DATA_MASTERING_DISPLAY_METADATA, mastering, sizeof(*mastering), 0))
			av_free(mastering);
	}
}

int obs_mux_output_add_video(struct AVFormatContext *output, const struct obs_mux_video *video,
			     const uint8_t *extradata, int extradata_size)
{
	const AVCodecDescriptor *codec = avcodec_descriptor_get_by_name(video->codec);
	if (!codec)
		return OBS_MUX_NO_DESCRIPTOR;

	AVCodecContext *context;
	AVStream *stream = new_stream(output, codec->type, codec->id, extradata, extradata_size, &context);
	if (!stream)
		return OBS_MUX_NO_STREAM;

	context->codec_tag = (uint32_t)video->codec_tag;
	context->bit_rate = (int64_t)video->bit_rate * 1000;
	context->width = video->width;
	context->height = video->height;
	context->coded_width = video->width;
	context->coded_height = video->height;
	/* The numbers are FFmpeg's own, sent by the plugin as int. */
	context->color_primaries = (enum AVColorPrimaries)video->color_primaries;
	context->color_trc = (enum AVColorTransferCharacteristic)video->color_trc;
	context->colorspace = (enum AVColorSpace)video->colorspace;
	context->color_range = (enum AVColorRange)video->color_range;
	context->chroma_sample_location = (enum AVChromaLocation)video->chroma_sample_location;
	context->time_base = (AVRational){video->fps_den, video->fps_num};

	stream->time_base = context->time_base;
	stream->avg_frame_rate = av_inv_q(context->time_base);

	avcodec_parameters_from_context(stream->codecpar, context);
	if (video->max_luminance > 0)
		add_hdr_metadata(stream->codecpar, video->max_luminance);

	avcodec_free_context(&context);
	return stream->id;
}

int obs_mux_output_add_audio(struct AVFormatContext *output, const struct obs_mux_audio *audio,
			     const uint8_t *extradata, int extradata_size)
{
	const AVCodecDescriptor *descriptor = avcodec_descriptor_get_by_name(audio->codec);
	if (!descriptor)
		return OBS_MUX_NO_DESCRIPTOR;

	const AVCodec *codec = avcodec_find_encoder(descriptor->id);
	if (!codec)
		return OBS_MUX_NO_ENCODER;

	AVCodecContext *context;
	AVStream *stream = new_stream(output, codec->type, codec->id, extradata, extradata_size, &context);
	if (!stream)
		return OBS_MUX_NO_STREAM;

	av_dict_set(&stream->metadata, "title", audio->name, 0);
	stream->time_base = (AVRational){1, audio->sample_rate};

	if (!(descriptor->props & AV_CODEC_PROP_LOSSLESS))
		context->bit_rate = (int64_t)audio->bit_rate * 1000;
	context->sample_rate = audio->sample_rate;
	if (!(codec->capabilities & AV_CODEC_CAP_VARIABLE_FRAME_SIZE))
		context->frame_size = audio->frame_size;
	context->time_base = stream->time_base;
	av_channel_layout_default(&context->ch_layout, audio->channels);
	/* FFmpeg's default for 5 channels is 5.0, OBS means 4.1. */
	if (audio->channels == 5)
		context->ch_layout = (AVChannelLayout)AV_CHANNEL_LAYOUT_4POINT1;
	/* So that players skip the priming samples. */
	context->initial_padding = audio->initial_padding;

	avcodec_parameters_from_context(stream->codecpar, context);
	avcodec_free_context(&context);
	return stream->id;
}

/* A muxer that moves the index to the front (movflags=faststart,
 * cues_to_front=1) reads the output file back to move the data behind it, so
 * all of the data must be there (#7970). A muxer may give io_open to an output
 * of its own, whose `pb` is not ours. */
static int open_synced_file(AVFormatContext *output, AVIOContext **pb, const char *url, int flags,
			    AVDictionary **options)
{
	if ((flags & AVIO_FLAG_READ) && synced && output->pb == synced) {
		avio_flush(synced);
		if (!sync_writer(synced->opaque))
			return AVERROR(EIO);
	}
	return open_file(output, pb, url, flags, options);
}

bool obs_mux_output_set_writer(struct AVFormatContext *output, void *opaque, obs_mux_write_t write, obs_mux_seek_t seek,
			       obs_mux_sync_t sync)
{
	unsigned char *buffer = av_malloc(AVIO_BUFFER_SIZE);
	if (!buffer)
		return false;

	output->pb = avio_alloc_context(buffer, AVIO_BUFFER_SIZE, 1, opaque, NULL, write, seek);
	if (!output->pb) {
		av_free(buffer);
		return false;
	}

	open_file = output->io_open;
	sync_writer = sync;
	synced = output->pb;
	output->io_open = open_synced_file;
	return true;
}

int obs_mux_output_open_network(struct AVFormatContext *output, const char *url)
{
	return avio_open(&output->pb, url, AVIO_FLAG_WRITE);
}

int obs_mux_output_write_header(struct AVFormatContext *output, struct AVDictionary *settings)
{
	/* With it the muxer keeps a file open to use its connection again, which
	 * obs_mux_http_send() does here. */
	if (output->io_open == open_upload)
		av_dict_set(&settings, "http_persistent", "0", 0);

	const int ret = avformat_write_header(output, &settings);
	av_dict_free(&settings);
	return ret;
}

int obs_mux_output_write_packet(struct AVFormatContext *output, struct AVBufferRef *buffer,
				const struct obs_mux_packet *info)
{
	const AVRational from = {info->time_base_num, info->time_base_den};
	const AVRational to = output->streams[info->stream]->time_base;
	const enum AVRounding round = AV_ROUND_NEAR_INF | AV_ROUND_PASS_MINMAX;

	AVPacket *packet = av_packet_alloc();
	if (!packet)
		return OBS_MUX_NO_PACKET;
	packet->buf = av_buffer_ref(buffer);
	if (!packet->buf) {
		av_packet_free(&packet);
		return OBS_MUX_NO_PACKET;
	}
	packet->data = buffer->data;
	packet->size = info->size;
	packet->stream_index = info->stream;
	packet->pts = av_rescale_q_rnd(info->pts, from, to, round);
	packet->dts = av_rescale_q_rnd(info->dts, from, to, round);
	packet->flags = info->keyframe ? AV_PKT_FLAG_KEY : 0;

	const int ret = av_interleaved_write_frame(output, packet);
	av_packet_free(&packet);
	return ret > 0 ? 0 : ret;
}

int obs_mux_output_write_held(struct AVFormatContext *output)
{
	return av_interleaved_write_frame(output, NULL);
}

int obs_mux_output_write_trailer(struct AVFormatContext *output)
{
	return av_write_trailer(output);
}

/* ------------------------------------------------------------------------- */

/* What is left of a file's data. */
struct upload_data {
	const uint8_t *data;
	size_t size;
	size_t position;
};

static size_t read_upload(char *buffer, size_t size, size_t count, void *opaque)
{
	struct upload_data *const file = opaque;
	const size_t left = file->size - file->position;
	const size_t length = size * count < left ? size * count : left;
	if (length)
		memcpy(buffer, file->data + file->position, length);
	file->position += length;
	return length;
}

/* curl starts again when the server had closed the connection meanwhile. */
static int seek_upload(void *opaque, curl_off_t offset, int origin)
{
	struct upload_data *const file = opaque;
	if (origin != SEEK_SET || offset < 0 || (uint64_t)offset > file->size)
		return CURL_SEEKFUNC_FAIL;
	file->position = (size_t)offset;
	return CURL_SEEKFUNC_OK;
}

static size_t ignore_answer(char *data, size_t size, size_t count, void *opaque)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(opaque);
	return size * count;
}

void *obs_mux_http_new(void)
{
	return curl_easy_init();
}

void obs_mux_http_free(void *http)
{
	curl_easy_cleanup(http);
}

bool obs_mux_http_send(void *http, const struct obs_mux_file *file, int32_t limit_ms, char *reason, size_t reason_size)
{
	CURL *const curl = http;
	struct upload_data data = {file->data, file->size, 0};

	/* Keeps the connection. */
	curl_easy_reset(curl);

	/* Without it curl first asks the server whether to send a large file. */
	struct curl_slist *headers = curl_slist_append(NULL, "Expect:");

	curl_easy_setopt(curl, CURLOPT_URL, file->url);
	curl_easy_setopt(curl, CURLOPT_UPLOAD, 1L);
	curl_easy_setopt(curl, CURLOPT_CUSTOMREQUEST, file->method);
	curl_easy_setopt(curl, CURLOPT_INFILESIZE_LARGE, (curl_off_t)file->size);
	curl_easy_setopt(curl, CURLOPT_READFUNCTION, read_upload);
	curl_easy_setopt(curl, CURLOPT_READDATA, &data);
	curl_easy_setopt(curl, CURLOPT_SEEKFUNCTION, seek_upload);
	curl_easy_setopt(curl, CURLOPT_SEEKDATA, &data);
	curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, ignore_answer);
	curl_easy_setopt(curl, CURLOPT_HTTPHEADER, headers);
	curl_easy_setopt(curl, CURLOPT_HTTP_VERSION, (long)CURL_HTTP_VERSION_1_1);
	curl_easy_setopt(curl, CURLOPT_NOSIGNAL, 1L);
	curl_easy_setopt(curl, CURLOPT_TIMEOUT_MS, (long)limit_ms);
	if (file->user_agent)
		curl_easy_setopt(curl, CURLOPT_USERAGENT, file->user_agent);
	curl_obs_set_revoke_setting(curl);

	const CURLcode code = curl_easy_perform(curl);
	curl_slist_free_all(headers);
	if (code != CURLE_OK) {
		snprintf(reason, reason_size, "%s", curl_easy_strerror(code));
		return false;
	}

	long status = 0;
	curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);
	if (status < 200 || status >= 300) {
		snprintf(reason, reason_size, "the server answered %ld", status);
		return false;
	}
	return true;
}

/* ------------------------------------------------------------------------- */

int obs_mux_settings_parse(const char *text, struct AVDictionary **settings)
{
	*settings = NULL;
	const int ret = av_dict_parse_string(settings, text, "=", " ", 0);
	if (ret)
		av_dict_free(settings);
	return ret;
}

const void *obs_mux_settings_next(const struct AVDictionary *settings, const void *previous, const char **key,
				  const char **value)
{
	const AVDictionaryEntry *entry = av_dict_iterate(settings, previous);
	if (entry) {
		*key = entry->key;
		*value = entry->value;
	}
	return entry;
}

void obs_mux_settings_free(struct AVDictionary *settings)
{
	av_dict_free(&settings);
}

/* ------------------------------------------------------------------------- */

static void free_buffer_data(void *opaque, uint8_t *data)
{
	UNUSED_PARAMETER(opaque);
	free(data);
}

struct AVBufferRef *obs_mux_buffer_new(size_t size)
{
	/* calloc() maps large blocks without touching them, so a damaged
	 * packet size costs no memory. */
	uint8_t *data = calloc(1, size);
	if (!data)
		return NULL;

	AVBufferRef *buffer = av_buffer_create(data, size, free_buffer_data, NULL, 0);
	if (!buffer)
		free(data);
	return buffer;
}

void obs_mux_buffer_free(struct AVBufferRef *buffer)
{
	av_buffer_unref(&buffer);
}

size_t obs_mux_buffer_size(const struct AVBufferRef *buffer)
{
	return buffer->size;
}

uint8_t *obs_mux_buffer_data(struct AVBufferRef *buffer)
{
	return av_buffer_is_writable(buffer) ? buffer->data : NULL;
}

/* ------------------------------------------------------------------------- */

static void copy_errno_text(char *reason, size_t reason_size)
{
	snprintf(reason, reason_size, "%s", strerror(errno));
}

void *obs_mux_file_create(const char *path, char *reason, size_t reason_size)
{
	FILE *file = os_fopen(path, "wb");
	if (!file)
		copy_errno_text(reason, reason_size);
	return file;
}

void obs_mux_file_seek(void *file, int64_t offset)
{
	os_fseeki64(file, offset, SEEK_SET);
}

bool obs_mux_file_write(void *file, const uint8_t *data, size_t size, char *reason, size_t reason_size)
{
	if (fwrite(data, size, 1, file) == 1)
		return true;

	copy_errno_text(reason, reason_size);
	return false;
}

bool obs_mux_file_flush(void *file, char *reason, size_t reason_size)
{
	if (fflush(file) == 0)
		return true;

	copy_errno_text(reason, reason_size);
	return false;
}

bool obs_mux_file_close(void *file, char *reason, size_t reason_size)
{
	if (fclose(file) == 0)
		return true;

	copy_errno_text(reason, reason_size);
	return false;
}

/* File-local macros (BUILD.md). */
#undef AVIO_BUFFER_SIZE
#undef ANSI_COLOR_RED
#undef ANSI_COLOR_MAGENTA
#undef ANSI_COLOR_RESET
