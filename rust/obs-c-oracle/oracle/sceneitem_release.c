/* Tier 3: the unchanged obs_sceneitem_release() and obs_sceneitem_destroy()
 * of libobs/obs-sceneitem-release.c.h (#6029) as
 * oracle_obs_sceneitem_release(), against the Rust export, over real-header
 * scene items. Both run through the production adapter
 * (libobs/obs-sceneitem-release-fields.c.h, compiled here) and the same
 * recording stand-ins for every libobs call the destroy makes, so each call
 * is logged with its argument, in order. Items hold arbitrary byte patterns
 * and stand-in pointers that nothing dereferences; the recorders reset the
 * audio action array as darray_free() does and never free. No intentional
 * differences. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define RELEASE_TLS __declspec(thread)
#else
#define RELEASE_TLS _Thread_local
#endif

enum release_op {
	OP_ENTER_GRAPHICS = 1,
	OP_TEXRENDER_DESTROY,
	OP_LEAVE_GRAPHICS,
	OP_DATA_RELEASE,
	OP_HOTKEY_PAIR_UNREGISTER,
	OP_MUTEX_DESTROY,
	OP_GET_SIGNAL_HANDLER,
	OP_DISCONNECT,
	OP_SOURCE_RELEASE,
	OP_DARRAY_FREE,
	OP_BFREE,
};

#define RELEASE_LOG_MAX 32

struct release_entry {
	unsigned op;
	uintptr_t arg;
	uintptr_t extra;
};

struct release_log {
	const struct obs_scene_item *item;
	unsigned count;
	struct release_entry entries[RELEASE_LOG_MAX];
};

static RELEASE_TLS struct release_log *current_log;
static volatile long frees;

static void renamed_standin(void *param, calldata_t *data)
{
	(void)param;
	(void)data;
}

/* An address inside the logged item becomes its offset with the top bit set,
 * so the original's item and the port's copy log alike. */
static uintptr_t normalize(const void *ptr)
{
	const struct release_log *log = current_log;
	uintptr_t address = (uintptr_t)ptr;
	uintptr_t base = log ? (uintptr_t)log->item : 0;
	if (log && address >= base && address < base + sizeof(struct obs_scene_item))
		return (address - base) | ((uintptr_t)1 << (sizeof(uintptr_t) * 8 - 1));
	return address;
}

static void record(unsigned op, uintptr_t arg, uintptr_t extra)
{
	struct release_log *log = current_log;
	if (!log)
		return;
	if (log->count < RELEASE_LOG_MAX)
		log->entries[log->count] = (struct release_entry){op, arg, extra};
	log->count++;
}

static void rec_enter_graphics(void)
{
	record(OP_ENTER_GRAPHICS, 0, 0);
}

static void rec_leave_graphics(void)
{
	record(OP_LEAVE_GRAPHICS, 0, 0);
}

static void rec_texrender_destroy(gs_texrender_t *texrender)
{
	record(OP_TEXRENDER_DESTROY, normalize(texrender), 0);
}

static void rec_data_release(obs_data_t *data)
{
	record(OP_DATA_RELEASE, normalize(data), 0);
}

static void rec_hotkey_pair_unregister(obs_hotkey_pair_id id)
{
	record(OP_HOTKEY_PAIR_UNREGISTER, (uintptr_t)id, 0);
}

static int rec_mutex_destroy(pthread_mutex_t *mutex)
{
	record(OP_MUTEX_DESTROY, normalize(mutex), 0);
	return 0;
}

/* The handler is a stand-in derived from the source, never dereferenced. */
static signal_handler_t *rec_get_signal_handler(const obs_source_t *source)
{
	record(OP_GET_SIGNAL_HANDLER, normalize(source), 0);
	return source ? (signal_handler_t *)((uintptr_t)source ^ 0x5a50) : NULL;
}

