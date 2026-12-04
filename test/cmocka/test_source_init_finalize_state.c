/* Where obs_source_init_finalize() puts a created source (#5990), read
 * through the real libobs after obs_source_create(),
 * obs_source_create_private() and the scene constructors return:
 *
 * - an audio source goes to the front of the core's audio source list: its
 *   next_audio_source is the old head, its prev_next_audio_source the list
 *   head, and the old head's prev_next_audio_source now its own
 *   next_audio_source; a source that is not audio is not linked;
 * - a public source that needs no canvas is found by name;
 * - a public scene is in its canvas's name list, not in the public one, and
 *   keeps its canvas;
 * - a private scene keeps only a weak reference to its canvas and is in no
 *   name list;
 * - every source, public or private, is found by UUID.
 *
 * The core global is hidden from tests, so the list head is read through
 * the sources' own links. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <obs-internal.h>

#define INPUT_ID "test_source_init_finalize_input"
#define AUDIO_ID "test_source_init_finalize_audio"
#define FILTER_ID "test_source_init_finalize_filter"

static const char *probe_name(void *unused)
{
	(void)unused;
	return "init finalize probe";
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

static struct obs_source_info filter_info = {
	.id = FILTER_ID,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.video_render = probe_render,
};

static int setup(void **unused)
{
	(void)unused;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&input_info);
	obs_register_source(&audio_info);
	obs_register_source(&filter_info);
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

static bool found_by_uuid(obs_source_t *source)
{
	obs_source_t *found = obs_get_source_by_uuid(obs_source_get_uuid(source));
	obs_source_release(found);
	return found == source;
}

static bool found_by_name(obs_source_t *source)
{
	obs_source_t *found = obs_get_source_by_name(obs_source_get_name(source));
	obs_source_release(found);
	return found == source;
}

static bool found_in_canvas(obs_canvas_t *canvas, obs_source_t *source)
{
	obs_source_t *found = obs_canvas_get_source_by_name(canvas, obs_source_get_name(source));
	obs_source_release(found);
	return found == source;
}

struct seen {
	obs_source_t *source;
	bool found;
};

static bool seen_cb(void *param, obs_source_t *source)
{
	struct seen *seen = param;
	if (source == seen->source)
		seen->found = true;
	return true;
}

static bool enumerated(obs_source_t *source)
{
	struct seen seen = {source, false};
	obs_enum_sources(seen_cb, &seen);
	return seen.found;
}

static bool enumerated_all(obs_source_t *source)
{
	struct seen seen = {source, false};
	obs_enum_all_sources(seen_cb, &seen);
	return seen.found;
}

/* obs_source_get_canvas() answers the canvas the source keeps (weakly). */
static obs_canvas_t *canvas_of(obs_source_t *source)
{
	obs_canvas_t *canvas = obs_source_get_canvas(source);
	obs_canvas_release(canvas);
	return canvas;
}

/* The source heads the audio list: the list head points at it. */
static void assert_head(const obs_source_t *source)
{
	assert_non_null(source->prev_next_audio_source);
	assert_ptr_equal(*source->prev_next_audio_source, source);
}

/* The new head links to the old one, and the old one back to it. */
static void assert_links(obs_source_t *front, obs_source_t *back)
{
	assert_ptr_equal(front->next_audio_source, back);
	assert_ptr_equal(back->prev_next_audio_source, &front->next_audio_source);
}

static void audio_sources_go_to_the_front(void **unused)
{
	(void)unused;
	obs_source_t *a = obs_source_create(AUDIO_ID, "audio a", NULL, NULL);
	assert_non_null(a);
	assert_head(a);
	/* Nothing in the list before it. */
	assert_null(a->next_audio_source);
	struct obs_source **head = a->prev_next_audio_source;

	obs_source_t *b = obs_source_create_private(AUDIO_ID, "audio b", NULL);
	assert_non_null(b);
	assert_head(b);
	assert_ptr_equal(b->prev_next_audio_source, head);
	assert_links(b, a);

	obs_source_t *c = obs_source_create(AUDIO_ID, "audio c", NULL, NULL);
	assert_non_null(c);
	assert_head(c);
	assert_ptr_equal(c->prev_next_audio_source, head);
	assert_links(c, b);
	assert_links(b, a);
	assert_null(a->next_audio_source);

	/* A source that is not audio is not linked, and the list stays. */
	obs_source_t *video = obs_source_create(INPUT_ID, "video", NULL, NULL);
	assert_non_null(video);
	assert_null(video->next_audio_source);
	assert_null(video->prev_next_audio_source);
	assert_head(c);

	/* An audio source is also found as any other source is. */
	assert_true(found_by_name(c));
	assert_true(found_by_uuid(c));
	assert_false(found_by_name(b));
	assert_true(found_by_uuid(b));

	release(video);
	release(c);
	release(b);
	release(a);
}

