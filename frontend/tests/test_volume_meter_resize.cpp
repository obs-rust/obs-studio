/* Qt offscreen test of the real VolumeMeter (#7593): a meter shows its bars
 * and one dB scale for its current size, also when its source never made a
 * sound. The checks read the pixels of the window, not a new render, because
 * the meter is an opaque widget and old pixels stay where it does not paint. */

#include "frontend/components/VolumeMeter.cpp.hpp"

#include <QElapsedTimer>
#include <QScreen>
#include <QWindow>

#include <algorithm>
#include <cstdio>
#include <limits>
#include <string>
#include <vector>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

static OBSApp *testApp;

OBSApp *App()
{
	return testApp;
}

/* What libobs says about the meter's source. 0 channels: no audio yet. */
static int volmeterChannels;
static uint64_t testClock = 1000000000;
static speaker_layout outputSpeakers = SPEAKERS_STEREO;

extern "C" {
obs_volmeter_t *obs_volmeter_create(enum obs_fader_type)
{
	return nullptr;
}
void obs_volmeter_destroy(obs_volmeter_t *) {}
bool obs_volmeter_attach_source(obs_volmeter_t *, obs_source_t *)
{
	return true;
}
void obs_volmeter_detach_source(obs_volmeter_t *) {}
void obs_volmeter_set_peak_meter_type(obs_volmeter_t *, enum obs_peak_meter_type) {}
int obs_volmeter_get_nr_channels(obs_volmeter_t *)
{
	return volmeterChannels;
}
void obs_volmeter_add_callback(obs_volmeter_t *, obs_volmeter_updated_t, void *) {}
void obs_volmeter_remove_callback(obs_volmeter_t *, obs_volmeter_updated_t, void *) {}
audio_t *obs_get_audio(void)
{
	return nullptr;
}
bool obs_get_audio_info(struct obs_audio_info *oai)
{
	oai->samples_per_sec = 48000;
	oai->speakers = outputSpeakers;
	return true;
}
size_t audio_output_get_channels(const audio_t *)
{
	return 2;
}
bool config_get_bool(config_t *, const char *, const char *)
{
	return false;
}
int64_t config_get_int(config_t *, const char *, const char *)
{
	return 0;
}
uint64_t os_gettime_ns(void)
{
	return testClock += 1000000;
}
signal_handler_t *obs_source_get_signal_handler(const obs_source_t *)
{
	return nullptr;
}
void signal_handler_connect_ref(signal_handler_t *, const char *, signal_callback_t, void *) {}
void signal_handler_disconnect(signal_handler_t *, const char *, signal_callback_t, void *) {}
obs_weak_source_t *obs_source_get_weak_source(obs_source_t *)
{
	return nullptr;
}
void obs_weak_source_addref(obs_weak_source_t *) {}
void obs_weak_source_release(obs_weak_source_t *) {}
}

static const QColor TICK(1, 2, 3);
static const QColor NOMINAL(10, 200, 30);
static const QColor MUTED(90, 90, 90);

/* Runs the event loop until `done` is true. False after two seconds. */
template<typename Done> static bool waitUntil(Done done)
{
	QElapsedTimer timer;
	timer.start();
	while (!done()) {
		if (timer.elapsed() > 2000) {
			return false;
		}
		QApplication::processEvents(QEventLoop::AllEvents, 10);
	}
	return true;
}

struct Host {
	QWidget window;
	VolumeMeter meter{&window};
	bool vertical;

	Host(bool vertical_, QSize size) : vertical(vertical_)
	{
		meter.setMajorTickColor(TICK);
		meter.setBackgroundNominalColor(NOMINAL);
		meter.setVertical(vertical);
		// As VolumeControl does when it has read the style.
		meter.refreshColors();
		Resize(size);
		window.show();
		check(waitUntil([&]() { return window.windowHandle()->isExposed(); }), "the window is shown");
	}

	void Resize(QSize size)
	{
		window.resize(size);
		meter.resize(size);
	}

	/* The pixels that are in the window now. */
	QImage Screen() { return window.screen()->grabWindow(window.winId()).toImage(); }

