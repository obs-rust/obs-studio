/* obs_output_remove_encoder_internal() through its one caller,
 * obs_encoder_destroy() (#6259).
 *
 * The destroy walks the encoder's outputs list and, for each output it
 * names, clears every slot of the encoder's kind that still holds it,
 * releasing one reference per slot, without checking whether the output is
 * active. Every slot set through obs_output_set_video_encoder2() or
 * obs_output_set_audio_encoder() holds its own reference, so the destroy
 * only meets a populated slot when a caller releases references it does not
 * own. The cases do that on purpose, then check the output's slots, its
 * caption tracks and the other encoders' reference counts.
 *
 * obs_output_remove_encoder() itself has no caller and neither function is
 * exported; the Tier 1 and Tier 3 tests of the port cover the NULL output
 * and the active refusal by calling them directly.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <obs-internal.h>
#include <util/threading.h>

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "remove encoder test";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	(void)output;
	return bzalloc(1);
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bzalloc(1);
}

static void destroy(void *data)
{
	bfree(data);
}

static bool start(void *data)
{
	(void)data;
	return false;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void packet(void *data, struct encoder_packet *pkt)
{
	(void)data;
	(void)pkt;
}

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *pkt, bool *received)
{
	(void)data;
	(void)frame;
	(void)pkt;
	*received = false;
	return true;
}

static size_t frame_size(void *data)
{
	(void)data;
	return 1024;
}

static const char *const OUTPUT_ID = "remove_encoder_output";
static const char *const VIDEO_ID = "remove_encoder_video";
static const char *const AUDIO_ID = "remove_encoder_audio";

static int setup(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	struct obs_output_info info = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK_AV,
		.get_name = type_name,
		.create = output_create,
		.destroy = destroy,
		.start = start,
		.stop = output_stop,
		.encoded_packet = packet,
	};
	obs_register_output(&info);
	struct obs_encoder_info encoder = {
		.id = VIDEO_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = destroy,
		.encode = encode,
	};
	obs_register_encoder(&encoder);
	encoder.id = AUDIO_ID;
	encoder.type = OBS_ENCODER_AUDIO;
	encoder.codec = "aac";
	encoder.get_frame_size = frame_size;
	obs_register_encoder(&encoder);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

static long references(obs_encoder_t *encoder)
{
	return os_atomic_load_long(&encoder->context.control->ref.refs);
}

static obs_output_t *new_output(const char *name)
{
	obs_output_t *output = obs_output_create(OUTPUT_ID, name, NULL, NULL);
	assert_non_null(output);
	return output;
}

static obs_encoder_t *new_video(const char *name)
{
	obs_encoder_t *encoder = obs_video_encoder_create(VIDEO_ID, name, NULL, NULL);
	assert_non_null(encoder);
	return encoder;
}

static obs_encoder_t *new_audio(const char *name, size_t mixer)
{
	obs_encoder_t *encoder = obs_audio_encoder_create(AUDIO_ID, name, NULL, mixer, NULL);
	assert_non_null(encoder);
	return encoder;
}

/* Drops every reference the encoder has, the slots' included: the last one
 * runs obs_encoder_destroy(). */
static void destroy_held(obs_encoder_t *encoder)
{
	long held = references(encoder) + 1;
	for (long i = 0; i < held; i++)
		obs_encoder_release(encoder);
}

/* A video encoder in two slots of one output: both slots are cleared, the
 * caption tracks they made stay, the other video slot and the audio slots
 * keep their encoders and references. */
