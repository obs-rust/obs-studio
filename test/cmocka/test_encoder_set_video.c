/* Actual-library characterization of obs_encoder_set_video() and the
 * encoder_set_video() it ends in (#6153). The encoder is caller-owned private
 * state; the media are real video outputs, and the frame rate divisor
 * outputs are the ones libobs makes. No copied setter or stand-in video
 * layout takes part. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

/* NULL, 30/1 and 60000/1001. */
#define MEDIA 3
static video_t *media[MEDIA];
static const uint32_t fps_num[MEDIA] = {0, 30, 60000};
static const uint32_t fps_den[MEDIA] = {0, 1, 1001};

static log_handler_t saved_handler;
static void *saved_param;
static unsigned log_count;
static int log_level;
static char log_message[256];

#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	log_count++;
	log_level = level;
	vsnprintf(log_message, sizeof(log_message), format, args);
}

static int setup(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	for (size_t i = 1; i < MEDIA; i++) {
		struct video_output_info info = {.name = "set-video",
						 .format = VIDEO_FORMAT_RGBA,
						 .fps_num = fps_num[i],
						 .fps_den = fps_den[i],
						 .width = 320,
						 .height = 240,
						 .cache_size = 1};
		assert_int_equal(video_output_open(&media[i], &info), VIDEO_OUTPUT_SUCCESS);
	}
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(capture_log, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	base_set_log_handler(saved_handler, saved_param);
	for (size_t i = 1; i < MEDIA; i++)
		video_output_close(media[i]);
	obs_shutdown();
	return 0;
}

static void expect_log(int level, const char *message)
{
	assert_int_equal(log_count, 1);
	assert_int_equal(log_level, level);
	assert_string_equal(log_message, message);
}

/* A video encoder that takes a new video: inactive, not initialized. The
 * other fields hold values the setter must leave alone. */
static void ready_encoder(struct obs_encoder *encoder, uint32_t divisor)
{
	memset(encoder, 0, sizeof(*encoder));
	encoder->context.name = "video-%s";
	encoder->info.type = OBS_ENCODER_VIDEO;
	encoder->orig_info.type = OBS_ENCODER_VIDEO;
	encoder->frame_rate_divisor = divisor;
	encoder->timebase_num = 7;
	encoder->timebase_den = 90000;
	encoder->scaled_width = 1280;
	encoder->scaled_height = 720;
	encoder->samplerate = 32000;
	encoder->mixer_idx = 3;
}

static void null_encoder(void **state)
{
	(void)state;
	for (size_t i = 0; i < MEDIA; i++) {
		log_count = 0;
		obs_encoder_set_video(NULL, media[i]);
		expect_log(LOG_DEBUG, "obs_encoder_set_video: Null 'encoder' parameter");
	}
}

/* The type is refused first, then an active encoder, then an initialized
 * one; a refusal logs once with the encoder's name as an argument and
 * changes nothing, not even a frame rate divisor output it holds. */
static void refusals(void **state)
{
	(void)state;
	/* Never dereferenced: a refusal returns before the old output is freed. */
	video_t *held = (video_t *)(uintptr_t)0x1000;
	const enum obs_encoder_type types[] = {OBS_ENCODER_AUDIO, OBS_ENCODER_VIDEO};
	for (size_t type = 0; type < 2; type++) {
		for (unsigned active = 0; active < 2; active++) {
			for (unsigned initialized = 0; initialized < 2; initialized++) {
				if (type == 1 && !active && !initialized)
					continue;
				for (size_t old = 0; old < MEDIA; old++) {
					for (size_t next = 0; next < MEDIA; next++) {
						struct obs_encoder encoder, expected;
						ready_encoder(&encoder, 2);
						encoder.info.type = types[type];
						/* The current type decides, not orig_info.type. */
						encoder.orig_info.type = types[1 - type];
						os_atomic_set_bool(&encoder.active, active != 0);
						encoder.initialized = initialized != 0;
						encoder.media = media[old];
						encoder.fps_override = held;
						memcpy(&expected, &encoder, sizeof(expected));
						log_count = 0;
						obs_encoder_set_video(&encoder, media[next]);
						if (type == 0)
							expect_log(
								LOG_WARNING,
								"obs_encoder_set_video: encoder 'video-%s' is not a video encoder");
						else if (active)
							expect_log(
								LOG_WARNING,
								"encoder 'video-%s': Cannot apply a new video_t object while the encoder is active");
						else
							expect_log(
								LOG_WARNING,
								"encoder 'video-%s': Cannot apply a new video_t object after the encoder has been initialized");
						assert_memory_equal(&encoder, &expected, sizeof(encoder));
					}
				}
			}
		}
	}
}

/* Accepted: media is the new video (or NULL); the timebase is its frame
 * period, fps_den over fps_num, whatever the divisor (0 over 0 without one);
 * a divisor above 1 gets a frame rate divisor output of the video, with
 * fps_den times the divisor, and 0 or 1 gets none. Nothing else changes and
 * nothing is logged. */
static void accepted(void **state)
{
	(void)state;
	const uint32_t divisors[] = {0, 1, 2, 5};
	for (size_t d = 0; d < 4; d++) {
		for (size_t old = 0; old < MEDIA; old++) {
			for (size_t next = 0; next < MEDIA; next++) {
				struct obs_encoder encoder, expected;
				ready_encoder(&encoder, divisors[d]);
				encoder.media = media[old];
				memcpy(&expected, &encoder, sizeof(expected));
				log_count = 0;
				obs_encoder_set_video(&encoder, media[next]);
				assert_int_equal(log_count, 0);
				assert_ptr_equal(encoder.media, media[next]);
				assert_int_equal(encoder.timebase_num, fps_den[next]);
				assert_int_equal(encoder.timebase_den, fps_num[next]);
				if (next && divisors[d] > 1) {
					assert_non_null(encoder.fps_override);
					assert_ptr_not_equal(encoder.fps_override, media[next]);
					const struct video_output_info *info =
						video_output_get_info(encoder.fps_override);
					assert_non_null(info);
					assert_int_equal(info->fps_num, fps_num[next]);
					assert_int_equal(info->fps_den, fps_den[next] * divisors[d]);
					assert_int_equal(info->width, 320);
				} else {
					assert_null(encoder.fps_override);
				}
				expected.media = encoder.media;
				expected.timebase_num = encoder.timebase_num;
				expected.timebase_den = encoder.timebase_den;
				expected.fps_override = encoder.fps_override;
				assert_memory_equal(&encoder, &expected, sizeof(encoder));

				/* Detach frees the output. */
				obs_encoder_set_video(&encoder, NULL);
				assert_null(encoder.media);
				assert_null(encoder.fps_override);
				assert_int_equal(encoder.timebase_num, 0);
				assert_int_equal(encoder.timebase_den, 0);
				assert_int_equal(log_count, 0);
			}
		}
	}
}

/* Each call replaces the frame rate divisor output: the old one is freed
 * (the sanitizers' leak check sees one kept), and the new one follows the
 * new video and the divisor the encoder holds at that call. The same video
 * again still gets a new output. */
static void replace(void **state)
{
	(void)state;
	struct obs_encoder encoder;
	ready_encoder(&encoder, 2);
	log_count = 0;

	obs_encoder_set_video(&encoder, media[1]);
	assert_non_null(encoder.fps_override);
	assert_int_equal(video_output_get_info(encoder.fps_override)->fps_den, 2);

	obs_encoder_set_video(&encoder, media[1]);
	assert_non_null(encoder.fps_override);
	assert_int_equal(video_output_get_info(encoder.fps_override)->fps_den, 2);

	encoder.frame_rate_divisor = 3;
	obs_encoder_set_video(&encoder, media[2]);
	assert_non_null(encoder.fps_override);
	assert_int_equal(video_output_get_info(encoder.fps_override)->fps_num, 60000);
	assert_int_equal(video_output_get_info(encoder.fps_override)->fps_den, 3003);
	assert_int_equal(encoder.timebase_num, 1001);
	assert_int_equal(encoder.timebase_den, 60000);

	encoder.frame_rate_divisor = 1;
	obs_encoder_set_video(&encoder, media[1]);
	assert_null(encoder.fps_override);
	assert_ptr_equal(encoder.media, media[1]);

	encoder.frame_rate_divisor = 4;
	obs_encoder_set_video(&encoder, media[2]);
	assert_non_null(encoder.fps_override);
	obs_encoder_set_video(&encoder, NULL);
	assert_null(encoder.fps_override);
	assert_null(encoder.media);
	assert_int_equal(log_count, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_encoder),
		cmocka_unit_test(refusals),
		cmocka_unit_test(accepted),
		cmocka_unit_test(replace),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
