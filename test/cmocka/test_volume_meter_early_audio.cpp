/* Audio that arrives while the first VolumeMeter is still being built (#7392).
 *
 * obs_volmeter_attach_source() lets the audio thread call
 * VolumeMeter::setLevels(), which wakes the repaint timer that all meters
 * share. The first meter created that timer only after it had attached, so a
 * source that delivered audio in between crashed OBS on a null pointer.
 *
 * The test builds the real meter (frontend/components/VolumeMeter.cpp.hpp) on
 * Qt's offscreen platform against a real libobs source, with OBSApp replaced
 * by volume-meter-stubs/. obs_volmeter_attach_source() is wrapped (--wrap,
 * GNU ld): right after the real call the source outputs a tone, as the audio
 * thread of a running source may. The audio runs on the test's own thread, so
 * the order is always the same and cmocka can report a crash.
 *
 * obs_startup() needs a display on Linux (run under xvfb-run); the case skips
 * when it cannot start. */

#include <QApplication>

#include <obs.h>
#include <obs.hpp>

#include "VolumeMeter.hpp"
#include "volume-meter-main.hpp"

#include <vector>

/* cmocka.h last: its fail() and inline macros break C++ standard headers. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

static OBSApp *app;

OBSApp *App()
{
	return app;
}

static void output_tone(obs_source_t *source)
{
	const std::vector<float> samples(480, 0.5f);
	struct obs_source_audio audio = {};
	audio.data[0] = reinterpret_cast<const uint8_t *>(samples.data());
	audio.frames = static_cast<uint32_t>(samples.size());
	audio.speakers = SPEAKERS_MONO;
	audio.format = AUDIO_FORMAT_FLOAT_PLANAR;
	audio.samples_per_sec = 48000;
	audio.timestamp = 1000000000;
	obs_source_output_audio(source, &audio);
}

static int levels_delivered;

static void count_levels(void *, const float[MAX_AUDIO_CHANNELS], const float[MAX_AUDIO_CHANNELS],
			 const float[MAX_AUDIO_CHANNELS])
{
	levels_delivered++;
}

extern "C" {
bool __real_obs_volmeter_attach_source(obs_volmeter_t *volmeter, obs_source_t *source);
EXPORT bool __wrap_obs_volmeter_attach_source(obs_volmeter_t *volmeter, obs_source_t *source);

bool __wrap_obs_volmeter_attach_source(obs_volmeter_t *volmeter, obs_source_t *source)
{
	const bool attached = __real_obs_volmeter_attach_source(volmeter, source);
	obs_volmeter_add_callback(volmeter, count_levels, nullptr);
	output_tone(source);
	obs_volmeter_remove_callback(volmeter, count_levels, nullptr);
	return attached;
}
}

static const char *audio_name(void *)
{
	return "test audio";
}

static void *audio_create(obs_data_t *, obs_source_t *source)
{
	return source;
}

static void audio_destroy(void *) {}

static bool obs_up;

static void the_first_meter_takes_audio_while_it_is_built(void **)
{
	if (!obs_up) {
		skip();
	}
	obs_source_t *source = obs_source_create_private("test_volume_meter_audio", "Mic", nullptr);
	assert_non_null(source);

	VolumeMeter *meter = new VolumeMeter(nullptr, source);
	/* Guard: the tone did reach the meter's callbacks. */
	assert_int_equal(levels_delivered, 1);

	delete meter;
	obs_source_release(source);
	obs_wait_for_destroy_queue();
}

int main(int argc, char *argv[])
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication qt(argc, argv);

	OBSApp obs_app;
	app = &obs_app;

	obs_up = obs_startup("en-US", nullptr, nullptr);
	if (obs_up) {
		struct obs_audio_info audio = {48000, SPEAKERS_STEREO};
		obs_up = obs_reset_audio(&audio);
	}
	if (obs_up) {
		struct obs_source_info info = {};
		info.id = "test_volume_meter_audio";
		info.type = OBS_SOURCE_TYPE_INPUT;
		info.output_flags = OBS_SOURCE_AUDIO;
		info.get_name = audio_name;
		info.create = audio_create;
		info.destroy = audio_destroy;
		obs_register_source(&info);
	} else {
		print_message("libobs failed to start (no display?); skipping\n");
	}

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(the_first_meter_takes_audio_while_it_is_built),
	};
	int failed = cmocka_run_group_tests(tests, nullptr, nullptr);

	if (obs_initialized()) {
		obs_shutdown();
	}
	return failed;
}