static void video_destroy_clears_its_slots(void **state)
{
	(void)state;
	obs_output_t *output = new_output("remove video");
	obs_encoder_t *doomed = new_video("remove video doomed");
	obs_encoder_t *kept = new_video("remove video kept");
	obs_encoder_t *audio = new_audio("remove video audio", 0);

	obs_output_set_video_encoder2(output, doomed, 0);
	obs_output_set_video_encoder2(output, kept, 1);
	obs_output_set_video_encoder2(output, doomed, 2);
	obs_output_set_audio_encoder(output, audio, 0);
	assert_int_equal(doomed->outputs.num, 2);
	long kept_refs = references(kept);
	long audio_refs = references(audio);

	destroy_held(doomed);

	assert_null(output->video_encoders[0]);
	assert_ptr_equal(output->video_encoders[1], kept);
	assert_null(output->video_encoders[2]);
	for (size_t i = 3; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		assert_null(output->video_encoders[i]);
	assert_ptr_equal(output->audio_encoders[0], audio);
	assert_non_null(output->caption_tracks[0]);
	assert_non_null(output->caption_tracks[1]);
	assert_non_null(output->caption_tracks[2]);
	assert_int_equal(references(kept), kept_refs);
	assert_int_equal(references(audio), audio_refs);
	assert_int_equal(kept->outputs.num, 1);
	assert_int_equal(audio->outputs.num, 1);

	obs_output_release(output);
	assert_int_equal(kept->outputs.num, 0);
	assert_int_equal(audio->outputs.num, 0);
	obs_encoder_release(kept);
	obs_encoder_release(audio);
}

/* An audio encoder in two audio slots: both cleared, the other audio slot
 * and the video slot untouched. */
static void audio_destroy_clears_its_slots(void **state)
{
	(void)state;
	obs_output_t *output = new_output("remove audio");
	obs_encoder_t *video = new_video("remove audio video");
	obs_encoder_t *doomed = new_audio("remove audio doomed", 0);
	obs_encoder_t *kept = new_audio("remove audio kept", 1);

	obs_output_set_video_encoder2(output, video, 0);
	obs_output_set_audio_encoder(output, doomed, 0);
	obs_output_set_audio_encoder(output, kept, 1);
	obs_output_set_audio_encoder(output, doomed, MAX_OUTPUT_AUDIO_ENCODERS - 1);
	long video_refs = references(video);
	long kept_refs = references(kept);

	destroy_held(doomed);

	assert_null(output->audio_encoders[0]);
	assert_ptr_equal(output->audio_encoders[1], kept);
	for (size_t i = 2; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		assert_null(output->audio_encoders[i]);
	assert_ptr_equal(output->video_encoders[0], video);
	assert_non_null(output->caption_tracks[0]);
	assert_int_equal(references(video), video_refs);
	assert_int_equal(references(kept), kept_refs);

	obs_output_release(output);
	obs_encoder_release(video);
	obs_encoder_release(kept);
}

/* Every output on the encoder's list is cleared, and an active one too: the
 * destroy does not check whether the output is active. */
static void destroy_clears_every_output_even_active(void **state)
{
	(void)state;
	obs_output_t *idle = new_output("remove idle");
	obs_output_t *busy = new_output("remove busy");
	obs_encoder_t *doomed = new_video("remove shared doomed");

	obs_output_set_video_encoder2(idle, doomed, 0);
	obs_output_set_video_encoder2(busy, doomed, 3);
	os_atomic_set_bool(&busy->active, true);

	destroy_held(doomed);

	assert_null(idle->video_encoders[0]);
	assert_null(busy->video_encoders[3]);
	assert_non_null(busy->caption_tracks[3]);

	os_atomic_set_bool(&busy->active, false);
	obs_output_release(idle);
	obs_output_release(busy);
}

/* An output whose slot was cleared through the setter is off the list:
 * destroying the encoder afterwards leaves that output alone. */
static void cleared_slot_is_not_revisited(void **state)
{
	(void)state;
	obs_output_t *output = new_output("remove cleared");
	obs_encoder_t *doomed = new_video("remove cleared doomed");
	obs_encoder_t *next = new_video("remove cleared next");

	obs_output_set_video_encoder2(output, doomed, 0);
	obs_output_set_video_encoder2(output, next, 0);
	assert_int_equal(doomed->outputs.num, 0);
	long next_refs = references(next);

	obs_encoder_release(doomed);

	assert_ptr_equal(output->video_encoders[0], next);
	assert_int_equal(references(next), next_refs);

	obs_output_release(output);
	obs_encoder_release(next);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(video_destroy_clears_its_slots, setup, teardown),
		cmocka_unit_test_setup_teardown(audio_destroy_clears_its_slots, setup, teardown),
		cmocka_unit_test_setup_teardown(destroy_clears_every_output_even_active, setup, teardown),
		cmocka_unit_test_setup_teardown(cleared_slot_is_not_revisited, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
