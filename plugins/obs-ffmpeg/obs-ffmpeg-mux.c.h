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
#include "plugins/obs-ffmpeg/build/obs-ffmpeg-mux.pch.h"

#define do_log(level, format, ...) \
	blog(level, "[ffmpeg muxer: '%s'] " format, obs_output_get_name(stream->output), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

static const char *ffmpeg_mux_getname(void *type)
{
	UNUSED_PARAMETER(type);
	return obs_module_text("FFmpegMuxer");
}

#ifndef NEW_MPEGTS_OUTPUT
static const char *ffmpeg_mpegts_mux_getname(void *type)
{
	UNUSED_PARAMETER(type);
	return obs_module_text("FFmpegMpegtsMuxer");
}
#endif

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
	os_atomic_store_int64(&stream->save_ts, 0);
	stream->keyframes = 0;
}

/* Only the regular muxer uses this queue. The writer owns the pipe,
 * split state and headers. Never hold the queue lock during output I/O. */
enum { MUX_WRITER_CAPACITY = 512, MUX_WRITER_BYTES = 64 * 1024 * 1024 };
struct mux_writer {
	pthread_mutex_t mutex;
	pthread_cond_t ready;
	pthread_t thread;
	struct encoder_packet packets[MUX_WRITER_CAPACITY];
	size_t head, count;
	/* Include the in-flight write and packets waiting for split audio. */
	size_t outstanding, bytes;
	bool split[MUX_WRITER_CAPACITY];
	bool closed, running;
	size_t pending_bytes;
	int error;
};

static bool mux_writer_start(struct ffmpeg_muxer *stream);

/* Keep the lock alive across restarts and concurrent statistics queries. */
static struct mux_writer *mux_writer_create(void)
{
	struct mux_writer *w = bzalloc(sizeof(*w));
	if (pthread_mutex_init(&w->mutex, NULL) == 0) {
		if (pthread_cond_init(&w->ready, NULL) == 0)
			return w;
		pthread_mutex_destroy(&w->mutex);
	}
	bfree(w);
	return NULL;
}

static void mux_writer_join(struct ffmpeg_muxer *stream)
{
	struct mux_writer *w = stream->writer;
	if (!w || !w->running)
		return;

	pthread_mutex_lock(&w->mutex);
	w->closed = true;
	pthread_cond_signal(&w->ready);
	pthread_mutex_unlock(&w->mutex);
	pthread_join(w->thread, NULL);
	w->running = false;
}

static void ffmpeg_mux_destroy(void *data)
{
	struct ffmpeg_muxer *stream = data;
	mux_writer_join(stream);
	if (stream->writer) {
		pthread_cond_destroy(&stream->writer->ready);
		pthread_mutex_destroy(&stream->writer->mutex);
		bfree(stream->writer);
	}
	replay_buffer_clear(stream);
	if (stream->mux_thread_joinable)
		pthread_join(stream->mux_thread, NULL);
	for (size_t i = 0; i < stream->mux_packets.num; i++)
		obs_encoder_packet_release(&stream->mux_packets.array[i]);
	da_free(stream->mux_packets);
	deque_free(&stream->packets);
	da_free(stream->packet_buf);

	os_process_pipe_destroy(stream->pipe);
	dstr_free(&stream->path);
	dstr_free(&stream->printable_path);
	dstr_free(&stream->stream_key);
	dstr_free(&stream->muxer_settings);
	bfree(stream);
}

static void split_file_proc(void *data, calldata_t *cd)
{
	struct ffmpeg_muxer *stream = data;

	calldata_set_bool(cd, "split_file_enabled", stream->split_file);
	if (!stream->split_file)
		return;

	os_atomic_set_bool(&stream->manual_split, true);
}

static void *ffmpeg_mux_create(obs_data_t *settings, obs_output_t *output)
{
	struct ffmpeg_muxer *stream = bzalloc(sizeof(*stream));
	stream->writer = mux_writer_create();
	if (!stream->writer) {
		bfree(stream);
		return NULL;
	}
	stream->output = output;

	if (obs_output_get_flags(output) & OBS_OUTPUT_SERVICE)
		stream->is_network = true;

	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_add(sh, "void file_changed(string next_file)");

	proc_handler_t *ph = obs_output_get_proc_handler(output);
	proc_handler_add(ph, "void split_file(out bool split_file_enabled)", split_file_proc, stream);

	UNUSED_PARAMETER(settings);
	return stream;
}

static inline bool capturing(struct ffmpeg_muxer *stream)
{
	return os_atomic_load_bool(&stream->capturing);
}

bool stopping(struct ffmpeg_muxer *stream)
{
	return os_atomic_load_bool(&stream->stopping);
}

bool active(struct ffmpeg_muxer *stream)
{
	return os_atomic_load_bool(&stream->active);
}

