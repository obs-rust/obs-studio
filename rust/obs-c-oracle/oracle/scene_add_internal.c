/* Tier 3: the unchanged obs_scene_add_internal() of
 * libobs/obs-scenes-add-internal.c.h (#7295) against the Rust export
 * obs_scene_add_internal_run(), reached through the production adapter
 * (libobs/obs-scenes-add-internal-fields.c.h, compiled here) and its static
 * wrapper, with its mutex context on the wrapper's stack. Both run on the
 * same real-layout scenes, items and sources and through the same recording
 * stand-ins for os_gettime_ns(), obs_source_get_ref(), blog(), the mutex
 * calls, obs_source_add_active_child(), obs_source_release(),
 * obs_data_create(), obs_source_get_name(), the signal connect, and the
 * statics of obs-scene.c.h the add uses (full_lock(), full_unlock(),
 * pos_from_absolute(), get_scene_dimensions(), source_has_audio(),
 * init_hotkeys() and the rename handler). Each call is logged with its
 * arguments as indices into the world; the lock calls also log the scene's
 * list and id counter as they stand, so a link made or an id taken outside
 * the lock shows. The logs, the
 * answer, every field of the new item (the mutex as its bytes, floats as
 * bit patterns), the scene's list and id counter are compared field by
 * field. Planted mutants of the original run through the same probe. The
 * intentional differences are in the header of add_internal_parity.rs. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SAI_TLS __declspec(thread)
#else
#define SAI_TLS _Thread_local
#endif

#define SAI_SCENES 2
#define SAI_SOURCES 4
#define SAI_SEEDED 3
#define SAI_LOG_MAX 40
#define SAI_NONE 0xffu
/* The new item's index in a logged list. */
#define SAI_NEW 9
#define SAI_MUTEX_BYTE 0xa5

enum sai_op {
	OP_NOW = 1,
	OP_GET_REF,
	OP_BLOG,
	OP_MUTEX_INIT,
	OP_MUTEX_DESTROY,
	OP_ADD_CHILD,
	OP_RELEASE,
	OP_DATA_CREATE,
	OP_DIMS,
	OP_POS,
	OP_HAS_AUDIO,
	OP_LOCK,
	OP_UNLOCK,
	OP_NAME,
	OP_HANDLER,
	OP_CONNECT,
	OP_INIT_HOTKEYS,
};

enum sai_flag {
	F_REF_FAILS = 1 << 0,
	F_REMOVED = 1 << 1,
	F_MUTEX_FAILS = 1 << 2,
	F_REFUSED = 1 << 3,
	F_AUDIO = 1 << 4,
	F_ABSOLUTE = 1 << 5,
	F_PRIVATE = 1 << 6,
};

/* `struct Script` of add_internal_parity.rs. */
struct sai_script {
	/* The scene and source passed (SAI_NONE for NULL), the item to insert
	 * after (a seeded index, SAI_NONE for NULL), and how many items scene
	 * 0 holds already. */
	uint8_t scene;
	uint8_t source;
	uint8_t after;
	uint8_t seeded;
	uint8_t flags;
	uint8_t pad[3];
	int64_t id;
	int64_t id_counter;
	uint64_t now;
};

struct sai_entry {
	int op;
	long long a;
	long long b;
	long long c;
};

/* The new item's fields, as compared. */
struct sai_item_state {
	long long source;
	long long parent;
	long long next;
	long long prev;
	int64_t id;
	long ref;
	long active_refs;
	uint32_t align;
	uint32_t scale_x, scale_y, scale_ref_x, scale_ref_y, pos_x, pos_y;
	uint32_t draw[16];
	uint32_t box[16];
	long long private_settings;
	long long toggle_visibility;
	bool user_visible, visible, locked, is_group, is_scene, absolute, mutex_copied;
	size_t actions;
	bool action_visible;
	uint64_t action_timestamp;
};

