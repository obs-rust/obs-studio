/* Tier 3: the unchanged scene_audio_render() of
 * libobs/obs-scenes-audio-render.c.h (#7333) as oracle_scene_audio_render(),
 * against the Rust export obs_scene_audio_render_run(). Both run on the same
 * real-layout scene, items and child sources (each item's source and its
 * show and hide transitions, either one may be missing) and through the
 * same recording stand-ins for pthread_mutex_lock() and
 * pthread_mutex_unlock() (the scene's audio mutex), os_atomic_load_bool()
 * (which item's visible; a script can flip it after every read, so the
 * count and order of the reads show), scene_transition_active() (which
 * item's show or hide transition), obs_source_audio_pending(),
 * obs_source_get_audio_timestamp() and obs_source_get_audio_mix() (which
 * child), process_all_audio_actions() and apply_scene_item_volume() (which
 * item, the time, the rate and the buffer; a true volume fills the buffer
 * with the item's mark) and obs_scene_audio_mix_planes() (the planes it
 * was given as output and input tokens, the window, the buffer's mark and
 * the duplicated flag); the export goes through the production adapter
 * (libobs/obs-scenes-audio-render-fields.c.h, compiled here) with its
 * context on the probe's stack. The window decisions
 * (obs_scene_audio_window_*) are the real ones on both sides. Each call is
 * logged in order with the audio lock at it, then the return value and
 * ts_out. Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SAR_TLS __declspec(thread)
#else
#define SAR_TLS _Thread_local
#endif

#define SAR_ITEMS 70
#define SAR_LOG_MAX 4096
#define SAR_NONE 0xffu
#define SAR_TS_COUNT 8
#define SAR_PLANES (MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS)

/* flags[i] of struct sar_script */
#define F_VISIBLE 0x01u
#define F_SHOW_SET 0x02u
#define F_SHOW_ACTIVE 0x04u
#define F_HIDE_SET 0x08u
#define F_HIDE_ACTIVE 0x10u
#define F_VOLUME 0x20u
#define F_PENDING 0x40u
#define F_DUPLICATED 0x80u
/* flags2[i] */
#define F2_SHOW_PENDING 0x01u
#define F2_HIDE_PENDING 0x02u
#define F2_FLICKER 0x04u
#define F2_SHOW_DUPLICATED 0x08u
#define F2_HIDE_DUPLICATED 0x10u

enum sar_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_VISIBLE,
	OP_TRANSITION,
	OP_PENDING,
	OP_TIMESTAMP,
	OP_PROCESS_ALL,
	OP_VOLUME,
	OP_GET_MIX,
	OP_MIX_PLANES,
	OP_RETURN,
};

/* `struct Script` of scene_audio_render_parity.rs. */
struct sar_script {
	/* The scene's list: item indices, SAR_NONE after the last. */
	uint8_t chain[SAR_ITEMS];
	uint8_t flags[SAR_ITEMS];
	uint8_t flags2[SAR_ITEMS];
	/* each item's source, show and hide timestamps, from sar_timestamps */
	uint8_t ts[SAR_ITEMS][3];
	uint32_t mixers;
	uint32_t channels;
	uint32_t sample_rate;
};

struct sar_entry {
	int op;
	long long a;
	long long b;
	long long c;
	long long d;
	long long e;
	long long locked;
};

struct sar_log {
	unsigned count;
	struct sar_entry entries[SAR_LOG_MAX];
};

struct sar_world {
	struct obs_scene scene;
	struct obs_scene_item items[SAR_ITEMS];
	/* each item's source, show and hide transition */
	struct obs_source children[SAR_ITEMS][3];
	const struct sar_script *script;
	struct sar_log *log;
	bool locked;
};

/* One tick is 1024 frames, 21333333 ns at 48 kHz. */
static const uint64_t sar_timestamps[SAR_TS_COUNT] = {
	0,
	1000000000ULL,
	1000000000ULL + 10000000ULL,
	1000000000ULL + 30000000ULL,
	1000000000ULL - 5000000ULL,
	1000000000ULL + 21312500ULL,
	1000000000ULL + 21333334ULL,
	UINT64_MAX - 1000ULL,
};