static void add_video_encoder_params(struct ffmpeg_muxer *stream, os_process_args_t *args, obs_encoder_t *vencoder)
{
	obs_data_t *settings = obs_encoder_get_settings(vencoder);
	int bitrate = (int)obs_data_get_int(settings, "bitrate");
	video_t *video = obs_encoder_video(vencoder);
	const struct video_output_info *info = video_output_get_info(video);

	uint32_t codec_tag = (uint32_t)obs_data_get_int(settings, "codec_type");
/* MSVC does not define __BYTE_ORDER__; its targets are little-endian. */
#if !defined(__BYTE_ORDER__) || __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
	codec_tag = ((codec_tag >> 24) & 0x000000FF) | ((codec_tag << 8) & 0x00FF0000) |
		    ((codec_tag >> 8) & 0x0000FF00) | ((codec_tag << 24) & 0xFF000000);
#endif

	obs_data_release(settings);

	enum AVColorPrimaries pri = AVCOL_PRI_UNSPECIFIED;
	enum AVColorTransferCharacteristic trc = AVCOL_TRC_UNSPECIFIED;
	enum AVColorSpace spc = AVCOL_SPC_UNSPECIFIED;
	switch (info->colorspace) {
	case VIDEO_CS_601:
		pri = AVCOL_PRI_SMPTE170M;
		trc = AVCOL_TRC_SMPTE170M;
		spc = AVCOL_SPC_SMPTE170M;
		break;
	case VIDEO_CS_DEFAULT:
	case VIDEO_CS_709:
		pri = AVCOL_PRI_BT709;
		trc = AVCOL_TRC_BT709;
		spc = AVCOL_SPC_BT709;
		break;
	case VIDEO_CS_SRGB:
		pri = AVCOL_PRI_BT709;
		trc = AVCOL_TRC_IEC61966_2_1;
		spc = AVCOL_SPC_BT709;
		break;
	case VIDEO_CS_2100_PQ:
		pri = AVCOL_PRI_BT2020;
		trc = AVCOL_TRC_SMPTE2084;
		spc = AVCOL_SPC_BT2020_NCL;
		break;
	case VIDEO_CS_2100_HLG:
		pri = AVCOL_PRI_BT2020;
		trc = AVCOL_TRC_ARIB_STD_B67;
		spc = AVCOL_SPC_BT2020_NCL;
	}

	const enum AVColorRange range = (info->range == VIDEO_RANGE_FULL) ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;
	const enum AVChromaLocation chroma_location =
		determine_chroma_location(obs_to_ffmpeg_video_format(info->format), spc);

	const int max_luminance = (trc == AVCOL_TRC_SMPTE2084) ? (int)obs_get_video_hdr_nominal_peak_level()
							       : ((trc == AVCOL_TRC_ARIB_STD_B67) ? 1000 : 0);

	os_process_args_add_arg(args, obs_encoder_get_codec(vencoder));
	os_process_args_add_argf(args, "%d", bitrate);
	os_process_args_add_argf(args, "%d", obs_output_get_width(stream->output));
	os_process_args_add_argf(args, "%d", obs_output_get_height(stream->output));
	os_process_args_add_argf(args, "%d", (int)pri);
	os_process_args_add_argf(args, "%d", (int)trc);
	os_process_args_add_argf(args, "%d", (int)spc);
	os_process_args_add_argf(args, "%d", (int)range);
	os_process_args_add_argf(args, "%d", (int)chroma_location);
	os_process_args_add_argf(args, "%d", max_luminance);
	os_process_args_add_argf(args, "%d", (int)info->fps_num);
	os_process_args_add_argf(args, "%d", (int)info->fps_den);
	os_process_args_add_argf(args, "%d", (int)codec_tag);
}

static void add_audio_encoder_params(os_process_args_t *args, obs_encoder_t *aencoder)
{
	obs_data_t *settings = obs_encoder_get_settings(aencoder);
	int bitrate = (int)obs_data_get_int(settings, "bitrate");
	audio_t *audio = obs_encoder_audio(aencoder);

	obs_data_release(settings);

	os_process_args_add_arg(args, obs_encoder_get_name(aencoder));
	os_process_args_add_argf(args, "%d", bitrate);
	os_process_args_add_argf(args, "%d", (int)obs_encoder_get_sample_rate(aencoder));
	os_process_args_add_argf(args, "%d", (int)obs_encoder_get_frame_size(aencoder));
	os_process_args_add_argf(args, "%d", (int)obs_encoder_get_priming_samples(aencoder));
	os_process_args_add_argf(args, "%d", (int)audio_output_get_channels(audio));
}

static void log_muxer_params(struct ffmpeg_muxer *stream, const char *settings)
{
	int ret;

	AVDictionary *dict = NULL;
	if ((ret = av_dict_parse_string(&dict, settings, "=", " ", 0))) {
		warn("Failed to parse muxer settings: %s\n%s", av_err2str(ret), settings);

		av_dict_free(&dict);
		return;
	}

	if (av_dict_count(dict) > 0) {
		struct dstr str = {0};

		AVDictionaryEntry *entry = NULL;
		while ((entry = av_dict_get(dict, "", entry, AV_DICT_IGNORE_SUFFIX)))
			dstr_catf(&str, "\n\t%s=%s", entry->key, entry->value);

		info("Using muxer settings:%s", str.array);
		dstr_free(&str);
	}

	av_dict_free(&dict);
}

static void add_stream_key(os_process_args_t *args, struct ffmpeg_muxer *stream)
{
	os_process_args_add_arg(args, dstr_is_empty(&stream->stream_key) ? "" : stream->stream_key.array);
}

static void add_muxer_params(os_process_args_t *args, struct ffmpeg_muxer *stream)
{
	struct dstr mux = {0};

	if (dstr_is_empty(&stream->muxer_settings)) {
		obs_data_t *settings = obs_output_get_settings(stream->output);
		dstr_copy(&mux, obs_data_get_string(settings, "muxer_settings"));
		obs_data_release(settings);
	} else {
		dstr_copy(&mux, stream->muxer_settings.array);
	}

	log_muxer_params(stream, mux.array);
	os_process_args_add_arg(args, mux.array ? mux.array : "");

	dstr_free(&mux);
}

static void build_command_line(struct ffmpeg_muxer *stream, os_process_args_t **args, const char *path)
{
	obs_encoder_t *vencoder = obs_output_get_video_encoder(stream->output);
	obs_encoder_t *aencoders[MAX_AUDIO_MIXES];
	int num_tracks = 0;

	for (;;) {
		obs_encoder_t *aencoder = obs_output_get_audio_encoder(stream->output, (size_t)num_tracks);
		if (!aencoder)
			break;

		aencoders[num_tracks] = aencoder;
		num_tracks++;
	}

	char *exe = os_get_executable_path_ptr(ffmpeg_mux_host_exe_name());
	*args = os_process_args_create(exe);
	bfree(exe);

	dstr_copy(&stream->path, path);
	os_process_args_add_arg(*args, path);
	os_process_args_add_argf(*args, "%d", vencoder ? 1 : 0);
	os_process_args_add_argf(*args, "%d", num_tracks);

	if (vencoder)
		add_video_encoder_params(stream, *args, vencoder);

	if (num_tracks) {
		os_process_args_add_arg(*args, obs_encoder_get_codec(aencoders[0]));

		for (int i = 0; i < num_tracks; i++) {
			add_audio_encoder_params(*args, aencoders[i]);
		}
	}

	add_stream_key(*args, stream);
	add_muxer_params(*args, stream);
}