static void rec_disconnect(signal_handler_t *handler, const char *signal, signal_callback_t callback, void *data)
{
	uintptr_t which = callback == renamed_standin ? 1 : 2;
	if (!signal || strcmp(signal, "rename") != 0)
		which |= 4;
	record(OP_DISCONNECT, normalize(handler), which);
	record(OP_DISCONNECT, normalize(data), 0);
}

static void rec_source_release(obs_source_t *source)
{
	record(OP_SOURCE_RELEASE, normalize(source), 0);
}

static void rec_darray_free(struct darray *array)
{
	record(OP_DARRAY_FREE, normalize(array), normalize(array->array));
	array->array = NULL;
	array->num = 0;
	array->capacity = 0;
}

static void rec_bfree(void *ptr)
{
	record(OP_BFREE, normalize(ptr), 0);
	/* Only the unlogged concurrent callers count. */
	if (!current_log)
		os_atomic_inc_long(&frees);
}

#pragma push_macro("pthread_mutex_destroy")
#undef pthread_mutex_destroy
#define obs_sceneitem_hotkey_renamed renamed_standin
#define obs_enter_graphics rec_enter_graphics
#define obs_leave_graphics rec_leave_graphics
#define gs_texrender_destroy rec_texrender_destroy
#define obs_data_release rec_data_release
#define obs_hotkey_pair_unregister rec_hotkey_pair_unregister
#define pthread_mutex_destroy rec_mutex_destroy
#define obs_source_get_signal_handler rec_get_signal_handler
#define signal_handler_disconnect rec_disconnect
#define obs_source_release rec_source_release
#define darray_free rec_darray_free
#define bfree rec_bfree
/* The production adapter the Rust export calls. */
#include "libobs/obs-sceneitem-release-fields.c.h"
#undef obs_sceneitem_hotkey_renamed
/* The original, reaching the rename handler through the adapter as in the C
 * reference. */
#define obs_sceneitem_release oracle_obs_sceneitem_release
void oracle_obs_sceneitem_release(obs_sceneitem_t *item);
#include "libobs/obs-sceneitem-release.c.h"
#undef obs_sceneitem_release
#undef bfree
#undef darray_free
#undef obs_source_release
#undef signal_handler_disconnect
#undef obs_source_get_signal_handler
#undef pthread_mutex_destroy
#undef obs_hotkey_pair_unregister
#undef obs_data_release
#undef gs_texrender_destroy
#undef obs_leave_graphics
#undef obs_enter_graphics
#pragma pop_macro("pthread_mutex_destroy")

typedef void (*release_operation)(obs_sceneitem_t *);

unsigned oracle_sceneitem_release_probe(long initial, unsigned char fill, unsigned fields, release_operation rust);
unsigned oracle_sceneitem_release_null(release_operation rust);
obs_sceneitem_t *oracle_sceneitem_release_new(long initial);
long oracle_sceneitem_release_frees(void);
long oracle_sceneitem_release_count(const obs_sceneitem_t *item);
void oracle_sceneitem_release_free(obs_sceneitem_t *item);
void oracle_sceneitem_release_original(obs_sceneitem_t *item);
bool oracle_sceneitem_release_standin_is_static(unsigned n);

/* Stand-in addresses outside any item: distinct, never dereferenced. They
 * point into static storage, so no heap item can contain one: fixed low
 * addresses (0x10100...) could lie inside a heap item under Wine, where
 * normalize() then rewrote the original's copy only (#6129). */
#define RELEASE_STANDINS 8
static unsigned char standin_storage[RELEASE_STANDINS];

static void *standin(uintptr_t n)
{
	return &standin_storage[n];
}

/* Whether stand-in `n` lies in the oracle's static storage. */
bool oracle_sceneitem_release_standin_is_static(unsigned n)
{
	uintptr_t address = (uintptr_t)standin(n), base = (uintptr_t)standin_storage;
	return n < RELEASE_STANDINS && address >= base && address < base + RELEASE_STANDINS;
}

/* `fields` bits: 0 texrender, 1 show transition, 2 hide transition, 3 source,
 * 4 private settings, 5 audio actions. A clear bit stores NULL. */
