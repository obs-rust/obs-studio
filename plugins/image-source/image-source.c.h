#include "plugins/image-source/build/image-source.pch.h"

#define blog(log_level, format, ...) \
	blog(log_level, "[image_source: '%s'] " format, obs_source_get_name(context->source), ##__VA_ARGS__)

#define debug(format, ...) blog(LOG_DEBUG, format, ##__VA_ARGS__)
#define info(format, ...) blog(LOG_INFO, format, ##__VA_ARGS__)
#define warn(format, ...) blog(LOG_WARNING, format, ##__VA_ARGS__)

struct image_source {
	obs_source_t *source;

	char *file;
	bool persistent;
	bool is_slide;
	bool linear_alpha;
	struct image_file_version file_version;
	float update_time_elapsed;
	uint64_t last_time;
	bool active;
	bool restart_gif;
	volatile bool file_decoded;
	volatile bool texture_loaded;

	/* A scene's Image source decodes its picture on this thread, so
	 * loading a scene collection doesn't wait for every picture.
	 * decode_mutex guards decoding: show and hide can come from the UI
	 * thread while the video thread ticks. */
	pthread_mutex_t decode_mutex;
	pthread_t decode_thread;
	bool decoding;

	gs_image_file_ex_t image;

	/* What the size and color space callbacks report, on any thread. They
	 * do not read image: another thread may be decoding or freeing it
	 * (#7957). The size is 0 until the picture is decoded, the color space
	 * sRGB until it has a texture. */
	volatile long cx;
	volatile long cy;
	volatile long space;
};

static const char *image_source_get_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("ImageInput");
}

void image_source_preload_image(void *data);
void image_source_preload_image(void *data)
{
	struct image_source *context = data;
	if (os_atomic_load_bool(&context->file_decoded))
		return;

	image_file_version_get(context->file, &context->file_version);
	gs_image_file_ex_init(&context->image, context->file,
			      context->linear_alpha ? GS_IMAGE_ALPHA_PREMULTIPLY_SRGB : GS_IMAGE_ALPHA_PREMULTIPLY);
	os_atomic_set_long(&context->cx, (long)context->image.cx);
	os_atomic_set_long(&context->cy, (long)context->image.cy);
	os_atomic_set_bool(&context->file_decoded, true);
}

static void image_source_load_texture(void *data)
{
	struct image_source *context = data;
	if (os_atomic_load_bool(&context->texture_loaded))
		return;

	debug("loading texture '%s'", context->file);

	obs_enter_graphics();
	gs_image_file_ex_init_texture(&context->image);
	obs_leave_graphics();

	if (!context->image.loaded)
		warn("failed to load texture '%s'", context->file);
	if (context->image.texture)
		os_atomic_set_long(&context->space, (long)context->image.space);

	context->update_time_elapsed = 0;
	os_atomic_set_bool(&context->texture_loaded, true);
}

/* A slide (is_slide) the Image Slide Show is about to show: decoded and
 * with its texture now, not on its next tick. The caller makes sure no
 * image_source_preload_image() of it is still running. */

void image_source_ready_slide(void *data);
void image_source_ready_slide(void *data)
{
	struct image_source *context = data;

	image_source_preload_image(context);
	image_source_load_texture(context);
}

static void *image_source_decode_thread(void *data)
{
	struct image_source *context = data;
	os_set_thread_name("image_source: decode");
	image_source_preload_image(context);
	return NULL;
}

/* Waits for a background decode to end. */
static void image_source_join_decode(struct image_source *context)
{
	pthread_mutex_lock(&context->decode_mutex);
	if (context->decoding) {
		pthread_join(context->decode_thread, NULL);
		context->decoding = false;
	}
	pthread_mutex_unlock(&context->decode_mutex);
}

/* Starts a background decode; false if no thread could be started. */
static bool image_source_start_decode(struct image_source *context)
{
	pthread_mutex_lock(&context->decode_mutex);
	const bool started = !context->decoding &&
			     pthread_create(&context->decode_thread, NULL, image_source_decode_thread, context) == 0;
	if (started)
		context->decoding = true;
	pthread_mutex_unlock(&context->decode_mutex);
	return started;
}

static void image_source_unload(void *data)
{
	struct image_source *context = data;
	image_source_join_decode(context);
	os_atomic_set_bool(&context->file_decoded, false);
	os_atomic_set_bool(&context->texture_loaded, false);
	os_atomic_set_long(&context->cx, 0);
	os_atomic_set_long(&context->cy, 0);
	os_atomic_set_long(&context->space, GS_CS_SRGB);

	obs_enter_graphics();
	gs_image_file_ex_free(&context->image);
	obs_leave_graphics();
}

/* True while libobs loads a scene collection (obs_load_sources()); false at
 * runtime, and on a libobs without the proc. */