void start_pipe(struct ffmpeg_muxer *stream, const char *path)
{
	os_process_args_t *args = NULL;
	build_command_line(stream, &args, path);
	stream->pipe = os_process_pipe_create2(args, "w");
	os_process_args_destroy(args);
}

static void set_file_not_readable_error(struct ffmpeg_muxer *stream, const char *path)
{
	struct dstr error_message;
	dstr_init_copy(&error_message, obs_module_text("UnableToWritePath"));
	if (ffmpeg_mux_host_warn_defender()) {
		dstr_cat(&error_message, "\n\n");
		dstr_cat(&error_message, obs_module_text("WarnWindowsDefender"));
	}
	dstr_replace(&error_message, "%1", path);
	obs_output_set_last_error(stream->output, error_message.array);
	dstr_free(&error_message);
}

inline static void ts_offset_clear(struct ffmpeg_muxer *stream)
{
	stream->found_video = false;
	stream->video_pts_offset = 0;

	for (size_t i = 0; i < MAX_AUDIO_MIXES; i++) {
		stream->found_audio[i] = false;
		stream->audio_dts_offsets[i] = 0;
	}
}

static inline int64_t packet_pts_usec(struct encoder_packet *packet)
{
	return packet->pts * 1000000 / packet->timebase_den;
}

inline static void ts_offset_update(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	if (packet->type == OBS_ENCODER_VIDEO) {
		if (!stream->found_video) {
			stream->video_pts_offset = packet->pts;
			stream->found_video = true;
		}
		return;
	}

	if (stream->found_audio[packet->track_idx])
		return;

	stream->audio_dts_offsets[packet->track_idx] = packet->dts;
	stream->found_audio[packet->track_idx] = true;
}

static inline void update_encoder_settings(struct ffmpeg_muxer *stream, const char *path)
{
	obs_encoder_t *vencoder = obs_output_get_video_encoder(stream->output);
	const char *ext = strrchr(path, '.');

	/* if using m3u8, repeat headers */
	if (ext && strcmp(ext, ".m3u8") == 0) {
		obs_data_t *settings = obs_encoder_get_settings(vencoder);
		obs_data_set_bool(settings, "repeat_headers", true);
		obs_encoder_update(vencoder, settings);
		obs_data_release(settings);
	}
}

static inline bool ffmpeg_mux_start_internal(struct ffmpeg_muxer *stream, obs_data_t *settings)
{
	const char *path = obs_data_get_string(settings, "path");

	update_encoder_settings(stream, path);

	if (!obs_output_can_begin_data_capture(stream->output, 0))
		return false;
	mux_writer_join(stream);
	if (!obs_output_initialize_encoders(stream->output, 0))
		return false;

	if (stream->is_network) {
		obs_service_t *service;
		service = obs_output_get_service(stream->output);
		if (!service)
			return false;
		path = obs_service_get_connect_info(service, OBS_SERVICE_CONNECT_INFO_SERVER_URL);
		stream->split_file = false;
	} else {

		stream->max_time = obs_data_get_int(settings, "max_time_sec") * 1000000LL;
		stream->max_size = obs_data_get_int(settings, "max_size_mb") * (1024 * 1024);
		stream->split_file = obs_data_get_bool(settings, "split_file");
		stream->allow_overwrite = obs_data_get_bool(settings, "allow_overwrite");
		stream->cur_size = 0;
		stream->sent_headers = false;
	}

	ts_offset_clear(stream);

	if (!stream->is_network) {
		/* ensure output path is writable to avoid generic error
		 * message.
		 *
		 * TODO: remove once ffmpeg-mux is refactored to pass
		 * errors back
		 *
		 * The frontend reserves the name of a new recording with an
		 * empty file, so another output (or another OBS) starting in
		 * the same second does not pick the same name before
		 * ffmpeg-mux opens it. Keep a file that is already there and
		 * do not truncate it; ffmpeg-mux truncates it when it opens
		 * it. */
		bool existed = os_file_exists(path);
		FILE *test_file = os_fopen(path, existed ? "ab" : "wb");
		if (!test_file) {
			set_file_not_readable_error(stream, path);
			return false;
		}

		fclose(test_file);
		if (!existed)
			os_unlink(path);
	}

	/* libobs ends the stop of an output that never got a packet (#3739),
	 * so the pipe of that start is still open: close it before the next */
	if (stream->pipe) {
		os_process_pipe_destroy(stream->pipe);
		stream->pipe = NULL;
		os_atomic_set_bool(&stream->sent_headers, false);
	}

	start_pipe(stream, path);

	if (!stream->pipe) {
		obs_output_set_last_error(stream->output, obs_module_text("HelperProcessFailed"));
		warn("Failed to create process pipe");
		return false;
	}

	if (!mux_writer_start(stream)) {
		os_process_pipe_destroy(stream->pipe);
		stream->pipe = NULL;
		warn("Failed to start mux writer");
		return false;
	}

	/* write headers and start capture */
	os_atomic_set_bool(&stream->active, true);
	os_atomic_set_bool(&stream->capturing, true);
	os_atomic_set_bool(&stream->stopping, false);

	output_stop_reset(&stream->stop_state);
	info("Writing file '%s'...", stream->path.array);
	if (!obs_output_begin_data_capture(stream->output, 0)) {
		mux_writer_join(stream);
		return false;
	}

	return true;
}

static bool ffmpeg_mux_start(void *data)
{
	struct ffmpeg_muxer *stream = data;

	obs_data_t *settings = obs_output_get_settings(stream->output);
	bool success = ffmpeg_mux_start_internal(stream, settings);
	obs_data_release(settings);

	return success;
}