static void fill_item(struct obs_scene_item *item, long initial, unsigned char fill, unsigned fields)
{
	memset(item, fill, sizeof(*item));
	item->ref = initial;
	item->item_render = fields & 1 ? standin(1) : NULL;
	item->show_transition = fields & 2 ? standin(2) : NULL;
	item->hide_transition = fields & 4 ? standin(3) : NULL;
	item->source = fields & 8 ? standin(4) : NULL;
	item->private_settings = fields & 16 ? standin(5) : NULL;
	item->audio_actions.array = fields & 32 ? standin(6) : NULL;
	item->toggle_visibility = (obs_hotkey_pair_id)(0x1234u + fields);
	/* An item libobs made has a state or none; none here, so the release
	 * frees nothing of the Rust's (#7704). */
	item->state = NULL;
}

/* Field by field: an entry has padding after `op`, which a compound literal
 * assignment may fill with stack bytes (MSVC does, #6035), so memcmp() over
 * entries compares garbage. */
static bool logs_equal(const struct release_log *a, const struct release_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < RELEASE_LOG_MAX ? a->count : RELEASE_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct release_entry *x = &a->entries[i], *y = &b->entries[i];
		if (x->op != y->op || x->arg != y->arg || x->extra != y->extra)
			return false;
	}
	return true;
}

/* Run the original on one item and the port on a byte copy, logging each.
 * Bit 0: the logs differ; bit 1: the items' bytes differ afterwards; bit 2:
 * the original's count is not `initial - 1`; bit 3: the original destroyed
 * at a count other than 1, or did not at 1; bit 4: a log overflowed; bit 5:
 * allocation failed. */
unsigned oracle_sceneitem_release_probe(long initial, unsigned char fill, unsigned fields, release_operation rust)
{
	struct obs_scene_item *items = malloc(2 * sizeof(*items));
	struct release_log *logs = calloc(2, sizeof(*logs));
	unsigned result = 0;
	if (!items || !logs) {
		result = 32;
		goto done;
	}
	struct obs_scene_item *original = &items[0], *candidate = &items[1];
	fill_item(original, initial, fill, fields);
	memcpy(candidate, original, sizeof(*original));

	logs[0].item = original;
	current_log = &logs[0];
	oracle_obs_sceneitem_release(original);
	logs[1].item = candidate;
	current_log = &logs[1];
	rust(candidate);
	current_log = NULL;

	if (logs[0].count > RELEASE_LOG_MAX || logs[1].count > RELEASE_LOG_MAX)
		result |= 16;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	if (memcmp(original, candidate, sizeof(*original)))
		result |= 2;
	if (original->ref != (long)((unsigned long)initial - 1))
		result |= 4;
	if ((logs[0].count != 0) != (initial == 1))
		result |= 8;
done:
	free(logs);
	free(items);
	return result;
}

/* NULL: bit 0 if the original logs a call, bit 1 if the port does. */
unsigned oracle_sceneitem_release_null(release_operation rust)
{
	struct release_log log = {0};
	current_log = &log;
	oracle_obs_sceneitem_release(NULL);
	unsigned result = log.count ? 1u : 0u;
	log.count = 0;
	rust(NULL);
	result |= log.count ? 2u : 0u;
	current_log = NULL;
	return result;
}

/* A zeroed real-header item for concurrent callers: NULL fields, nothing
 * logged (no current log on those threads); its free only counts. */
obs_sceneitem_t *oracle_sceneitem_release_new(long initial)
{
	struct obs_scene_item *item = calloc(1, sizeof(*item));
	if (item)
		item->ref = initial;
	return item;
}

long oracle_sceneitem_release_frees(void)
{
	return os_atomic_load_long(&frees);
}

long oracle_sceneitem_release_count(const obs_sceneitem_t *item)
{
	return item->ref;
}

void oracle_sceneitem_release_free(obs_sceneitem_t *item)
{
	free(item);
}

void oracle_sceneitem_release_original(obs_sceneitem_t *item)
{
	oracle_obs_sceneitem_release(item);
}
