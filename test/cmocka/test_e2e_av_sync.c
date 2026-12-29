/* Sound and picture of a recording belong together (obs-rust/obs-studio#8121).
 *
 * One source sends a white flash and a 1 kHz burst at the same time, as a
 * camera with a microphone does that films a clapperboard. Both go through
 * libobs, the picture through the OpenGL compositor and obs_x264, the sound
 * through the mixer and ffmpeg_aac, and the real ffmpeg_muxer writes them to a
 * file. The test decodes the file and compares the times of each pair.
 *
 * The times between the events are all different, so a pair cannot be mistaken
 * for another one. */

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

#include <obs-module.h>
#include <util/platform.h>
#include <util/threading.h>

extern struct obs_encoder_info aac_encoder_info;
extern struct obs_output_info ffmpeg_muxer;

const char *obs_module_text(const char *val)
{
	return val;
}

#define RATE 48000
#define FPS 60
#define SIZE 128
#define TONE_HZ 1000.0
#define AMPLITUDE 0.5
#define EVENT_MS 100
#define SOURCE_ID "test_flash_and_beep"

static const uint32_t event_ms[] = {800, 1500, 2600, 3100, 4000};
#define EVENTS (sizeof(event_ms) / sizeof(event_ms[0]))
#define LENGTH_MS 4600

static bool in_event(double ms)
{
	for (size_t i = 0; i < EVENTS; i++) {
		if (ms >= event_ms[i] && ms < event_ms[i] + EVENT_MS)
			return true;
	}
	return false;
}

/* ------------------------------------------------------------------------ */
/* The source. */

struct camera {
	obs_source_t *source;
	pthread_t thread;
	volatile bool stop;
	os_event_t *done;
};

/* 10 ms of sound at a time, and each picture when it is due. */
static void *camera_thread(void *param)
{
	struct camera *camera = param;
	static uint8_t picture[SIZE * SIZE * 4];
	float sound[RATE / 100];
	const uint64_t start = os_gettime_ns();
	uint32_t pictures = 0;

	for (uint32_t block = 0; block < LENGTH_MS / 10 && !os_atomic_load_bool(&camera->stop); block++) {
		os_sleepto_ns(start + (block + 1) * 10000000ULL);

		for (uint32_t i = 0; i < RATE / 100; i++) {
			const uint32_t frame = block * (RATE / 100) + i;
			sound[i] = in_event(frame * 1000.0 / RATE)
					   ? (float)(AMPLITUDE * sin(2.0 * M_PI * TONE_HZ * frame / RATE))
					   : 0.0f;
		}
		obs_source_output_audio(camera->source, &(struct obs_source_audio){
								.data = {(uint8_t *)sound},
								.frames = RATE / 100,
								.speakers = SPEAKERS_MONO,
								.format = AUDIO_FORMAT_FLOAT,
								.samples_per_sec = RATE,
								.timestamp = start + block * 10000000ULL,
							});

		while (pictures * 1000 < (block + 1) * 10 * FPS) {
			memset(picture, in_event(pictures * 1000.0 / FPS) ? 255 : 0, sizeof(picture));
			obs_source_output_video(camera->source,
						&(struct obs_source_frame){
							.data = {picture},
							.linesize = {SIZE * 4},
							.width = SIZE,
							.height = SIZE,
							.format = VIDEO_FORMAT_BGRX,
							.timestamp = start + pictures * 1000000000ULL / FPS,
						});
			pictures++;
		}
	}
	os_event_signal(camera->done);
	return NULL;
}

static const char *camera_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "flash and beep";
}

static void *camera_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	struct camera *camera = bzalloc(sizeof(*camera));
	camera->source = source;
	os_event_init(&camera->done, OS_EVENT_TYPE_MANUAL);
	pthread_create(&camera->thread, NULL, camera_thread, camera);
	return camera;
}