int deactivate(struct ffmpeg_muxer *stream, int code)
{
	int ret = -1;

	if (stream->is_hls) {
		if (stream->mux_thread_joinable) {
			os_event_signal(stream->stop_event);
			os_sem_post(stream->write_sem);
			pthread_join(stream->mux_thread, NULL);
			stream->mux_thread_joinable = false;
		}
	}

	if (active(stream)) {
		ret = os_process_pipe_destroy(stream->pipe);
		stream->pipe = NULL;

		os_atomic_set_bool(&stream->active, false);
		os_atomic_set_bool(&stream->sent_headers, false);

		info("Output of file '%s' stopped",
		     dstr_is_empty(&stream->printable_path) ? stream->path.array : stream->printable_path.array);
	}

	if (stream->writer) {
		os_atomic_set_bool(&stream->capturing, false);
		if (ret != FFM_SUCCESS && (!code || ret == FFM_UNSUPPORTED))
			code = ret == FFM_UNSUPPORTED ? OBS_OUTPUT_UNSUPPORTED
			       : stream->is_network   ? OBS_OUTPUT_DISCONNECTED
						      : OBS_OUTPUT_ENCODE_ERROR;
	}
	if (code) {
		obs_output_signal_stop(stream->output, code);
	} else if (stopping(stream)) {
		obs_output_end_data_capture(stream->output);
	}

	if (stream->is_hls) {
		pthread_mutex_lock(&stream->write_mutex);

		while (stream->packets.size) {
			struct encoder_packet packet;
			deque_pop_front(&stream->packets, &packet, sizeof(packet));
			obs_encoder_packet_release(&packet);
		}

		pthread_mutex_unlock(&stream->write_mutex);
	}

	os_atomic_set_bool(&stream->stopping, false);
	return ret;
}

void ffmpeg_mux_stop(void *data, uint64_t ts)
{
	struct ffmpeg_muxer *stream = data;

	struct mux_writer *w = stream->writer;
	if (w)
		pthread_mutex_lock(&w->mutex);
	if ((!w || !w->closed) && (capturing(stream) || ts == 0)) {
		stream->stop_ts = (int64_t)ts / 1000LL;
		os_atomic_set_bool(&stream->stopping, true);
		os_atomic_set_bool(&stream->capturing, false);
		if (w && !ts) {
			w->closed = true;
			pthread_cond_signal(&w->ready);
		}
	}
	if (w)
		pthread_mutex_unlock(&w->mutex);
}

static void signal_failure(struct ffmpeg_muxer *stream)
{
	char error[1024];
	int ret;
	int code;

	size_t len;

	len = os_process_pipe_read_err(stream->pipe, (uint8_t *)error, sizeof(error) - 1);

	if (len > 0) {
		error[len] = 0;
		warn("ffmpeg-mux: %s", error);
		obs_output_set_last_error(stream->output, error);
	}

	/* The regular writer reports exactly once after closing the helper. */
	if (stream->writer)
		return;
	ret = deactivate(stream, 0);

	switch (ret) {
	case FFM_UNSUPPORTED:
		code = OBS_OUTPUT_UNSUPPORTED;
		break;
	default:
		if (stream->is_network) {
			code = OBS_OUTPUT_DISCONNECTED;
		} else {
			code = OBS_OUTPUT_ENCODE_ERROR;
		}
	}

	obs_output_signal_stop(stream->output, code);
	os_atomic_set_bool(&stream->capturing, false);
}

static void find_best_filename(struct dstr *path, bool space)
{
	int num = 2;

	if (!os_file_exists(path->array))
		return;

	const char *ext = strrchr(path->array, '.');
	if (!ext)
		return;

	size_t extstart = (size_t)(ext - path->array);
	struct dstr testpath;
	dstr_init_copy_dstr(&testpath, path);
	for (;;) {
		dstr_resize(&testpath, extstart);
		dstr_catf(&testpath, space ? " (%d)" : "_%d", num++);
		dstr_cat(&testpath, ext);

		if (!os_file_exists(testpath.array)) {
			dstr_free(path);
			dstr_init_move(path, &testpath);
			break;
		}
	}
}

static void generate_filename(struct ffmpeg_muxer *stream, struct dstr *dst, bool overwrite)
{
	obs_data_t *settings = obs_output_get_settings(stream->output);
	const char *dir = obs_data_get_string(settings, "directory");
	const char *fmt = obs_data_get_string(settings, "format");
	const char *ext = obs_data_get_string(settings, "extension");
	bool space = obs_data_get_bool(settings, "allow_spaces");

	char *filename = os_generate_formatted_filename(ext, space, fmt);

	dstr_copy(dst, dir);
	dstr_replace(dst, "\\", "/");
	if (dstr_end(dst) != '/')
		dstr_cat_ch(dst, '/');
	dstr_cat(dst, filename);

	char *slash = strrchr(dst->array, '/');
	if (slash) {
		*slash = 0;
		os_mkdirs(dst->array);
		*slash = '/';
	}

	if (!overwrite)
		find_best_filename(dst, space);

	bfree(filename);
	obs_data_release(settings);
}

#define MUX_COALESCE_MAX ((size_t)64 * 1024)

bool write_packet(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	bool is_video = packet->type == OBS_ENCODER_VIDEO;
	size_t ret;

	struct ffm_packet_info info = {.pts = packet->pts,
				       .dts = packet->dts,
				       .size = (uint32_t)packet->size,
				       .index = (unsigned)packet->track_idx,
				       .type = is_video ? FFM_PACKET_VIDEO : FFM_PACKET_AUDIO,
				       .keyframe = packet->keyframe};

	if (stream->split_file) {
		if (is_video) {
			info.dts -= stream->video_pts_offset;
			info.pts -= stream->video_pts_offset;
		} else {
			info.dts -= stream->audio_dts_offsets[info.index];
			info.pts -= stream->audio_dts_offsets[info.index];
		}
	}

	/* os_process_pipe_write() is unbuffered: each call is a write(2). Send
	 * the header and a packet of up to 64 KiB together; a larger packet
	 * keeps two writes, as the copy would cost more than the syscall
	 * (#3211). */
	if (packet->size <= MUX_COALESCE_MAX) {
		const size_t total = sizeof(info) + packet->size;
		da_resize(stream->packet_buf, total);
		memcpy(stream->packet_buf.array, &info, sizeof(info));
		memcpy(stream->packet_buf.array + sizeof(info), packet->data, packet->size);
		ret = os_process_pipe_write(stream->pipe, stream->packet_buf.array, total);
		if (ret != total) {
			warn("os_process_pipe_write for packet failed");
			signal_failure(stream);
			return false;
		}
	} else {
		ret = os_process_pipe_write(stream->pipe, (const uint8_t *)&info, sizeof(info));
		if (ret != sizeof(info)) {
			warn("os_process_pipe_write for info structure failed");
			signal_failure(stream);
			return false;
		}

		ret = os_process_pipe_write(stream->pipe, packet->data, packet->size);
		if (ret != packet->size) {
			warn("os_process_pipe_write for packet data failed");
			signal_failure(stream);
			return false;
		}
	}

	if (stream->writer)
		pthread_mutex_lock(&stream->writer->mutex);
	stream->total_bytes += packet->size;
	if (stream->writer)
		pthread_mutex_unlock(&stream->writer->mutex);

	if (stream->split_file)
		stream->cur_size += (int64_t)packet->size;

	return true;
}

