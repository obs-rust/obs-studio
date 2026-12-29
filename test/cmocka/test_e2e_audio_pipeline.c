/* A microphone's sound from a real PipeWire server to the OBS mixer
 * (obs-rust/obs-studio#8119).
 *
 * A stereo tone (997 Hz left, 1493 Hz right) plays into a private PipeWire
 * server, which hands it over in blocks of 1024 frames, the usual size on a
 * Linux desktop. The real pipewire_audio_capture source captures it, and once
 * more the real pulse_input_capture source, and libobs mixes it, encodes it,
 * records it to a file or plays it to the headphones. What comes out must still be the two tones:
 * test_pipewire_audio feeds the source small blocks by hand, and did not see
 * that blocks of more than 512 frames got wrong time stamps, which bent the
 * pitch (#8111).
 *
 * Run through test_pulse_monitor_device.py, which starts the server. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>

#include "plugins/linux-pipewire/pipewire-audio.c.h"

extern struct obs_source_info pulse_input_capture;
extern struct obs_encoder_info aac_encoder_info;
extern struct obs_encoder_info pcm_encoder_info;
extern struct obs_output_info ffmpeg_muxer;

const char *obs_module_text(const char *val)
{
	return val;
}

#define RATE 48000
#define QUANTUM 1024
#define TONE_NODE "obs-e2e-tone"
#define AMPLITUDE 0.5

static const double tone_hz[2] = {997.0, 1493.0};
/* A quiet tone in both channels, which shows if one of them is late. */
#define SHARED_HZ 37.0
#define SHARED_AMPLITUDE 0.05

static double sample_at(uint64_t position, int ch, double speed, double phase)
{
	const double t = speed * (double)position / RATE;
	return AMPLITUDE * sin(2.0 * M_PI * fmod(tone_hz[ch] * t, 1.0) + phase) +
	       SHARED_AMPLITUDE * sin(2.0 * M_PI * fmod(SHARED_HZ * t, 1.0) + phase);
}

/* ------------------------------------------------------------------------ */
/* The microphone: a PipeWire node that plays the two tones. */

static struct {
	struct pw_thread_loop *loop;
	struct pw_stream *stream;
	uint64_t position;
	volatile long largest_block;
} tone;

static void tone_process(void *unused)
{
	UNUSED_PARAMETER(unused);
	struct pw_buffer *b = pw_stream_dequeue_buffer(tone.stream);
	if (!b)
		return;

	struct spa_data *data = &b->buffer->datas[0];
	const uint32_t stride = 2 * sizeof(float);
	uint32_t frames = data->maxsize / stride;
	if (b->requested && b->requested < frames)
		frames = (uint32_t)b->requested;

	float *out = data->data;
	if (out) {
		for (uint32_t i = 0; i < frames; i++) {
			for (int ch = 0; ch < 2; ch++)
				*out++ = (float)sample_at(tone.position, ch, 1.0, 0.0);
			tone.position++;
		}
		data->chunk->offset = 0;
		data->chunk->stride = (int32_t)stride;
		data->chunk->size = frames * stride;
		if ((long)frames > os_atomic_load_long(&tone.largest_block))
			os_atomic_set_long(&tone.largest_block, (long)frames);
	}
	pw_stream_queue_buffer(tone.stream, b);
}

static const struct pw_stream_events tone_events = {
	PW_VERSION_STREAM_EVENTS,
	.process = tone_process,
};

static bool tone_start(void)
{
	tone.loop = pw_thread_loop_new("tone", NULL);
	if (!tone.loop)
		return false;

	struct pw_properties *props = pw_properties_new(PW_KEY_MEDIA_TYPE, "Audio", PW_KEY_MEDIA_CLASS, "Audio/Source",
							PW_KEY_NODE_NAME, TONE_NODE, PW_KEY_NODE_FORCE_QUANTUM, "1024",
							PW_KEY_NODE_FORCE_RATE, "48000", NULL);
	tone.stream = pw_stream_new_simple(pw_thread_loop_get_loop(tone.loop), TONE_NODE, props, &tone_events, NULL);
	if (!tone.stream)
		return false;

	uint8_t pod[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod, sizeof(pod));
	struct spa_audio_info_raw info =
		SPA_AUDIO_INFO_RAW_INIT(.format = SPA_AUDIO_FORMAT_F32, .rate = RATE, .channels = 2,
					.position = {SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR});
	const struct spa_pod *params[1] = {spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &info)};
	if (pw_stream_connect(tone.stream, PW_DIRECTION_OUTPUT, PW_ID_ANY,
			      PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_RT_PROCESS, params, 1) < 0)
		return false;
	return pw_thread_loop_start(tone.loop) >= 0;
}

static void tone_stop(void)
{
	if (!tone.loop)
		return;
	pw_thread_loop_lock(tone.loop);
	if (tone.stream)
		pw_stream_destroy(tone.stream);
	pw_thread_loop_unlock(tone.loop);
	pw_thread_loop_stop(tone.loop);
	pw_thread_loop_destroy(tone.loop);
	memset(&tone, 0, sizeof(tone));
}

