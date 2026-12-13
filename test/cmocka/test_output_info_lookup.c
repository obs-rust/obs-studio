/* Public-API characterization of the encoder and output type lookups
 * (find_encoder in obs-encoder-info-lookup.c.h, find_output in
 * obs-output-info-lookup.c.h) before their port (#6661): every call below
 * reaches one of them with the given ID and reports what it found, and
 * registration asks it whether the ID is taken. A NULL encoder ID with a
 * type registered is left out: the C compares it with strcmp. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <cmocka.h>

#include <obs-module.h>

static const char *encoder_first_name(void *type_data)
{
	(void)type_data;
	return "Encoder first";
}

static const char *encoder_second_name(void *type_data)
{
	(void)type_data;
	return "Encoder second";
}

static const char *encoder_upper_name(void *type_data)
{
	(void)type_data;
	return "Encoder upper";
}

static const char *encoder_refused_name(void *type_data)
{
	(void)type_data;
	assert_true(false); /* A refused duplicate is never asked. */
	return NULL;
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return NULL;
}

static void encoder_destroy(void *data)
{
	(void)data;
}

static bool encoder_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)frame;
	(void)packet;
	(void)received;
	return false;
}

static size_t encoder_frame_size(void *data)
{
	(void)data;
	return 1024;
}

static void register_encoder(const char *id, const char *(*get_name)(void *), enum obs_encoder_type type,
			     const char *codec, uint32_t caps)
{
	struct obs_encoder_info info = {
		.id = id,
		.type = type,
		.codec = codec,
		.caps = caps,
		.get_name = get_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encoder_encode,
		.get_frame_size = encoder_frame_size,
	};
	obs_register_encoder(&info);
}

static const char *output_first_name(void *type_data)
{
	(void)type_data;
	return "Output first";
}

static const char *output_second_name(void *type_data)
{
	(void)type_data;
	return "Output second";
}

static const char *output_upper_name(void *type_data)
{
	(void)type_data;
	return "Output upper";
}

static const char *output_refused_name(void *type_data)
{
	(void)type_data;
	assert_true(false); /* A refused duplicate is never asked. */
	return NULL;
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	(void)output;
	return NULL;
}

static void output_destroy(void *data)
{
	(void)data;
}

