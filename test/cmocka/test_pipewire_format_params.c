/* linux-pipewire: a video stream offers every format it has, with all of the
 * DMA-BUF modifiers the GPU lists, however many that is (#7694).
 *
 * The format params were built into a buffer of 4096 bytes. A format with n
 * modifiers takes 240 + 8n bytes and one without 200, so six formats with 31
 * modifiers each ran out of room: the pod builder returned NULL for every
 * param after that, the shared-memory fallbacks included, and the stream
 * handed PipeWire a list of NULL params.
 *
 * pipewire.c.h is included so the test can renegotiate a stream without a
 * PipeWire daemon. pw_thread_loop_lock and _unlock are wrapped (--wrap) to do
 * nothing, and pw_stream_update_params to check the params it is given. */

#include "plugins/linux-pipewire/pipewire.c.h"

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

EXPORT void __wrap_pw_thread_loop_lock(struct pw_thread_loop *loop);
EXPORT void __wrap_pw_thread_loop_unlock(struct pw_thread_loop *loop);
EXPORT int __wrap_pw_stream_update_params(struct pw_stream *stream, const struct spa_pod **params, uint32_t n_params);

void __wrap_pw_thread_loop_lock(struct pw_thread_loop *loop)
{
	(void)loop;
}

void __wrap_pw_thread_loop_unlock(struct pw_thread_loop *loop)
{
	(void)loop;
}

#define N_FORMATS 6

static const uint32_t formats[N_FORMATS] = {
	SPA_VIDEO_FORMAT_BGRA, SPA_VIDEO_FORMAT_RGBA,       SPA_VIDEO_FORMAT_BGRx,
	SPA_VIDEO_FORMAT_RGBx, SPA_VIDEO_FORMAT_ABGR_210LE, SPA_VIDEO_FORMAT_xBGR_210LE,
};

static size_t n_modifiers;
static int updates;

/* The modifiers of format i: i << 56 | j, so none is LINEAR or INVALID. */
static uint64_t modifier_of(size_t format, size_t j)
{
	return ((uint64_t)(format + 1) << 56) | j;
}

/* Checks param i: its format, and the modifier choice it has, the preferred
 * modifier first, or has not. */
static void check_param(const struct spa_pod *param, size_t format, bool with_modifiers)
{
	assert_non_null(param);
	assert_true(spa_pod_is_object_type(param, SPA_TYPE_OBJECT_Format));

	const struct spa_pod_object *object = (const struct spa_pod_object *)param;
	const struct spa_pod_prop *prop = spa_pod_object_find_prop(object, NULL, SPA_FORMAT_VIDEO_format);
	uint32_t id = 0;
	assert_non_null(prop);
	assert_int_equal(spa_pod_get_id(&prop->value, &id), 0);
	assert_int_equal(id, formats[format]);

	prop = spa_pod_object_find_prop(object, NULL, SPA_FORMAT_VIDEO_modifier);
	if (!with_modifiers) {
		assert_null(prop);
		return;
	}
	assert_non_null(prop);

	uint32_t n_values = 0, choice = 0;
	const struct spa_pod *values = spa_pod_get_values(&prop->value, &n_values, &choice);
	assert_int_equal(choice, SPA_CHOICE_Enum);
	assert_int_equal(n_values, n_modifiers + 1);
	const int64_t *longs = SPA_POD_BODY_CONST(values);
	assert_int_equal((uint64_t)longs[0], modifier_of(format, 0));
	for (size_t j = 0; j < n_modifiers; j++)
		assert_int_equal((uint64_t)longs[j + 1], modifier_of(format, j));
}

int __wrap_pw_stream_update_params(struct pw_stream *stream, const struct spa_pod **params, uint32_t n_params)
{
	(void)stream;
	updates++;
	assert_int_equal(n_params, 2 * N_FORMATS);
	for (size_t i = 0; i < N_FORMATS; i++)
		check_param(params[i], i, true);
	for (size_t i = 0; i < N_FORMATS; i++)
		check_param(params[N_FORMATS + i], i, false);
	return 0;
}

static void renegotiate_with(size_t modifiers)
{
	obs_pipewire obs_pw = {.server_version = {1, 0, 0}};
	obs_pipewire_stream stream = {.obs_pw = &obs_pw, .stream = (struct pw_stream *)&obs_pw};

	stream.video_info.fps_num = 60;
	stream.video_info.fps_den = 1;
	stream.video_info.output_width = 1920;
	stream.video_info.output_height = 1080;

	da_init(stream.format_info);
	for (size_t i = 0; i < N_FORMATS; i++) {
		struct format_info *info = da_push_back_new(stream.format_info);
		da_init(info->modifiers);
		info->spa_format = formats[i];
		for (size_t j = 0; j < modifiers; j++) {
			uint64_t modifier = modifier_of(i, j);
			da_push_back(info->modifiers, &modifier);
		}
	}

	n_modifiers = modifiers;
	updates = 0;
	renegotiate_format(&stream, 0);
	assert_int_equal(updates, 1);

	clear_format_info(&stream);
}

/* Six, what the AMD GPU this was written on lists, fit either way. */
static void a_few_modifiers_are_all_offered(void **state)
{
	(void)state;
	renegotiate_with(6);
}

static void many_modifiers_are_all_offered(void **state)
{
	(void)state;
	renegotiate_with(31);
	renegotiate_with(63);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_few_modifiers_are_all_offered),
		cmocka_unit_test(many_modifiers_are_all_offered),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
