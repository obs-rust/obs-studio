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

#pragma once

#include "util/c99defs.h"
#include "util/darray.h"
#include "util/deque.h"
#include "util/dstr.h"
#include "util/threading.h"
#include "util/platform.h"
#include "util/profiler.h"
#include "util/task.h"
#include "util/uthash.h"
#include "util/util_uint64.h"
#include "util/array-serializer.h"
#include "callback/signal.h"
#include "callback/proc.h"

#include "graphics/graphics.h"
#include "graphics/matrix4.h"

#include "media-io/audio-resampler.h"
#include "media-io/video-io.h"
#include "media-io/audio-io.h"

#include "obs.h"
#include "obs-canvas-flags-fields.h"
#include "obs-encoder-init-fields.h"
#include "obs-hotkey-background-app-id-fields.h"
#include "obs-video-idle-skip.h"
#include "obs-video-stats.h"
#include "obs-source-own-clock-drift.h"

#include <obsversion.h>
#include <caption/caption.h>

/* Custom helpers for the UUID hash table */
#define HASH_FIND_UUID(head, uuid, out) HASH_FIND(hh_uuid, head, uuid, UUID_STR_LENGTH, out)
#define HASH_ADD_UUID(head, uuid_field, add) HASH_ADD(hh_uuid, head, uuid_field[0], UUID_STR_LENGTH, add)

#define NUM_TEXTURES 2
#define NUM_CHANNELS 3
#define MICROSECOND_DEN 1000000
#define NUM_ENCODE_TEXTURES 10
/* 0, not upstream's 1 (#6573): output_frame() posts gpu_encode_signal
 * only after gs_flush(), so no wakeup has to be dropped. */
#define NUM_ENCODE_TEXTURE_FRAMES_TO_WAIT 0

static inline int64_t packet_dts_usec(struct encoder_packet *packet)
{
	return packet->dts * MICROSECOND_DEN / packet->timebase_den;
}

struct tick_callback {
	void (*tick)(void *param, float seconds);
	void *param;
};

struct draw_callback {
	void (*draw)(void *param, uint32_t cx, uint32_t cy);
	void *param;
};

struct rendered_callback {
	void (*rendered)(void *param);
	void *param;
};

struct packet_callback {
	void (*packet_cb)(obs_output_t *output, struct encoder_packet *pkt, struct encoder_packet_time *pkt_time,
			  void *param);
	void *param;
};

struct reconnect_callback {
	bool (*reconnect_cb)(void *data, obs_output_t *output, int code);
	void *param;
};

/* ------------------------------------------------------------------------- */
/* validity checks */

static inline bool obs_object_valid(const void *obj, const char *f, const char *t)
{
	if (!obj) {
		blog(LOG_DEBUG, "%s: Null '%s' parameter", f, t);
		return false;
	}

	return true;
}

#define obs_ptr_valid(ptr, func) obs_object_valid(ptr, func, #ptr)
#define obs_source_valid obs_ptr_valid
#define obs_output_valid obs_ptr_valid
#define obs_encoder_valid obs_ptr_valid
#define obs_service_valid obs_ptr_valid

/* ------------------------------------------------------------------------- */
/* modules */

struct obs_module {
	char *mod_name;
	const char *file;
	char *bin_path;
	char *data_path;
	void *module;
	bool loaded;

	enum obs_module_load_state load_state;

	bool (*load)(void);
	void (*unload)(void);
	void (*post_load)(void);
	void (*set_locale)(const char *locale);
	bool (*get_string)(const char *lookup_string, const char **translated_string);
	void (*free_locale)(void);
	uint32_t (*ver)(void);
	void (*set_pointer)(obs_module_t *module);
	const char *(*name)(void);
	const char *(*description)(void);
	const char *(*author)(void);

	struct obs_module_metadata *metadata;

	struct obs_module *next;

	DARRAY(char *) sources;
	DARRAY(char *) outputs;
	DARRAY(char *) encoders;
	DARRAY(char *) services;

	enum obs_runtime_module_type module_type;
};

struct obs_disabled_module {
	char *mod_name;

	enum obs_module_load_state load_state;

	struct obs_module_metadata *metadata;
	struct obs_disabled_module *next;

	DARRAY(char *) sources;
	DARRAY(char *) outputs;
	DARRAY(char *) encoders;
	DARRAY(char *) services;
};

extern void free_module(struct obs_module *mod);

/* obs_load_sources() brackets the creation of its sources with these, so the
 * core proc "sources_loading" can tell a source created by a scene
 * collection load from one created at runtime (#6084). */
extern void obs_sources_loading_enter(void);
extern void obs_sources_loading_exit(void);

struct obs_module_path {
	char *bin;
	char *data;
	enum obs_runtime_module_type type;
};

static inline void free_module_path(struct obs_module_path *omp)
{
	if (omp) {
		bfree(omp->bin);
		bfree(omp->data);
	}
}

struct obs_module_metadata {
	char *display_name;
	char *version;
	char *id;
	char *os_arch;
	char *description;
	char *long_description;
	bool has_icon;
	bool has_banner;
	char *repository_url;
	char *support_url;
	char *website_url;
	char *name;
};

int obs_module_load_metadata(struct obs_module *mod);

typedef const char *(*obs_module_metadata_callback_t)(void);

/* Private field-pointer seam: Rust never mirrors struct obs_module. */
const char *const *obs_module_metadata_file_field(obs_module_t *module);
char *const *obs_module_metadata_binary_path_field(obs_module_t *module);
char *const *obs_module_metadata_data_path_field(obs_module_t *module);
void *const *obs_module_metadata_lib_field(obs_module_t *module);
char *const *obs_module_metadata_id_field(obs_module_t *module);
char *const *obs_module_metadata_version_field(obs_module_t *module);
char *const *obs_module_metadata_display_field(obs_module_t *module);
obs_module_metadata_callback_t const *obs_module_metadata_name_field(obs_module_t *module);
obs_module_metadata_callback_t const *obs_module_metadata_author_field(obs_module_t *module);
obs_module_metadata_callback_t const *obs_module_metadata_description_field(obs_module_t *module);

static inline void free_module_metadata(struct obs_module_metadata *omi)
{
	if (omi) {
		bfree(omi->display_name);
		bfree(omi->version);
		bfree(omi->id);
		bfree(omi->os_arch);
		bfree(omi->description);
		bfree(omi->long_description);
		bfree(omi->repository_url);
		bfree(omi->support_url);
		bfree(omi->website_url);
		bfree(omi->name);
	}
}

static inline bool check_path(const char *data, const char *path, struct dstr *output)
{
	dstr_copy(output, path);
	dstr_cat(output, data);

	return os_file_exists(output->array);
}

/* ------------------------------------------------------------------------- */
/* hotkeys */

struct obs_hotkey {
	obs_hotkey_id id;
	char *name;
	char *description;

	obs_hotkey_func func;
	void *data;
	int pressed;

	obs_hotkey_registerer_t registerer_type;
	void *registerer;

	obs_hotkey_id pair_partner_id;

	UT_hash_handle hh;
};

/* Borrowed identity fields keep getters independent of the hotkey layout. */
struct obs_hotkey_identity_fields {
	const obs_hotkey_id *id;
	char *const *name;
};
struct obs_hotkey_identity_fields obs_hotkey_identity_fields(const obs_hotkey_t *key);

/* Borrowed field pointers keep read-only getters independent of the hotkey layout. */
struct obs_hotkey_object_fields {
	char *const *description;
	const obs_hotkey_registerer_t *registerer_type;
	void *const *registerer;
	const obs_hotkey_id *pair_partner_id;
};
struct obs_hotkey_object_fields obs_hotkey_object_fields(const obs_hotkey_t *key);

struct obs_hotkey_pair {
	obs_hotkey_pair_id pair_id;
	obs_hotkey_id id[2];
	obs_hotkey_active_func func[2];
	bool pressed0;
	bool pressed1;
	void *data[2];

	UT_hash_handle hh;
};

typedef struct obs_hotkey_pair obs_hotkey_pair_t;

/* The fields of a hotkey pair that the pair press latch reads and writes, as
 * pointers into the pair, so it needs no layout of struct obs_hotkey_pair: the
 * latch of the first and of the second half. */
struct obs_hotkey_pair_fields {
	bool *pressed0;
	bool *pressed1;
};

/* The hotkey pair call wrapper's snapshot of a pair: its id, funcs and data,
 * copied out before a func runs because the func may unregister the pair and
 * free it (#6517). */
struct obs_hotkey_pair_call_fields {
	obs_hotkey_pair_id pair_id;
	obs_hotkey_active_func func[2];
	void *data[2];
};

/* The hotkey pair press latch (obs-hotkey-pair.c) and call wrapper
 * (obs-hotkey-pair-call.c.h): the callbacks register_hotkey_pair_internal() in
 * obs-hotkey.c registers for the first and second half of a pair, with the
 * pair as data. They run with the hotkey mutex held. They reach the pair
 * through obs_hotkey_pair_fields() and obs_hotkey_pair_call_fields(), and call
 * a half's func (half 0 or 1) through obs_hotkey_pair_call_func(), which
 * returns false when the func unregistered the pair (it is freed then, and its
 * latch must not be written). Not exported. */
void obs_hotkey_pair_first_func(void *data, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed);
void obs_hotkey_pair_second_func(void *data, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed);
struct obs_hotkey_pair_fields obs_hotkey_pair_fields(obs_hotkey_pair_t *pair);
struct obs_hotkey_pair_call_fields obs_hotkey_pair_call_fields(obs_hotkey_pair_t *pair);
bool obs_hotkey_pair_call_func(obs_hotkey_pair_t *pair, size_t half, obs_hotkey_t *hotkey, bool pressed);

typedef struct obs_hotkeys_platform obs_hotkeys_platform_t;

void *obs_hotkey_thread(void *param);

struct obs_core_hotkeys;
bool obs_hotkeys_platform_init(struct obs_core_hotkeys *hotkeys);
void obs_hotkeys_platform_free(struct obs_core_hotkeys *hotkeys);
bool obs_hotkeys_platform_is_pressed(obs_hotkeys_platform_t *context, obs_key_t key);

const char *obs_get_hotkey_translation(obs_key_t key, const char *def);
/* The key name store (obs-hotkey.c): sets or, with NULL, clears the name of one
 * key in obs->hotkeys.translations[]. obs_hotkeys_set_translations_s()
 * (obs-hotkey-translations.c) calls it. Not exported. */
void obs_hotkeys_store_key_translation(obs_key_t key, const char *translation);

struct obs_context_data;
/* Private dependency of the object-bound registration unity group. Not exported. */
obs_hotkey_pair_id register_hotkey_pair_internal(obs_hotkey_registerer_t type, void *registerer,
						 void *(*weak_ref)(void *), struct obs_context_data *context,
						 const char *name0, const char *description0, const char *name1,
						 const char *description1, obs_hotkey_active_func func0,
						 obs_hotkey_active_func func1, void *data0, void *data1);
void obs_hotkeys_context_release(struct obs_context_data *context);

void obs_hotkeys_free(void);

/* obs-core-hotkeys-init.c: obs_init() starts the core's hotkeys,
 * obs_shutdown() stops and frees them (#6536). */
bool obs_init_hotkeys(void);
void stop_hotkeys(void);
void obs_free_hotkeys(void);

/* Background hotkeys provided by the desktop (obs-hotkey.h); all zero, so
 * OBS_HOTKEYS_BACKGROUND_NATIVE, unless a platform client fills it in. */
struct obs_hotkey_background_shortcut {
	obs_key_combination_t combo;
	char *trigger;
	bool bound;
};

struct obs_hotkeys_background {
	enum obs_hotkeys_background_state state;
	uint32_t flags;
	char *error;
	const char *app_id;
	/* Shortcut id of a combination; false if it is not a background
	 * shortcut. */
	bool (*shortcut_id)(obs_key_combination_t combo, struct dstr *id);
	/* Preferred trigger of a combination; called with the mutex held and
	 * wake_data. */
	bool (*shortcut_trigger)(void *data, obs_key_combination_t combo, struct dstr *trigger);
	DARRAY(struct obs_hotkey_background_shortcut) shortcuts;
	bool probe;
	/* Called with the hotkey mutex held after a retry or a probe change,
	 * to bring the client in line; must not block. */
	void (*wake)(void *data);
	void *wake_data;
	bool retry;
	/* obs_hotkeys_configure_background() is pending. */
	bool configure;
};

/* Platform clients, with the hotkey mutex held; send
 * hotkey_background_status_changed after unlocking. */
void obs_hotkeys_background_clear_shortcuts(struct obs_hotkeys_background *background);
void obs_hotkeys_background_status_changed(void);

/* obs->hotkeys.mutex (recursive), the lock the hotkey thread holds for a
 * whole poll cycle. Not exported. */
void obs_hotkeys_mutex_lock(void);
void obs_hotkeys_mutex_unlock(void);

/* The hotkey binding codec (obs-hotkey-bindings.c): one item of a hotkey's
 * saved bindings array, the "shift", "control", "alt" and "command" bools and
 * the "key" name, to and from an obs_key_combination_t. Not exported. */
bool obs_hotkey_combination_from_data(obs_data_t *data, obs_key_combination_t *combo);
bool obs_hotkey_combination_bindable(obs_key_combination_t combo);
void obs_hotkey_combination_to_data(obs_key_combination_t combo, obs_data_t *hotkey);

struct obs_hotkey_binding {
	obs_key_combination_t key;
	bool pressed;
	bool modifiers_match;

	obs_hotkey_id hotkey_id;
	obs_hotkey_t *hotkey;
};

/* The fields of one binding that the hotkey press state machine reads and
 * writes, as pointers into the binding, so it needs no layout of
 * struct obs_hotkey_binding. It only reads the key combination and the
 * pressed flag (obs_hotkey_binding_press() and obs_hotkey_binding_release()
 * set the flag), and reads and writes the modifiers_match latch. */
struct obs_hotkey_binding_fields {
	const obs_key_combination_t *key;
	const bool *pressed;
	bool *modifiers_match;
};

/* Stride and field byte offsets of struct obs_hotkey_binding for the batched
 * 40 Hz poll (obs_hotkeys_query_bindings), so the Rust shim walks the
 * contiguous bindings array in one C->Rust call without mirroring the C
 * struct layout or calling obs_hotkey_binding_fields() per binding. */
struct obs_hotkey_binding_layout {
	size_t stride;
	size_t key_offset;
	size_t pressed_offset;
	size_t modifiers_match_offset;
};

/* The hotkey press state machine (obs-hotkey-press.c): whether one binding is
 * pressed or released. The hotkey thread calls obs_hotkeys_query_bindings()
 * once per 25 ms poll, and obs_hotkey_inject_event() calls
 * obs_hotkey_binding_inject(), with the hotkey mutex held. The per-binding
 * entry points reach the binding through obs_hotkey_binding_fields(), read
 * the key state through obs_hotkey_key_is_pressed(), and press or release a
 * binding (its hotkey's pressed count and callback) through
 * obs_hotkey_binding_press() and obs_hotkey_binding_release(), in
 * obs-hotkey.c. Not exported. */
uint32_t obs_hotkeys_query_modifiers(void);
void obs_hotkeys_query_bindings(obs_hotkey_binding_t *bindings, size_t count,
				const struct obs_hotkey_binding_layout *layout, bool no_press, bool strict_modifiers);
void obs_hotkey_binding_query(obs_hotkey_binding_t *binding, uint32_t modifiers, bool no_press, bool strict_modifiers);
void obs_hotkey_binding_inject(obs_hotkey_binding_t *binding, obs_key_combination_t hotkey, bool pressed,
			       bool strict_modifiers);
struct obs_hotkey_binding_fields obs_hotkey_binding_fields(obs_hotkey_binding_t *binding);
bool obs_hotkey_key_is_pressed(obs_key_t key);
void obs_hotkey_binding_press(obs_hotkey_binding_t *binding);
void obs_hotkey_binding_release(obs_hotkey_binding_t *binding);

/* The fields of one binding that the binding press count reads and writes, as
 * pointers into the binding and its hotkey, so it needs no layout of either
 * struct. The flag and the count are written in place. */
struct obs_hotkey_binding_count_fields {
	bool *pressed;
	int *count;
	obs_hotkey_t *hotkey;
};

/* The binding press count (obs-hotkey-binding-press.c): when one binding is
 * pressed or released, its hotkey's callback runs on the first press and the
 * last release only. The hotkey thread, obs_hotkey_inject_event() and
 * remove_bindings() in obs-hotkey.c call obs_hotkey_binding_press() and
 * obs_hotkey_binding_release(), with the hotkey mutex held. The unit reaches
 * the binding through obs_hotkey_binding_count_fields() and chooses the call
 * through obs_hotkey_dispatch(), which stay in obs-hotkey.c. Not exported. */
struct obs_hotkey_binding_count_fields obs_hotkey_binding_count_fields(obs_hotkey_binding_t *binding);
void obs_hotkey_dispatch(obs_hotkey_t *hotkey, bool pressed);

struct obs_hotkey_name_map_item;
void obs_hotkey_name_map_free(void);

/* ------------------------------------------------------------------------- */
/* views */

enum view_type {
	INVALID_VIEW,
	MAIN_VIEW,
	AUX_VIEW,
};

struct obs_view {
	pthread_mutex_t channels_mutex;
	obs_source_t *channels[MAX_CHANNELS]; /* C-reference store; hybrid mirror */
	enum view_type type;                  /* C-reference store; hybrid mirror */
	void *state;                          /* appended: Rust-owned ViewState (#6149) */
};

extern bool obs_view_init(struct obs_view *view, enum view_type type);
extern void obs_view_free(struct obs_view *view);

/* Hidden accessors for obs-view-api.c and its Rust port (obs-core's view
 * module, #1933), and the state slot appended for the Phase 6 ownership step
 * (#6149): struct obs_view, a source's removed flag and the video mixes list,
 * one step each. obs-view.c keeps the mutex, the mixes and the state slot
 * (obs_view_state_ref()); the field accessors below are the reference C's
 * obs-view-state.c or the hybrid's Rust exports, and obs_view_state_free()
 * frees the Rust state when a view is torn down outside obs_view_free(). */
extern size_t obs_view_struct_size(void);
extern bool obs_view_mutex_init(struct obs_view *view);
extern void obs_view_mutex_destroy(struct obs_view *view);
extern void obs_view_lock(struct obs_view *view);
extern void obs_view_unlock(struct obs_view *view);
extern void **obs_view_state_ref(struct obs_view *view);
extern void obs_view_state_free(struct obs_view *view);
extern enum view_type obs_view_get_type(const struct obs_view *view);
extern void obs_view_set_type(struct obs_view *view, enum view_type type);
extern obs_source_t *obs_view_channel(const struct obs_view *view, size_t channel);
extern void obs_view_set_channel(struct obs_view *view, size_t channel, obs_source_t *source);
extern void obs_view_clear_channels(struct obs_view *view);
extern bool obs_view_source_removed(const obs_source_t *source);
extern struct obs_video_info *obs_view_main_mix_info(void);
extern video_t *obs_view_mix_add(struct obs_view *view, struct obs_video_info *ovi);
extern void obs_view_mixes_lock(void);
extern void obs_view_mixes_unlock(void);
extern size_t obs_view_mix_count(void);
extern struct obs_view *obs_view_mix_view(size_t i);
extern void obs_view_mix_clear_view(size_t i);
extern void obs_view_detach_outputs(struct obs_view *view);
extern struct obs_video_info *obs_view_mix_info(size_t i);

/* The legacy fields' compatibility mirror (#6149), in obs-view-mirror.c for
 * both builds: the hybrid's accessors keep the fields in step with
 * ViewState, and read them here for a view with no state (a stack or foreign
 * view, or after obs_view_free). The C reference never calls them. */
extern enum view_type obs_view_mirror_type(const struct obs_view *view);
extern void obs_view_mirror_set_type(struct obs_view *view, enum view_type type);
extern obs_source_t *obs_view_mirror_channel(const struct obs_view *view, size_t channel);
extern void obs_view_mirror_set_channel(struct obs_view *view, size_t channel, obs_source_t *source);
extern void obs_view_mirror_clear_channels(struct obs_view *view);

/* ------------------------------------------------------------------------- */
/* displays */

struct obs_display {
	bool update_color_space;
	bool enabled;
	uint32_t cx, cy;
	uint32_t next_cx, next_cy;
	uint32_t background_color;
	gs_swapchain_t *swap;
	pthread_mutex_t draw_callbacks_mutex;
	pthread_mutex_t draw_info_mutex;
	DARRAY(struct draw_callback) draw_callbacks;
	bool use_clear_workaround;

	struct obs_display *next;
	struct obs_display **prev_next;
};

extern bool obs_display_init(struct obs_display *display, const struct gs_init_data *graphics_data);
extern void obs_display_free(struct obs_display *display);

/* Borrowed addresses only; the C-owned draw_info_mutex guards reads. */
struct obs_display_size_fields {
	uint32_t *cx;
	uint32_t *cy;
};
struct obs_display_size_fields obs_display_size_fields(obs_display_t *display);
void obs_display_size_lock(obs_display_t *display);
void obs_display_size_unlock(obs_display_t *display);

/* ------------------------------------------------------------------------- */
/* core */

struct obs_vframe_info {
	uint64_t timestamp;
	int count;
};

struct obs_tex_frame {
	gs_texture_t *tex;
	gs_texture_t *tex_uv;
	uint32_t handle;
	uint64_t timestamp;
	uint64_t lock_key;
	int count;
	bool released;
};

struct obs_task_info {
	obs_task_t task;
	void *param;
};

struct obs_video_scale_cache {
	gs_effect_t *effect;
	bool ready;
	gs_eparam_t *image;
	gs_eparam_t *base_dimension;
	gs_eparam_t *base_dimension_i;
	gs_technique_t *draw;
	gs_technique_t *draw_horizontal;
	gs_technique_t *draw_vertical;
};

struct obs_video_conversion_cache {
	gs_effect_t *effect;
	bool ready;
	gs_eparam_t *color_vec0;
	gs_eparam_t *color_vec1;
	gs_eparam_t *color_vec2;
	gs_eparam_t *image;
	gs_eparam_t *width_i;
	gs_eparam_t *height_i;
	gs_eparam_t *sdr_white_nits_over_maximum;
	gs_eparam_t *hdr_lw;
};

struct obs_core_video_mix {
	struct obs_view *view;

