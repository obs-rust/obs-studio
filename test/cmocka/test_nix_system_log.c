#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/sysinfo.h>
#include <sys/utsname.h>

#include <obs.h>
#include <obs-nix-platform.h>
#include <util/base.h>
#include <util/platform.h>

/* Characterization of the hardware half of the Linux startup log through the
 * real libobs: log_system_info(), which obs_startup() runs, over this
 * machine's own /proc/cpuinfo, sysinfo() and uname(). test_nix_startup_log
 * covers the distribution, desktop and session lines.
 *
 * - the processor lines, against a separate reading of /proc/cpuinfo;
 * - the core count, memory and kernel lines;
 * - the order of the lines;
 * - no X11 server line when the platform is Wayland.
 *
 * Wayland without a display selects the headless hotkey platform, so this
 * needs no display server. */

#define MAX_LINES 512
#define LINE_SIZE 1024

static char lines[MAX_LINES][LINE_SIZE];
static int levels[MAX_LINES];
static size_t line_count;

static void capture(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (line_count < MAX_LINES) {
		vsnprintf(lines[line_count], LINE_SIZE, format, args);
		levels[line_count] = level;
		line_count++;
	}
}

static bool starts_with(const char *line, const char *prefix)
{
	return strncmp(line, prefix, strlen(prefix)) == 0;
}

/* The index of the one line that starts with prefix; fails on none or two. */
static size_t only_line(const char *prefix)
{
	size_t found = MAX_LINES;
	for (size_t i = 0; i < line_count; i++) {
		if (starts_with(lines[i], prefix)) {
			assert_int_equal(found, MAX_LINES);
			found = i;
		}
	}
	assert_int_not_equal(found, MAX_LINES);
	assert_int_equal(levels[found], LOG_INFO);
	return found;
}

static int setup(void **state)
{
	(void)state;
	obs_set_nix_platform(OBS_NIX_PLATFORM_WAYLAND);
	obs_set_nix_platform_display(NULL);
	base_set_log_handler(capture, NULL);
	if (obs_startup("en-US", NULL, NULL))
		obs_shutdown();
	base_set_log_handler(NULL, NULL);
	return 0;
}

/* The value of a cpuinfo line without the padding around it, in place. */
static char *cpuinfo_value(char *line)
{
	char *value = strchr(line, ':');
	assert_non_null(value);
	value += 1 + strspn(value + 1, " \t\r\n");
	size_t len = strlen(value);
	while (len && strchr(" \t\r\n", value[len - 1]))
		value[--len] = '\0';
	return value;
}

/* One "CPU Name" and one "CPU Speed" line per run of blocks with the same
 * physical id, in file order; none for a machine without physical ids
 * (arm64: characterized, not endorsed). The speed changes between two reads,
 * so only its form is checked. */
static void processor_lines(void **state)
{
	(void)state;
	FILE *fp = fopen("/proc/cpuinfo", "r");
	assert_non_null(fp);

	char *line = NULL;
	size_t size = 0;
	char name[LINE_SIZE] = "(null)";
	int id = -1;
	int last_id = -1;
	size_t next = 0;
	while (getline(&line, &size, fp) != -1) {
		if (starts_with(line, "model name"))
			snprintf(name, sizeof(name), "%s", cpuinfo_value(line));
		else if (starts_with(line, "physical id"))
			id = (int)strtol(cpuinfo_value(line), NULL, 10);

		if (line[0] != '\n' || id == last_id)
			continue;
		last_id = id;

		char expected[LINE_SIZE + 16];
		snprintf(expected, sizeof(expected), "CPU Name: %s", name);
		while (next < line_count && !starts_with(lines[next], "CPU Name: "))
			next++;
		assert_true(next + 1 < line_count);
		assert_string_equal(lines[next], expected);
		next++;

		size_t len = strlen(lines[next]);
		assert_true(starts_with(lines[next], "CPU Speed: "));
		assert_true(len > 3);
		assert_string_equal(lines[next] + len - 3, "MHz");
		next++;
	}
	free(line);
	fclose(fp);

	for (; next < line_count; next++)
		assert_false(starts_with(lines[next], "CPU Name: "));
}

static void core_count_line(void **state)
{
	(void)state;
	char expected[LINE_SIZE];
	snprintf(expected, sizeof(expected), "Physical Cores: %d, Logical Cores: %d", os_get_physical_cores(),
		 os_get_logical_cores());
	assert_string_equal(lines[only_line("Physical Cores:")], expected);
}

static void memory_line(void **state)
{
	(void)state;
	struct sysinfo info;
	assert_int_equal(sysinfo(&info), 0);

	const char *line = lines[only_line("Physical Memory:")];
	uint64_t total = 0;
	uint64_t available = 0;
	int end = 0;
	assert_int_equal(sscanf(line, "Physical Memory: %" SCNu64 "MB Total, %" SCNu64 "MB Free%n", &total, &available,
				&end),
			 2);
	assert_int_equal(end, strlen(line));
	assert_int_equal(total, (uint64_t)info.totalram * info.mem_unit / 1024 / 1024);
	assert_true(available <= total);
}

static void kernel_line(void **state)
{
	(void)state;
	struct utsname info;
	assert_int_equal(uname(&info), 0);

	char expected[LINE_SIZE];
	snprintf(expected, sizeof(expected), "Kernel Version: %s %s", info.sysname, info.release);
	assert_string_equal(lines[only_line("Kernel Version:")], expected);
}

static void line_order(void **state)
{
	(void)state;
	size_t cores = only_line("Physical Cores:");
	assert_int_equal(only_line("Physical Memory:"), cores + 1);
	assert_int_equal(only_line("Kernel Version:"), cores + 2);
	assert_true(starts_with(lines[cores + 3], "Distribution:") || starts_with(lines[cores + 3], "Flatpak Branch:"));

	for (size_t i = cores; i < line_count; i++) {
		assert_false(starts_with(lines[i], "CPU Name:"));
		assert_false(starts_with(lines[i], "CPU Speed:"));
	}
}

static void no_x11_line_on_wayland(void **state)
{
	(void)state;
	for (size_t i = 0; i < line_count; i++)
		assert_false(starts_with(lines[i], "Window System:") ||
			     starts_with(lines[i], "Unable to open X display"));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(processor_lines), cmocka_unit_test(core_count_line),
		cmocka_unit_test(memory_line),     cmocka_unit_test(kernel_line),
		cmocka_unit_test(line_order),      cmocka_unit_test(no_x11_line_on_wayland),
	};
	return cmocka_run_group_tests(tests, setup, NULL);
}