/* Tokens standing for sample planes: the stand-ins only compare them. */
static char out_tokens[SAR_PLANES];
static char in_tokens[SAR_ITEMS][3][SAR_PLANES];

static SAR_TLS struct sar_world *current;

static void record(int op, long long a, long long b, long long c, long long d, long long e)
{
	struct sar_log *log = current->log;
	if (log->count < SAR_LOG_MAX) {
		struct sar_entry *x = &log->entries[log->count];
		x->op = op;
		x->a = a;
		x->b = b;
		x->c = c;
		x->d = d;
		x->e = e;
		x->locked = current->locked;
	}
	log->count++;
}

static long long item_index(const struct obs_scene_item *item)
{
	for (long long i = 0; i < SAR_ITEMS; i++)
		if (item == &current->items[i])
			return i;
	return item ? -2 : -1;
}

/* item * 3 + role (0 source, 1 show, 2 hide), -1 for NULL. */
static long long child_index(const struct obs_source *source)
{
	if (!source)
		return -1;
	for (long long i = 0; i < SAR_ITEMS; i++)
		for (long long r = 0; r < 3; r++)
			if (source == &current->children[i][r])
				return i * 3 + r;
	return -2;
}

/* 1 for the scene's audio mutex, 2 for any other. */
static long long mutex_id(const pthread_mutex_t *mutex)
{
	return mutex == &current->scene.audio_mutex ? 1 : 2;
}

static int rec_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex_id(mutex), 0, 0, 0, 0);
	if (mutex_id(mutex) == 1)
		current->locked = true;
	return 0;
}

static int rec_unlock(pthread_mutex_t *mutex)
{
	if (mutex_id(mutex) == 1)
		current->locked = false;
	record(OP_UNLOCK, mutex_id(mutex), 0, 0, 0, 0);
	return 0;
}

static bool rec_load_bool(const volatile bool *ptr)
{
	for (long long i = 0; i < SAR_ITEMS; i++) {
		if (ptr == &current->items[i].visible) {
			const bool value = current->items[i].visible;
			record(OP_VISIBLE, i, value, 0, 0, 0);
			if (current->script->flags2[i] & F2_FLICKER)
				current->items[i].visible = !value;
			return value;
		}
	}
	record(OP_VISIBLE, -2, *ptr, 0, 0, 0);
	return *ptr;
}

static bool rec_transition_active(obs_source_t *transition)
{
	const long long index = child_index(transition);
	bool active = false;
	if (index >= 0) {
		const uint8_t flags = current->script->flags[index / 3];
		active = (index % 3 == 1)   ? (flags & F_SHOW_ACTIVE) != 0
			 : (index % 3 == 2) ? (flags & F_HIDE_ACTIVE) != 0
					    : false;
	}
	record(OP_TRANSITION, index, active, 0, 0, 0);
	return active;
}

static bool rec_pending(const obs_source_t *source)
{
	const long long index = child_index(source);
	bool pending = true;
	if (index >= 0)
		pending = source->audio_pending;
	record(OP_PENDING, index, pending, 0, 0, 0);
	return pending;
}

static uint64_t rec_timestamp(const obs_source_t *source)
{
	const long long index = child_index(source);
	uint64_t ts = index >= 0 ? source->audio_ts : 0;
	record(OP_TIMESTAMP, index, (long long)ts, 0, 0, 0);
	return ts;
}

static void rec_get_mix(const obs_source_t *source, struct obs_source_audio_mix *audio)
{
	const long long index = child_index(source);
	record(OP_GET_MIX, index, 0, 0, 0, 0);
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++)
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
			audio->output[mix].data[ch] =
				index >= 0 ? (float *)(void *)&in_tokens[index / 3][index % 3]
									[mix * MAX_AUDIO_CHANNELS + ch]
					   : NULL;
}

static void rec_process_all(struct obs_scene_item *item, size_t sample_rate)
{
	record(OP_PROCESS_ALL, item_index(item), (long long)sample_rate, 0, 0, 0);
}