struct sai_log {
	unsigned count;
	struct sai_entry entries[SAI_LOG_MAX];
	long long answer;
	struct sai_item_state item;
	long long first;
	long long seeded_next[SAI_SEEDED];
	long long seeded_prev[SAI_SEEDED];
	int64_t id_counter;
};

struct sai_world {
	struct obs_scene scenes[SAI_SCENES];
	struct obs_source sources[SAI_SOURCES];
	struct obs_source scene_sources[SAI_SCENES];
	struct obs_scene_item seeded[SAI_SEEDED];
	char names[SAI_SOURCES][8];
	char handlers[SAI_SOURCES];
	char settings;
	const struct sai_script *script;
	struct sai_log *log;
};

static SAI_TLS struct sai_world *current;

static void record(int op, long long a, long long b, long long c)
{
	struct sai_log *log = current->log;
	if (log->count < SAI_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
		log->entries[log->count].c = c;
	}
	log->count++;
}

static long long source_index(const obs_source_t *source)
{
	for (long long k = 0; k < SAI_SOURCES; k++)
		if (source == &current->sources[k])
			return k;
	for (long long k = 0; k < SAI_SCENES; k++)
		if (source == &current->scene_sources[k])
			return 100 + k;
	return source ? -2 : -1;
}

static long long scene_index(const obs_scene_t *scene)
{
	for (long long k = 0; k < SAI_SCENES; k++)
		if (scene == &current->scenes[k])
			return k;
	return scene ? -2 : -1;
}

/* A seeded item by index; any other is the new one, SAI_NEW. */
static long long item_index(const obs_sceneitem_t *item)
{
	for (long long k = 0; k < SAI_SEEDED; k++)
		if (item == &current->seeded[k])
			return k;
	return item ? SAI_NEW : -1;
}

/* The scene's list as one number: each item's index in order, then each
 * one's prev, base 16. */
static long long list_code(const obs_scene_t *scene)
{
	long long code = 1;
	unsigned n = 0;
	for (const obs_sceneitem_t *item = scene->first_item; item && n < 8; item = item->next, n++)
		code = code * 16 + (item_index(item) + 2) * 2 + (item_index(item->prev) + 2) * 32;
	return code;
}

static uint64_t rec_now(void)
{
	record(OP_NOW, 0, 0, 0);
	return current->script->now;
}

static obs_source_t *rec_get_ref(obs_source_t *source)
{
	record(OP_GET_REF, source_index(source), 0, 0);
	if (!source || (current->script->flags & F_REF_FAILS))
		return NULL;
	return source;
}

static long long message_index(const char *format)
{
	static const char *const messages[] = {
		"Tried to add a NULL source to a scene",
		"Tried to add a removed source to a scene",
		"Failed to create scene item mutex",
		"Failed to add source to scene due to infinite source recursion",
	};
	for (long long k = 0; k < 4; k++)
		if (strcmp(format, messages[k]) == 0)
			return k;
	return -1;
}

#if defined(__GNUC__)
__attribute__((format(printf, 2, 3)))
#endif
static void rec_blog(int level, const char *format, ...)
{
	record(OP_BLOG, level, message_index(format), 0);
}

/* winpthreads defines these as macros; replace them outright. */
#undef pthread_mutex_init
#undef pthread_mutex_destroy

static int rec_mutex_init(pthread_mutex_t *mutex, const pthread_mutexattr_t *attr)
{
	record(OP_MUTEX_INIT, attr == NULL, 0, 0);
	if (current->script->flags & F_MUTEX_FAILS)
		return 1;
	memset(mutex, SAI_MUTEX_BYTE, sizeof(*mutex));
	return 0;
}

static int rec_mutex_destroy(pthread_mutex_t *mutex)
{
	bool marked = true;
	for (size_t k = 0; k < sizeof(*mutex); k++)
		if (((const unsigned char *)mutex)[k] != SAI_MUTEX_BYTE)
			marked = false;
	record(OP_MUTEX_DESTROY, marked, 0, 0);
	return 0;
}