	gs_stagesurf_t *active_copy_surfaces[NUM_TEXTURES][NUM_CHANNELS];
	gs_stagesurf_t *copy_surfaces[NUM_TEXTURES][NUM_CHANNELS];
	gs_texture_t *convert_textures[NUM_CHANNELS];
	gs_texture_t *convert_textures_encode[NUM_CHANNELS];
	/* Staging for GPU-encode frames; only Windows creates them (obs-host.h). */
	gs_stagesurf_t *copy_surfaces_encode[NUM_TEXTURES];
	gs_texture_t *render_texture;
	gs_texture_t *backdrop_texture;
	gs_texture_t *output_texture;
	gs_texture_t *lanczos_temp_texture;
	enum gs_color_space render_space;
	bool texture_rendered;
	/* Set by obs_render_canvas_texture*(), taken by output_frame(): a canvas
	 * mix nobody draws renders only for its outputs (#7455). */
	bool texture_requested;
	bool textures_copied[NUM_TEXTURES];
	bool texture_converted;
	bool using_nv12_tex;
	bool using_p010_tex;
	struct deque vframe_info_buffer;
	struct deque vframe_info_buffer_gpu;
	gs_stagesurf_t *mapped_surfaces[NUM_CHANNELS];
	int cur_texture;
	volatile long raw_active;
	/* Also pins this mix while GPU encoder starts wait on pool teardown. */
	volatile long gpu_encoder_active;
	bool gpu_was_active;
	bool raw_was_active;
	bool was_active;
	pthread_mutex_t gpu_encoder_mutex;
	/* Rust (#7707): the teardown lock, its condition, the tearing-down flag
	 * and the stops that still wait for the pool to go inactive (#7093).
	 * Creation lock order is gate -> graphics -> gpu_encoder_mutex. */
	struct gpu_encode_gate *gpu_encode_gate;
	/* Rust (#7707); under gpu_encoder_mutex */
	struct gpu_encode_queue *gpu_encode_frames;
	DARRAY(obs_encoder_t *) gpu_encoders;
	/* Rust (#7707): the thread's wake-up posts, stop flag and idle state */
	struct gpu_encode_signal *gpu_encode_signal;
	/* frames queued this tick, posted after gs_flush() (#6573) */
	long gpu_encode_pending_posts;
	/* Rust (#7707): the started thread, NULL for none */
	struct gpu_encode_thread_handle *gpu_encode_thread_handle;

	video_t *video;
	struct obs_video_info ovi;

	bool gpu_conversion;
	const char *conversion_techs[NUM_CHANNELS];
	bool conversion_needed;
	float conversion_width_i;
	float conversion_height_i;

	float color_matrix[16];

	bool encoder_only_mix;
	long encoder_refs;

	bool mix_audio;
	struct obs_video_scale_cache scale_effect_cache;
};

extern struct obs_core_video_mix *obs_create_video_mix(struct obs_video_info *ovi);

/* obs-video-mix-info.c: fill a mix's video_output_info from the video info, and
 * its color matrix from the output format; obs_init_video_mix() calls both. */
void make_video_info(struct video_output_info *vi, struct obs_video_info *ovi);
void set_video_matrix(struct obs_core_video_mix *video, struct video_output_info *info);

/* The video output plan (obs-video-plan.c): pure, no graphics device. obs.c
 * creates the conversion textures and copy surfaces from planes[] and copies
 * the rest into the video mix. Not exported. */
struct obs_video_plane {
	uint32_t width;
	uint32_t height;
	enum gs_color_format format; /* GS_UNKNOWN: no plane */
};

struct obs_video_output_plan {
	/* GPU conversion: the techniques of format_conversion.effect for each
	 * plane, and the texel sizes they get */
	bool conversion_needed;
	const char *conversion_techs[NUM_CHANNELS];
	float conversion_width_i;
	float conversion_height_i;
	struct obs_video_plane planes[NUM_CHANNELS];
	/* the render and output textures, and the copy surface without GPU
	 * conversion */
	enum gs_color_format texture_format;
	enum gs_color_space render_space;
};

bool obs_video_size_valid(uint32_t width, uint32_t height);
void obs_video_align_output_size(uint32_t *width, uint32_t *height);
bool obs_video_output_size_valid(uint32_t width, uint32_t height);
const char *obs_video_scale_type_name(enum obs_scale_type scale_type);
struct obs_video_output_plan obs_video_output_plan(enum video_format format, enum video_colorspace colorspace,
						   uint32_t width, uint32_t height);
extern void obs_free_video_mix(struct obs_core_video_mix *video);

/* The worker threads of a mix's GPU encode thread (#6573, #7707). run()
 * calls job(param, 0) on the calling thread and job(param, i) on worker
 * i - 1, and returns when every job has returned; ensure() must have given
 * it count - 1 workers. */
struct gpu_encode_pool;
typedef void (*gpu_encode_pool_job_t)(void *param, size_t index);
extern struct gpu_encode_pool *obs_gpu_encode_pool_create(void);
extern bool obs_gpu_encode_pool_ensure(struct gpu_encode_pool *pool, size_t workers);
extern void obs_gpu_encode_pool_run(struct gpu_encode_pool *pool, size_t count, gpu_encode_pool_job_t job, void *param);
extern void obs_gpu_encode_pool_destroy(struct gpu_encode_pool *pool);

/* The keyed-mutex hand-off of the GPU encode thread's parallel jobs (#6573,
 * #7707). begin() starts a frame of `jobs` jobs, none done;
 * wait_predecessor() returns once job i - 1 is done (job 0 at once); done()
 * marks job i done. create() returns NULL when it has no mutex. */
struct gpu_encode_sync;
extern struct gpu_encode_sync *obs_gpu_encode_sync_create(void);
extern void obs_gpu_encode_sync_begin(struct gpu_encode_sync *sync, size_t jobs);
extern void obs_gpu_encode_sync_wait_predecessor(struct gpu_encode_sync *sync, size_t job_index);
extern void obs_gpu_encode_sync_done(struct gpu_encode_sync *sync, size_t job_index);
extern void obs_gpu_encode_sync_destroy(struct gpu_encode_sync *sync);

/* The texture frames of a mix's GPU encode (#7707): queued for the GPU
 * encode thread, or available for the next render. Called under the mix's
 * gpu_encoder_mutex. drain() pops the queued frames, then the available
 * ones; repeat_last() adds a repeat to the newest queued frame and is false
 * when none is queued. NULL (the encode was freed) has no frame. */
struct gpu_encode_queue;
extern struct gpu_encode_queue *obs_gpu_encode_queue_create(void);
extern void obs_gpu_encode_queue_destroy(struct gpu_encode_queue *queue);
extern bool obs_gpu_encode_queue_drain(struct gpu_encode_queue *queue, struct obs_tex_frame *frame);
extern void obs_gpu_encode_queue_add(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame);
extern size_t obs_gpu_encode_queue_available(const struct gpu_encode_queue *queue);
extern size_t obs_gpu_encode_queue_queued(const struct gpu_encode_queue *queue);
extern bool obs_gpu_encode_queue_repeat_last(struct gpu_encode_queue *queue);
extern void obs_gpu_encode_queue_take(struct gpu_encode_queue *queue, struct obs_tex_frame *frame);
extern void obs_gpu_encode_queue_push(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame);
extern void obs_gpu_encode_queue_pop(struct gpu_encode_queue *queue, struct obs_tex_frame *frame);
extern void obs_gpu_encode_queue_requeue(struct gpu_encode_queue *queue, const struct obs_tex_frame *frame);

/* The signals of a mix's GPU encode thread (#7707). The render posts once
 * per queued frame; wait() returns for each post, false once stop() was
 * called (stop() posts too). busy() and idle() clear and set the idle state
 * (set at creation); wait_idle() returns once it is set. create() is NULL
 * when it fails; NULL does nothing and its wait() is false at once. */
struct gpu_encode_signal;
extern struct gpu_encode_signal *obs_gpu_encode_signal_create(void);
extern void obs_gpu_encode_signal_destroy(struct gpu_encode_signal *signal);
extern void obs_gpu_encode_signal_post(struct gpu_encode_signal *signal);
extern bool obs_gpu_encode_signal_wait(struct gpu_encode_signal *signal);
extern void obs_gpu_encode_signal_stop(struct gpu_encode_signal *signal);
extern void obs_gpu_encode_signal_busy(struct gpu_encode_signal *signal);
extern void obs_gpu_encode_signal_idle(struct gpu_encode_signal *signal);
extern void obs_gpu_encode_signal_wait_idle(struct gpu_encode_signal *signal);

/* The teardown gate of a mix's GPU encoders (#7707): a lock that
 * start_gpu_encode() and stop_gpu_encode() hold across their steps, the
 * condition a start waits on while a stop tears the pool down (and the last
 * stop waits on until no other stop waits), the tearing-down flag and the
 * count of stops that still wait for the pool to go inactive. wait() and
 * wake() are called with the lock held and are true on success; wait() lets
 * the lock go while it waits and takes it back. The flag and the count are
 * read and set with the lock held. create() is NULL when it fails; NULL
 * does nothing, is not tearing down, has no waiter and its wait() is false. */
struct gpu_encode_gate;
extern struct gpu_encode_gate *obs_gpu_encode_gate_create(void);
extern void obs_gpu_encode_gate_destroy(struct gpu_encode_gate *gate);
extern void obs_gpu_encode_gate_lock(struct gpu_encode_gate *gate);
extern void obs_gpu_encode_gate_unlock(struct gpu_encode_gate *gate);
extern bool obs_gpu_encode_gate_wait(struct gpu_encode_gate *gate);
extern bool obs_gpu_encode_gate_wake(struct gpu_encode_gate *gate);
extern bool obs_gpu_encode_gate_tearing_down(struct gpu_encode_gate *gate);
extern void obs_gpu_encode_gate_set_tearing_down(struct gpu_encode_gate *gate, bool tearing_down);
extern void obs_gpu_encode_gate_add_waiter(struct gpu_encode_gate *gate);
extern bool obs_gpu_encode_gate_remove_waiter(struct gpu_encode_gate *gate);
extern bool obs_gpu_encode_gate_has_waiters(struct gpu_encode_gate *gate);

/* The thread of a mix's GPU encode loop (#7707). start() runs fn(param) on
 * a new thread (its return value is dropped) and is NULL when no thread
 * could be started; join() returns once fn has returned and frees the
 * handle. NULL joins nothing. */
struct gpu_encode_thread_handle;
typedef void *(*gpu_encode_thread_fn)(void *param);
extern struct gpu_encode_thread_handle *obs_gpu_encode_thread_start(gpu_encode_thread_fn fn, void *param);
extern void obs_gpu_encode_thread_join(struct gpu_encode_thread_handle *thread);

/* The outputs the GPU encode thread's parallel jobs deliver to (#7707). The
 * thread lists every output of every job's encoder, one ref each, then
 * obs_gpu_encode_mark_shared() sets `shares` on each ref whose output another
 * job also delivers to, and `shares_non_interleaved` too when that output has
 * no audio (OBS_OUTPUT_AUDIO unset). */
struct gpu_encode_output_ref {
	struct obs_output *output;
	size_t job_index;
	bool non_interleaved;
	bool shares;
	bool shares_non_interleaved;
};
extern void obs_gpu_encode_mark_shared(struct gpu_encode_output_ref *refs, size_t num_refs);
/* obs-gpu-encode-outputs.c.h: adds a ref for each output of a job's encoder to an array
 * of them, under the encoder's outputs_mutex (#7706). */
extern void obs_gpu_encode_add_outputs(obs_encoder_t *encoder, size_t job_index, struct darray *output_refs);

/* The keys and outcome of one of the GPU encode thread's jobs (#7707). */
struct gpu_encode_job_state {
	uint64_t lock_key;
	uint64_t expected_next_key;
	uint64_t actual_next_key;
	bool received;
	bool success;
	bool send_off_done;
	bool shares_output;
	bool shares_non_interleaved_output;
	bool has_successor;
};

/* One frame of the GPU encode thread (#7707): obs_gpu_encode_dispatch()
 * chains the keyed-mutex keys of the frame's `num_jobs` jobs from
 * `lock_key`, runs the jobs (one alone, several on `pool`, or in order when
 * the pool has no workers or the frame cannot be synchronised), sends off
 * what the pooled jobs left, and returns the key the frame hands on.
 * `num_encoders` counts every encoder of the mix, also those that skip the
 * frame. `shared_handle` is set when the frame's texture has a shared
 * handle, which the pooled jobs then hand on through `sync` (NULL: none).
 * run_job() gets the sync to use (NULL: none) and whether the pool runs it. */
struct gpu_encode_dispatch {
	void *param;
	size_t num_jobs;
	size_t num_encoders;
	uint64_t lock_key;
	bool shared_handle;
	struct gpu_encode_pool *pool;
	struct gpu_encode_sync *sync;
	struct gpu_encode_job_state *(*job)(void *param, size_t index);
	void (*mark_shared)(void *param);
	void (*run_job)(void *param, size_t index, struct gpu_encode_sync *sync, bool pooled);
	void (*send_off)(void *param, size_t index);
};
extern uint64_t obs_gpu_encode_dispatch(const struct gpu_encode_dispatch *dispatch);

/* One job of that frame (#7706): obs_gpu_encode_run_job() encodes tf with the encoder,
 * hands on the keyed mutex through sync (NULL: none) and sends off the packet, unless
 * the thread has to do that after the join. */
struct obs_tex_frame;
extern void obs_gpu_encode_run_job(obs_encoder_t *encoder, const struct obs_tex_frame *tf, struct encoder_packet *pkt,
				   struct gpu_encode_job_state *state, struct gpu_encode_sync *sync, size_t job_index);
extern void obs_gpu_encode_send_off(obs_encoder_t *encoder, struct encoder_packet *pkt,
				    const struct gpu_encode_job_state *state);

/* Only installed while drawing a canvas view, on the graphics thread. */
struct obs_backdrop_pass {
	struct obs_core_video_mix *mix;
	void (*draw)(struct obs_core_video_mix *, obs_sceneitem_t *, float, float);
};

struct obs_core_video {
	const struct obs_backdrop_pass *backdrop_pass;
	graphics_t *graphics;
	gs_effect_t *default_effect;
	gs_effect_t *default_rect_effect;
	gs_effect_t *opaque_effect;
	gs_effect_t *solid_effect;
	gs_effect_t *repeat_effect;
	gs_effect_t *conversion_effect;
	gs_effect_t *bicubic_effect;
	gs_effect_t *lanczos_effect;
	gs_effect_t *area_effect;
	gs_effect_t *bilinear_lowres_effect;
	gs_effect_t *premultiplied_alpha_effect;
	gs_samplerstate_t *point_sampler;

	uint64_t video_frame_interval_ns;
	uint64_t video_half_frame_interval_ns;
	pthread_t video_thread;
	struct obs_video_stats stats;
	bool thread_initialized;

	gs_texture_t *transparent_texture;

	gs_effect_t *deinterlace_discard_effect;
	gs_effect_t *deinterlace_discard_2x_effect;
	gs_effect_t *deinterlace_linear_effect;
	gs_effect_t *deinterlace_linear_2x_effect;
	gs_effect_t *deinterlace_blend_effect;
	gs_effect_t *deinterlace_blend_2x_effect;
	gs_effect_t *deinterlace_yadif_effect;
	gs_effect_t *deinterlace_yadif_2x_effect;

	float sdr_white_level;
	float hdr_nominal_peak_level;

	/* Held for a whole obs_reset_video(), so two threads never reset at
	 * once (#6495). Recursive: a signal handler runs inside the reset. */
	pthread_mutex_t reset_mutex;

	pthread_mutex_t task_mutex;
	struct deque tasks;
	/* under task_mutex: nothing runs the tasks any more (#7995) */
	bool tasks_closed;

	pthread_mutex_t encoder_group_mutex;
	DARRAY(obs_weak_encoder_t *) ready_encoder_groups;

	pthread_mutex_t mixes_mutex;
	DARRAY(struct obs_core_video_mix *) mixes;
	struct obs_video_conversion_cache conversion_effect_cache;
};

extern void add_ready_encoder_group(obs_encoder_t *encoder);
extern void obs_video_start_ready_encoder_groups(struct obs_core_video *video, uint64_t frame_time);

struct audio_monitor;

struct obs_core_audio {
	audio_t *audio;

	DARRAY(struct obs_source *) render_order;
	DARRAY(struct obs_source *) root_nodes;

	uint64_t buffered_ts;
	struct deque buffered_timestamps;
	uint64_t buffering_wait_ticks;
	int total_buffering_ticks;
	int max_buffering_ticks;
	bool fixed_buffer;

	pthread_mutex_t monitoring_mutex;
	DARRAY(struct audio_monitor *) monitors;
	char *monitoring_device_name;
	char *monitoring_device_id;

	pthread_mutex_t task_mutex;
	struct deque tasks;

	struct obs_source *monitoring_duplicating_source;
	struct monitoring_mix_data *monitoring_mix;

	/* Set by obs_init_audio() once both mutexes above exist, so
	 * obs_free_audio() never destroys a fresh, never-opened core (#2910). */
	bool mutexes_initialised;
};

/* obs-audio-monitoring-dedup.c: obs_init_audio() connects the handler to the
 * core "deduplication_changed" signal; it queues the setter on the audio
 * thread, which stores the source in monitoring_duplicating_source. */
void set_monitoring_duplication_source(void *param);
void apply_monitoring_deduplication(void *ignored, calldata_t *cd);

/* obs-audio-init.c: obs_init() and obs_reset_audio2() open the core's audio,
 * obs_shutdown() stops and frees it (#6528). set_audio_thread() is obs.c's,
 * the first audio task obs_init_audio() queues. */
bool obs_init_audio(struct audio_output_info *ai);
void stop_audio(void);
void obs_free_audio(void);
void set_audio_thread(void *unused);
/* obs-audio-init.c: obs_source_output_audio() reads the core's audio output
 * with no lock. It enters before it reads and leaves when it is done; an
 * enter fails while there is no open output. stop_audio() and
 * obs_free_audio() close the gate and wait for the packets inside before
 * they close the output, and a successful obs_init_audio() opens it (#7877).
 * The audio thread never blocks on it. */
bool obs_audio_source_output_enter(void);
void obs_audio_source_output_leave(void);
/* Counts the outputs obs_init_audio() has opened. It changes only while the
 * gate is closed, so a packet inside reads one value: a source whose
 * resampler was made for another one makes it again (#8195). */
long obs_audio_output_generation(void);
/* obs.c: obs_reset_audio2() calls it before obs_free_audio(). A source
 * destroy queued on the destruction thread reads the monitoring mix and
 * destroys the source's audio monitor; it finishes before the audio it uses
 * is freed (#7015). Returns at once on the destruction thread itself. */
void obs_wait_for_queued_destroys(void);

/* user sources, output channels, and displays */
struct obs_core_data {
	/* Hash tables (uthash). The hybrid keeps the sources in obs-core: these two
	 * stay NULL there, and their addresses name the registries (#7702). */
	struct obs_source *sources;        /* Lookup by UUID (hh_uuid) */
	struct obs_source *public_sources; /* Lookup by name (hh) */

	/* The same for the canvases. */
	struct obs_canvas *canvases;       /* Lookup by UUID (hh_uuid) */
	struct obs_canvas *named_canvases; /* Lookup by name (hh) */

	/* Linked lists */
	struct obs_source *first_audio_source;
	struct obs_display *first_display;
	struct obs_output *first_output;
	struct obs_encoder *first_encoder;
	struct obs_service *first_service;

	pthread_mutex_t sources_mutex;
	pthread_mutex_t displays_mutex;
	pthread_mutex_t outputs_mutex;
	pthread_mutex_t encoders_mutex;
	pthread_mutex_t services_mutex;
	pthread_mutex_t audio_sources_mutex;
	pthread_mutex_t draw_callbacks_mutex;
	pthread_mutex_t canvases_mutex;
	DARRAY(struct draw_callback) draw_callbacks;
	DARRAY(struct rendered_callback) rendered_callbacks;
	DARRAY(struct tick_callback) tick_callbacks;

	/* Main canvas, guaranteed to exist for the lifetime of the program */
	struct obs_canvas *main_canvas;

	long long unnamed_index;

	obs_data_t *private_data;

	volatile bool valid;

	DARRAY(char *) protocols;
	DARRAY(obs_source_t *) sources_to_tick;

	/* The registries of obs-core (#7702), one per type, the public sources
	 * and the named canvases. */
	void *sources_registry;
	void *public_sources_registry;
	void *canvases_registry;
	void *named_canvases_registry;
	void *outputs_registry;
	void *encoders_registry;
	void *services_registry;
};

/* obs-core-data-init.c: obs_init() creates the core's data locks and
 * tables (#6539). */
bool obs_init_data(void);

/* user hotkeys */
struct obs_core_hotkeys {
	pthread_mutex_t mutex;
	obs_hotkey_t *hotkeys;
	obs_hotkey_id next_id;
	obs_hotkey_pair_t *hotkey_pairs;
	obs_hotkey_pair_id next_pair_id;

	pthread_t hotkey_thread;
	bool hotkey_thread_initialized;
	os_event_t *ready_event;
	os_event_t *stop_event;
	bool thread_disable_press;
	bool strict_modifiers;
	bool reroute_hotkeys;
	/* Set by a host whose key tables named Volume Up OBS_KEY_VK_VOLUME_DOWN
	 * and Volume Down OBS_KEY_VK_VOLUME_UP until #2635 (Linux), so the
	 * bindings it saved then name the other key. */
	bool saved_volume_keys_swapped;
	/* Set by a host that answers a whole hotkey poll from one snapshot of
	 * the key state (X11: one QueryKeymap reply, #7450): the hotkey thread
	 * calls them around each poll of the bindings, with mutex held. NULL
	 * when every key is asked on its own. */
	void (*poll_begin)(obs_hotkeys_platform_t *context);
	void (*poll_end)(obs_hotkeys_platform_t *context);
	DARRAY(obs_hotkey_binding_t) bindings;

	obs_hotkey_callback_router_func router_func;
	void *router_func_data;

	obs_hotkeys_platform_t *platform_context;

	pthread_once_t name_map_init_token;
	struct obs_hotkey_name_map_item *name_map;

	signal_handler_t *signals;

	struct obs_hotkeys_background background;

	char *translations[OBS_KEY_LAST_VALUE];
	char *mute;
	char *unmute;
	char *push_to_mute;
	char *push_to_talk;
	char *sceneitem_show;
	char *sceneitem_hide;
	char *monitor_on;
	char *monitor_off;
};

typedef DARRAY(struct obs_source_info) obs_source_info_array_t;

struct obs_core {
	struct obs_module *first_module;
	struct obs_module *first_disabled_module;

	DARRAY(struct obs_module_path) module_paths;
	DARRAY(char *) safe_modules;
	DARRAY(char *) disabled_modules;

