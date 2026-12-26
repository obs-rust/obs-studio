/* An encoder's header data that no codec header can be built from (#7862).
 *
 * The FLV output wrote a tag with a wrong size, or an empty one, and recorded
 * a file whose video cannot be decoded. For H.264 and HEVC it stops with an
 * encoder error and a message for the user. AV1 packets can carry the sequence
 * header themselves, so an AV1 recording goes on. Every header that worked
 * before still has to. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

/* The libobs calls of the output go to the fakes below. */
#define obs_output_get_name fake_output_get_name
#define obs_output_get_video_encoder2 fake_output_get_video_encoder2
#define obs_output_get_audio_encoder fake_output_get_audio_encoder
#define obs_output_set_last_error fake_output_set_last_error
#define obs_output_signal_stop fake_output_signal_stop
#define obs_output_end_data_capture fake_output_end_data_capture
#define obs_encoder_get_codec fake_encoder_get_codec
#define obs_encoder_get_extra_data fake_encoder_get_extra_data
#define obs_encoder_video fake_encoder_video
#define video_output_get_info fake_video_output_get_info
#define flv_meta_data fake_flv_meta_data

#include "flv-output.c.h"

#include "codec-header-fixture.h"

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

#define NO_STOP 1 /* no stop code: those are 0 and below */
/* stands for the file header, which write_file_info() patches */
#define HEADER_SIZE 128

static int fake_encoders[2]; /* only their addresses are used */
static int fake_video;       /* only its address is used */
static const struct header_case *tracks[2];
static int stop_code;
static char last_error[256];

const char *fake_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "header test";
}

obs_encoder_t *fake_output_get_video_encoder2(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx < 2 && tracks[idx] ? (obs_encoder_t *)&fake_encoders[idx] : NULL;
}

obs_encoder_t *fake_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	(void)output;
	(void)idx;
	return NULL;
}

void fake_output_set_last_error(obs_output_t *output, const char *message)
{
	(void)output;
	snprintf(last_error, sizeof(last_error), "%s", message);
}

void fake_output_signal_stop(obs_output_t *output, int code)
{
	(void)output;
	stop_code = code;
}

void fake_output_end_data_capture(obs_output_t *output)
{
	(void)output;
	stop_code = OBS_OUTPUT_SUCCESS;
}

static const struct header_case *track_of(const obs_encoder_t *encoder)
{
	return tracks[encoder == (const obs_encoder_t *)&fake_encoders[1]];
}

const char *fake_encoder_get_codec(const obs_encoder_t *encoder)
{
	return track_of(encoder)->codec;
}

bool fake_encoder_get_extra_data(const obs_encoder_t *encoder, uint8_t **extra_data, size_t *size)
{
	*extra_data = (uint8_t *)(uintptr_t)header_data(track_of(encoder), size);
	return true;
}

video_t *fake_encoder_video(const obs_encoder_t *encoder)
{
	(void)encoder;
	return (video_t *)&fake_video;
}

const struct video_output_info *fake_video_output_get_info(const video_t *video)
{
	(void)video;
	static const struct video_output_info info = {.colorspace = VIDEO_CS_709};
	return &info;
}

void fake_flv_meta_data(obs_output_t *context, uint8_t **output, size_t *size, bool write_header)
{
	(void)context;
	(void)write_header;
	*output = bzalloc(HEADER_SIZE);
	*size = HEADER_SIZE;
}

/* Records one key frame of the encoders `first` and `second` (or NULL). Returns
 * whether the frame is in the file. */
static bool record_one_frame(const struct header_case *first, const struct header_case *second)
{
	/* in the working directory: every host can write there */
	const char *path = "test_flv_unusable_header.flv";

	tracks[0] = first;
	tracks[1] = second;
	stop_code = NO_STOP;
	last_error[0] = 0;

	struct flv_output *stream = flv_output_create(NULL, NULL);
	stream->file = fopen(path, "w+b");
	assert_non_null(stream->file);
	stream->active = true;

	uint8_t frame[32];
	struct encoder_packet packet = {
		.type = OBS_ENCODER_VIDEO,
		.data = frame,
		.size = marked_frame(first->codec, frame),
		.timebase_num = 1,
		.timebase_den = 30,
		.keyframe = true,
	};
	flv_output_data(stream, &packet);
	if (stop_code == NO_STOP) {
		assert_true(flv_active(stream));
		flv_output_stop(stream, 1);
		packet.pts = packet.dts = 30;
		packet.dts_usec = packet.sys_dts_usec = 1000000;
		flv_output_data(stream, &packet);
	}
	assert_false(flv_active(stream)); /* and the file is closed */
	flv_output_destroy(stream);

	static uint8_t written[65536];
	FILE *file = fopen(path, "rb");
	assert_non_null(file);
	const size_t size = fread(written, 1, sizeof(written), file);
	fclose(file);
	remove(path);

	/* the size of every tag leads to the next one */
	size_t at = HEADER_SIZE;
	while (at + 11 <= size)
		at += 11 + ((size_t)written[at + 1] << 16 | (size_t)written[at + 2] << 8 | written[at + 3]) + 4;
	assert_int_equal(at, size);
	return contains(written, size, FRAME_MARK, 8);
}

/* Prints what is wrong, so that one run shows every case. */
static int check(const struct header_case *first, const struct header_case *second, bool runs)
{
	const struct header_case *c = second ? second : first;
	const bool ran = record_one_frame(first, second);
	const bool right = runs ? ran && stop_code == OBS_OUTPUT_SUCCESS && !*last_error
				: !ran && stop_code == OBS_OUTPUT_ENCODE_ERROR &&
					   strcmp(last_error, "VideoHeaderUnusable") == 0;
	if (!right)
		print_error("%s, %s, track %d: the frame is %s, stop code %d, error \"%s\"\n", c->codec, c->name,
			    second ? 1 : 0, ran ? "written" : "not written", stop_code, last_error);
	return right ? 0 : 1;
}

static void usable_headers_record(void **state)
{
	(void)state;
	int wrong = 0;

	for (size_t i = 0; i < CASES(usable_headers); i++) {
		wrong += check(&usable_headers[i], NULL, true);
		wrong += check(&usable_headers[0], &usable_headers[i], true);
	}
	assert_int_equal(wrong, 0);
}

/* The H.264 header of track 0 was never freed (#8039). */
static void a_recording_frees_its_headers(void **state)
{
	(void)state;

	for (size_t i = 0; i < CASES(usable_headers); i++) {
		const long allocs = bnum_allocs();

		assert_true(record_one_frame(&usable_headers[i], &usable_headers[0]));
		assert_int_equal(bnum_allocs(), allocs);
	}
}

static void unusable_headers_end_the_recording(void **state)
{
	(void)state;
	int wrong = 0;

	for (size_t i = 0; i < CASES(unusable_headers); i++) {
		const bool av1 = strcmp(unusable_headers[i].codec, "av1") == 0;

		wrong += check(&unusable_headers[i], NULL, av1);
		wrong += check(&usable_headers[0], &unusable_headers[i], av1);
	}
	assert_int_equal(wrong, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(usable_headers_record),
		cmocka_unit_test(a_recording_frees_its_headers),
		cmocka_unit_test(unusable_headers_end_the_recording),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
