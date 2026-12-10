#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>
#include <cmocka.h>

#include "plugins/linux-pipewire/pipewire-audio-nodes.h"

static void test_direction_matching(void **state)
{
	(void)state;

	/* Capture accepts Audio/Source and Audio/Duplex, rejects Audio/Sink and Video/Source. */
	assert_true(pw_audio_node_matches_direction("Audio/Source", false));
	assert_true(pw_audio_node_matches_direction("Audio/Duplex", false));
	assert_true(pw_audio_node_matches_direction("Audio/Source/Virtual", false));
	assert_false(pw_audio_node_matches_direction("Audio/Sink", false));
	assert_false(pw_audio_node_matches_direction("Video/Source", false));
	assert_false(pw_audio_node_matches_direction(NULL, false));

	/* Output accepts Audio/Sink and Audio/Duplex, rejects Audio/Source. */
	assert_true(pw_audio_node_matches_direction("Audio/Sink", true));
	assert_true(pw_audio_node_matches_direction("Audio/Duplex", true));
	assert_true(pw_audio_node_matches_direction("Audio/Sink/Virtual", true));
	assert_false(pw_audio_node_matches_direction("Audio/Source", true));
	assert_false(pw_audio_node_matches_direction(NULL, true));
}

static void test_label_fallback_and_dedup_list(void **state)
{
	(void)state;

	assert_string_equal(pw_audio_node_pick_label("Scarlett 2i2", "2i2", "alsa_input.usb"), "Scarlett 2i2");
	assert_string_equal(pw_audio_node_pick_label("", "2i2", "alsa_input.usb"), "2i2");
	assert_string_equal(pw_audio_node_pick_label(NULL, NULL, "alsa_input.usb"), "alsa_input.usb");

	struct pw_audio_node_list list;
	pw_audio_node_list_init(&list);

	/* Default entry is always first; duplicates by node.name are ignored. */
	assert_int_equal(list.count, 1);
	assert_string_equal(list.items[0].id, "default");
	assert_string_equal(list.items[0].label, "Default");

	assert_true(pw_audio_node_list_add(&list, "alsa_input.usb", "Scarlett 2i2", "2i2", "Audio/Source", false));
	assert_false(pw_audio_node_list_add(&list, "alsa_input.usb", "Scarlett 2i2", "2i2", "Audio/Source", false));
	assert_false(pw_audio_node_list_add(&list, "alsa_output.usb", "Speakers", "spk", "Audio/Sink", false));
	assert_true(pw_audio_node_list_add(&list, "pw_duplex.1", NULL, "Duplex Interface", "Audio/Duplex", false));

	assert_int_equal(list.count, 3);
	assert_string_equal(list.items[1].id, "alsa_input.usb");
	assert_string_equal(list.items[1].label, "Scarlett 2i2");
	assert_string_equal(list.items[2].id, "pw_duplex.1");
	assert_string_equal(list.items[2].label, "Duplex Interface");

	pw_audio_node_list_free(&list);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_direction_matching),
		cmocka_unit_test(test_label_fallback_and_dedup_list),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
