/* A Hybrid MP4/MOV recording must still open when an encoder reports no header
 * data (#8033).
 *
 * The muxer then left the avcC or hvcC box out. FFmpeg, and with it most
 * players, refuses such a file as a whole: the sound and the other video
 * tracks are lost too. With a record that has no parameter sets the file
 * opens, and the video plays if the encoder's packets carry the sets.
 *
 * The muxer's source is built into this file with its encoder and output
 * queries sent to the stubs below, as in test_mp4_last_packet.c, so the test
 * needs no obs_startup() and no display. libavformat reads the file back as a
 * player does. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
/* Before cmocka.h, which otherwise typedefs a 32-bit uintptr_t with the
 * Apple SDK. */
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>

#include <obs.h>
#include <obs-avc.h>
#include <obs-hevc.h>
#include <obs-module.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/serializer.h>

#define FPS 60
#define FRAMES 40
#define SAMPLE_RATE 48000
#define AUDIO_FRAME 1024
#define AUDIO_PACKETS 30

struct stub_encoder {
	enum obs_encoder_type type;
	const char *name;
	const char *codec;
	const uint8_t *extra; /* NULL: the encoder reports no header */
	size_t extra_size;
	const uint8_t *packet;
	size_t packet_size;
};

/* A black picture of 64x64, with its parameter sets in front */
static const uint8_t avc_picture[] = {0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xc0, 0x0a, 0xdc, 0x42, 0x6c, 0x04, 0x40,
				      0x00, 0x00, 0x03, 0x00, 0x40, 0x00, 0x00, 0x0f, 0x03, 0xc4, 0x89, 0xe0, 0x00,
				      0x00, 0x00, 0x01, 0x68, 0xce, 0x0f, 0x13, 0x20,
				      /* the picture */
				      0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x05, 0x73, 0x9f, 0xff, 0xff, 0x0f, 0x45,
				      0x00, 0x01, 0x42, 0xdf, 0x27, 0x27, 0x27, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7,
				      0x5d, 0x75, 0xd7, 0x80};
#define AVC_SETS_SIZE 34

#ifdef ENABLE_HEVC
static const uint8_t hevc_picture[] = {
	0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00,
	0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x98, 0x09, 0x00, 0x00, 0x00, 0x01, 0x42, 0x01, 0x01, 0x01,
	0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0xa0, 0x20, 0x81, 0x05,
	0x96, 0x56, 0x69, 0x24, 0xca, 0xf0, 0x16, 0x80, 0x80, 0x00, 0x00, 0x03, 0x00, 0x80, 0x00, 0x00, 0x1e, 0x04,
	0x00, 0x00, 0x00, 0x01, 0x44, 0x01, 0xc1, 0x72, 0xb4, 0x22, 0x40,
	/* the picture */
	0x00, 0x00, 0x01, 0x28, 0x01, 0xaf, 0x0a, 0x60, 0xf9, 0x71, 0xc7, 0xff, 0xdb, 0x9f, 0xb8, 0x6c, 0xc0};
#define HEVC_SETS_SIZE 83
#endif

/* Silence */
static const uint8_t aac_header[] = {0x11, 0x90};
static const uint8_t aac_packet[] = {0x21, 0x10, 0x00, 0x00, 0x00, 0x1c};

static struct stub_encoder video;
static struct stub_encoder audio;

static struct stub_encoder *stub(const obs_encoder_t *enc)
{
	return (struct stub_encoder *)(uintptr_t)enc;
}

static const struct video_output_info stub_video_info = {
	.fps_num = FPS,
	.fps_den = 1,
	.colorspace = VIDEO_CS_709,
	.range = VIDEO_RANGE_PARTIAL,
};
static const struct audio_output_info stub_audio_info = {
	.samples_per_sec = SAMPLE_RATE,
	.speakers = SPEAKERS_STEREO,
};

static obs_encoder_t *stub_output_video(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? (obs_encoder_t *)&video : NULL;
}

static obs_encoder_t *stub_output_audio(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? (obs_encoder_t *)&audio : NULL;
}

static bool stub_extra_data(const obs_encoder_t *enc, uint8_t **data, size_t *size)
{
	if (!stub(enc)->extra)
		return false;
	*data = (uint8_t *)(uintptr_t)stub(enc)->extra;
	*size = stub(enc)->extra_size;
	return true;
}

const char *obs_module_text(const char *val)
{
	return val;
}

