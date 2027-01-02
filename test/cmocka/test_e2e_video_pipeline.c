/* The picture of a recording is the picture on the canvas
 * (obs-rust/obs-studio#8120).
 *
 * A source draws a known picture for each frame of the canvas: the frame's
 * number as a bar code, color bars, gray steps and moving squares. It goes
 * through the OpenGL compositor, the scaler and the conversion to YUV, is
 * encoded by obs_x264 and written to a file by the real ffmpeg_muxer. The test
 * decodes the file and compares every frame with the picture that was drawn.
 *
 * So it finds a wrong color matrix or range, wrong color tags, frames that are
 * lost, doubled or in the wrong order, and a picture that gets blurred. */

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

#include <graphics/graphics.h>
#include <obs-module.h>
#include <util/platform.h>
#include <util/threading.h>

extern struct obs_encoder_info aac_encoder_info;
extern struct obs_output_info ffmpeg_muxer;

const char *obs_module_text(const char *val)
{
	return val;
}

#define FPS 30
#define WIDTH 320
#define HEIGHT 240
#define SOURCE_ID "test_card"

/* ------------------------------------------------------------------------ */
/* The picture. */

#define CODE_HEIGHT 16 /* 20 cells: 16 bits of the frame number, 4 to check it */
#define CODE_CELLS 20
#define BARS_END 128
#define GRAYS_END 176
#define NUM_BARS 8
#define NUM_GRAYS 16

static const uint8_t bars[NUM_BARS][3] = {
	{191, 191, 191}, {191, 191, 0}, {0, 191, 191}, {0, 191, 0},
	{191, 0, 191},   {191, 0, 0},   {0, 0, 191},   {255, 255, 255},
};

static uint32_t code_of(uint32_t number)
{
	number &= 0xffff;
	const uint32_t check = (number ^ number >> 4 ^ number >> 8 ^ number >> 12 ^ 0x5) & 0xf;
	return number << 4 | check;
}

/* The color of a pixel in the frame with this number. */
static void pixel(uint32_t number, int x, int y, uint8_t rgb[3])
{
	uint8_t gray;
	if (y < CODE_HEIGHT) {
		gray = code_of(number) >> (CODE_CELLS - 1 - x * CODE_CELLS / WIDTH) & 1 ? 255 : 0;
	} else if (y < BARS_END) {
		memcpy(rgb, bars[x * NUM_BARS / WIDTH], 3);
		return;
	} else if (y < GRAYS_END) {
		gray = (uint8_t)(x * NUM_GRAYS / WIDTH * 17);
	} else {
		gray = ((x + (int)number * 2) / 16 + y / 16) % 2 ? 200 : 40;
	}
	memset(rgb, gray, 3);
}

struct card {
	gs_texture_t *texture;
	uint32_t number;
	uint8_t bgrx[HEIGHT][WIDTH][4];
};

static const char *card_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "test card";
}

static void *card_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	UNUSED_PARAMETER(source);
	struct card *card = bzalloc(sizeof(*card));
	obs_enter_graphics();
	card->texture = gs_texture_create(WIDTH, HEIGHT, GS_BGRX, 1, NULL, GS_DYNAMIC);
	obs_leave_graphics();
	return card;
}

static void card_destroy(void *data)
{
	struct card *card = data;
	obs_enter_graphics();
	gs_texture_destroy(card->texture);
	obs_leave_graphics();
	bfree(card);
}

/* Once for each frame of the canvas. */
static void card_tick(void *data, float seconds)
{
	UNUSED_PARAMETER(seconds);
	struct card *card = data;
	card->number++;
	for (int y = 0; y < HEIGHT; y++) {
		for (int x = 0; x < WIDTH; x++) {
			uint8_t rgb[3];
			pixel(card->number, x, y, rgb);
			for (int i = 0; i < 3; i++)
				card->bgrx[y][x][i] = rgb[2 - i];
		}
	}
}

static void card_render(void *data, gs_effect_t *effect)
{
	UNUSED_PARAMETER(effect);
	struct card *card = data;
	gs_texture_set_image(card->texture, &card->bgrx[0][0][0], WIDTH * 4, false);
	obs_source_draw(card->texture, 0, 0, 0, 0, false);
}

