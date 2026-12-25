#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust canvas lifecycle (obs-canvas-lifecycle.c.h,
 * obs-canvas-public-constructors.c.h and obs-canvas-save-load.c.h). The
 * canvas layout, its context, the view, the mix and its list, the source list
 * and its mutex, the tables, the signal arrays, the allocations and the log
 * stay in C; Rust decides when each is used, in the original's order. As in
 * the original, a NULL canvas is outside the valid domain. */

/* The signals obs_canvas_create_internal() adds to every canvas. */
static const char *canvas_lifecycle_signals[] = {
	"void destroy(ptr canvas)",
	"void remove(ptr canvas)",
	"void video_reset(ptr canvas)",

	"void source_add(ptr canvas, ptr source)",
	"void source_remove(ptr canvas, ptr source)",
	"void source_rename(ptr source, string new_name, string prev_name)",

	"void rename(ptr source, string new_name, string prev_name)",

	"void channel_change(ptr canvas, int channel, in out ptr source, ptr prev_source)",

	NULL,
};

/* The primary canvas has static name/uuid. */
static const char *canvas_lifecycle_main_name = "Main";
static const char *canvas_lifecycle_main_uuid = "6c69626f-6273-4c00-9d88-c5136d61696e";

void *obs_canvas_lifecycle_alloc(void);
void *obs_canvas_lifecycle_alloc(void)
{
	return bzalloc(sizeof(struct obs_canvas));
}

void obs_canvas_lifecycle_free(void *canvas);
void obs_canvas_lifecycle_free(void *canvas)
{
	bfree(canvas);
}

void obs_canvas_lifecycle_set_flags(obs_canvas_t *canvas, uint32_t flags);
void obs_canvas_lifecycle_set_flags(obs_canvas_t *canvas, uint32_t flags)
{
	canvas->flags = flags;
}

bool obs_canvas_lifecycle_context_init(obs_canvas_t *canvas, const char *name, const char *uuid, bool private);
bool obs_canvas_lifecycle_context_init(obs_canvas_t *canvas, const char *name, const char *uuid, bool private)
{
	return obs_context_data_init(&canvas->context, OBS_OBJ_TYPE_CANVAS, NULL, name, uuid, NULL, private);
}

void obs_canvas_lifecycle_context_free(obs_canvas_t *canvas);
void obs_canvas_lifecycle_context_free(obs_canvas_t *canvas)
{
	obs_context_data_free(&canvas->context);
}

