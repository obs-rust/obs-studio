// The C++ headers go first: cmocka.h defines macros (fail, ...) that clash
// with libstdc++.
#include "monitoring-device-watch.hpp"

#include <atomic>
#include <thread>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
// The Windows cmocka.h has no extern "C" guard of its own.
extern "C" {
#include <cmocka.h>
}

/* obs-rust/obs-studio#8000: when the chosen monitoring device comes back, its
 * monitors are reset at once instead of at the end of their wait. Windows
 * reports device changes on a thread of its own; the check runs on the UI
 * thread, which owns the setting. */

static void the_monitoring_device_that_comes_back_asks_for_a_reset(void **)
{
	MonitoringDeviceWatch watch;

	assert_true(watch.DeviceActive("headphones"));
	assert_true(watch.TakeMatch("headphones"));
	/* Handled: nothing is left for a second check. */
	assert_false(watch.TakeMatch("headphones"));
}

static void another_device_changes_nothing(void **)
{
	MonitoringDeviceWatch watch;

	assert_true(watch.DeviceActive("microphone"));
	assert_false(watch.TakeMatch("headphones"));

	assert_true(watch.DeviceActive("speakers"));
	assert_false(watch.TakeMatch("default"));

	assert_true(watch.DeviceActive("speakers"));
	assert_false(watch.TakeMatch(NULL));
}

static void only_one_check_is_queued_at_a_time(void **)
{
	MonitoringDeviceWatch watch;

	/* A dock brings several devices back at once. */
	assert_true(watch.DeviceActive("microphone"));
	assert_false(watch.DeviceActive("headphones"));
	assert_false(watch.DeviceActive("speakers"));

	/* The one check still sees the device in the middle. */
	assert_true(watch.TakeMatch("headphones"));

	/* It has run, so the next change queues another. */
	assert_true(watch.DeviceActive("speakers"));
}

/* The plugin's queued check: counts a reset when the watch asks for one. */
static void run_check(MonitoringDeviceWatch &watch, int &resets)
{
	if (watch.TakeMatch("headphones")) {
		resets++;
	}
}

static void another_change_does_not_hide_the_monitoring_device(void **)
{
	MonitoringDeviceWatch watch;
	int checks = 0;
	int resets = 0;

	checks += watch.DeviceActive("headphones");
	checks += watch.DeviceActive("microphone");
	assert_true(checks == 1);

	run_check(watch, resets);
	assert_true(resets == 1);

	/* Nothing is left over for a later check. */
	run_check(watch, resets);
	assert_true(resets == 1);
}

static void a_change_during_the_check_queues_the_next_one(void **)
{
	MonitoringDeviceWatch watch;
	int resets = 0;

	assert_true(watch.DeviceActive("microphone"));

	/* The check has taken its devices and has not returned yet. */
	const bool reset = watch.TakeMatch("headphones");
	const bool queued = watch.DeviceActive("headphones");
	assert_false(reset);
	assert_true(queued);

	run_check(watch, resets);
	assert_true(resets == 1);
}

static void every_queued_check_finds_its_device(void **)
{
	MonitoringDeviceWatch watch;
	std::atomic<int> queued{0};
	std::atomic<bool> done{false};

	/* Windows reports while the UI thread checks. */
	std::thread windows([&] {
		for (int i = 0; i < 20000; i++) {
			if (watch.DeviceActive("headphones")) {
				queued++;
			}
		}
		done = true;
	});

	int checks = 0;
	int resets = 0;
	while (!done || checks < queued) {
		if (checks < queued) {
			checks++;
			run_check(watch, resets);
		} else {
			std::this_thread::yield();
		}
	}
	windows.join();

	assert_true(checks > 0);
	assert_true(resets == checks);
	/* The last change was not left without a check. */
	assert_false(watch.TakeMatch("headphones"));
}

static void a_check_left_over_after_the_unload_does_nothing(void **)
{
	MonitoringDeviceWatch watch;

	assert_true(watch.DeviceActive("headphones"));
	watch.Stop();
	assert_false(watch.TakeMatch("headphones"));

	assert_false(watch.DeviceActive("headphones"));
	assert_false(watch.TakeMatch("headphones"));
}

/* obs-rust/obs-studio#8014: changing the default playback device must not read
 * the monitoring device choice on the Windows thread, where a simultaneous
 * choice change on the UI thread can free it. The Windows thread only notes
 * the change; the queued check reads the choice on the UI thread. */

static void a_default_render_device_change_asks_for_a_reset(void **)
{
	MonitoringDefaultDeviceWatch watch;

	assert_true(watch.DefaultDeviceChanged(true));
	assert_true(watch.TakeDefault("default"));
	/* Handled: nothing is left for a second check. */
	assert_false(watch.TakeDefault("default"));
}

static void a_capture_device_change_does_nothing(void **)
{
	MonitoringDefaultDeviceWatch watch;

	/* A recording input (eCapture) becoming the default is not the
	 * endpoint monitoring plays to. */
	assert_false(watch.DefaultDeviceChanged(false));
	assert_false(watch.TakeDefault("default"));

	/* A playback change still queues a check. */
	assert_true(watch.DefaultDeviceChanged(true));
	assert_true(watch.TakeDefault("default"));
}