static uint32_t card_width(void *unused)
{
	UNUSED_PARAMETER(unused);
	return WIDTH;
}

static uint32_t card_height(void *unused)
{
	UNUSED_PARAMETER(unused);
	return HEIGHT;
}

static struct obs_source_info card_info = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = card_name,
	.create = card_create,
	.destroy = card_destroy,
	.video_tick = card_tick,
	.video_render = card_render,
	.get_width = card_width,
	.get_height = card_height,
};

/* ------------------------------------------------------------------------ */
/* The recording. */

struct format {
	const char *name;
	enum video_format format;
	enum video_colorspace space;
	enum video_range_type range;
	uint32_t width, height;
	const char *file;
};

static const struct format hd = {"BT.709 limited", VIDEO_FORMAT_NV12, VIDEO_CS_709, VIDEO_RANGE_PARTIAL, WIDTH,
				 HEIGHT,           "recording.mkv"};
static const struct format hd_full = {"BT.709 full", VIDEO_FORMAT_NV12, VIDEO_CS_709, VIDEO_RANGE_FULL, WIDTH,
				      HEIGHT,        "recording.mkv"};
static const struct format sd = {
	"BT.601 limited, MP4", VIDEO_FORMAT_I420, VIDEO_CS_601, VIDEO_RANGE_PARTIAL, WIDTH, HEIGHT, "recording.mp4"};
static const struct format small = {"half the size", VIDEO_FORMAT_NV12, VIDEO_CS_709,   VIDEO_RANGE_PARTIAL,
				    WIDTH / 2,       HEIGHT / 2,        "recording.mkv"};

/* The muxer looks for its helper program next to this one: the build has it
 * somewhere else. */
char *__wrap_os_get_executable_path_ptr(const char *name);
char *__wrap_os_get_executable_path_ptr(const char *name)
{
	UNUSED_PARAMETER(name);
	return bstrdup(FFMPEG_MUX_PATH);
}

static char dir[] = "/tmp/obs-video-XXXXXX";
static char file_path[512];

static obs_output_t *start_file(void)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "path", file_path);
	obs_output_t *output = obs_output_create("ffmpeg_muxer", "recording", settings, NULL);
	obs_data_release(settings);
	assert_non_null(output);

	settings = obs_data_create();
	obs_data_set_string(settings, "preset", "veryfast");
	obs_data_set_string(settings, "rate_control", "CRF");
	obs_data_set_int(settings, "crf", 12);
	obs_encoder_t *video = obs_video_encoder_create("obs_x264", "picture", settings, NULL);
	obs_data_release(settings);
	obs_encoder_t *audio = obs_audio_encoder_create("ffmpeg_aac", "sound", NULL, 0, NULL);
	assert_non_null(video);
	assert_non_null(audio);
	obs_encoder_set_video(video, obs_get_video());
	obs_encoder_set_audio(audio, obs_get_audio());
	obs_output_set_video_encoder(output, video);
	obs_output_set_audio_encoder(output, audio, 0);
	obs_encoder_release(video); /* the output keeps them */
	obs_encoder_release(audio);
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

/* What is in the file. */
#define MAX_FRAMES 150
struct movie {
	int width, height;
	int num;
	double ms[MAX_FRAMES];
	uint8_t luma[MAX_FRAMES][HEIGHT][WIDTH];
	uint8_t chroma[MAX_FRAMES][2][HEIGHT / 2][WIDTH / 2];
	enum AVColorSpace space;
	enum AVColorRange range;
	enum AVColorPrimaries primaries;
	enum AVColorTransferCharacteristic transfer;
};

static void keep_frame(struct movie *movie, const AVFrame *frame, double ms)
{
	assert_true(frame->format == AV_PIX_FMT_YUV420P || frame->format == AV_PIX_FMT_YUVJ420P);
	assert_true(movie->num < MAX_FRAMES);
	movie->width = frame->width;
	movie->height = frame->height;
	movie->space = frame->colorspace;
	movie->range = frame->color_range;
	movie->primaries = frame->color_primaries;
	movie->transfer = frame->color_trc;
	assert_true(frame->width <= WIDTH && frame->height <= HEIGHT);
	const int n = movie->num++;
	movie->ms[n] = ms;
	for (int y = 0; y < frame->height; y++)
		memcpy(movie->luma[n][y], frame->data[0] + y * frame->linesize[0], (size_t)frame->width);
	for (int c = 0; c < 2; c++) {
		for (int y = 0; y < frame->height / 2; y++)
			memcpy(movie->chroma[n][c][y], frame->data[c + 1] + y * frame->linesize[c + 1],
			       (size_t)frame->width / 2);
	}
}