/* The muxer sees these instead of libobs, its inline header functions too. */
#define obs_output_get_name(output) "test"
#define obs_output_get_video_encoder2 stub_output_video
#define obs_output_get_audio_encoder stub_output_audio
#define obs_encoder_get_ref(enc) (enc)
#define obs_encoder_release(enc) ((void)(enc))
#define obs_encoder_get_type(enc) (stub(enc)->type)
#define obs_encoder_get_codec(enc) (stub(enc)->codec)
#define obs_encoder_get_name(enc) ((enc) ? stub(enc)->name : NULL)
#define obs_encoder_get_id(enc) (stub(enc)->codec)
#define obs_encoder_get_settings(enc) ((void)(enc), (obs_data_t *)NULL)
#define obs_encoder_get_extra_data stub_extra_data
#define obs_encoder_get_width(enc) ((void)(enc), 64u)
#define obs_encoder_get_height(enc) ((void)(enc), 64u)
#define obs_encoder_get_sample_rate(enc) ((void)(enc), (uint32_t)SAMPLE_RATE)
#define obs_encoder_get_frame_size(enc) ((void)(enc), (size_t)AUDIO_FRAME)
#define obs_encoder_video(enc) ((void)(enc), (video_t *)NULL)
#define obs_encoder_audio(enc) ((void)(enc), (audio_t *)NULL)
#define video_output_get_info(output) ((void)(output), &stub_video_info)
#define audio_output_get_info(output) ((void)(output), &stub_audio_info)
#define audio_output_get_channels(output) ((void)(output), (size_t)2)
#define audio_output_get_sample_rate(output) ((void)(output), (uint32_t)SAMPLE_RATE)
#define obs_get_version_string() "1.2.3"

#include "plugins/obs-outputs/build/obs-outputs-mp4-mux.pch.h"

#include "plugins/obs-outputs/mp4-mux.c.h"

/* ------------------------------------------------------------------------ */
/* The file. The muxer writes it, then libavformat reads it. */

/* in the working directory: every host can write there */
#define FILE_NAME "test_mp4_missing_header.mp4"

static size_t file_write(void *param, const void *data, size_t size)
{
	return fwrite(data, 1, size, param);
}

static int64_t file_seek(void *param, int64_t offset, enum serialize_seek_type type)
{
	assert_int_equal(type, SERIALIZE_SEEK_START);
	assert_int_equal(fseek(param, (long)offset, SEEK_SET), 0);
	return offset;
}

static int64_t file_get_pos(void *param)
{
	return ftell(param);
}

static char errors[1024];

static void keep_errors(int level, const char *format, va_list args, void *unused)
{
	(void)unused;
	if (level != LOG_ERROR)
		return;
	const size_t used = strlen(errors);
	vsnprintf(errors + used, sizeof(errors) - used, format, args);
}

static void submit(struct mp4_mux *mux, struct stub_encoder *enc, int n)
{
	const bool is_video = enc == &video;
	const int32_t den = is_video ? FPS : SAMPLE_RATE;
	const int64_t pts = is_video ? n : (int64_t)n * AUDIO_FRAME;

	/* refcounted packet data, as obs_encoder_packet_create_instance makes */
	long *refs = bmalloc(sizeof(long) + enc->packet_size);
	*refs = 1;
	memcpy(refs + 1, enc->packet, enc->packet_size);

	struct encoder_packet pkt = {
		.data = (uint8_t *)(refs + 1),
		.size = enc->packet_size,
		.pts = pts,
		.dts = pts,
		.timebase_num = 1,
		.timebase_den = den,
		.type = enc->type,
		.keyframe = true,
		.encoder = (obs_encoder_t *)enc,
	};
	pkt.dts_usec = pkt.dts * 1000000 / den;
	pkt.sys_dts_usec = pkt.dts_usec;

	assert_true(mp4_mux_submit_packet(mux, &pkt));
	obs_encoder_packet_release(&pkt);
}

static void record_file(enum mp4_flavor flavor, int flags)
{
	FILE *file = fopen(FILE_NAME, "w+b");
	assert_non_null(file);
	struct serializer s = {.data = file, .write = file_write, .seek = file_seek, .get_pos = file_get_pos};

	errors[0] = 0;
	base_set_log_handler(keep_errors, NULL);
	struct mp4_mux *mux = mp4_mux_create(NULL, &s, (enum mp4_mux_flags)flags, flavor);
	for (int v = 0, a = 0; v < FRAMES || a < AUDIO_PACKETS;) {
		if (v < FRAMES && (a == AUDIO_PACKETS || (int64_t)v * SAMPLE_RATE <= (int64_t)a * AUDIO_FRAME * FPS))
			submit(mux, &video, v++);
		else
			submit(mux, &audio, a++);
	}
	assert_true(mp4_mux_finalise(mux));
	mp4_mux_destroy(mux);
	base_set_log_handler(NULL, NULL);
	fclose(file);
}

struct played {
	bool opens;
	int pictures;      /* decoded */
	int audio_packets; /* read */
};

static struct played play_file(void)
{
	struct played played = {0};
	AVFormatContext *file = NULL;

	if (avformat_open_input(&file, FILE_NAME, NULL, NULL) < 0)
		return played;
	if (avformat_find_stream_info(file, NULL) < 0 || file->nb_streams != 2) {
		avformat_close_input(&file);
		return played;
	}
	played.opens = true;