static bool rec_volume(struct obs_scene_item *item, float *buf, uint64_t ts, size_t sample_rate)
{
	const long long index = item_index(item);
	const bool applies = index >= 0 && (current->script->flags[index] & F_VOLUME) != 0;
	record(OP_VOLUME, index, (long long)ts, (long long)sample_rate, buf != NULL, applies);
	if (applies && buf) {
		for (size_t i = 0; i < AUDIO_OUTPUT_FRAMES; i++)
			buf[i] = (float)(index + 1);
	}
	return applies;
}

static long long out_token(const float *plane)
{
	const char *p = (const char *)(const void *)plane;
	if (p >= out_tokens && p < out_tokens + SAR_PLANES)
		return p - out_tokens;
	return plane ? -2 : -1;
}

static long long in_token(const float *plane)
{
	const char *p = (const char *)(const void *)plane;
	const char *base = &in_tokens[0][0][0];
	if (p >= base && p < base + sizeof(in_tokens))
		return p - base;
	return plane ? -2 : -1;
}

static void rec_mix_planes(float *const *out_planes, const float *const *in_planes, size_t plane_count,
			   const float *buf, size_t pos, size_t count, bool audio_is_duplicated)
{
	unsigned long long hash = 1469598103934665603ULL;
	for (size_t i = 0; i < plane_count && i < SAR_PLANES; i++) {
		hash = (hash ^ (unsigned long long)(out_token(out_planes[i]) + 3)) * 1099511628211ULL;
		hash = (hash ^ (unsigned long long)(in_token(in_planes[i]) + 3)) * 1099511628211ULL;
	}
	/* the buffer's mark: 0 for none, else the item the volume filled it for */
	long long mark = buf ? (long long)buf[0] * 4 + (buf[0] == buf[AUDIO_OUTPUT_FRAMES - 1] ? 1 : 2) : 0;
	record(OP_MIX_PLANES, (long long)plane_count, (long long)pos, (long long)count,
	       mark * 2 + (audio_is_duplicated ? 1 : 0), (long long)hash);
}

/* Keep any command-line pthread renames for the code after this. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock rec_lock
#define pthread_mutex_unlock rec_unlock
#define os_atomic_load_bool rec_load_bool
#define scene_transition_active rec_transition_active
#define obs_source_audio_pending rec_pending
#define obs_source_get_audio_timestamp rec_timestamp
#define obs_source_read_audio_mix rec_get_mix
#define process_all_audio_actions rec_process_all
#define apply_scene_item_volume rec_volume
#define obs_scene_audio_mix_planes rec_mix_planes

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define scene_audio_render fields_scene_audio_render
#include "libobs/obs-scenes-audio-render-fields.c.h"
#undef scene_audio_render

/* The original. */
#include "libobs/obs-scenes-audio-render.c.h"

bool oracle_scene_audio_render(struct obs_scene_audio_render_ctx *ctx, void *data, uint64_t *ts_out,
			       struct obs_source_audio_mix *audio_output, uint32_t mixers, size_t channels,
			       size_t sample_rate);
bool oracle_scene_audio_render(struct obs_scene_audio_render_ctx *ctx, void *data, uint64_t *ts_out,
			       struct obs_source_audio_mix *audio_output, uint32_t mixers, size_t channels,
			       size_t sample_rate)
{
	(void)ctx;
	return scene_audio_render(data, ts_out, audio_output, mixers, channels, sample_rate);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NO_SHOW_TRANSITION,
	M_HIDE_ASKED_WHEN_VISIBLE,
	M_NO_SECOND_VISIBLE_READ,
	M_HEARD_WHEN_PENDING,
	M_SILENT_SKIPS_ACTIONS,
	M_SILENT_RETURNS_TRUE,
	M_NO_VOLUME,
	M_HEARD_WITH_BUF,
	M_TS_WHEN_PENDING,
	M_SMALL_BATCH,
	M_SILENT_KEEPS_LOCK,
	M_DUPLICATED_DROPPED,
	M_BUF_ALWAYS,
	M_FIRST_MIXER_ONLY,
	M_FIRST_TIMESTAMP,
	M_VOLUME_AFTER_PENDING,
	M_HEARD_SKIPPED_IN_PASS_ONE,
	M_COUNT,
};