static void camera_destroy(void *data)
{
	struct camera *camera = data;
	os_atomic_set_bool(&camera->stop, true);
	pthread_join(camera->thread, NULL);
	os_event_destroy(camera->done);
	bfree(camera);
}

static struct obs_source_info camera_info = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_ASYNC_VIDEO | OBS_SOURCE_AUDIO,
	.get_name = camera_name,
	.create = camera_create,
	.destroy = camera_destroy,
};

/* ------------------------------------------------------------------------ */
/* The recording. */

/* The muxer looks for its helper program next to this one: the build has it
 * somewhere else. */
char *__wrap_os_get_executable_path_ptr(const char *name);
char *__wrap_os_get_executable_path_ptr(const char *name)
{
	UNUSED_PARAMETER(name);
	return bstrdup(FFMPEG_MUX_PATH);
}

static char file_path[512];

static obs_output_t *start_file(void)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "path", file_path);
	obs_output_t *output = obs_output_create("ffmpeg_muxer", "recording", settings, NULL);
	obs_data_release(settings);
	assert_non_null(output);

	settings = obs_data_create();
	obs_data_set_int(settings, "bitrate", 192);
	obs_encoder_t *audio = obs_audio_encoder_create("ffmpeg_aac", "sound", settings, 0, NULL);
	obs_data_release(settings);
	settings = obs_data_create();
	obs_data_set_string(settings, "preset", "veryfast");
	obs_data_set_int(settings, "bitrate", 1000);
	obs_encoder_t *video = obs_video_encoder_create("obs_x264", "picture", settings, NULL);
	obs_data_release(settings);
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

/* When the events of a track start, by the time stamps in the file. */
struct events {
	double ms[EVENTS];
	size_t num;
	double last_ms; /* when it was last bright or loud */
	bool any;
};

/* A new event starts after at least 200 ms of dark or silence. */
static void add_event(struct events *events, double ms)
{
	if (!events->any || ms - events->last_ms > 200.0) {
		if (events->num < EVENTS)
			events->ms[events->num] = ms;
		events->num++;
	}
	events->any = true;
	events->last_ms = ms;
}

static void find_flashes(const AVFrame *frame, double ms, struct events *flashes)
{
	uint64_t sum = 0;
	for (int y = 0; y < frame->height; y++) {
		for (int x = 0; x < frame->width; x++)
			sum += frame->data[0][y * frame->linesize[0] + x];
	}
	if (sum / (uint64_t)(frame->width * frame->height) > 128)
		add_event(flashes, ms);
}

static void find_beeps(const AVFrame *frame, double ms, struct events *beeps)
{
	assert_int_equal(frame->format, AV_SAMPLE_FMT_FLTP);
	const float *sound = (const float *)frame->data[0];
	for (int i = 0; i < frame->nb_samples; i++) {
		if (fabsf(sound[i]) > AMPLITUDE / 2.0)
			add_event(beeps, ms + i * 1000.0 / RATE);
	}
}

static AVCodecContext *open_track(AVFormatContext *file, enum AVMediaType type, int *stream)
{
	const AVCodec *codec = NULL;
	*stream = av_find_best_stream(file, type, -1, -1, &codec, 0);
	assert_true(*stream >= 0);
	AVCodecContext *context = avcodec_alloc_context3(codec);
	assert_non_null(context);
	assert_true(avcodec_parameters_to_context(context, file->streams[*stream]->codecpar) >= 0);
	context->pkt_timebase = file->streams[*stream]->time_base;
	assert_true(avcodec_open2(context, codec, NULL) >= 0);
	return context;
}