static void read_file(struct movie *movie)
{
	AVFormatContext *file = NULL;
	const AVCodec *codec = NULL;
	assert_int_equal(avformat_open_input(&file, file_path, NULL, NULL), 0);
	assert_true(avformat_find_stream_info(file, NULL) >= 0);
	const int stream = av_find_best_stream(file, AVMEDIA_TYPE_VIDEO, -1, -1, &codec, 0);
	assert_true(stream >= 0);
	AVCodecContext *context = avcodec_alloc_context3(codec);
	assert_non_null(context);
	assert_true(avcodec_parameters_to_context(context, file->streams[stream]->codecpar) >= 0);
	assert_true(avcodec_open2(context, codec, NULL) >= 0);

	AVPacket *packet = av_packet_alloc();
	AVFrame *frame = av_frame_alloc();
	const double tick_ms = av_q2d(file->streams[stream]->time_base) * 1000.0;
	bool more = true;
	while (more) {
		more = av_read_frame(file, packet) >= 0;
		if (!more || packet->stream_index == stream) {
			/* at the end: what the decoder still has */
			assert_true(avcodec_send_packet(context, more ? packet : NULL) >= 0);
			while (avcodec_receive_frame(context, frame) >= 0)
				keep_frame(movie, frame, (double)frame->best_effort_timestamp * tick_ms);
		}
		av_packet_unref(packet);
	}
	av_frame_free(&frame);
	av_packet_free(&packet);
	avcodec_free_context(&context);
	avformat_close_input(&file);
}

static bool reset_video(const struct format *format)
{
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = FPS,
		.fps_den = 1,
		.base_width = WIDTH,
		.base_height = HEIGHT,
		.output_width = format->width,
		.output_height = format->height,
		.output_format = format->format,
		.colorspace = format->space,
		.range = format->range,
		.gpu_conversion = true,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	return obs_reset_video(&ovi) == OBS_VIDEO_SUCCESS;
}

static void record(const struct format *format, struct movie *movie)
{
	memset(movie, 0, sizeof(*movie));
	assert_true(reset_video(format));
	snprintf(file_path, sizeof(file_path), "%s/%s", dir, format->file);
	obs_source_t *source = obs_source_create(SOURCE_ID, "card", NULL, NULL);
	assert_non_null(source);
	obs_set_output_source(0, source);
	os_sleep_ms(200);
	obs_output_t *output = start_file();
	os_sleep_ms(2200);
	stop_file(output);
	obs_set_output_source(0, NULL);
	obs_source_release(source);
	read_file(movie);
	os_unlink(file_path);
}

/* ------------------------------------------------------------------------ */
/* The comparison. */

/* The color as libobs should store it: luma, then the two chroma values. */
static void to_yuv(const uint8_t rgb[3], const struct format *format, double yuv[3])
{
	const bool full = format->range == VIDEO_RANGE_FULL;
	const double kr = format->space == VIDEO_CS_601 ? 0.299 : 0.2126;
	const double kb = format->space == VIDEO_CS_601 ? 0.114 : 0.0722;
	const double r = rgb[0] / 255.0, g = rgb[1] / 255.0, b = rgb[2] / 255.0;
	const double luma = kr * r + (1.0 - kr - kb) * g + kb * b;
	yuv[0] = full ? 255.0 * luma : 16.0 + 219.0 * luma;
	yuv[1] = 128.0 + (full ? 255.0 : 224.0) * (b - luma) / (2.0 * (1.0 - kb));
	yuv[2] = 128.0 + (full ? 255.0 : 224.0) * (r - luma) / (2.0 * (1.0 - kr));
}

/* The largest difference to the drawn color, in the middle of each bar and each
 * step of gray. */