	obs_source_info_array_t source_types;
	obs_source_info_array_t input_types;
	obs_source_info_array_t filter_types;
	obs_source_info_array_t transition_types;
	DARRAY(struct obs_output_info) output_types;
	DARRAY(struct obs_encoder_info) encoder_types;
	DARRAY(struct obs_service_info) service_types;

	signal_handler_t *signals;
	proc_handler_t *procs;

	char *locale;
	char *module_config_path;
	bool name_store_owned;
	profiler_name_store_t *name_store;

	/* segmented into multiple sub-structures to keep things a bit more
	 * clean and organized */
	struct obs_core_video video;
	struct obs_core_audio audio;
	struct obs_core_data data;
	struct obs_core_hotkeys hotkeys;

	os_task_queue_t *destruction_task_thread;

	obs_task_handler_t ui_task_handler;

	bool core_modules_loaded;

	/* One obs_reset_audio2() at a time (#7715). Not in `audio`, which every
	 * reset zeroes. */
	pthread_mutex_t audio_reset_mutex;
};

extern struct obs_core *obs;

/* UI handler seam: Rust checks the owner before obtaining the field. */
extern struct obs_core *obs_core_ui_task_handler_core(void);
extern obs_task_handler_t *obs_core_ui_task_handler_field(struct obs_core *core);
extern bool obs_core_is_ui_thread(void);

/* Live core required; storage is borrowed only under draw_callbacks_mutex. */
extern struct darray *obs_core_tick_callbacks_array(struct obs_core *core);
extern void obs_core_tick_callbacks_lock(struct obs_core *core);
extern void obs_core_tick_callbacks_unlock(struct obs_core *core);

/* Core data required; storage is borrowed only under draw_callbacks_mutex. */
extern struct darray *obs_video_tick_callbacks_array(struct obs_core_data *data);

/* Core data required; C owns sources_to_tick, clears it each frame and
 * da_free()s it only at shutdown. Borrow it only for the frame pass. */
extern struct darray *obs_video_tick_sources_array(struct obs_core_data *data);

/* Live core required; storage is borrowed only under draw_callbacks_mutex. */
extern struct darray *obs_core_main_rendered_callbacks_array(struct obs_core *core);
extern void obs_core_main_rendered_callbacks_lock(struct obs_core *core);
extern void obs_core_main_rendered_callbacks_unlock(struct obs_core *core);

/* Live core required; storage is borrowed only under draw_callbacks_mutex. */
extern struct darray *obs_core_main_render_callbacks_array(struct obs_core *core);
extern void obs_core_main_render_callbacks_lock(struct obs_core *core);
extern void obs_core_main_render_callbacks_unlock(struct obs_core *core);

/* Every field accessor requires a non-null owner, checked by the Rust shim. */
struct obs_core_texture_activity_fields {
	const bool *nv12;
	const bool *p010;
};
extern const struct obs_core *obs_core_texture_activity_core(void);
extern obs_canvas_t *const *obs_core_texture_activity_canvas(const struct obs_core *core);
extern struct obs_core_video_mix *const *obs_core_texture_activity_mix(const obs_canvas_t *canvas);
extern struct obs_core_texture_activity_fields obs_core_texture_activity_fields(const struct obs_core_video_mix *mix);

/* Borrowed argument snapshot; setter/shutdown retain allocation ownership. */
extern struct obs_cmdline_args *obs_core_cmdline_args_field(void);

/* Core video-info seam: every owner must be checked before field access. */
extern const struct obs_core *obs_video_info_query_core(void);
extern graphics_t *const *obs_video_info_query_graphics_field(const struct obs_core *core);
extern struct obs_core_video_mix *const *obs_video_info_query_mix_field(const struct obs_core *core);
extern const struct obs_video_info *obs_video_info_query_value_field(const struct obs_core_video_mix *mix);

/* Frame interval seam: check core presence before obtaining the member address. */
extern const struct obs_core *obs_core_frame_interval_core(void);
extern const uint64_t *obs_core_frame_interval_field(const struct obs_core *core);

/* Address of the global pointer; safe to obtain before startup and after shutdown. */
extern struct obs_core *const *obs_core_initialized_field(void);

/* Address of the OBS_VERSION global, for the Rust obs_get_version_string. */
extern const char *const *obs_version_string_field(void);

/* Address of the global profiler name store field; the core keeps ownership. */
extern profiler_name_store_t *const *obs_core_profiler_name_store_field(void);

/* Private field-pointer seam: core initialization remains a caller precondition. */
extern char *const *obs_core_global_locale_field(void);
extern signal_handler_t *const *obs_core_global_signals_field(void);
extern proc_handler_t *const *obs_core_global_procs_field(void);

/* Private-data storage remains core-owned; requires an initialized core. */
extern obs_data_t *const *obs_core_private_data_field(void);

struct obs_graphics_context {
	uint64_t last_time;
	uint64_t interval;
	uint64_t frame_time_total_ns;
	uint64_t fps_total_ns;
	uint32_t fps_total_frames;
	const char *video_thread_name;
	bool saw_display;
};

extern void *obs_graphics_thread(void *param);
/* Runs the queued graphics tasks on the caller's thread, which counts as the
 * graphics thread meanwhile. Only when there is no graphics thread. */
extern void obs_run_remaining_graphics_tasks(void);
extern void obs_close_graphics_tasks(void);
extern bool obs_graphics_thread_loop(struct obs_graphics_context *context);

extern gs_effect_t *obs_load_effect(gs_effect_t **effect, const char *file);

extern bool audio_callback(void *param, uint64_t start_ts_in, uint64_t end_ts_in, uint64_t *out_ts, uint32_t mixers,
			   struct audio_output_data *mixes);

extern struct obs_core_video_mix *get_mix_for_video(video_t *video);

extern void start_raw_video(video_t *video, const struct video_scale_info *conversion, uint32_t frame_rate_divisor,
			    void (*callback)(void *param, struct video_data *frame), void *param);
extern void stop_raw_video(video_t *video, void (*callback)(void *param, struct video_data *frame), void *param);

/* ------------------------------------------------------------------------- */
/* obs shared context data */

struct obs_weak_ref {
	volatile long refs;
	volatile long weak_refs;
};

struct obs_weak_object {
	struct obs_weak_ref ref;
	struct obs_context_data *object;
};

/* Borrowed field address; callers reject NULL before this accessor. */
struct obs_weak_object_identity_fields {
	struct obs_context_data *const *object;
};
struct obs_weak_object_identity_fields obs_weak_object_identity_fields(const obs_weak_object_t *weak);

/* Borrowed atomic native-long address; caller rejects NULL first. */
const volatile long *obs_weak_object_expired_field(const obs_weak_object_t *weak);

/* Borrowed fields; callers reject NULL before invoking these adapters. */
struct obs_weak_object_refs_fields {
	volatile long *refs;
	volatile long *weak_refs;
	struct obs_context_data *object;
};
struct obs_weak_object_refs_fields obs_weak_object_refs_fields(obs_weak_object_t *weak);
obs_weak_object_t *obs_object_refs_control(obs_object_t *object);

typedef void (*obs_destroy_cb)(void *obj);

/* Private common-context operations; callers reject NULL before access. */
obs_weak_object_t *obs_object_ref_control(const obs_object_t *object);
void obs_object_ref_destroy(obs_object_t *object);

#include "obs-object-query-fields.h"
#include "obs-scene-group-query-fields.h"
#include "obs-scene-item-parent-fields.h"
#include "obs-scene-ref-fields.h"
#include "obs-scene-source-fields.h"
#include "obs-scene-item-transition-fields.h"

/* A non-NULL context is required; the Rust query guards it before this call. */
extern void *const *obs_object_validity_field(const void *obj);

struct obs_context_data {
	char *name;
	const char *uuid;
	void *data;
	obs_data_t *settings;
	signal_handler_t *signals;
	proc_handler_t *procs;
	enum obs_obj_type type;

	struct obs_weak_object *control;
	obs_destroy_cb destroy;

	DARRAY(obs_hotkey_id) hotkeys;
	DARRAY(obs_hotkey_pair_id) hotkey_pairs;
	obs_data_t *hotkey_data;

	DARRAY(char *) rename_cache;
	pthread_mutex_t rename_cache_mutex;

	pthread_mutex_t *mutex;
	struct obs_context_data *next;
	struct obs_context_data **prev_next;

	UT_hash_handle hh;
	UT_hash_handle hh_uuid;

	bool private;

	/* The module that registered this object's type, set once at create
	 * (#5879). NULL for libobs's own types, a type registered with no
	 * loading module, and a type that is not registered. Borrowed:
	 * obs_shutdown() frees the modules before obs_free_data() destroys the
	 * objects still alive, so it must not be read from there on. */
	obs_module_t *owner;
};

/* No string lookup: for timing and counters on hot paths (#4513). */
static inline obs_module_t *obs_context_owner(const struct obs_context_data *context)
{
	return context->owner;
}

extern bool obs_context_data_init(struct obs_context_data *context, enum obs_obj_type type, obs_data_t *settings,
				  const char *name, const char *uuid, obs_data_t *hotkey_data, bool private);
extern void obs_context_init_control(struct obs_context_data *context, void *object, obs_destroy_cb destroy);
extern void obs_context_data_free(struct obs_context_data *context);

/* Outputs, encoders and services are in one registry per type, which obs-core
 * owns (#7702). Its state is behind the *_registry slots of struct
 * obs_core_data; NULL is a core without objects of that type. The hybrid keeps
 * context->next and prev_next as a mirror for the C tests and does not write
 * the first_output, first_encoder and first_service heads. */
struct obs_context_registry_slot {
	void **state;
	pthread_mutex_t *mutex;
};
/* The addresses of what a registry reads or writes in one context. */
struct obs_context_links {
	pthread_mutex_t **mutex;
	struct obs_context_data **next;
	struct obs_context_data ***prev_next;
	char *const *name;
	const bool *private;
	int type;
};
/* The registry of the public sources that are in no canvas, next to the
 * values of enum obs_obj_type. */
#define OBS_CONTEXT_REGISTRY_PUBLIC_SOURCES 100
/* The registry of the canvases that are not private, by name. */
#define OBS_CONTEXT_REGISTRY_NAMED_CANVASES 101
/* The registry that took the place of the table whose head is at this address,
 * or 0. */
extern int obs_context_registry_of_table(const void *table);
extern void obs_context_registry_slot(int type, struct obs_context_registry_slot *slot);
extern void obs_context_registry_links(struct obs_context_data *context, struct obs_context_links *links);
extern void obs_context_registry_lock(pthread_mutex_t *mutex);
extern void obs_context_registry_unlock(pthread_mutex_t *mutex);

/* The newest object of an enum obs_obj_type, and the next older one; NULL at
 * the end. The caller holds the type's mutex, which is recursive. */
extern struct obs_context_data *obs_context_registry_first(int type);
extern struct obs_context_data *obs_context_registry_next(struct obs_context_data *context);

/* The walk over all sources or the public ones, oldest first: start with
 * *place = 0; NULL is the end. A source may go between two calls. */
extern struct obs_context_data *obs_source_registry_walk(bool public_only, uint64_t *place);
/* The same over all canvases or the named ones. */
extern struct obs_context_data *obs_canvas_list_walk(bool named_only, uint64_t *place);

extern void obs_context_data_insert(struct obs_context_data *context, pthread_mutex_t *mutex, void *first);
extern void obs_context_data_insert_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *first);
extern void obs_context_data_insert_uuid(struct obs_context_data *context, pthread_mutex_t *mutex, void *first_uuid);

extern void obs_context_data_remove(struct obs_context_data *context);
extern void obs_context_data_remove_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *phead);
extern void obs_context_data_remove_uuid(struct obs_context_data *context, pthread_mutex_t *mutex, void *puuid_head);

extern void obs_context_wait(struct obs_context_data *context);

/* The old and the new name of one rename, taken while it holds
 * rename_cache_mutex. Both stay valid until the context is freed: a replaced
 * name stays in rename_cache. */
struct obs_context_names {
	const char *prev_name;
	const char *new_name;
};

/* names may be NULL. */
extern void obs_context_data_setname(struct obs_context_data *context, const char *name,
				     struct obs_context_names *names);
extern void obs_context_data_setname_ht(struct obs_context_data *context, const char *name, void *phead,
					struct obs_context_names *names);

/* The current name, read under the lock that replaces it. It stays valid as
 * the names above do. Not for a log handler: a rename can log while it holds
 * the lock. */
static inline const char *obs_context_data_name(struct obs_context_data *context)
{
	pthread_mutex_lock(&context->rename_cache_mutex);
	const char *name = context->name;
	pthread_mutex_unlock(&context->rename_cache_mutex);
	return name;
}

/* Before the UUID is replaced: a reader on another thread may still have it,
 * so it stays valid until the context is freed, as an old name does. */
static inline void obs_context_keep_uuid(struct obs_context_data *context)
{
	char *uuid = (char *)(uintptr_t)context->uuid;

	pthread_mutex_lock(&context->rename_cache_mutex);
	da_push_back(context->rename_cache, &uuid);
	pthread_mutex_unlock(&context->rename_cache_mutex);
}

/* Private shared loader context; not part of the public module API. */
struct fail_info {
	struct dstr fail_modules;
	size_t fail_count;
};

void load_all_callback(void *param, const struct obs_module_info2 *info);

/* Module search paths (obs-module-paths.c): pure, no libobs state.
 * obs_module_paths_data_dir(): a bmalloc'd data path for the module name,
 * every %module% of data_dir replaced by it and one trailing '/' taken off;
 * for a name that starts with "lib" (any case) whose path does not exist, the
 * path without "lib". NULL when that is empty.
 * obs_module_paths_find(): calls callback for every module that the search
 * path bin/data has: *ext files in bin, or, when bin has %module%, the
 * directories where bin ends before it, with the binary <name> plus
 * add_extension(), else lib<name><ext>. The info is valid for the call.
 * obs_module_paths_find_file(): a bmalloc'd data_path '/' file, or NULL when
 * that does not exist. obs-module.c keeps the search path list, the module
 * list and the loading, and passes get_module_extension() and
 * obs_host_add_module_extension(). Not exported. */
typedef void (*obs_module_add_extension_t)(struct dstr *bin_path);

char *obs_module_paths_data_dir(const char *module_name, const char *data_dir);
void obs_module_paths_find(const char *bin, const char *data, enum obs_runtime_module_type type, const char *ext,
			   obs_module_add_extension_t add_extension, obs_find_module_callback2_t callback, void *param);
char *obs_module_paths_find_file(const char *data_path, const char *file);

/* Module names and files (obs-module-names.c): pure, no libobs state.
 * obs_module_names_file_name(): the file name of a binary path, after its
 * last '/' (a pointer into path).
 * obs_module_names_module_name(): a bmalloc'd module name, the file name
 * without the length of ext at its end; NULL when that is empty.
 * obs_module_names_config_path(): a bmalloc'd config_path, one '/' when it
 * has none at the end, module_name, '/', file.
 * obs_module_names_manifest_path(): a bmalloc'd data_path, one '/' when it
 * has none at the end, "manifest.json".
 * obs_module_names_listed(): name is one of the count names.
 * obs_module_names_find_core(): calls callback for the core module name when
 * binary plus ext exists, with the data path of obs_module_paths_data_dir();
 * the info is valid for the call. obs-module.c keeps the module lists, the
 * config path, struct obs_module and the loading, and passes
 * get_module_extension(). Ported to rust/obs-core (module_names). Not
 * exported. */
const char *obs_module_names_file_name(const char *path);
char *obs_module_names_module_name(const char *file, const char *ext);
char *obs_module_names_config_path(const char *config_path, const char *module_name, const char *file);
char *obs_module_names_manifest_path(const char *data_path);
bool obs_module_names_listed(char *const *names, size_t count, const char *name);
bool obs_module_names_find_core(const char *binary, const char *name, const char *data,
				enum obs_runtime_module_type type, const char *ext,
				obs_find_module_callback2_t callback, void *param);

/* Module locale files (obs-module-locale.c): pure, no libobs state.
 * obs_module_locale_default_file(): a bmalloc'd "locale/<default_locale>.ini".
 * obs_module_locale_is_default(): locale is default_locale, ignoring case
 * (astrcmpi()).
 * obs_module_locale_file(): a bmalloc'd "/locale/<locale>.ini".
 * obs_module_load_locale() keeps the module, the lookups and the logging, and
 * passes the locales. Ported to rust/obs-core (module_locale). Not exported. */
char *obs_module_locale_default_file(const char *default_locale);
bool obs_module_locale_is_default(const char *locale, const char *default_locale);
char *obs_module_locale_file(const char *locale);

/* Context names (obs-context-names.c): pure, no libobs state. Both return a
 * bmalloc'd name, or NULL, that the caller owns. obs_context_name_dup():
 * NULL for a private context without a name, "__unnamed%04lld" from
 * *unnamed_index (then incremented) for a NULL or empty name, else a copy.
 * obs_context_name_deduplicate(): NULL when exists() says the name is
 * free, else "<name> <n>" with the first n from 2 up that it says is free.
 * obs.c keeps the counter and the name tables. Not exported. */
typedef bool (*obs_context_name_exists_t)(void *param, const char *name);

char *obs_context_name_dup(const char *name, bool private, long long *unnamed_index);
char *obs_context_name_deduplicate(const char *name, obs_context_name_exists_t exists, void *param);
/* obs_context_name_deduplicate() for the name table whose head is table,
 * which exists() is asked about with table as param. The same names, but
 * many copies of one name stay linear: it may start past suffixes it knew
 * were taken (#6515). Anything that takes a name out of a name table, or
 * empties one, calls obs_context_name_hints_forget() with the table's head
 * under that table's mutex; only that table's hints are dropped (#7778).
 * A NULL table drops every table's hints. In the C reference they are
 * obs_context_name_deduplicate() and a no-op. */
char *obs_context_name_deduplicate_table(const char *name, obs_context_name_exists_t exists, void *table);
void obs_context_name_hints_forget(void *table);

/* Source registration rules (obs-module-source-rules.c): pure, no libobs
 * state. obs_register_source_s() keeps the duplicate lookup, the module's
 * source list, the copy, the type lists, the logging and the error path, and
 * calls these in its order of checks.
 * obs_module_source_rules_list_of(): the list of a type: input, filter or
 * transition, none for a scene, unknown for any other type.
 * obs_module_source_rules_size_supported(): size is at most supported.
 * obs_module_source_rules_output_flags(): the flags, an audio-only (no
 * video) filter made async and a transition made composite, video and
 * custom draw.
 * obs_module_source_rules_check(): the first rule a source breaks, in order:
 * composite with audio, composite with async (flags, normalized), no
 * get_name, no get_width or get_height for a sync video source that is not
 * a filter or a transition (type and info_flags, the caller's), no
 * audio_render for a composite source (flags). callbacks has a
 * OBS_MODULE_SOURCE_RULES_HAS_* bit for each callback set inside the size.
 * obs_module_source_rules_versioned_id(): a bmalloc'd "<id>_v<version>",
 * the version printed as an int, or a copy of id for version 0. Ported to
 * rust/obs-core (module_source_rules). Not exported. */
enum obs_module_source_rules_list {
	OBS_MODULE_SOURCE_RULES_LIST_UNKNOWN,
	OBS_MODULE_SOURCE_RULES_LIST_NONE,
	OBS_MODULE_SOURCE_RULES_LIST_INPUT,
	OBS_MODULE_SOURCE_RULES_LIST_FILTER,
	OBS_MODULE_SOURCE_RULES_LIST_TRANSITION,
};

#define OBS_MODULE_SOURCE_RULES_HAS_GET_NAME (1 << 0)
#define OBS_MODULE_SOURCE_RULES_HAS_GET_WIDTH (1 << 1)
#define OBS_MODULE_SOURCE_RULES_HAS_GET_HEIGHT (1 << 2)
#define OBS_MODULE_SOURCE_RULES_HAS_AUDIO_RENDER (1 << 3)

enum obs_module_source_rules_error {
	OBS_MODULE_SOURCE_RULES_OK,
	OBS_MODULE_SOURCE_RULES_COMPOSITE_AUDIO,
	OBS_MODULE_SOURCE_RULES_COMPOSITE_ASYNC,
	OBS_MODULE_SOURCE_RULES_NO_GET_NAME,
	OBS_MODULE_SOURCE_RULES_NO_GET_WIDTH,
	OBS_MODULE_SOURCE_RULES_NO_GET_HEIGHT,
	OBS_MODULE_SOURCE_RULES_NO_AUDIO_RENDER,
};

enum obs_module_source_rules_list obs_module_source_rules_list_of(enum obs_source_type type);
bool obs_module_source_rules_size_supported(size_t size, size_t supported);
uint32_t obs_module_source_rules_output_flags(enum obs_source_type type, uint32_t output_flags);
enum obs_module_source_rules_error obs_module_source_rules_check(enum obs_source_type type, uint32_t info_flags,
								 uint32_t flags, uint32_t callbacks);
char *obs_module_source_rules_versioned_id(const char *id, uint32_t version);

/* Scene item visibility audio ramp (obs-scene-item-audio-actions.c, around
 * the core in obs-scene-audio-actions.c), called by obs-scene.c. apply_scene_item_audio_actions() applies the item's queued
 * show/hide actions that fall in the audio tick at ts (all of them when ts is
 * 0), fills buf (AUDIO_OUTPUT_FRAMES gains of 0 or 1, if not NULL), and
 * drops one active reference per hide. apply_scene_item_volume() does that
 * when the first queued action falls in the tick, and returns whether it
 * did. process_all_audio_actions() applies every queued action. Each takes
 * the item's actions_mutex around the core. Not exported. */
struct obs_scene_item;

void apply_scene_item_audio_actions(struct obs_scene_item *item, float *buf, uint64_t ts, size_t sample_rate);
bool apply_scene_item_volume(struct obs_scene_item *item, float *buf, uint64_t ts, size_t sample_rate);
void process_all_audio_actions(struct obs_scene_item *item, size_t sample_rate);

/* ------------------------------------------------------------------------- */
/* ref-counting  */

static inline void obs_ref_addref(struct obs_weak_ref *ref)
{
	os_atomic_inc_long(&ref->refs);
}

static inline bool obs_ref_release(struct obs_weak_ref *ref)
{
	return os_atomic_dec_long(&ref->refs) == -1;
}

static inline void obs_weak_ref_addref(struct obs_weak_ref *ref)
{
	os_atomic_inc_long(&ref->weak_refs);
}

static inline bool obs_weak_ref_release(struct obs_weak_ref *ref)
{
	return os_atomic_dec_long(&ref->weak_refs) == -1;
}

static inline bool obs_weak_ref_get_ref(struct obs_weak_ref *ref)
{
	long owners = os_atomic_load_long(&ref->refs);
	while (owners > -1) {
		if (os_atomic_compare_exchange_long(&ref->refs, &owners, owners + 1)) {
			return true;
		}
	}

	return false;
}