static bool rec_add_active_child(obs_source_t *parent, obs_source_t *child)
{
	record(OP_ADD_CHILD, source_index(parent), source_index(child), 0);
	return !(current->script->flags & F_REFUSED);
}

static void rec_release(obs_source_t *source)
{
	record(OP_RELEASE, source_index(source), 0, 0);
}

static obs_data_t *rec_data_create(void)
{
	record(OP_DATA_CREATE, 0, 0, 0);
	return (obs_data_t *)(void *)&current->settings;
}

static const char *rec_get_name(const obs_source_t *source)
{
	long long k = source_index(source);
	record(OP_NAME, k, 0, 0);
	return k >= 0 && k < SAI_SOURCES ? current->names[k] : NULL;
}

static signal_handler_t *rec_get_signal_handler(const obs_source_t *source)
{
	long long k = source_index(source);
	record(OP_HANDLER, k, 0, 0);
	return k >= 0 && k < SAI_SOURCES ? (signal_handler_t *)(void *)&current->handlers[k] : NULL;
}

static void obs_sceneitem_hotkey_renamed(void *param, calldata_t *data);

static void rec_connect(signal_handler_t *handler, const char *signal, signal_callback_t callback, void *data)
{
	long long h = -1;
	for (long long k = 0; k < SAI_SOURCES; k++)
		if ((void *)handler == (void *)&current->handlers[k])
			h = k;
	record(OP_CONNECT, h, strcmp(signal, "rename") == 0 && callback == obs_sceneitem_hotkey_renamed,
	       item_index(data));
}

/* The statics of obs-scene.c.h that the add and the adapter use. */
static void obs_sceneitem_hotkey_renamed(void *param, calldata_t *data)
{
	(void)param;
	(void)data;
}

static inline void full_lock(struct obs_scene *scene)
{
	record(OP_LOCK, scene_index(scene), list_code(scene), scene->id_counter);
}

static inline void full_unlock(struct obs_scene *scene)
{
	record(OP_UNLOCK, scene_index(scene), list_code(scene), scene->id_counter);
}

static inline void get_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	record(OP_DIMS, item_index(item), scene_index(item->parent), 0);
	*x = 1920.0f + (float)scene_index(item->parent);
	*y = -0.0f;
}

static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_POS, item_index(item), dst == &item->pos && v == &item->pos, item->absolute_coordinates);
	dst->x = 0.5f;
	dst->y = -2.25f;
}

static inline bool source_has_audio(obs_source_t *source)
{
	record(OP_HAS_AUDIO, source_index(source), 0, 0);
	return (current->script->flags & F_AUDIO) != 0;
}

static void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	long long n = -1;
	for (long long k = 0; k < SAI_SOURCES; k++)
		if (name == current->names[k])
			n = k;
	record(OP_INIT_HOTKEYS, scene_index(scene), item_index(item), n);
}

extern const struct obs_source_info sai_group_info;
extern const struct obs_source_info sai_scene_info;
const struct obs_source_info sai_group_info = {.id = "group"};
const struct obs_source_info sai_scene_info = {.id = "scene"};

#define os_gettime_ns rec_now
#define obs_source_get_ref rec_get_ref
#define blog rec_blog
#define pthread_mutex_init rec_mutex_init
#define pthread_mutex_destroy rec_mutex_destroy
#define obs_source_add_active_child rec_add_active_child
#define obs_source_release rec_release
#define obs_data_create rec_data_create
#define obs_source_get_name rec_get_name
#define obs_source_get_signal_handler rec_get_signal_handler
#define signal_handler_connect rec_connect
#define group_info sai_group_info
#define scene_info sai_scene_info

/* The adapter; the Rust export goes through its static wrapper, which calls
 * obs_scene_add_internal_run(): here a trampoline to the export passed in. */
