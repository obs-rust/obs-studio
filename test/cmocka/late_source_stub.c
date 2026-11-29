/* Module fixture for test_source_profiler_late (obs-rust/obs-studio#5903),
 * test_source_profiler_totals (#5936) and test_source_profiler_run (#5939): a
 * source whose video_render busy-waits for longer than one frame, so the
 * source profiler's late line, its plugin totals and its runs name this
 * module as its plugin. */
#include <obs-module.h>
#include <util/platform.h>

OBS_DECLARE_MODULE()

/* Longer than one frame at 30 fps (33.3 ms). */
#define SLOW_NS 45000000ULL

static int instance_data;

static const char *slow_name(void *type_data)
{
	(void)type_data;
	return "late stub";
}

static void *slow_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return &instance_data;
}

static void slow_destroy(void *data)
{
	(void)data;
}

static uint32_t slow_size(void *data)
{
	(void)data;
	return 8;
}

static void slow_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	const uint64_t end = os_gettime_ns() + SLOW_NS;
	while (os_gettime_ns() < end)
		;
}

bool obs_module_load(void)
{
	struct obs_source_info info = {
		.id = "late_stub_slow",
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = slow_name,
		.create = slow_create,
		.destroy = slow_destroy,
		.get_width = slow_size,
		.get_height = slow_size,
		.video_render = slow_render,
	};
	obs_register_source(&info);
	return true;
}
