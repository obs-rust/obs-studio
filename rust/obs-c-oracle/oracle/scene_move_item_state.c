/* Tier 3: the unchanged move_active_child() and obs_sceneitem_move_hotkeys()
 * of libobs/obs-scenes-move-item-state.c.h (#7287) as
 * oracle_scene_move_active_child() and oracle_sceneitem_move_hotkeys(),
 * against the Rust exports obs_scene_move_active_child_run() and
 * obs_sceneitem_move_hotkeys_run(). Both run on the same real-layout scenes,
 * item and sources and through the same recording stand-ins for
 * obs_source_add_active_child(), obs_source_remove_active_child(), the
 * hotkey pair calls, obs_source_get_name(), init_hotkeys() and
 * obs_data_array_release(); the exports go through the production adapter
 * (libobs/obs-scenes-move-item-state-fields.c.h, compiled here). Each call is
 * logged with its arguments as indices into the world (a scene's or item's
 * source, a pair id, a saved array), and the logs and the item's final pair
 * are compared field by field. The field reads are not logged: the original
 * reads two of them as arguments of one call, in an unspecified order
 * (#7158). Planted mutants of the originals run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SMIS_TLS __declspec(thread)
#else
#define SMIS_TLS _Thread_local
#endif

#define SMIS_SCENES 3
#define SMIS_SOURCES 5
#define SMIS_LOG_MAX 32
#define SMIS_NONE 0xffu

enum smis_op {
	OP_ADD = 1,
	OP_REMOVE,
	OP_SAVE,
	OP_UNREGISTER,
	OP_NAME,
	OP_INIT,
	OP_LOAD,
	OP_RELEASE,
	OP_PAIR,
};

/* `struct Script` of scene_move_item_state_parity.rs. */
struct smis_script {
	/* 0 move_active_child(), 1 obs_sceneitem_move_hotkeys(). */
	uint8_t entry;
	/* The scenes passed (SMIS_NONE for NULL): from and to, or the parent
	 * in `from`. */
	uint8_t from;
	uint8_t to;
	/* Each scene's source, and the item's. */
	uint8_t scene_source[SMIS_SCENES];
	uint8_t item_source;
	int8_t active_refs;
	/* The item's pair id, and which saved arrays the save hands back
	 * (bit 0 data0, bit 1 data1). */
	uint8_t pair;
	uint8_t saved;
};

struct smis_entry {
	int op;
	long long a;
	long long b;
	long long c;
};

struct smis_log {
	unsigned count;
	struct smis_entry entries[SMIS_LOG_MAX];
	long long final_pair;
};

struct smis_world {
	struct obs_scene scenes[SMIS_SCENES];
	struct obs_scene_item item;
	struct obs_source sources[SMIS_SOURCES];
	/* Two arrays a save can hand back, and their names. */
	char arrays[2];
	char names[SMIS_SOURCES][8];
	const struct smis_script *script;
	struct smis_log *log;
	size_t next_pair;
};

static SMIS_TLS struct smis_world *current;

static void record(int op, long long a, long long b, long long c)
{
	struct smis_log *log = current->log;
	if (log->count < SMIS_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
		log->entries[log->count].c = c;
	}
	log->count++;
}

static long long source_index(const obs_source_t *source)
{
	for (long long k = 0; k < SMIS_SOURCES; k++)
		if (source == &current->sources[k])
			return k;
	return source ? -2 : -1;
}

static long long scene_index(const obs_scene_t *scene)
{
	for (long long k = 0; k < SMIS_SCENES; k++)
		if (scene == &current->scenes[k])
			return k;
	return scene ? -2 : -1;
}

static long long array_index(const obs_data_array_t *array)
{
	for (long long k = 0; k < 2; k++)
		if ((const void *)array == (const void *)&current->arrays[k])
			return k;
	return array ? -2 : -1;
}

static long long name_index(const char *name)
{
	for (long long k = 0; k < SMIS_SOURCES; k++)
		if (name == current->names[k])
			return k;
	return name ? -2 : -1;
}

static bool rec_add_active_child(obs_source_t *parent, obs_source_t *child)
{
	record(OP_ADD, source_index(parent), source_index(child), 0);
	return true;
}