struct obs_scene_add_internal_ctx;
typedef obs_sceneitem_t *(*add_run_fn)(struct obs_scene_add_internal_ctx *ctx, obs_scene_t *scene, obs_source_t *source,
				       obs_sceneitem_t *insert_after, int64_t id);
static SAI_TLS add_run_fn current_run;

#define obs_scene_add_internal_run sai_run
#define obs_scene_add_internal fields_scene_add_internal
#include "libobs/obs-scenes-add-internal-fields.c.h"
#undef obs_scene_add_internal
#undef obs_scene_add_internal_run

obs_sceneitem_t *sai_run(struct obs_scene_add_internal_ctx *ctx, obs_scene_t *scene, obs_source_t *source,
			 obs_sceneitem_t *insert_after, int64_t id)
{
	return current_run(ctx, scene, source, insert_after, id);
}

/* The original. */
#include "libobs/obs-scenes-add-internal.c.h"

/* Planted mutants of the original, each one change. */
enum mutant {
	M_TIME_AFTER_SCENE,
	M_REMOVED_KEPT,
	M_REMOVED_AS_ERROR,
	M_NO_MUTEX_DESTROY,
	M_RECURSION_KEEPS_REF,
	M_ID_IGNORED,
	M_ID_POST_INCREMENT,
	M_NO_ID_FOR_NEGATIVE,
	M_ID_BEFORE_LOCK,
	M_KIND_SWAPPED,
	M_ABSOLUTE_ALWAYS,
	M_NO_POS,
	M_AUDIO_VISIBLE,
	M_NO_ACTION,
	M_NO_PREV_FIX,
	M_INSERT_BEFORE,
	M_APPEND_AT_HEAD,
	M_LINK_AFTER_UNLOCK,
	M_HOTKEYS_IN_PRIVATE,
	M_NO_RENAME,
	M_SCALE_REF_SWAPPED,
	M_COUNT,
};

static SAI_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_link(obs_scene_t *scene, struct obs_scene_item *item, obs_sceneitem_t *insert_after)
{
	struct obs_scene_item *last;

	if (insert_after && MUT(M_INSERT_BEFORE)) {
		obs_sceneitem_t *prev = insert_after->prev;
		if (prev)
			prev->next = item;
		else
			scene->first_item = item;
		item->prev = prev;
		item->next = insert_after;
		insert_after->prev = item;
	} else if (insert_after) {
		obs_sceneitem_t *next = insert_after->next;
		if (next && !MUT(M_NO_PREV_FIX))
			next->prev = item;
		item->next = insert_after->next;
		item->prev = insert_after;
		insert_after->next = item;
	} else if (MUT(M_APPEND_AT_HEAD)) {
		item->next = scene->first_item;
		if (scene->first_item)
			scene->first_item->prev = item;
		scene->first_item = item;
	} else {
		last = scene->first_item;
		if (!last) {
			scene->first_item = item;
		} else {
			while (last->next)
				last = last->next;

			last->next = item;
			item->prev = last;
		}
	}
}

