/* Characterize obs_source_init_audio_hotkeys() (#5897), which
 * obs_source_create_internal() calls for every source that is not private:
 * a public audio input registers the mute/unmute pair, the monitor-on/off
 * pair, push-to-mute and push-to-talk, in that order, owned by the source,
 * with the source as their data and the core's descriptions, and stores the
 * four IDs; any other source registers nothing and keeps the invalid IDs.
 * The sources never enter the mix, so no audio thread consumes their
 * actions. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <obs-internal.h>

#define AUDIO_ID "test_source_audio_hotkeys_audio"
#define VIDEO_ID "test_source_audio_hotkeys_video"
#define FILTER_ID "test_source_audio_hotkeys_filter"

static const char *probe_name(void *unused)
{
	(void)unused;
	return "audio hotkeys characterization";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void probe_destroy(void *unused)
{
	(void)unused;
}

static uint32_t probe_size(void *unused)
{
	(void)unused;
	return 16;
}

static struct obs_audio_data *probe_filter_audio(void *unused, struct obs_audio_data *audio)
{
	(void)unused;
	return audio;
}

static int setup(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	struct obs_audio_info audio = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	assert_true(obs_reset_audio(&audio));
	struct obs_source_info audio_info = {
		.id = AUDIO_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = probe_name,
		.create = probe_create,
		.destroy = probe_destroy,
	};
	obs_register_source(&audio_info);
	struct obs_source_info video_info = {
		.id = VIDEO_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = probe_name,
		.create = probe_create,
		.destroy = probe_destroy,
		.get_width = probe_size,
		.get_height = probe_size,
	};
	obs_register_source(&video_info);
	struct obs_source_info filter_info = {
		.id = FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = probe_name,
		.create = probe_create,
		.destroy = probe_destroy,
		.filter_audio = probe_filter_audio,
	};
	obs_register_source(&filter_info);
	obs_hotkeys_set_audio_hotkeys_translations("Mute it", "Unmute it", "Push mute", "Push talk", "Monitor on",
						   "Monitor off");
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	while (obs_wait_for_destroy_queue())
		;
	obs_shutdown();
	return 0;
}

/* The hotkeys a source registered, in the order the enum gives them
 * (ascending ID: the registration order). */
struct owned {
	obs_source_t *source;
	obs_hotkey_t *keys[8];
	size_t count;
};

static bool collect_owned(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	(void)id;
	struct owned *owned = data;
	if (obs_hotkey_get_registerer_type(key) != OBS_HOTKEY_REGISTERER_SOURCE)
		return true;
	obs_weak_source_t *weak = obs_hotkey_get_registerer(key);
	if (!obs_weak_source_references_source(weak, owned->source))
		return true;
	if (owned->count < 8)
		owned->keys[owned->count] = key;
	owned->count++;
	return true;
}

static void collect(obs_source_t *source, struct owned *owned)
{
	memset(owned, 0, sizeof(*owned));
	owned->source = source;
	obs_enum_hotkeys(collect_owned, owned);
}

static void expect_none(obs_source_t *source)
{
	assert_non_null(source);
	assert_true(source->mute_unmute_key == OBS_INVALID_HOTKEY_PAIR_ID);
	assert_true(source->monitor_on_off_key == OBS_INVALID_HOTKEY_PAIR_ID);
	assert_true(source->push_to_mute_key == OBS_INVALID_HOTKEY_ID);
	assert_true(source->push_to_talk_key == OBS_INVALID_HOTKEY_ID);
	struct owned owned;
	collect(source, &owned);
	assert_int_equal(owned.count, 0);
}