/* ------------------------------------------------------------------------ */
/* What the mixer puts out. */

#define RECORD_FRAMES (RATE * 3)

struct recording {
	pthread_mutex_t mutex;
	bool armed;
	uint32_t frames;
	float data[2][RECORD_FRAMES];
};

static struct recording recording = {.mutex = PTHREAD_MUTEX_INITIALIZER};

static void keep(struct recording *r, const float *left, const float *right, uint32_t frames)
{
	pthread_mutex_lock(&r->mutex);
	if (r->armed) {
		uint32_t n = RECORD_FRAMES - r->frames;
		if (n > frames)
			n = frames;
		memcpy(&r->data[0][r->frames], left, n * sizeof(float));
		memcpy(&r->data[1][r->frames], right, n * sizeof(float));
		r->frames += n;
	}
	pthread_mutex_unlock(&r->mutex);
}

static void record(void *param, size_t mix_idx, struct audio_data *data)
{
	UNUSED_PARAMETER(mix_idx);
	keep(param, (const float *)data->data[0], (const float *)data->data[1], data->frames);
}

/* The headphones: a PipeWire sink that keeps what is played to it. */
#define PHONES_NODE "obs-e2e-phones"

static struct {
	struct pw_thread_loop *loop;
	struct pw_stream *stream;
} phones;

static void phones_process(void *unused)
{
	UNUSED_PARAMETER(unused);
	struct pw_buffer *b = pw_stream_dequeue_buffer(phones.stream);
	if (!b)
		return;

	const struct spa_data *data = &b->buffer->datas[0];
	if (data->data) {
		const float *in = (const float *)((const uint8_t *)data->data + data->chunk->offset);
		const uint32_t frames = data->chunk->size / (2 * sizeof(float));
		for (uint32_t i = 0; i < frames; i++)
			keep(&recording, &in[2 * i], &in[2 * i + 1], 1);
	}
	pw_stream_queue_buffer(phones.stream, b);
}

static const struct pw_stream_events phones_events = {
	PW_VERSION_STREAM_EVENTS,
	.process = phones_process,
};

static bool phones_start(void)
{
	phones.loop = pw_thread_loop_new("phones", NULL);
	if (!phones.loop)
		return false;

	struct pw_properties *props = pw_properties_new(PW_KEY_MEDIA_TYPE, "Audio", PW_KEY_MEDIA_CLASS, "Audio/Sink",
							PW_KEY_NODE_NAME, PHONES_NODE, PW_KEY_NODE_FORCE_QUANTUM,
							"1024", PW_KEY_NODE_FORCE_RATE, "48000", NULL);
	phones.stream =
		pw_stream_new_simple(pw_thread_loop_get_loop(phones.loop), PHONES_NODE, props, &phones_events, NULL);
	if (!phones.stream)
		return false;

	uint8_t pod[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod, sizeof(pod));
	struct spa_audio_info_raw info =
		SPA_AUDIO_INFO_RAW_INIT(.format = SPA_AUDIO_FORMAT_F32, .rate = RATE, .channels = 2,
					.position = {SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR});
	const struct spa_pod *params[1] = {spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &info)};
	if (pw_stream_connect(phones.stream, PW_DIRECTION_INPUT, PW_ID_ANY,
			      PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_RT_PROCESS, params, 1) < 0)
		return false;
	return pw_thread_loop_start(phones.loop) >= 0;
}

static void phones_stop(void)
{
	if (!phones.loop)
		return;
	pw_thread_loop_lock(phones.loop);
	if (phones.stream)
		pw_stream_destroy(phones.stream);
	pw_thread_loop_unlock(phones.loop);
	pw_thread_loop_stop(phones.loop);
	pw_thread_loop_destroy(phones.loop);
	memset(&phones, 0, sizeof(phones));
}

/* An output that decodes the packets of its audio encoder at once, and keeps
 * the sound in the recording. */
struct decoder {
	obs_output_t *output;
	AVCodecContext *context;
	AVFrame *frame;
	AVPacket *packet;
	int errors;
};

static const char *decoder_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "decoder";
}

static void *decoder_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	struct decoder *d = bzalloc(sizeof(*d));
	d->output = output;
	return d;
}

static void decoder_destroy(void *data)
{
	struct decoder *d = data;
	avcodec_free_context(&d->context);
	av_frame_free(&d->frame);
	av_packet_free(&d->packet);
	bfree(d);
}