static bool send_audio_headers(struct ffmpeg_muxer *stream, obs_encoder_t *aencoder, size_t idx)
{
	struct encoder_packet packet = {.type = OBS_ENCODER_AUDIO, .timebase_den = 1, .track_idx = idx};

	if (!obs_encoder_get_extra_data(aencoder, &packet.data, &packet.size))
		return false;
	return write_packet(stream, &packet);
}

static bool send_video_headers(struct ffmpeg_muxer *stream)
{
	obs_encoder_t *vencoder = obs_output_get_video_encoder(stream->output);

	struct encoder_packet packet = {.type = OBS_ENCODER_VIDEO, .timebase_den = 1};

	if (!obs_encoder_get_extra_data(vencoder, &packet.data, &packet.size))
		return false;
	return write_packet(stream, &packet);
}

bool send_headers(struct ffmpeg_muxer *stream)
{
	obs_encoder_t *aencoder;
	size_t idx = 0;

	if (!send_video_headers(stream))
		return false;

	do {
		aencoder = obs_output_get_audio_encoder(stream->output, idx);
		if (aencoder) {
			if (!send_audio_headers(stream, aencoder, idx)) {
				return false;
			}
			idx++;
		}
	} while (aencoder);

	return true;
}

static inline bool should_split(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	/* split at video frame */
	if (packet->type != OBS_ENCODER_VIDEO)
		return false;

	/* don't split group of pictures */
	if (!packet->keyframe)
		return false;

	/* reached maximum file size */
	if (stream->max_size > 0 && stream->cur_size + (int64_t)packet->size >= stream->max_size)
		return true;

	/* reached maximum duration */
	if (stream->max_time > 0 && packet->dts_usec - stream->cur_time >= stream->max_time)
		return true;

	return false;
}

static bool send_new_filename(struct ffmpeg_muxer *stream, const char *filename)
{
	size_t ret;
	uint32_t size = (uint32_t)strlen(filename);
	struct ffm_packet_info info = {.type = FFM_PACKET_CHANGE_FILE, .size = size};

	ret = os_process_pipe_write(stream->pipe, (const uint8_t *)&info, sizeof(info));
	if (ret != sizeof(info)) {
		warn("os_process_pipe_write for info structure failed");
		signal_failure(stream);
		return false;
	}

	ret = os_process_pipe_write(stream->pipe, (const uint8_t *)filename, size);
	if (ret != size) {
		warn("os_process_pipe_write for packet data failed");
		signal_failure(stream);
		return false;
	}

	return true;
}

static bool prepare_split_file(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	generate_filename(stream, &stream->path, stream->allow_overwrite);
	info("Changing output file to '%s'", stream->path.array);

	if (!send_new_filename(stream, stream->path.array)) {
		warn("Failed to send new file name");
		return false;
	}

	calldata_t cd = {0};
	signal_handler_t *sh = obs_output_get_signal_handler(stream->output);
	calldata_set_string(&cd, "next_file", stream->path.array);
	signal_handler_signal(sh, "file_changed", &cd);
	calldata_free(&cd);

	if (!send_headers(stream))
		return false;

	stream->cur_size = 0;
	stream->cur_time = packet->dts_usec;
	ts_offset_clear(stream);

	return true;
}

static inline bool has_audio(struct ffmpeg_muxer *stream)
{
	return !!obs_output_get_audio_encoder(stream->output, 0);
}

static void push_back_packet(mux_packets_t *packets, struct encoder_packet *packet)
{
	struct encoder_packet pkt;
	obs_encoder_packet_ref(&pkt, packet);
	da_push_back(*packets, &pkt);
}

/* Video waiting for audio still counts against the queue's byte limit.
 * If capture ends before audio catches up, finish it in the current file. */
static bool flush_split_packets(struct ffmpeg_muxer *stream, bool write)
{
	for (size_t i = 0; i < stream->mux_packets.num; i++) {
		struct encoder_packet *pkt = &stream->mux_packets.array[i];
		if (write) {
			ts_offset_update(stream, pkt);
			write = write_packet(stream, pkt);
		}
		obs_encoder_packet_release(pkt);
	}
	da_free(stream->mux_packets);
	stream->writer->pending_bytes = 0;
	return write;
}

static bool mux_write_data(struct ffmpeg_muxer *stream, struct encoder_packet *packet, bool manual)
{
	if (!stream->sent_headers) {
		if (!send_headers(stream))
			return false;
		stream->sent_headers = true;
		stream->cur_time = packet->dts_usec;
	}
	if (stream->split_file) {
		struct encoder_packet *first = stream->mux_packets.array;
		bool pending = stream->mux_packets.num != 0;
		if (pending ? packet_pts_usec(packet) >= packet_pts_usec(first)
			    : manual || should_split(stream, packet)) {
			if (pending ? packet->type != OBS_ENCODER_AUDIO : has_audio(stream)) {

				push_back_packet(&stream->mux_packets, packet);
				stream->writer->pending_bytes += packet->size;
				return true;
			}
			if (!prepare_split_file(stream, pending ? first : packet) || !flush_split_packets(stream, true))
				return false;
		}
		ts_offset_update(stream, packet);
	}
	return write_packet(stream, packet);
}