static void audio_input_registers_four(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create(AUDIO_ID, "audio input", NULL, NULL);
	assert_non_null(source);
	obs_source_remove(source);

	struct owned owned;
	collect(source, &owned);
	assert_int_equal(owned.count, 6);

	static const char *names[] = {"libobs.mute",        "libobs.unmute",       "libobs.monitor-on",
				      "libobs.monitor-off", "libobs.push-to-mute", "libobs.push-to-talk"};
	static const char *descriptions[] = {"Mute it",     "Unmute it", "Monitor on",
					     "Monitor off", "Push mute", "Push talk"};
	for (size_t i = 0; i < 6; i++) {
		assert_string_equal(obs_hotkey_get_name(owned.keys[i]), names[i]);
		assert_string_equal(obs_hotkey_get_description(owned.keys[i]), descriptions[i]);
		if (i > 0)
			assert_true(owned.keys[i - 1]->id < owned.keys[i]->id);
	}

	/* The two pairs: each half's partner is the other, the pair's data is
	 * the source on both sides, and its ID is the one the source stores. */
	const obs_hotkey_pair_id stored_pairs[] = {source->mute_unmute_key, source->monitor_on_off_key};
	for (size_t p = 0; p < 2; p++) {
		obs_hotkey_t *on = owned.keys[p * 2];
		obs_hotkey_t *off = owned.keys[p * 2 + 1];
		assert_true(obs_hotkey_get_pair_partner_id(on) == off->id);
		assert_true(obs_hotkey_get_pair_partner_id(off) == on->id);
		obs_hotkey_pair_t *pair = on->data;
		assert_ptr_equal(off->data, pair);
		assert_true(pair->pair_id == stored_pairs[p]);
		assert_true(pair->id[0] == on->id);
		assert_true(pair->id[1] == off->id);
		assert_ptr_equal(pair->data[0], source);
		assert_ptr_equal(pair->data[1], source);
	}
	assert_true(source->mute_unmute_key != OBS_INVALID_HOTKEY_PAIR_ID);
	assert_true(source->monitor_on_off_key != OBS_INVALID_HOTKEY_PAIR_ID);
	assert_true(source->mute_unmute_key < source->monitor_on_off_key);

	/* The two single hotkeys: the stored IDs, the source as data. */
	assert_true(owned.keys[4]->id == source->push_to_mute_key);
	assert_true(owned.keys[5]->id == source->push_to_talk_key);
	assert_ptr_equal(owned.keys[4]->data, source);
	assert_ptr_equal(owned.keys[5]->data, source);
	assert_true(obs_hotkey_get_pair_partner_id(owned.keys[4]) == OBS_INVALID_HOTKEY_ID);
	assert_true(obs_hotkey_get_pair_partner_id(owned.keys[5]) == OBS_INVALID_HOTKEY_ID);

	/* The registered callbacks are the source's own: each one acts on it. */
	obs_hotkey_pair_t *mute = owned.keys[0]->data;
	obs_source_set_muted(source, false);
	assert_true(mute->func[0](mute->data[0], mute->pair_id, owned.keys[0], true));
	assert_true(obs_source_muted(source));
	assert_true(mute->func[1](mute->data[1], mute->pair_id, owned.keys[1], true));
	assert_false(obs_source_muted(source));

	obs_hotkey_pair_t *monitor = owned.keys[2]->data;
	obs_source_set_monitoring_enabled(source, false);
	assert_true(monitor->func[0](monitor->data[0], monitor->pair_id, owned.keys[2], true));
	assert_true(obs_source_get_monitoring_enabled(source));
	assert_true(monitor->func[1](monitor->data[1], monitor->pair_id, owned.keys[3], true));
	assert_false(obs_source_get_monitoring_enabled(source));

	assert_false(source->user_push_to_mute_pressed);
	owned.keys[4]->func(owned.keys[4]->data, owned.keys[4]->id, owned.keys[4], true);
	assert_true(source->user_push_to_mute_pressed);
	assert_false(source->user_push_to_talk_pressed);
	owned.keys[5]->func(owned.keys[5]->data, owned.keys[5]->id, owned.keys[5], true);
	assert_true(source->user_push_to_talk_pressed);

	obs_source_release(source);
}

/* A NULL description is registered as NULL (the core's monitor
 * descriptions start NULL: only the others get English defaults). */
static void null_descriptions_pass_through(void **state)
{
	(void)state;
	obs_hotkeys_set_audio_hotkeys_translations("M", "U", "PM", "PT", NULL, NULL);
	obs_source_t *source = obs_source_create(AUDIO_ID, "null monitor", NULL, NULL);
	assert_non_null(source);
	obs_source_remove(source);
	struct owned owned;
	collect(source, &owned);
	assert_int_equal(owned.count, 6);
	assert_string_equal(obs_hotkey_get_description(owned.keys[0]), "M");
	assert_string_equal(obs_hotkey_get_description(owned.keys[1]), "U");
	assert_null(obs_hotkey_get_description(owned.keys[2]));
	assert_null(obs_hotkey_get_description(owned.keys[3]));
	assert_string_equal(obs_hotkey_get_description(owned.keys[4]), "PM");
	assert_string_equal(obs_hotkey_get_description(owned.keys[5]), "PT");
	obs_source_release(source);
}

static void video_input_registers_nothing(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create(VIDEO_ID, "video input", NULL, NULL);
	expect_none(source);
	obs_source_remove(source);
	obs_source_release(source);
}

/* A filter is always private, so it never gets here; it has none either. */
static void audio_filter_registers_nothing(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create(FILTER_ID, "audio filter", NULL, NULL);
	expect_none(source);
	obs_source_release(source);
}

static void private_audio_input_registers_nothing(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create_private(AUDIO_ID, "private audio input", NULL);
	expect_none(source);
	obs_source_release(source);
}

/* An unknown type ID still creates a source (with no flags): none. */
static void unknown_type_registers_nothing(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create("test_source_audio_hotkeys_missing", "missing", NULL, NULL);
	expect_none(source);
	obs_source_remove(source);
	obs_source_release(source);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(audio_input_registers_four, setup, teardown),
		cmocka_unit_test_setup_teardown(null_descriptions_pass_through, setup, teardown),
		cmocka_unit_test_setup_teardown(video_input_registers_nothing, setup, teardown),
		cmocka_unit_test_setup_teardown(audio_filter_registers_nothing, setup, teardown),
		cmocka_unit_test_setup_teardown(private_audio_input_registers_nothing, setup, teardown),
		cmocka_unit_test_setup_teardown(unknown_type_registers_nothing, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
