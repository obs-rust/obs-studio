#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_add_internal_run(), which the static
 * obs_scene_add_internal() of obs-scenes-add-internal-fields.c.h calls: the
 * original static of obs-scenes-add-internal.c.h, later in this group
 * (#7295). The hybrid's is the Rust one; the context is the hybrid's mutex
 * storage, unused here. The statics of obs-scene.c.h the original names
 * forward to the live adapter, which calls them, so the original runs the
 * same code as before. */
extern const struct obs_source_info scene_info;
extern const struct obs_source_info group_info;

struct obs_scene_add_internal_ctx;

obs_sceneitem_t *obs_scene_add_internal_run(struct obs_scene_add_internal_ctx *ctx, obs_scene_t *scene,
					    obs_source_t *source, obs_sceneitem_t *insert_after, int64_t id);

void obs_scene_add_internal_full_lock(obs_scene_t *scene);
void obs_scene_add_internal_full_unlock(obs_scene_t *scene);
void obs_scene_add_internal_pos_convert(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_add_internal_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y);
bool obs_scene_add_internal_source_has_audio(obs_source_t *source);
void obs_scene_add_internal_init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name);

static inline void full_lock(struct obs_scene *scene)
{
	obs_scene_add_internal_full_lock(scene);
}

static inline void full_unlock(struct obs_scene *scene)
{
	obs_scene_add_internal_full_unlock(scene);
}

static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_add_internal_pos_convert(dst, v, item);
}

static inline void get_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	obs_scene_add_internal_scene_dimensions(item, x, y);
}

static inline bool source_has_audio(obs_source_t *source)
{
	return obs_scene_add_internal_source_has_audio(source);
}

static void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	obs_scene_add_internal_init_hotkeys(scene, item, name);
}

static obs_sceneitem_t *obs_scene_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					       int64_t id);

obs_sceneitem_t *obs_scene_add_internal_run(struct obs_scene_add_internal_ctx *ctx, obs_scene_t *scene,
					    obs_source_t *source, obs_sceneitem_t *insert_after, int64_t id)
{
	(void)ctx;
	return obs_scene_add_internal(scene, source, insert_after, id);
}
