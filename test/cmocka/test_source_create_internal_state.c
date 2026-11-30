/* What obs_source_create_internal() leaves behind (#5994), read through the
 * real libobs after the public constructors return:
 *
 * - an unknown id keeps the source, with its own copies of the id and the
 *   unversioned id (owns_info_id), no data, and both errors logged;
 * - a filter type is always private: no "source_create", no audio hotkeys;
 * - a type that requires a canvas, created without one, logs a warning and
 *   goes to the main canvas, firing "source_create_canvas" (with the main
 *   canvas) and then "source_create"; on another canvas only
 *   "source_create_canvas" fires, and a private copy fires neither;
 * - get_defaults and then get_defaults2 (with type_data) run on the
 *   settings before create;
 * - create sees flags == default_flags and the source enabled; flags it
 *   changes go back to default_flags, default flags it sets are kept;
 * - a create returning NULL keeps the source and logs the failure; a type
 *   with no create logs nothing;
 * - the last version and the UUID given are kept, a public source fires
 *   "source_create" and a private one does not. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <obs-internal.h>

#define INPUT_ID "test_create_internal_input"
#define AUDIO_ID "test_create_internal_audio"
#define FILTER_ID "test_create_internal_filter"
#define NULL_ID "test_create_internal_null"
#define BARE_ID "test_create_internal_bare"
#define FLAGS_ID "test_create_internal_flags"
#define DEFAULTS_ID "test_create_internal_default_flags"
#define MISSING_ID "test_create_internal_missing"

#define MAX_LOGS 64

struct log_capture {
	unsigned count;
	int level[MAX_LOGS];
	char message[MAX_LOGS][160];
};

static struct log_capture logs;

#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (logs.count >= MAX_LOGS)
		return;
	logs.level[logs.count] = level;
	vsnprintf(logs.message[logs.count], sizeof(logs.message[0]), format, args);
	logs.count++;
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

/* The index of the first message equal to `message` at `level`, or -1. */
static int logged(int level, const char *message)
{
	for (unsigned i = 0; i < logs.count; i++) {
		if (logs.level[i] == level && strcmp(logs.message[i], message) == 0)
			return (int)i;
	}
	return -1;
}

struct create_seen {
	unsigned calls;
	uint32_t flags;
	bool enabled;
	long long a;
	long long b;
	unsigned defaults_order;
	unsigned defaults2_order;
};

static struct create_seen seen;
static unsigned order;
static int type_data_value = 7;

static const char *probe_name(void *unused)
{
	(void)unused;
	return "create internal probe";
}

static void probe_defaults(obs_data_t *settings)
{
	seen.defaults_order = ++order;
	obs_data_set_default_int(settings, "a", 11);
}

static void probe_defaults2(void *type_data, obs_data_t *settings)
{
	seen.defaults2_order = ++order;
	obs_data_set_default_int(settings, "b", *(int *)type_data);
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	seen.calls++;
	seen.flags = obs_source_get_flags(source);
	seen.enabled = obs_source_enabled(source);
	seen.a = obs_data_get_int(settings, "a");
	seen.b = obs_data_get_int(settings, "b");
	return bzalloc(1);
}

static void *null_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	seen.calls++;
	return NULL;
}

static void *flags_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	obs_source_set_flags(source, 0x5);
	return bzalloc(1);
}

static void *default_flags_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	obs_source_set_default_flags(source, 0x6);
	return bzalloc(1);
}

static void probe_destroy(void *data)
{
	bfree(data);
}

static uint32_t probe_size(void *data)
{
	(void)data;
	return 16;
}