bool obs_canvas_lifecycle_add_signals(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_add_signals(obs_canvas_t *canvas)
{
	return signal_handler_add_array(canvas->context.signals, canvas_lifecycle_signals);
}

bool obs_canvas_lifecycle_init_mutex(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_init_mutex(obs_canvas_t *canvas)
{
	return pthread_mutex_init_recursive(&canvas->sources_mutex) == 0;
}

void obs_canvas_lifecycle_view_init(obs_canvas_t *canvas, bool main_view);
void obs_canvas_lifecycle_view_init(obs_canvas_t *canvas, bool main_view)
{
	obs_view_init(&canvas->view, main_view ? MAIN_VIEW : AUX_VIEW);
}

void obs_canvas_lifecycle_init_control(obs_canvas_t *canvas);
void obs_canvas_lifecycle_init_control(obs_canvas_t *canvas)
{
	obs_context_init_control(&canvas->context, canvas, (obs_destroy_cb)obs_canvas_destroy);
}

void obs_canvas_lifecycle_store_info(obs_canvas_t *canvas, const struct obs_video_info *ovi);
void obs_canvas_lifecycle_store_info(obs_canvas_t *canvas, const struct obs_video_info *ovi)
{
	canvas->ovi = *ovi;
}

void obs_canvas_lifecycle_create_mix(obs_canvas_t *canvas);
void obs_canvas_lifecycle_create_mix(obs_canvas_t *canvas)
{
	canvas->mix = obs_create_video_mix(&canvas->ovi);
	if (canvas->mix) {
		canvas->mix->view = &canvas->view;
		canvas->mix->mix_audio = obs_canvas_rules_mix_audio(obs_canvas_get_flags(canvas));

		pthread_mutex_lock(&obs->video.mixes_mutex);
		da_push_back(obs->video.mixes, &canvas->mix);
		pthread_mutex_unlock(&obs->video.mixes_mutex);
	}
}

void obs_canvas_lifecycle_insert_uuid(obs_canvas_t *canvas);
void obs_canvas_lifecycle_insert_uuid(obs_canvas_t *canvas)
{
	obs_context_data_insert_uuid(&canvas->context, &obs->data.canvases_mutex, &obs->data.canvases);
}

void obs_canvas_lifecycle_insert_name(obs_canvas_t *canvas);
void obs_canvas_lifecycle_insert_name(obs_canvas_t *canvas)
{
	obs_context_data_insert_name(&canvas->context, &obs->data.canvases_mutex, &obs->data.named_canvases);
}

void obs_canvas_lifecycle_signal_create(obs_canvas_t *canvas);
void obs_canvas_lifecycle_signal_create(obs_canvas_t *canvas)
{
	canvas_dosignal(canvas, "canvas_create", NULL);
}

void obs_canvas_lifecycle_log_created(obs_canvas_t *canvas, bool private);
void obs_canvas_lifecycle_log_created(obs_canvas_t *canvas, bool private)
{
	blog(LOG_DEBUG, "%scanvas '%s' (%s) created", private ? "private " : "", canvas->context.name,
	     canvas->context.uuid);
}

void obs_canvas_lifecycle_signal_destroy(obs_canvas_t *canvas);
void obs_canvas_lifecycle_signal_destroy(obs_canvas_t *canvas)
{
	canvas_dosignal(canvas, "canvas_destroy", "destroy");
}

void obs_canvas_lifecycle_clear_mix(obs_canvas_t *canvas);
void obs_canvas_lifecycle_clear_mix(obs_canvas_t *canvas)
{
	obs_canvas_clear_mix(canvas);
}

/* Defined in obs.c.h; as in obs-task-queue-fields.c.h. */
extern THREAD_LOCAL bool is_graphics_thread;
extern THREAD_LOCAL bool is_audio_thread;

/* The two threads that call sources while they hold mixes_mutex. */
bool obs_canvas_lifecycle_on_media_thread(void);
bool obs_canvas_lifecycle_on_media_thread(void)
{
	return is_graphics_thread || is_audio_thread;
}

/* Whether any thread holds mixes_mutex, the caller included. */
bool obs_canvas_lifecycle_mixes_held(void);
bool obs_canvas_lifecycle_mixes_held(void)
{
	if (pthread_mutex_trylock(&obs->video.mixes_mutex) != 0)
		return true;
	pthread_mutex_unlock(&obs->video.mixes_mutex);
	return false;
}

bool obs_canvas_lifecycle_queue_destroy(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_queue_destroy(obs_canvas_t *canvas)
{
	return os_task_queue_queue_task(obs->destruction_task_thread, (os_task_t)obs_canvas_destroy, canvas);
}

void obs_canvas_lifecycle_lock_sources(obs_canvas_t *canvas);
void obs_canvas_lifecycle_lock_sources(obs_canvas_t *canvas)
{
	pthread_mutex_lock(&canvas->sources_mutex);
}

void obs_canvas_lifecycle_unlock_sources(obs_canvas_t *canvas);
void obs_canvas_lifecycle_unlock_sources(obs_canvas_t *canvas)
{
	pthread_mutex_unlock(&canvas->sources_mutex);
}

void *obs_canvas_lifecycle_source_head(obs_canvas_t *canvas);
void *obs_canvas_lifecycle_source_head(obs_canvas_t *canvas)
{
	return canvas->sources;
}

void obs_canvas_lifecycle_hash_clear_sources(obs_canvas_t *canvas);
void obs_canvas_lifecycle_hash_clear_sources(obs_canvas_t *canvas)
{
	struct obs_context_data *head = (struct obs_context_data *)canvas->sources;

	HASH_CLEAR(hh, *(struct obs_context_data **)&canvas->sources);
	/* The table's names are gone and its head may be freed and reused:
	 * drop that table's unique-name hints (#6515, #7778). A NULL head is
	 * an empty table, which has no hints to drop. */
	if (head) {
		obs_context_name_hints_forget(head);
	}
}

void *obs_canvas_lifecycle_source_next(void *source);
void *obs_canvas_lifecycle_source_next(void *source)
{
	return ((obs_source_t *)source)->context.hh.next;
}

bool obs_canvas_lifecycle_source_waits_on_canvas(void *source, const obs_canvas_t *canvas);
bool obs_canvas_lifecycle_source_waits_on_canvas(void *source, const obs_canvas_t *canvas)
{
	return ((obs_source_t *)source)->context.mutex == &canvas->sources_mutex;
}

void obs_canvas_lifecycle_source_wait_on_global(void *source);
void obs_canvas_lifecycle_source_wait_on_global(void *source)
{
	((obs_source_t *)source)->context.mutex = &obs->data.sources_mutex;
}

/* The source is out of the canvas's list. A source being destroyed on another
 * thread stops looking for the canvas once it sees this
 * (obs_canvas_source_list_leave_dying(), #7744), and can then be freed. */
void obs_canvas_lifecycle_source_unlisted(void *source);
void obs_canvas_lifecycle_source_unlisted(void *source)
{
	pthread_mutex_t *link = obs_source_canvas_link_mutex(source);

	pthread_mutex_lock(link);
	((obs_source_t *)source)->context.hh.tbl = NULL;
	pthread_mutex_unlock(link);
}

bool obs_canvas_lifecycle_source_is_scene(void *source);
bool obs_canvas_lifecycle_source_is_scene(void *source)
{
	return obs_source_is_scene(source);
}

void obs_canvas_lifecycle_source_release(void *source);
void obs_canvas_lifecycle_source_release(void *source)
{
	obs_source_release(source);
}

void obs_canvas_lifecycle_remove_uuid(obs_canvas_t *canvas);
void obs_canvas_lifecycle_remove_uuid(obs_canvas_t *canvas)
{
	obs_context_data_remove_uuid(&canvas->context, &obs->data.canvases_mutex, &obs->data.canvases);
}

bool obs_canvas_lifecycle_is_private(const obs_canvas_t *canvas);
bool obs_canvas_lifecycle_is_private(const obs_canvas_t *canvas)
{
	return canvas->context.private;
}

void obs_canvas_lifecycle_remove_name(obs_canvas_t *canvas);
void obs_canvas_lifecycle_remove_name(obs_canvas_t *canvas)
{
	obs_context_data_remove_name(&canvas->context, &obs->data.canvases_mutex, &obs->data.named_canvases);
}

void obs_canvas_lifecycle_log_destroyed(obs_canvas_t *canvas);
void obs_canvas_lifecycle_log_destroyed(obs_canvas_t *canvas)
{
	blog(LOG_DEBUG, "%scanvas '%s' (%s) destroyed", canvas->context.private ? "private " : "", canvas->context.name,
	     canvas->context.uuid);
}

void obs_canvas_lifecycle_destroy_mutex(obs_canvas_t *canvas);
void obs_canvas_lifecycle_destroy_mutex(obs_canvas_t *canvas)
{
	pthread_mutex_destroy(&canvas->sources_mutex);
}

void obs_canvas_lifecycle_view_free(obs_canvas_t *canvas);
void obs_canvas_lifecycle_view_free(obs_canvas_t *canvas)
{
	obs_view_free(&canvas->view);
}

void obs_canvas_lifecycle_signal_video_reset(obs_canvas_t *canvas);
void obs_canvas_lifecycle_signal_video_reset(obs_canvas_t *canvas)
{
	canvas_dosignal(canvas, "canvas_video_reset", "video_reset");
}

bool obs_canvas_lifecycle_has_mix(const obs_canvas_t *canvas);
bool obs_canvas_lifecycle_has_mix(const obs_canvas_t *canvas)
{
	return canvas->mix != NULL;
}

void *obs_canvas_lifecycle_data_create(void);
void *obs_canvas_lifecycle_data_create(void)
{
	return obs_data_create();
}

void obs_canvas_lifecycle_save_name(obs_canvas_t *canvas, obs_data_t *data);
void obs_canvas_lifecycle_save_name(obs_canvas_t *canvas, obs_data_t *data)
{
	obs_data_set_string(data, "name", canvas->context.name);
}

void obs_canvas_lifecycle_save_uuid(obs_canvas_t *canvas, obs_data_t *data);
void obs_canvas_lifecycle_save_uuid(obs_canvas_t *canvas, obs_data_t *data)
{
	obs_data_set_string(data, "uuid", canvas->context.uuid);
}

void obs_canvas_lifecycle_save_private(obs_canvas_t *canvas, obs_data_t *data);
void obs_canvas_lifecycle_save_private(obs_canvas_t *canvas, obs_data_t *data)
{
	obs_data_set_bool(data, "private", canvas->context.private);
}

void obs_canvas_lifecycle_save_flags(obs_canvas_t *canvas, obs_data_t *data);
void obs_canvas_lifecycle_save_flags(obs_canvas_t *canvas, obs_data_t *data)
{
	obs_data_set_int(data, "flags", obs_canvas_get_flags(canvas));
}

const char *obs_canvas_lifecycle_load_name(obs_data_t *data);
const char *obs_canvas_lifecycle_load_name(obs_data_t *data)
{
	return obs_data_get_string(data, "name");
}

const char *obs_canvas_lifecycle_load_uuid(obs_data_t *data);
const char *obs_canvas_lifecycle_load_uuid(obs_data_t *data)
{
	return obs_data_get_string(data, "uuid");
}

bool obs_canvas_lifecycle_load_private(obs_data_t *data);
bool obs_canvas_lifecycle_load_private(obs_data_t *data)
{
	return obs_data_get_bool(data, "private");
}

long long obs_canvas_lifecycle_load_flags(obs_data_t *data);
long long obs_canvas_lifecycle_load_flags(obs_data_t *data)
{
	return obs_data_get_int(data, "flags");
}

const char *obs_canvas_lifecycle_main_name(void);
const char *obs_canvas_lifecycle_main_name(void)
{
	return canvas_lifecycle_main_name;
}

const char *obs_canvas_lifecycle_main_uuid(void);
const char *obs_canvas_lifecycle_main_uuid(void)
{
	return canvas_lifecycle_main_uuid;
}
