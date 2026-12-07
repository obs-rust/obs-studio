#include "libobs/build/libobs.pch.h"

/* scene_getname(), group_getname() and scene_create(), the get_name and
 * create callbacks of scene_info and group_info, moved verbatim from
 * obs-scene.c.h with the obs_scene_signals array only scene_create() reads
 * (#6291). They are no longer static, so scene_info and group_info in
 * obs-scene.c.h, which declares them, can name them from another group. */
extern const struct obs_source_info group_info;

static const char *obs_scene_signals[] = {
	"void item_add(ptr scene, ptr item)",
	"void item_remove(ptr scene, ptr item)",
	"void reorder(ptr scene)",
	"void refresh(ptr scene)",
	"void item_visible(ptr scene, ptr item, bool visible)",
	"void item_select(ptr scene, ptr item)",
	"void item_deselect(ptr scene, ptr item)",
	"void item_transform(ptr scene, ptr item)",
	"void item_locked(ptr scene, ptr item, bool locked)",
	NULL,
};

const char *scene_getname(void *unused);
const char *scene_getname(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "Scene";
}

const char *group_getname(void *unused);
const char *group_getname(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "Group";
}

void *scene_create(obs_data_t *settings, struct obs_source *source);
void *scene_create(obs_data_t *settings, struct obs_source *source)
{
	struct obs_scene *scene = bzalloc(sizeof(struct obs_scene));
	scene->source = source;

	if (strcmp(source->info.id, group_info.id) == 0) {
		scene->is_group = true;
		os_atomic_store_bool(&scene->custom_size, true);
	}

	signal_handler_add_array(obs_source_get_signal_handler(source), obs_scene_signals);

	if (pthread_mutex_init_recursive(&scene->audio_mutex) != 0) {
		blog(LOG_ERROR, "scene_create: Couldn't initialize audio "
				"mutex");
		goto fail;
	}
	if (pthread_mutex_init_recursive(&scene->video_mutex) != 0) {
		blog(LOG_ERROR, "scene_create: Couldn't initialize video "
				"mutex");
		goto fail;
	}

	scene->absolute_coordinates = obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates");

	UNUSED_PARAMETER(settings);
	return scene;

fail:
	bfree(scene);
	return NULL;
}