static void probe_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static struct obs_source_info input_info = {
	.id = INPUT_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.get_defaults = probe_defaults,
	.get_defaults2 = probe_defaults2,
	.type_data = &type_data_value,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static struct obs_source_info audio_info = {
	.id = AUDIO_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static struct obs_source_info filter_info = {
	.id = FILTER_ID,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static struct obs_source_info null_info = {
	.id = NULL_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = null_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static struct obs_source_info bare_info = {
	.id = BARE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static struct obs_source_info flags_info = {
	.id = FLAGS_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = flags_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static struct obs_source_info default_flags_info = {
	.id = DEFAULTS_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = default_flags_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

struct signal_seen {
	unsigned create;
	unsigned create_canvas;
	obs_source_t *source;
	obs_canvas_t *canvas;
	unsigned create_order;
	unsigned create_canvas_order;
};

static struct signal_seen signals_seen;

static void on_create(void *param, calldata_t *data)
{
	(void)param;
	signals_seen.create++;
	signals_seen.create_order = ++order;
	signals_seen.source = calldata_ptr(data, "source");
}

static void on_create_canvas(void *param, calldata_t *data)
{
	(void)param;
	signals_seen.create_canvas++;
	signals_seen.create_canvas_order = ++order;
	signals_seen.source = calldata_ptr(data, "source");
	signals_seen.canvas = calldata_ptr(data, "canvas");
}

static int setup(void **unused)
{
	(void)unused;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&input_info);
	obs_register_source(&audio_info);
	obs_register_source(&filter_info);
	obs_register_source(&null_info);
	obs_register_source(&bare_info);
	obs_register_source(&flags_info);
	obs_register_source(&default_flags_info);
	signal_handler_connect(obs_get_signal_handler(), "source_create", on_create, NULL);
	signal_handler_connect(obs_get_signal_handler(), "source_create_canvas", on_create_canvas, NULL);
	return 0;
}

static int teardown(void **unused)
{
	(void)unused;
	signal_handler_disconnect(obs_get_signal_handler(), "source_create", on_create, NULL);
	signal_handler_disconnect(obs_get_signal_handler(), "source_create_canvas", on_create_canvas, NULL);
	obs_shutdown();
	return 0;
}

static void reset(void)
{
	memset(&seen, 0, sizeof(seen));
	memset(&signals_seen, 0, sizeof(signals_seen));
	order = 0;
}

static void release(obs_source_t *source)
{
	obs_source_release(source);
	obs_wait_for_destroy_queue();
}

static obs_canvas_t *main_canvas(void)
{
	obs_canvas_t *canvas = obs_get_main_canvas();
	obs_canvas_release(canvas);
	return canvas;
}

static obs_canvas_t *canvas_of(obs_source_t *source)
{
	obs_canvas_t *canvas = obs_source_get_canvas(source);
	obs_canvas_release(canvas);
	return canvas;
}

static void unknown_id_keeps_its_own_id_copies(void **unused)
{
	(void)unused;
	reset();
	char id[] = MISSING_ID;
	capture_start();
	obs_source_t *source = obs_source_create(id, "missing", NULL, NULL);
	capture_stop();
	assert_non_null(source);
	assert_true(source->owns_info_id);
	assert_string_equal(source->info.id, MISSING_ID);
	assert_ptr_not_equal(source->info.id, id);
	assert_string_equal(source->info.unversioned_id, MISSING_ID);
	assert_ptr_not_equal(source->info.unversioned_id, source->info.id);
	assert_string_equal(obs_source_get_id(source), MISSING_ID);
	assert_int_equal(source->info.output_flags, 0);
	assert_null(source->info.create);
	assert_null(source->context.data);
	assert_null(source->context.owner);
	assert_true(source->enabled);
	assert_false(source->context.private);
	assert_int_equal(source->last_obs_ver, LIBOBS_API_VER);
	/* Not found first, the failure after it. */
	int not_found = logged(LOG_ERROR, "Source ID '" MISSING_ID "' not found");
	int failed = logged(LOG_ERROR, "Failed to create source 'missing'!");
	assert_true(not_found >= 0);
	assert_true(failed > not_found);
	assert_int_equal(logged(LOG_ERROR, "obs_source_create failed"), -1);
	/* Still public, so it is announced. */
	assert_int_equal(signals_seen.create, 1);
	assert_ptr_equal(signals_seen.source, source);
	assert_int_equal(signals_seen.create_canvas, 0);
	release(source);
}

static void filter_type_is_always_private(void **unused)
{
	(void)unused;
	reset();
	obs_source_t *source = obs_source_create(FILTER_ID, "filter", NULL, NULL);
	assert_non_null(source);
	assert_true(source->context.private);
	assert_false(source->owns_info_id);
	assert_string_equal(source->info.id, FILTER_ID);
	assert_int_equal(signals_seen.create, 0);
	assert_int_equal(signals_seen.create_canvas, 0);
	/* No audio hotkeys for a private source, even an audio one. */
	assert_int_equal(source->mute_unmute_key, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_equal(source->monitor_on_off_key, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_equal(source->push_to_mute_key, OBS_INVALID_HOTKEY_ID);
	assert_int_equal(source->push_to_talk_key, OBS_INVALID_HOTKEY_ID);
	assert_int_equal(seen.calls, 1);
	release(source);
}

static void public_audio_input_gets_audio_hotkeys(void **unused)
{
	(void)unused;
	reset();
	obs_source_t *source = obs_source_create(AUDIO_ID, "audio", NULL, NULL);
	assert_non_null(source);
	assert_int_not_equal(source->mute_unmute_key, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_not_equal(source->push_to_mute_key, OBS_INVALID_HOTKEY_ID);
	assert_int_not_equal(source->push_to_talk_key, OBS_INVALID_HOTKEY_ID);
	assert_false(source->audio_is_duplicated);
	release(source);

	reset();
	source = obs_source_create_private(AUDIO_ID, "private audio", NULL);
	assert_non_null(source);
	assert_int_equal(source->mute_unmute_key, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_equal(source->monitor_on_off_key, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_equal(source->push_to_mute_key, OBS_INVALID_HOTKEY_ID);
	assert_int_equal(source->push_to_talk_key, OBS_INVALID_HOTKEY_ID);
	assert_int_equal(signals_seen.create, 0);
	release(source);
}

static void scene_without_canvas_uses_the_main_canvas(void **unused)
{
	(void)unused;
	reset();
	capture_start();
	obs_source_t *source = obs_source_create("scene", "fallback scene", NULL, NULL);
	capture_stop();
	assert_non_null(source);
	assert_true(logged(LOG_WARNING,
			   "Attempted to add Scene without specifying a canvas! Using default canvas instead.") >= 0);
	assert_ptr_equal(canvas_of(source), main_canvas());
	/* The canvas signal first, then the global one. */
	assert_int_equal(signals_seen.create_canvas, 1);
	assert_ptr_equal(signals_seen.canvas, main_canvas());
	assert_int_equal(signals_seen.create, 1);
	assert_int_equal(signals_seen.create_canvas_order, 1);
	assert_int_equal(signals_seen.create_order, 2);
	release(source);
}

static void scene_on_another_canvas_is_announced_to_that_canvas_only(void **unused)
{
	(void)unused;
	obs_canvas_t *canvas = obs_canvas_create_private("create internal canvas", NULL, EPHEMERAL);
	assert_non_null(canvas);

	/* obs_canvas_scene_create() reaches obs_source_create_canvas(). */
	reset();
	capture_start();
	obs_scene_t *scene = obs_canvas_scene_create(canvas, "canvas scene");
	capture_stop();
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);
	assert_int_equal(logged(LOG_WARNING,
				"Attempted to add Scene without specifying a canvas! Using default canvas instead."),
			 -1);
	assert_ptr_equal(canvas_of(source), canvas);
	assert_int_equal(signals_seen.create_canvas, 1);
	assert_ptr_equal(signals_seen.canvas, canvas);
	assert_ptr_equal(signals_seen.source, source);
	assert_int_equal(signals_seen.create, 0);

	/* A private copy on that canvas (obs_source_create_private_with_canvas())
	 * announces nothing. */
	reset();
	obs_scene_t *copy = obs_scene_duplicate(scene, "private canvas scene", OBS_SCENE_DUP_PRIVATE_REFS);
	assert_non_null(copy);
	assert_ptr_equal(canvas_of(obs_scene_get_source(copy)), canvas);
	assert_int_equal(signals_seen.create_canvas, 0);
	assert_int_equal(signals_seen.create, 0);
	obs_scene_release(copy);
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();

	/* The main canvas given explicitly announces both. */
	reset();
	scene = obs_canvas_scene_create(main_canvas(), "main canvas scene");
	assert_non_null(scene);
	assert_int_equal(signals_seen.create_canvas, 1);
	assert_ptr_equal(signals_seen.canvas, main_canvas());
	assert_int_equal(signals_seen.create, 1);
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();

	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
}

static void defaults_run_before_create(void **unused)
{
	(void)unused;
	reset();
	obs_source_t *source = obs_source_create(INPUT_ID, "defaults", NULL, NULL);
	assert_non_null(source);
	assert_int_equal(seen.calls, 1);
	assert_int_equal(seen.defaults_order, 1);
	assert_int_equal(seen.defaults2_order, 2);
	/* create saw both defaults on its settings. */
	assert_int_equal(seen.a, 11);
	assert_int_equal(seen.b, 7);
	/* ...and the flags and enabled state set just before it. */
	assert_int_equal(seen.flags, 0);
	assert_true(seen.enabled);
	assert_non_null(source->context.data);
	assert_int_equal(signals_seen.create, 1);
	assert_int_equal(signals_seen.create_order, 3);
	release(source);
}

static void flags_changed_by_create_go_back_to_the_default(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create(FLAGS_ID, "flags", NULL, NULL);
	assert_non_null(source);
	assert_int_equal(obs_source_get_flags(source), 0);
	assert_int_equal(source->default_flags, 0);
	release(source);

	source = obs_source_create(DEFAULTS_ID, "default flags", NULL, NULL);
	assert_non_null(source);
	assert_int_equal(source->default_flags, 0x6);
	assert_int_equal(obs_source_get_flags(source), 0x6);
	release(source);
}

static void failed_create_keeps_the_source(void **unused)
{
	(void)unused;
	reset();
	capture_start();
	obs_source_t *source = obs_source_create(NULL_ID, "null data", NULL, NULL);
	capture_stop();
	assert_non_null(source);
	assert_int_equal(seen.calls, 1);
	assert_null(source->context.data);
	assert_true(logged(LOG_ERROR, "Failed to create source 'null data'!") >= 0);
	assert_int_equal(logged(LOG_ERROR, "obs_source_create failed"), -1);
	assert_int_equal(signals_seen.create, 1);
	release(source);

	/* A type with no create callback logs no failure. */
	reset();
	capture_start();
	source = obs_source_create(BARE_ID, "bare", NULL, NULL);
	capture_stop();
	assert_non_null(source);
	assert_null(source->context.data);
	for (unsigned i = 0; i < logs.count; i++)
		assert_null(strstr(logs.message[i], "Failed to create source"));
	release(source);
}

/* obs_load_source() and obs_load_private_source() reach
 * obs_source_create_set_last_ver() with the stored version and UUID. */
static obs_source_t *load(bool private, const char *name, const char *uuid, uint32_t prev_ver)
{
	obs_data_t *data = obs_data_create();
	obs_data_set_string(data, "id", INPUT_ID);
	obs_data_set_string(data, "name", name);
	if (uuid)
		obs_data_set_string(data, "uuid", uuid);
	obs_data_set_int(data, "prev_ver", prev_ver);
	obs_source_t *source = private ? obs_load_private_source(data) : obs_load_source(data);
	obs_data_release(data);
	return source;
}

static void last_version_and_uuid_are_kept(void **unused)
{
	(void)unused;
	reset();
	const char *uuid = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
	obs_source_t *source = load(false, "versioned", uuid, MAKE_SEMANTIC_VERSION(27, 1, 0));
	assert_non_null(source);
	assert_int_equal(obs_source_get_last_obs_version(source), MAKE_SEMANTIC_VERSION(27, 1, 0));
	assert_string_equal(obs_source_get_uuid(source), uuid);
	assert_int_equal(signals_seen.create, 1);
	release(source);

	reset();
	source = load(true, "versioned private", NULL, MAKE_SEMANTIC_VERSION(28, 0, 0));
	assert_non_null(source);
	assert_true(source->context.private);
	assert_int_equal(obs_source_get_last_obs_version(source), MAKE_SEMANTIC_VERSION(28, 0, 0));
	assert_int_equal(signals_seen.create, 0);
	release(source);

	source = obs_source_create(INPUT_ID, "current", NULL, NULL);
	assert_non_null(source);
	assert_int_equal(obs_source_get_last_obs_version(source), LIBOBS_API_VER);
	release(source);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(unknown_id_keeps_its_own_id_copies),
		cmocka_unit_test(filter_type_is_always_private),
		cmocka_unit_test(public_audio_input_gets_audio_hotkeys),
		cmocka_unit_test(scene_without_canvas_uses_the_main_canvas),
		cmocka_unit_test(scene_on_another_canvas_is_announced_to_that_canvas_only),
		cmocka_unit_test(defaults_run_before_create),
		cmocka_unit_test(flags_changed_by_create_go_back_to_the_default),
		cmocka_unit_test(failed_create_keeps_the_source),
		cmocka_unit_test(last_version_and_uuid_are_kept),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