static bool decoder_open(struct decoder *d)
{
	obs_encoder_t *encoder = obs_output_get_audio_encoder(d->output, 0);
	const bool aac = strcmp(obs_encoder_get_codec(encoder), "aac") == 0;
	const AVCodec *codec = avcodec_find_decoder(aac ? AV_CODEC_ID_AAC : AV_CODEC_ID_PCM_S16LE);
	d->context = codec ? avcodec_alloc_context3(codec) : NULL;
	d->frame = av_frame_alloc();
	d->packet = av_packet_alloc();
	if (!d->context || !d->frame || !d->packet)
		return false;

	d->context->sample_rate = RATE;
	av_channel_layout_default(&d->context->ch_layout, 2);
	uint8_t *extra = NULL;
	size_t size = 0;
	if (obs_encoder_get_extra_data(encoder, &extra, &size) && size) {
		d->context->extradata = av_mallocz(size + AV_INPUT_BUFFER_PADDING_SIZE);
		memcpy(d->context->extradata, extra, size);
		d->context->extradata_size = (int)size;
	}
	return avcodec_open2(d->context, codec, NULL) >= 0;
}

static bool decoder_start(void *data)
{
	struct decoder *d = data;
	if (!obs_output_can_begin_data_capture(d->output, 0) || !obs_output_initialize_encoders(d->output, 0) ||
	    !decoder_open(d))
		return false;
	return obs_output_begin_data_capture(d->output, 0);
}

static void decoder_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	struct decoder *d = data;
	obs_output_end_data_capture(d->output);
}

static void decoder_packet(void *data, struct encoder_packet *packet)
{
	struct decoder *d = data;
	if (!packet || av_new_packet(d->packet, (int)packet->size) < 0)
		return;
	memcpy(d->packet->data, packet->data, packet->size);
	if (avcodec_send_packet(d->context, d->packet) < 0)
		d->errors++;
	av_packet_unref(d->packet);

	while (avcodec_receive_frame(d->context, d->frame) >= 0) {
		const uint32_t frames = (uint32_t)d->frame->nb_samples;
		if (d->frame->format == AV_SAMPLE_FMT_FLTP) {
			keep(&recording, (const float *)d->frame->data[0], (const float *)d->frame->data[1], frames);
			continue;
		}
		/* AV_SAMPLE_FMT_S16, the only other one here */
		const int16_t *in = (const int16_t *)d->frame->data[0];
		for (uint32_t i = 0; i < frames; i++) {
			const float x[2] = {in[2 * i] / 32768.0f, in[2 * i + 1] / 32768.0f};
			keep(&recording, &x[0], &x[1], 1);
		}
	}
}

static struct obs_output_info decoder_info = {
	.id = "test_decoder",
	.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED,
	.get_name = decoder_name,
	.create = decoder_create,
	.destroy = decoder_destroy,
	.start = decoder_start,
	.stop = decoder_stop,
	.encoded_packet = decoder_packet,
	.encoded_audio_codecs = "aac;pcm_s16le",
};

static obs_output_t *start_decoder(const char *encoder_id)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "bitrate", 192);
	obs_encoder_t *encoder = obs_audio_encoder_create(encoder_id, "encoder", settings, 0, NULL);
	obs_data_release(settings);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());

	obs_output_t *output = obs_output_create("test_decoder", "decoder", NULL, NULL);
	assert_non_null(output);
	obs_output_set_audio_encoder(output, encoder, 0);
	obs_encoder_release(encoder); /* the output keeps it */
	assert_true(obs_output_start(output));
	return output;
}

static void stop_decoder(obs_output_t *output)
{
	obs_output_stop(output);
	for (int i = 0; i < 500 && obs_output_active(output); i++)
		os_sleep_ms(10);
	assert_false(obs_output_active(output));
	assert_int_equal(((struct decoder *)obs_obj_get_data(output))->errors, 0);
	obs_output_release(output);
}

/* The picture of the recording: one black H.264 picture of 64x64, again and
 * again. ffmpeg_muxer needs a video encoder. */
static uint8_t picture[] = {
	/* SPS and PPS */
	0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xc0, 0x0a, 0xdc, 0x42, 0x6c, 0x04, 0x40, 0x00, 0x00, 0x03, 0x00, 0x40,
	0x00, 0x00, 0x0f, 0x03, 0xc4, 0x89, 0xe0, 0x00, 0x00, 0x00, 0x01, 0x68, 0xce, 0x0f, 0x13, 0x20,
	/* the picture */
	0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x05, 0x73, 0x9f, 0xff, 0xff, 0x0f, 0x45, 0x00, 0x01, 0x42, 0xdf, 0x27,
	0x27, 0x27, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x80};
#define PICTURE_HEADER_SIZE 34

static const char *picture_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "black picture";
}

static void *picture_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void picture_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool picture_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	packet->data = picture + PICTURE_HEADER_SIZE;
	packet->size = sizeof(picture) - PICTURE_HEADER_SIZE;
	packet->pts = packet->dts = frame->pts;
	packet->type = OBS_ENCODER_VIDEO;
	packet->keyframe = true;
	*received = true;
	return true;
}

