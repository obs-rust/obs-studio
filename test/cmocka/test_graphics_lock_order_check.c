/* The run-time check of the graphics lock order (#7690): plugin code that
 * runs while libobs holds a source's async_mutex or filter_mutex and enters
 * graphics can freeze OBS, because a draw takes both locks inside graphics.
 * The Rust gs_enter_context() logs that once per filter id. With
 * OBS_LOCK_ORDER_FATAL=1 it ends the process instead.
 *
 * The C reference has no check, so it must log nothing. Nothing draws the
 * sources here, so no case can deadlock. Each case runs in a child process:
 * the check remembers what it logged. Needs a display (xvfb-run) and fork().
 */
#define _GNU_SOURCE /* dladdr */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "lock_order_source"
#define FILTER_A "lock_order_filter_a"
#define FILTER_B "lock_order_filter_b"
#define AUDIO_FILTER "lock_order_audio_filter"
#define SIZE_FILTER "lock_order_size_filter"

static volatile long lines;
static volatile long lines_a, lines_b, lines_audio, lines_unnamed;
static volatile long entered;

static void count_lines(int level, const char *format, va_list args, void *param)
{
	char line[4096];
	UNUSED_PARAMETER(param);
	vsnprintf(line, sizeof(line), format, args);
	if (level <= LOG_WARNING)
		fprintf(stderr, "%s\n", line);
	if (!strstr(line, "This can freeze OBS"))
		return;
	os_atomic_inc_long(&lines);
	if (strstr(line, "'" FILTER_A "'"))
		os_atomic_inc_long(&lines_a);
	else if (strstr(line, "'" FILTER_B "'"))
		os_atomic_inc_long(&lines_b);
	else if (strstr(line, "'" AUDIO_FILTER "'"))
		os_atomic_inc_long(&lines_audio);
	else
		os_atomic_inc_long(&lines_unnamed);
}

static void enter_graphics(void)
{
	obs_enter_graphics();
	obs_leave_graphics();
	os_atomic_inc_long(&entered);
}

static const char *get_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "lock order test";
}

static void *create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	return source;
}

static void destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static struct obs_source_frame *filter_video(void *data, struct obs_source_frame *frame)
{
	UNUSED_PARAMETER(data);
	enter_graphics();
	return frame;
}

static struct obs_audio_data *filter_audio(void *data, struct obs_audio_data *audio)
{
	UNUSED_PARAMETER(data);
	enter_graphics();
	return audio;
}

static uint32_t size_in_graphics(void *data)
{
	UNUSED_PARAMETER(data);
	enter_graphics();
	return 16;
}

static uint32_t plain_size(void *data)
{
	UNUSED_PARAMETER(data);
	return 16;
}

static bool on_c_reference(void)
{
	Dl_info info;
	return dladdr((void *)(uintptr_t)obs_startup, &info) && info.dli_fname &&
	       strstr(info.dli_fname, "libobs-c-reference");
}

static bool init_core(void)
{
	base_set_log_handler(count_lines, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		return false;

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 60,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS || !obs_reset_audio(&oai))
		return false;

	struct obs_source_info source = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO | OBS_SOURCE_AUDIO,
		.get_name = get_name,
		.create = create,
		.destroy = destroy,
	};
	obs_register_source(&source);

	struct obs_source_info filter = {
		.id = FILTER_A,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO,
		.get_name = get_name,
		.create = create,
		.destroy = destroy,
		.filter_video = filter_video,
	};
	obs_register_source(&filter);
	filter.id = FILTER_B;
	obs_register_source(&filter);

	filter.id = AUDIO_FILTER;
	filter.output_flags = OBS_SOURCE_AUDIO;
	filter.filter_video = NULL;
	filter.filter_audio = filter_audio;
	obs_register_source(&filter);

	filter.id = SIZE_FILTER;
	filter.output_flags = OBS_SOURCE_VIDEO;
	filter.filter_audio = NULL;
	filter.get_width = size_in_graphics;
	filter.get_height = plain_size;
	obs_register_source(&filter);
	return true;
}

static obs_source_t *source_with(const char *filter_id)
{
	obs_source_t *source = obs_source_create(SOURCE_ID, "source", NULL, NULL);
	obs_source_t *filter = obs_source_create(filter_id, filter_id, NULL, NULL);
	if (!source || !filter)
		_exit(20);
	obs_source_filter_add(source, filter);
	return source;
}

/* The video thread filters each frame at a tick. */
static void push_frames(obs_source_t *source, int count)
{
	static uint8_t pixels[16 * 16 * 4];

	for (int i = 0; i < count; i++) {
		const long before = os_atomic_load_long(&entered);
		struct obs_source_frame frame = {
			.data = {pixels},
			.linesize = {16 * 4},
			.width = 16,
			.height = 16,
			.format = VIDEO_FORMAT_BGRA,
			.timestamp = os_gettime_ns(),
		};
		obs_source_output_video(source, &frame);
		for (int wait = 0; wait < 500 && os_atomic_load_long(&entered) == before; wait++)
			os_sleep_ms(10);
		if (os_atomic_load_long(&entered) == before) {
			fprintf(stderr, "frame %d was not filtered\n", i);
			_exit(21);
		}
	}
}

