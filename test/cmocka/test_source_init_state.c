/* The state obs_source_init() leaves a created source in (#5986), read
 * through the real libobs after obs_source_create() and
 * obs_source_create_private() return: the volume, balance, sync offset,
 * audio active flag, mixers, deinterlace field order and private settings
 * every source type starts with; the zeroed output buffer of an audio or
 * composite source (one allocation, every mix's channels in a row); the
 * zeroed mix buffer of a source with an audio_mix callback; the recursive
 * filter and async mutexes; and a transition's own initialization (a
 * transition is registered composite, so it has the output buffer too). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <obs-internal.h>

#define INPUT_ID "test_source_init_state_input"
#define AUDIO_ID "test_source_init_state_audio"
#define COMPOSITE_ID "test_source_init_state_composite"
#define MIX_ID "test_source_init_state_mix"
#define FILTER_ID "test_source_init_state_filter"
#define TRANSITION_ID "test_source_init_state_transition"

static const char *probe_name(void *unused)
{
	(void)unused;
	return "init state probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return bzalloc(1);
}

static void probe_destroy(void *data)
{
	bfree(data);
}

static uint32_t probe_size(void *data)
{
	(void)data;
	return 16;
}

static void probe_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static bool probe_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output, uint32_t mixers,
			       size_t channels, size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio_output;
	(void)mixers;
	(void)channels;
	(void)sample_rate;
	return false;
}

static bool probe_audio_mix(void *data, uint64_t *ts_out, struct audio_output_data *audio_output, size_t channels,
			    size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio_output;
	(void)channels;
	(void)sample_rate;
	return false;
}

static struct obs_source_info input_info = {
	.id = INPUT_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static struct obs_source_info audio_info = {
	.id = AUDIO_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static struct obs_source_info composite_info = {
	.id = COMPOSITE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_COMPOSITE,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
	.audio_render = probe_audio_render,
};

static struct obs_source_info mix_info = {
	.id = MIX_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
	.audio_mix = probe_audio_mix,
};

static struct obs_source_info filter_info = {
	.id = FILTER_ID,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.video_render = probe_render,
};

static struct obs_source_info transition_info = {
	.id = TRANSITION_ID,
	.type = OBS_SOURCE_TYPE_TRANSITION,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.video_render = probe_render,
	.audio_render = probe_audio_render,
};

static int setup(void **unused)
{
	(void)unused;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&input_info);
	obs_register_source(&audio_info);
	obs_register_source(&composite_info);
	obs_register_source(&mix_info);
	obs_register_source(&filter_info);
	obs_register_source(&transition_info);
	return 0;
}

static int teardown(void **unused)
{
	(void)unused;
	obs_shutdown();
	return 0;
}

static void release(obs_source_t *source)
{
	obs_source_release(source);
	obs_wait_for_destroy_queue();
}

/* The defaults every source starts with, whatever its type. */
static void assert_defaults(obs_source_t *source)
{
	assert_true(obs_source_get_volume(source) == 1.0f);
	assert_true(source->user_volume == 1.0f);
	assert_true(source->volume == 1.0f);
	assert_true(obs_source_get_balance_value(source) == 0.5f);
	assert_int_equal(obs_source_get_sync_offset(source), 0);
	assert_true(obs_source_audio_active(source));
	assert_int_equal(source->audio_mixers, 0xFF);
	assert_true(source->deinterlace_top_first);
	assert_int_equal(obs_source_get_deinterlace_field_order(source), OBS_DEINTERLACE_FIELD_ORDER_TOP);

	obs_data_t *private_settings = obs_source_get_private_settings(source);
	assert_non_null(private_settings);
	assert_ptr_equal(private_settings, source->private_settings);
	obs_data_item_t *first = obs_data_first(private_settings);
	assert_null(first);
	obs_data_release(private_settings);

	/* The context's control was made for this source. */
	obs_weak_source_t *weak = obs_source_get_weak_source(source);
	assert_non_null(weak);
	obs_source_t *strong = obs_weak_source_get_source(weak);
	assert_ptr_equal(strong, source);
	obs_source_release(strong);
	obs_weak_source_release(weak);
}

/* audio_output_buf: one zeroed allocation of every mix and channel, mix m
 * channel c at (m * CHANNELS + c) * FRAMES. */
static void assert_output_buffer(const obs_source_t *source)
{
	const float *base = source->audio_output_buf[0][0];
	assert_non_null(base);
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++) {
			const float *expected =
				base + mix * AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS + AUDIO_OUTPUT_FRAMES * ch;
			assert_ptr_equal(source->audio_output_buf[mix][ch], expected);
		}
	}
	size_t nonzero = 0;
	for (size_t i = 0; i < AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS * MAX_AUDIO_MIXES; i++)
		if (base[i] != 0.0f)
			nonzero++;
	assert_int_equal(nonzero, 0);
}