static obs_sceneitem_t *mutant_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					    int64_t id)
{
	struct obs_scene_item *item;
	pthread_mutex_t mutex;

	struct item_action action = {.visible = true, .timestamp = 0};
	if (!MUT(M_TIME_AFTER_SCENE))
		action.timestamp = os_gettime_ns();

	if (!scene)
		return NULL;
	if (MUT(M_TIME_AFTER_SCENE))
		action.timestamp = os_gettime_ns();

	source = obs_source_get_ref(source);
	if (!source) {
		blog(LOG_ERROR, "Tried to add a NULL source to a scene");
		return NULL;
	}

	if (os_atomic_load_bool(&source->removed)) {
		blog(MUT(M_REMOVED_AS_ERROR) ? LOG_ERROR : LOG_WARNING, "Tried to add a removed source to a scene");
		if (MUT(M_REMOVED_KEPT))
			return NULL;
		goto release_source_and_fail;
	}

	if (pthread_mutex_init(&mutex, NULL) != 0) {
		blog(LOG_WARNING, "Failed to create scene item mutex");
		goto release_source_and_fail;
	}

	if (!obs_source_add_active_child(scene->source, source)) {
		blog(LOG_WARNING, "Failed to add source to scene due to "
				  "infinite source recursion");
		if (!MUT(M_NO_MUTEX_DESTROY))
			pthread_mutex_destroy(&mutex);
		if (MUT(M_RECURSION_KEEPS_REF))
			return NULL;
		goto release_source_and_fail;
	}

	item = bzalloc(sizeof(struct obs_scene_item));
	item->source = source;
	item->id = id;
	if (!id && MUT(M_ID_BEFORE_LOCK))
		item->id = ++scene->id_counter;
	item->parent = scene;
	item->ref = 1;
	item->align = OBS_ALIGN_TOP | OBS_ALIGN_LEFT;
	item->actions_mutex = mutex;
	os_atomic_set_bool(&item->user_visible, true);
	item->locked = false;
	item->is_group = strcmp(source->info.id, group_info.id) == 0;
	item->is_scene = strcmp(source->info.id, scene_info.id) == 0;
	if (MUT(M_KIND_SWAPPED)) {
		bool t = item->is_group;
		item->is_group = item->is_scene;
		item->is_scene = t;
	}
	item->private_settings = obs_data_create();
	item->toggle_visibility = OBS_INVALID_HOTKEY_PAIR_ID;
	item->absolute_coordinates = MUT(M_ABSOLUTE_ALWAYS) ? true : scene->absolute_coordinates;
	os_atomic_set_long(&item->active_refs, 1);
	vec2_set(&item->scale, 1.0f, 1.0f);
	if (MUT(M_SCALE_REF_SWAPPED))
		get_scene_dimensions(item, &item->scale_ref.y, &item->scale_ref.x);
	else
		get_scene_dimensions(item, &item->scale_ref.x, &item->scale_ref.y);
	matrix4_identity(&item->draw_transform);
	matrix4_identity(&item->box_transform);

	if (!item->absolute_coordinates && !MUT(M_NO_POS))
		pos_from_absolute(&item->pos, &item->pos, item);

	if (source_has_audio(source) && !MUT(M_AUDIO_VISIBLE)) {
		os_atomic_set_bool(&item->visible, false);
		if (!MUT(M_NO_ACTION))
			da_push_back(item->audio_actions, &action);
	} else {
		os_atomic_set_bool(&item->visible, true);
	}

	full_lock(scene);
	if (MUT(M_ID_IGNORED) || (MUT(M_NO_ID_FOR_NEGATIVE) && id < 0))
		item->id = ++scene->id_counter;
	else if (!id && MUT(M_ID_POST_INCREMENT))
		item->id = scene->id_counter++;
	else if (!id && !MUT(M_ID_BEFORE_LOCK))
		item->id = ++scene->id_counter;
	if (!MUT(M_LINK_AFTER_UNLOCK))
		mutant_link(scene, item, insert_after);
	full_unlock(scene);
	if (MUT(M_LINK_AFTER_UNLOCK))
		mutant_link(scene, item, insert_after);

	if (!scene->source->context.private || MUT(M_HOTKEYS_IN_PRIVATE))
		init_hotkeys(scene, item, obs_source_get_name(source));

	if (!MUT(M_NO_RENAME))
		signal_handler_connect(obs_source_get_signal_handler(source), "rename", obs_sceneitem_hotkey_renamed,
				       item);

	return item;

release_source_and_fail:
	obs_source_release(source);
	return NULL;
}

#undef MUT
#undef os_gettime_ns
#undef obs_source_get_ref
#undef blog
#undef pthread_mutex_init
#undef pthread_mutex_destroy
#undef obs_source_add_active_child
#undef obs_source_release
#undef obs_data_create
#undef obs_source_get_name
#undef obs_source_get_signal_handler
#undef signal_handler_connect
#undef group_info
#undef scene_info