static int expect_lines(long a, long b, long audio, long unnamed)
{
	if (on_c_reference())
		a = b = audio = unnamed = 0;
	fprintf(stderr, "lines: %ld for a, %ld for b, %ld for audio, %ld without a filter\n", lines_a, lines_b,
		lines_audio, lines_unnamed);
	return lines_a == a && lines_b == b && lines_audio == audio && lines_unnamed == unnamed ? 0 : 1;
}

static int filter_video_is_logged_once_per_id(void)
{
	push_frames(source_with(FILTER_A), 5);
	if (expect_lines(1, 0, 0, 0) != 0)
		return 1;
	push_frames(source_with(FILTER_A), 2);
	push_frames(source_with(FILTER_B), 5);
	return expect_lines(1, 1, 0, 0);
}

static int filter_audio_is_logged_once(void)
{
	obs_source_t *source = source_with(AUDIO_FILTER);
	static float samples[480];
	for (int i = 0; i < 5; i++) {
		struct obs_source_audio audio = {
			.data = {(uint8_t *)samples, (uint8_t *)samples},
			.frames = 480,
			.speakers = SPEAKERS_STEREO,
			.format = AUDIO_FORMAT_FLOAT_PLANAR,
			.samples_per_sec = 48000,
			.timestamp = os_gettime_ns(),
		};
		obs_source_output_audio(source, &audio);
	}
	return entered == 5 ? expect_lines(0, 0, 1, 0) : 22;
}

/* A size query calls the filter without a lock (#7921), so the filter may enter
 * graphics. A warning here means that the call is back under filter_mutex. */
static int filter_size_is_silent(void)
{
	obs_source_t *source = source_with(SIZE_FILTER);
	obs_enter_graphics();
	obs_source_get_width(source);
	obs_leave_graphics();
	obs_source_get_width(source);
	obs_source_get_width(source);
	return entered == 3 ? expect_lines(0, 0, 0, 0) : 22;
}

static void enum_filter(obs_source_t *parent, obs_source_t *filter, void *param)
{
	UNUSED_PARAMETER(parent);
	UNUSED_PARAMETER(filter);
	UNUSED_PARAMETER(param);
	enter_graphics();
}

static int filter_enumeration_is_logged_once(void)
{
	obs_source_t *source = source_with(FILTER_A);
	obs_source_enum_filters(source, enum_filter, NULL);
	obs_source_enum_filters(source, enum_filter, NULL);
	return entered == 2 ? expect_lines(0, 0, 0, 1) : 22;
}

static int graphics_without_a_lock_is_silent(void)
{
	obs_source_t *source = source_with(FILTER_A);
	obs_source_enum_filters(source, enum_filter, NULL);
	const long before = lines;
	enter_graphics();
	return lines == before ? 0 : 1;
}

static int filter_video_is_fatal(void)
{
	push_frames(source_with(FILTER_A), 1);
	return 0;
}

static int run_child(int (*body)(void), const char *fatal)
{
	const char *display = getenv("DISPLAY");
	if (!display || !*display)
		skip();
	fflush(stderr);
	const pid_t pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		signal(SIGABRT, SIG_DFL);
		signal(SIGSEGV, SIG_DFL);
		alarm(60);
		setenv("OBS_LOCK_ORDER_FATAL", fatal, 1);
		int result = init_core() ? body() : 77;
		fflush(stderr);
		_exit(result);
	}
	int status = 0;
	assert_int_equal(waitpid(pid, &status, 0), pid);
	if (WIFEXITED(status) && WEXITSTATUS(status) == 77)
		skip();
	return status;
}

static void expect_ok(int (*body)(void))
{
	const int status = run_child(body, "0");
	if (WIFSIGNALED(status))
		fprintf(stderr, "died of signal %d\n", WTERMSIG(status));
	assert_true(WIFEXITED(status));
	assert_int_equal(WEXITSTATUS(status), 0);
}

static void filter_video_entering_graphics(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(filter_video_is_logged_once_per_id);
}

static void filter_audio_entering_graphics(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(filter_audio_is_logged_once);
}

static void filter_size_entering_graphics(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(filter_size_is_silent);
}

static void filter_enumeration_entering_graphics(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(filter_enumeration_is_logged_once);
}

static void entering_graphics_after_the_unlock(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(graphics_without_a_lock_is_silent);
}

static void the_test_switch_ends_the_process(void **state)
{
	UNUSED_PARAMETER(state);
	const int status = run_child(filter_video_is_fatal, "1");
	if (on_c_reference()) {
		assert_true(WIFEXITED(status) && WEXITSTATUS(status) == 0);
		return;
	}
	assert_true(WIFSIGNALED(status));
	assert_int_equal(WTERMSIG(status), SIGABRT);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(filter_video_entering_graphics),
		cmocka_unit_test(filter_audio_entering_graphics),
		cmocka_unit_test(filter_size_entering_graphics),
		cmocka_unit_test(filter_enumeration_entering_graphics),
		cmocka_unit_test(entering_graphics_after_the_unlock),
		cmocka_unit_test(the_test_switch_ends_the_process),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
