#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/windows/win-version.h>

/* Characterize log_system_info() through the real obs_startup(). CPU registry
 * strings and installed security products vary, so anchor the checks at the
 * core count. The amount of free memory can change between two readings. */
#define MAX_LINES 64
#define LINE_SIZE 512

static char lines[MAX_LINES][LINE_SIZE];
static int levels[MAX_LINES];
static size_t count;

static void capture(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (count < MAX_LINES) {
		vsnprintf(lines[count], LINE_SIZE, format, args);
		levels[count++] = level;
	}
}

static const char *line_at(size_t index, int level)
{
	assert_true(index < count);
	assert_int_equal(levels[index], level);
	return lines[index];
}

static void startup_log(void **state)
{
	(void)state;
	base_set_log_handler(capture, NULL);
	bool started = obs_startup("en-US", NULL, NULL);
	base_set_log_handler(NULL, NULL);
	if (started)
		obs_shutdown();

	char expected[LINE_SIZE];
	snprintf(expected, sizeof(expected), "Physical Cores: %d, Logical Cores: %d", os_get_physical_cores(),
		 os_get_logical_cores());
	size_t i = 0;
	while (i < count && strcmp(lines[i], expected) != 0)
		i++;
	assert_string_equal(line_at(i++, LOG_INFO), expected);

	unsigned long total = (unsigned long)(os_get_sys_total_size() / 1048576);
	snprintf(expected, sizeof(expected), "Physical Memory: %luMB Total, ", total);
	const char *memory = line_at(i++, LOG_INFO);
	assert_true(strncmp(memory, expected, strlen(expected)) == 0);
	const char *available = memory + strlen(expected);
	char *end;
	unsigned long free_mb = strtoul(available, &end, 10);
	assert_true(end != available && free_mb <= total);
	assert_string_equal(end, sizeof(void *) == 8 ? "MB Free"
						     : "MB Free (NOTE: 32bit programs cannot use more than 3gb)");

	struct win_version_info ver;
	get_win_ver(&ver);
	snprintf(expected, sizeof(expected), "Windows Version: %d.%d Build %d (release: ", ver.major, ver.minor,
		 ver.build);
	const char *version = line_at(i++, LOG_INFO);
	assert_true(strncmp(version, expected, strlen(expected)) == 0);
	snprintf(expected, sizeof(expected), "; revision: %d; %s%s-bit)", ver.revis, is_arm64_windows() ? "ARM " : "",
		 is_64_bit_windows() ? "64" : "32");
	const char *revision = strstr(version, "; revision:");
	assert_non_null(revision);
	assert_string_equal(revision, expected);

	if (os_get_emulation_status())
		assert_string_equal(line_at(i++, LOG_WARNING), "Windows ARM64: Running with x64 emulation");
	const char *admin = line_at(i++, LOG_INFO);
	assert_true(strcmp(admin, "Running as administrator: true") == 0 ||
		    strcmp(admin, "Running as administrator: false") == 0);

	const char *heading = "Windows 10/11 Gaming Features:";
	if (ver.major < 10) {
		for (; i < count; i++)
			assert_string_not_equal(lines[i], heading);
		return;
	}
	assert_string_equal(line_at(i++, LOG_INFO), heading);

	/* Missing values are skipped, except Game Mode on newer builds. */
	static const char *const labels[] = {"\tGame Bar: ", "\tGame DVR Allowed: ", "\tGame DVR: ",
					     "\tGame DVR Background Recording: ", "\tGame Mode: "};
	for (size_t j = 0; j < 5; j++) {
		size_t len = strlen(labels[j]);
		if (i >= count || strncmp(lines[i], labels[j], len) != 0) {
			assert_false(j == 4 && ver.build >= 19042);
			continue;
		}
		const char *value = line_at(i++, LOG_INFO) + len;
		if (j == 1)
			assert_true(strcmp(value, "Yes") == 0 || strcmp(value, "No") == 0);
		else
			assert_true(
				strcmp(value, "On") == 0 || strcmp(value, "Off") == 0 ||
				(j == 4 && ver.build >= 19042 && strcmp(value, "Probably On (no reg key set)") == 0));
	}
	if (i < count)
		assert_true(strncmp(lines[i], "\tGame ", 6) != 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {cmocka_unit_test(startup_log)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