typedef obs_sceneitem_t *(*add_fn)(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after, int64_t id);

unsigned oracle_scene_add_internal_probe(add_run_fn run, const struct sai_script *script);
unsigned oracle_scene_add_internal_mutants(void);
unsigned oracle_scene_add_internal_mutant_probe(unsigned index, const struct sai_script *script);

static const char *const source_ids[SAI_SOURCES] = {"group", "scene", "input", "groups"};

static uint32_t bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return u;
}

static void capture_item(struct sai_item_state *s, const struct obs_scene_item *item)
{
	s->source = source_index(item->source);
	s->parent = scene_index(item->parent);
	s->next = item_index(item->next);
	s->prev = item_index(item->prev);
	s->id = item->id;
	s->ref = item->ref;
	s->active_refs = item->active_refs;
	s->align = item->align;
	s->scale_x = bits(item->scale.x);
	s->scale_y = bits(item->scale.y);
	s->scale_ref_x = bits(item->scale_ref.x);
	s->scale_ref_y = bits(item->scale_ref.y);
	s->pos_x = bits(item->pos.x);
	s->pos_y = bits(item->pos.y);
	for (unsigned k = 0; k < 16; k++) {
		s->draw[k] = bits(((const float *)&item->draw_transform)[k]);
		s->box[k] = bits(((const float *)&item->box_transform)[k]);
	}
	s->private_settings = (const void *)item->private_settings == (const void *)&current->settings
				      ? 1
				      : (item->private_settings ? -2 : -1);
	s->toggle_visibility = (long long)item->toggle_visibility;
	s->user_visible = item->user_visible;
	s->visible = item->visible;
	s->locked = item->locked;
	s->is_group = item->is_group;
	s->is_scene = item->is_scene;
	s->absolute = item->absolute_coordinates;
	s->mutex_copied = true;
	for (size_t k = 0; k < sizeof(item->actions_mutex); k++)
		if (((const unsigned char *)&item->actions_mutex)[k] != SAI_MUTEX_BYTE)
			s->mutex_copied = false;
	s->actions = item->audio_actions.num;
	if (item->audio_actions.num) {
		s->action_visible = item->audio_actions.array[0].visible;
		s->action_timestamp = item->audio_actions.array[0].timestamp;
	}
}

/* The original or a mutant through `add`, or the export through the
 * adapter's wrapper when `add` is NULL. */