static inline bool obs_weak_ref_expired(struct obs_weak_ref *ref)
{
	long owners = os_atomic_load_long(&ref->refs);
	return owners < 0;
}

/* ------------------------------------------------------------------------- */
/* canvases */

struct obs_weak_canvas {
	struct obs_weak_ref ref;
	struct obs_canvas *canvas;
};

extern obs_weak_canvas_t *obs_canvas_ref_control(const obs_canvas_t *canvas);

struct obs_canvas {
	struct obs_context_data context;

	/* obs_canvas_flags */
	uint32_t flags;
	/* Video info for this canvas, FPS ignored */
	struct obs_video_info ovi;

	/* Hash table containing scenes (and groups) associated with this canvas */
	struct obs_source *sources;
	/* The same list in the hybrid, where `sources` stays NULL: a registry of
	 * obs-core (#7702), under sources_mutex too. */
	void *sources_registry;
	/* C reference only: the canvas_order of the next source, for
	 * obs_canvas_enum_scenes(). Guarded by sources_mutex. */
	uint64_t next_canvas_order;
	/* C reference only: creation order, for obs_enum_canvases(). */
	long list_order;
	pthread_mutex_t sources_mutex;

	/* For now, canvas objects mainly act as a proxy for the existing view and video mix objects,
	 * though this may change in the future. */
	struct obs_view view;
	struct obs_core_video_mix *mix;
};

#include "libobs/obs-canvas-channel-fields.h"
#include "libobs/obs-canvas-video-fields.h"
#include "libobs/obs-canvas-video-info-fields.h"

/* Private borrowed field addresses; the canvas layout remains owned by C. */
struct obs_canvas_readonly_fields {
	char *const *name;
	const char *const *uuid;
	signal_handler_t *const *signals;
	struct obs_core_video_mix *const *mix;
};
extern struct obs_canvas_readonly_fields obs_canvas_readonly_fields(const obs_canvas_t *canvas);

extern obs_canvas_t *obs_create_main_canvas(void);
extern void obs_canvas_destroy(obs_canvas_t *canvas);
extern void obs_canvas_clear_mix(obs_canvas_t *canvas);
extern void obs_free_canvas_mixes(void);
extern bool obs_canvas_has_valid_video_info(obs_canvas_t *canvas);
extern bool obs_canvas_reset_video_internal(obs_canvas_t *canvas, struct obs_video_info *ovi);
extern void obs_canvas_insert_source(obs_canvas_t *canvas, obs_source_t *source);
extern void obs_canvas_remove_source(obs_source_t *source);
extern obs_weak_canvas_t *obs_source_canvas_getter_weak(const obs_source_t *source);
extern void obs_canvas_rename_source(obs_source_t *source, const char *name);

/* ------------------------------------------------------------------------- */
/* sources  */

struct async_frame {
	struct obs_source_frame *frame;
	long unused_count;
	bool used;
};

enum audio_action_type {
	AUDIO_ACTION_VOL,
	AUDIO_ACTION_MUTE,
	AUDIO_ACTION_PTT,
	AUDIO_ACTION_PTM,
};

struct audio_action {
	uint64_t timestamp;
	enum audio_action_type type;
	union {
		float vol;
		bool set;
	};
};

struct obs_weak_source {
	struct obs_weak_ref ref;
	struct obs_source *source;
};

struct audio_cb_info {
	obs_source_audio_capture_t callback;
	void *param;
};

struct caption_cb_info {
	obs_source_caption_t callback;
	void *param;
};

enum media_action_type {
	MEDIA_ACTION_NONE,
	MEDIA_ACTION_PLAY_PAUSE,
	MEDIA_ACTION_RESTART,
	MEDIA_ACTION_STOP,
	MEDIA_ACTION_NEXT,
	MEDIA_ACTION_PREVIOUS,
	MEDIA_ACTION_SET_TIME,
};

struct media_action {
	enum media_action_type type;
	union {
		bool pause;
		int64_t ms;
	};
};

struct obs_source {
	struct obs_context_data context;
	struct obs_source_info info;

	/* general exposed flags that can be set for the source */
	uint32_t flags;
	uint32_t default_flags;
	uint32_t last_obs_ver;

	/* indicates ownership of the info.id buffer */
	bool owns_info_id;

	/* signals to call the source update in the video thread */
	long defer_update_count;

	/* the settings while the deferred update callback runs
	 * (obs-source-settings-overlap.h) */
	pthread_mutex_t settings_mutex;
	pthread_t settings_thread;
	obs_data_t *settings_snapshot;
	obs_data_t *settings_pending;
	bool settings_pending_clear;
	volatile bool settings_waiting;

	/* ensures show/hide are only called once */
	volatile long show_refs;

	/* ensures activate/deactivate are only called once */
	volatile long activate_refs;

	/* source is in the process of being destroyed */
	volatile long destroying;

	/* used to indicate that the source has been removed and all
	 * references to it should be released (not exactly how I would prefer
	 * to handle things but it's the best option). Atomic: the render threads read it (#2105). */
	volatile bool removed;

	/*  used to indicate if the source should show up when queried for user ui */
	bool temp_removed;

	bool active;
	bool showing;

	/* used to temporarily disable sources if needed */
	bool enabled;

	/* hint to allow sources to render more quickly */
	bool texcoords_centered;

	/* timing (if video is present, is based upon video) */
	/* timing_set, timing_adjust: under audio_buf_mutex once the source runs */
	volatile bool timing_set;
	volatile uint64_t timing_adjust;
	uint64_t resample_offset;
	/* where the next packet into the resampler continues the last one */
	uint64_t next_resample_in_ts;
	uint64_t next_audio_ts_min;
	uint64_t next_audio_sys_ts_min;
	uint64_t last_frame_ts;
	/* the timestamp of the latest frame the source output, before any async
	 * filter, 0 for none: the clock of the source's video, which the audio
	 * follows only when it runs on it too (#3747). Under audio_buf_mutex. */
	uint64_t last_output_frame_ts;
	/* the timing adjust of audio on a clock of its own (not within MAX_TS_VAR
	 * of last_output_frame_ts), apart from the video's timing_adjust, which
	 * every shown frame moves: else each packet after a frame would be placed
	 * by when it arrived, not by its timestamp. Under audio_buf_mutex. */
	uint64_t own_clock_timing_adjust;
	bool own_clock_timing_set;
	/* clock drift compensation that libobs turned on for audio on a clock of
	 * its own, ORed into async_compensation where the resampler is made, and
	 * the filter of its error (#4182). The flag is atomic: process_audio()
	 * reads it without audio_buf_mutex. The filter is under
	 * audio_buf_mutex. */
	volatile bool own_clock_compensation;
	struct obs_source_own_clock_drift own_clock_drift;
	uint64_t last_sys_timestamp;
	bool async_rendered;

	/* audio */
	bool audio_failed;
	bool audio_pending;
	bool pending_stop;
	bool audio_active;
	volatile bool user_muted;
	bool muted;
	struct obs_source *next_audio_source;
	struct obs_source **prev_next_audio_source;
	uint64_t audio_ts;
	struct deque audio_input_buf[MAX_AUDIO_CHANNELS];
	size_t last_audio_input_buf_size;
	/* The audio queue counters the source profiler reads (#5996), atomic:
	 * the sample frames buffered after the last mix, and running totals of
	 * the ms of audio buffering libobs added because of the source, the
	 * sample frames it dropped and its audio restarts. See
	 * obs_source_profiler_audio_counters(). */
	volatile long audio_queue_frames;
	volatile long audio_buffering_added_ms;
	volatile long audio_frames_dropped;
	volatile long audio_restarts;
	/* The audio filter counters the source profiler reads (#6015), atomic,
	 * on a filter with filter_audio: running totals of the ns its
	 * filter_audio calls took and of the calls, and the slowest call since
	 * the profiler read them. See obs_source_profiler_audio_filter_counters(). */
	volatile long audio_filter_ns;
	volatile long audio_filter_calls;
	volatile long audio_filter_max_ns;
	DARRAY(struct audio_action) audio_actions;
	float *audio_output_buf[MAX_AUDIO_MIXES][MAX_AUDIO_CHANNELS];
	/* See obs-source-audio-known-zero.h. */
	uint8_t audio_output_zero_channels[MAX_AUDIO_MIXES];
	float *audio_mix_buf[MAX_AUDIO_CHANNELS];
	struct resample_info sample_info;
	audio_resampler_t *resampler;
	/* the obs_audio_output_generation() the resampler and the audio storage
	 * were made for, read and written by the input path only (#8195) */
	long audio_output_generation;
	pthread_mutex_t audio_actions_mutex;
	pthread_mutex_t audio_buf_mutex;
	pthread_mutex_t audio_mutex;
	pthread_mutex_t audio_cb_mutex;
	DARRAY(struct audio_cb_info) audio_cb_list;
	struct obs_audio_data audio_data;
	size_t audio_storage_size;
	uint32_t audio_mixers;
	/* written and read under audio_buf_mutex once the source runs */
	float user_volume;
	float volume;
	/* written and read under audio_buf_mutex once the source runs */
	int64_t sync_offset;
	int64_t last_sync_offset;
	/* written and read under audio_buf_mutex once the source runs */
	float balance;
	/* audio_is_duplicated: tracks whether a source appears multiple times in the audio tree during this tick */
	bool audio_is_duplicated;

	/* async video data */
	gs_texture_t *async_textures[MAX_AV_PLANES];
	gs_texrender_t *async_texrender;
	struct obs_source_frame *cur_async_frame;
	bool async_gpu_conversion;
	enum video_format async_format;
	bool async_full_range;
	uint8_t async_trc;
	enum video_format async_cache_format;
	bool async_cache_full_range;
	uint8_t async_cache_trc;
	enum gs_color_format async_texture_formats[MAX_AV_PLANES];
	int async_channel_count;
	long async_rotation;
	bool async_flip;
	bool async_linear_alpha;
	volatile bool async_active;
	/* async_textures still hold a frame from before the last
	 * obs_source_output_video(source, NULL) */
	volatile bool async_textures_stale;
	bool async_update_texture;
	bool async_unbuffered;
	bool async_decoupled;
	volatile bool async_compensation;
	bool last_async_compensation;
	struct obs_source_frame *async_preload_frame;
	DARRAY(struct async_frame) async_cache;
	DARRAY(struct obs_source_frame *) async_frames;
	/* The frame queue counters the source profiler reads (#5992), atomic:
	 * the frames queued when pacing last looked, and running totals of the
	 * frames the source output, pacing dropped, and cache_video() refused
	 * with a full queue. See obs_source_profiler_async_counters(). */
	volatile long async_queue_seen;
	volatile long async_frames_received;
	volatile long async_frames_dropped;
	volatile long async_frames_refused;
	pthread_mutex_t async_mutex;
	uint32_t async_width;
	uint32_t async_height;
	uint32_t async_cache_width;
	uint32_t async_cache_height;
	uint32_t async_convert_width[MAX_AV_PLANES];
	uint32_t async_convert_height[MAX_AV_PLANES];
	uint64_t async_last_rendered_ts;

	pthread_mutex_t caption_cb_mutex;
	DARRAY(struct caption_cb_info) caption_cb_list;

	/* async video deinterlacing */
	uint64_t deinterlace_offset;
	uint64_t deinterlace_frame_ts;
	gs_effect_t *deinterlace_effect;
	struct obs_source_frame *prev_async_frame;
	gs_texture_t *async_prev_textures[MAX_AV_PLANES];
	gs_texrender_t *async_prev_texrender;
	uint32_t deinterlace_half_duration;
	/* enum obs_deinterlace_mode. Written under graphics, read with no common
	 * lock by async_tick() and the getter: os_atomic_*_long() only
	 * (obs-rust/obs-studio#7385). */
	volatile long deinterlace_mode;
	bool deinterlace_top_first;
	bool deinterlace_rendered;

	/* filters */
	struct obs_source *filter_parent;
	struct obs_source *filter_target;
	DARRAY(struct obs_source *) filters;
	pthread_mutex_t filter_mutex;
	/* The calls into the filters without filter_mutex (#7921), guarded by
	 * it: NULL until the first one, then owned by Rust, or by
	 * obs-source-filter-walk.c.h in the C reference. */
	void *filter_walk_state;
	/* filters.num, for the render, which reads it without filter_mutex.
	 * Every change of the list stores it under the lock:
	 * obs_source_filters_publish() and obs_source_has_filters() only
	 * (#7746). */
	volatile long filters_published;
	gs_texrender_t *filter_texrender;
	enum obs_allow_direct_render allow_direct;
	bool rendering_filter;
	bool filter_bypass_active;
	volatile bool backdrop_enabled;

	/* sources specific hotkeys */
	obs_hotkey_pair_id mute_unmute_key;
	obs_hotkey_id push_to_mute_key;
	obs_hotkey_id push_to_talk_key;
	bool push_to_mute_enabled;
	bool push_to_mute_pressed;
	bool user_push_to_mute_pressed;
	bool push_to_talk_enabled;
	bool push_to_talk_pressed;
	bool user_push_to_talk_pressed;
	uint64_t push_to_mute_delay;
	uint64_t push_to_mute_stop_time;
	uint64_t push_to_talk_delay;
	uint64_t push_to_talk_stop_time;

	/* transitions */
	uint64_t transition_start_time;
	uint64_t transition_duration;
	pthread_mutex_t transition_tex_mutex;
	gs_texrender_t *transition_texrender[2];
	pthread_mutex_t transition_mutex;
	obs_source_t *transition_sources[2];
	float transition_manual_clamp;
	float transition_manual_torque;
	float transition_manual_target;
	float transition_manual_val;
	/* Atomic: the graphics and audio threads and any caller read and write
	 * these, also with no lock held (#3570). */
	volatile bool transitioning_video;
	volatile bool transitioning_audio;
	bool transition_source_active[2];
	uint32_t transition_alignment;
	/* Atomic, and they hold a uint32_t: every source size read reaches them,
	 * and the tick writes them outside the lock (#3570). */
	volatile long transition_actual_cx;
	volatile long transition_actual_cy;
	volatile long transition_cx;
	volatile long transition_cy;
	uint32_t transition_fixed_duration;
	bool transition_use_fixed_duration;
	enum obs_transition_mode transition_mode;
	enum obs_transition_scale_type transition_scale_type;
	struct matrix4 transition_matrices[2];

	/* color space */
	gs_texrender_t *color_space_texrender;

	/* audio monitoring */
	struct audio_monitor *monitor;
	/* written and read under audio_buf_mutex once the source runs */
	enum obs_monitoring_type monitoring_type;
	volatile bool monitoring_enabled;
	/* changes of monitoring_enabled that the monitor does not follow yet; the
	 * thread that makes it 1 starts and stops the monitor (#7982), and only
	 * that thread uses monitoring_running */
	volatile long monitoring_changes;
	bool monitoring_running;
	/* obs_source_set_monitoring_type(MONITOR_ONLY) set the mute, and nothing
	 * has set it since (#2447) */
	volatile bool monitor_only_muted;
	obs_hotkey_pair_id monitor_on_off_key;
	struct monitoring_mix_source *monitoring_mix_source;

	/* media action queue */
	DARRAY(struct media_action) media_actions;
	pthread_mutex_t media_actions_mutex;

	/* private data */
	obs_data_t *private_settings;

	/* canvas this source belongs to (only used for scenes);
	 * guarded by obs_source_canvas_link_mutex() */
	obs_weak_canvas_t *canvas;
	/* Hybrid only: the source is in the list of a canvas, which is then not
	 * freed yet. The canvas's destroy clears it under
	 * obs_source_canvas_link_mutex(). */
	bool listed_in_canvas;
	/* C reference only: the source's place in its canvas, which a rename
	 * does not change. */
	uint64_t canvas_order;
};

/* The lock on source->canvas: the source's rename mutex, which is taken last
 * (after a canvas's sources_mutex). While it is held no callback runs and no
 * other lock is waited for, except the leaf lock of the name hints. */
static inline pthread_mutex_t *obs_source_canvas_link_mutex(const obs_source_t *source)
{
	return (pthread_mutex_t *)(uintptr_t)&source->context.rename_cache_mutex;
}

/* The registry of one canvas's sources (obs-core, #7702). `registry` is the
 * address of canvas->sources_registry. The caller of all but the insert holds
 * canvas->sources_mutex; the insert takes it. */
extern void obs_canvas_registry_insert(void **registry, pthread_mutex_t *mutex, struct obs_context_data *context);
extern void obs_canvas_registry_remove(void **registry, struct obs_context_data *context);
extern bool obs_canvas_registry_contains(void **registry, struct obs_context_data *context);
/* Takes the oldest source out; NULL when there is none. */
extern struct obs_context_data *obs_canvas_registry_take(void **registry);

/* Borrowed field addresses only; no locking, type validation or references.
 * The caller keeps the filter live and synchronizes exactly as for the C getters. */
struct obs_source_filter_relationship_fields {
	obs_source_t *const *parent;
	obs_source_t *const *target;
};
struct obs_source_filter_relationship_fields obs_source_filter_relationship_fields(const obs_source_t *filter);
/* Borrowed field addresses only: no Rust mirror of the private source layout,
 * ownership, synchronization, or getter decisions in the C adapter. */
#include "libobs/obs-source-deinterlace-texture-fields.h"
#include "libobs/obs-source-audio-known-zero.h"
#include "libobs/obs-source-settings-overlap.h"

struct obs_source_deinterlace_fields {
	/* Atomic storage: os_atomic_load_long(). */
	const volatile long *mode;
	const bool *top_first;
};

struct obs_source_deinterlace_fields obs_source_deinterlace_fields(const obs_source_t *source);
/* Non-NULL live source required. Borrowed atomic storage; no lock or mutation.
 * The compensation setter stores and the getter (#5595) loads through it. */
volatile bool *obs_source_async_compensation_field(obs_source_t *source);

/* Borrowed addresses only; Rust owns the getter decisions and reads only the
 * requested field under the original caller's synchronization contract. The
 * unbuffered setter (#5595) rejects NULL first and stores through the
 * unbuffered address of its non-const source. */
struct obs_source_async_flag_fields {
	const bool *unbuffered;
	const bool *decoupled;
};
struct obs_source_async_flag_fields obs_source_async_flag_fields(const obs_source_t *source);
/* The async_last_rendered_ts address, for the Rust obs_source_get_last_async_ts()
 * (#5766). Non-NULL only: the C getter dereferences without a check. */
const uint64_t *obs_source_async_last_ts_field(const obs_source_t *source);

/* Private operations for the Rust async-decoupling core; source is live and non-NULL. */
void obs_source_async_decoupled_store(obs_source_t *source, bool value);

/* Borrowed addresses only; source must be non-NULL and live. No ownership or
 * synchronization changes, and each getter reads only its requested field.
 * The centered-texture setter (#5599) rejects NULL first and stores through
 * the texcoords_centered address of its non-const source. */
struct obs_source_boolean_query_fields {
	const bool *texcoords_centered;
	const bool *hidden;
};
struct obs_source_boolean_query_fields obs_source_boolean_query_fields(const obs_source_t *source);

/* Enabled setter adapters: caller rejects NULL and retains the source lifetime. */
bool *obs_source_enabled_setter_field(obs_source_t *source);
signal_handler_t *obs_source_enabled_setter_signals(obs_source_t *source);

/* Borrowed procedure-handler address. Caller rejects NULL before access. */
/* The filter count, read under filter_mutex; caller rejects NULL. */
extern size_t obs_source_filter_count_read(const obs_source_t *source);

/* Caller rejects NULL before taking the writable rotation address. */
extern long *obs_source_async_rotation_fields(obs_source_t *source);

/* The filter list for the obs-source shims (obs-source-filter-list-fields.c.h):
 * count and at only between lock and unlock. */
extern void obs_source_filters_lock(obs_source_t *source);
extern void obs_source_filters_unlock(obs_source_t *source);
extern size_t obs_source_filters_count(const obs_source_t *source);
extern obs_source_t *obs_source_filters_at(const obs_source_t *source, size_t index);

/* Borrowed array under filter_mutex; callers reject NULL before locking. */
extern obs_source_t *const *obs_source_filter_index_lock(obs_source_t *source, size_t *count);
extern void obs_source_filter_index_unlock(obs_source_t *source);

/* Retargets every filter of the list (obs-source.c.h), called with
 * filter_mutex held; obs-source-filter-set-order.c.h calls it after a move. */
extern void reorder_filter_targets(obs_source_t *source);

/* filter_parent and filter_target, read by a size query and by plugins without
 * filter_mutex (#7921). */
static inline obs_source_t *obs_filter_link_load(struct obs_source *const *link)
{
#if defined(__GNUC__) || defined(__clang__)
	return __atomic_load_n(link, __ATOMIC_ACQUIRE);
#else
	/* MSVC: volatile alone gives no order on ARM64 */
	return (obs_source_t *)_InterlockedCompareExchangePointer((void *volatile *)link, NULL, NULL);
#endif
}

static inline void obs_filter_link_store(struct obs_source **link, obs_source_t *source)
{
#if defined(__GNUC__) || defined(__clang__)
	__atomic_store_n(link, source, __ATOMIC_RELEASE);
#else
	_InterlockedExchangePointer((void *volatile *)link, source);
#endif
}

/* context.name, replaced on rename while readers may read it without
 * rename_cache_mutex: obs_source_get_name() stays lock-free so a log handler
 * can call it (#7748), and the name readers take no lock. Load and store the
 * pointer atomically (#8027); the old name stays alive in the rename cache, so
 * a reader that loads the pointer still has a valid string. */
static inline char *obs_context_name_load(const struct obs_context_data *context)
{
#if defined(__GNUC__) || defined(__clang__)
	return __atomic_load_n(&context->name, __ATOMIC_ACQUIRE);
#else
	/* MSVC: volatile alone gives no order on ARM64 */
	return (char *)_InterlockedCompareExchangePointer((void *volatile *)&context->name, NULL, NULL);
#endif
}

static inline void obs_context_name_store(struct obs_context_data *context, char *name)
{
#if defined(__GNUC__) || defined(__clang__)
	__atomic_store_n(&context->name, name, __ATOMIC_RELEASE);
#else
	_InterlockedExchangePointer((void *volatile *)&context->name, name);
#endif
}

/* Called with filter_mutex held, after each change of source->filters. */
static inline void obs_source_filters_publish(struct obs_source *source)
{
	os_atomic_set_long(&source->filters_published, (long)source->filters.num);
}

/* Whether the source has a filter, without filter_mutex: the render's route
 * (#7746). It may be out of date by the time the caller acts on it; the
 * filter draw checks the list again under the lock. */
static inline bool obs_source_has_filters(const struct obs_source *source)
{
	return os_atomic_load_long(&source->filters_published) != 0;
}