static bool image_source_collection_loading(void)
{
	calldata_t cd = {0};
	bool loading = proc_handler_call(obs_get_proc_handler(), "sources_loading", &cd) &&
		       calldata_bool(&cd, "loading");
	calldata_free(&cd);
	return loading;
}

static void image_source_load(struct image_source *context)
{
	image_source_unload(context);

	if (!context->file || !*context->file)
		return;

	/* While a scene collection loads, a scene's Image source decodes on
	 * its own thread and gets its texture on the first tick after the
	 * decode ends (image_source_tick). One created at runtime (an
	 * obs-websocket CreateInput, the Add Source dialog) must have its size
	 * and picture at once (#6084), a slideshow's slides (private sources)
	 * must have their size as soon as they exist, and Windows decodes JPEG
	 * XR through COM, which a new thread hasn't set up: those decode here. */
	const char *ext = os_get_path_extension(context->file);
	const bool jxr = ext && astrcmpi(ext, ".jxr") == 0;
	if (!jxr && !obs_obj_is_private(context->source) && image_source_collection_loading() &&
	    image_source_start_decode(context))
		return;

	image_source_preload_image(context);
	image_source_load_texture(context);
}

static void image_source_update(void *data, obs_data_t *settings)
{
	struct image_source *context = data;
	const char *file = obs_data_get_string(settings, "file");
	const bool unload = obs_data_get_bool(settings, "unload");
	const bool linear_alpha = obs_data_get_bool(settings, "linear_alpha");
	const bool is_slide = obs_data_get_bool(settings, "is_slide");

	/* A background decode reads file and linear_alpha: let it end before
	 * they change (#7018). */
	image_source_join_decode(context);

	if (context->file)
		bfree(context->file);

	context->file = bstrdup(file);
	context->persistent = !unload;
	context->linear_alpha = linear_alpha;
	context->is_slide = is_slide;

	if (is_slide)
		return;

	/* Load the image if the source is persistent or showing */
	if (context->persistent || obs_source_showing(context->source))
		image_source_load(data);
	else
		image_source_unload(data);
}

static void image_source_defaults(obs_data_t *settings)
{
	obs_data_set_default_bool(settings, "unload", false);
	obs_data_set_default_bool(settings, "linear_alpha", false);
}

static void image_source_show(void *data)
{
	struct image_source *context = data;

	if (!context->persistent && !context->is_slide)
		image_source_load(context);
}

static void image_source_hide(void *data)
{
	struct image_source *context = data;

	if (!context->persistent && !context->is_slide)
		image_source_unload(context);
}

static void restart_gif(void *data)
{
	struct image_source *context = data;

	if (context->image.is_animated_gif) {
		context->image.cur_frame = 0;
		context->image.cur_loop = 0;
		context->image.cur_time = 0;

		obs_enter_graphics();
		gs_image_file_ex_update_texture(&context->image);
		obs_leave_graphics();

		context->restart_gif = false;
	}
}

static void image_source_activate(void *data)
{
	struct image_source *context = data;
	context->restart_gif = true;
}

static void *image_source_create(obs_data_t *settings, obs_source_t *source)
{
	struct image_source *context = bzalloc(sizeof(struct image_source));
	context->source = source;
	pthread_mutex_init(&context->decode_mutex, NULL);

	image_source_update(context, settings);
	return context;
}

static void image_source_destroy(void *data)
{
	struct image_source *context = data;

	image_source_unload(context);
	pthread_mutex_destroy(&context->decode_mutex);

	if (context->file)
		bfree(context->file);

	bfree(context);
}

static uint32_t image_source_getwidth(void *data)
{
	struct image_source *context = data;
	return (uint32_t)os_atomic_load_long(&context->cx);
}

static uint32_t image_source_getheight(void *data)
{
	struct image_source *context = data;
	return (uint32_t)os_atomic_load_long(&context->cy);
}

static void image_source_render(void *data, gs_effect_t *effect)
{
	struct image_source *context = data;
	if (!os_atomic_load_bool(&context->texture_loaded))
		return;

	gs_image_file_ex_t *const image = &context->image;
	gs_texture_t *const texture = image->texture;
	if (!texture)
		return;

	const bool previous = gs_framebuffer_srgb_enabled();
	gs_enable_framebuffer_srgb(true);

	gs_blend_state_push();
	gs_blend_function(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);

	gs_eparam_t *const param = gs_effect_get_param_by_name(effect, "image");
	gs_effect_set_texture_srgb(param, texture);

	gs_draw_sprite(texture, 0, image->cx, image->cy);

	gs_blend_state_pop();

	gs_enable_framebuffer_srgb(previous);
}