static void rec_remove_active_child(obs_source_t *parent, obs_source_t *child)
{
	record(OP_REMOVE, source_index(parent), source_index(child), 0);
}

static void rec_pair_save(obs_hotkey_pair_id id, obs_data_array_t **p_data0, obs_data_array_t **p_data1)
{
	record(OP_SAVE, (long long)id, array_index(*p_data0), array_index(*p_data1));
	if (current->script->saved & 1)
		*p_data0 = (obs_data_array_t *)(void *)&current->arrays[0];
	if (current->script->saved & 2)
		*p_data1 = (obs_data_array_t *)(void *)&current->arrays[1];
}

static void rec_pair_unregister(obs_hotkey_pair_id id)
{
	record(OP_UNREGISTER, (long long)id, 0, 0);
}

static const char *rec_get_name(const obs_source_t *source)
{
	long long k = source_index(source);
	record(OP_NAME, k, 0, 0);
	return k >= 0 ? current->names[k] : NULL;
}

static void rec_pair_load(obs_hotkey_pair_id id, obs_data_array_t *data0, obs_data_array_t *data1)
{
	record(OP_LOAD, (long long)id, array_index(data0), array_index(data1));
}

static void rec_array_release(obs_data_array_t *array)
{
	record(OP_RELEASE, array_index(array), 0, 0);
}

/* init_hotkeys(): registers a new pair for the item. */
static void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	record(OP_INIT, scene_index(scene), item == &current->item ? 0 : -1, name_index(name));
	item->toggle_visibility = current->next_pair++;
	record(OP_PAIR, (long long)item->toggle_visibility, 0, 0);
}

#define obs_source_add_active_child rec_add_active_child
#define obs_source_remove_active_child rec_remove_active_child
#define obs_hotkey_pair_save rec_pair_save
#define obs_hotkey_pair_unregister rec_pair_unregister
#define obs_source_get_name rec_get_name
#define obs_hotkey_pair_load rec_pair_load
#define obs_data_array_release rec_array_release

/* The adapter; its own static wrappers are renamed so the originals keep
 * their names. */
#define move_active_child fields_move_active_child
#define obs_sceneitem_move_hotkeys fields_sceneitem_move_hotkeys
#include "libobs/obs-scenes-move-item-state-fields.c.h"
#undef move_active_child
#undef obs_sceneitem_move_hotkeys

/* The originals. */
#include "libobs/obs-scenes-move-item-state.c.h"

void oracle_scene_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
void oracle_scene_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	move_active_child(from, to, item);
}

void oracle_sceneitem_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item);
void oracle_sceneitem_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item)
{
	obs_sceneitem_move_hotkeys(parent, item);
}

/* Planted mutants of the originals, each one change. */
enum mutant {
	M_NO_SCENE_CHECK,
	M_NO_ACTIVE_CHECK,
	M_REMOVE_FIRST,
	M_SWAPPED_SCENES,
	M_NO_REMOVE,
	M_ADD_WITHOUT_TO_CHECK,
	M_NO_UNREGISTER,
	M_LOAD_OLD_PAIR,
	M_LOAD_SWAPPED,
	M_RELEASE_ONE,
	M_INIT_BEFORE_SAVE,
	M_NAME_OF_PARENT,
	M_COUNT,
};

static SMIS_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	if (MUT(M_SWAPPED_SCENES)) {
		obs_scene_t *t = from;
		from = to;
		to = t;
	}
	if (!MUT(M_NO_SCENE_CHECK) && !obs_scene_item_order_moves_scene(from, to))
		return;

	if (!MUT(M_NO_ACTIVE_CHECK) && !obs_scene_item_order_item_active(os_atomic_load_long(&item->active_refs)))
		return;

	if (MUT(M_REMOVE_FIRST) && from)
		obs_source_remove_active_child(from->source, item->source);
	if ((to || MUT(M_ADD_WITHOUT_TO_CHECK)) && to)
		obs_source_add_active_child(to->source, item->source);
	else if (MUT(M_ADD_WITHOUT_TO_CHECK) && from)
		obs_source_add_active_child(from->source, item->source);
	if (!MUT(M_REMOVE_FIRST) && !MUT(M_NO_REMOVE) && from)
		obs_source_remove_active_child(from->source, item->source);
}