/* filters.num, read under filter_mutex: the list is changed under it while
 * other threads render the source or count its filters (#7746). The mutex is
 * recursive, so a caller that holds it can read too. */
static inline size_t obs_source_filter_num(const struct obs_source *source)
{
	pthread_mutex_t *mutex = (pthread_mutex_t *)(uintptr_t)&source->filter_mutex;
	pthread_mutex_lock(mutex);
	const size_t num = source->filters.num;
	pthread_mutex_unlock(mutex);
	return num;
}

/* A call into the filters of a source without its filter_mutex
 * (obs-source-filter-walk.c.h). Every filter that is in the list at any
 * time between begin and end stays alive until end: the list owns a reference
 * on it. The one exception is a filter that a plugin released once too often:
 * obs_source_destroy() takes it out of the list and no walk keeps it alive.
 * Begin runs with
 * filter_mutex held, end without it; end tells whether a filter left the list
 * since begin or the list now starts with another one.
 *
 * No other move matters. A query starts at the first filter, enabled or not,
 * and gets to the others through filter_target; a disabled filter passes the
 * question on. A move never clears a target, and no single write of
 * reorder_filter_targets() makes a circle, so the query always gets to the
 * source and answers for the old order, the new one, or a step between them.
 * Existing C tests require that a move writes nothing to the source, so it is
 * not counted. */
struct obs_source_filter_walk {
	obs_source_t *ref;
	const obs_source_t *first;
	unsigned long changes;
};
extern struct obs_source_filter_walk obs_source_filter_walk_begin(obs_source_t *source);
extern bool obs_source_filter_walk_end(obs_source_t *source, struct obs_source_filter_walk walk);
/* A filter left the list, or the list was replaced. With filter_mutex held. */
extern void obs_source_filter_left(obs_source_t *source);
/* Gives up the list's reference on a filter that has left the list, once no
 * walk can still use it. Without filter_mutex. */
extern void obs_source_filter_release(obs_source_t *source, obs_source_t *filter);
/* Frees the state of the walks, with the source. */
extern void obs_source_filter_walks_free(obs_source_t *source);
/* obs-source-filter-walk-fields.c.h: the slot of that state, and a release on
 * the destruction thread, without the caller's locks. */
extern void **obs_source_filter_walk_state(obs_source_t *source);
extern void obs_source_filter_walk_release_later(obs_source_t *filter);

/* A filter's target with a strong reference, read under its parent's
 * filter_mutex, which obs_source_filter_remove() and the reorders hold while
 * they relink the chain. A filter that draws its target holds it for the
 * draw, so a target removed and released by another thread meanwhile is not
 * destroyed under it (#7736). NULL without a target; release it with
 * obs_source_release(). */
static inline obs_source_t *obs_filter_get_target_ref(obs_source_t *filter)
{
	obs_source_t *parent = obs_filter_link_load(&filter->filter_parent);
	obs_source_t *target;

	if (!parent)
		return obs_source_get_ref(obs_filter_link_load(&filter->filter_target));

	pthread_mutex_lock(&parent->filter_mutex);
	target = obs_source_get_ref(obs_filter_link_load(&filter->filter_target));
	pthread_mutex_unlock(&parent->filter_mutex);
	return target;
}

/* obs-source.c.h's filter naming and compatibility check, called by the
 * filter copies of obs-source-copy-filters.c.h. */
extern char *get_new_filter_name(obs_source_t *dst, const char *name);
extern bool filter_compatible(obs_source_t *source, obs_source_t *filter);
/* Copies src's filters onto dst (obs-source-copy-filters.c.h); called by
 * obs_source_duplicate() and obs_source_copy_filters(). */
extern void obs_source_duplicate_filters(obs_source_t *dst, obs_source_t *src, bool private);

/* Takes filter off source's list without releasing it
 * (obs-source-filter-remove.c.h); obs_source_destroy() calls it for a filter
 * leaving its parent, obs_source_filter_remove() before its release. */
extern bool obs_source_filter_remove_refless(obs_source_t *source, obs_source_t *filter);

/* Read-only missing-files dispatch snapshot; caller rejects NULL first. */
struct obs_source_missing_files_getter_fields {
	void *data;
	obs_missing_files_t *(*callback)(void *data);
};
extern struct obs_source_missing_files_getter_fields obs_source_missing_files_getter_fields(const obs_source_t *source);

/* Callback values and borrowed settings address. Callers reject NULL first. */
struct obs_source_properties_fields {
	obs_properties_t *(*legacy)(void *data);
	obs_properties_t *(*modern)(void *data, void *type_data);
	void (*defaults)(obs_data_t *settings);
	void (*defaults2)(void *type_data, obs_data_t *settings);
	void *type_data;
	void *data;
	obs_data_t *const *settings;
};
struct obs_source_properties_fields obs_source_properties_info_fields(const struct obs_source_info *info);
struct obs_source_properties_fields obs_source_properties_instance_fields(const obs_source_t *source);

/* Audio-capture list address and mutex operations for Rust registration. Non-NULL only. */
extern struct darray *obs_source_audio_capture_callback_fields(obs_source_t *source);
extern void obs_source_audio_capture_callback_lock(obs_source_t *source);
extern void obs_source_audio_capture_callback_unlock(obs_source_t *source);

/* Caption list addresses and mutex operations for Rust registration. Non-NULL only. */
extern struct darray *obs_source_caption_callback_fields(obs_source_t *source);
extern void obs_source_caption_callback_lock(obs_source_t *source);
extern void obs_source_caption_callback_unlock(obs_source_t *source);
/* destroying(source), for the Rust obs_source_output_cea708(). Non-NULL only. */
extern bool obs_source_caption_callback_destroying(const obs_source_t *source);

/* Borrowed signal and procedure handler addresses. Caller rejects NULL before access. */
struct obs_source_handler_getters_fields {
	signal_handler_t *const *signal;
	proc_handler_t *const *proc;
};
extern struct obs_source_handler_getters_fields obs_source_handler_getters_fields(const obs_source_t *source);

/* Borrowed type-data member address; caller rejects NULL before access. */
/* Private registered-identity field addresses; callers must reject NULL. */
extern const enum obs_source_type *obs_source_type_id_type_field(const obs_source_t *source);
extern const char *const *obs_source_type_id_id_field(const obs_source_t *source);

struct obs_source_type_data_fields {
	void *const *data;
};
extern struct obs_source_type_data_fields obs_source_type_data_fields(const obs_source_t *source);
/* Borrowed interaction values; caller rejects NULL before reading them. */
struct obs_source_interaction_fields {
	uint32_t flags;
	void *data;
	void (*mouse_click)(void *data, const struct obs_mouse_event *event, int32_t type, bool mouse_up,
			    uint32_t click_count);
	void (*mouse_move)(void *data, const struct obs_mouse_event *event, bool mouse_leave);
	void (*mouse_wheel)(void *data, const struct obs_mouse_event *event, int x_delta, int y_delta);
	void (*focus)(void *data, bool focus);
	void (*key_click)(void *data, const struct obs_key_event *event, bool key_up);
};
extern struct obs_source_interaction_fields obs_source_interaction_fields(const obs_source_t *source);

/* Borrowed identity field addresses. Caller must reject NULL before access. */
struct obs_source_identity_getter_fields {
	const char *const *uuid;
	const char *const *unversioned_id;
};
struct obs_source_identity_getter_fields obs_source_identity_getter_fields(const obs_source_t *source);

/* Non-NULL live source only; caller loads the returned bool atomically. */
extern const bool *obs_source_audio_active_field(const obs_source_t *source);

/* Borrowed field addresses only. The caller checks non-NULL before this
 * accessor and holds audio_mutex for every value read. */
struct obs_source_push_query_fields {
	void *audio_mutex;
	const bool *mute_enabled;
	const bool *talk_enabled;
	const uint64_t *mute_delay;
	const uint64_t *talk_delay;
};
struct obs_source_push_query_fields obs_source_push_query_fields(obs_source_t *source);

/* Borrowed field addresses only. Caller checks non-NULL and keeps the source
 * live under the original getters' synchronization contract. */
struct obs_source_state_getter_fields {
	const uint32_t *flags;
	const bool *enabled;
	const uint32_t *last_obs_version;
};
struct obs_source_state_getter_fields obs_source_state_getter_fields(const obs_source_t *source);

struct obs_source_base_size_fields {
	enum obs_source_type const *source_type;
	void *const *data;
	uint32_t (*const *get_width)(void *);
	uint32_t (*const *get_height)(void *);
	obs_source_t *const *filter_parent;
	obs_source_t *const *filter_target;
	bool const *enabled;
	bool const volatile *async_active;
	long const *async_rotation;
	long const volatile *transition_width;
	long const volatile *transition_height;
	uint32_t const *async_width;
	uint32_t const *async_height;
};
struct obs_source_base_size_fields obs_source_base_size_fields(const obs_source_t *source);

uint32_t obs_source_base_width(const obs_source_t *source);
uint32_t obs_source_base_height(const obs_source_t *source);

extern struct obs_source_info *get_source_info(const char *id);
/* Private borrowed source-type snapshot, measured against the real header. */
struct obs_source_type_info_fields {
	const char *(*get_name)(void *type_data);
	void *type_data;
	uint32_t output_flags;
	bool has_properties;
	bool has_properties2;
};
struct obs_source_type_info_fields obs_source_type_info_fields(const struct obs_source_info *info);
/* Private registry view for the Rust get_source_info, get_source_info2 and
 * obs_enable_source_type (obs-source-info-lookup-fields.c.h). */
extern size_t obs_source_info_lookup_count(void);
extern struct obs_source_info *obs_source_info_lookup_entry(size_t index);
extern const char *obs_source_info_lookup_id(const struct obs_source_info *info);
extern const char *obs_source_info_lookup_unversioned_id(const struct obs_source_info *info);
extern uint32_t obs_source_info_lookup_version(const struct obs_source_info *info);
extern uint32_t obs_source_info_lookup_output_flags(const struct obs_source_info *info);
extern void obs_source_info_lookup_set_output_flags(struct obs_source_info *info, uint32_t flags);
extern struct obs_source_info *get_source_info2(const char *unversioned_id, uint32_t ver);
extern bool obs_source_context_initialize(obs_source_t *source, obs_data_t *settings, const char *name,
					  const char *uuid, obs_data_t *hotkeys, bool private);
extern bool obs_source_context_register(obs_source_t *source, const char **signals);

extern bool obs_source_init_context(struct obs_source *source, obs_data_t *settings, const char *name, const char *uuid,
				    obs_data_t *hotkey_data, bool private);

extern bool obs_transition_init(obs_source_t *transition);
extern void obs_transition_free(obs_source_t *transition);
extern void obs_transition_tick(obs_source_t *transition, float t);
extern void obs_transition_enum_sources(obs_source_t *transition, obs_source_enum_proc_t enum_callback, void *param);
extern void obs_transition_save(obs_source_t *source, obs_data_t *data);
extern void obs_transition_load(obs_source_t *source, obs_data_t *data);

struct audio_monitor *audio_monitor_create(obs_source_t *source);
/* With monitoring_mutex held. A backend may only note the monitor here and
 * open it again in audio_monitor_reset_finish(). */
void audio_monitor_reset(struct audio_monitor *monitor);
/* Without monitoring_mutex, after a pass of audio_monitor_reset(): finishes
 * the resets that pass noted (obs-rust/obs-studio#7981). */
void audio_monitor_reset_finish(void);
extern void audio_monitor_destroy(struct audio_monitor *monitor);

extern obs_source_t *obs_source_create_canvas(obs_canvas_t *canvas, const char *id, const char *name,
					      obs_data_t *settings, obs_data_t *hotkey_data);
extern obs_source_t *obs_source_create_private_with_canvas(obs_canvas_t *canvas, const char *id, const char *name,
							   obs_data_t *settings);
extern obs_source_t *obs_source_create_set_last_ver(obs_canvas_t *canvas, const char *id, const char *name,
						    const char *uuid, obs_data_t *settings, obs_data_t *hotkey_data,
						    uint32_t last_obs_ver, bool is_private);

/* Private live-source seam for the Rust save/load orchestrator. */
extern void *obs_source_save_load_data(obs_source_t *source);
extern void obs_source_save_load_callback(obs_source_t *source, bool save);
extern void obs_source_save_load_signal(obs_source_t *source, bool save);

extern void obs_source_destroy(struct obs_source *source);
extern void obs_source_addref(obs_source_t *source);

static inline void obs_source_dosignal(struct obs_source *source, const char *signal_obs, const char *signal_source)
{
	struct calldata data;
	uint8_t stack[128];

	calldata_init_fixed(&data, stack, sizeof(stack));
	calldata_set_ptr(&data, "source", source);
	if (signal_obs && !source->context.private)
		signal_handler_signal(obs->signals, signal_obs, &data);
	if (signal_source)
		signal_handler_signal(source->context.signals, signal_source, &data);
}

static inline void obs_source_dosignal_canvas(struct obs_source *source, struct obs_canvas *canvas,
					      const char *signal_obs, const char *signal_source)
{
	struct calldata data;
	uint8_t stack[128];

	calldata_init_fixed(&data, stack, sizeof(stack));
	calldata_set_ptr(&data, "source", source);
	calldata_set_ptr(&data, "canvas", canvas);
	if (signal_obs && !source->context.private)
		signal_handler_signal(obs->signals, signal_obs, &data);
	if (signal_source)
		signal_handler_signal(source->context.signals, signal_source, &data);
}

/* maximum timestamp variance in nanoseconds */
#define MAX_TS_VAR 2000000000ULL

/* unless the value is 3+ hours worth of frames, this won't overflow */
static inline uint64_t conv_frames_to_time(const size_t sample_rate, const size_t frames)
{
	if (!sample_rate)
		return 0;

	return util_mul_div64(frames, 1000000000ULL, sample_rate);
}

/* obs-source-audio-output.c: audio_buf_mutex is held around the reset
 * functions */
extern void reset_audio_timing(obs_source_t *source, uint64_t timestamp, uint64_t os_time);
extern void reset_audio_data(obs_source_t *source, uint64_t os_time);
extern void reset_audio_data_at_sys_time(obs_source_t *source, uint64_t os_time);
extern void source_output_audio_data(obs_source_t *source, const struct audio_data *data);

static inline bool destroying(const struct obs_source *source)
{
	return os_atomic_load_long(&source->destroying);
}

/* Adapters for the Rust obs_source_show_preloaded_video()
 * (obs-source-show-preloaded-video-fields.c.h). Non-NULL only. */
extern bool obs_source_preloaded_video_has_frame(const obs_source_t *source);
extern void obs_source_preloaded_video_enter_graphics(void);
extern void obs_source_preloaded_video_set_texture_size(obs_source_t *source);
extern void obs_source_preloaded_video_update_textures(obs_source_t *source);
extern void obs_source_preloaded_video_mark_fresh(obs_source_t *source);
extern void obs_source_preloaded_video_mark_active(obs_source_t *source);
extern void obs_source_preloaded_video_leave_graphics(void);
extern void obs_source_preloaded_video_lock_async(obs_source_t *source);
extern uint64_t obs_source_preloaded_video_last_frame_ts(const obs_source_t *source);
extern void obs_source_preloaded_video_unlock_async(obs_source_t *source);
extern bool obs_source_preloaded_video_monitor_only(const obs_source_t *source);
extern uint64_t obs_source_preloaded_video_now(void);
extern void obs_source_preloaded_video_reset_timing(obs_source_t *source, uint64_t timestamp, uint64_t os_time);
extern void obs_source_preloaded_video_reset_data(obs_source_t *source, uint64_t os_time);

/* obs-source-async-filter.c.h (#5917), for obs_source_output_audio(), with
 * filter_mutex held */
extern struct obs_audio_data *filter_async_audio(obs_source_t *source, struct obs_audio_data *in);

/* obs-source.c, for source_output_audio_data() */
extern void source_signal_audio_data(obs_source_t *source, const struct audio_data *in, bool muted);
extern bool source_muted(obs_source_t *source, uint64_t os_time);
/* obs-source-muted-volume.c.h, for apply_audio_volume() and apply_audio_actions() */
extern float get_source_volume(obs_source_t *source, uint64_t os_time);
/* obs-source-audio-volume-apply.c.h, for custom_audio_render() and
 * process_audio_source_tick(): the volume and the queued audio actions */
extern void obs_source_apply_audio_volume(obs_source_t *source, uint32_t mixers, size_t channels, size_t sample_rate);

static inline bool frame_out_of_bounds(const obs_source_t *source, uint64_t ts)
{
	if (ts < source->last_frame_ts)
		return ((source->last_frame_ts - ts) > MAX_TS_VAR);
	else
		return ((ts - source->last_frame_ts) > MAX_TS_VAR);
}

static inline enum gs_color_format convert_video_format(enum video_format format, enum video_trc trc)
{
	switch (trc) {
	case VIDEO_TRC_PQ:
	case VIDEO_TRC_HLG:
		return GS_RGBA16F;
	default:
		switch (format) {
		case VIDEO_FORMAT_RGBA:
			return GS_RGBA;
		case VIDEO_FORMAT_BGRA:
		case VIDEO_FORMAT_I40A:
		case VIDEO_FORMAT_I42A:
		case VIDEO_FORMAT_YUVA:
		case VIDEO_FORMAT_AYUV:
			return GS_BGRA;
		case VIDEO_FORMAT_I010:
		case VIDEO_FORMAT_P010:
		case VIDEO_FORMAT_I210:
		case VIDEO_FORMAT_I412:
		case VIDEO_FORMAT_YA2L:
		case VIDEO_FORMAT_P216:
		case VIDEO_FORMAT_P416:
		case VIDEO_FORMAT_V210:
		case VIDEO_FORMAT_R10L:
			return GS_RGBA16F;
		default:
			return GS_BGRX;
		}
	}
}

static inline enum gs_color_space convert_video_space(enum video_format format, enum video_trc trc)
{
	enum gs_color_space space = GS_CS_SRGB;
	if (convert_video_format(format, trc) == GS_RGBA16F) {
		switch (trc) {
		case VIDEO_TRC_DEFAULT:
		case VIDEO_TRC_SRGB:
			space = GS_CS_SRGB_16F;
			break;
		case VIDEO_TRC_PQ:
		case VIDEO_TRC_HLG:
			space = GS_CS_709_EXTENDED;
		}
	}

	return space;
}

extern void obs_source_set_texcoords_centered(obs_source_t *source, bool centered);
extern void obs_source_activate(obs_source_t *source, enum view_type type);
extern void obs_source_deactivate(obs_source_t *source, enum view_type type);
extern void obs_source_video_tick(obs_source_t *source, float seconds);
extern float obs_source_get_target_volume(obs_source_t *source, obs_source_t *target);
extern uint64_t obs_source_get_last_async_ts(const obs_source_t *source);

/* The frame queue counters of an async video source (#5992). The totals
 * wrap at 2^32: a reader takes differences. */
struct obs_source_async_counters {
	uint32_t queued;
	uint32_t received;
	uint32_t dropped;
	uint32_t refused;
};

/* Reads them, for the source profiler (obs-source-async-tick-fields.c.h). */
extern void obs_source_profiler_async_counters(const obs_source_t *source, struct obs_source_async_counters *out);

/* The audio queue counters of a source with audio (#5996). The totals wrap
 * at 2^32: a reader takes differences. sample_rate is the audio output's,
 * which the reader fills in (0 without audio output). */
struct obs_source_audio_counters {
	uint32_t queued;
	uint32_t sample_rate;
	uint32_t buffering_ms;
	uint32_t dropped;
	uint32_t restarts;
};

/* Reads them without the sample rate, for the source profiler
 * (obs-audio-seam.c.h). */
extern void obs_source_profiler_audio_counters(const obs_source_t *source, struct obs_source_audio_counters *out);

/* The audio filter counters of a filter with filter_audio (#6015). The
 * totals wrap at 2^32: a reader takes differences. max_ns is the slowest
 * call since the read before: the reader sets it back to 0. */
struct obs_source_audio_filter_counters {
	uint32_t ns;
	uint32_t calls;
	uint32_t max_ns;
};

/* Reads them, for the source profiler (obs-source-async-filter-fields.c.h);
 * false for a source that is not a filter with filter_audio. */
extern bool obs_source_profiler_audio_filter_counters(obs_source_t *source,
						      struct obs_source_audio_filter_counters *out);

/* The source profiler is on or turns on at the next frame: only then are
 * filter_audio calls (#6015) and encode calls (#6046) timed. An atomic
 * load, any thread. */
extern bool source_profiler_measures_filters(void);

/* The writer: one filter_audio call that took ns, on the calling thread.
 * The totals wrap at 2^32; a call over 2^32 ns counts as 2^32 - 1. */
static inline void obs_source_audio_filter_count(obs_source_t *filter, uint64_t ns)
{
	const unsigned long add = (unsigned long)(ns > UINT32_MAX ? UINT32_MAX : ns);
	long total = os_atomic_load_long(&filter->audio_filter_ns);
	while (!os_atomic_compare_exchange_long(&filter->audio_filter_ns, &total,
						(long)(uint32_t)((unsigned long)total + add)))
		;
	os_atomic_inc_long(&filter->audio_filter_calls);
	long max = os_atomic_load_long(&filter->audio_filter_max_ns);
	while ((unsigned long)(uint32_t)max < add &&
	       !os_atomic_compare_exchange_long(&filter->audio_filter_max_ns, &max, (long)(uint32_t)add))
		;
}

/* The call of an audio filter's filter_audio, in the C reference's walk and
 * in the adapter of the Rust walk (#6015): timed while the source profiler
 * is on, with the clock of its render time. */
static inline struct obs_audio_data *obs_source_call_filter_audio(obs_source_t *filter, struct obs_audio_data *in)
{
	if (!source_profiler_measures_filters())
		return filter->info.filter_audio(filter->context.data, in);
	const uint64_t start = os_gettime_ns();
	struct obs_audio_data *out = filter->info.filter_audio(filter->context.data, in);
	obs_source_audio_filter_count(filter, os_gettime_ns() - start);
	return out;
}

/* The writers, on the audio thread: the buffered frames after a mix, the
 * buffering added because of the source, and the frames ignore_audio()
 * dropped with its restart, in the C and through the adapters of the Rust
 * audio callback. */
static inline void obs_source_audio_count_queue(obs_source_t *source, size_t frames)
{
	os_atomic_set_long(&source->audio_queue_frames, (long)frames);
}

static inline void obs_source_audio_count_buffering(obs_source_t *source, size_t ms)
{
	/* At most the max buffering (about 1 s) once; no atomic add */
	long total = os_atomic_load_long(&source->audio_buffering_added_ms);
	os_atomic_set_long(&source->audio_buffering_added_ms, (long)((unsigned long)total + (unsigned long)ms));
}