static void *mux_writer_main(void *data)
{
	struct ffmpeg_muxer *stream = data;
	struct mux_writer *w = stream->writer;

	bool ok = true;
	pthread_mutex_lock(&w->mutex);
	for (;;) {
		while (!w->count && !w->closed)
			pthread_cond_wait(&w->ready, &w->mutex);
		if (!w->count)
			break;

		struct encoder_packet packet = w->packets[w->head];
		bool manual = w->split[w->head];
		w->head = (w->head + 1) % MUX_WRITER_CAPACITY;
		w->count--;
		pthread_mutex_unlock(&w->mutex);

		size_t held = w->pending_bytes + packet.size;
		size_t held_packets = stream->mux_packets.num + 1;
		ok = mux_write_data(stream, &packet, manual);
		obs_encoder_packet_release(&packet);
		pthread_mutex_lock(&w->mutex);
		w->bytes -= held - w->pending_bytes;
		w->outstanding -= held_packets - stream->mux_packets.num;
		if (!ok) {
			w->closed = true;

			break;
		}
	}
	pthread_mutex_unlock(&w->mutex);

	while (w->count) {
		obs_encoder_packet_release(&w->packets[w->head]);
		w->head = (w->head + 1) % MUX_WRITER_CAPACITY;
		w->count--;
	}
	if (!flush_split_packets(stream, ok))
		w->error = stream->is_network ? OBS_OUTPUT_DISCONNECTED : OBS_OUTPUT_ENCODE_ERROR;
	if (w->error == OBS_OUTPUT_ERROR)
		warn("Mux writer queue exceeded packet or byte limit");
	deactivate(stream, w->error);
	return NULL;
}

static bool mux_writer_start(struct ffmpeg_muxer *stream)
{
	struct mux_writer *w = stream->writer;
	pthread_mutex_lock(&w->mutex);
	w->closed = false;
	w->outstanding = 0;
	w->bytes = w->head = 0;
	w->error = 0;
	stream->total_bytes = 0;
	os_atomic_set_bool(&stream->manual_split, false);
	pthread_mutex_unlock(&w->mutex);
	w->running = pthread_create(&w->thread, NULL, mux_writer_main, stream) == 0;
	return w->running;
}

static void ffmpeg_mux_data(void *data, struct encoder_packet *packet)
{
	struct ffmpeg_muxer *stream = data;
	struct mux_writer *w = stream->writer;
	if (!active(stream))
		return;

	pthread_mutex_lock(&w->mutex);
	if (w->closed)
		goto unlock;

	if (!packet) {
		w->error = OBS_OUTPUT_ENCODE_ERROR;
		w->closed = true;
	} else {
		if (stopping(stream)) {
			enum output_stop_action action =
				output_stop_check(&stream->stop_state, packet, stream->stop_ts);
			if (action == OUTPUT_STOP_SKIP)
				goto unlock;
			if (action == OUTPUT_STOP_END) {
				w->closed = true;
				goto wake;
			}
		}

		/* Never block an encoder on a full queue or silently drop media. */
		if (w->outstanding == MUX_WRITER_CAPACITY || packet->size > MUX_WRITER_BYTES - w->bytes) {
			w->closed = true;
			w->error = OBS_OUTPUT_ERROR;
		} else {
			size_t tail = (w->head + w->count) % MUX_WRITER_CAPACITY;
			/* Bind the request to the next arriving keyframe, never a queued one. */
			w->split[tail] = stream->split_file && packet->type == OBS_ENCODER_VIDEO && packet->keyframe &&
					 os_atomic_exchange_bool(&stream->manual_split, false);
			obs_encoder_packet_ref(&w->packets[tail], packet);
			w->count++;
			w->outstanding++;
			w->bytes += packet->size;
			output_stop_written(&stream->stop_state, packet);
		}
	}
wake:
	pthread_cond_signal(&w->ready);
unlock:
	pthread_mutex_unlock(&w->mutex);
}

static obs_properties_t *ffmpeg_mux_properties(void *unused)
{
	UNUSED_PARAMETER(unused);

	obs_properties_t *props = obs_properties_create();

	obs_properties_add_text(props, "path", obs_module_text("FilePath"), OBS_TEXT_DEFAULT);
	return props;
}

uint64_t ffmpeg_mux_total_bytes(void *data)
{
	struct ffmpeg_muxer *stream = data;
	if (!stream->writer)
		return stream->total_bytes;
	pthread_mutex_lock(&stream->writer->mutex);
	uint64_t bytes = stream->total_bytes;
	pthread_mutex_unlock(&stream->writer->mutex);
	return bytes;
}

struct obs_output_info ffmpeg_muxer = {
	.id = "ffmpeg_muxer",
	.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK | OBS_OUTPUT_CAN_PAUSE,
	.get_name = ffmpeg_mux_getname,
	.create = ffmpeg_mux_create,
	.destroy = ffmpeg_mux_destroy,
	.start = ffmpeg_mux_start,
	.stop = ffmpeg_mux_stop,
	.encoded_packet = ffmpeg_mux_data,
	.get_total_bytes = ffmpeg_mux_total_bytes,
	.get_properties = ffmpeg_mux_properties,
};

static int connect_time(struct ffmpeg_muxer *stream)
{
	UNUSED_PARAMETER(stream);
	/* TODO */
	return 0;
}

#ifndef NEW_MPEGTS_OUTPUT
static int ffmpeg_mpegts_mux_connect_time(void *data)
{
	struct ffmpeg_muxer *stream = data;
	/* TODO */
	return connect_time(stream);
}