static void public_input_is_found_by_name_and_uuid(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create(INPUT_ID, "public input", NULL, NULL);
	assert_non_null(source);
	assert_true(found_by_name(source));
	assert_true(found_by_uuid(source));
	assert_true(enumerated(source));
	assert_true(enumerated_all(source));
	/* Needs no canvas: none kept, and not in the main canvas. */
	assert_null(source->canvas);
	assert_null(canvas_of(source));
	obs_canvas_t *main_canvas = obs_get_main_canvas();
	assert_false(found_in_canvas(main_canvas, source));
	obs_canvas_release(main_canvas);
	release(source);
}

static void private_input_is_found_by_uuid_only(void **unused)
{
	(void)unused;
	obs_source_t *source = obs_source_create_private(INPUT_ID, "private input", NULL);
	assert_non_null(source);
	assert_false(found_by_name(source));
	assert_true(found_by_uuid(source));
	assert_false(enumerated(source));
	assert_true(enumerated_all(source));
	assert_null(source->canvas);
	release(source);
}

static void filter_is_found_by_uuid_only(void **unused)
{
	(void)unused;
	/* obs_source_create() makes every filter private. */
	obs_source_t *source = obs_source_create(FILTER_ID, "filter", NULL, NULL);
	assert_non_null(source);
	assert_true(source->context.private);
	assert_false(found_by_name(source));
	assert_true(found_by_uuid(source));
	assert_null(source->canvas);
	release(source);
}

static void public_scene_goes_to_its_canvas(void **unused)
{
	(void)unused;
	obs_canvas_t *main_canvas = obs_get_main_canvas();
	obs_canvas_release(main_canvas);

	obs_scene_t *scene = obs_scene_create("main scene");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);
	assert_true(found_in_canvas(main_canvas, source));
	assert_ptr_equal(canvas_of(source), main_canvas);
	assert_true(found_by_uuid(source));
	/* By name only through the main canvas's fallback. */
	assert_true(found_by_name(source));
	/* The main canvas holds its scenes: remove it to free it. */
	obs_source_remove(source);
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();

	/* On another canvas: in that canvas's list only, not in the public one. */
	obs_canvas_t *canvas = obs_canvas_create_private("finalize canvas", NULL, EPHEMERAL);
	assert_non_null(canvas);
	scene = obs_canvas_scene_create(canvas, "canvas scene");
	assert_non_null(scene);
	source = obs_scene_get_source(scene);
	assert_true(found_in_canvas(canvas, source));
	assert_false(found_in_canvas(main_canvas, source));
	assert_false(found_by_name(source));
	assert_ptr_equal(canvas_of(source), canvas);
	assert_true(found_by_uuid(source));
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
}

static void private_scene_keeps_a_weak_canvas(void **unused)
{
	(void)unused;
	obs_canvas_t *main_canvas = obs_get_main_canvas();
	obs_canvas_release(main_canvas);

	obs_scene_t *scene = obs_scene_create_private("private scene");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);
	assert_non_null(source->canvas);
	assert_ptr_equal(canvas_of(source), main_canvas);
	assert_false(found_in_canvas(main_canvas, source));
	assert_false(found_by_name(source));
	assert_true(found_by_uuid(source));
	assert_true(enumerated_all(source));

	/* A private copy of a scene on another canvas keeps that canvas. */
	obs_canvas_t *canvas = obs_canvas_create_private("finalize private canvas", NULL, EPHEMERAL);
	assert_non_null(canvas);
	obs_scene_t *original = obs_canvas_scene_create(canvas, "original scene");
	assert_non_null(original);
	obs_scene_t *copy = obs_scene_duplicate(original, "private copy", OBS_SCENE_DUP_PRIVATE_REFS);
	assert_non_null(copy);
	obs_source_t *copy_source = obs_scene_get_source(copy);
	assert_true(copy_source->context.private);
	assert_ptr_equal(canvas_of(copy_source), canvas);
	assert_false(found_in_canvas(canvas, copy_source));
	assert_false(found_by_name(copy_source));
	assert_true(found_by_uuid(copy_source));
	/* The weak reference is the canvas's own control. */
	obs_weak_canvas_t *weak = obs_canvas_get_weak_canvas(canvas);
	assert_ptr_equal(copy_source->canvas, weak);
	obs_weak_canvas_release(weak);

	obs_scene_release(copy);
	obs_scene_release(original);
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(audio_sources_go_to_the_front),
		cmocka_unit_test(public_input_is_found_by_name_and_uuid),
		cmocka_unit_test(private_input_is_found_by_uuid_only),
		cmocka_unit_test(filter_is_found_by_uuid_only),
		cmocka_unit_test(public_scene_goes_to_its_canvas),
		cmocka_unit_test(private_scene_keeps_a_weak_canvas),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