static bool picture_extra_data(void *data, uint8_t **extra, size_t *size)
{
	UNUSED_PARAMETER(data);
	*extra = picture;
	*size = PICTURE_HEADER_SIZE;
	return true;
}

static struct obs_encoder_info picture_info = {
	.id = "test_picture",
	.type = OBS_ENCODER_VIDEO,
	.codec = "h264",
	.get_name = picture_name,
	.create = picture_create,
	.destroy = picture_destroy,
	.encode = picture_encode,
	.get_extra_data = picture_extra_data,
};

/* The muxer looks for its helper program next to this one: the build has it
 * somewhere else. */
char *__wrap_os_get_executable_path_ptr(const char *name);
char *__wrap_os_get_executable_path_ptr(const char *name)
{
	UNUSED_PARAMETER(name);
	return bstrdup(FFMPEG_MUX_PATH);
}

static char file_path[512];

/* A recording to a file, as from the Start Recording button. */
static obs_output_t *start_file(const char *encoder_id)
{
	const char *dir = getenv("XDG_RUNTIME_DIR"); /* private, see test_pulse_monitor_device.py */
	assert_non_null(dir);
	snprintf(file_path, sizeof(file_path), "%s/recording.mkv", dir);

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "path", file_path);
	obs_output_t *output = obs_output_create("ffmpeg_muxer", "recording", settings, NULL);
	obs_data_release(settings);
	assert_non_null(output);

	settings = obs_data_create();
	obs_data_set_int(settings, "bitrate", 192);
	obs_encoder_t *audio = obs_audio_encoder_create(encoder_id, "encoder", settings, 0, NULL);
	obs_data_release(settings);
	obs_encoder_t *video = obs_video_encoder_create("test_picture", "picture", NULL, NULL);
	assert_non_null(audio);
	assert_non_null(video);
	obs_encoder_set_audio(audio, obs_get_audio());
	obs_encoder_set_video(video, obs_get_video());
	obs_output_set_audio_encoder(output, audio, 0);
	obs_output_set_video_encoder(output, video);
	obs_encoder_release(audio); /* the output keeps them */
	obs_encoder_release(video);
	assert_true(obs_output_start(output));
	return output;
}

static void stop_file(obs_output_t *output)
{
	obs_output_stop(output);
	for (int i = 0; i < 1000 && obs_output_active(output); i++)
		os_sleep_ms(10);
	assert_false(obs_output_active(output));
	const char *error = obs_output_get_last_error(output);
	if (error)
		fprintf(stderr, "the recording failed: %s\n", error);
	assert_null(error);
	obs_output_release(output);
}

/* Decodes the sound of the file. The recording gets the last RECORD_FRAMES
 * frames before TAIL_FRAMES: the start is where the encoder was still
 * settling (see SETTLE_MS), and the end is where the encoder stopped. Returns
 * false if the packets do not follow each other without a gap or an overlap. */
#define FILE_FRAMES (RATE * 20)
#define TAIL_FRAMES 4096
static bool read_file(void)
{
	static float sound[2][FILE_FRAMES];
	uint32_t frames = 0;
	AVFormatContext *file = NULL;
	const AVCodec *codec = NULL;
	assert_int_equal(avformat_open_input(&file, file_path, NULL, NULL), 0);
	assert_true(avformat_find_stream_info(file, NULL) >= 0);
	assert_int_equal(file->nb_streams, 2);
	const int stream = av_find_best_stream(file, AVMEDIA_TYPE_AUDIO, -1, -1, &codec, 0);
	assert_true(stream >= 0);
	AVCodecContext *context = avcodec_alloc_context3(codec);
	assert_non_null(context);
	assert_true(avcodec_parameters_to_context(context, file->streams[stream]->codecpar) >= 0);
	assert_int_equal(context->sample_rate, RATE);
	assert_int_equal(context->ch_layout.nb_channels, 2);
	assert_true(avcodec_open2(context, codec, NULL) >= 0);

	AVPacket *packet = av_packet_alloc();
	AVFrame *frame = av_frame_alloc();
	const double tick_ms = av_q2d(file->streams[stream]->time_base) * 1000.0;
	const double packet_ms = context->frame_size * 1000.0 / RATE;
	double first_ms = 0.0, worst_ms = 0.0;
	int packets = 0, errors = 0;
	while (av_read_frame(file, packet) >= 0) {
		if (packet->stream_index == stream) {
			const double ms = (double)packet->pts * tick_ms;
			if (!packets)
				first_ms = ms;
			const double off_ms = fabs(ms - first_ms - packets * packet_ms);
			if (off_ms > worst_ms)
				worst_ms = off_ms;
			packets++;
			if (avcodec_send_packet(context, packet) < 0)
				errors++;
			while (avcodec_receive_frame(context, frame) >= 0) {
				assert_int_equal(frame->format, AV_SAMPLE_FMT_FLTP);
				const uint32_t n = (uint32_t)frame->nb_samples;
				assert_true(frames + n <= FILE_FRAMES);
				for (int ch = 0; ch < 2; ch++)
					memcpy(&sound[ch][frames], frame->data[ch], n * sizeof(float));
				frames += n;
			}
		}
		av_packet_unref(packet);
	}
	av_frame_free(&frame);
	av_packet_free(&packet);
	avcodec_free_context(&context);
	avformat_close_input(&file);
	os_unlink(file_path);

	fprintf(stderr, "file: %d packets, %u frames, time stamps off by up to %.2f ms, %d errors\n", packets, frames,
		worst_ms, errors);
	assert_int_equal(errors, 0);
	assert_true(frames >= RECORD_FRAMES + TAIL_FRAMES);
	const uint32_t start = frames - TAIL_FRAMES - RECORD_FRAMES;
	for (int ch = 0; ch < 2; ch++)
		memcpy(recording.data[ch], &sound[ch][start], sizeof(recording.data[ch]));
	/* MKV rounds to a millisecond. */
	return worst_ms <= 1.5;
}