static inline void obs_source_audio_count_ignored(obs_source_t *source, size_t dropped, bool restart)
{
	/* Only the audio thread writes these totals */
	long total = os_atomic_load_long(&source->audio_frames_dropped);
	os_atomic_set_long(&source->audio_frames_dropped, (long)((unsigned long)total + (unsigned long)dropped));
	if (restart)
		os_atomic_inc_long(&source->audio_restarts);
}

/* The writers: pacing (async_tick(), the deinterlace walk) and
 * cache_video(), in the C and through the adapters of the Rust ports. */
static inline void obs_source_async_count_queue(obs_source_t *source, size_t queued, size_t dropped)
{
	os_atomic_set_long(&source->async_queue_seen, (long)queued);
	/* At most the queue (about 30 frames) a tick; util/threading.h has no
	 * atomic add */
	for (size_t i = 0; i < dropped; i++)
		os_atomic_inc_long(&source->async_frames_dropped);
}

static inline void obs_source_async_count_received(obs_source_t *source, bool refused)
{
	os_atomic_inc_long(&source->async_frames_received);
	if (refused)
		os_atomic_inc_long(&source->async_frames_refused);
}

extern void obs_source_audio_render(obs_source_t *source, uint32_t mixers, size_t channels, size_t sample_rate,
				    size_t size);

extern void add_alignment(struct vec2 *v, uint32_t align, int cx, int cy);

/* obs-source-async-filter.c.h (#5917), for filter_frame() */
extern struct obs_source_frame *filter_async_video(obs_source_t *source, struct obs_source_frame *in);
extern bool update_async_texture(struct obs_source *source, const struct obs_source_frame *frame, gs_texture_t *tex,
				 gs_texrender_t *texrender);
extern bool update_async_textures(struct obs_source *source, const struct obs_source_frame *frame,
				  gs_texture_t *tex[MAX_AV_PLANES], gs_texrender_t *texrender);
extern bool set_async_texture_size(struct obs_source *source, const struct obs_source_frame *frame);
extern void remove_async_frame(obs_source_t *source, struct obs_source_frame *frame);
/* The async-frame workers behind obs_source_output_video(), _preload_video()
 * and _set_video_frame() and their *2() variants (obs-source-frame-wrappers.c.h,
 * reached from Rust through obs-source-frame-wrappers-fields.c.h). */
extern void obs_source_output_video_internal(obs_source_t *source, const struct obs_source_frame *frame);
extern void obs_source_preload_video_internal(obs_source_t *source, const struct obs_source_frame *frame);
extern void obs_source_set_video_frame_internal(obs_source_t *source, const struct obs_source_frame *frame);
/* The async frame cache obs_source_output_video_internal()
 * (obs-source-output-video-internal.c.h) fills and clears (obs-source.c.h). */
extern struct obs_source_frame *cache_video(struct obs_source *source, const struct obs_source_frame *frame);
extern void free_async_cache(struct obs_source *source);
/* The per-source callback steps of obs_source_video_tick()
 * (obs-source-video-tick-callbacks.c.h). */
extern void obs_source_deferred_update(obs_source_t *source);
extern void activate_source(obs_source_t *source);
extern void deactivate_source(obs_source_t *source);
extern void show_source(obs_source_t *source);
extern void hide_source(obs_source_t *source);
/* Adapters for the Rust async-frame entry points
 * (obs-source-frame-wrappers-fields.c.h). */
extern bool obs_source_frame_wrappers_destroying(obs_source_t *source);
extern void obs_source_frame_wrappers_output(obs_source_t *source, const struct obs_source_frame *frame);
extern void obs_source_frame_wrappers_preload(obs_source_t *source, const struct obs_source_frame *frame);
extern void obs_source_frame_wrappers_set(obs_source_t *source, const struct obs_source_frame *frame);
/* Where the fields of a source's audio input buffers and their timing are in
 * struct obs_source, for their Rust owner (obs-core,
 * ffi/source_audio_buffers.rs, #7708; mirrored there). All of them are guarded
 * by audio_buf_mutex; process_audio() also reads own_clock_compensation, which
 * is atomic, without it. */
struct obs_source_audio_buffers_offsets {
	size_t input; /* audio_input_buf[MAX_AUDIO_CHANNELS] */
	size_t last_input_size;
	size_t audio_ts;
	size_t timing_set;
	size_t timing_adjust;
	size_t next_audio_sys_ts_min;
	size_t resample_offset;
	size_t sync_offset;
	size_t last_sync_offset;
	size_t last_output_frame_ts;
	size_t own_clock_timing_adjust;
	size_t own_clock_timing_set;
	size_t own_clock_compensation;
	size_t own_clock_drift;
	size_t pending;      /* audio_pending */
	size_t pending_stop; /* pending_stop */
};

/* obs-source-audio-buffers-fields.c.h: used by the Rust owner only. */
extern const struct obs_source_audio_buffers_offsets obs_source_audio_buffers_offsets;
extern void obs_source_audio_buffers_lock(obs_source_t *source);
extern void obs_source_audio_buffers_unlock(obs_source_t *source);

/* obs-source-audio-actions-fields.c.h: a source's queue of audio actions, for
 * its Rust owner only (obs-core, ffi/source_audio_actions.rs, #7708). */
extern struct darray *obs_source_audio_actions_queue(obs_source_t *source);
extern void obs_source_audio_actions_lock(obs_source_t *source);
extern void obs_source_audio_actions_unlock(obs_source_t *source);

/* Where a source's links of the audio source list are, for the Rust owner of
 * the list (obs-core, ffi/source_audio_list.rs, #7708; mirrored there). */
struct obs_source_audio_list_offsets {
	size_t next;      /* next_audio_source */
	size_t prev_next; /* prev_next_audio_source */
};

/* obs-source-audio-list-fields.c.h: used by the Rust owner only. */
extern const struct obs_source_audio_list_offsets obs_source_audio_list_offsets;
extern struct obs_source **obs_source_audio_list_head(void);
extern void obs_source_audio_list_lock(void);
extern void obs_source_audio_list_unlock(void);

/* The fields of a source's async frame queue and cache, by address, for their
 * Rust owner (obs-source, ffi/async_frames.rs, #7690; mirrored there). All
 * of them are guarded by async_mutex. */
struct obs_source_async_frames_fields {
	struct darray *frames; /* of struct obs_source_frame * */
	struct darray *cache;  /* of struct async_frame */
	struct obs_source_frame **cur;
	struct obs_source_frame **prev;
	enum video_format *cache_format;
	bool *cache_full_range;
	uint8_t *cache_trc;
	uint32_t *cache_width;
	uint32_t *cache_height;
};

/* obs-source-async-frames-fields.c.h: called by the Rust owner only. */
extern void obs_source_async_frames_fields(obs_source_t *source, struct obs_source_async_frames_fields *out);
extern void obs_source_async_frames_lock(obs_source_t *source, struct obs_source_async_frames_fields *out);
extern void obs_source_async_frames_unlock(obs_source_t *source);
extern struct obs_source_frame *obs_source_async_frames_create(int format, uint32_t width, uint32_t height);
extern void obs_source_async_frames_destroy(struct obs_source_frame *frame);
extern void obs_source_async_frames_free_array(struct darray *array);
extern void obs_source_async_frames_copy(struct obs_source_frame *dst, const struct obs_source_frame *src);

extern void set_deinterlace_texture_size(obs_source_t *source);
extern void deinterlace_process_last_frame(obs_source_t *source, uint64_t sys_time);
extern void deinterlace_update_async_video(obs_source_t *source);
extern void deinterlace_render(obs_source_t *s);

/* ------------------------------------------------------------------------- */
/* outputs  */

enum delay_msg {
	DELAY_MSG_PACKET,
	DELAY_MSG_START,
	DELAY_MSG_STOP,
};

struct delay_data {
	enum delay_msg msg;
	uint64_t ts;
	struct encoder_packet packet;
	bool packet_time_valid;
	struct encoder_packet_time packet_time;
};

typedef void (*encoded_callback_t)(void *data, struct encoder_packet *packet, struct encoder_packet_time *frame_time);

struct obs_weak_output {
	struct obs_weak_ref ref;
	struct obs_output *output;
};

extern obs_weak_output_t *obs_output_weak_lifetime_control(obs_output_t *output);
extern void obs_output_weak_lifetime_addref(obs_weak_output_t *weak);
extern bool obs_output_weak_lifetime_release(obs_weak_output_t *weak);
extern bool obs_output_weak_lifetime_promote(obs_weak_output_t *weak);

#define CAPTION_LINE_CHARS (32)
#define CAPTION_PAGE_ROWS (15)
#define CAPTION_LINE_BYTES (4 * CAPTION_LINE_CHARS)
#define CAPTION_PAGE_BYTES (CAPTION_PAGE_ROWS * CAPTION_LINE_BYTES + CAPTION_PAGE_ROWS - 1)
/* The next caption page of *text, in obs-output-caption-text.c: up to
 * CAPTION_PAGE_ROWS rows of up to CAPTION_LINE_CHARS characters, joined by
 * '\n' and NUL-terminated in page. Moves *text past what it used and
 * returns the page length. Not EXPORT. */
extern size_t obs_output_caption_text_page(const char **text, char page[CAPTION_PAGE_BYTES + 1]);

struct caption_text {
	double display_duration;
	struct caption_text *next;
	char text[];
};

struct caption_track_data {
	struct caption_text *caption_head;
	struct caption_text *caption_tail;
	pthread_mutex_t caption_mutex;
	double caption_timestamp;
	double last_caption_timestamp;
	struct deque caption_data;
};

struct pause_data {
	pthread_mutex_t mutex;
	uint64_t last_video_ts;
	uint64_t ts_start;
	uint64_t ts_end;
	uint64_t ts_offset;
};

extern bool video_pause_check(struct pause_data *pause, uint64_t timestamp);
/* sample_bytes: bytes per sample in each plane of data, by which the planes
 * step past a cut at the pause end (sizeof(float) for encoders, the output's
 * converted size for raw outputs). */
extern bool audio_pause_check(struct pause_data *pause, struct audio_data *data, size_t sample_rate,
			      size_t sample_bytes);
extern void pause_reset(struct pause_data *pause);

enum keyframe_group_track_status {
	KEYFRAME_TRACK_STATUS_NOT_SEEN = 0,
	KEYFRAME_TRACK_STATUS_SEEN = 1,
	KEYFRAME_TRACK_STATUS_SKIPPED = 2,
};

struct keyframe_group_data {
	uintptr_t group_id;
	int64_t pts;
	uint32_t required_tracks;
	enum keyframe_group_track_status seen_on_track[MAX_OUTPUT_VIDEO_ENCODERS];
};

/* Named so that struct obs_output_interleave_fields can point at them. */
typedef DARRAY(struct encoder_packet) obs_encoder_packet_array_t;
typedef DARRAY(struct encoder_packet_time) obs_encoder_packet_time_array_t;
typedef DARRAY(struct keyframe_group_data) obs_keyframe_group_array_t;
typedef DARRAY(struct packet_callback) obs_packet_callback_array_t;

/* The time of an output's data calls (#6057), for the source profiler: totals
 * that wrap at 2^32 of the ns the calls took and of the calls, and the
 * slowest call since the profiler's read before, which sets it back to 0. */
struct obs_output_profiler_counters {
	volatile long ns;
	volatile long calls;
	volatile long max_ns;
};

/* The bits of obs_output::stop_state. */
#define OBS_OUTPUT_STOP_RUNNING 1L
#define OBS_OUTPUT_STOP_FORCED_PENDING 2L

/* What the Rust interleaver knows about the order of an output's
 * interleaved_packets (#3209). It holds only while the queue has this buffer and
 * length: after any other change the order is unknown again. All zero: unknown. */
struct obs_output_queue_order {
	const void *array;
	size_t num;
	bool known;
	bool sorted;
};

struct obs_output {
	struct obs_context_data context;
	struct obs_output_info info;

	/* indicates ownership of the info.id buffer */
	bool owns_info_id;

	bool received_video[MAX_OUTPUT_VIDEO_ENCODERS];
	obs_keyframe_group_array_t keyframe_group_tracking;
	bool received_audio;
	volatile bool data_active;
	volatile bool end_data_capture_thread_active;
	/* Created and not joined yet: it can have finished already (#2063). */
	volatile bool end_data_capture_thread_joinable;
	int64_t video_offsets[MAX_OUTPUT_VIDEO_ENCODERS];
	int64_t audio_offsets[MAX_OUTPUT_AUDIO_ENCODERS];
	int64_t highest_audio_ts;
	int64_t highest_video_ts[MAX_OUTPUT_VIDEO_ENCODERS];
	pthread_t end_data_capture_thread;
	os_event_t *stopping_event;
	pthread_mutex_t interleaved_mutex;
	obs_encoder_packet_array_t interleaved_packets;
	/* Under interleaved_mutex, as the queue it describes */
	struct obs_output_queue_order queue_order;
	size_t interleaver_max_batch_size;
	int stop_code;

	int reconnect_retry_sec;
	int reconnect_retry_max;
	int reconnect_retries;
	uint32_t reconnect_retry_cur_msec;
	float reconnect_retry_exp;
	pthread_t reconnect_thread;
	os_event_t *reconnect_stop_event;
	volatile bool reconnecting;
	volatile bool reconnect_thread_active;
	/* Reconnect threads created and not yet past their last access to the
	 * output. A thread that reconnected detaches itself and nothing joins
	 * it: obs_output_destroy() waits for 0 before it frees (#7015). */
	volatile long reconnect_threads_running;

	uint32_t starting_drawn_count;
	uint32_t starting_lagged_count;

	volatile long total_frames;
	/* set when a packet reaches info.encoded_packet, cleared when data
	 * capture begins: an output that got none cannot finish a stop that
	 * waits for its next packet (#3739) */
	volatile bool delivered_packet;

	volatile bool active;
	/* start() was called and data capture has not begun yet (a network
	 * output that is still connecting, for example) */
	volatile bool starting;
	/* obs_output_actual_stop() runs on one thread at a time (#6491):
	 * OBS_OUTPUT_STOP_RUNNING while a stop runs, and with it
	 * OBS_OUTPUT_STOP_FORCED_PENDING when a forced stop came in meanwhile
	 * (the running stop runs it next). One word, so that the exchange that
	 * clears it is a stop's last access to the output: obs_output_destroy()
	 * frees the output as soon as it reads 0 (#7032). */
	volatile long stop_state;
	volatile bool paused;
	video_t *video;
	audio_t *audio;
	obs_encoder_t *video_encoders[MAX_OUTPUT_VIDEO_ENCODERS];
	obs_encoder_t *audio_encoders[MAX_OUTPUT_AUDIO_ENCODERS];
	obs_service_t *service;
	size_t mixer_mask;

	struct pause_data pause;

	struct deque audio_buffer[MAX_AUDIO_MIXES][MAX_AV_PLANES];
	uint64_t audio_start_ts;
	uint64_t video_start_ts;
	size_t audio_size;
	size_t planes;
	size_t sample_rate;
	size_t total_audio_frames;

	uint32_t scaled_width;
	uint32_t scaled_height;

	bool video_conversion_set;
	bool audio_conversion_set;
	struct video_scale_info video_conversion;
	struct audio_convert_info audio_conversion;

	// captions are output per track
	struct caption_track_data *caption_tracks[MAX_OUTPUT_VIDEO_ENCODERS];

	obs_encoder_packet_time_array_t encoder_packet_times[MAX_OUTPUT_VIDEO_ENCODERS];

	/* Packet callbacks */
	pthread_mutex_t pkt_callbacks_mutex;
	obs_packet_callback_array_t pkt_callbacks;

	struct reconnect_callback reconnect_callback;

	bool valid;

	uint64_t active_delay_ns;
	encoded_callback_t delay_callback;
	struct deque delay_data; /* struct delay_data */
	pthread_mutex_t delay_mutex;
	uint32_t delay_sec;
	uint32_t delay_flags;
	uint32_t delay_cur_flags;
	volatile long delay_restart_refs;
	volatile bool delay_active;
	volatile bool delay_capturing;

	char *last_error_message;

	float audio_data[MAX_AUDIO_CHANNELS][AUDIO_OUTPUT_FRAMES];
	/* The source profiler's view of the data calls (#6057): a serial number
	 * given at create (a new output can get the address of a destroyed
	 * one), and the time of the raw_video, raw_audio, raw_audio2 and
	 * encoded_packet calls, as the encoder counters (#6046). See
	 * obs_output_profiler_enum(). */
	uint64_t profiler_serial;
	struct obs_output_profiler_counters profiler;

	/* Hybrid only: the Rust owner of the reconnect threads and of the
	 * stop guard (#7705, obs-output-threads-fields.c.h). With it,
	 * stop_state is unused, and reconnect_thread, reconnect_thread_active
	 * and reconnect_threads_running are copies for the C tests, until
	 * Rust tests replace the cases that read them. NULL in
	 * the C reference and in an output that libobs did not create. */
	void *state;
};

/* One output as the source profiler reads it (#6057), as
 * obs_encoder_profiler_info: encoded for an OBS_OUTPUT_ENCODED output, else
 * raw. */
struct obs_output_profiler_info {
	uint64_t serial;
	const char *name;
	const char *plugin;
	bool encoded;
	uint32_t ns;
	uint32_t calls;
	uint32_t max_ns;
};

/* Calls cb for every output in the output list, under outputs_mutex and
 * without a reference: obs_output_destroy() takes an output off the list
 * before its plugin's destroy, so every output seen here is whole. The
 * caller holds no profiler lock and is outside the graphics context. */
extern void obs_output_profiler_enum(void (*cb)(void *param, const struct obs_output_profiler_info *info), void *param);

/* The timing of one raw_video, raw_audio, raw_audio2 or encoded_packet call
 * (#6057), as obs_encoder_profiler_begin() and _end() time an encode call:
 * only while the source profiler is on or turns on at the next frame. */
static inline uint64_t obs_output_profiler_begin(void)
{
	return source_profiler_measures_filters() ? os_gettime_ns() : 0;
}

static inline void obs_output_profiler_end(struct obs_output_profiler_counters *counters, uint64_t start)
{
	if (!start || !counters)
		return;
	const uint64_t ns = os_gettime_ns() - start;
	const unsigned long add = (unsigned long)(ns > UINT32_MAX ? UINT32_MAX : ns);
	long total = os_atomic_load_long(&counters->ns);
	while (!os_atomic_compare_exchange_long(&counters->ns, &total, (long)(uint32_t)((unsigned long)total + add)))
		;
	os_atomic_inc_long(&counters->calls);
	long max = os_atomic_load_long(&counters->max_ns);
	while ((unsigned long)(uint32_t)max < add &&
	       !os_atomic_compare_exchange_long(&counters->max_ns, &max, (long)(uint32_t)add))
		;
}

/* Private field address; reject NULL before calling this adapter. */
struct obs_output_flags_fields {
	const uint32_t *flags;
};
extern struct obs_output_flags_fields obs_output_flags_fields(const obs_output_t *output);

/* Borrowed output-type metadata snapshot; reject NULL before field access. */
struct obs_output_type_info_fields {
	const char *(*get_name)(void *);
	void *type_data;
	uint32_t flags;
	const char *video;
	const char *audio;
};
extern struct obs_output_type_info_fields obs_output_type_info_fields(const struct obs_output_info *info);

/* Opaque callback/context snapshot for the output properties Rust port. */
struct obs_output_properties_fields {
	void (*defaults)(obs_data_t *);
	obs_properties_t *(*properties)(void *);
	void *data;
	obs_data_t *settings;
};
extern struct obs_output_properties_fields obs_output_properties_type_fields(const struct obs_output_info *info);
extern struct obs_output_properties_fields obs_output_properties_instance_fields(const obs_output_t *output);

/* Borrowed handler field addresses; callers must reject NULL before access. */
struct obs_output_handler_getters_fields {
	signal_handler_t *const *signal;
	proc_handler_t *const *proc;
};
extern struct obs_output_handler_getters_fields obs_output_handler_getters_fields(const obs_output_t *output);

/* Borrowed service field address; reject NULL before taking member addresses. */
struct obs_output_service_getter_fields {
	obs_service_t *const *service;
};
extern struct obs_output_service_getter_fields obs_output_service_getter_fields(const obs_output_t *output);

extern obs_data_t *const *obs_output_settings_fields(const obs_output_t *output);

/* Borrowed instance identity fields; reject NULL before taking member addresses. */
struct obs_output_identity_fields {
	const char *const *id;
	void *const *type_data;
};
extern struct obs_output_identity_fields obs_output_identity_fields(const obs_output_t *output);

/* Borrowed metadata fields; reject NULL before taking member addresses. */
struct obs_output_protocol_getter_fields {
	const uint32_t *flags;
	const char *const *protocols;
};
extern struct obs_output_protocol_getter_fields obs_output_protocol_getter_fields(const obs_output_t *output);

/* Private borrowed field addresses; callers must reject NULL before access. */
struct obs_output_supported_codecs_fields {
	const char *const *video;
	const char *const *audio;
};
extern struct obs_output_supported_codecs_fields obs_output_supported_codecs_fields(const obs_output_t *output);
/* Borrowed field addresses; NULL must be rejected before calling. */
struct obs_output_mixer_getters_fields {
	const size_t *mask;
};
extern struct obs_output_mixer_getters_fields obs_output_mixer_getters_fields(const obs_output_t *output);

/* Plugin callback and borrowed plugin data; caller must reject NULL. */
struct obs_output_congestion_fields {
	float (*callback)(void *data);
	void *data;
};
extern struct obs_output_congestion_fields obs_output_congestion_fields(const obs_output_t *output);

/* Private writable error slot; callers validate output before borrowing it. */
extern char **obs_output_last_error_fields(obs_output_t *output);

/* Borrowed atomic C long address; NULL output produces a NULL field. */
struct obs_output_total_frames_fields {
	const volatile long *frames;
};
extern struct obs_output_total_frames_fields obs_output_total_frames_fields(const obs_output_t *output);
/* Borrowed total-bytes callback slot, delay flags and data; the output must be non-NULL. */
struct obs_output_total_bytes_fields {
	uint64_t (*const *get_total_bytes)(void *data);
	const volatile bool *delay_active;
	const volatile bool *delay_capturing;
	void *const *data;
};
extern struct obs_output_total_bytes_fields obs_output_total_bytes_fields(const obs_output_t *output);
/* Borrowed atomic flag address; NULL output produces a NULL field. */
struct obs_output_reconnecting_fields {
	const volatile bool *reconnecting;
};
extern struct obs_output_reconnecting_fields obs_output_reconnecting_fields(const obs_output_t *output);
/* Borrowed atomic flag addresses; NULL output produces NULL fields. */
struct obs_output_active_fields {
	const volatile bool *active;
	const volatile bool *reconnecting;
};
extern struct obs_output_active_fields obs_output_active_fields(const obs_output_t *output);

