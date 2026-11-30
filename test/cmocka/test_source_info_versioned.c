/* Public-API characterization of the versioned source type lookup
 * (get_source_info2) and the hidden export obs_enable_source_type, in
 * obs-source-info-versioned.c.h, before their port (#6014).
 *
 * get_source_info2 is reached through obs_register_source(): a registration
 * whose unversioned ID and version are already registered is refused with
 * "Source '<id>' already exists!  Duplicate library?", anything else is
 * kept. obs_enable_source_type is seen through obs_get_source_output_flags().
 * A NULL ID is left out: the C passes it to strcmp. */
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>

#include <obs.h>

/* Hidden export, declared by its only caller (the Lua source scripting). */
EXPORT void obs_enable_source_type(const char *name, bool enable);

#define MAX_LOGS 64

static struct {
	unsigned count;
	int level[MAX_LOGS];
	char message[MAX_LOGS][200];
} logs;

#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (logs.count < MAX_LOGS) {
		logs.level[logs.count] = level;
		vsnprintf(logs.message[logs.count], sizeof(logs.message[0]), format, args);
		logs.count++;
	}
}

static log_handler_t saved_handler;
static void *saved_param;

static void capture_start(void)
{
	memset(&logs, 0, sizeof(logs));
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(capture_log, NULL);
}

static void capture_stop(void)
{
	base_set_log_handler(saved_handler, saved_param);
}

/* How many "already exists" warnings name `id`. */
static unsigned duplicates_logged(const char *id)
{
	char expected[200];
	snprintf(expected, sizeof(expected),
		 "obs_register_source: Source '%s' already exists!  "
		 "Duplicate library?",
		 id);
	unsigned found = 0;
	for (unsigned i = 0; i < logs.count; i++)
		if (logs.level[i] == LOG_WARNING && strcmp(logs.message[i], expected) == 0)
			found++;
	return found;
}

static const char *info2_name(void *unused)
{
	(void)unused;
	return "Versioned lookup";
}

static void *info2_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void info2_destroy(void *data)
{
	(void)data;
}

static bool info2_audio_render(void *data, uint64_t *timestamp, struct obs_source_audio_mix *audio, uint32_t mixers,
			       size_t channels, size_t sample_rate)
{
	(void)data;
	(void)timestamp;
	(void)audio;
	(void)mixers;
	(void)channels;
	(void)sample_rate;
	return false;
}

static void register_type(const char *id, uint32_t version, enum obs_source_type type, uint32_t flags)
{
	struct obs_source_info info = {
		.id = id,
		.version = version,
		.type = type,
		.output_flags = flags,
		.get_name = info2_name,
		.create = info2_create,
		.destroy = info2_destroy,
		.audio_render = info2_audio_render,
	};
	obs_register_source(&info);
}

static size_t registered_inputs(void)
{
	size_t count = 0;
	const char *id;
	while (obs_enum_input_types(count, &id))
		count++;
	return count;
}

#define FLAGS_A (OBS_SOURCE_AUDIO)
#define FLAGS_B (OBS_SOURCE_AUDIO | OBS_SOURCE_DO_NOT_DUPLICATE)
#define FLAGS_C (OBS_SOURCE_AUDIO | OBS_SOURCE_DO_NOT_SELF_MONITOR)

/* The same unversioned ID and version again: refused, logged once, and the
 * first registration stays. */