static SAR_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))
/* The original's lock macros, dropped at its end. */
#define audio_lock(scene) pthread_mutex_lock(&scene->audio_mutex)
#define audio_unlock(scene) pthread_mutex_unlock(&scene->audio_mutex)

static inline struct obs_scene_audio_window_pick_input mutant_pick_collect(const struct obs_scene_item *item)
{
	struct obs_scene_audio_window_pick_input in = {0};

	in.visible = os_atomic_load_bool(&item->visible);
	if (in.visible && !MUT(M_NO_SHOW_TRANSITION))
		in.show_active = scene_transition_active(item->show_transition);
	if (!in.show_active) {
		if (!MUT(M_NO_SECOND_VISIBLE_READ))
			in.visible = os_atomic_load_bool(&item->visible);
		if (!in.visible || MUT(M_HIDE_ASKED_WHEN_VISIBLE))
			in.hide_active = scene_transition_active(item->hide_transition);
	}
	return in;
}

static bool mutant_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output, uint32_t mixers,
			  size_t channels, size_t sample_rate)
{
	enum { SCENE_AUDIO_BATCH_SIZE = 64 };
	const size_t batch_size = MUT(M_SMALL_BATCH) ? 32 : SCENE_AUDIO_BATCH_SIZE;
	uint64_t timestamp = 0;
	bool silent = true;
	float buf[AUDIO_OUTPUT_FRAMES];
	struct obs_source_audio_mix child_audio;
	struct obs_scene *scene = data;
	struct obs_scene_item *item;
	struct obs_scene_item *batch_items[SCENE_AUDIO_BATCH_SIZE];
	struct obs_source *batch_sources[SCENE_AUDIO_BATCH_SIZE];
	struct obs_scene_audio_window_pick_input pick_inputs[SCENE_AUDIO_BATCH_SIZE];
	struct obs_scene_audio_window_count_input count_inputs[SCENE_AUDIO_BATCH_SIZE];
	int children[SCENE_AUDIO_BATCH_SIZE];
	bool counted[SCENE_AUDIO_BATCH_SIZE];
	uint64_t ts_batch[SCENE_AUDIO_BATCH_SIZE];

	audio_lock(scene);

	item = scene->first_item;
	while (item) {
		size_t n = 0;
		while (item && n < batch_size) {
			batch_items[n] = item;
			pick_inputs[n] = mutant_pick_collect(item);
			n++;
			item = item->next;
		}

		obs_scene_audio_window_pick_batch(pick_inputs, children, n);

		for (size_t i = 0; i < n; i++) {
			struct obs_source *source = audio_window_child_source(batch_items[i], children[i]);
			const bool pending = obs_source_audio_pending(source);
			bool visible = false;
			bool hide_active = false;

			if ((!pending || MUT(M_HEARD_WHEN_PENDING)) && !MUT(M_HEARD_SKIPPED_IN_PASS_ONE))
				audio_window_heard(batch_items[i], &visible, &hide_active);
			if (MUT(M_HEARD_SKIPPED_IN_PASS_ONE))
				visible = true;

			batch_sources[i] = source;
			count_inputs[i].pending = pending;
			count_inputs[i].visible = visible;
			count_inputs[i].hide_active = hide_active;
		}

		obs_scene_audio_window_counts_batch(count_inputs, counted, n);

		size_t ts_count = 0;
		for (size_t i = 0; i < n; i++) {
			if (counted[i])
				ts_batch[ts_count++] = obs_source_get_audio_timestamp(batch_sources[i]);
		}
		if (MUT(M_FIRST_TIMESTAMP)) {
			if (ts_count > 0 && timestamp == 0) {
				timestamp = ts_batch[0];
				silent = timestamp == 0;
			}
		} else if (ts_count > 0) {
			timestamp = obs_scene_audio_window_earliest_batch(timestamp, ts_batch, ts_count, &silent);
		}
	}

	if (silent) {
		item = scene->first_item;
		while (item && !MUT(M_SILENT_SKIPS_ACTIONS)) {
			process_all_audio_actions(item, sample_rate);
			item = item->next;
		}

		if (!MUT(M_SILENT_KEEPS_LOCK))
			audio_unlock(scene);
		return MUT(M_SILENT_RETURNS_TRUE);
	}

	item = scene->first_item;
	while (item) {
		size_t n = 0;
		while (item && n < batch_size) {
			batch_items[n] = item;
			pick_inputs[n] = mutant_pick_collect(item);
			n++;
			item = item->next;
		}

		obs_scene_audio_window_pick_batch(pick_inputs, children, n);

		for (size_t i = 0; i < n; i++) {
			struct obs_scene_item *cur = batch_items[i];
			struct obs_source *source = audio_window_child_source(cur, children[i]);
			struct obs_scene_audio_window window;
			uint64_t source_ts = 0;
			bool apply_buf = false;
			bool pending;
			bool visible = false;
			bool hide_active = false;

			if (!MUT(M_NO_VOLUME) && !MUT(M_VOLUME_AFTER_PENDING))
				apply_buf = apply_scene_item_volume(cur, buf, timestamp, sample_rate);

			pending = obs_source_audio_pending(source);
			if (MUT(M_VOLUME_AFTER_PENDING))
				apply_buf = apply_scene_item_volume(cur, buf, timestamp, sample_rate);
			if (!pending || MUT(M_TS_WHEN_PENDING))
				source_ts = obs_source_get_audio_timestamp(source);

			if (!pending && (!apply_buf || MUT(M_HEARD_WITH_BUF)))
				audio_window_heard(cur, &visible, &hide_active);

			window = obs_scene_audio_window_item_mix(pending, source_ts, timestamp, sample_rate, apply_buf,
								 visible, hide_active);
			if (!window.mix)
				continue;

			obs_source_read_audio_mix(source, &child_audio);

			const float *mix_buf = (apply_buf || MUT(M_BUF_ALWAYS)) ? buf : NULL;
			const bool dup = MUT(M_DUPLICATED_DROPPED) ? false : source->audio_is_duplicated;
			float *out_planes[MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS];
			const float *in_planes[MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS];
			size_t plane_count = 0;
			for (size_t mix = 0; mix < (MUT(M_FIRST_MIXER_ONLY) ? 1 : MAX_AUDIO_MIXES); mix++) {
				if ((mixers & (1u << mix)) == 0)
					continue;

				for (size_t ch = 0; ch < channels; ch++) {
					out_planes[plane_count] = audio_output->output[mix].data[ch];
					in_planes[plane_count] = child_audio.output[mix].data[ch];
					plane_count++;
					if (plane_count == MAX_AUDIO_MIXES * MAX_AUDIO_CHANNELS) {
						obs_scene_audio_mix_planes(out_planes, in_planes, plane_count, mix_buf,
									   window.pos, window.count, dup);
						plane_count = 0;
					}
				}
			}
			if (plane_count > 0) {
				obs_scene_audio_mix_planes(out_planes, in_planes, plane_count, mix_buf, window.pos,
							   window.count, dup);
			}
		}
	}

	*ts_out = timestamp;
	audio_unlock(scene);

	return true;
}

