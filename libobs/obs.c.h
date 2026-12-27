/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

extern char *find_libobs_data_file(const char *file);

static void obs_free_render_textures(struct obs_core_video_mix *video);

static inline struct obs_video_output_plan video_mix_plan(const struct video_output_info *info)
{
	return obs_video_output_plan(info->format, info->colorspace, info->width, info->height);
}

/* The GPU conversion and texture setup of a video mix (#6462): the decisions
 * are the obs-core crate's; obs-video-gpu-conversion.c.h keeps the C
 * reference. */
bool obs_init_gpu_conversion(struct obs_core_video_mix *video);
bool obs_init_gpu_copy_surfaces(struct obs_core_video_mix *video, size_t i);
bool obs_init_textures(struct obs_core_video_mix *video);

bool restore_canvases(void)
{
	bool success = true;
	/* Released after the unlock: the last one destroys the canvas. */
	DARRAY(obs_canvas_t *) canvases;
	da_init(canvases);

	pthread_mutex_lock(&obs->data.canvases_mutex);
	struct obs_context_data *ctx, *tmp;
	HASH_ITER (hh_uuid, (struct obs_context_data *)obs->data.canvases, ctx, tmp) {
		obs_canvas_t *canvas = (obs_canvas_t *)ctx;
		if (obs_canvas_get_flags(canvas) & MAIN)
			continue;
		if (!obs_canvas_has_valid_video_info(canvas))
			continue;
		/* A canvas that is being destroyed must not get a new mix: it
		 * may have dropped its mix for good already (#7847). */
		if (!obs_canvas_get_ref(canvas))
			continue;
		da_push_back(canvases, &canvas);

		if (!obs_canvas_reset_video_internal(canvas, &canvas->ovi)) {
			blog(LOG_ERROR, "Failed restoring video mix for canvas '%s'", canvas->context.name);
			success = false;
		}
	}
	pthread_mutex_unlock(&obs->data.canvases_mutex);

	for (size_t i = 0; i < canvases.num; i++)
		obs_canvas_release(canvases.array[i]);
	da_free(canvases);

	return success;
}

static void obs_free_render_textures(struct obs_core_video_mix *video)
{
	if (!obs->video.graphics)
		return;

	gs_enter_context(obs->video.graphics);

	for (size_t c = 0; c < NUM_CHANNELS; c++) {
		if (video->mapped_surfaces[c]) {
			gs_stagesurface_unmap(video->mapped_surfaces[c]);
			video->mapped_surfaces[c] = NULL;
		}
	}

	for (size_t i = 0; i < NUM_TEXTURES; i++) {
		for (size_t c = 0; c < NUM_CHANNELS; c++) {
			if (video->copy_surfaces[i][c]) {
				gs_stagesurface_destroy(video->copy_surfaces[i][c]);
				video->copy_surfaces[i][c] = NULL;
			}

			video->active_copy_surfaces[i][c] = NULL;
		}
		if (video->copy_surfaces_encode[i]) {
			gs_stagesurface_destroy(video->copy_surfaces_encode[i]);
			video->copy_surfaces_encode[i] = NULL;
		}
	}

	gs_texture_destroy(video->backdrop_texture);
	video->backdrop_texture = NULL;
	gs_texture_destroy(video->render_texture);

	for (size_t c = 0; c < NUM_CHANNELS; c++) {
		if (video->convert_textures[c]) {
			gs_texture_destroy(video->convert_textures[c]);
			video->convert_textures[c] = NULL;
		}
		if (video->convert_textures_encode[c]) {
			gs_texture_destroy(video->convert_textures_encode[c]);
			video->convert_textures_encode[c] = NULL;
		}
	}

	gs_texture_destroy(video->output_texture);
	gs_texture_destroy(video->lanczos_temp_texture);
	video->render_texture = NULL;
	video->output_texture = NULL;
	video->lanczos_temp_texture = NULL;

	gs_leave_context();
}

/* obs_free_video_mix(), obs_free_video() and obs_free_graphics() live in
 * obs-video-free.c.h, declared by its private header; obs_free_render_textures()
 * stays below. */