	const AVCodecParameters *par = file->streams[0]->codecpar;
	assert_int_equal(par->codec_type, AVMEDIA_TYPE_VIDEO);
	AVCodecContext *decoder = avcodec_alloc_context3(NULL);
	assert_true(avcodec_parameters_to_context(decoder, par) >= 0);
	assert_int_equal(avcodec_open2(decoder, avcodec_find_decoder(par->codec_id), NULL), 0);

	AVPacket *packet = av_packet_alloc();
	AVFrame *frame = av_frame_alloc();
	while (av_read_frame(file, packet) >= 0) {
		if (packet->stream_index == 1)
			played.audio_packets++;
		else
			avcodec_send_packet(decoder, packet);
		av_packet_unref(packet);
		while (avcodec_receive_frame(decoder, frame) >= 0)
			played.pictures++;
	}
	avcodec_send_packet(decoder, NULL);
	while (avcodec_receive_frame(decoder, frame) >= 0)
		played.pictures++;

	av_frame_free(&frame);
	av_packet_free(&packet);
	avcodec_free_context(&decoder);
	avformat_close_input(&file);
	return played;
}

/* Records MP4 and MOV, finalised and left fragmented (as after a crash), and
 * expects the sound and `pictures` in each. */
static void check_files(const char *what, int pictures, const char *logged)
{
	int wrong = 0;

	for (int mode = 0; mode < 4; mode++) {
		record_file(mode & 1 ? FLAVOR_MOV : FLAVOR_MP4, mode & 2 ? MP4_SKIP_FINALISATION : 0);
		const struct played played = play_file();
		remove(FILE_NAME);

		fprintf(stderr, "%s, %s%s: %s, %d pictures, %d audio packets, log: %s\n", what,
			mode & 1 ? "mov" : "mp4", mode & 2 ? ", fragmented" : "",
			played.opens ? "opens" : "does not open", played.pictures, played.audio_packets,
			errors[0] ? errors : "nothing");
		wrong += !played.opens || played.pictures != pictures || played.audio_packets != AUDIO_PACKETS;
		wrong += logged ? !strstr(errors, logged) : errors[0] != 0;
	}
	assert_int_equal(wrong, 0);
	assert_int_equal(bnum_allocs(), 0);
}

static int setup(void **state)
{
	(void)state;
	av_log_set_level(AV_LOG_QUIET);
	video = (struct stub_encoder){.type = OBS_ENCODER_VIDEO,
				      .name = "video A",
				      .codec = "h264",
				      .extra = avc_picture,
				      .extra_size = AVC_SETS_SIZE,
				      .packet = avc_picture,
				      .packet_size = sizeof(avc_picture)};
	audio = (struct stub_encoder){.type = OBS_ENCODER_AUDIO,
				      .name = "audio A",
				      .codec = "aac",
				      .extra = aac_header,
				      .extra_size = sizeof(aac_header),
				      .packet = aac_packet,
				      .packet_size = sizeof(aac_packet)};
	return 0;
}

/* Guard: the recording as it should be. */
static void with_headers(void **state)
{
	(void)state;
	check_files("H.264 with a header", FRAMES, NULL);
}

static void h264_without_header(void **state)
{
	(void)state;
	video.extra = NULL;
	check_files("H.264 without a header", FRAMES, "video A");
}

/* The parameter sets are nowhere: no picture, but the sound is there. */
static void h264_without_header_in_packets_either(void **state)
{
	(void)state;
	video.extra = NULL;
	video.packet += AVC_SETS_SIZE;
	video.packet_size -= AVC_SETS_SIZE;
	check_files("H.264 without parameter sets", 0, "video A");
}

static void hevc_without_header(void **state)
{
	(void)state;
#ifdef ENABLE_HEVC
	video.codec = "hevc";
	video.extra = NULL;
	video.packet = hevc_picture;
	video.packet_size = sizeof(hevc_picture);
	check_files("HEVC without a header", FRAMES, "video A");
#else
	skip();
#endif
}

static void hevc_without_header_in_packets_either(void **state)
{
	(void)state;
#ifdef ENABLE_HEVC
	video.codec = "hevc";
	video.extra = NULL;
	video.packet = hevc_picture + HEVC_SETS_SIZE;
	video.packet_size = sizeof(hevc_picture) - HEVC_SETS_SIZE;
	check_files("HEVC without parameter sets", 0, "video A");
#else
	skip();
#endif
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(with_headers, setup),
		cmocka_unit_test_setup(h264_without_header, setup),
		cmocka_unit_test_setup(h264_without_header_in_packets_either, setup),
		cmocka_unit_test_setup(hevc_without_header, setup),
		cmocka_unit_test_setup(hevc_without_header_in_packets_either, setup),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