/* Borrowed plugin callback and context; caller must reject NULL first. */
struct obs_output_frames_dropped_fields {
	int (*callback)(void *data);
	void *data;
};
extern struct obs_output_frames_dropped_fields obs_output_frames_dropped_fields(const obs_output_t *output);

/* Private member addresses; callers must reject NULL before taking them. */
struct obs_output_pause_queries_fields {
	const volatile bool *paused;
	const uint64_t *offset;
	void *mutex;
};
extern struct obs_output_pause_queries_fields obs_output_pause_queries_fields(obs_output_t *output);
extern void obs_output_pause_queries_lock(void *mutex);
extern void obs_output_pause_queries_unlock(void *mutex);

static inline void do_output_signal(struct obs_output *output, const char *signal)
{
	struct calldata params = {0};
	calldata_set_ptr(&params, "output", output);
	signal_handler_signal(output->context.signals, signal, &params);
	calldata_free(&params);
}

/* The stream delay state of an output, as pointers into it, so
 * obs-output-delay.c reads and writes it without the struct obs_output
 * layout. flags and name point at info.flags and context.name. */
struct obs_output_delay_fields {
	pthread_mutex_t *delay_mutex;
	struct deque *delay_data; /* struct delay_data */
	uint64_t *active_delay_ns;
	uint32_t *delay_sec;
	uint32_t *delay_flags;
	uint32_t *delay_cur_flags;
	volatile long *delay_restart_refs;
	volatile bool *delay_active;
	volatile bool *delay_capturing;
	encoded_callback_t *delay_callback;
	volatile bool *starting;
	volatile bool *reconnecting;
	const uint32_t *flags;
	char *const *name;
};

/* Not EXPORT. It takes a const output for the const getters of
 * obs-output-delay.c; the pointers are not const, as the start and stop
 * paths write through them. */
extern struct obs_output_delay_fields obs_output_delay_fields(const obs_output_t *output);
/* do_output_signal(), for obs-output-delay.c. Not EXPORT. */
extern void obs_output_delay_signal(obs_output_t *output, const char *signal);
/* obs_output_initialize_encoders(output, 0), for the Rust stream delay
 * (#6212), so its tests stand in for the step without the export. Not
 * EXPORT. */
extern bool obs_output_delay_initialize_encoders(obs_output_t *output);
/* obs_output_can_begin_data_capture(output, 0), for the Rust stream delay
 * (#6231), so its tests stand in for the step without the export. Not
 * EXPORT. */
extern bool obs_output_delay_can_begin_data_capture(const obs_output_t *output);
/* The output state reads and reset lock entries of a checked delayed start
 * from the composed obs_output_start() (#8092). Not EXPORT. */
extern bool obs_output_delay_active(const obs_output_t *output);
extern bool obs_output_delay_ready(const obs_output_t *output);
extern void obs_output_delay_reset_lock(void);
extern void obs_output_delay_reset_unlock(void);

extern void process_delay(void *data, struct encoder_packet *packet, struct encoder_packet_time *packet_time);

/* The fields of an output the encoded packet interleaver reads and writes,
 * as pointers into it, so obs-output-interleave.c does not need the struct
 * obs_output layout. The arrays point at their first element:
 * received_video, video_offsets, highest_video_ts, video_encoders and
 * encoder_packet_times have MAX_OUTPUT_VIDEO_ENCODERS entries,
 * audio_offsets and audio_encoders MAX_OUTPUT_AUDIO_ENCODERS.
 * encoded_packet, data and name point at info.encoded_packet, context.data
 * and context.name. */
struct obs_output_interleave_fields {
	pthread_mutex_t *interleaved_mutex;
	obs_encoder_packet_array_t *interleaved_packets;
	bool *received_video;
	bool *received_audio;
	int64_t *video_offsets;
	int64_t *audio_offsets;
	int64_t *highest_audio_ts;
	int64_t *highest_video_ts;
	obs_encoder_t *const *video_encoders;
	obs_encoder_t *const *audio_encoders;
	obs_encoder_packet_time_array_t *encoder_packet_times;
	obs_keyframe_group_array_t *keyframe_group_tracking;
	pthread_mutex_t *pkt_callbacks_mutex;
	obs_packet_callback_array_t *pkt_callbacks;
	volatile long *total_frames;
	const size_t *interleaver_max_batch_size;
	const uint64_t *active_delay_ns;
	void (*const *encoded_packet)(void *data, struct encoder_packet *packet);
	void *const *data;
	char *const *name;
	/* NULL: not tracked */
	volatile bool *delivered_packet;
	/* The output's data call counters while the source profiler times the
	 * data calls (#6057); NULL: not timed */
	struct obs_output_profiler_counters *profiler;
	/* NULL: not tracked, so the order is always unknown */
	struct obs_output_queue_order *queue_order;
};

/* The caption state of one video track of an output, as pointers into its
 * struct caption_track_data. caption_data_size is caption_data.size. */
struct obs_output_caption_track_fields {
	pthread_mutex_t *caption_mutex;
	struct caption_text *const *caption_head;
	double *caption_timestamp;
	double *last_caption_timestamp;
	const size_t *caption_data_size;
};

/* None of these is EXPORT. The fields take a const output for
 * get_encoder_index(); the pointers are not const where the interleaver
 * writes through them. */
extern struct obs_output_interleave_fields obs_output_interleave_fields(const obs_output_t *output);
extern struct obs_output_caption_track_fields obs_output_caption_track_fields(obs_output_t *output, size_t track_idx);
/* active(), get_first_audio_encoder_index(), get_first_video_encoder_index()
 * and add_caption() of obs-output.c, for obs-output-interleave.c. */
extern bool obs_output_interleave_active(const obs_output_t *output);
extern bool obs_output_interleave_first_audio_encoder_index(const obs_output_t *output, size_t *index);
extern bool obs_output_interleave_first_video_encoder_index(const obs_output_t *output, size_t *index);
extern bool obs_output_interleave_add_caption(obs_output_t *output, struct encoder_packet *out);
/* The output's encoded_packet call for a packet the Rust interleaver sends,
 * timed for the source profiler (#6057); the C interleaver times its call
 * through the fields' profiler counters. */
extern void obs_output_interleave_encoded_packet(obs_output_t *output, struct encoder_packet *packet);

/* The encoded packet interleaver, in obs-output-interleave.c. Not EXPORT. */
extern void interleave_packets(void *data, struct encoder_packet *packet, struct encoder_packet_time *packet_time);
extern size_t get_encoder_index(const obs_output_t *output, struct encoder_packet *pkt);
extern void free_packets(obs_output_t *output);
extern void obs_output_cleanup_delay(obs_output_t *output);
extern bool obs_output_delay_start(obs_output_t *output);
extern bool obs_output_delay_start_checked(obs_output_t *output);
extern void obs_output_delay_stop(obs_output_t *output);
extern bool obs_output_actual_start(obs_output_t *output);
extern bool obs_output_actual_start_checked(obs_output_t *output);
extern void obs_output_actual_stop(obs_output_t *output, bool force, uint64_t ts);
/* The forced stop obs_shutdown() gives an output still alive before video
 * and audio stop (#7577). */
extern void obs_output_shutdown_stop(obs_output_t *output);

extern const struct obs_output_info *find_output(const char *id);

/* Output protocol-list match (obs-output-protocols.c), called by
 * obs_enum_output_types_with_protocol(): how many of the ';'-separated
 * segments of protocols equal protocol, byte for byte (0 for a NULL list).
 * protocol must not be NULL. Not exported. */
extern size_t obs_output_protocol_list_count(const char *protocols, const char *protocol);

extern void obs_output_remove_encoder(struct obs_output *output, struct obs_encoder *encoder);

extern void obs_encoder_packet_create_instance(struct encoder_packet *dst, const struct encoder_packet *src);
void obs_output_destroy(obs_output_t *output);

/* ------------------------------------------------------------------------- */
/* encoders  */

struct obs_weak_encoder {
	struct obs_weak_ref ref;
	struct obs_encoder *encoder;
};

struct encoder_callback {
	bool sent_first_packet;
	encoded_callback_t new_packet;
	void *param;
};

struct obs_encoder_group {
	pthread_mutex_t mutex;
	/* allows group to be destroyed even if some encoders are active */
	bool destroy_on_stop;

	/* holds strong references to all encoders */
	DARRAY(struct obs_encoder *) encoders;

	uint32_t num_encoders_started;
	uint64_t start_timestamp;

	uint32_t frame_rate_divisors_lcm;

	uint64_t reconfigure_request;
	int64_t next_pts;
	uint32_t encoders_updated_next_pts;
	uint32_t encoders_reconfigured;
	bool reconfigure_again;
};

obs_encoder_group_t *obs_encoder_group_lifecycle_alloc(void);
void obs_encoder_group_lifecycle_free(obs_encoder_group_t *group);
bool obs_encoder_group_lifecycle_init(obs_encoder_group_t *group);
void obs_encoder_group_lifecycle_mutex_destroy(obs_encoder_group_t *group);

struct obs_encoder {
	struct obs_context_data context;
	struct obs_encoder_info info;

	/* allows re-routing to another encoder */
	struct obs_encoder_info orig_info;

	pthread_mutex_t init_mutex;

	uint32_t samplerate;
	size_t planes;
	size_t blocksize;
	size_t framesize;
	size_t framesize_bytes;

	size_t mixer_idx;

	/* OBS_SCALE_DISABLE indicates GPU scaling is disabled */
	enum obs_scale_type gpu_scale_type;

	uint32_t scaled_width;
	uint32_t scaled_height;
	enum video_format preferred_format;
	enum video_colorspace preferred_space;
	enum video_range_type preferred_range;

	volatile bool active;
	volatile bool paused;
	bool initialized;

	/* skipped by the gpu encode thread after a texture encode fails */
	volatile bool gpu_encode_failed;

	/* indicates ownership of the info.id buffer */
	bool owns_info_id;

	uint32_t timebase_num;
	uint32_t timebase_den;

	// allow outputting at fractions of main composition FPS,
	// e.g. 60 FPS with frame_rate_divisor = 1 turns into 30 FPS
	//
	// a separate counter is used in favor of using remainder calculations
	// to allow "inputs" started at the same time to start on the same frame
	// whereas with remainder calculation the frame alignment would depend on
	// the total frame count at the time the encoder was started
	uint32_t frame_rate_divisor;
	uint32_t frame_rate_divisor_counter; // only used for GPU encoders
	video_t *fps_override;

	// Number of frames successfully encoded
	uint32_t encoded_frames;

	/* Regions of interest to prioritize during encoding */
	pthread_mutex_t roi_mutex;
	DARRAY(struct obs_encoder_roi) roi;
	uint32_t roi_increment;

	int64_t cur_pts;

	struct deque audio_input_buffer[MAX_AV_PLANES];
	uint8_t *audio_output_buffer[MAX_AV_PLANES];

	/* if a video encoder is paired with an audio encoder, make it start
	 * up at the specific timestamp.  if this is the audio encoder,
	 * it waits until it's ready to sync up with video.
	 * first_raw_ts has its value once first_received is set: a paired video
	 * encoder on another thread reads it only after this. */
	volatile bool first_received;
	DARRAY(struct obs_weak_encoder *) paired_encoders;
	int64_t offset_usec;
	uint64_t first_raw_ts;
	uint64_t start_ts;
	/* start_ts has its value: a paired audio encoder on another thread reads
	 * it only after this. */
	volatile bool start_ts_set;

	/* track encoders that are part of a gop-aligned multi track group */
	struct obs_encoder_group *encoder_group;
	uint64_t last_reconfigure_request;
	uint64_t last_handled_reconfigure_request;

	pthread_mutex_t outputs_mutex;
	DARRAY(obs_output_t *) outputs;

	/* stores the video/audio media output pointer.  video_t *or audio_t **/
	void *media;
	/* Stores the original video if GPU scaling is enabled and `media` can be overwritten. */
	video_t *original_video;

	pthread_mutex_t callbacks_mutex;
	DARRAY(struct encoder_callback) callbacks;

	DARRAY(struct encoder_packet_time) encoder_packet_times;

	struct pause_data pause;

	const char *profile_encoder_encode_name;
	/* Leaf lock: the output's stop signal copies the message while another
	 * thread's shutdown can replace it (#2110). */
	pthread_mutex_t last_error_mutex;
	char *last_error_message;

	/* reconfigure encoder at next possible opportunity */
	bool reconfigure_requested;

	/* The source profiler's view of the encode calls (#6046): a serial
	 * number given at create (a new encoder can get the address of a
	 * destroyed one), and the time of the encode, encode_texture and
	 * encode_texture2 calls, as the audio filter counters of obs_source.
	 * See obs_encoder_profiler_enum(). */
	uint64_t profiler_serial;
	volatile long profiler_ns;
	volatile long profiler_calls;
	volatile long profiler_max_ns;
};

/* obs-encoder-callbacks-fields.c.h: an encoder's callback list, for its Rust
 * owner only (obs-core, ffi/encoder_callbacks.rs, #7706). */
extern struct darray *obs_encoder_callbacks_list(obs_encoder_t *encoder);
extern void obs_encoder_callbacks_lock(obs_encoder_t *encoder);
extern void obs_encoder_callbacks_unlock(obs_encoder_t *encoder);

/* obs-encoder-group-fields.c.h: a group's members and an encoder's group, for
 * their Rust owner only (obs-core, ffi/encoder_group.rs, #7706). */
extern struct darray *obs_encoder_group_members(obs_encoder_group_t *group);
extern obs_encoder_group_t **obs_encoder_group_link(obs_encoder_t *encoder);
/* Where a group's state is. */
struct obs_encoder_group_state {
	bool *destroy_on_stop;
	uint32_t *num_encoders_started;
	uint64_t *start_timestamp;
	uint32_t *frame_rate_divisors_lcm;
	uint64_t *reconfigure_request;
	int64_t *next_pts;
	uint32_t *encoders_updated_next_pts;
	uint32_t *encoders_reconfigured;
	bool *reconfigure_again;
};
extern struct obs_encoder_group_state obs_encoder_group_state_of(obs_encoder_group_t *group);
extern void obs_encoder_group_lock(obs_encoder_group_t *group);
extern void obs_encoder_group_unlock(obs_encoder_group_t *group);

/* obs-encoder-timing-fields.c.h: where an encoder's pairing and start times are,
 * for their Rust owner only (obs-core, ffi/encoder_timing.rs, #7706). */
struct obs_encoder_timing {
	volatile bool *first_received;
	uint64_t *first_raw_ts;
	volatile bool *start_ts_set;
	uint64_t *start_ts;
	struct darray *paired_encoders;
};
extern struct obs_encoder_timing obs_encoder_timing_of(obs_encoder_t *encoder);

/* obs-encoder-fps-override-fields.c.h: where the video output is that an encoder
 * made for its frame rate divisor, and how one is made and freed, for its Rust
 * owner only (obs-core, ffi/encoder_fps_override.rs, #7706). */
extern video_t **obs_encoder_fps_override_of(obs_encoder_t *encoder);
extern video_t *obs_encoder_fps_override_create(video_t *video, uint32_t divisor);
extern void obs_encoder_fps_override_free(video_t *video);

/* obs-gpu-encode-accept.c.h, in the hybrid obs-output (gpu_encode_accept.rs, #7706):
 * whether an encoder takes the frame with this timestamp on the GPU encode thread, and
 * the timebase of its packet. */
struct obs_encoder_packet_timebase;
extern bool obs_gpu_encode_accept(obs_encoder_t *encoder, uint64_t timestamp,
				  struct obs_encoder_packet_timebase *packet_timebase);

/* obs-encoder-loop-state-fields.c.h: where the fields are that an encoder's encode
 * thread keeps from frame to frame, for their Rust owner only (obs-core,
 * ffi/encoder_loop_state.rs, #7706). Every access to the two flags is atomic. */
struct obs_encoder_loop_state {
	volatile bool *gpu_encode_failed;
	uint32_t *frame_rate_divisor_counter;
	bool *reconfigure_requested;
	uint64_t *last_reconfigure_request;
	uint64_t *last_handled_reconfigure_request;
};
extern struct obs_encoder_loop_state obs_encoder_loop_state_of(obs_encoder_t *encoder);

/* obs-encoder-media-fields.c.h: where the outputs that an encoder is bound to are,
 * for their Rust owner only (obs-core, ffi/encoder_media.rs, #7706). Every access is
 * atomic. */
struct obs_encoder_media {
	void **media;
	video_t **original_video;
};
extern struct obs_encoder_media obs_encoder_media_of(obs_encoder_t *encoder);

/* obs-encoder-state-fields.c.h: where an encoder's state flags are, for their Rust
 * owner only (obs-core, ffi/encoder_state.rs, #7706). Every access is atomic. */
struct obs_encoder_state {
	volatile bool *active;
	volatile bool *paused;
	bool *initialized;
};
extern struct obs_encoder_state obs_encoder_state_of(obs_encoder_t *encoder);

/* obs-encoder-timebase-fields.c.h: where an encoder's timebase and frame rate
 * divisor are, for their Rust owner only (obs-core, ffi/encoder_timebase.rs,
 * #7706). */
struct obs_encoder_timebase {
	uint32_t *timebase_num;
	uint32_t *timebase_den;
	uint32_t *frame_rate_divisor;
};
extern struct obs_encoder_timebase obs_encoder_timebase_of(obs_encoder_t *encoder);

/* obs-encoder-video-request-fields.c.h: where an encoder's type and what video it
 * asks for are, for their Rust owner only (obs-core,
 * ffi/encoder_video_request.rs, #7706). */
struct obs_encoder_video_request {
	const enum obs_encoder_type *type;
	uint32_t *scaled_width;
	uint32_t *scaled_height;
	enum obs_scale_type *gpu_scale_type;
	enum video_format *preferred_format;
	enum video_colorspace *preferred_space;
	enum video_range_type *preferred_range;
};
extern struct obs_encoder_video_request obs_encoder_video_request_of(obs_encoder_t *encoder);

/* obs-encoder-audio-format-fields.c.h: where an audio encoder's format is, for
 * its Rust owner only (obs-core, ffi/encoder_audio_format.rs, #7706). */
struct obs_encoder_audio_format {
	uint32_t *samplerate;
	size_t *planes;
	size_t *blocksize;
	size_t *framesize;
	size_t *framesize_bytes;
};
extern struct obs_encoder_audio_format obs_encoder_audio_format_of(obs_encoder_t *encoder);

/* obs-encoder-frames-fields.c.h: where an encoder's audio buffers (MAX_AV_PLANES
 * each), pts, packet times and time offset are, for their Rust owner only
 * (obs-core, ffi/encoder_frames.rs, #7706). */
struct obs_encoder_frames {
	struct deque *audio_input_buffer;
	uint8_t **audio_output_buffer;
	int64_t *cur_pts;
	struct darray *encoder_packet_times;
	int64_t *offset_usec;
};
extern struct obs_encoder_frames obs_encoder_frames_of(obs_encoder_t *encoder);

/* obs-pause-record-fields.c.h: the pause record of an encoder or an output, for
 * its Rust owner only (obs-core, ffi/pause_record.rs, #7706). */
struct obs_pause_times {
	uint64_t *last_video_ts;
	uint64_t *ts_start;
	uint64_t *ts_end;
	uint64_t *ts_offset;
};
extern struct pause_data *obs_pause_record_of_encoder(obs_encoder_t *encoder);
extern struct pause_data *obs_pause_record_of_output(obs_output_t *output);
extern struct obs_pause_times obs_pause_record_times(struct pause_data *pause);
extern void obs_pause_record_lock(struct pause_data *pause);
extern void obs_pause_record_unlock(struct pause_data *pause);

/* One encoder as the source profiler reads it (#6046). The strings are the
 * encoder's own and valid only during the callback. ns and calls are
 * totals that wrap at 2^32; max_ns is the slowest call since the read
 * before, which sets it back to 0. */
struct obs_encoder_profiler_info {
	uint64_t serial;
	const char *name;
	/* mod_name of the module that registered the encoder's type */
	const char *plugin;
	bool video;
	uint32_t ns;
	uint32_t calls;
	uint32_t max_ns;
};

/* Calls cb for every encoder in the encoder list, under encoders_mutex and
 * without a reference: an encoder leaves the list under that mutex before
 * it is freed. The caller holds no profiler lock and is outside the
 * graphics context (#6046). */
extern void obs_encoder_profiler_enum(void (*cb)(void *param, const struct obs_encoder_profiler_info *info),
				      void *param);

/* The timing of one encode, encode_texture or encode_texture2 call (#6046),
 * as obs_source_call_filter_audio() times filter_audio: only while the
 * source profiler is on or turns on at the next frame (no clock read
 * otherwise), with the clock of its render time. obs_encoder_profiler_begin()
 * is the start, 0 when not timed; obs_encoder_profiler_end() adds the call
 * on the encoder's thread. The totals wrap at 2^32; a call over 2^32 ns
 * counts as 2^32 - 1. */
static inline uint64_t obs_encoder_profiler_begin(void)
{
	return source_profiler_measures_filters() ? os_gettime_ns() : 0;
}

static inline void obs_encoder_profiler_end(struct obs_encoder *encoder, uint64_t start)
{
	if (!start)
		return;
	const uint64_t ns = os_gettime_ns() - start;
	const unsigned long add = (unsigned long)(ns > UINT32_MAX ? UINT32_MAX : ns);
	long total = os_atomic_load_long(&encoder->profiler_ns);
	while (!os_atomic_compare_exchange_long(&encoder->profiler_ns, &total,
						(long)(uint32_t)((unsigned long)total + add)))
		;
	os_atomic_inc_long(&encoder->profiler_calls);
	long max = os_atomic_load_long(&encoder->profiler_max_ns);
	while ((unsigned long)(uint32_t)max < add &&
	       !os_atomic_compare_exchange_long(&encoder->profiler_max_ns, &max, (long)(uint32_t)add))
		;
}

/* Borrowed atomic state addresses; callers reject NULL before this adapter. */
/* Borrowed field address; callers reject NULL before this accessor. */
struct obs_weak_encoder_identity_fields {
	struct obs_encoder *const *encoder;
};
struct obs_weak_encoder_identity_fields obs_weak_encoder_identity_fields(const obs_weak_encoder_t *weak);

/* Borrowed dimension field addresses, with no allocation or value conversion. */
struct obs_encoder_dimensions_fields {
	const enum obs_encoder_type *type;
	char *const *name;
};
struct obs_encoder_dimensions_fields obs_encoder_dimensions_fields(const obs_encoder_t *encoder);