	/* What is wrong in the window. Empty: the meter shows bars of `channels`
	 * channels in the `bar` color, and its scale has the ticks of its current
	 * size, and no others. */
	std::string Wrong(int channels, const QColor &bar)
	{
		const QImage image = Screen();
		if (image.size() != window.size()) {
			return "the screen shot does not have the size of the window";
		}
		const int thickness = channels > 2 ? 3 : 6;
		const int scaleStart = channels * (thickness + 1) - 1;
		const int length = vertical ? image.height() : image.width();
		auto pixel = [&](int across, int along) {
			return vertical ? image.pixelColor(across, along) : image.pixelColor(along, across);
		};

		std::vector<int> ticks;
		for (int i = 0; i < length; i++) {
			if (pixel(scaleStart, i) == TICK) {
				ticks.push_back(i);
			}
		}
		const qreal step = (length - 6) / -60.0;
		std::vector<int> want;
		for (int db = 0; db >= -60; db -= 6) {
			want.push_back(vertical ? int(db * step) : int(6 + (length - 6) - (db * step) - 1));
		}
		std::sort(want.begin(), want.end());
		if (ticks != want) {
			return std::to_string(ticks.size()) + " ticks, or ticks at the wrong places, instead of " +
			       std::to_string(want.size());
		}
		// Near the quiet end of each channel's bar.
		const int quiet = vertical ? length - 15 : 15;
		for (int channel = 0; channel < channels; channel++) {
			if (pixel(channel * (thickness + 1) + 1, quiet) != bar) {
				return "channel " + std::to_string(channel) + " has no bar in the right color";
			}
		}
		return {};
	}

	void Check(int channels, const QColor &bar, const char *what)
	{
		std::string wrong;
		if (!waitUntil([&]() { return (wrong = Wrong(channels, bar)).empty(); })) {
			std::fprintf(stderr, "FAIL: %s: %s\n", what, wrong.c_str());
			failures++;
		}
	}

	void Levels(float level)
	{
		float levels[MAX_AUDIO_CHANNELS];
		std::fill(std::begin(levels), std::end(levels), level);
		meter.setLevels(levels, levels, levels);
	}
};

static void test_a_silent_meter_has_bars_and_a_scale()
{
	Host vertical(true, {40, 200});
	vertical.Check(2, NOMINAL, "silent vertical meter");
	Host horizontal(false, {300, 40});
	horizontal.Check(2, NOMINAL, "silent horizontal meter");
}

static void test_a_silent_meter_follows_its_size()
{
	Host host(true, {40, 200});
	for (int height : {260, 340, 420, 300, 180}) {
		host.Resize({40, height});
		host.Check(2, NOMINAL, "resized silent meter");
	}
	Host horizontal(false, {300, 40});
	for (int width : {380, 460, 240}) {
		horizontal.Resize({width, 40});
		horizontal.Check(2, NOMINAL, "resized silent horizontal meter");
	}
}

static void test_a_meter_that_had_audio_follows_its_size()
{
	volmeterChannels = 2;
	Host host(true, {40, 200});
	// Levels keep coming, as from a source that plays. The scale is right, and
	// the level covers the background of the bar.
	check(waitUntil([&]() {
		      host.Levels(-30.0f);
		      return host.Wrong(2, NOMINAL).rfind("channel", 0) == 0;
	      }),
	      "the meter shows the audio");
	host.Levels(-std::numeric_limits<float>::infinity());
	// The meter resets its levels after half a second without audio.
	testClock += 1000000000;
	host.meter.update();
	host.Check(2, NOMINAL, "meter that had audio");
	for (int height : {260, 340, 180}) {
		host.Resize({40, height});
		host.Check(2, NOMINAL, "resized meter that had audio");
	}
	volmeterChannels = 0;
}

static void test_a_silent_meter_uses_the_output_channels()
{
	outputSpeakers = SPEAKERS_MONO;
	Host host(true, {40, 200});
	host.Resize({40, 260});
	host.Check(1, NOMINAL, "silent meter with mono output");
	outputSpeakers = SPEAKERS_STEREO;
}

static void test_a_silent_meter_shows_that_it_is_muted()
{
	Host host(true, {40, 200});
	host.meter.setMuted(true);
	host.Check(2, MUTED, "muted silent meter");
	host.meter.setMuted(false);
	host.Check(2, NOMINAL, "silent meter that is not muted any more");
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	OBSApp obsApp;
	testApp = &obsApp;
	test_a_silent_meter_has_bars_and_a_scale();
	test_a_silent_meter_follows_its_size();
	test_a_meter_that_had_audio_follows_its_size();
	test_a_silent_meter_uses_the_output_channels();
	test_a_silent_meter_shows_that_it_is_muted();
	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("OK");
	return 0;
}
