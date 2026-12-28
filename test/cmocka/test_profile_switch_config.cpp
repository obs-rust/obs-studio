/* obs_frontend_get_profile_config() hands a plugin the bare config of the
 * current profile. OBSBasic::ActivateProfile() freed that config when it made
 * another profile current, while a request thread of obs-websocket
 * (SetVideoSettings, SetProfileParameter) could still write to it: a crash or
 * a hang on the freed mutex (#7901).
 *
 * The cases replace the current config through ReplacedConfigs
 * (frontend/utility/ReplacedConfigs.hpp), as ActivateProfile() does:
 * - a request that got the config before the switch can still use it;
 * - the newest ReplacedConfigs::limit replaced configs stay valid, and older
 *   ones are freed, so switching profiles for weeks does not add up;
 * - all are freed, once each, with the owner.
 *
 * config_close() is counted instead of touching freed memory, so a config
 * that is freed too early fails the test and is not undefined behaviour. */

#include <util/config-file.h>

#include <algorithm>
#include <condition_variable>
#include <memory>
#include <mutex>
#include <thread>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

/* Every config that was closed, in order. Written only while no other thread
 * of the test reads it. */
static std::vector<config_t *> closed;

static void record_close(config_t *config)
{
	if (config) {
		closed.push_back(config);
	}
}

/* ConfigFile (util.hpp) closes through record_close(). The memory is freed
 * in teardown, so no address is used twice within a case. */
#define config_close record_close
#include "ReplacedConfigs.hpp"
#undef config_close

static bool is_closed(config_t *config)
{
	return std::find(closed.begin(), closed.end(), config) != closed.end();
}

static ConfigFile open_profile(uint64_t width)
{
	ConfigFile config;
	assert_int_equal(config.OpenString(""), CONFIG_SUCCESS);
	config_set_uint(config, "Video", "BaseCX", width);
	return config;
}

static int teardown(void **state)
{
	(void)state;
	for (config_t *config : closed) {
		config_close(config);
	}
	closed.clear();
	return 0;
}

/* SetVideoSettings has the config, the profile switches, the request writes. */
static void test_request_in_flight_during_switch(void **state)
{
	(void)state;
	{
		ReplacedConfigs replaced;
		ConfigFile current = open_profile(1280);

		std::mutex mutex;
		std::condition_variable changed;
		bool has_config = false;
		bool switched = false;
		bool was_freed = true;
		uint64_t width = 0;

		std::thread request([&]() {
			config_t *config = current;
			std::unique_lock<std::mutex> lock(mutex);
			has_config = true;
			changed.notify_all();
			changed.wait(lock, [&]() { return switched; });

			was_freed = is_closed(config);
			if (!was_freed) {
				config_set_uint(config, "Video", "BaseCX", 1920);
				width = config_get_uint(config, "Video", "BaseCX");
			}
		});

		{
			std::unique_lock<std::mutex> lock(mutex);
			changed.wait(lock, [&]() { return has_config; });
			replaced.Replace(current, open_profile(640));
			switched = true;
			changed.notify_all();
		}
		request.join();

		assert_false(was_freed);
		assert_int_equal(width, 1920);
		/* the late write went to the old profile, not to the new one */
		assert_int_equal(config_get_uint(current, "Video", "BaseCX"), 640);
	}
	assert_int_equal(closed.size(), 2);
}

/* More switches than the limit: only the oldest configs are freed. */
static void test_newest_replaced_configs_stay(void **state)
{
	(void)state;
	constexpr size_t extra = 3;
	std::vector<config_t *> opened;
	{
		ReplacedConfigs replaced;
		ConfigFile current = open_profile(0);
		opened.push_back(current);

		for (size_t i = 1; i <= ReplacedConfigs::limit + extra; i++) {
			replaced.Replace(current, open_profile(i));
			opened.push_back(current);

			const size_t freed = i > ReplacedConfigs::limit ? i - ReplacedConfigs::limit : 0;
			assert_int_equal(closed.size(), freed);
			assert_true(std::equal(closed.begin(), closed.end(), opened.begin()));
		}
		for (size_t i = extra; i < opened.size(); i++) {
			assert_int_equal(config_get_uint(opened[i], "Video", "BaseCX"), i);
		}
	}

	std::sort(opened.begin(), opened.end());
	std::vector<config_t *> all = closed;
	std::sort(all.begin(), all.end());
	assert_true(all == opened);
}

/* The first profile at startup replaces nothing, so it takes no place. */
static void test_first_profile_replaces_nothing(void **state)
{
	(void)state;
	ReplacedConfigs replaced;
	ConfigFile current;

	replaced.Replace(current, open_profile(1));
	config_t *first = current;
	assert_non_null(first);

	for (size_t i = 0; i < ReplacedConfigs::limit; i++) {
		replaced.Replace(current, open_profile(2));
	}
	assert_false(is_closed(first));
	assert_int_equal(closed.size(), 0);
}

/* The main window hands over its config on quit; it counts like a replaced
 * one, and lives as long as the owner (#7879). */
static void test_config_of_closed_window_stays(void **state)
{
	(void)state;
	auto replaced = std::make_unique<ReplacedConfigs>();
	config_t *last;
	{
		ConfigFile current = open_profile(1);
		for (size_t i = 0; i < ReplacedConfigs::limit; i++) {
			replaced->Replace(current, open_profile(2));
		}
		last = current;
		replaced->Keep(std::move(current));
	}
	assert_false(is_closed(last));
	assert_int_equal(closed.size(), 1);

	replaced.reset();
	assert_true(is_closed(last));
	assert_int_equal(closed.size(), ReplacedConfigs::limit + 1);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_teardown(test_request_in_flight_during_switch, teardown),
		cmocka_unit_test_teardown(test_newest_replaced_configs_stay, teardown),
		cmocka_unit_test_teardown(test_first_profile_replaces_nothing, teardown),
		cmocka_unit_test_teardown(test_config_of_closed_window_stays, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