/* Mutable audio-buffer view borrowed for one lifecycle operation. */
struct obs_encoder_audio_buffers_view {
	struct deque *input;
	uint8_t **output;
	struct obs_encoder *encoder;
	size_t (*frame_size)(void *);
	void *context;
};
void obs_encoder_audio_buffers_free(struct obs_encoder_audio_buffers_view *view);
void obs_encoder_audio_buffers_reset(struct obs_encoder_audio_buffers_view *view);
void obs_encoder_audio_buffers_initialize(struct obs_encoder_audio_buffers_view *view, uint32_t rate,
					  enum audio_format format, enum speaker_layout speakers);

/* Borrowed audio field addresses, without allocation or value conversion. */
struct obs_encoder_audio_getters_fields {
	const enum obs_encoder_type *type;
	const size_t *mixer_index;
	char *const *name;
};
struct obs_encoder_audio_getters_fields obs_encoder_audio_getters_fields(const obs_encoder_t *encoder);

/* Read-only field address for the borrowed last-error getter; not EXPORT. */
struct obs_encoder_last_error_fields {
	char *const *message;
};
extern struct obs_encoder_last_error_fields obs_encoder_last_error_fields(obs_encoder_t *encoder);
/* obs-encoder-regions-fields.c.h: an encoder's regions of interest, for their Rust
 * owner only (obs-output, ffi/encoder_regions.rs, #7706). */
struct obs_encoder_regions {
	struct darray *list;
	uint32_t *changes;
};
extern struct obs_encoder_regions obs_encoder_regions_of(obs_encoder_t *encoder);
extern void obs_encoder_regions_lock(obs_encoder_t *encoder);
extern void obs_encoder_regions_unlock(obs_encoder_t *encoder);

/* What adding and listing regions of interest read beside the list; not public ABI. */
struct obs_encoder_roi_list_fields {
	const uint32_t *caps;
	void (*video_size)(void *media, uint32_t *width, uint32_t *height);
};
struct obs_encoder_roi_list_fields obs_encoder_roi_list_fields(obs_encoder_t *encoder);

/* Private encoder context/name view for the name setter; not public ABI. */
struct obs_encoder_set_name_fields {
	struct obs_context_data *context;
	const char *name;
};
extern struct obs_encoder_set_name_fields obs_encoder_set_name_fields(obs_encoder_t *encoder);

extern struct obs_encoder_info *find_encoder(const char *id);

/* Private borrowed encoder-type snapshot, measured against the real C header. */
struct obs_encoder_type_info_fields {
	const char *(*get_name)(void *type_data);
	void *type_data;
	const char *codec;
};
struct obs_encoder_type_info_fields obs_encoder_type_info_fields(const struct obs_encoder_info *info);

/* Read-only registry metadata addresses; registered info remains C-owned. */
struct obs_encoder_registry_query_fields {
	const enum obs_encoder_type *kind;
	const uint32_t *caps;
};
struct obs_encoder_registry_query_fields obs_encoder_registry_query_fields(const struct obs_encoder_info *info);

/* The initializer's thread-local create-only reroute permission. */
extern bool obs_encoder_reroute_allowed(void);
/* Borrowed reroute view; both arguments must be non-NULL and live. */
struct obs_encoder_reroute_fields {
	void *active;
	const void *replacement;
	size_t size;
	int original_type;
	int replacement_type;
	const char *original_codec;
	const char *replacement_codec;
	obs_data_t *settings;
	void *(*create)(obs_data_t *, obs_encoder_t *);
};
struct obs_encoder_reroute_fields obs_encoder_reroute_fields(obs_encoder_t *encoder,
							     const struct obs_encoder_info *info);

extern char *obs_encoder_dup_last_error(obs_encoder_t *encoder);

extern bool obs_encoder_initialize(obs_encoder_t *encoder);
extern void obs_encoder_shutdown(obs_encoder_t *encoder);
extern void obs_encoder_shutdown_unstarted(obs_encoder_t *encoder);
extern video_t *obs_encoder_unbind_video(obs_encoder_t *encoder, video_t *const *videos, size_t num);
extern void obs_encoder_rebind_video(obs_encoder_t *encoder, video_t *video);

extern void obs_encoder_start(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);

/* Borrowed counter addresses: avoid mirroring the private encoder layout in
 * Rust. No ownership, allocation, synchronization or value conversion here. */
struct obs_encoder_counter_fields {
	const uint32_t *encoded_frames;
	const uint64_t *pause_offset;
};

struct obs_encoder_counter_fields obs_encoder_counter_fields(const obs_encoder_t *encoder);
/* Borrowed GPU scaling fields. No allocation, ownership or value conversion. */
struct obs_encoder_gpu_scaling_getters_fields {
	char *const *name;
};
struct obs_encoder_gpu_scaling_getters_fields obs_encoder_gpu_scaling_getters_fields(const obs_encoder_t *encoder);

/* Borrowed metadata field addresses. C retains the encoder layout; no
 * allocation, ownership, synchronization or value conversion occurs here. */
struct obs_encoder_metadata_fields {
	const char *const *codec;
	const enum obs_encoder_type *type;
	const char *const *id;
	void *const *type_data;
	const uint32_t *caps;
};
struct obs_encoder_metadata_fields obs_encoder_metadata_fields(const obs_encoder_t *encoder);

/* Borrowed defaults callbacks; the original C helper below remains available. */
struct obs_encoder_defaults_fields {
	void (*legacy)(obs_data_t *settings);
	void (*modern)(obs_data_t *settings, void *type_data);
	void *type_data;
};
struct obs_encoder_defaults_fields obs_encoder_defaults_type_fields(const struct obs_encoder_info *info);
struct obs_encoder_defaults_fields obs_encoder_defaults_instance_fields(const obs_encoder_t *encoder);

/* Shared by the C defaults API and C-reference property constructors. */
static inline obs_data_t *encoder_get_defaults(const struct obs_encoder_info *info)
{
	obs_data_t *settings = obs_data_create();
	if (info->get_defaults) {
		info->get_defaults(settings);
	}
	if (info->get_defaults2) {
		info->get_defaults2(settings, info->type_data);
	}
	return settings;
}

/* Borrowed active extra-data callback and context, without dispatch. */
struct obs_encoder_extra_data_fields {
	bool (*callback)(void *data, uint8_t **extra_data, size_t *size);
	void *data;
};
struct obs_encoder_extra_data_fields obs_encoder_extra_data_fields(const obs_encoder_t *encoder);

/* Borrowed installed priming callback and plugin data, without dispatch. */
struct obs_encoder_priming_samples_fields {
	uint32_t (*callback)(void *data);
	void *data;
};
struct obs_encoder_priming_samples_fields obs_encoder_priming_samples_fields(const obs_encoder_t *encoder);

/* Callback snapshots; all handles remain borrowed from the registered type/encoder. */
struct obs_encoder_properties_fields {
	obs_properties_t *(*properties)(void *data);
	obs_properties_t *(*properties2)(void *data, void *type_data);
	void (*defaults)(obs_data_t *settings);
	void (*defaults2)(obs_data_t *settings, void *type_data);
	void *type_data;
	void *data;
	obs_data_t *settings;
};
struct obs_encoder_properties_fields obs_encoder_properties_type_fields(const struct obs_encoder_info *info);
struct obs_encoder_properties_fields obs_encoder_properties_instance_fields(const obs_encoder_t *encoder);

/* Borrowed addresses only; C retains the complete encoder layout. */
struct obs_encoder_frame_rate_divisor_fields {
	const enum obs_encoder_type *type;
	char *const *name;
};
struct obs_encoder_frame_rate_divisor_fields obs_encoder_frame_rate_divisor_fields(const obs_encoder_t *encoder);

/* Borrowed writable configuration fields. Caller rejects NULL first. */
struct obs_encoder_configuration_fields {
	const enum obs_encoder_type *kind;
	const char *name;
};
struct obs_encoder_configuration_fields obs_encoder_configuration_fields(obs_encoder_t *encoder);
bool obs_encoder_configuration_output_size(void *media, uint32_t *width, uint32_t *height);

/* What the encoded packet interleaver reads from an encoder, as values: the
 * time base, the frame size and the encoder group (NULL without one). Not
 * EXPORT. */
struct obs_encoder_interleave_info {
	uint32_t timebase_num;
	uint32_t timebase_den;
	size_t framesize;
	struct obs_encoder_group *group;
};

extern struct obs_encoder_interleave_info obs_encoder_interleave_info(const obs_encoder_t *encoder);
/* The group's num_encoders_started, read under its mutex. Not EXPORT. */
extern uint32_t obs_encoder_group_num_started(struct obs_encoder_group *group);
extern void obs_encoder_stop(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);
/* Clears the encoder's video-input divisor phase so the group's start frame is
 * the next one it receives. Called on the graphics thread by video_sleep()
 * after the group's start_timestamp is set. Not EXPORT. */
extern void obs_encoder_align_frame_rate_divisor(obs_encoder_t *encoder, uint64_t start_timestamp);

extern void obs_encoder_add_output(struct obs_encoder *encoder, struct obs_output *output);
extern void obs_encoder_remove_output(struct obs_encoder *encoder, struct obs_output *output);

extern bool start_gpu_encode(obs_encoder_t *encoder);
extern void stop_gpu_encode(obs_encoder_t *encoder);

extern bool do_encode(struct obs_encoder *encoder, struct encoder_frame *frame, const uint64_t *frame_cts);
extern void send_off_encoder_packet(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt);

void obs_encoder_destroy(obs_encoder_t *encoder);

/* ------------------------------------------------------------------------- */
/* services */

struct obs_weak_service {
	struct obs_weak_ref ref;
	struct obs_service *service;
};

struct obs_service {
	struct obs_context_data context;
	struct obs_service_info info;

	/* indicates ownership of the info.id buffer */
	bool owns_info_id;

	bool active;
	bool destroy;
	struct obs_output *output;
};

extern const struct obs_service_info *find_service(const char *id);

/* Borrowed handler field addresses; callers must reject NULL before access. */
struct obs_service_handler_getters_fields {
	signal_handler_t *const *signal;
	proc_handler_t *const *proc;
};
extern struct obs_service_handler_getters_fields obs_service_handler_getters_fields(const obs_service_t *service);

/* Private field view for the #3840 Rust state accessors. No ownership transfer. */
struct obs_service_state_fields {
	bool *active;
	bool *destroy;
	obs_output_t **output;
	obs_weak_object_t *const *control;
};

extern struct obs_service_state_fields obs_service_state_fields(obs_service_t *service);

/* Private field view for the #3840 Rust info-table and plugin-data
 * accessors: the service's own table copy and its plugin data. Borrowed. */
struct obs_service_info_accessors_fields {
	struct obs_service_info *info;
	void **data;
};

extern struct obs_service_info_accessors_fields obs_service_info_accessors_fields(obs_service_t *service);
extern obs_service_t **obs_service_output_service_field(obs_output_t *output);

extern void obs_service_activate(struct obs_service *service);
extern void obs_service_deactivate(struct obs_service *service, bool remove);
/* obs-service.c: the callback table and plugin data of a service, for obs-service-getters.c
 * and its Rust port (#1899). */
extern const struct obs_service_info *obs_service_get_info_table(const obs_service_t *service);
extern void *obs_service_get_plugin_data(const obs_service_t *service);
/* obs-service.c: the context fields obs-service-getters.c reads (#1913). */
extern const char *obs_service_get_context_name(const obs_service_t *service);
extern obs_data_t *obs_service_get_context_settings(const obs_service_t *service);
/* obs-service.c: the steps on struct obs_service, its context and its
 * reference counts that the lifecycle in obs-service-getters.c takes (#1920). */
extern obs_module_t *obs_service_module_first(bool disabled);
extern obs_module_t *obs_service_module_next(obs_module_t *module);
extern size_t obs_service_module_service_count(obs_module_t *module);
extern const char *obs_service_module_service_id(obs_module_t *module, size_t i);
extern enum obs_module_load_state obs_service_module_load_state(obs_module_t *module);
extern obs_service_t *obs_service_context_new(const char *name, obs_data_t *settings, obs_data_t *hotkey_data,
					      bool private);
extern void obs_service_set_info(obs_service_t *service, const struct obs_service_info *info);
extern void obs_service_set_owner(obs_service_t *service, const char *id);
extern void obs_service_set_plugin_data(obs_service_t *service, void *data);
extern void obs_service_context_insert(obs_service_t *service);
extern void obs_service_context_remove(obs_service_t *service);
extern void obs_service_context_free(obs_service_t *service);
extern void obs_service_set_destroy(obs_service_t *service);
extern bool obs_service_is_destroying(const obs_service_t *service);
extern bool obs_service_is_active(const obs_service_t *service);
extern void obs_service_set_active(obs_service_t *service, bool active);
extern bool obs_service_has_output(const obs_service_t *service);
extern void obs_service_clear_output(obs_service_t *service);
extern void obs_service_detach_from_output(obs_service_t *service);
extern obs_weak_service_t *obs_service_get_control(const obs_service_t *service);
extern bool obs_weak_service_strong_release(obs_weak_service_t *weak);
extern void obs_weak_service_weak_addref(obs_weak_service_t *weak);
extern bool obs_weak_service_weak_release(obs_weak_service_t *weak);
extern bool obs_weak_service_weak_get_ref(obs_weak_service_t *weak);
extern obs_service_t *obs_weak_service_target(const obs_weak_service_t *weak);
extern void obs_weak_service_free(obs_weak_service_t *weak);
extern bool obs_service_initialize(struct obs_service *service, struct obs_output *output);

void obs_service_destroy(obs_service_t *service);

void obs_output_remove_encoder_internal(struct obs_output *output, struct obs_encoder *encoder);
bool obs_output_needs_encoders(const struct obs_output *output);
bool obs_output_starting(const struct obs_output *output);

/** Internal Source Profiler functions **/

/* Start of frame in graphics loop */
extern void source_profiler_frame_begin(void);
/* Process data collected during frame */
extern void source_profiler_frame_collect(void);

/* Start/end of outputs being rendered (GPU timer begin/end) */
extern void source_profiler_render_begin(void);
extern void source_profiler_render_end(void);

/* Reset settings, buffers, and GPU timers when video settings change */
extern void source_profiler_reset_video(struct obs_video_info *ovi);

/* Turn the profiler off and free its samples, timers and ranges, at
 * obs_shutdown() before the graphics subsystem goes (#5892) */
extern void source_profiler_free(void);

/* Signal that source received an async frame */
extern void source_profiler_async_frame_received(obs_source_t *source);

/* Get timestamp for start of tick */
extern uint64_t source_profiler_source_tick_start(void);
/* Submit start timestamp for source */
extern void source_profiler_source_tick_end(obs_source_t *source, uint64_t start);

/* Obtain GPU timer and start timestamp for render start of a source. */
extern uint64_t source_profiler_source_render_begin(gs_timer_t **timer);
/* Submit start timestamp and GPU timer after rendering source */
extern void source_profiler_source_render_end(obs_source_t *source, uint64_t start, gs_timer_t *timer);

/* Remove source from profiler hashmaps */
extern void source_profiler_remove_source(obs_source_t *source);

/* A profiling run that a client starts and stops (#5939), behind the global
 * procs source_profiler_run_start, _stop, _status and _results. A duration
 * of 0 runs until stopped; a duration needs a frame rate. The JSON strings
 * are bmalloc'd. */
extern bool source_profiler_run_start(bool gpu, uint32_t seconds);
extern void source_profiler_run_stop(void);
extern char *source_profiler_run_status_json(void);
extern char *source_profiler_run_results_json(void);

/* Synthetic pipeline stage GPU scopes and ref-counted live GPU pass tree (#6900). */
enum source_profiler_stage {
	SOURCE_PROFILER_STAGE_CANVAS_COMPOSITE = 0,
	SOURCE_PROFILER_STAGE_OUTPUT_SCALE = 1,
	SOURCE_PROFILER_STAGE_COLOR_CONVERT = 2,
	SOURCE_PROFILER_STAGE_STAGE_READBACK = 3,
	SOURCE_PROFILER_STAGE_GPU_ENCODE_COPY = 4,
	SOURCE_PROFILER_STAGE_DISPLAY_RENDER = 5,
};

extern void source_profiler_stage_begin(enum source_profiler_stage stage);
extern void source_profiler_stage_end(void);
extern size_t source_profiler_live_gpu_acquire(void);
extern size_t source_profiler_live_gpu_release(void);
extern char *source_profiler_live_gpu_tree_json(void);

/* The mod_name of the module that registered the source's type, or NULL
 * (#5903) */
/* EXPORTed for in-tree consumers that link the shared libobs: the Rust source
 * profiler through FFI, and the cmocka test of the script owner (#5906). Not
 * public API; obs.h stays upstream's. */
EXPORT const char *obs_source_get_owner_mod_name(const obs_source_t *source);

/* The time in the update and get_properties callbacks (#6085) */
enum source_profiler_settings_call {
	SOURCE_PROFILER_SETTINGS_UPDATE,
	SOURCE_PROFILER_SETTINGS_PROPERTIES,
};

/* The object kind of a settings call, in the order the run results sort
 * them */
enum source_profiler_settings_object {
	SOURCE_PROFILER_SETTINGS_SOURCE,
	SOURCE_PROFILER_SETTINGS_ENCODER,
	SOURCE_PROFILER_SETTINGS_OUTPUT,
};

/* One update or get_properties call of an object took ns. While the source
 * profiler measures, it goes to the plugin's session totals and to the
 * active run. plugin NULL is libobs ("core"). Any thread. */
extern void source_profiler_settings_call(enum source_profiler_settings_call call,
					  enum source_profiler_settings_object object, const char *name,
					  const char *plugin, uint64_t ns);

/* GPU memory (#6087): libobs made the GPU resource `resource` of `bytes`
 * for the source `owner` (its name and plugin; NULL plugin is core), or for
 * itself with `owner` NULL; destroyed it; or the source is gone. Always
 * counted, from any thread. */
extern void source_profiler_gpu_create(const void *resource, const void *owner, const char *name, const char *plugin,
				       uint64_t bytes);
extern void source_profiler_gpu_destroy(const void *resource);
/* Set the thread's GPU memory owner around a source callback (#6087, Rust
 * since #6470); pop restores what push returned, so nested callbacks (a filter
 * rendering its target) credit the inner source. */
extern obs_source_t *obs_gpu_owner_push(obs_source_t *source);
extern void obs_gpu_owner_pop(obs_source_t *previous);
/* Where obs_init_graphics() reports the GPU resources libobs makes and frees
 * (#6087, obs-gpu-owner.c): `created` files a resource under the thread's
 * owner, or under libobs when there is none. */
struct gs_memory_hook;
extern const struct gs_memory_hook gpu_memory_hook;
extern void source_profiler_gpu_owner_gone(const void *source);

/* The start of a timed settings call: 0 while the source profiler does not
 * measure, so the end does nothing */
static inline uint64_t obs_settings_profiler_begin(void)
{
	return source_profiler_measures_filters() ? os_gettime_ns() : 0;
}

/* The end of a timed settings call of a source, an encoder or an output */
static inline void obs_source_settings_profiler_end(const obs_source_t *source, enum source_profiler_settings_call call,
						    uint64_t start)
{
	if (start)
		source_profiler_settings_call(call, SOURCE_PROFILER_SETTINGS_SOURCE, source->context.name,
					      obs_source_get_owner_mod_name(source), os_gettime_ns() - start);
}

static inline const char *obs_settings_profiler_plugin(const struct obs_context_data *context)
{
	const obs_module_t *owner = obs_context_owner(context);
	return owner ? owner->mod_name : NULL;
}

static inline void obs_encoder_settings_profiler_end(const obs_encoder_t *encoder,
						     enum source_profiler_settings_call call, uint64_t start)
{
	if (start)
		source_profiler_settings_call(call, SOURCE_PROFILER_SETTINGS_ENCODER, encoder->context.name,
					      obs_settings_profiler_plugin(&encoder->context), os_gettime_ns() - start);
}

static inline void obs_output_settings_profiler_end(const obs_output_t *output, enum source_profiler_settings_call call,
						    uint64_t start)
{
	if (start)
		source_profiler_settings_call(call, SOURCE_PROFILER_SETTINGS_OUTPUT, output->context.name,
					      obs_settings_profiler_plugin(&output->context), os_gettime_ns() - start);
}

/* The source profiler as the properties field adapters reach it (#6085).
 * Standalone link tests include those adapters, so each adapter holds the
 * profiler as a pointer that obs_startup sets, not as a link-time
 * reference. NULL: the calls are not timed. */
struct obs_settings_profiler_hook {
	bool (*measures)(void);
	void (*call)(enum source_profiler_settings_call call, enum source_profiler_settings_object object,
		     const char *name, const char *plugin, uint64_t ns);
};

extern void obs_source_properties_fields_set_profiler(const struct obs_settings_profiler_hook *hook);
extern void obs_encoder_properties_fields_set_profiler(const struct obs_settings_profiler_hook *hook);
extern void obs_output_properties_fields_set_profiler(const struct obs_settings_profiler_hook *hook);

/* The timing of the get_properties calls of the Rust properties exports
 * (#6085), in the properties field adapters: the start is 0 while the
 * profiler does not measure */
extern uint64_t obs_source_properties_profiler_start(void);
extern void obs_source_properties_profiler_end(const obs_source_t *source, uint64_t start);
extern uint64_t obs_encoder_properties_profiler_start(void);
extern void obs_encoder_properties_profiler_end(const obs_encoder_t *encoder, uint64_t start);
extern uint64_t obs_output_properties_profiler_start(void);
extern void obs_output_properties_profiler_end(const obs_output_t *output, uint64_t start);

/* The name a script registered for the type, or NULL (#5906). Declared off
 * the public header: it stays a fork-internal entry point, and obs-scripting
 * is a shared library that still needs the symbol exported. */
EXPORT void obs_register_source_owner(const char *type_id, const char *owner);
/* The registered owner for a type, or NULL. */
extern const char *obs_source_get_registered_owner(const char *type_id);
/* Frees the registrations; obs_shutdown() only. */
extern void obs_source_owners_free(void);
/* Private view for the Rust obs_source_get_owner_mod_name()
 * (obs-source-owners-fields.c.h, #6018). */
extern const char *obs_source_owners_unversioned_id(const obs_source_t *source);
extern const char *obs_source_owners_module_name(const obs_source_t *source);

/* Borrowed callback seam for the Rust connect-time query. */
struct obs_output_connect_time_fields {
	void *data;
	int (*callback)(void *data);
};
extern struct obs_output_connect_time_fields obs_output_connect_time_fields(const obs_output_t *output);

#include "libobs/obs-canvas-signals.h"
