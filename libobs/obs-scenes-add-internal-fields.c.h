#include "libobs/build/libobs.pch.h"

/* The fields and calls of obs_scene_add_internal() (#7295), which the Rust
 * obs_scene_add_internal_run() runs in the original's order; C keeps the
 * allocation and the item's defaults, the scene's and source's fields, the
 * actions mutex (in a context on the wrapper's stack, copied into the item),
 * the logs, the list fields and the libobs calls, plus the statics of
 * obs-scene.c.h it uses (earlier in this unity group): full_lock(),
 * full_unlock(), pos_from_absolute(), source_has_audio(),
 * get_scene_dimensions(), init_hotkeys() and the rename handler
 * obs_sceneitem_hotkey_renamed(). No layout is mirrored. Hidden in libobs:
 * not EXPORT.
 *
 * obs_scene_add_internal() stays static here for the adapters that declare
 * it: obs-scene-add-fields.c.h, obs-scene-insert-group-fields.c.h,
 * obs-sceneitem-group-ungroup-fields.c.h and obs-scene-load-fields.c.h. The C
 * reference's obs-scenes-add-internal-entry.c.h gives the original the same
 * symbol. */
struct obs_scene_add_internal_ctx {
	pthread_mutex_t mutex;
};

obs_sceneitem_t *obs_scene_add_internal_run(struct obs_scene_add_internal_ctx *ctx, obs_scene_t *scene,
					    obs_source_t *source, obs_sceneitem_t *insert_after, int64_t id);

uint64_t obs_scene_add_internal_now(void);
obs_source_t *obs_scene_add_internal_get_ref(obs_source_t *source);
void obs_scene_add_internal_log_null_source(void);
bool obs_scene_add_internal_source_removed(const obs_source_t *source);
void obs_scene_add_internal_log_removed_source(void);
bool obs_scene_add_internal_mutex_init(struct obs_scene_add_internal_ctx *ctx);
void obs_scene_add_internal_log_mutex_failed(void);
obs_source_t *obs_scene_add_internal_scene_source(const obs_scene_t *scene);
bool obs_scene_add_internal_add_active_child(obs_source_t *parent, obs_source_t *child);
void obs_scene_add_internal_log_recursion(void);
void obs_scene_add_internal_mutex_destroy(struct obs_scene_add_internal_ctx *ctx);
void obs_scene_add_internal_source_release(obs_source_t *source);
void obs_scene_add_internal_assign_next_id(obs_scene_t *scene, obs_sceneitem_t *item);
obs_sceneitem_t *obs_scene_add_internal_item_alloc(struct obs_scene_add_internal_ctx *ctx, obs_scene_t *scene,
						   obs_source_t *source, int64_t id);
const char *obs_scene_add_internal_source_id(const obs_source_t *source);
void obs_scene_add_internal_set_kind(obs_sceneitem_t *item, bool is_group, bool is_scene);
bool obs_scene_add_internal_scene_absolute(const obs_scene_t *scene);
void obs_scene_add_internal_set_absolute(obs_sceneitem_t *item, bool absolute);
void obs_scene_add_internal_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y);
void obs_scene_add_internal_set_scale_ref(obs_sceneitem_t *item, float x, float y);
void obs_scene_add_internal_pos_from_absolute(obs_sceneitem_t *item);
void obs_scene_add_internal_pos_convert(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
bool obs_scene_add_internal_source_has_audio(obs_source_t *source);
void obs_scene_add_internal_set_visible(obs_sceneitem_t *item, bool visible);
void obs_scene_add_internal_push_show_action(obs_sceneitem_t *item, uint64_t timestamp);
void obs_scene_add_internal_full_lock(obs_scene_t *scene);
void obs_scene_add_internal_full_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_add_internal_first_item(const obs_scene_t *scene);
void obs_scene_add_internal_set_first_item(obs_scene_t *scene, obs_sceneitem_t *item);
obs_sceneitem_t *obs_scene_add_internal_next(const obs_sceneitem_t *item);
void obs_scene_add_internal_set_next(obs_sceneitem_t *item, obs_sceneitem_t *next);
void obs_scene_add_internal_set_prev(obs_sceneitem_t *item, obs_sceneitem_t *prev);
bool obs_scene_add_internal_scene_private(const obs_scene_t *scene);
const char *obs_scene_add_internal_source_name(const obs_source_t *source);
void obs_scene_add_internal_init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name);
void obs_scene_add_internal_connect_rename(obs_source_t *source, obs_sceneitem_t *item);
signal_callback_t obs_scene_add_internal_renamed_handler(void);

static obs_sceneitem_t *obs_scene_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					       int64_t id)
{
	struct obs_scene_add_internal_ctx ctx;
	return obs_scene_add_internal_run(&ctx, scene, source, insert_after, id);
}

uint64_t obs_scene_add_internal_now(void)
{
	return os_gettime_ns();
}

obs_source_t *obs_scene_add_internal_get_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

void obs_scene_add_internal_log_null_source(void)
{
	blog(LOG_ERROR, "Tried to add a NULL source to a scene");
}

bool obs_scene_add_internal_source_removed(const obs_source_t *source)
{
	return os_atomic_load_bool(&source->removed);
}

void obs_scene_add_internal_log_removed_source(void)
{
	blog(LOG_WARNING, "Tried to add a removed source to a scene");
}

bool obs_scene_add_internal_mutex_init(struct obs_scene_add_internal_ctx *ctx)
{
	return pthread_mutex_init(&ctx->mutex, NULL) == 0;
}

