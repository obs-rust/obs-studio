/* An encoder that reports no header data must not cost the other tracks of an
 * FLV recording their headers (#8033).
 *
 * write_headers() stopped at the first video track without a header: the
 * tracks behind it, and all audio tracks but the first, then have none either,
 * and a player cannot decode them. Nothing was logged. The recording itself
 * goes on, because some codecs also carry the header in their packets.
 *
 * The test builds flv-output.c into the binary and lets write_headers() write
 * the headers of two video and two audio tracks. The encoders are stubs, each
 * with header data that is found again in the file. No libobs start-up. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include "plugins/obs-outputs/build/obs-outputs.pch.h"

#define TRACKS 2

struct stub_encoder {
	const char *name;
	const char *codec;
	uint8_t data[24];
	size_t size;
	bool no_header;
	/* the bytes of `data` that are in the file as they are */
	size_t mark, mark_size;
};

/* SPS and PPS, different for each track */
#define AVC_DATA(n) {0, 0, 0, 1, 0x67, 0x64, 0x00, 0x1f, 0xac, 0xd9, n, 0x50, 0, 0, 0, 1, 0x68, 0xeb, 0xe3, n}
#define VIDEO(n, id) {.name = n, .codec = "h264", .data = AVC_DATA(id), .size = 20, .mark = 4, .mark_size = 8}
#define AUDIO(n, id) {.name = n, .codec = "aac", .data = {0x12, 0x10, 0x56, 0xe5, id}, .size = 5, .mark_size = 5}

static const struct stub_encoder video_tracks[TRACKS] = {VIDEO("video A", 0xa1), VIDEO("video B", 0xb2)};
static const struct stub_encoder audio_tracks[TRACKS] = {AUDIO("audio A", 0xc3), AUDIO("audio B", 0xd4)};

static struct stub_encoder video[TRACKS];
static struct stub_encoder audio[TRACKS];

static obs_encoder_t *stub_output_video(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx < TRACKS ? (obs_encoder_t *)&video[idx] : NULL;
}

static obs_encoder_t *stub_output_audio(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx < TRACKS ? (obs_encoder_t *)&audio[idx] : NULL;
}

static bool stub_extra_data(const obs_encoder_t *encoder, uint8_t **data, size_t *size)
{
	struct stub_encoder *stub = (struct stub_encoder *)(uintptr_t)encoder;
	if (stub->no_header)
		return false;
	*data = stub->data;
	*size = stub->size;
	return true;
}

static const char *stub_codec(const obs_encoder_t *encoder)
{
	return ((const struct stub_encoder *)encoder)->codec;
}

static const char *stub_name(const obs_encoder_t *encoder)
{
	return ((const struct stub_encoder *)encoder)->name;
}

static const char *stub_output_name(const obs_output_t *output)
{
	(void)output;
	return "recording";
}

static video_t *stub_video(const obs_encoder_t *encoder)
{
	return (video_t *)(uintptr_t)encoder;
}

static const struct video_output_info *stub_video_info(const video_t *unused)
{
	(void)unused;
	static const struct video_output_info info = {.colorspace = VIDEO_CS_709};
	return &info;
}

static void stub_meta_data(obs_output_t *context, uint8_t **output, size_t *size, bool write_header)
{
	(void)context;
	(void)write_header;
	*output = bzalloc(1);
	*size = 1;
}

#define obs_output_get_video_encoder2 stub_output_video
#define obs_output_get_audio_encoder stub_output_audio
#define obs_output_get_name stub_output_name
#define obs_encoder_get_extra_data stub_extra_data
#define obs_encoder_get_codec stub_codec
#define obs_encoder_get_name stub_name
#define obs_encoder_video stub_video
#define video_output_get_info stub_video_info
#define flv_meta_data stub_meta_data

#include "flv-output.c.h"

const char *obs_module_text(const char *val)
{
	return val;
}

/* ------------------------------------------------------------------------- */

static char errors[1024];

static void keep_errors(int level, const char *format, va_list args, void *unused)
{
	(void)unused;
	if (level != LOG_ERROR)
		return;
	const size_t used = strlen(errors);
	vsnprintf(errors + used, sizeof(errors) - used, format, args);
}

static uint8_t written[4096];
static size_t written_size;

static bool in_file(const struct stub_encoder *encoder)
{
	for (size_t i = 0; i + encoder->mark_size <= written_size; i++) {
		if (memcmp(&written[i], &encoder->data[encoder->mark], encoder->mark_size) == 0)
			return true;
	}
	return false;
}

static int setup(void **state)
{
	(void)state;
	memcpy(video, video_tracks, sizeof(video));
	memcpy(audio, audio_tracks, sizeof(audio));
	errors[0] = 0;
	base_set_log_handler(keep_errors, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	base_set_log_handler(NULL, NULL);
	return 0;
}

static void record_headers(void)
{
	/* in the working directory: every host can write there */
	const char *path = "test_flv_missing_header.flv";

	struct flv_output *stream = flv_output_create(NULL, NULL);
	stream->file = fopen(path, "w+b");
	assert_non_null(stream->file);
	write_headers(stream);

	assert_int_equal(fseek(stream->file, 0, SEEK_SET), 0);
	written_size = fread(written, 1, sizeof(written), stream->file);
	fclose(stream->file);
	remove(path);
	flv_output_destroy(stream);
}

/* Every track but `missing` has its header in the file, and the log names the
 * encoder of that one. */
static void check_all_but(const struct stub_encoder *missing)
{
	record_headers();
	fprintf(stderr, "headers: video %d %d, audio %d %d; log: %s\n", in_file(&video[0]), in_file(&video[1]),
		in_file(&audio[0]), in_file(&audio[1]), errors[0] ? errors : "nothing");

	for (size_t i = 0; i < TRACKS; i++) {
		assert_int_equal(in_file(&video[i]), &video[i] != missing);
		assert_int_equal(in_file(&audio[i]), &audio[i] != missing);
	}
	if (missing)
		assert_non_null(strstr(errors, missing->name));
	else
		assert_string_equal(errors, "");
}

static void all_tracks_have_a_header(void **state)
{
	(void)state;
	check_all_but(NULL);
}

static void first_video_track_without_header(void **state)
{
	(void)state;
	video[0].no_header = true;
	check_all_but(&video[0]);
}

static void second_video_track_without_header(void **state)
{
	(void)state;
	video[1].no_header = true;
	check_all_but(&video[1]);
}

static void first_audio_track_without_header(void **state)
{
	(void)state;
	audio[0].no_header = true;
	check_all_but(&audio[0]);
}

static void second_audio_track_without_header(void **state)
{
	(void)state;
	audio[1].no_header = true;
	check_all_but(&audio[1]);
}

/* Data that no header can be built from (#7862) is the same for the other
 * tracks. */
static void first_video_track_with_unusable_data(void **state)
{
	(void)state;
	video[0].size = 0;
	check_all_but(&video[0]);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(all_tracks_have_a_header, setup, teardown),
		cmocka_unit_test_setup_teardown(first_video_track_without_header, setup, teardown),
		cmocka_unit_test_setup_teardown(second_video_track_without_header, setup, teardown),
		cmocka_unit_test_setup_teardown(first_audio_track_without_header, setup, teardown),
		cmocka_unit_test_setup_teardown(second_audio_track_without_header, setup, teardown),
		cmocka_unit_test_setup_teardown(first_video_track_with_unusable_data, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