static void mutant_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item)
{
	obs_data_array_t *data0 = NULL;
	obs_data_array_t *data1 = NULL;
	obs_hotkey_pair_id old = item->toggle_visibility;
	obs_source_t *named = MUT(M_NAME_OF_PARENT) ? parent->source : item->source;

	if (MUT(M_INIT_BEFORE_SAVE))
		init_hotkeys(parent, item, obs_source_get_name(named));
	obs_hotkey_pair_save(old, &data0, &data1);
	if (!MUT(M_NO_UNREGISTER))
		obs_hotkey_pair_unregister(old);

	if (!MUT(M_INIT_BEFORE_SAVE))
		init_hotkeys(parent, item, obs_source_get_name(named));
	if (MUT(M_LOAD_SWAPPED))
		obs_hotkey_pair_load(item->toggle_visibility, data1, data0);
	else
		obs_hotkey_pair_load(MUT(M_LOAD_OLD_PAIR) ? old : item->toggle_visibility, data0, data1);

	obs_data_array_release(data0);
	if (!MUT(M_RELEASE_ONE))
		obs_data_array_release(data1);
}

#undef MUT
#undef obs_source_add_active_child
#undef obs_source_remove_active_child
#undef obs_hotkey_pair_save
#undef obs_hotkey_pair_unregister
#undef obs_source_get_name
#undef obs_hotkey_pair_load
#undef obs_data_array_release

typedef void (*move_fn)(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
typedef void (*hotkeys_fn)(obs_scene_t *parent, obs_sceneitem_t *item);

unsigned oracle_scene_move_item_state_probe(move_fn move, hotkeys_fn hotkeys, const struct smis_script *script);
unsigned oracle_scene_move_item_state_mutants(void);
unsigned oracle_scene_move_item_state_mutant_probe(unsigned index, const struct smis_script *script);

static obs_scene_t *pick_scene(struct smis_world *w, uint8_t index)
{
	return index < SMIS_SCENES ? &w->scenes[index] : NULL;
}

static obs_source_t *pick_source(struct smis_world *w, uint8_t index)
{
	return index < SMIS_SOURCES ? &w->sources[index] : NULL;
}

static void run(struct smis_log *log, move_fn move, hotkeys_fn hotkeys, const struct smis_script *script)
{
	struct smis_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	w->log = log;
	w->script = script;
	w->next_pair = 100;
	for (unsigned k = 0; k < SMIS_SCENES; k++)
		w->scenes[k].source = pick_source(w, script->scene_source[k]);
	for (unsigned k = 0; k < SMIS_SOURCES; k++)
		snprintf(w->names[k], sizeof(w->names[k]), "s%u", k);
	w->item.source = pick_source(w, script->item_source);
	w->item.active_refs = script->active_refs;
	w->item.toggle_visibility = script->pair;
	w->item.parent = pick_scene(w, script->from);
	current = w;
	if (script->entry == 0)
		move(pick_scene(w, script->from), pick_scene(w, script->to), &w->item);
	else
		hotkeys(pick_scene(w, script->from), &w->item);
	log->final_pair = (long long)w->item.toggle_visibility;
	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct smis_log *x, const struct smis_log *y)
{
	if (x->count != y->count || x->final_pair != y->final_pair)
		return false;
	unsigned count = x->count < SMIS_LOG_MAX ? x->count : SMIS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct smis_entry *a = &x->entries[i];
		const struct smis_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(move_fn move, hotkeys_fn hotkeys, const struct smis_script *script)
{
	struct smis_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();

	run(&logs[0], oracle_scene_move_active_child, oracle_sceneitem_move_hotkeys, script);
	run(&logs[1], move, hotkeys, script);

	unsigned result = 0;
	if (logs[0].count > SMIS_LOG_MAX || logs[1].count > SMIS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The originals against the Rust exports. */
unsigned oracle_scene_move_item_state_probe(move_fn move, hotkeys_fn hotkeys, const struct smis_script *script)
{
	return compare(move, hotkeys, script);
}

unsigned oracle_scene_move_item_state_mutants(void)
{
	return M_COUNT;
}

/* The originals against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_move_item_state_mutant_probe(unsigned index, const struct smis_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(mutant_move_active_child, mutant_move_hotkeys, script);
	current_mutant = -1;
	return result;
}