static bool output_start(void *data)
{
	(void)data;
	return false;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void output_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static void register_output(const char *id, const char *(*get_name)(void *), uint32_t flags, const char *video)
{
	struct obs_output_info info = {
		.id = id,
		.flags = flags | OBS_OUTPUT_ENCODED,
		.get_name = get_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
		.encoded_video_codecs = video,
	};
	obs_register_output(&info);
}

#define FIRST_CAPS OBS_ENCODER_CAP_DYN_BITRATE
#define SECOND_CAPS (OBS_ENCODER_CAP_DEPRECATED | OBS_ENCODER_CAP_ROI)
#define FIRST_FLAGS OBS_OUTPUT_VIDEO
#define SECOND_FLAGS (OBS_OUTPUT_AUDIO | OBS_OUTPUT_MULTI_TRACK)

static void assert_encoder_not_found(const char *id)
{
	assert_null(obs_encoder_get_display_name(id));
	assert_null(obs_get_encoder_codec(id));
	assert_int_equal(obs_get_encoder_type(id), OBS_ENCODER_AUDIO);
	assert_int_equal(obs_get_encoder_caps(id), 0);
	assert_null(obs_get_encoder_properties(id));
}

static void assert_encoder_found(const char *id, const char *name, enum obs_encoder_type type, const char *codec,
				 uint32_t caps)
{
	assert_string_equal(obs_encoder_get_display_name(id), name);
	assert_string_equal(obs_get_encoder_codec(id), codec);
	assert_int_equal(obs_get_encoder_type(id), type);
	assert_int_equal(obs_get_encoder_caps(id), caps);
}

static void assert_output_not_found(const char *id)
{
	assert_null(obs_output_get_display_name(id));
	assert_int_equal(obs_get_output_flags(id), 0);
	assert_null(obs_get_output_supported_video_codecs(id));
	assert_null(obs_get_output_properties(id));
}

static void assert_output_found(const char *id, const char *name, uint32_t flags, const char *video)
{
	assert_string_equal(obs_output_get_display_name(id), name);
	assert_int_equal(obs_get_output_flags(id), flags | OBS_OUTPUT_ENCODED);
	assert_string_equal(obs_get_output_supported_video_codecs(id), video);
}

static const char *misses[] = {
	"", "lookup", "lookup_firs", "lookup_first ", "lookup_firstx", "Lookup_first", "lookup_third"};

static void unknown_ids_before_registration(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	assert_encoder_not_found("lookup_first");
	assert_encoder_not_found("");
	/* With no encoder type the lookup loop never runs, so a NULL ID is
	 * never compared. */
	assert_encoder_not_found(NULL);
	assert_output_not_found("lookup_first");
	assert_output_not_found("");
	assert_output_not_found(NULL);
	obs_shutdown();
}

static void registered_ids_and_near_misses(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	register_encoder("lookup_first", encoder_first_name, OBS_ENCODER_VIDEO, "h264", FIRST_CAPS);
	register_encoder("lookup_second", encoder_second_name, OBS_ENCODER_AUDIO, "aac", SECOND_CAPS);
	register_output("lookup_first", output_first_name, FIRST_FLAGS, "h264");
	register_output("lookup_second", output_second_name, SECOND_FLAGS, "hevc");

	assert_encoder_found("lookup_first", "Encoder first", OBS_ENCODER_VIDEO, "h264", FIRST_CAPS);
	assert_encoder_found("lookup_second", "Encoder second", OBS_ENCODER_AUDIO, "aac", SECOND_CAPS);
	assert_output_found("lookup_first", "Output first", FIRST_FLAGS, "h264");
	assert_output_found("lookup_second", "Output second", SECOND_FLAGS, "hevc");

	/* Whole-string, case-sensitive compare: no prefix, suffix or case match. */
	for (size_t i = 0; i < sizeof(misses) / sizeof(misses[0]); i++) {
		assert_encoder_not_found(misses[i]);
		assert_output_not_found(misses[i]);
	}

	/* find_output() returns NULL for a NULL ID, types registered or not. */
	assert_output_not_found(NULL);
	obs_shutdown();
}

/* Another case is another ID: it registers as its own type, and each
 * spelling finds its own. */
static void differently_cased_ids_are_distinct_types(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	register_encoder("lookup_case", encoder_first_name, OBS_ENCODER_VIDEO, "h264", FIRST_CAPS);
	register_encoder("LOOKUP_CASE", encoder_upper_name, OBS_ENCODER_AUDIO, "opus", SECOND_CAPS);
	register_output("lookup_case", output_first_name, FIRST_FLAGS, "h264");
	register_output("LOOKUP_CASE", output_upper_name, SECOND_FLAGS, "av1");

	assert_encoder_found("lookup_case", "Encoder first", OBS_ENCODER_VIDEO, "h264", FIRST_CAPS);
	assert_encoder_found("LOOKUP_CASE", "Encoder upper", OBS_ENCODER_AUDIO, "opus", SECOND_CAPS);
	assert_encoder_not_found("Lookup_Case");
	assert_output_found("lookup_case", "Output first", FIRST_FLAGS, "h264");
	assert_output_found("LOOKUP_CASE", "Output upper", SECOND_FLAGS, "av1");
	assert_output_not_found("Lookup_Case");
	obs_shutdown();
}

/* Registration asks the lookup whether the ID is taken and refuses a
 * duplicate, so the first registered type keeps answering for it. */
static void duplicate_registration_is_refused(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	register_encoder("lookup_dup", encoder_first_name, OBS_ENCODER_VIDEO, "h264", FIRST_CAPS);
	register_encoder("lookup_dup", encoder_refused_name, OBS_ENCODER_AUDIO, "aac", SECOND_CAPS);
	register_output("lookup_dup", output_first_name, FIRST_FLAGS, "h264");
	register_output("lookup_dup", output_refused_name, SECOND_FLAGS, "hevc");

	assert_encoder_found("lookup_dup", "Encoder first", OBS_ENCODER_VIDEO, "h264", FIRST_CAPS);
	assert_output_found("lookup_dup", "Output first", FIRST_FLAGS, "h264");

	const char *id = NULL;
	assert_true(obs_enum_encoder_types(0, &id));
	assert_string_equal(id, "lookup_dup");
	assert_false(obs_enum_encoder_types(1, &id));
	assert_true(obs_enum_output_types(0, &id));
	assert_string_equal(id, "lookup_dup");
	assert_false(obs_enum_output_types(1, &id));
	obs_shutdown();
}

/* Every type of a longer registry is found by its own ID, the last one
 * included, and the empty ID only by an empty registered ID. */
static void every_registered_type_is_found(void **state)
{
	(void)state;
	static char ids[12][16];
	assert_true(obs_startup("en-US", NULL, NULL));
	for (size_t i = 0; i < 12; i++) {
		snprintf(ids[i], sizeof(ids[i]), "lookup_%zu", i);
		register_encoder(ids[i], i & 1 ? encoder_second_name : encoder_first_name,
				 i & 1 ? OBS_ENCODER_AUDIO : OBS_ENCODER_VIDEO, ids[i],
				 i & 1 ? SECOND_CAPS : FIRST_CAPS);
		register_output(ids[i], i & 1 ? output_second_name : output_first_name, (uint32_t)i << 8, ids[i]);
	}
	for (size_t i = 0; i < 12; i++) {
		assert_encoder_found(ids[i], i & 1 ? "Encoder second" : "Encoder first",
				     i & 1 ? OBS_ENCODER_AUDIO : OBS_ENCODER_VIDEO, ids[i],
				     i & 1 ? SECOND_CAPS : FIRST_CAPS);
		assert_output_found(ids[i], i & 1 ? "Output second" : "Output first", (uint32_t)i << 8, ids[i]);
	}
	assert_encoder_not_found("lookup_12");
	assert_encoder_not_found("");
	assert_output_not_found("lookup_12");
	assert_output_not_found("");

	register_encoder("", encoder_upper_name, OBS_ENCODER_VIDEO, "empty", 0);
	register_output("", output_upper_name, 0, "empty");
	assert_encoder_found("", "Encoder upper", OBS_ENCODER_VIDEO, "empty", 0);
	assert_output_found("", "Output upper", 0, "empty");
	obs_shutdown();
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(unknown_ids_before_registration),
		cmocka_unit_test(registered_ids_and_near_misses),
		cmocka_unit_test(differently_cased_ids_are_distinct_types),
		cmocka_unit_test(duplicate_registration_is_refused),
		cmocka_unit_test(every_registered_type_is_found),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