#define COLOR_LIMIT 2.0
static double color_error(const struct movie *movie, const struct format *format, int n)
{
	double worst = 0.0;
	for (int i = 0; i < NUM_BARS + NUM_GRAYS; i++) {
		const bool gray = i >= NUM_BARS;
		const int width = WIDTH / (gray ? NUM_GRAYS : NUM_BARS);
		const int x = (gray ? i - NUM_BARS : i) * width + width / 2;
		const int y = gray ? (BARS_END + GRAYS_END) / 2 : (CODE_HEIGHT + BARS_END) / 2;
		uint8_t rgb[3];
		double yuv[3];
		pixel(0, x, y, rgb);
		to_yuv(rgb, format, yuv);

		/* 4x4 pixels of the file, which are 2x2 of its chroma */
		const int at_x = x * movie->width / WIDTH / 2, at_y = y * movie->height / HEIGHT / 2;
		double sum[3] = {0.0};
		for (int k = 0; k < 16; k++)
			sum[0] += movie->luma[n][at_y * 2 - 2 + k / 4][at_x * 2 - 2 + k % 4] / 16.0;
		for (int k = 0; k < 8; k++)
			sum[1 + k / 4] += movie->chroma[n][k / 4][at_y - 1 + k / 2 % 2][at_x - 1 + k % 2] / 4.0;
		for (int c = 0; c < 3; c++)
			worst = fmax(worst, fabs(sum[c] - yuv[c]));
	}
	return worst;
}

/* The number in the bar code, or -1. */
static int read_code(const struct movie *movie, int n)
{
	uint32_t code = 0;
	for (int i = 0; i < CODE_CELLS; i++) {
		const int x = (2 * i + 1) * movie->width / (2 * CODE_CELLS);
		const int y = CODE_HEIGHT / 2 * movie->height / HEIGHT;
		code = code << 1 | (movie->luma[n][y][x] > 128);
	}
	return code_of(code >> 4) == code ? (int)(code >> 4) : -1;
}

/* The luma of a frame against the picture with its number. */
#define PSNR_LIMIT_DB 45.0
static double psnr_db(const struct movie *movie, const struct format *format, int n, int number)
{
	double sum = 0.0;
	for (int y = 0; y < HEIGHT; y++) {
		for (int x = 0; x < WIDTH; x++) {
			uint8_t rgb[3];
			double yuv[3];
			pixel((uint32_t)number, x, y, rgb);
			to_yuv(rgb, format, yuv);
			const double error = movie->luma[n][y][x] - yuv[0];
			sum += error * error;
		}
	}
	return 10.0 * log10(255.0 * 255.0 / (sum / (WIDTH * HEIGHT)));
}

static bool tags_are_right(const struct movie *movie, const struct format *format)
{
	const bool sd_colors = format->space == VIDEO_CS_601;
	const bool good = movie->range == (format->range == VIDEO_RANGE_FULL ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG) &&
			  movie->space == (sd_colors ? AVCOL_SPC_SMPTE170M : AVCOL_SPC_BT709) &&
			  movie->primaries == (sd_colors ? AVCOL_PRI_SMPTE170M : AVCOL_PRI_BT709) &&
			  movie->transfer == (sd_colors ? AVCOL_TRC_SMPTE170M : AVCOL_TRC_BT709);
	if (!good)
		fprintf(stderr, "tags: range %d, matrix %d, primaries %d, transfer %d\n", movie->range, movie->space,
			movie->primaries, movie->transfer);
	return good;
}

/* Whether the movie is what the source drew, in this format. */
static bool is_the_card(const struct movie *movie, const struct format *format)
{
	bool good = tags_are_right(movie, format);
	if (movie->num < 2 * FPS || movie->width != (int)format->width || movie->height != (int)format->height) {
		fprintf(stderr, "frames: %d of %dx%d\n", movie->num, movie->width, movie->height);
		return false;
	}

	int out_of_order = 0;
	double color = 0.0, psnr = 1000.0, time_ms = 0.0;
	const int first = read_code(movie, 0);
	for (int n = 0; n < movie->num; n++) {
		const int number = read_code(movie, n);
		if (number < 0 || number != first + n)
			out_of_order++;
		color = fmax(color, color_error(movie, format, n));
		if (format->width == WIDTH)
			psnr = fmin(psnr, psnr_db(movie, format, n, number));
		time_ms = fmax(time_ms, fabs(movie->ms[n] - movie->ms[0] - n * 1000.0 / FPS));
	}
	good = good && !out_of_order && color <= COLOR_LIMIT && psnr >= PSNR_LIMIT_DB && time_ms <= 1.5;
	fprintf(stderr, "frames: %s, %d frames from number %d, %d not in order, colors off by %.1f, ", format->name,
		movie->num, first, out_of_order, color);
	if (format->width == WIDTH)
		fprintf(stderr, "PSNR %.1f dB, ", psnr);
	/* MKV rounds to a millisecond. */
	fprintf(stderr, "times off by %.1f ms: %s\n", time_ms, good ? "good" : "bad");
	return good;
}

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

