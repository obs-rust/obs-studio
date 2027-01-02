/* A recording has the colors and the frame rate of its own canvas
 * (obs-rust/obs-studio#8164).
 *
 * ffmpeg_muxer tells its helper program which colors and which frame rate to
 * write into the file. It took them from the main canvas, also when the encoder
 * records another one, such as a vertical canvas with other settings, or only
 * every second frame.
 *
 * The test records a second video next to the main one with the real obs_x264
 * and ffmpeg_muxer, and reads what the file says, not what is in the stream. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <libavformat/avformat.h>

#include <obs-module.h>
#include <util/platform.h>

extern struct obs_encoder_info aac_encoder_info;
extern struct obs_output_info ffmpeg_muxer;

const char *obs_module_text(const char *val)
{
	return val;
}

/* The muxer looks for its helper program next to this one: the build has it
 * somewhere else. */
char *__wrap_os_get_executable_path_ptr(const char *name);
char *__wrap_os_get_executable_path_ptr(const char *name)
{
	UNUSED_PARAMETER(name);
	return bstrdup(FFMPEG_MUX_PATH);
}

static char dir[] = "/tmp/obs-mux-canvas-XXXXXX";

static struct obs_video_info main_video = {
	.graphics_module = GRAPHICS_MODULE_PATH,
	.fps_num = 60,
	.fps_den = 1,
	.base_width = 128,
	.base_height = 64,
	.output_width = 128,
	.output_height = 64,
	.output_format = VIDEO_FORMAT_NV12,
	.colorspace = VIDEO_CS_709,
	.range = VIDEO_RANGE_PARTIAL,
	.gpu_conversion = true,
	.scale_type = OBS_SCALE_BICUBIC,
};

struct tags {
	int width, height;
	enum AVColorSpace space;
	enum AVColorRange range;
	enum AVColorPrimaries primaries;
	enum AVColorTransferCharacteristic transfer;
	double fps;        /* what the file says */
	double packet_fps; /* what its time stamps give */
};

static void read_tags(const char *path, struct tags *tags)
{
	AVFormatContext *file = NULL;
	/* without avformat_find_stream_info(), which looks into the stream */
	assert_int_equal(avformat_open_input(&file, path, NULL, NULL), 0);
	const AVStream *stream = NULL;
	for (unsigned i = 0; i < file->nb_streams; i++) {
		if (file->streams[i]->codecpar->codec_type == AVMEDIA_TYPE_VIDEO)
			stream = file->streams[i];
	}
	assert_non_null(stream);
	*tags = (struct tags){
		.width = stream->codecpar->width,
		.height = stream->codecpar->height,
		.space = stream->codecpar->color_space,
		.range = stream->codecpar->color_range,
		.primaries = stream->codecpar->color_primaries,
		.transfer = stream->codecpar->color_trc,
		.fps = av_q2d(stream->avg_frame_rate),
	};
	const int number = stream->index;
	AVPacket *packet = av_packet_alloc();
	int packets = 0;
	int64_t first = INT64_MAX, last = INT64_MIN;
	while (av_read_frame(file, packet) >= 0) {
		if (packet->stream_index == number) {
			packets++;
			first = packet->pts < first ? packet->pts : first;
			last = packet->pts > last ? packet->pts : last;
		}
		av_packet_unref(packet);
	}
	av_packet_free(&packet);
	assert_true(packets > 10);
	tags->packet_fps = (packets - 1) / ((double)(last - first) * av_q2d(stream->time_base));
	avformat_close_input(&file);
	fprintf(stderr, "%s: %dx%d, matrix %d, range %d, primaries %d, transfer %d, %.2f fps, by its packets %.2f\n",
		path, tags->width, tags->height, tags->space, tags->range, tags->primaries, tags->transfer, tags->fps,
		tags->packet_fps);
}