struct obs_output_info ffmpeg_mpegts_muxer = {
	.id = "ffmpeg_mpegts_muxer",
	.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK | OBS_OUTPUT_SERVICE,
	.protocols = "SRT;RIST",
	.encoded_video_codecs = "h264",
	.encoded_audio_codecs = "aac;opus",
	.get_name = ffmpeg_mpegts_mux_getname,
	.create = ffmpeg_mux_create,
	.destroy = ffmpeg_mux_destroy,
	.start = ffmpeg_mux_start,
	.stop = ffmpeg_mux_stop,
	.encoded_packet = ffmpeg_mux_data,
	.get_total_bytes = ffmpeg_mux_total_bytes,
	.get_properties = ffmpeg_mux_properties,
	.get_connect_time_ms = ffmpeg_mpegts_mux_connect_time,
};
#endif
/* ------------------------------------------------------------------------ */

static const char *replay_buffer_getname(void *type)
{
	UNUSED_PARAMETER(type);
	return obs_module_text("ReplayBuffer");
}

static void save_replay_proc(void *data, calldata_t *cd)
{

	UNUSED_PARAMETER(cd);
	struct ffmpeg_muxer *stream = data;

	if (os_atomic_load_bool(&stream->active)) {
		obs_encoder_t *vencoder = obs_output_get_video_encoder(stream->output);
		if (obs_encoder_paused(vencoder)) {
			info("Could not save buffer because the encoder is paused");
			return;
		}

		os_atomic_store_int64(&stream->save_ts, (int64_t)(os_gettime_ns() / 1000LL));
	}
}

static void get_last_replay(void *data, calldata_t *cd)
{
	struct ffmpeg_muxer *stream = data;
	if (!os_atomic_load_bool(&stream->muxing))
		calldata_set_string(cd, "path", stream->path.array);
}

static void *replay_buffer_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	struct ffmpeg_muxer *stream = bzalloc(sizeof(*stream));
	stream->output = output;

	proc_handler_t *ph = obs_output_get_proc_handler(output);
	proc_handler_add(ph, "void save()", save_replay_proc, stream);
	proc_handler_add(ph, "void get_last_replay(out string path)", get_last_replay, stream);

	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_add(sh, "void saved()");
	signal_handler_add(sh, "void saving(ptr output)");
	signal_handler_add(sh, "void save_failed(string path)");

	return stream;
}

static void replay_buffer_destroy(void *data)
{
	ffmpeg_mux_destroy(data);
}