static void assert_no_output_buffer(const obs_source_t *source)
{
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++)
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
			assert_null(source->audio_output_buf[mix][ch]);
}

/* audio_mix_buf: one zeroed allocation, channel c at c * FRAMES. */
static void assert_mix_buffer(const obs_source_t *source)
{
	const float *base = source->audio_mix_buf[0];
	assert_non_null(base);
	for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
		assert_ptr_equal(source->audio_mix_buf[ch], base + AUDIO_OUTPUT_FRAMES * ch);
	size_t nonzero = 0;
	for (size_t i = 0; i < AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS; i++)
		if (base[i] != 0.0f)
			nonzero++;
	assert_int_equal(nonzero, 0);
}

static void assert_no_mix_buffer(const obs_source_t *source)
{
	for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
		assert_null(source->audio_mix_buf[ch]);
}

/* filter_mutex and async_mutex are recursive: a second lock on the same
 * thread succeeds. */
static void assert_recursive_mutexes(obs_source_t *source)
{
	pthread_mutex_t *mutexes[] = {&source->filter_mutex, &source->async_mutex};
	for (size_t i = 0; i < sizeof(mutexes) / sizeof(mutexes[0]); i++) {
		assert_int_equal(pthread_mutex_lock(mutexes[i]), 0);
		assert_int_equal(pthread_mutex_trylock(mutexes[i]), 0);
		pthread_mutex_unlock(mutexes[i]);
		pthread_mutex_unlock(mutexes[i]);
	}
}

static void video_input(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create(INPUT_ID, "video input", NULL, NULL);
	assert_non_null(source);
	assert_defaults(source);
	/* Not an audio source: the mixers getter answers 0 over the field. */
	assert_int_equal(obs_source_get_audio_mixers(source), 0);
	assert_no_output_buffer(source);
	assert_no_mix_buffer(source);
	assert_recursive_mutexes(source);
	release(source);
}

static void audio_input(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create_private(AUDIO_ID, "audio input", NULL);
	assert_non_null(source);
	assert_defaults(source);
	assert_int_equal(obs_source_get_audio_mixers(source), 0xFF);
	assert_output_buffer(source);
	assert_no_mix_buffer(source);
	assert_recursive_mutexes(source);
	release(source);
}

static void composite_input(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create_private(COMPOSITE_ID, "composite", NULL);
	assert_non_null(source);
	assert_defaults(source);
	/* Not an audio source: the mixers getter answers 0 over the field. */
	assert_int_equal(obs_source_get_audio_mixers(source), 0);
	assert_output_buffer(source);
	assert_no_mix_buffer(source);
	release(source);
}

static void audio_mix_input(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create_private(MIX_ID, "mix", NULL);
	assert_non_null(source);
	assert_defaults(source);
	assert_no_output_buffer(source);
	assert_mix_buffer(source);
	release(source);
}

static void filter(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create_private(FILTER_ID, "filter", NULL);
	assert_non_null(source);
	assert_defaults(source);
	assert_no_output_buffer(source);
	assert_no_mix_buffer(source);
	assert_recursive_mutexes(source);
	release(source);
}

static void transition(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create_private(TRANSITION_ID, "transition", NULL);
	assert_non_null(source);
	assert_defaults(source);
	/* Registered as composite, so it has the output buffer too. */
	assert_true(source->info.output_flags & OBS_SOURCE_COMPOSITE);
	assert_output_buffer(source);
	assert_no_mix_buffer(source);
	/* obs_transition_init() ran. */
	assert_int_equal(obs_transition_get_alignment(source), OBS_ALIGN_LEFT | OBS_ALIGN_TOP);
	assert_non_null(source->transition_texrender[0]);
	assert_non_null(source->transition_texrender[1]);
	assert_true(source->transition_source_active[0]);
	release(source);
}

/* Each source gets its own private settings and buffers. */
static void each_source_has_its_own(void **unused)
{
	(void)unused;
	obs_source_t *a = obs_source_create_private(AUDIO_ID, "a", NULL);
	obs_source_t *b = obs_source_create_private(AUDIO_ID, "b", NULL);
	assert_non_null(a);
	assert_non_null(b);
	assert_ptr_not_equal(a->private_settings, b->private_settings);
	assert_ptr_not_equal(a->audio_output_buf[0][0], b->audio_output_buf[0][0]);
	obs_data_set_int(a->private_settings, "value", 7);
	assert_int_equal(obs_data_get_int(b->private_settings, "value"), 0);
	release(a);
	release(b);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(video_input),
		cmocka_unit_test(audio_input),
		cmocka_unit_test(composite_input),
		cmocka_unit_test(audio_mix_input),
		cmocka_unit_test(filter),
		cmocka_unit_test(transition),
		cmocka_unit_test(each_source_has_its_own),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
