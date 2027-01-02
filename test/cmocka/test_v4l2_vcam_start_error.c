/* linux-v4l2: a Virtual Camera that cannot start says why. virtualcam_start()
 * only returned false, so the frontend showed its generic text about NVENC and
 * AMD encoders.
 *
 * The real v4l2-output.c.h is compiled in. The module list, modprobe, /dev and
 * the output's error are replaced with --wrap, so no kernel module is used. */

/* v4l2-output.c.h needs it (versionsort) before the first system header. */
#define _GNU_SOURCE

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include "plugins/linux-v4l2/v4l2-output.c.h"

static const char *modules;
static int modprobe_status;
static int modprobe_calls;
static char last_error[256];

FILE *__real_fopen(const char *path, const char *mode);
FILE *__wrap_fopen(const char *path, const char *mode);
FILE *__wrap_fopen(const char *path, const char *mode)
{
	if (strcmp(path, "/proc/modules") == 0)
		return fmemopen((void *)modules, strlen(modules), "r");
	return __real_fopen(path, mode);
}

int __wrap_system(const char *command);
int __wrap_system(const char *command)
{
	assert_non_null(strstr(command, "modprobe v4l2loopback"));
	modprobe_calls++;
	return modprobe_status;
}

int __wrap_scandir(const char *dir, struct dirent ***list, int (*filter)(const struct dirent *),
		   int (*compare)(const struct dirent **, const struct dirent **));
int __wrap_scandir(const char *dir, struct dirent ***list, int (*filter)(const struct dirent *),
		   int (*compare)(const struct dirent **, const struct dirent **))
{
	(void)filter;
	(void)compare;
	assert_string_equal(dir, "/dev");
	*list = NULL;
	return 0;
}

void __wrap_obs_output_set_last_error(obs_output_t *output, const char *message);
void __wrap_obs_output_set_last_error(obs_output_t *output, const char *message)
{
	(void)output;
	snprintf(last_error, sizeof(last_error), "%s", message);
}

static const char *translate(const char *key)
{
	static char text[256];
	snprintf(text, sizeof(text), "translated %s", key);
	return text;
}

static void start(const char *loaded_modules, int exit_code)
{
	struct virtualcam_data vcam = {.device = -1};

	modules = loaded_modules;
	modprobe_status = exit_code << 8;
	modprobe_calls = 0;
	last_error[0] = '\0';
	assert_false(virtualcam_info.start(&vcam));
}

static void a_cancelled_password_prompt(void **state)
{
	(void)state;
	start("snd 1 0\n", 126);
	assert_int_equal(modprobe_calls, 1);
	assert_string_equal(last_error, "translated VirtualCam.StartError.Cancelled");
}

static void a_module_that_does_not_load(void **state)
{
	(void)state;
	/* modprobe failed; pkexec did not get the permission. */
	for (int code = 1; code <= 127; code += 126) {
		start("snd 1 0\n", code);
		assert_string_equal(last_error, "translated VirtualCam.StartError.ModuleLoad");
	}
}

static void no_usable_device(void **state)
{
	(void)state;
	start("v4l2loopback 61440 0\n", 0);
	assert_int_equal(modprobe_calls, 0);
	assert_string_equal(last_error, "translated VirtualCam.StartError.NoDevice");
}

/* Every text the output asks for exists. */
static void the_texts_exist(void **state)
{
	(void)state;
	char line[1024];
	int found = 0;
	FILE *locale = __real_fopen(V4L2_LOCALE, "r");
	assert_non_null(locale);
	while (fgets(line, sizeof(line), locale)) {
		found += strncmp(line, "VirtualCam.StartError.Cancelled=", 32) == 0;
		found += strncmp(line, "VirtualCam.StartError.ModuleLoad=", 33) == 0;
		found += strncmp(line, "VirtualCam.StartError.NoDevice=", 31) == 0;
	}
	fclose(locale);
	assert_int_equal(found, 3);
}

int main(void)
{
	virtualcam_text = translate;

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_cancelled_password_prompt),
		cmocka_unit_test(a_module_that_does_not_load),
		cmocka_unit_test(no_usable_device),
		cmocka_unit_test(the_texts_exist),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
