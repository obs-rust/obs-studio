#include "libobs/build/libobs.pch.h"

/* The steps of scene_create(), the create callback of scene_info and
 * group_info. The Rust core runs them in the original's order (and answers
 * scene_getname() and group_getname()); C keeps the record's layout and its
 * allocation, the group type comparison, the obs_scene_signals array and
 * the signal handler, the recursive mutexes, the log lines and the core's
 * private data, so no layout is mirrored. The original is in the
 * reference-only group libobs.ported-scene-type-create. (#6291) */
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

/* obs_scene_type_create_init_mutex() and _log_init_failed(): which mutex. */
#define OBS_SCENE_TYPE_CREATE_AUDIO 0
#define OBS_SCENE_TYPE_CREATE_VIDEO 1

obs_scene_t *obs_scene_type_create_alloc(obs_source_t *source);
bool obs_scene_type_create_is_group(const obs_source_t *source);
void obs_scene_type_create_mark_group(obs_scene_t *scene);
void obs_scene_type_create_add_signals(obs_source_t *source);
bool obs_scene_type_create_init_mutex(obs_scene_t *scene, int mutex);
void obs_scene_type_create_log_init_failed(int mutex);
bool obs_scene_type_create_absolute(void);
void obs_scene_type_create_set_absolute(obs_scene_t *scene, bool value);
void obs_scene_type_create_free(obs_scene_t *scene);

obs_scene_t *obs_scene_type_create_alloc(obs_source_t *source)
{
	struct obs_scene *scene = bzalloc(sizeof(struct obs_scene));
	scene->source = source;
	return scene;
}

bool obs_scene_type_create_is_group(const obs_source_t *source)
{
	return strcmp(source->info.id, group_info.id) == 0;
}

void obs_scene_type_create_mark_group(obs_scene_t *scene)
{
	scene->is_group = true;
	os_atomic_store_bool(&scene->custom_size, true);
}

void obs_scene_type_create_add_signals(obs_source_t *source)
{
	signal_handler_add_array(obs_source_get_signal_handler(source), obs_scene_signals);
}

bool obs_scene_type_create_init_mutex(obs_scene_t *scene, int mutex)
{
	if (mutex == OBS_SCENE_TYPE_CREATE_AUDIO)
		return pthread_mutex_init_recursive(&scene->audio_mutex) == 0;
	return pthread_mutex_init_recursive(&scene->video_mutex) == 0;
}

void obs_scene_type_create_log_init_failed(int mutex)
{
	if (mutex == OBS_SCENE_TYPE_CREATE_AUDIO)
		blog(LOG_ERROR, "scene_create: Couldn't initialize audio "
				"mutex");
	else
		blog(LOG_ERROR, "scene_create: Couldn't initialize video "
				"mutex");
}

bool obs_scene_type_create_absolute(void)
{
	return obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates");
}

void obs_scene_type_create_set_absolute(obs_scene_t *scene, bool value)
{
	scene->absolute_coordinates = value;
}

void obs_scene_type_create_free(obs_scene_t *scene)
{
	bfree(scene);
}

#undef OBS_SCENE_TYPE_CREATE_VIDEO
#undef OBS_SCENE_TYPE_CREATE_AUDIO