/* Records the mixer's output, RECORD_FRAMES frames of it. */
static bool record_output(void)
{
	pthread_mutex_lock(&recording.mutex);
	recording.frames = 0;
	recording.armed = true;
	pthread_mutex_unlock(&recording.mutex);

	bool full = false;
	for (int i = 0; i < 800 && !full; i++) {
		os_sleep_ms(10);
		pthread_mutex_lock(&recording.mutex);
		full = recording.frames == RECORD_FRAMES;
		recording.armed = !full;
		pthread_mutex_unlock(&recording.mutex);
	}
	return full;
}

/* ------------------------------------------------------------------------ */
/* The measurements. */

struct quality {
	double level;         /* amplitude of the channel's own tone */
	double snr_db;        /* the tone against everything else, distortion included */
	double pitch_hz;      /* how far the tone is off */
	double separation_db; /* the tone against the other channel's tone */
	double worst;         /* the largest single error, a click */
	double shared_phase;  /* of the tone in both channels */
};

/* The part of the signal at a frequency, as sine and cosine amplitude. Whole
 * windows of 1 s hold whole periods of both tones, so they do not mix. */
static void component(const float *x, uint32_t start, uint32_t frames, double hz, double *s, double *c)
{
	*s = *c = 0.0;
	for (uint32_t i = 0; i < frames; i++) {
		const double angle = 2.0 * M_PI * fmod(hz * (double)(start + i) / RATE, 1.0);
		*s += x[start + i] * sin(angle);
		*c += x[start + i] * cos(angle);
	}
	*s *= 2.0 / frames;
	*c *= 2.0 / frames;
}

static double ratio_db(double a, double b)
{
	return b > 0.0 ? 20.0 * log10(a / b) : 200.0;
}

static struct quality measure(const float *x, int ch)
{
	struct quality q;
	double s, c, s0, c0, s1, c1, s2, c2;

	component(x, 0, RECORD_FRAMES, tone_hz[ch], &s, &c);
	q.level = hypot(s, c);
	component(x, 0, RECORD_FRAMES, SHARED_HZ, &s2, &c2);
	q.shared_phase = atan2(c2, s2);

	/* A tone that is off by d Hz turns by d periods per second. */
	component(x, 0, RATE, tone_hz[ch], &s0, &c0);
	component(x, RECORD_FRAMES - RATE, RATE, tone_hz[ch], &s1, &c1);
	const double turn = atan2(c1 * s0 - s1 * c0, s1 * s0 + c1 * c0);
	q.pitch_hz = fabs(turn / (2.0 * M_PI) / ((double)(RECORD_FRAMES - RATE) / RATE));

	double noise = 0.0;
	q.worst = 0.0;
	for (uint32_t i = 0; i < RECORD_FRAMES; i++) {
		const double angle = 2.0 * M_PI * fmod(tone_hz[ch] * i / RATE, 1.0);
		const double shared = 2.0 * M_PI * fmod(SHARED_HZ * i / RATE, 1.0);
		const double error = x[i] - s * sin(angle) - c * cos(angle) - s2 * sin(shared) - c2 * cos(shared);
		noise += error * error;
		if (fabs(error) > q.worst)
			q.worst = fabs(error);
	}
	q.snr_db = ratio_db(q.level / M_SQRT2, sqrt(noise / RECORD_FRAMES));

	component(x, 0, RECORD_FRAMES, tone_hz[!ch], &s1, &c1);
	q.separation_db = ratio_db(q.level, hypot(s1, c1));
	return q;
}

/* How clean the tone must be. `level` and `worst` are relative to the level. */
struct limits {
	double level;
	double snr_db;
	double worst;
};
static const struct limits UNCHANGED = {.level = 0.02, .snr_db = 70.0, .worst = 0.02};

static bool is_the_tone(const struct quality *q, double level, const struct limits *limits)
{
	return fabs(q->level / level - 1.0) < limits->level && q->snr_db >= limits->snr_db && q->pitch_hz < 0.05 &&
	       q->separation_db >= 60.0 && q->worst < limits->worst * level;
}