static bool mutant_entry(struct obs_scene_audio_render_ctx *ctx, void *data, uint64_t *ts_out,
			 struct obs_source_audio_mix *audio_output, uint32_t mixers, size_t channels,
			 size_t sample_rate)
{
	(void)ctx;
	return mutant_render(data, ts_out, audio_output, mixers, channels, sample_rate);
}

#undef audio_unlock
#undef audio_lock
#undef MUT
#undef obs_scene_audio_mix_planes
#undef apply_scene_item_volume
#undef process_all_audio_actions
#undef obs_source_read_audio_mix
#undef obs_source_get_audio_timestamp
#undef obs_source_audio_pending
#undef scene_transition_active
#undef os_atomic_load_bool
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef bool (*render_fn)(struct obs_scene_audio_render_ctx *ctx, void *data, uint64_t *ts_out,
			  struct obs_source_audio_mix *audio_output, uint32_t mixers, size_t channels,
			  size_t sample_rate);

unsigned oracle_scene_audio_render_probe(render_fn actual, const struct sar_script *script);
unsigned oracle_scene_audio_render_mutants(void);
unsigned oracle_scene_audio_render_mutant_probe(unsigned index, const struct sar_script *script);

/* A ts_out the render must leave alone when it is silent. */
#define TS_UNSET 0x5a5a5a5a5a5a5a5aULL