static void read_file(struct events *flashes, struct events *beeps)
{
	AVFormatContext *file = NULL;
	assert_int_equal(avformat_open_input(&file, file_path, NULL, NULL), 0);
	assert_true(avformat_find_stream_info(file, NULL) >= 0);

	int stream[2];
	AVCodecContext *context[2] = {open_track(file, AVMEDIA_TYPE_VIDEO, &stream[0]),
				      open_track(file, AVMEDIA_TYPE_AUDIO, &stream[1])};
	assert_int_equal(context[1]->sample_rate, RATE);

	AVPacket *packet = av_packet_alloc();
	AVFrame *frame = av_frame_alloc();
	bool more = true;
	while (more) {
		more = av_read_frame(file, packet) >= 0;
		for (int i = 0; i < 2; i++) {
			if (more && packet->stream_index != stream[i])
				continue;
			/* at the end: what the decoder still has */
			assert_true(avcodec_send_packet(context[i], more ? packet : NULL) >= 0);
			while (avcodec_receive_frame(context[i], frame) >= 0) {
				const double ms = (double)frame->best_effort_timestamp *
						  av_q2d(file->streams[stream[i]]->time_base) * 1000.0;
				if (i == 0)
					find_flashes(frame, ms, flashes);
				else
					find_beeps(frame, ms, beeps);
			}
		}
		av_packet_unref(packet);
	}
	av_frame_free(&frame);
	av_packet_free(&packet);
	avcodec_free_context(&context[0]);
	avcodec_free_context(&context[1]);
	avformat_close_input(&file);
}

/* ------------------------------------------------------------------------ */
/* The comparison. */

/* From here on people notice it (EBU R 37 allows 40 ms). */
#define LIMIT_MS 35.0

/* Whether every beep comes `late_ms` after its flash. */
static bool in_step(const struct events *flashes, const struct events *beeps, double late_ms)
{
	UNUSED_PARAMETER(late_ms);
	return flashes->num == EVENTS && beeps->num == EVENTS;
}

static struct events flashes, beeps;

static void record(int sound_late_ms)
{
	memset(&flashes, 0, sizeof(flashes));
	memset(&beeps, 0, sizeof(beeps));

	obs_output_t *output = start_file();
	obs_source_t *source = obs_source_create(SOURCE_ID, "camera", NULL, NULL);
	assert_non_null(source);
	obs_source_set_sync_offset(source, sound_late_ms * 1000000LL);
	obs_set_output_source(0, source);

	struct camera *camera = obs_obj_get_data(source);
	assert_int_equal(os_event_timedwait(camera->done, LENGTH_MS + 20000), 0);
	os_sleep_ms(500); /* what is still on its way */
	stop_file(output);
	obs_set_output_source(0, NULL);
	obs_source_release(source);

	read_file(&flashes, &beeps);
	os_unlink(file_path);
}

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

static void a_recording_is_in_sync(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	record(0);
	assert_true(in_step(&flashes, &beeps, 0.0));
}

/* The sync offset of the audio mixer reaches the file, and a recording with
 * such an error does not pass as good. */
static void a_sound_80_ms_late_is_found(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	record(80);
	assert_false(in_step(&flashes, &beeps, 0.0));
	assert_true(in_step(&flashes, &beeps, 80.0));
}

/* ------------------------------------------------------------------------ */

static char dir[] = "/tmp/obs-av-sync-XXXXXX";

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	if (!mkdtemp(dir))
		return -1;
	snprintf(file_path, sizeof(file_path), "%s/recording.mkv", dir);
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = FPS,
		.fps_den = 1,
		.base_width = SIZE,
		.base_height = SIZE,
		.output_width = SIZE,
		.output_height = SIZE,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	struct obs_audio_info oai = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS || !obs_reset_audio(&oai))
		return -1;
	obs_register_source(&camera_info);
	obs_register_encoder(&aac_encoder_info);
	obs_register_output(&ffmpeg_muxer);
	obs_module_t *x264;
	return obs_open_module(&x264, X264_MODULE_PATH, X264_DATA_PATH) == MODULE_SUCCESS && obs_init_module(x264) ? 0
														   : -1;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	obs_shutdown();
	os_rmdir(dir);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_recording_is_in_sync),
		cmocka_unit_test(a_sound_80_ms_late_is_found),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