/* Every suppressor leaves small errors, if only from its 16-bit samples: a tone
 * without them (over 140 dB) did not go through it. */
#define UNTOUCHED_DB 120.0

/* How many samples the right channel comes after the left one: the shared tone
 * tells up to half its period, 648 samples. AAC makes both channels the same if
 * they differ this little, so behind it a lag shows from about 4 samples on. */
static double channel_lag(const struct quality q[2])
{
	return remainder(q[0].shared_phase - q[1].shared_phase, 2.0 * M_PI) / (2.0 * M_PI) * RATE / SHARED_HZ;
}

static bool in_step(const char *what, const struct quality q[2])
{
	const double lag = channel_lag(q);
	fprintf(stderr, "%s: the right channel is %.3f samples late\n", what, lag);
	return fabs(lag) < 0.5;
}

static void print_quality(const char *what, int ch, const struct quality *q)
{
	fprintf(stderr, "%s, %s: level %.4f, SNR %.1f dB, pitch off by %.4f Hz, separation %.1f dB, worst error %.5f\n",
		what, ch ? "right" : "left", q->level, q->snr_db, q->pitch_hz, q->separation_db, q->worst);
}

/* ------------------------------------------------------------------------ */

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

/* libobs mixes the sources of its video outputs, so it needs one. */
static bool start_video(void)
{
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	return obs_reset_video(&ovi) == OBS_VIDEO_SUCCESS;
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	pw_init(NULL, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	struct obs_audio_info oai = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (!start_video() || !obs_reset_audio(&oai))
		return -1;
	obs_register_source(&pipewire_audio_capture_info);
	obs_register_source(&pulse_input_capture);
	obs_register_encoder(&aac_encoder_info);
	obs_register_encoder(&pcm_encoder_info);
	obs_register_encoder(&picture_info);
	obs_register_output(&decoder_info);
	obs_register_output(&ffmpeg_muxer);
	obs_register_output(&pipewire_audio_output_info);
	obs_module_t *filters;
	if (obs_open_module(&filters, FILTERS_MODULE_PATH, FILTERS_DATA_PATH) != MODULE_SUCCESS ||
	    !obs_init_module(filters))
		return -1;
	return tone_start() && phones_start() ? 0 : -1;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	phones_stop();
	tone_stop();
	obs_shutdown();
	pw_deinit();
	return 0;
}

/* The measurements on their own, without a server: each kind of damage must
 * fail them, and a clean tone pass. */
enum damage {
	NOTHING,
	CLICK,    /* one wrong sample */
	GAP,      /* 5 ms of silence */
	REPEAT,   /* 64 samples twice, 64 lost */
	CLIPPING, /* cut off at 90 % */
	SWAPPED,  /* left and right */
	MERGED,   /* both channels the same */
	PITCH,    /* a tenth of a percent too fast */
	LATE,     /* the right channel one sample late */
	DAMAGES,
};

static const char *const damage_names[DAMAGES] = {"nothing", "click",  "gap",   "repeat", "clipping",
						  "swapped", "merged", "pitch", "late"};

static void play(float data[2][RECORD_FRAMES], enum damage damage)
{
	const uint32_t at = RATE + 1234;
	const double speed = damage == PITCH ? 1.001 : 1.0;

	for (uint32_t i = 0; i < RECORD_FRAMES; i++) {
		const uint32_t from = damage == REPEAT && i >= at && i < at + 64 ? i - 64 : i;
		double x[2];
		for (int ch = 0; ch < 2; ch++)
			x[ch] = sample_at(from + 1 - (damage == LATE && ch == 1), ch, speed, 0.3);
		if (damage == CLICK && i == at)
			x[0] += 0.05;
		if (damage == GAP && i >= at && i < at + RATE / 200)
			x[0] = x[1] = 0.0;
		if (damage == CLIPPING)
			x[0] = fmax(-0.9 * AMPLITUDE, fmin(0.9 * AMPLITUDE, x[0]));
		if (damage == MERGED)
			x[0] = x[1] = (x[0] + x[1]) / 2.0;
		data[damage == SWAPPED][i] = (float)x[0];
		data[damage != SWAPPED][i] = (float)x[1];
	}
}

static void damage_fails_the_measurements(void **state)
{
	UNUSED_PARAMETER(state);
	static float data[2][RECORD_FRAMES];

	int wrong = 0;
	for (enum damage damage = NOTHING; damage < DAMAGES; damage++) {
		play(data, damage);
		bool good = true;
		struct quality q[2];
		for (int ch = 0; ch < 2; ch++) {
			q[ch] = measure(data[ch], ch);
			print_quality(damage_names[damage], ch, &q[ch]);
			good = good && is_the_tone(&q[ch], AMPLITUDE, &UNCHANGED);
		}
		good = in_step(damage_names[damage], q) && good;
		if (good != (damage == NOTHING)) {
			fprintf(stderr, "%s: the measurements %s\n", damage_names[damage], good ? "pass" : "fail");
			wrong++;
		}
	}
	assert_int_equal(wrong, 0);
}

/* What the filters do to a tone below their thresholds. */
#define GAIN_DB -20.0
#define MAKEUP_DB 6.0

static void add_filter(obs_source_t *source, const char *id, const char *setting, double value)
{
	obs_data_t *settings = obs_data_create();
	if (setting)
		obs_data_set_double(settings, setting, value);
	obs_source_t *filter = obs_source_create(id, id, settings, NULL);
	obs_data_release(settings);
	assert_non_null(filter);
	obs_source_filter_add(source, filter);
	obs_source_release(filter);
}

static void add_noise_suppression(obs_source_t *source, const char *method, int level_db)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "method", method);
	obs_data_set_int(settings, "suppress_level", level_db);
	obs_source_t *filter = obs_source_create("noise_suppress_filter_v2", method, settings, NULL);
	obs_data_release(settings);
	assert_non_null(filter);
	obs_source_filter_add(source, filter);
	obs_source_release(filter);
}