static void run(struct sar_log *log, render_fn render, const struct sar_script *script)
{
	struct sar_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->log = log;
	w->script = script;

	struct obs_scene_item **next = &w->scene.first_item;
	for (unsigned i = 0; i < SAR_ITEMS && script->chain[i] < SAR_ITEMS; i++) {
		struct obs_scene_item *item = &w->items[script->chain[i]];
		item->parent = &w->scene;
		*next = item;
		next = &item->next;
	}
	*next = NULL;
	for (unsigned i = 0; i < SAR_ITEMS; i++) {
		const uint8_t flags = script->flags[i];
		const uint8_t flags2 = script->flags2[i];
		struct obs_scene_item *item = &w->items[i];
		item->visible = (flags & F_VISIBLE) != 0;
		item->source = &w->children[i][0];
		item->show_transition = (flags & F_SHOW_SET) ? &w->children[i][1] : NULL;
		item->hide_transition = (flags & F_HIDE_SET) ? &w->children[i][2] : NULL;
		w->children[i][0].audio_pending = (flags & F_PENDING) != 0;
		w->children[i][1].audio_pending = (flags2 & F2_SHOW_PENDING) != 0;
		w->children[i][2].audio_pending = (flags2 & F2_HIDE_PENDING) != 0;
		w->children[i][0].audio_is_duplicated = (flags & F_DUPLICATED) != 0;
		w->children[i][1].audio_is_duplicated = (flags2 & F2_SHOW_DUPLICATED) != 0;
		w->children[i][2].audio_is_duplicated = (flags2 & F2_HIDE_DUPLICATED) != 0;
		for (unsigned r = 0; r < 3; r++)
			w->children[i][r].audio_ts = sar_timestamps[script->ts[i][r] % SAR_TS_COUNT];
	}

	struct obs_source_audio_mix output;
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++)
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
			output.output[mix].data[ch] = (float *)(void *)&out_tokens[mix * MAX_AUDIO_CHANNELS + ch];

	/* The hybrid's context storage, on this stack as on the adapter's; the
	 * original ignores it. The adapter's wrapper fills it; here the probe
	 * does, as the wrapper would. */
	struct obs_scene_audio_render_ctx *ctx = calloc(1, sizeof(*ctx));
	if (!ctx)
		abort();
	uint64_t ts_out = TS_UNSET;
	ctx->ts_out = &ts_out;
	ctx->audio_output = &output;
	ctx->mixers = script->mixers;
	ctx->channels = script->channels;
	const bool ret =
		render(ctx, &w->scene, &ts_out, &output, script->mixers, script->channels, script->sample_rate);
	record(OP_RETURN, ret, (long long)ts_out, w->locked, 0, 0);
	free(ctx);

	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sar_log *x, const struct sar_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SAR_LOG_MAX ? x->count : SAR_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sar_entry *a = &x->entries[i];
		const struct sar_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d || a->e != b->e ||
		    a->locked != b->locked)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(render_fn expected, render_fn actual, const struct sar_script *script)
{
	struct sar_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > SAR_LOG_MAX || logs[1].count > SAR_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_audio_render_probe(render_fn actual, const struct sar_script *script)
{
	return compare(oracle_scene_audio_render, actual, script);
}

unsigned oracle_scene_audio_render_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_audio_render_mutant_probe(unsigned index, const struct sar_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_audio_render, mutant_entry, script);
	current_mutant = -1;
	return result;
}