static void an_explicit_endpoint_does_not_follow_the_default_device(void **)
{
	MonitoringDefaultDeviceWatch watch;

	/* An explicit endpoint is selected when the default device changes.
	 * The Windows thread still queues: it does not read the selection. */
	assert_true(watch.DefaultDeviceChanged(true));
	assert_false(watch.TakeDefault("headphones"));

	/* The check consumed the change; picking "default" later does not
	 * replay it. */
	assert_false(watch.TakeDefault("default"));

	/* A new change with "default" selected asks for a reset. */
	assert_true(watch.DefaultDeviceChanged(true));
	assert_true(watch.TakeDefault("default"));
}

static void the_queued_check_reads_the_selection_when_it_runs(void **)
{
	MonitoringDefaultDeviceWatch watch;
	std::string selected = "default";

	assert_true(watch.DefaultDeviceChanged(true));
	/* The user picks an explicit endpoint before the UI task runs. */
	selected = "headphones";
	assert_false(watch.TakeDefault(selected.c_str()));

	assert_true(watch.DefaultDeviceChanged(true));
	/* The user picks the default device before the UI task runs. */
	selected = "default";
	assert_true(watch.TakeDefault(selected.c_str()));
}

static void only_one_default_device_check_is_queued_at_a_time(void **)
{
	MonitoringDefaultDeviceWatch watch;

	/* Both an output and an input default can change together. */
	assert_true(watch.DefaultDeviceChanged(true));
	assert_false(watch.DefaultDeviceChanged(true));
	assert_false(watch.DefaultDeviceChanged(false));

	/* The one check sees the change. */
	assert_true(watch.TakeDefault("default"));

	/* It has run, so the next change queues another. */
	assert_true(watch.DefaultDeviceChanged(true));
}

static void a_null_or_empty_selection_is_not_the_default_device(void **)
{
	MonitoringDefaultDeviceWatch watch;

	assert_true(watch.DefaultDeviceChanged(true));
	assert_false(watch.TakeDefault(NULL));

	assert_true(watch.DefaultDeviceChanged(true));
	assert_false(watch.TakeDefault(""));

	/* A real selection still asks for a reset. */
	assert_true(watch.DefaultDeviceChanged(true));
	assert_true(watch.TakeDefault("default"));
}

static void a_default_check_left_over_after_the_unload_does_nothing(void **)
{
	MonitoringDefaultDeviceWatch watch;

	watch.Start();
	assert_true(watch.DefaultDeviceChanged(true));
	watch.Stop();
	assert_false(watch.TakeDefault("default"));

	assert_false(watch.DefaultDeviceChanged(true));
	assert_false(watch.TakeDefault("default"));

	/* Loading again does not revive the change from before the unload. */
	watch.Start();
	assert_false(watch.TakeDefault("default"));
	assert_true(watch.DefaultDeviceChanged(true));
	assert_true(watch.TakeDefault("default"));
}

static void every_queued_default_device_check_finds_the_default_device(void **)
{
	MonitoringDefaultDeviceWatch watch;
	std::atomic<int> queued{0};
	std::atomic<bool> done{false};

	/* Windows reports while the UI thread checks. */
	std::thread windows([&] {
		for (int i = 0; i < 20000; i++) {
			if (watch.DefaultDeviceChanged(true)) {
				queued++;
			}
		}
		done = true;
	});

	int checks = 0;
	int resets = 0;
	while (!done || checks < queued) {
		if (checks < queued) {
			checks++;
			if (watch.TakeDefault("default")) {
				resets++;
			}
		} else {
			std::this_thread::yield();
		}
	}
	windows.join();

	assert_true(checks > 0);
	assert_true(resets == checks);
	/* The last change was not left without a check. */
	assert_false(watch.TakeDefault("default"));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(the_monitoring_device_that_comes_back_asks_for_a_reset),
		cmocka_unit_test(another_device_changes_nothing),
		cmocka_unit_test(only_one_check_is_queued_at_a_time),
		cmocka_unit_test(another_change_does_not_hide_the_monitoring_device),
		cmocka_unit_test(a_change_during_the_check_queues_the_next_one),
		cmocka_unit_test(every_queued_check_finds_its_device),
		cmocka_unit_test(a_check_left_over_after_the_unload_does_nothing),
		cmocka_unit_test(a_default_render_device_change_asks_for_a_reset),
		cmocka_unit_test(a_capture_device_change_does_nothing),
		cmocka_unit_test(an_explicit_endpoint_does_not_follow_the_default_device),
		cmocka_unit_test(the_queued_check_reads_the_selection_when_it_runs),
		cmocka_unit_test(only_one_default_device_check_is_queued_at_a_time),
		cmocka_unit_test(a_null_or_empty_selection_is_not_the_default_device),
		cmocka_unit_test(a_default_check_left_over_after_the_unload_does_nothing),
		cmocka_unit_test(every_queued_default_device_check_finds_the_default_device),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