/* Tools > Low-Latency Audio Outputs, without the monitoring mix: the sound of
 * the first track (#8315). */
static obs_output_t *start_low_latency(void)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "device_id", PHONES_NODE);
	obs_data_set_bool(settings, "use_monitoring", false);
	obs_output_t *output = obs_output_create("pipewire_audio_output", "low latency", settings, NULL);
	obs_data_release(settings);
	assert_non_null(output);
	assert_true(obs_output_start(output));
	return output;
}

static void stop_low_latency(obs_output_t *output)
{
	obs_output_stop(output);
	for (int i = 0; i < 1000 && obs_output_active(output); i++)
		os_sleep_ms(10);
	assert_false(obs_output_active(output));
	obs_output_release(output);
}

/* The way of the sound from the server to the recording. */
struct path {
	const char *name;
	const char *source;
	bool filters;
	const char *suppressor; /* a method of the noise suppression filter */
	int suppress_db;        /* only Speex has a level */
	bool shifts_low_tones;  /* and not by the same time in both channels */
	const char *encoder;    /* NULL: right from the mixer */
	bool file;              /* through a file, not right from the encoder */
	bool monitor;           /* what the headphones get instead */
	bool low_latency;       /* the headphones get the mix from the PipeWire output */
	struct limits limits;
};

/* The AAC encoder needs time to reach its quality: in the first 0.8 to 2.3 s
 * of a file the errors are 20 to 100 times larger than later, while the
 * mixer's sound is clean. The part of the file that is measured, counted from
 * its end, must start after that. */
#define SETTLE_MS 3000

/* One capture with a new source: true if the tone comes out. */
static bool capture(const struct path *path)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "device_id", TONE_NODE);
	obs_source_t *source = obs_source_create(path->source, "mic", settings, NULL);
	obs_data_release(settings);
	assert_non_null(source);

	double level = AMPLITUDE;
	if (path->suppressor) {
		add_noise_suppression(source, path->suppressor, path->suppress_db);
		level *= pow(10.0, path->suppress_db / 20.0);
	}
	if (path->filters) {
		/* Quieter than the thresholds of the compressor (-18 dB) and
		 * the limiter (-6 dB), so neither may change the shape. */
		add_filter(source, "gain_filter", "db", GAIN_DB);
		add_filter(source, "compressor_filter", "output_gain", MAKEUP_DB);
		add_filter(source, "limiter_filter", NULL, 0.0);
		level *= pow(10.0, (GAIN_DB + MAKEUP_DB) / 20.0);
	}

	obs_output_t *output = NULL;
	if (path->monitor) {
		assert_true(obs_set_audio_monitoring_device(PHONES_NODE, PHONES_NODE));
		obs_source_set_monitoring_enabled(source, true);
	} else if (path->low_latency) {
		output = start_low_latency();
	} else if (path->encoder && !path->file) {
		output = start_decoder(path->encoder);
	} else {
		/* for a file it only tells when there is enough sound */
		if (path->file)
			output = start_file(path->encoder);
		obs_add_raw_audio_callback(0, NULL, record, &recording);
	}
	obs_set_output_source(0, source);

	/* The first sound can come late: PipeWire links the two streams while
	 * libobs is already mixing. */
	os_sleep_ms(1500);
	const bool full = record_output();
	if (path->file) {
		os_sleep_ms(SETTLE_MS);
		stop_file(output);
	} else if (path->low_latency) {
		stop_low_latency(output);
	} else if (output)
		stop_decoder(output);
	if (!path->monitor && !path->low_latency && (path->file || !path->encoder))
		obs_remove_raw_audio_callback(0, record, &recording);
	obs_set_output_source(0, NULL);
	obs_source_release(source);
	assert_true(full);

	bool good = !path->file || read_file();
	struct quality q[2];
	for (int ch = 0; ch < 2; ch++) {
		q[ch] = measure(recording.data[ch], ch);
		print_quality(path->name, ch, &q[ch]);
		good = good && is_the_tone(&q[ch], level, &path->limits);
		if (path->suppressor && q[ch].snr_db > UNTOUCHED_DB) {
			fprintf(stderr, "%s: the noise suppression did nothing\n", path->name);
			good = false;
		}
	}
	return (in_step(path->name, q) || path->shifts_low_tones) && good;
}