void obs_main_view_free(struct obs_view *view);
void obs_main_view_free(struct obs_view *view)
{
	if (!view)
		return;

	for (size_t i = 0; i < MAX_CHANNELS; i++)
		obs_source_release(obs_view_channel(view, i));

	obs_view_clear_channels(view);
	obs_view_mutex_destroy(view);
	/* The hybrid's ViewState is Rust-owned (#6149): free it here too, so a
	 * caller that bfree()s the main view after this cannot leak or dangle
	 * it. The C reference has no state and frees nothing. */
	obs_view_state_free(view);
}

#define FREE_OBS_HASH_TABLE(handle, table, type)                                     \
	do {                                                                         \
		struct obs_context_data *ctx, *tmp;                                  \
		int unfreed = 0;                                                     \
		HASH_ITER (handle, *(struct obs_context_data **)table, ctx, tmp) {   \
			obs_##type##_destroy((obs_##type##_t *)ctx);                 \
			unfreed++;                                                   \
		}                                                                    \
		if (unfreed)                                                         \
			blog(LOG_INFO, "\t%d " #type "(s) were remaining", unfreed); \
	} while (false)

/* Destroy the objects that are left: first() is the next one, and a destroy
 * takes its object out of the list or registry that first() reads. */
#define FREE_OBS_REMAINING(type, first)                                              \
	do {                                                                         \
		obs_##type##_t *left;                                                \
		int unfreed = 0;                                                     \
		for (; (left = (obs_##type##_t *)(first)) != NULL; unfreed++)        \
			obs_##type##_destroy(left);                                  \
		if (unfreed)                                                         \
			blog(LOG_INFO, "\t%d " #type "(s) were remaining", unfreed); \
	} while (false)

/* As FREE_OBS_REMAINING, for an object with a control block. The destroy
 * frees the object but not its block: obs_##type##_release() gives back the
 * object's own reference on the block after the destroy, and the host never
 * released it. Hold the block over the destroy and give back both, as
 * obs_free_data() does for the sources the host left alive (#3364), so that
 * the block is freed unless the host still holds a weak reference.
 *
 * No destroy gives back the object's own reference: only a release does,
 * after the destroy. A service whose destroy defers (output still active)
 * left the table in that destroy, so the loop never meets it again. The own
 * reference is given back only while the block is not expired, as for the
 * sources below, in case a destroy drops the object's last strong
 * reference from inside it. */
#define FREE_OBS_REMAINING_CONTROLLED(type, first)                                   \
	do {                                                                         \
		obs_##type##_t *left;                                                \
		int unfreed = 0;                                                     \
		for (; (left = (obs_##type##_t *)(first)) != NULL; unfreed++) {      \
			obs_weak_##type##_t *control = obs_##type##_get_weak_##type(left); \
			obs_##type##_destroy(left);                                  \
			if (!obs_weak_object_expired((obs_weak_object_t *)control)) \
				obs_weak_##type##_release(control);                  \
			obs_weak_##type##_release(control);                          \
		}                                                                    \
		if (unfreed)                                                         \
			blog(LOG_INFO, "\t%d " #type "(s) were remaining", unfreed); \
	} while (false)

static void obs_free_sources(bool public_only)
{
	struct obs_context_data *left;
	uint64_t place = 0;
	int unfreed = 0;

	for (; (left = obs_source_registry_walk(public_only, &place)) != NULL; unfreed++)
		obs_source_destroy((obs_source_t *)left);
	if (unfreed)
		blog(LOG_INFO, "\t%d source(s) were remaining", unfreed);
}

static void obs_free_data(void)
{
	struct obs_core_data *data = &obs->data;

	data->valid = false;

	blog(LOG_INFO, "Freeing OBS context data");

	/* Free main canvas */
	obs_canvas_release(data->main_canvas);

	FREE_OBS_REMAINING_CONTROLLED(output, obs_context_registry_first(OBS_OBJ_TYPE_OUTPUT));
	FREE_OBS_REMAINING_CONTROLLED(encoder, obs_context_registry_first(OBS_OBJ_TYPE_ENCODER));
	FREE_OBS_REMAINING(display, data->first_display);
	FREE_OBS_REMAINING_CONTROLLED(service, obs_context_registry_first(OBS_OBJ_TYPE_SERVICE));

	/* Releasing the main canvas queued the destroy of the scenes it held,
	 * and their teardown releases the sources in their items. Let it run
	 * first, so that only the sources the host left alive stay in the
	 * tables (#3441). */
	while (os_task_queue_wait(obs->destruction_task_thread))
		;

	obs_shutdown_detach_scene_items(data);

	/* Hold the control block of each source left alive: a deferred destroy
	 * started below (a scene the host left alive releasing its items) can
	 * drop a source's last strong reference and free the block. */
	DARRAY(obs_weak_source_t *) controls;
	da_init(controls);
	struct obs_context_data *alive;
	uint64_t place = 0;
	while ((alive = obs_source_registry_walk(false, &place)) != NULL) {
		obs_weak_source_t *control = obs_source_get_weak_source((obs_source_t *)alive);
		da_push_back(controls, &control);
	}

	obs_free_sources(true);
	obs_free_sources(false);
	FREE_OBS_HASH_TABLE(hh, &data->named_canvases, canvas);
	FREE_OBS_HASH_TABLE(hh_uuid, &data->canvases, canvas);

	while (os_task_queue_wait(obs->destruction_task_thread))
		;

	/* Give back the reference each source held on its control block, as
	 * obs_source_release() does, unless a deferred destroy dropped the
	 * source's last strong reference and gave it back already; then the
	 * hold. A weak reference the host still holds keeps the block until
	 * the host releases it (#3364). */
	for (size_t i = 0; i < controls.num; i++) {
		obs_weak_source_t *control = controls.array[i];
		if (!obs_weak_source_expired(control))
			obs_weak_source_release(control);
		obs_weak_source_release(control);
	}
	da_free(controls);

	pthread_mutex_destroy(&data->sources_mutex);
	pthread_mutex_destroy(&data->audio_sources_mutex);
	pthread_mutex_destroy(&data->displays_mutex);
	pthread_mutex_destroy(&data->outputs_mutex);
	pthread_mutex_destroy(&data->encoders_mutex);
	pthread_mutex_destroy(&data->services_mutex);
	pthread_mutex_destroy(&data->draw_callbacks_mutex);
	pthread_mutex_destroy(&data->canvases_mutex);
	da_free(data->draw_callbacks);
	da_free(data->rendered_callbacks);
	da_free(data->tick_callbacks);
	obs_data_release(data->private_data);

	for (size_t i = 0; i < data->protocols.num; i++)
		bfree(data->protocols.array[i]);
	da_free(data->protocols);
	da_free(data->sources_to_tick);
}

static const char *obs_signals[] = {
	"void source_create(ptr source)",
	"void source_create_canvas(ptr source, ptr canvas)",
	"void source_destroy(ptr source)",
	"void source_remove(ptr source)",
	"void source_update(ptr source)",
	"void source_save(ptr source)",
	"void source_load(ptr source)",
	"void source_activate(ptr source)",
	"void source_deactivate(ptr source)",
	"void source_show(ptr source)",
	"void source_hide(ptr source)",
	"void source_audio_activate(ptr source)",
	"void source_audio_deactivate(ptr source)",
	"void source_filter_add(ptr source, ptr filter)",
	"void source_filter_remove(ptr source, ptr filter)",
	"void source_rename(ptr source, string new_name, string prev_name)",
	"void source_volume(ptr source, in out float volume)",
	"void source_volume_level(ptr source, float level, float magnitude, float peak)",
	"void source_transition_start(ptr source)",
	"void source_transition_video_stop(ptr source)",
	"void source_transition_stop(ptr source)",

	"void channel_change(int channel, in out ptr source, ptr prev_source)",

	"void hotkey_layout_change()",
	"void hotkey_register(ptr hotkey)",
	"void hotkey_unregister(ptr hotkey)",
	"void hotkey_bindings_changed(ptr hotkey)",
	"void hotkey_background_press_changed(bool enabled)",
	"void hotkey_background_status_changed()",
	"void hotkey_background_probe(string id)",

	"void canvas_create(ptr canvas)",
	"void canvas_remove(ptr canvas)",
	"void canvas_destroy(ptr canvas)",
	"void canvas_video_reset(ptr canvas)",
	"void canvas_rename(ptr canvas, string new_name, string prev_name)",

	"void core_video_release()",
	"void video_reset()",
	/* A timed source profiler run ended (#5939) */
	"void source_profiler_run_finished()",

	NULL,
};

/* The source profiler's run procs on the global proc handler (#5939), for
 * obs-websocket vendor requests, obs-mcp and the frontend. The calldata seam
 * is the obs-core crate's (#6460); obs-source-profiler-procs.c.h keeps the C
 * reference. */
void add_source_profiler_procs(proc_handler_t *procs);

/* How many obs_load_sources() calls this thread is inside. Per thread: a
 * load creates its sources on its caller's thread, so a source created on
 * another thread meanwhile (obs-websocket CreateInput) is not part of it
 * (#6676). */
static THREAD_LOCAL long sources_loading;

void obs_sources_loading_enter(void)
{
	sources_loading++;
}

void obs_sources_loading_exit(void)
{
	sources_loading--;
}

/* "void sources_loading(out bool loading)": true while obs_load_sources() is
 * creating its sources on the calling thread. An Image source decodes its
 * picture in the background only then; one created at runtime decodes at
 * once (#6084). */
static void proc_sources_loading(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	calldata_set_bool(cd, "loading", sources_loading > 0);
}

static void proc_enable_backdrop(void *data, calldata_t *cd)
{
	UNUSED_PARAMETER(data);
	obs_source_t *source = calldata_ptr(cd, "source");
	if (source && source->info.type == OBS_SOURCE_TYPE_INPUT)
		os_atomic_store_bool(&source->backdrop_enabled, calldata_bool(cd, "enabled"));
}

static inline bool obs_init_handlers(void)
{
	obs->signals = signal_handler_create();
	if (!obs->signals)
		return false;

	obs->procs = proc_handler_create();
	if (!obs->procs)
		return false;
	add_source_profiler_procs(obs->procs);
	proc_handler_add(obs->procs, "void obs_rust_enable_backdrop_v1(ptr source, bool enabled)", proc_enable_backdrop,
			 NULL);
	proc_handler_add(obs->procs, "void sources_loading(out bool loading)", proc_sources_loading, NULL);

	return signal_handler_add_array(obs->signals, obs_signals);
}

extern const struct obs_source_info scene_info;
extern const struct obs_source_info group_info;

static const char *submix_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "Audio line (internal use only)";
}

const struct obs_source_info audio_line_info = {
	.id = "audio_line",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO | OBS_SOURCE_CAP_DISABLED | OBS_SOURCE_SUBMIX,
	.get_name = submix_name,
};

extern void log_system_info(void);

static bool obs_init(const char *locale, const char *module_config_path, profiler_name_store_t *store)
{
	obs = bzalloc(sizeof(struct obs_core));
	if (obs_video_stats_init(&obs->video.stats) != 0) {
		blog(LOG_ERROR, "Failed to initialize video statistics mutex");
		bfree(obs);
		obs = NULL;
		return false;
	}

	pthread_mutex_init_value(&obs->audio.monitoring_mutex);
	pthread_mutex_init_value(&obs->audio.task_mutex);
	pthread_mutex_init_value(&obs->video.reset_mutex);
	pthread_mutex_init_value(&obs->video.task_mutex);
	pthread_mutex_init_value(&obs->video.encoder_group_mutex);
	pthread_mutex_init_value(&obs->video.mixes_mutex);

	/* The audio thread, task producers and encoders use these during a
	 * video reset, so they live as long as the core, not the video. */
	if (pthread_mutex_init_recursive(&obs->video.reset_mutex) != 0 ||
	    pthread_mutex_init(&obs->video.task_mutex, NULL) != 0 ||
	    pthread_mutex_init(&obs->video.encoder_group_mutex, NULL) != 0 ||
	    pthread_mutex_init(&obs->video.mixes_mutex, NULL) != 0) {
		blog(LOG_ERROR, "obs_startup: failed to create the video core mutexes");
		return false;
	}

	obs->name_store_owned = !store;
	obs->name_store = store ? store : profiler_name_store_create();
	if (!obs->name_store) {
		blog(LOG_ERROR, "Couldn't create profiler name store");
		return false;
	}

	log_system_info();

	if (!obs_init_data()) {
		blog(LOG_ERROR, "obs_startup: obs_init_data failed");
		return false;
	}
	if (!obs_init_handlers()) {
		blog(LOG_ERROR, "obs_startup: obs_init_handlers failed");
		return false;
	}
	if (!obs_init_hotkeys()) {
		blog(LOG_ERROR, "obs_startup: obs_init_hotkeys failed");
		return false;
	}

	/* Create persistent main canvas. */
	obs->data.main_canvas = obs_create_main_canvas();
	if (!obs->data.main_canvas) {
		blog(LOG_ERROR, "obs_startup: obs_create_main_canvas failed");
		return false;
	}

	obs->destruction_task_thread = os_task_queue_create();
	if (!obs->destruction_task_thread) {
		blog(LOG_ERROR, "obs_startup: destruction task queue creation failed");
		return false;
	}
	/* Finish the worker's thread-name setup before returning from startup.
	 * On Windows it allocates and frees a temporary name through bmem, so
	 * letting it overlap callers makes bnum_allocs() snapshots unstable. */
	os_task_queue_wait(obs->destruction_task_thread);

	if (module_config_path)
		obs->module_config_path = bstrdup(module_config_path);
	obs->locale = bstrdup(locale);
	obs_register_source(&scene_info);
	obs_register_source(&group_info);
	obs_register_source(&audio_line_info);

	obs->core_modules_loaded = false;
	return true;
}

static const char *obs_startup_name = "obs_startup";
/* The source profiler for the properties field adapters (#6085) */
static const struct obs_settings_profiler_hook settings_profiler_hook = {source_profiler_measures_filters,
									 source_profiler_settings_call};

bool obs_startup(const char *locale, const char *module_config_path, profiler_name_store_t *store)
{
	bool success;

	profile_start(obs_startup_name);

	if (obs) {
		blog(LOG_WARNING, "Tried to call obs_startup more than once");
		return false;
	}

	obs_host_startup();
	obs_source_properties_fields_set_profiler(&settings_profiler_hook);
	obs_encoder_properties_fields_set_profiler(&settings_profiler_hook);
	obs_output_properties_fields_set_profiler(&settings_profiler_hook);

	success = obs_init(locale, module_config_path, store);
	profile_end(obs_startup_name);
	if (!success) {
		if (obs)
			obs_shutdown();
		else
			obs_host_shutdown();
	}

	return success;
}

/* Defined by obs-output-destroy-fields.c.h in core-output: the waits
 * obs_output_destroy() runs after its stop. */
void obs_output_destroy_entry_wait_stop_done(obs_output_t *output);
void obs_output_destroy_entry_wait_stopping(obs_output_t *output);
void obs_output_destroy_entry_join_end_data_capture(obs_output_t *output);
/* Until no destroy waits for a caller to leave its output (#7919). */
void obs_output_wait_left_to_users(void);
/* True, with an error logged, when the calling thread is inside an output:
 * its start, stop or a handler of its signals, or its end or reconnect thread
 * (#7878). */
bool obs_output_refuse_shutdown_inside(void);

/* An output still alive here was kept past its owner's release (a script
 * that never released obs_frontend_get_replay_buffer_output(), #7577).
 * obs_free_data() would force-stop it in its destroy, after stop_video() and
 * stop_audio(): a stop that ends on the next packet (the replay buffer's)
 * then waits forever, and a stop that ends disconnects its encoders from the
 * freed core audio. Stop it here instead, while the core still runs, and wait
 * as its destroy would: for every stop of it to end (an in-flight one
 * included), for the stopping event, and for the end-capture thread, which a
 * delayed output's stop signals the stopping event before it ends.
 * obs_output_shutdown_stop() decides under the output's stop ownership
 * whether anything is left to stop. A failed startup can shut down before
 * obs_init_data() made the output list. */
static void obs_shutdown_stop_outputs(void)
{
	struct obs_core_data *data = &obs->data;
	DARRAY(obs_output_t *) outputs;

	if (!data->valid)
		return;

	da_init(outputs);

	pthread_mutex_lock(&data->outputs_mutex);
	for (struct obs_context_data *output = obs_context_registry_first(OBS_OBJ_TYPE_OUTPUT); output;
	     output = obs_context_registry_next(output)) {
		obs_output_t *ref = obs_output_get_ref((obs_output_t *)output);
		if (ref)
			da_push_back(outputs, &ref);
	}
	pthread_mutex_unlock(&data->outputs_mutex);

	for (size_t i = 0; i < outputs.num; i++) {
		obs_output_t *output = outputs.array[i];
		if (output->valid)
			obs_output_shutdown_stop(output);
	}

	for (size_t i = 0; i < outputs.num; i++) {
		obs_output_t *output = outputs.array[i];
		obs_output_destroy_entry_wait_stop_done(output);
		obs_output_destroy_entry_wait_stopping(output);
		obs_output_destroy_entry_join_end_data_capture(output);
		obs_output_release(output);
	}

	/* An output whose last reference a handler released is destroyed on
	 * that queue (#7705, #7919), and needs video and audio too. */
	do
		obs_output_wait_left_to_users();
	while (os_task_queue_wait(obs->destruction_task_thread));

	da_free(outputs);
}

void obs_shutdown(void)
{
	struct obs_module *module;

	/* No core: never started, already shut down, or obs_startup() failed and
	 * shut down itself, while the caller's error path shuts down too
	 * (#1032). */
	if (!obs)
		return;

	/* From inside an output, for example its plugin's stop or a "stop"
	 * handler, the shutdown would wait for the stop it runs in, forever, and
	 * free the core under it after that. Refuse it before anything is torn
	 * down (#7878). */
	if (obs_output_refuse_shutdown_inside())
		return;

	/* A failed reset leaves no graphics thread. The destruction thread may
	 * wait for a graphics task, and is waited for next (#7953). */
	if (!obs->video.thread_initialized)
		obs_run_remaining_graphics_tasks();

	/* Destroying a scene queues the destruction of its items' sources
	 * behind the wait marker, so a single wait returns while nested scenes,
	 * groups and sources are still being destroyed. Wait until a pass
	 * processes nothing (the frontend does the same). */
	while (obs_wait_for_destroy_queue())
		;

	obs_shutdown_stop_outputs();

	stop_video();
	/* While the modules that queued them are still loaded. */
	obs_run_remaining_graphics_tasks();
	stop_audio();
	stop_hotkeys();

	module = obs->first_module;
	while (module) {
		struct obs_module *next = module->next;
		free_module(module);
		module = next;
	}
	obs->first_module = NULL;

	module = obs->first_disabled_module;
	while (module) {
		struct obs_module *next = module->next;
		free_module(module);
		module = next;
	}
	obs->first_disabled_module = NULL;

	obs_free_data();

	/* Sources still alive at shutdown are destroyed in obs_free_data() and
	 * read their type's registration (info.id, type_data), so free the
	 * registered types after it (#2017). */
	for (size_t i = 0; i < obs->source_types.num; i++) {
		struct obs_source_info *item = &obs->source_types.array[i];
		if (item->type_data && item->free_type_data)
			item->free_type_data(item->type_data);
		if (item->id)
			bfree((void *)(uintptr_t)item->id);
	}
	da_free(obs->source_types);

#define FREE_REGISTERED_TYPES(structure, list)                         \
	do {                                                           \
		for (size_t i = 0; i < list.num; i++) {                \
			struct structure *item = &list.array[i];       \
			if (item->type_data && item->free_type_data)   \
				item->free_type_data(item->type_data); \
		}                                                      \
		da_free(list);                                         \
	} while (false)

	FREE_REGISTERED_TYPES(obs_output_info, obs->output_types);
	FREE_REGISTERED_TYPES(obs_encoder_info, obs->encoder_types);
	FREE_REGISTERED_TYPES(obs_service_info, obs->service_types);

#undef FREE_REGISTERED_TYPES

	da_free(obs->input_types);
	da_free(obs->filter_types);
	da_free(obs->transition_types);

	obs_free_audio();
	obs_free_video();
	deque_free(&obs->video.tasks);
	obs_video_stats_destroy(&obs->video.stats);
	os_task_queue_destroy(obs->destruction_task_thread);
	obs_free_hotkeys();
	/* Its GPU timers need the graphics subsystem (#5892). */
	source_profiler_free();
	obs_free_graphics();
	pthread_mutex_destroy(&obs->video.mixes_mutex);
	pthread_mutex_destroy(&obs->video.encoder_group_mutex);
	pthread_mutex_destroy(&obs->video.task_mutex);
	pthread_mutex_destroy(&obs->video.reset_mutex);
	proc_handler_destroy(obs->procs);
	signal_handler_destroy(obs->signals);
	obs->procs = NULL;
	obs->signals = NULL;

	for (size_t i = 0; i < obs->module_paths.num; i++) {
		free_module_path(obs->module_paths.array + i);
	}
	da_free(obs->module_paths);

	for (size_t i = 0; i < obs->safe_modules.num; i++) {
		bfree(obs->safe_modules.array[i]);
	}
	da_free(obs->safe_modules);

	for (size_t i = 0; i < obs->disabled_modules.num; i++) {
		bfree(obs->disabled_modules.array[i]);
	}
	da_free(obs->disabled_modules);

	obs_source_owners_free();

	if (obs->name_store_owned)
		profiler_name_store_free(obs->name_store);

	bfree(obs->module_config_path);
	bfree(obs->locale);
	bfree(obs);
	obs = NULL;
	bfree(obs_core_cmdline_args_field()->argv);

	obs_host_shutdown();
}

/* obs_reset_video() and obs_reset_video_internal() live in
 * obs-video-reset.c.h; the steps they take stay where they were. */

_Static_assert(OBS_CORE_SETUP_RULES_VIDEO_GO == OBS_VIDEO_SUCCESS, "OBS_VIDEO_SUCCESS");
_Static_assert(OBS_CORE_SETUP_RULES_VIDEO_FAIL == OBS_VIDEO_FAIL, "OBS_VIDEO_FAIL");
_Static_assert(OBS_CORE_SETUP_RULES_VIDEO_INVALID_PARAM == OBS_VIDEO_INVALID_PARAM, "OBS_VIDEO_INVALID_PARAM");
_Static_assert(OBS_CORE_SETUP_RULES_VIDEO_CURRENTLY_ACTIVE == OBS_VIDEO_CURRENTLY_ACTIVE, "OBS_VIDEO_CURRENTLY_ACTIVE");

#ifndef SEC_TO_MSEC
#define SEC_TO_MSEC 1000
#endif

_Static_assert(OBS_CORE_SETUP_RULES_AUDIO_OUTPUT_FRAMES == AUDIO_OUTPUT_FRAMES, "AUDIO_OUTPUT_FRAMES");
_Static_assert(OBS_CORE_SETUP_RULES_SEC_TO_MSEC == SEC_TO_MSEC, "SEC_TO_MSEC");

/* get_context_by_uuid(), the two addref-safe helpers and the six context
 * getters are in obs-context-lookup.c.h; get_context_by_name() stays in
 * obs-context-name-lookup.h. */

/* ------------------------------------------------------------------------- */
/* task stuff                                                                */
/* The entry points (obs_in_task_thread, obs_queue_task and
 * obs_wait_for_destroy_queue) are in obs-task-queue.c.h. */

THREAD_LOCAL bool is_graphics_thread = false;
THREAD_LOCAL bool is_audio_thread = false;

void set_audio_thread(void *unused)
{
	is_audio_thread = true;
	UNUSED_PARAMETER(unused);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef FREE_OBS_HASH_TABLE
#undef FREE_OBS_REMAINING
#undef FREE_OBS_REMAINING_CONTROLLED
#undef OBS_SIZE_MIN
#undef OBS_SIZE_MAX
#undef SEC_TO_MSEC
