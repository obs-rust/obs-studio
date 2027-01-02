#include "plugins/obs-ffmpeg/build/obs-ffmpeg-mux.pch.h"

#define do_log(level, format, ...) \
	blog(level, "[ffmpeg hls muxer: '%s'] " format, obs_output_get_name(stream->output), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

const char *ffmpeg_hls_mux_getname(void *type);
const char *ffmpeg_hls_mux_getname(void *type)
{
	UNUSED_PARAMETER(type);
	return obs_module_text("FFmpegHlsMuxer");
}

int hls_stream_dropped_frames(void *data);
int hls_stream_dropped_frames(void *data)
{
	struct ffmpeg_muxer *stream = data;
	return stream->dropped_frames;
}

/* How long a stop goes on writing what is queued. */
#define HLS_FINISH_NS (5ULL * 1000000000ULL)

/* Ends the output with an error code, or 0. The write thread does the rest, so this
 * never waits for the helper. A later end counts only if it is more urgent. */
static void hls_end(struct ffmpeg_muxer *stream, enum hls_end end, int code)
{
	pthread_mutex_lock(&stream->write_mutex);
	if (end > stream->hls_end) {
		if (stream->hls_end == HLS_END_NONE) {
			stream->hls_code = code;
			stream->hls_deadline = os_gettime_ns() + HLS_FINISH_NS;
		}
		stream->hls_end = end;
	}
	pthread_mutex_unlock(&stream->write_mutex);
	os_sem_post(stream->write_sem);
}

/* Before the next start and at destroy. The thread of an output that has ended is done
 * or about to be; libobs ends an output that never got a packet itself (#3739), and the
 * thread of that one still waits. */
static void hls_join(struct ffmpeg_muxer *stream)
{
	if (!stream->mux_thread_joinable)
		return;
	hls_end(stream, HLS_END_CLOSE, 0);
	pthread_join(stream->mux_thread, NULL);
	stream->mux_thread_joinable = false;
}

void ffmpeg_hls_mux_destroy(void *data);
void ffmpeg_hls_mux_destroy(void *data)
{
	struct ffmpeg_muxer *stream = data;

	if (stream) {
		hls_join(stream);

		pthread_mutex_destroy(&stream->write_mutex);
		os_sem_destroy(stream->write_sem);

		da_free(stream->mux_packets);
		da_free(stream->packet_buf);
		deque_free(&stream->packets);

		os_process_pipe_destroy(stream->pipe);
		dstr_free(&stream->path);
		dstr_free(&stream->printable_path);
		dstr_free(&stream->stream_key);
		dstr_free(&stream->muxer_settings);
		bfree(data);
	}
}

void *ffmpeg_hls_mux_create(obs_data_t *settings, obs_output_t *output);
void *ffmpeg_hls_mux_create(obs_data_t *settings, obs_output_t *output)
{
	struct ffmpeg_muxer *stream = bzalloc(sizeof(*stream));
	pthread_mutex_init_value(&stream->write_mutex);
	stream->output = output;

	/* init mutex, semaphore and event */
	if (pthread_mutex_init(&stream->write_mutex, NULL) != 0)
		goto fail;
	if (os_sem_init(&stream->write_sem, 0) != 0)
		goto fail;

	UNUSED_PARAMETER(settings);
	return stream;

fail:
	ffmpeg_hls_mux_destroy(stream);
	return NULL;
}

enum hls_next { HLS_NEXT_WAIT, HLS_NEXT_WRITE, HLS_NEXT_DONE, HLS_NEXT_LATE };

/* What the write thread does now, with the packet to write. */
static enum hls_next hls_next_packet(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	enum hls_next next = HLS_NEXT_WRITE;

	pthread_mutex_lock(&stream->write_mutex);
	if (stream->hls_end > HLS_END_FINISH)
		next = HLS_NEXT_DONE;
	else if (!stream->packets.size)
		next = stream->hls_end == HLS_END_FINISH ? HLS_NEXT_DONE : HLS_NEXT_WAIT;
	else if (stream->hls_end == HLS_END_FINISH && os_gettime_ns() >= stream->hls_deadline)
		next = HLS_NEXT_LATE;
	else
		deque_pop_front(&stream->packets, packet, sizeof(*packet));
	pthread_mutex_unlock(&stream->write_mutex);
	return next;
}

static bool hls_write(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	if (!stream->sent_headers) {
		if (!send_headers(stream))
			return false;
		stream->sent_headers = true;
	}
	return write_packet(stream, packet);
}

/* Closes the helper, which waits until it has exited, and reports the end once. */
static void hls_finish(struct ffmpeg_muxer *stream, bool failed)
{
	const int ret = os_process_pipe_destroy(stream->pipe);
	stream->pipe = NULL;
	stream->sent_headers = false;
	os_atomic_set_bool(&stream->active, false);
	os_atomic_set_bool(&stream->capturing, false);

	pthread_mutex_lock(&stream->write_mutex);
	const enum hls_end end = stream->hls_end;
	int code = stream->hls_code;
	while (stream->packets.size) {
		struct encoder_packet packet;
		deque_pop_front(&stream->packets, &packet, sizeof(packet));
		obs_encoder_packet_release(&packet);
	}
	pthread_mutex_unlock(&stream->write_mutex);

	info("Output of file '%s' stopped", stream->printable_path.array);

	/* A discarded queue cuts the stream off, whatever the helper makes of it. An
	 * error is never OBS_OUTPUT_DISCONNECTED: that would reconnect a stream the
	 * user has stopped. */
	if (!code && end <= HLS_END_FINISH && (failed || ret != FFM_SUCCESS))
		code = ret == FFM_UNSUPPORTED ? OBS_OUTPUT_UNSUPPORTED : OBS_OUTPUT_ERROR;

	if (end != HLS_END_CLOSE) {
		if (code) {
			/* signal_failure() may have set what the helper said. */
			if (code == OBS_OUTPUT_ERROR && !obs_output_get_last_error(stream->output))
				obs_output_set_last_error(stream->output, obs_module_text("HlsStreamIncomplete"));
			obs_output_signal_stop(stream->output, code);
		} else {
			obs_output_end_data_capture(stream->output);
		}
	}
	os_atomic_set_bool(&stream->stopping, false);
}

static void *hls_write_thread(void *data)
{
	struct ffmpeg_muxer *stream = data;
	struct encoder_packet packet;
	enum hls_next next;
	bool failed = false;

	while (!failed && (next = hls_next_packet(stream, &packet)) != HLS_NEXT_DONE) {
		if (next == HLS_NEXT_WAIT) {
			failed = os_sem_wait(stream->write_sem) != 0;
		} else if (next == HLS_NEXT_LATE) {
			warn("The helper did not take the end of the stream in time");
			failed = true;
		} else {
			failed = !hls_write(stream, &packet);
			obs_encoder_packet_release(&packet);
		}
	}

	hls_finish(stream, failed);
	return NULL;
}

bool ffmpeg_hls_mux_start(void *data);
bool ffmpeg_hls_mux_start(void *data)
{
	struct ffmpeg_muxer *stream = data;
	obs_service_t *service;
	const char *path_str;
	const char *stream_key;
	struct dstr path = {0};
	obs_encoder_t *vencoder;
	obs_data_t *settings;
	int keyint_sec;

	if (!obs_output_can_begin_data_capture(stream->output, 0))
		return false;
	hls_join(stream);
	if (!obs_output_initialize_encoders(stream->output, 0))
		return false;

	service = obs_output_get_service(stream->output);
	if (!service)
		return false;
	path_str = obs_service_get_connect_info(service, OBS_SERVICE_CONNECT_INFO_SERVER_URL);
	stream_key = obs_service_get_connect_info(service, OBS_SERVICE_CONNECT_INFO_STREAM_KEY);
	dstr_copy(&stream->stream_key, stream_key);
	dstr_copy(&path, path_str);
	dstr_replace(&path, "{stream_key}", stream_key);
	dstr_copy(&stream->muxer_settings, "method=PUT http_persistent=1 ignore_io_errors=1 ");
	dstr_catf(&stream->muxer_settings, "http_user_agent=libobs/%s", obs_get_version_string());

	vencoder = obs_output_get_video_encoder(stream->output);
	settings = obs_encoder_get_settings(vencoder);
	keyint_sec = (int)obs_data_get_int(settings, "keyint_sec");
	if (keyint_sec) {
		dstr_catf(&stream->muxer_settings, " hls_time=%d", keyint_sec);
		stream->keyint_sec = keyint_sec;
	}

	obs_data_release(settings);

	start_pipe(stream, path.array);
	dstr_free(&path);

	if (!stream->pipe) {
		obs_output_set_last_error(stream->output, obs_module_text("HelperProcessFailed"));
		warn("Failed to create process pipe");
		return false;
	}

	stream->hls_end = HLS_END_NONE;
	stream->hls_code = 0;
	stream->is_hls = true;
	stream->total_bytes = 0;
	output_stop_reset(&stream->stop_state);
	stream->dropped_frames = 0;
	stream->min_priority = 0;
	dstr_copy(&stream->printable_path, path_str);

	/* Before the thread, which clears them when it ends. */
	os_atomic_set_bool(&stream->active, true);
	os_atomic_set_bool(&stream->capturing, true);
	stream->mux_thread_joinable = pthread_create(&stream->mux_thread, NULL, hls_write_thread, stream) == 0;
	if (!stream->mux_thread_joinable) {
		os_atomic_set_bool(&stream->active, false);
		os_atomic_set_bool(&stream->capturing, false);
		os_process_pipe_destroy(stream->pipe);
		stream->pipe = NULL;
		return false;
	}

	obs_output_begin_data_capture(stream->output, 0);

	info("Writing to path '%s'...", stream->printable_path.array);
	return true;
}

static bool write_packet_to_buf(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	deque_push_back(&stream->packets, packet, sizeof(struct encoder_packet));
	return true;
}

static void drop_frames(struct ffmpeg_muxer *stream, int highest_priority)
{
	struct deque new_buf = {0};
	int num_frames_dropped = 0;

	deque_reserve(&new_buf, sizeof(struct encoder_packet) * 8);

	while (stream->packets.size) {
		struct encoder_packet packet;
		deque_pop_front(&stream->packets, &packet, sizeof(packet));

		/* do not drop audio data or video keyframes */
		if (packet.type == OBS_ENCODER_AUDIO || packet.drop_priority >= highest_priority) {
			deque_push_back(&new_buf, &packet, sizeof(packet));
		} else {
			num_frames_dropped++;
			obs_encoder_packet_release(&packet);
		}
	}

	deque_free(&stream->packets);
	stream->packets = new_buf;

	if (stream->min_priority < highest_priority)
		stream->min_priority = highest_priority;

	stream->dropped_frames += num_frames_dropped;
}

static bool find_first_video_packet(struct ffmpeg_muxer *stream, struct encoder_packet *first)
{
	size_t count = stream->packets.size / sizeof(*first);

	for (size_t i = 0; i < count; i++) {
		struct encoder_packet *cur = deque_data(&stream->packets, i * sizeof(*first));
		if (cur->type == OBS_ENCODER_VIDEO && !cur->keyframe) {
			*first = *cur;
			return true;
		}
	}
	return false;
}

void check_to_drop_frames(struct ffmpeg_muxer *stream, bool pframes);
void check_to_drop_frames(struct ffmpeg_muxer *stream, bool pframes)
{
	struct encoder_packet first;
	int64_t buffer_duration_usec;
	int priority = pframes ? OBS_NAL_PRIORITY_HIGHEST : OBS_NAL_PRIORITY_HIGH;
	int keyint_sec = stream->keyint_sec;
	int64_t drop_threshold_sec = keyint_sec ? 2 * keyint_sec : 10;

	if (!find_first_video_packet(stream, &first))
		return;

	buffer_duration_usec = stream->last_dts_usec - first.dts_usec;

	if (buffer_duration_usec > drop_threshold_sec * 1000000)
		drop_frames(stream, priority);
}

static bool add_video_packet(struct ffmpeg_muxer *stream, struct encoder_packet *packet)
{
	check_to_drop_frames(stream, false);
	check_to_drop_frames(stream, true);

	/* if currently dropping frames, drop packets until it reaches the
	 * desired priority */
	if (packet->drop_priority < stream->min_priority) {
		stream->dropped_frames++;
		return false;
	} else {
		stream->min_priority = 0;
	}

	stream->last_dts_usec = packet->dts_usec;
	return write_packet_to_buf(stream, packet);
}

void ffmpeg_hls_mux_data(void *data, struct encoder_packet *packet);
void ffmpeg_hls_mux_data(void *data, struct encoder_packet *packet)
{
	struct ffmpeg_muxer *stream = data;
	struct encoder_packet new_packet;
	bool added_packet = false;

	if (!active(stream))
		return;

	/* encoder failure */
	if (!packet) {
		hls_end(stream, HLS_END_FINISH, OBS_OUTPUT_ENCODE_ERROR);
		return;
	}

	if (stopping(stream)) {
		enum output_stop_action action = output_stop_check(&stream->stop_state, packet, stream->stop_ts);
		if (action == OUTPUT_STOP_END) {
			hls_end(stream, HLS_END_FINISH, 0);
			return;
		}
		if (action == OUTPUT_STOP_SKIP)
			return;
	}
	output_stop_written(&stream->stop_state, packet);

	if (packet->type == OBS_ENCODER_VIDEO) {
		const char *const codec = obs_encoder_get_codec(packet->encoder);
		if (strcmp(codec, "h264") == 0) {
			packet->drop_priority = obs_parse_avc_packet_priority(packet);
		}
#ifdef ENABLE_HEVC
		else if (strcmp(codec, "hevc") == 0) {
			packet->drop_priority = obs_parse_hevc_packet_priority(packet);
		}
#endif
	}
	obs_encoder_packet_ref(&new_packet, packet);

	pthread_mutex_lock(&stream->write_mutex);

	if (stream->hls_end == HLS_END_NONE && active(stream)) {
		added_packet = (packet->type == OBS_ENCODER_VIDEO) ? add_video_packet(stream, &new_packet)
								   : write_packet_to_buf(stream, &new_packet);
	}

	pthread_mutex_unlock(&stream->write_mutex);

	if (added_packet)
		os_sem_post(stream->write_sem);
	else
		obs_encoder_packet_release(&new_packet);
}

static void ffmpeg_hls_mux_stop(void *data, uint64_t ts)
{
	ffmpeg_mux_stop(data, ts);
	/* A forced stop gets no later packet that would end it. */
	if (!ts)
		hls_end(data, HLS_END_DISCARD, 0);
}

struct obs_output_info ffmpeg_hls_muxer = {
	.id = "ffmpeg_hls_muxer",
	.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK | OBS_OUTPUT_SERVICE,
	.protocols = "HLS",
#ifdef ENABLE_HEVC
	.encoded_video_codecs = "h264;hevc",
#else
	.encoded_video_codecs = "h264",
#endif
	.encoded_audio_codecs = "aac",
	.get_name = ffmpeg_hls_mux_getname,
	.create = ffmpeg_hls_mux_create,
	.destroy = ffmpeg_hls_mux_destroy,
	.start = ffmpeg_hls_mux_start,
	.stop = ffmpeg_hls_mux_stop,
	.encoded_packet = ffmpeg_hls_mux_data,
	.get_total_bytes = ffmpeg_mux_total_bytes,
	.get_dropped_frames = hls_stream_dropped_frames,
};

/* File-local macros: keep them out of the next source of a unity build. */
#undef do_log

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef warn
#undef info
#undef HLS_FINISH_NS