/* On an overloaded machine without real-time priority the sound now and then
 * reaches libobs too late: it puts out a step of silence, or takes the delay
 * for a drifting clock and bends the pitch for a while. A fault like #8111
 * does so in every capture, so one of three must be clean. */
#define CAPTURES 3

static void capture_and_check(const struct path *path)
{
	if (!have_display())
		skip();

	bool good = false;
	for (int i = 0; i < CAPTURES && !good; i++)
		good = capture(path);

	fprintf(stderr, "largest block of the server: %ld frames\n", os_atomic_load_long(&tone.largest_block));
	assert_int_equal(os_atomic_load_long(&tone.largest_block), QUANTUM);
	assert_true(good);
}

static void captured_tone_is_clean(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "PipeWire", .source = "pipewire_audio_capture", .limits = UNCHANGED});
}

/* The same through pipewire-pulse, as in a scene collection from before the
 * PipeWire source. */
static void pulse_capture_is_clean(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "PulseAudio", .source = "pulse_input_capture", .limits = UNCHANGED});
}

/* A microphone with the usual filters: noise suppression, gain, compressor and
 * limiter. Speex at 0 dB suppresses nothing, but the sound still goes through
 * its blocks of 10 ms and its 16-bit samples. */
static void filters_below_the_threshold_only_change_the_level(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "filters",
					 .source = "pipewire_audio_capture",
					 .suppressor = "speex",
					 .suppress_db = 0,
					 .filters = true,
					 .limits = UNCHANGED});
}

/* To Speex a steady tone is noise: it gets quieter by the level of the filter,
 * here the default, and is not distorted. */
static void speex_makes_a_steady_tone_quieter(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "Speex",
					 .source = "pipewire_audio_capture",
					 .suppressor = "speex",
					 .suppress_db = -30,
					 .limits = {.level = 0.05, .snr_db = 35.0, .worst = 0.1}});
}

/* RNNoise, the default method, takes these tones for a voice and keeps them. It
 * changes the level of each frequency band a little all the time. */
static void rnnoise_keeps_the_tone(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "RNNoise",
					 .source = "pipewire_audio_capture",
					 .suppressor = "rnnoise",
					 .shifts_low_tones = true,
					 .limits = {.level = 0.05, .snr_db = 40.0, .worst = 0.05}});
}

/* As in a recording: encoded by OBS and decoded again. */
static void pcm_keeps_the_tone(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "PCM",
					 .source = "pipewire_audio_capture",
					 .encoder = "ffmpeg_pcm_s16le",
					 .limits = UNCHANGED});
}

static void aac_keeps_the_tone(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "AAC",
					 .source = "pipewire_audio_capture",
					 .encoder = "ffmpeg_aac",
					 .limits = {.level = 0.02, .snr_db = 50.0, .worst = 0.05}});
}

/* A whole recording: encoded, sent to the muxer's helper program, written to a
 * file, and read again as a player does. */
static void recorded_file_keeps_the_tone(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "MKV",
					 .source = "pipewire_audio_capture",
					 .encoder = "ffmpeg_aac",
					 .file = true,
					 .limits = {.level = 0.02, .snr_db = 50.0, .worst = 0.05}});
}

/* What the user hears of the microphone in the headphones. */
static void monitoring_is_clean(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "monitoring",
					 .source = "pipewire_audio_capture",
					 .monitor = true,
					 .limits = UNCHANGED});
}

static void low_latency_output_plays_the_mix(void **state)
{
	UNUSED_PARAMETER(state);
	capture_and_check(&(struct path){.name = "low latency",
					 .source = "pipewire_audio_capture",
					 .low_latency = true,
					 .limits = UNCHANGED});
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(damage_fails_the_measurements),
		cmocka_unit_test(captured_tone_is_clean),
		cmocka_unit_test(pulse_capture_is_clean),
		cmocka_unit_test(filters_below_the_threshold_only_change_the_level),
		cmocka_unit_test(speex_makes_a_steady_tone_quieter),
		cmocka_unit_test(rnnoise_keeps_the_tone),
		cmocka_unit_test(pcm_keeps_the_tone),
		cmocka_unit_test(aac_keeps_the_tone),
		cmocka_unit_test(recorded_file_keeps_the_tone),
		cmocka_unit_test(monitoring_is_clean),
		cmocka_unit_test(low_latency_output_plays_the_mix),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