void obs_scene_add_internal_log_mutex_failed(void)
{
	blog(LOG_WARNING, "Failed to create scene item mutex");
}

obs_source_t *obs_scene_add_internal_scene_source(const obs_scene_t *scene)
{
	return scene->source;
}

bool obs_scene_add_internal_add_active_child(obs_source_t *parent, obs_source_t *child)
{
	return obs_source_add_active_child(parent, child);
}

void obs_scene_add_internal_log_recursion(void)
{
	blog(LOG_WARNING, "Failed to add source to scene due to "
			  "infinite source recursion");
}

void obs_scene_add_internal_mutex_destroy(struct obs_scene_add_internal_ctx *ctx)
{
	pthread_mutex_destroy(&ctx->mutex);
}

void obs_scene_add_internal_source_release(obs_source_t *source)
{
	obs_source_release(source);
}

void obs_scene_add_internal_assign_next_id(obs_scene_t *scene, obs_sceneitem_t *item)
{
	item->id = ++scene->id_counter;
}

/* The original's plain defaults, in its order; is_group, is_scene, the
 * coordinate mode, the scale reference, the position and the visibility are
 * set by their own steps. The Rust caller gives the item its state (#7704),
 * which sets user_visible and active_refs. */
obs_sceneitem_t *obs_scene_add_internal_item_alloc(struct obs_scene_add_internal_ctx *ctx, obs_scene_t *scene,
						   obs_source_t *source, int64_t id)
{
	struct obs_scene_item *item = bzalloc(sizeof(struct obs_scene_item));
	item->source = source;
	item->id = id;
	item->parent = scene;
	/* The scene's, and one for the caller of obs_scene_add_internal(), who
	 * releases it (#7740). */
	item->ref = 2;
	item->align = OBS_ALIGN_TOP | OBS_ALIGN_LEFT;
	item->actions_mutex = ctx->mutex;
	item->locked = false;
	item->private_settings = obs_data_create();
	item->toggle_visibility = OBS_INVALID_HOTKEY_PAIR_ID;
	vec2_set(&item->scale, 1.0f, 1.0f);
	matrix4_identity(&item->draw_transform);
	matrix4_identity(&item->box_transform);
	return item;
}

const char *obs_scene_add_internal_source_id(const obs_source_t *source)
{
	return source->info.id;
}

void obs_scene_add_internal_set_kind(obs_sceneitem_t *item, bool is_group, bool is_scene)
{
	item->is_group = is_group;
	item->is_scene = is_scene;
}

bool obs_scene_add_internal_scene_absolute(const obs_scene_t *scene)
{
	return scene->absolute_coordinates;
}

void obs_scene_add_internal_set_absolute(obs_sceneitem_t *item, bool absolute)
{
	item->absolute_coordinates = absolute;
}

void obs_scene_add_internal_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	get_scene_dimensions(item, x, y);
}

void obs_scene_add_internal_set_scale_ref(obs_sceneitem_t *item, float x, float y)
{
	item->scale_ref.x = x;
	item->scale_ref.y = y;
}

void obs_scene_add_internal_pos_from_absolute(obs_sceneitem_t *item)
{
	pos_from_absolute(&item->pos, &item->pos, item);
}

/* pos_from_absolute() itself, for the C reference's original. */
void obs_scene_add_internal_pos_convert(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_from_absolute(dst, v, item);
}

bool obs_scene_add_internal_source_has_audio(obs_source_t *source)
{
	return source_has_audio(source);
}

void obs_scene_add_internal_set_visible(obs_sceneitem_t *item, bool visible)
{
	os_atomic_set_bool(&item->visible, visible);
}

void obs_scene_add_internal_push_show_action(obs_sceneitem_t *item, uint64_t timestamp)
{
	struct item_action action = {.visible = true, .timestamp = timestamp};
	da_push_back(item->audio_actions, &action);
}

void obs_scene_add_internal_full_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_add_internal_full_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

obs_sceneitem_t *obs_scene_add_internal_first_item(const obs_scene_t *scene)
{
	return scene->first_item;
}

void obs_scene_add_internal_set_first_item(obs_scene_t *scene, obs_sceneitem_t *item)
{
	scene->first_item = item;
}

obs_sceneitem_t *obs_scene_add_internal_next(const obs_sceneitem_t *item)
{
	return item->next;
}

void obs_scene_add_internal_set_next(obs_sceneitem_t *item, obs_sceneitem_t *next)
{
	item->next = next;
}

void obs_scene_add_internal_set_prev(obs_sceneitem_t *item, obs_sceneitem_t *prev)
{
	item->prev = prev;
}

bool obs_scene_add_internal_scene_private(const obs_scene_t *scene)
{
	return scene->source->context.private;
}

const char *obs_scene_add_internal_source_name(const obs_source_t *source)
{
	return obs_source_get_name(source);
}

void obs_scene_add_internal_init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	init_hotkeys(scene, item, name);
}

void obs_scene_add_internal_connect_rename(obs_source_t *source, obs_sceneitem_t *item)
{
	signal_handler_connect(obs_source_get_signal_handler(source), "rename", obs_sceneitem_hotkey_renamed, item);
}

/* For the C reference's original, which connects the same handler, so
 * obs_sceneitem_release() disconnects it either way. */
signal_callback_t obs_scene_add_internal_renamed_handler(void)
{
	return obs_sceneitem_hotkey_renamed;
}