static struct movie movie, damaged;

static void check_format(const struct format *format)
{
	if (!have_display())
		skip();
	/* On an overloaded machine libobs skips frames, and doubles others. A wrong
	 * color or order is wrong in every recording. */
	bool good = false;
	for (int i = 0; i < 3 && !good; i++) {
		record(format, &movie);
		good = is_the_card(&movie, format);
	}
	assert_true(good);
}

static void hd_recording(void **state)
{
	UNUSED_PARAMETER(state);
	check_format(&hd);
}

/* Uses the recording of the case before. */
static void damage_is_found(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	assert_true(is_the_card(&movie, &hd));

	int missed = 0;
	const char *const names[] = {"full range",    "BT.601",        "a lost frame", "two swapped frames",
				     "a frame twice", "a blurred one", "wrong tags"};
	for (int i = 0; i < 7; i++) {
		struct format format = hd;
		memcpy(&damaged, &movie, sizeof(movie));
		const int at = damaged.num / 2;
		switch (i) {
		case 0:
			format.range = VIDEO_RANGE_FULL;
			damaged.range = AVCOL_RANGE_JPEG;
			break;
		case 1:
			format.space = VIDEO_CS_601;
			damaged.space = AVCOL_SPC_SMPTE170M;
			damaged.primaries = AVCOL_PRI_SMPTE170M;
			damaged.transfer = AVCOL_TRC_SMPTE170M;
			break;
		case 2:
			for (int n = at; n < damaged.num - 1; n++)
				memcpy(damaged.luma[n], movie.luma[n + 1], sizeof(movie.luma[0]));
			damaged.num--;
			break;
		case 3:
			memcpy(damaged.luma[at], movie.luma[at + 1], sizeof(movie.luma[0]));
			memcpy(damaged.luma[at + 1], movie.luma[at], sizeof(movie.luma[0]));
			break;
		case 4:
			memcpy(damaged.luma[at], movie.luma[at + 1], sizeof(movie.luma[0]));
			break;
		case 5:
			for (int y = 0; y < HEIGHT; y++) {
				for (int x = 1; x < WIDTH - 1; x++)
					damaged.luma[at][y][x] =
						(uint8_t)((movie.luma[at][y][x - 1] + 2 * movie.luma[at][y][x] +
							   movie.luma[at][y][x + 1]) /
							  4);
			}
			break;
		default:
			damaged.space = AVCOL_SPC_SMPTE170M;
		}
		if (is_the_card(&damaged, &format)) {
			fprintf(stderr, "%s: not found\n", names[i]);
			missed++;
		}
	}
	assert_int_equal(missed, 0);
}

static void hd_full_range_recording(void **state)
{
	UNUSED_PARAMETER(state);
	check_format(&hd_full);
}

static void sd_recording(void **state)
{
	UNUSED_PARAMETER(state);
	check_format(&sd);
}

static void scaled_recording(void **state)
{
	UNUSED_PARAMETER(state);
	check_format(&small);
}

/* ------------------------------------------------------------------------ */

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	if (!mkdtemp(dir))
		return -1;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!reset_video(&hd) || !obs_reset_audio(&oai))
		return -1;
	obs_register_source(&card_info);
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
		cmocka_unit_test(hd_recording),
		cmocka_unit_test(damage_is_found),
		cmocka_unit_test(hd_full_range_recording),
		cmocka_unit_test(sd_recording),
		cmocka_unit_test(scaled_recording),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