static void record(video_t *video, uint32_t divisor, const char *name, struct tags *tags)
{
	char path[512];
	snprintf(path, sizeof(path), "%s/%s", dir, name);
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "path", path);
	obs_output_t *output = obs_output_create("ffmpeg_muxer", "recording", settings, NULL);
	obs_data_release(settings);
	obs_encoder_t *picture = obs_video_encoder_create("obs_x264", "picture", NULL, NULL);
	obs_encoder_t *sound = obs_audio_encoder_create("ffmpeg_aac", "sound", NULL, 0, NULL);
	assert_non_null(output);
	assert_non_null(picture);
	assert_non_null(sound);
	obs_encoder_set_video(picture, video);
	if (divisor > 1)
		assert_true(obs_encoder_set_frame_rate_divisor(picture, divisor));
	obs_encoder_set_audio(sound, obs_get_audio());
	obs_output_set_video_encoder(output, picture);
	obs_output_set_audio_encoder(output, sound, 0);
	obs_encoder_release(picture); /* the output keeps them */
	obs_encoder_release(sound);

	assert_true(obs_output_start(output));
	os_sleep_ms(1000);
	obs_output_stop(output);
	for (int i = 0; i < 1000 && obs_output_active(output); i++)
		os_sleep_ms(10);
	assert_false(obs_output_active(output));
	assert_null(obs_output_get_last_error(output));
	obs_output_release(output);

	read_tags(path, tags);
	os_unlink(path);
}

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

static void check_colors(const struct tags *tags, bool sd, bool full)
{
	assert_int_equal(tags->space, sd ? AVCOL_SPC_SMPTE170M : AVCOL_SPC_BT709);
	assert_int_equal(tags->primaries, sd ? AVCOL_PRI_SMPTE170M : AVCOL_PRI_BT709);
	assert_int_equal(tags->transfer, sd ? AVCOL_TRC_SMPTE170M : AVCOL_TRC_BT709);
	assert_int_equal(tags->range, full ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG);
}

static void record_second_canvas(const char *name)
{
	struct obs_video_info vertical = main_video;
	vertical.base_width = vertical.output_width = 64;
	vertical.base_height = vertical.output_height = 128;
	vertical.colorspace = VIDEO_CS_601;
	vertical.range = VIDEO_RANGE_FULL;
	obs_view_t *view = obs_view_create();
	video_t *video = obs_view_add2(view, &vertical);
	assert_non_null(video);

	struct tags tags;
	record(video, 1, name, &tags);
	obs_view_remove(view);
	obs_view_destroy(view);

	assert_int_equal(tags.width, 64);
	assert_int_equal(tags.height, 128);
	assert_float_equal(tags.packet_fps, 60.0, 0.5);
	check_colors(&tags, true, true);
}

static void the_main_canvas_in_mkv(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	struct tags tags;
	record(obs_get_video(), 1, "main.mkv", &tags);
	assert_int_equal(tags.width, 128);
	check_colors(&tags, false, false);
	assert_float_equal(tags.fps, 60.0, 0.1);
	assert_float_equal(tags.packet_fps, 60.0, 0.5);
}

static void a_second_canvas_in_mkv(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	record_second_canvas("second.mkv");
}

static void a_second_canvas_in_mp4(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	record_second_canvas("second.mp4");
}

static void every_second_frame_in_mkv(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	struct tags tags;
	record(obs_get_video(), 2, "half.mkv", &tags);
	check_colors(&tags, false, false);
	assert_float_equal(tags.packet_fps, 30.0, 0.5);
	assert_float_equal(tags.fps, 30.0, 0.1);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	if (!mkdtemp(dir) || !obs_startup("en-US", NULL, NULL))
		return -1;
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (obs_reset_video(&main_video) != OBS_VIDEO_SUCCESS || !obs_reset_audio(&oai))
		return -1;
	obs_register_encoder(&aac_encoder_info);
	obs_register_output(&ffmpeg_muxer);
	obs_module_t *x264;
	if (obs_open_module(&x264, X264_MODULE_PATH, X264_DATA_PATH) != MODULE_SUCCESS)
		return -1;
	return obs_init_module(x264) ? 0 : -1;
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
		cmocka_unit_test(the_main_canvas_in_mkv),
		cmocka_unit_test(a_second_canvas_in_mkv),
		cmocka_unit_test(a_second_canvas_in_mp4),
		cmocka_unit_test(every_second_frame_in_mkv),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
