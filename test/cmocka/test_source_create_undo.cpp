/* Undo and Redo of a source the Add Source dialog created
 * (frontend/utility/source-create-undo.cpp, called by
 * OBSBasicSourceSelect::createNew; obs-rust/obs-studio#7651, the bug
 * obsproject/obs-studio PR #14377 describes). Undo removed the source by
 * its UUID, but Redo created a new source of the same type and name, with
 * a new UUID. So the second Undo removed nothing and after Undo, Redo,
 * Undo, Redo the scene collection had two copies. Uses real libobs
 * sources of a dummy input type in a real scene; no video and no Qt. */

#include <obs.hpp>

#include "source-create-undo.hpp"

#include <string>

/* cmocka.h last: its fail() and inline macros break C++ standard headers. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

static const char *kType = "source_create_undo_dummy";

static const char *dummy_name(void *)
{
	return "dummy";
}

static void *dummy_create(obs_data_t *, obs_source_t *source)
{
	return source;
}

static void dummy_destroy(void *) {}

static uint32_t dummy_size(void *)
{
	return 16;
}

static void register_type(void)
{
	struct obs_source_info info = {};
	info.id = kType;
	info.type = OBS_SOURCE_TYPE_INPUT;
	info.output_flags = OBS_SOURCE_VIDEO;
	info.get_name = dummy_name;
	info.create = dummy_create;
	info.destroy = dummy_destroy;
	info.get_width = dummy_size;
	info.get_height = dummy_size;
	obs_register_source(&info);
}

/* The live (not removed) sources of the dummy type. */
static int live_count(void)
{
	int count = 0;
	auto cb = [](void *param, obs_source_t *source) {
		if (strcmp(obs_source_get_unversioned_id(source), kType) == 0 && !obs_source_removed(source)) {
			++*static_cast<int *>(param);
		}
		return true;
	};
	obs_enum_sources(cb, &count);
	return count;
}

static int item_count(obs_scene_t *scene)
{
	int count = 0;
	auto cb = [](obs_scene_t *, obs_sceneitem_t *, void *param) {
		++*static_cast<int *>(param);
		return true;
	};
	obs_scene_enum_items(scene, cb, &count);
	return count;
}

/* What the scene's next video tick does after Undo (no video runs here):
 * drop the items whose source was removed. */
static void prune(obs_scene_t *scene)
{
	auto cb = [](obs_scene_t *, obs_sceneitem_t *item, void *) {
		if (obs_source_removed(obs_sceneitem_get_source(item))) {
			obs_sceneitem_remove(item);
		}
		return true;
	};
	obs_scene_enum_items(scene, cb, nullptr);
}

/* What the dialog's Redo does with the restored source: put it back in the
 * scene with the saved visibility and item id. */
static void redo(obs_scene_t *scene, const std::string &data)
{
	OBSSource source = SourceCreateRedo(data);
	assert_non_null(source.Get());
	OBSDataAutoRelease dat = obs_data_create_from_json(data.c_str());
	obs_sceneitem_t *item = obs_scene_add(scene, source);
	assert_non_null(item);
	obs_sceneitem_set_visible(item, obs_data_get_bool(dat, "visible"));
	obs_sceneitem_set_id(item, obs_data_get_int(dat, "item_id"));
}

/* Undo, Redo, Undo, Redo leaves one source, with the UUID it was created
 * with, in the scene. */
static void undo_redo_twice_keeps_one_source(void **)
{
	OBSSceneAutoRelease scene = obs_scene_create("source create undo scene");
	assert_non_null(scene.Get());

	std::string uuid;
	std::string data;
	{
		OBSSourceAutoRelease source = obs_source_create(kType, "Color Source", nullptr, nullptr);
		assert_non_null(source.Get());
		obs_sceneitem_t *item = obs_scene_add(scene, source);
		assert_non_null(item);
		uuid = obs_source_get_uuid(source);
		data = SourceCreateRedoData(source, item, true);
	}
	assert_int_equal(live_count(), 1);

	for (int round = 0; round < 2; round++) {
		SourceCreateUndo(uuid);
		prune(scene);
		obs_wait_for_destroy_queue();
		assert_int_equal(live_count(), 0);
		assert_int_equal(item_count(scene), 0);

		redo(scene, data);
		assert_int_equal(live_count(), 1);
		assert_int_equal(item_count(scene), 1);

		OBSSourceAutoRelease restored = obs_get_source_by_uuid(uuid.c_str());
		assert_non_null(restored.Get());
		assert_string_equal(obs_source_get_name(restored), "Color Source");
	}

	SourceCreateUndo(uuid);
	prune(scene);
	obs_source_remove(obs_scene_get_source(scene));
	obs_wait_for_destroy_queue();
}

int main(void)
{
	if (!obs_startup("en-US", nullptr, nullptr)) {
		fprintf(stderr, "obs_startup failed\n");
		return 1;
	}
	register_type();

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(undo_redo_twice_keeps_one_source),
	};
	int failed = cmocka_run_group_tests(tests, nullptr, nullptr);

	obs_shutdown();
	return failed;
}