static void same_id_and_version_is_refused(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	size_t before = registered_inputs();
	capture_start();
	register_type("info2_dup", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	register_type("info2_dup", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_B);
	register_type("info2_dup_v2", 2, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	register_type("info2_dup_v2", 2, OBS_SOURCE_TYPE_INPUT, FLAGS_B);
	capture_stop();

	assert_int_equal(duplicates_logged("info2_dup"), 1);
	assert_int_equal(duplicates_logged("info2_dup_v2"), 1);
	assert_int_equal(registered_inputs(), before + 2);
	assert_int_equal(obs_get_source_output_flags("info2_dup"), FLAGS_A);
	assert_int_equal(obs_get_source_output_flags("info2_dup_v2_v2"), FLAGS_A);
	obs_shutdown();
}

/* The check covers every source type list: a filter with an input's ID and
 * version is refused too. */
static void duplicate_across_types_is_refused(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	capture_start();
	register_type("info2_kind", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	register_type("info2_kind", 0, OBS_SOURCE_TYPE_FILTER, FLAGS_B);
	capture_stop();

	assert_int_equal(duplicates_logged("info2_kind"), 1);
	assert_int_equal(obs_get_source_output_flags("info2_kind"), FLAGS_A);
	const char *id;
	for (size_t i = 0; obs_enum_filter_types(i, &id); i++)
		assert_string_not_equal(id, "info2_kind");
	obs_shutdown();
}

/* Another version of the same ID is a different type: kept under its
 * versioned ID, in either order. */
static void other_version_is_kept(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	capture_start();
	register_type("info2_ver", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	register_type("info2_ver", 1, OBS_SOURCE_TYPE_INPUT, FLAGS_B);
	register_type("info2_rev", 3, OBS_SOURCE_TYPE_INPUT, FLAGS_B);
	register_type("info2_rev", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_C);
	/* And each one again: refused. */
	register_type("info2_ver", 1, OBS_SOURCE_TYPE_INPUT, FLAGS_C);
	register_type("info2_rev", 3, OBS_SOURCE_TYPE_INPUT, FLAGS_C);
	register_type("info2_rev", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	capture_stop();

	assert_int_equal(duplicates_logged("info2_ver"), 1);
	assert_int_equal(duplicates_logged("info2_rev"), 2);
	assert_int_equal(obs_get_source_output_flags("info2_ver"), FLAGS_A);
	assert_int_equal(obs_get_source_output_flags("info2_ver_v1"), FLAGS_B);
	assert_int_equal(obs_get_source_output_flags("info2_rev_v3"), FLAGS_B);
	assert_int_equal(obs_get_source_output_flags("info2_rev"), FLAGS_C);
	obs_shutdown();
}

/* The check compares the unversioned ID, not the stored one: "info2_x" at
 * version 1 is stored as "info2_x_v1", and an unversioned "info2_x_v1" is
 * still kept (another unversioned ID). The whole ID is compared, case and
 * all. */
static void unversioned_id_is_compared(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	size_t before = registered_inputs();
	capture_start();
	register_type("info2_x", 1, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	register_type("info2_x_v1", 1, OBS_SOURCE_TYPE_INPUT, FLAGS_B);
	register_type("info2_x_v1", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_C);
	register_type("INFO2_X", 1, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	register_type("info2_", 1, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	register_type("info2_xx", 1, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	capture_stop();

	assert_int_equal(duplicates_logged("info2_x"), 0);
	assert_int_equal(duplicates_logged("info2_x_v1"), 0);
	assert_int_equal(registered_inputs(), before + 6);
	assert_int_equal(obs_get_source_output_flags("info2_x_v1"), FLAGS_A);
	assert_int_equal(obs_get_source_output_flags("info2_x_v1_v1"), FLAGS_B);

	capture_start();
	register_type("info2_x", 1, OBS_SOURCE_TYPE_INPUT, FLAGS_C);
	capture_stop();
	assert_int_equal(duplicates_logged("info2_x"), 1);
	assert_int_equal(registered_inputs(), before + 6);
	obs_shutdown();
}

/* obs_enable_source_type() sets and clears OBS_SOURCE_CAP_DISABLED in the
 * type's flags, keeps every other flag, and looks the type up by its full
 * (versioned) ID. */
static void enable_source_type_toggles_disabled(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	register_type("info2_toggle", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_B);
	register_type("info2_toggle", 2, OBS_SOURCE_TYPE_INPUT, FLAGS_A);
	register_type("info2_off", 0, OBS_SOURCE_TYPE_INPUT, FLAGS_C | OBS_SOURCE_CAP_DISABLED);

	obs_enable_source_type("info2_toggle", false);
	assert_int_equal(obs_get_source_output_flags("info2_toggle"), FLAGS_B | OBS_SOURCE_CAP_DISABLED);
	assert_int_equal(obs_get_source_output_flags("info2_toggle_v2"), FLAGS_A);
	obs_enable_source_type("info2_toggle", false);
	assert_int_equal(obs_get_source_output_flags("info2_toggle"), FLAGS_B | OBS_SOURCE_CAP_DISABLED);
	obs_enable_source_type("info2_toggle", true);
	assert_int_equal(obs_get_source_output_flags("info2_toggle"), FLAGS_B);
	obs_enable_source_type("info2_toggle", true);
	assert_int_equal(obs_get_source_output_flags("info2_toggle"), FLAGS_B);

	obs_enable_source_type("info2_toggle_v2", false);
	assert_int_equal(obs_get_source_output_flags("info2_toggle_v2"), FLAGS_A | OBS_SOURCE_CAP_DISABLED);
	assert_int_equal(obs_get_source_output_flags("info2_toggle"), FLAGS_B);

	obs_enable_source_type("info2_off", true);
	assert_int_equal(obs_get_source_output_flags("info2_off"), FLAGS_C);

	/* Unknown IDs change nothing. */
	obs_enable_source_type("info2_missing", false);
	obs_enable_source_type("", false);
	obs_enable_source_type("INFO2_TOGGLE", false);
	obs_enable_source_type("info2_toggle_v", false);
	assert_int_equal(obs_get_source_output_flags("info2_toggle"), FLAGS_B);
	assert_int_equal(obs_get_source_output_flags("info2_toggle_v2"), FLAGS_A | OBS_SOURCE_CAP_DISABLED);
	assert_int_equal(obs_get_source_output_flags("info2_off"), FLAGS_C);
	obs_shutdown();
}

/* With nothing registered, an unknown type is a no-op too. */
static void enable_source_type_before_registration(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	obs_enable_source_type("info2_none", false);
	obs_enable_source_type("info2_none", true);
	assert_int_equal(obs_get_source_output_flags("info2_none"), 0);
	obs_shutdown();
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(same_id_and_version_is_refused),
		cmocka_unit_test(duplicate_across_types_is_refused),
		cmocka_unit_test(other_version_is_kept),
		cmocka_unit_test(unversioned_id_is_compared),
		cmocka_unit_test(enable_source_type_toggles_disabled),
		cmocka_unit_test(enable_source_type_before_registration),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