static bool replay_buffer_start(void *data)
{
	struct ffmpeg_muxer *stream = data;

	if (!obs_output_can_begin_data_capture(stream->output, 0))
		return false;
	if (!obs_output_initialize_encoders(stream->output, 0))
		return false;

	/* drop what a stop while paused left behind (see replay_buffer_stop) */
	replay_buffer_clear(stream);

	obs_data_t *s = obs_output_get_settings(stream->output);
	stream->max_time = obs_data_get_int(s, "max_time_sec") * 1000000LL;
	stream->max_size = obs_data_get_int(s, "max_size_mb") * (1024 * 1024);
	obs_data_release(s);

	os_atomic_set_bool(&stream->active, true);
	os_atomic_set_bool(&stream->capturing, true);
	stream->total_bytes = 0;
	output_stop_reset(&stream->stop_state);
	obs_output_begin_data_capture(stream->output, 0);

	return true;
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

/* Whether another group may go. A packet that is not a keyframe needs the
 * group it belongs to, the newest one, so that one stays even when the buffer
 * is over its limit until the next keyframes arrive. A keyframe starts a new
 * group, so everything before it may go. Without this the loops below never
 * ended for a packet past the limit on its own (#8028): with the buffer
 * empty, cur_size and cur_time are 0 and nothing is left to drop. */
static inline bool replay_buffer_can_purge(struct ffmpeg_muxer *stream, struct encoder_packet *pkt)
{
	bool keyframe = pkt->type == OBS_ENCODER_VIDEO && pkt->keyframe;
	return stream->packets.size && stream->keyframes > (keyframe ? 0 : 1);
}

static inline void replay_buffer_purge(struct ffmpeg_muxer *stream, struct encoder_packet *pkt)
{
	if (stream->max_size) {
		if (!stream->packets.size || stream->keyframes <= 2)
			return;

		while ((stream->cur_size + (int64_t)pkt->size) > stream->max_size &&
		       replay_buffer_can_purge(stream, pkt))
			purge(stream);
	}

	if (!stream->packets.size || stream->keyframes <= 2)
		return;

	while ((pkt->dts_usec - stream->cur_time) > stream->max_time && replay_buffer_can_purge(stream, pkt))
		purge(stream);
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

static void replay_buffer_release_mux_packets(struct ffmpeg_muxer *stream)
{
	for (size_t i = 0; i < stream->mux_packets.num; i++)
		obs_encoder_packet_release(&stream->mux_packets.array[i]);
	da_free(stream->mux_packets);
}

/* The frontend tells the user (#8015). The replay buffer keeps running. */
static void replay_buffer_signal_save_failed(struct ffmpeg_muxer *stream, const char *path)
{
	calldata_t cd = {0};
	calldata_set_string(&cd, "path", path);
	signal_handler_signal(obs_output_get_signal_handler(stream->output), "save_failed", &cd);
	calldata_free(&cd);
}

static void *replay_buffer_mux_thread(void *data)
{
	struct ffmpeg_muxer *stream = data;
	bool error = false;
	int exit_code;

	/* Sorting and the filesystem work of generate_filename() run here, not
	 * on the encoder thread that called replay_buffer_save() (#6574). */
	replay_buffer_sort_packets(&stream->mux_packets);
	generate_filename(stream, &stream->path, true);

	start_pipe(stream, stream->path.array);

	if (!stream->pipe) {
		warn("Failed to create process pipe");
		error = true;
		goto error;
	}

	if (!send_headers(stream)) {
		warn("Could not write headers for file '%s'", stream->path.array);
		error = true;
		goto error;
	}

	for (size_t i = 0; i < stream->mux_packets.num; i++) {
		struct encoder_packet *pkt = &stream->mux_packets.array[i];
		if (!write_packet(stream, pkt)) {
			warn("Could not write packet for file '%s'", stream->path.array);
			error = true;
			goto error;
		}
		obs_encoder_packet_release(pkt);
	}

error:
	/* The helper completes the file only now; its exit code tells whether
	 * that worked (#7979). */
	exit_code = os_process_pipe_destroy(stream->pipe);
	stream->pipe = NULL;
	if (!error && exit_code != FFM_SUCCESS) {
		warn("Could not complete file '%s' (ffmpeg-mux ended with %d)", stream->path.array, exit_code);
		error = true;
	}
	if (!error)
		info("Wrote replay buffer to '%s'", stream->path.array);
	/* Packets that were written are released already; that is a no-op here. */
	replay_buffer_release_mux_packets(stream);
	os_atomic_set_bool(&stream->muxing, false);

	if (!error) {
		calldata_t cd = {0};
		signal_handler_t *sh = obs_output_get_signal_handler(stream->output);
		signal_handler_signal(sh, "saved", &cd);
	} else {
		replay_buffer_signal_save_failed(stream, stream->path.array);
	}

	return NULL;
}

static void replay_buffer_save(struct ffmpeg_muxer *stream)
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

	calldata_t cd = {0};
	calldata_set_ptr(&cd, "output", stream->output);
	signal_handler_t *sh = obs_output_get_signal_handler(stream->output);
	signal_handler_signal(sh, "saving", &cd);
	calldata_free(&cd);

	os_atomic_set_bool(&stream->muxing, true);
	stream->mux_thread_joinable = pthread_create(&stream->mux_thread, NULL, replay_buffer_mux_thread, stream) == 0;
	if (!stream->mux_thread_joinable) {
		warn("Failed to create muxer thread");
		replay_buffer_release_mux_packets(stream);
		os_atomic_set_bool(&stream->muxing, false);
		/* The thread makes the file name, so there is none. */
		replay_buffer_signal_save_failed(stream, "");
	}
}

static void deactivate_replay_buffer(struct ffmpeg_muxer *stream, int code)
{
	if (code) {
		obs_output_signal_stop(stream->output, code);
	} else if (os_atomic_exchange_bool(&stream->stopping, false)) {
		obs_output_end_data_capture(stream->output);
	}

	os_atomic_set_bool(&stream->active, false);
	os_atomic_set_bool(&stream->sent_headers, false);
	os_atomic_set_bool(&stream->stopping, false);
	replay_buffer_clear(stream);
}

/* Pausing an output pauses its encoders, and so every other output on them.
 * While a recording that shares the replay buffer's encoders is paused, no
 * packet reaches the replay buffer, and replay_buffer_data() never sees one
 * past the stop timestamp to finish stopping with. Nothing is written on
 * stop, so finish right away instead of waiting for the encoders to resume.
 * Only the stop flag decides who finishes, the packet path or this one; the
 * buffered packets are freed on the next start or on destroy, once no packet
 * callback can still be running. */
static void replay_buffer_stop(void *data, uint64_t ts)
{
	struct ffmpeg_muxer *stream = data;
	obs_encoder_t *vencoder = obs_output_get_video_encoder(stream->output);

	ffmpeg_mux_stop(data, ts);

	if (!vencoder || !obs_encoder_paused(vencoder))
		return;
	if (!os_atomic_exchange_bool(&stream->stopping, false))
		return;

	os_atomic_set_bool(&stream->active, false);
	obs_output_end_data_capture(stream->output);
}

static void replay_buffer_data(void *data, struct encoder_packet *packet)
{
	struct ffmpeg_muxer *stream = data;
	struct encoder_packet pkt;

	if (!active(stream))
		return;

	/* encoder failure */
	if (!packet) {
		deactivate_replay_buffer(stream, OBS_OUTPUT_ENCODE_ERROR);
		return;
	}

	if (stopping(stream)) {
		enum output_stop_action action = output_stop_check(&stream->stop_state, packet, stream->stop_ts);
		if (action == OUTPUT_STOP_END) {
			deactivate_replay_buffer(stream, 0);
			return;
		}
		if (action == OUTPUT_STOP_SKIP)
			return;
	}
	output_stop_written(&stream->stop_state, packet);

	obs_encoder_packet_ref(&pkt, packet);
	replay_buffer_purge(stream, &pkt);

	if (!stream->packets.size)
		stream->cur_time = pkt.dts_usec;
	stream->cur_size += (int64_t)pkt.size;

	deque_push_back(&stream->packets, packet, sizeof(*packet));

	if (packet->type == OBS_ENCODER_VIDEO && packet->keyframe)
		stream->keyframes++;

	int64_t save_ts = os_atomic_load_int64(&stream->save_ts);
	if (save_ts && packet->sys_dts_usec >= save_ts) {
		if (os_atomic_load_bool(&stream->muxing)) {
			return;
		}

		if (stream->mux_thread_joinable) {
			pthread_join(stream->mux_thread, NULL);
			stream->mux_thread_joinable = false;
		}

		/* Clear only the request this packet matched. A newer request
		 * stored while the previous mux was joined stays pending. */
		os_atomic_compare_swap_int64(&stream->save_ts, save_ts, 0);
		replay_buffer_save(stream);
	}
}

static void replay_buffer_defaults(obs_data_t *s)
{
	obs_data_set_default_int(s, "max_time_sec", 15);
	obs_data_set_default_int(s, "max_size_mb", 500);
	obs_data_set_default_string(s, "format", "%CCYY-%MM-%DD %hh-%mm-%ss");
	obs_data_set_default_string(s, "extension", "mp4");
	obs_data_set_default_bool(s, "allow_spaces", true);
}

struct obs_output_info replay_buffer = {
	.id = "replay_buffer",
	.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK | OBS_OUTPUT_CAN_PAUSE,
	.get_name = replay_buffer_getname,
	.create = replay_buffer_create,
	.destroy = replay_buffer_destroy,
	.start = replay_buffer_start,
	.stop = replay_buffer_stop,
	.encoded_packet = replay_buffer_data,
	.get_total_bytes = ffmpeg_mux_total_bytes,
	.get_defaults = replay_buffer_defaults,
};

/* File-local macros: keep them out of the next source of a unity build. */
#undef do_log

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef warn
#undef info
#undef MUX_COALESCE_MAX