static void run(struct sai_log *log, add_fn add, add_run_fn export_run, const struct sai_script *script)
{
	struct sai_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	w->log = log;
	w->script = script;
	for (unsigned k = 0; k < SAI_SOURCES; k++) {
		snprintf(w->names[k], sizeof(w->names[k]), "s%u", k);
		w->sources[k].info.id = source_ids[k];
	}
	if (script->flags & F_REMOVED)
		for (unsigned k = 0; k < SAI_SOURCES; k++)
			w->sources[k].removed = true;
	for (unsigned k = 0; k < SAI_SCENES; k++) {
		w->scenes[k].source = &w->scene_sources[k];
		w->scenes[k].id_counter = script->id_counter + k;
		w->scenes[k].absolute_coordinates = (script->flags & F_ABSOLUTE) != 0;
		w->scene_sources[k].context.private = (script->flags & F_PRIVATE) != 0;
	}
	unsigned seeded = script->seeded < SAI_SEEDED ? script->seeded : SAI_SEEDED;
	for (unsigned k = 0; k < seeded; k++) {
		w->seeded[k].parent = &w->scenes[0];
		w->seeded[k].prev = k ? &w->seeded[k - 1] : NULL;
		if (k)
			w->seeded[k - 1].next = &w->seeded[k];
	}
	if (seeded)
		w->scenes[0].first_item = &w->seeded[0];

	obs_scene_t *scene = script->scene < SAI_SCENES ? &w->scenes[script->scene] : NULL;
	obs_source_t *source = script->source < SAI_SOURCES ? &w->sources[script->source] : NULL;
	obs_sceneitem_t *after = script->after < seeded ? &w->seeded[script->after] : NULL;

	current = w;
	obs_sceneitem_t *item;
	/* The intentional difference (#7739): the export does not use an insert
	 * point that is not in the scene, so the original gets none. */
	if (!export_run && after && after->parent != scene)
		after = NULL;
	if (add) {
		item = add(scene, source, after, script->id);
	} else {
		current_run = export_run;
		item = fields_scene_add_internal(scene, source, after, script->id);
		current_run = NULL;
		/* The intentional difference (#7740): a second reference, for
		 * the caller. */
		if (item)
			item->ref--;
	}
	log->answer = item ? SAI_NEW : -1;
	if (item)
		capture_item(&log->item, item);
	log->first = item_index(w->scenes[0].first_item);
	for (unsigned k = 0; k < SAI_SEEDED; k++) {
		log->seeded_next[k] = item_index(w->seeded[k].next);
		log->seeded_prev[k] = item_index(w->seeded[k].prev);
	}
	log->id_counter = scene ? scene->id_counter : 0;
	current = NULL;
	if (item) {
		da_free(item->audio_actions);
		bfree(item);
	}
	free(w);
}

static bool items_equal(const struct sai_item_state *a, const struct sai_item_state *b)
{
	if (a->source != b->source || a->parent != b->parent || a->next != b->next || a->prev != b->prev ||
	    a->id != b->id || a->ref != b->ref || a->active_refs != b->active_refs || a->align != b->align ||
	    a->scale_x != b->scale_x || a->scale_y != b->scale_y || a->scale_ref_x != b->scale_ref_x ||
	    a->scale_ref_y != b->scale_ref_y || a->pos_x != b->pos_x || a->pos_y != b->pos_y ||
	    a->private_settings != b->private_settings || a->toggle_visibility != b->toggle_visibility ||
	    a->user_visible != b->user_visible || a->visible != b->visible || a->locked != b->locked ||
	    a->is_group != b->is_group || a->is_scene != b->is_scene || a->absolute != b->absolute ||
	    a->mutex_copied != b->mutex_copied || a->actions != b->actions || a->action_visible != b->action_visible ||
	    a->action_timestamp != b->action_timestamp)
		return false;
	for (unsigned k = 0; k < 16; k++)
		if (a->draw[k] != b->draw[k] || a->box[k] != b->box[k])
			return false;
	return true;
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sai_log *x, const struct sai_log *y)
{
	if (x->count != y->count || x->answer != y->answer || x->first != y->first || x->id_counter != y->id_counter)
		return false;
	if (x->answer >= 0 && !items_equal(&x->item, &y->item))
		return false;
	for (unsigned k = 0; k < SAI_SEEDED; k++)
		if (x->seeded_next[k] != y->seeded_next[k] || x->seeded_prev[k] != y->seeded_prev[k])
			return false;
	unsigned count = x->count < SAI_LOG_MAX ? x->count : SAI_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sai_entry *a = &x->entries[i];
		const struct sai_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(add_fn add, add_run_fn export_run, const struct sai_script *script)
{
	struct sai_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();

	run(&logs[0], obs_scene_add_internal, NULL, script);
	run(&logs[1], add, export_run, script);

	unsigned result = 0;
	if (logs[0].count > SAI_LOG_MAX || logs[1].count > SAI_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_add_internal_probe(add_run_fn run_export, const struct sai_script *script)
{
	return compare(NULL, run_export, script);
}

unsigned oracle_scene_add_internal_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_add_internal_mutant_probe(unsigned index, const struct sai_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(mutant_add_internal, NULL, script);
	current_mutant = -1;
	return result;
}
