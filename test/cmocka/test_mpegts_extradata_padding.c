#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>
/* cmocka 2 has a macro of this name, the output has a function. */
#undef stop

#include <malloc.h>
#include <stdio.h>
#include <string.h>

#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#endif
#include "plugins/obs-ffmpeg/obs-ffmpeg-mpegts.c.h"
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* The SRT/RIST output gives the header of each encoder to FFmpeg as the
 * extradata of a stream. FFmpeg's bit readers may read past the end of it, so
 * it wants AV_INPUT_BUFFER_PADDING_SIZE zero bytes behind the data (#7789).
 *
 * No released FFmpeg is known to read that far here, so the test looks at the
 * copy itself. It also checks that a copy that fails is no header: a size
 * without data would be read through a null pointer.
 *
 * The encoders are stand-ins: the linker's --wrap replaces the three libobs
 * calls with which the output asks for a header. */

OBS_DECLARE_MODULE()

const char *obs_module_text(const char *name)
{
	return name;
}

#define HEADER_SIZE 200

static uint8_t header[HEADER_SIZE];
static bool has_header;

/* Default visibility, see test_srt_open_close.c. */
#define WRAP __attribute__((visibility("default")))

WRAP obs_encoder_t *__wrap_obs_output_get_audio_encoder(const obs_output_t *output, size_t idx);
WRAP obs_encoder_t *__wrap_obs_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	UNUSED_PARAMETER(output);
	UNUSED_PARAMETER(idx);
	return NULL;
}

WRAP obs_encoder_t *__wrap_obs_output_get_video_encoder(const obs_output_t *output);
WRAP obs_encoder_t *__wrap_obs_output_get_video_encoder(const obs_output_t *output)
{
	UNUSED_PARAMETER(output);
	return NULL;
}

WRAP bool __wrap_obs_encoder_get_extra_data(const obs_encoder_t *encoder, uint8_t **extra_data, size_t *size);
WRAP bool __wrap_obs_encoder_get_extra_data(const obs_encoder_t *encoder, uint8_t **extra_data, size_t *size)
{
	UNUSED_PARAMETER(encoder);
	if (!has_header)
		return false;
	*extra_data = header;
	*size = sizeof(header);
	return true;
}

struct fixture {
	struct ffmpeg_output stream;
	struct ffmpeg_audio_info audio;
};

static int setup(void **state)
{
	struct fixture *f = calloc(1, sizeof(*f));
	struct ffmpeg_data *data = &f->stream.ff_data;

	data->output = avformat_alloc_context();
	data->video = avformat_new_stream(data->output, NULL);
	data->video_ctx = avcodec_alloc_context3(NULL);
	data->audio_infos = &f->audio;
	data->num_audio_streams = 1;
	f->audio.stream = avformat_new_stream(data->output, NULL);
	f->audio.ctx = avcodec_alloc_context3(NULL);

	memset(header, 0xff, sizeof(header));
	has_header = true;
	*state = f;
	return 0;
}

static int teardown(void **state)
{
	struct fixture *f = *state;

	avcodec_free_context(&f->stream.ff_data.video_ctx);
	avcodec_free_context(&f->audio.ctx);
	avformat_free_context(f->stream.ff_data.output);
	free(f);
	return 0;
}

static bool get_headers(struct fixture *f, bool video)
{
	return video ? get_video_headers(&f->stream, &f->stream.ff_data)
		     : get_audio_headers(&f->stream, &f->stream.ff_data, 0);
}

static AVCodecParameters *parameters(struct fixture *f, bool video)
{
	return video ? f->stream.ff_data.video->codecpar : f->audio.stream->codecpar;
}

static void check_padding(struct fixture *f, bool video)
{
	assert_true(get_headers(f, video));

	const AVCodecParameters *par = parameters(f, video);
	assert_non_null(par->extradata);
	assert_int_equal(par->extradata_size, HEADER_SIZE);
	assert_memory_equal(par->extradata, header, HEADER_SIZE);

	const size_t room = malloc_usable_size(par->extradata);
	fprintf(stderr, "%s: %d bytes of header in a block of %zu\n", video ? "video" : "audio", HEADER_SIZE, room);
	assert_true(room >= HEADER_SIZE + AV_INPUT_BUFFER_PADDING_SIZE);
	for (int i = 0; i < AV_INPUT_BUFFER_PADDING_SIZE; i++)
		assert_int_equal(par->extradata[HEADER_SIZE + i], 0);
}

static void audio_header_has_padding(void **state)
{
	check_padding(*state, false);
}

static void video_header_has_padding(void **state)
{
	check_padding(*state, true);
}

static void check_failed_copy(struct fixture *f, bool video)
{
	av_max_alloc(HEADER_SIZE / 2);
	const bool got = get_headers(f, video);
	av_max_alloc(INT_MAX); /* FFmpeg's own limit */

	const AVCodecParameters *par = parameters(f, video);
	assert_false(got);
	assert_null(par->extradata);
	assert_int_equal(par->extradata_size, 0);
}

static void audio_header_that_cannot_be_copied_is_none(void **state)
{
	check_failed_copy(*state, false);
}

static void video_header_that_cannot_be_copied_is_none(void **state)
{
	check_failed_copy(*state, true);
}

static void encoder_without_header_has_none(void **state)
{
	has_header = false;
	for (int video = 0; video < 2; video++) {
		assert_false(get_headers(*state, video));
		assert_null(parameters(*state, video)->extradata);
		assert_int_equal(parameters(*state, video)->extradata_size, 0);
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(audio_header_has_padding, setup, teardown),
		cmocka_unit_test_setup_teardown(video_header_has_padding, setup, teardown),
		cmocka_unit_test_setup_teardown(audio_header_that_cannot_be_copied_is_none, setup, teardown),
		cmocka_unit_test_setup_teardown(video_header_that_cannot_be_copied_is_none, setup, teardown),
		cmocka_unit_test_setup_teardown(encoder_without_header_has_none, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