static void image_source_tick(void *data, float seconds)
{
	struct image_source *context = data;
	if (!os_atomic_load_bool(&context->texture_loaded)) {
		if (os_atomic_load_bool(&context->file_decoded)) {
			image_source_join_decode(context);
			image_source_load_texture(context);
		} else {
			return;
		}
	}

	uint64_t frame_time = obs_get_video_frame_time();

	context->update_time_elapsed += seconds;

	if (obs_source_showing(context->source)) {
		if (context->update_time_elapsed >= 1.0f) {
			struct image_file_version version;
			image_file_version_get(context->file, &version);
			context->update_time_elapsed = 0.0f;

			if (!image_file_version_equal(&context->file_version, &version)) {
				image_source_load(context);
			}
		}
	}

	if (obs_source_showing(context->source)) {
		if (!context->active) {
			if (context->image.is_animated_gif)
				context->last_time = frame_time;

			context->active = true;
		}

		if (context->restart_gif)
			restart_gif(context);

	} else {
		if (context->active) {
			restart_gif(context);
			context->active = false;
		}

		return;
	}

	if (context->last_time && context->image.is_animated_gif) {
		uint64_t elapsed = frame_time - context->last_time;
		bool updated = gs_image_file_ex_tick(&context->image, elapsed);

		if (updated) {
			obs_enter_graphics();
			gs_image_file_ex_update_texture(&context->image);
			obs_leave_graphics();
		}
	}

	context->last_time = frame_time;
}

static obs_properties_t *image_source_properties(void *data)
{
	UNUSED_PARAMETER(data);

	obs_properties_t *props = obs_properties_create();

	obs_properties_add_path(props, "file", obs_module_text("File"), OBS_PATH_FILE, image_source_host_image_filter(),
				NULL);
	obs_properties_add_bool(props, "unload", obs_module_text("UnloadWhenNotShowing"));
	obs_properties_add_bool(props, "linear_alpha", obs_module_text("LinearAlpha"));

	return props;
}

uint64_t image_source_get_memory_usage(void *data);
uint64_t image_source_get_memory_usage(void *data)
{
	struct image_source *s = data;
	return s->image.mem_usage;
}

static void image_missing_file_callback(void *src, const char *new_path, void *data)
{
	struct image_source *s = src;

	obs_source_t *source = s->source;
	obs_data_t *settings = obs_source_get_settings(source);
	obs_data_set_string(settings, "file", new_path);
	obs_source_update(source, settings);
	obs_data_release(settings);

	UNUSED_PARAMETER(data);
}

static obs_missing_files_t *image_source_missingfiles(void *data)
{
	struct image_source *s = data;
	obs_missing_files_t *files = obs_missing_files_create();

	if (strcmp(s->file, "") != 0) {
		if (!os_file_exists(s->file)) {
			obs_missing_file_t *file = obs_missing_file_create(s->file, image_missing_file_callback,
									   OBS_MISSING_FILE_SOURCE, s->source, NULL);

			obs_missing_files_add_file(files, file);
		}
	}

	return files;
}

static enum gs_color_space image_source_get_color_space(void *data, size_t count,
							const enum gs_color_space *preferred_spaces)
{
	UNUSED_PARAMETER(count);
	UNUSED_PARAMETER(preferred_spaces);

	struct image_source *const s = data;
	return (enum gs_color_space)os_atomic_load_long(&s->space);
}

static struct obs_source_info image_source_info = {
	.id = "image_source",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_SRGB,
	.get_name = image_source_get_name,
	.create = image_source_create,
	.destroy = image_source_destroy,
	.update = image_source_update,
	.get_defaults = image_source_defaults,
	.show = image_source_show,
	.hide = image_source_hide,
	.get_width = image_source_getwidth,
	.get_height = image_source_getheight,
	.video_render = image_source_render,
	.video_tick = image_source_tick,
	.missing_files = image_source_missingfiles,
	.get_properties = image_source_properties,
	.icon_type = OBS_ICON_TYPE_IMAGE,
	.activate = image_source_activate,
	.video_get_color_space = image_source_get_color_space,
};

OBS_DECLARE_MODULE()
OBS_MODULE_USE_DEFAULT_LOCALE("image-source", "en-US")
MODULE_EXPORT const char *obs_module_description(void)
{
	return "Image/color/slideshow sources";
}

extern struct obs_source_info slideshow_info;
extern struct obs_source_info slideshow_info_mk2;
extern struct obs_source_info slideshow_info_mk3;
extern struct obs_source_info color_source_info_v1;
extern struct obs_source_info color_source_info_v2;
extern struct obs_source_info color_source_info_v3;

bool obs_module_load(void)
{
	obs_register_source(&image_source_info);
	obs_register_source(&color_source_info_v1);
	obs_register_source(&color_source_info_v2);
	obs_register_source(&color_source_info_v3);
	obs_register_source(&slideshow_info);
	obs_register_source(&slideshow_info_mk2);
	obs_register_source(&slideshow_info_mk3);
	return true;
}

/* File-local macros: keep them out of the next source of a unity build. */
#undef warn

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef blog
#undef debug
#undef info
