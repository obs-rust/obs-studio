/* Original obs_video_tick_sources() (#7179) over one real struct
 * obs_core_data fixture. Under cargo test the unmodified
 * libobs/obs-video-tick-sources.c.h is compiled against the fixture's real
 * sources_to_tick darray, real source chain through context.hh_uuid.next and
 * real pthread mutexes. Every external call is a recording double:
 * frame timing, tick-callback dispatch, source removed/get_ref/release/
 * video_tick, the profiler hooks and the darray clear/push. The trace keeps
 * the phase each obs_source_removed() call saw (sources lock held or not),
 * the order of all calls and the exact float bits, so the safe Rust pass and
 * the C body can be compared over the same script. Excluded: concurrent
 * mutation, NULL snapshot rows, and invalid fixtures, outside the original's
 * contract. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "video_tick_sources_fields.inc"

#define VTS_SOURCES 16u
#define VTS_TRACE_MAX 512u

enum vts_code {
	VTS_TIMING = 1,
	VTS_LOCK_DRAW,
	VTS_CALLBACKS,
	VTS_UNLOCK_DRAW,
	VTS_CLEAR,
	VTS_LOCK_SOURCES,
	VTS_REMOVED,
	VTS_GET_REF,
	VTS_PUSH,
	VTS_UNLOCK_SOURCES,
	VTS_PROFILER_START,
	VTS_VIDEO_TICK,
	VTS_PROFILER_END,
	VTS_RELEASE,
};

struct vts_event {
	uint32_t code;
	uint32_t a;
	uint32_t b;
	uint64_t x;
	uint64_t y;
	uint64_t z;
};

struct vts_node {
	struct obs_source source;
	int32_t refs;
};

struct vts_fixture {
	struct obs_core_data data;
	struct vts_node nodes[VTS_SOURCES];
	uint32_t removed_snapshot;
	uint32_t removed_tick;
	uint32_t get_ref_null;
	int32_t remove_on_tick;
	uint32_t remove_target;
	int32_t shrink_on_tick;
	uint32_t shrink_to;
	bool profiler_on;
	bool remove_fired;
	bool shrink_fired;
	bool bad;
	bool overflow;
	uint32_t seconds_bits;
	uint64_t profiler_next;
	uint32_t draw_depth;
	uint32_t sources_depth;
	struct vts_event trace[VTS_TRACE_MAX];
	size_t trace_len;
};

struct vts_fixture *oracle_vts_new(void);
void oracle_vts_free(struct vts_fixture *fixture);
void oracle_vts_set_chain(struct vts_fixture *fixture, const uint32_t *ids, size_t count);
void oracle_vts_set_snapshot(struct vts_fixture *fixture, const uint32_t *ids, size_t count);
void oracle_vts_set_removed(struct vts_fixture *fixture, uint32_t snapshot, uint32_t tick);
void oracle_vts_set_get_ref_null(struct vts_fixture *fixture, uint32_t mask);
void oracle_vts_set_remove_on_tick(struct vts_fixture *fixture, int32_t source, uint32_t target);
void oracle_vts_set_shrink_on_tick(struct vts_fixture *fixture, int32_t source, uint32_t to);
void oracle_vts_set_profiler(struct vts_fixture *fixture, bool on);
void oracle_vts_set_seconds_bits(struct vts_fixture *fixture, uint32_t bits);
uint64_t oracle_vts_run(struct vts_fixture *fixture, uint64_t cur_time, uint64_t last_time, uint64_t interval_ns);
size_t oracle_vts_trace_count(struct vts_fixture *fixture);
bool oracle_vts_trace_at(struct vts_fixture *fixture, size_t index, uint32_t *code, uint32_t *a, uint32_t *b,
			 uint64_t *x, uint64_t *y, uint64_t *z);
bool oracle_vts_overflow(struct vts_fixture *fixture);
bool oracle_vts_bad(struct vts_fixture *fixture);
size_t oracle_vts_snapshot_count(struct vts_fixture *fixture);
int32_t oracle_vts_snapshot_at(struct vts_fixture *fixture, size_t index);
int32_t oracle_vts_refs(struct vts_fixture *fixture, uint32_t id);
uint32_t oracle_vts_removed_tick(struct vts_fixture *fixture);
uint32_t oracle_vts_draw_depth(struct vts_fixture *fixture);
uint32_t oracle_vts_sources_depth(struct vts_fixture *fixture);

static _Thread_local struct vts_fixture *vts_active;

static struct vts_event *vts_event(uint32_t code)
{
	struct vts_fixture *f = vts_active;
	struct vts_event *event;

	if (!f)
		return NULL;
	if (f->trace_len >= VTS_TRACE_MAX) {
		f->overflow = true;
		return NULL;
	}
	event = &f->trace[f->trace_len++];
	memset(event, 0, sizeof(*event));
	event->code = code;
	return event;
}

static uint32_t vts_id(const struct obs_source *source)
{
	struct vts_fixture *f = vts_active;
	size_t i;

	if (!f || !source)
		return UINT32_MAX;
	for (i = 0; i < VTS_SOURCES; i++) {
		if (&f->nodes[i].source == source)
			return (uint32_t)i;
	}
	f->bad = true;
	return UINT32_MAX;
}

static float vts_float(uint32_t bits)
{
	float value;

	memcpy(&value, &bits, sizeof(value));
	return value;
}

static uint32_t vts_bits(float value)
{
	uint32_t bits;

	memcpy(&bits, &value, sizeof(bits));
	return bits;
}

static bool vts_removed_mask(uint32_t id)
{
	struct vts_fixture *f = vts_active;

	if (!f || id >= VTS_SOURCES) {
		if (f)
			f->bad = true;
		return true;
	}
	if (f->sources_depth != 0)
		return (f->removed_snapshot & (UINT32_C(1) << id)) != 0;
	if (f->draw_depth != 0)
		f->bad = true;
	return (f->removed_tick & (UINT32_C(1) << id)) != 0;
}

static struct obs_video_frame_tick vts_frame_timing_tick(uint64_t cur_time, uint64_t last_time, uint64_t interval_ns);
static struct obs_video_frame_tick vts_frame_timing_tick(uint64_t cur_time, uint64_t last_time, uint64_t interval_ns)
{
	struct vts_fixture *f = vts_active;
	struct vts_event *event = vts_event(VTS_TIMING);
	struct obs_video_frame_tick tick;

	if (event) {
		event->x = cur_time;
		event->y = last_time;
		event->z = interval_ns;
	}
	tick.seconds = f ? vts_float(f->seconds_bits) : 0.0f;
	return tick;
}
static void vts_callbacks(struct obs_core_data *data, float seconds);
static void vts_callbacks(struct obs_core_data *data, float seconds)
{
	struct vts_fixture *f = vts_active;
	struct vts_event *event = vts_event(VTS_CALLBACKS);

	(void)data;
	if (event) {
		event->a = vts_bits(seconds);
		event->x = 0;
	}
	if (f && f->draw_depth == 0)
		f->bad = true;
}

static bool vts_removed(const struct obs_source *source);
static bool vts_removed(const struct obs_source *source)
{
	const uint32_t id = vts_id(source);
	const bool removed = vts_removed_mask(id);
	struct vts_event *event = vts_event(VTS_REMOVED);

	if (event) {
		event->a = id;
		event->b = removed ? 1u : 0u;
	}
	return removed;
}

static struct obs_source *vts_get_ref(struct obs_source *source);
static struct obs_source *vts_get_ref(struct obs_source *source)
{
	struct vts_fixture *f = vts_active;
	const uint32_t id = vts_id(source);
	struct obs_source *result = source;
	struct vts_event *event;

	if (!f || id >= VTS_SOURCES) {
		if (f)
			f->bad = true;
		return NULL;
	}
	if ((f->get_ref_null & (UINT32_C(1) << id)) != 0) {
		result = NULL;
	} else {
		f->nodes[id].refs++;
	}
	event = vts_event(VTS_GET_REF);
	if (event) {
		event->a = id;
		event->b = result ? 1u : 0u;
	}
	return result;
}

static void vts_release(struct obs_source *source);
static void vts_release(struct obs_source *source)
{
	struct vts_fixture *f = vts_active;
	const uint32_t id = vts_id(source);
	struct vts_event *event = vts_event(VTS_RELEASE);

	if (!f || id >= VTS_SOURCES) {
		if (f)
			f->bad = true;
		return;
	}
	if (f->nodes[id].refs <= 0)
		f->bad = true;
	else
		f->nodes[id].refs--;
	if (event)
		event->a = id;
}

static void vts_video_tick(struct obs_source *source, float seconds);
static void vts_video_tick(struct obs_source *source, float seconds)
{
	struct vts_fixture *f = vts_active;
	const uint32_t id = vts_id(source);
	struct vts_event *event = vts_event(VTS_VIDEO_TICK);

	if (event) {
		event->a = id;
		event->b = vts_bits(seconds);
	}
	if (!f || id >= VTS_SOURCES) {
		if (f)
			f->bad = true;
		return;
	}
	if (!f->remove_fired && f->remove_on_tick == (int32_t)id) {
		f->remove_fired = true;
		if (f->remove_target < VTS_SOURCES) {
			const uint32_t bit = UINT32_C(1) << f->remove_target;
			f->removed_tick |= bit;
			f->removed_snapshot |= bit;
		} else {
			f->bad = true;
		}
	}
	if (!f->shrink_fired && f->shrink_on_tick == (int32_t)id) {
		f->shrink_fired = true;
		if (f->shrink_to <= f->data.sources_to_tick.num)
			f->data.sources_to_tick.num = f->shrink_to;
		else
			f->bad = true;
	}
}

static uint64_t vts_profiler_start(void);
static uint64_t vts_profiler_start(void)
{
	struct vts_fixture *f = vts_active;
	uint64_t start = 0;

	if (f && f->profiler_on)
		start = f->profiler_next++;
	{
		struct vts_event *event = vts_event(VTS_PROFILER_START);
		if (event)
			event->x = start;
	}
	return start;
}

static void vts_profiler_end(obs_source_t *source, uint64_t start);
static void vts_profiler_end(obs_source_t *source, uint64_t start)
{
	const uint32_t id = vts_id(source);
	struct vts_event *event = vts_event(VTS_PROFILER_END);

	if (event) {
		event->a = id;
		event->x = start;
	}
}

static void vts_clear(struct darray *da);
static void vts_clear(struct darray *da)
{
	vts_event(VTS_CLEAR);
	darray_clear(da);
}

static void vts_push(struct darray *da, obs_source_t *const *item);
static void vts_push(struct darray *da, obs_source_t *const *item)
{
	const uint32_t id = vts_id(*item);
	struct vts_event *event = vts_event(VTS_PUSH);

	if (event)
		event->a = id;
	darray_push_back(sizeof(*item), da, item);
}

static int vts_lock(pthread_mutex_t *mutex);
static int vts_lock(pthread_mutex_t *mutex)
{
	struct vts_fixture *f = vts_active;
	const int result = pthread_mutex_lock(mutex);

	if (!f)
		return result;
	if (mutex == &f->data.draw_callbacks_mutex) {
		f->draw_depth++;
		vts_event(VTS_LOCK_DRAW);
	} else if (mutex == &f->data.sources_mutex) {
		f->sources_depth++;
		vts_event(VTS_LOCK_SOURCES);
	}
	return result;
}

static int vts_unlock(pthread_mutex_t *mutex);
static int vts_unlock(pthread_mutex_t *mutex)
{
	struct vts_fixture *f = vts_active;

	if (f && mutex == &f->data.draw_callbacks_mutex) {
		if (f->draw_depth == 0)
			f->bad = true;
		else
			f->draw_depth--;
		vts_event(VTS_UNLOCK_DRAW);
	} else if (f && mutex == &f->data.sources_mutex) {
		if (f->sources_depth == 0)
			f->bad = true;
		else
			f->sources_depth--;
		vts_event(VTS_UNLOCK_SOURCES);
	}
	return pthread_mutex_unlock(mutex);
}

#define obs_video_frame_timing_tick vts_frame_timing_tick
#define obs_video_tick_callbacks_call vts_callbacks
#define obs_source_removed vts_removed
#define obs_source_get_ref vts_get_ref
#define obs_source_release vts_release
#define obs_source_video_tick vts_video_tick
#define source_profiler_source_tick_start vts_profiler_start
#define source_profiler_source_tick_end vts_profiler_end
#undef da_clear
#undef da_push_back
#define da_clear(value) vts_clear(&(value).da)
#define da_push_back(value, item) vts_push(&(value).da, item)
#define pthread_mutex_lock vts_lock
#define pthread_mutex_unlock vts_unlock

uint64_t oracle_vts_tick_sources_c(struct obs_core_data *data, uint64_t cur_time, uint64_t last_time,
				   uint64_t interval_ns);
#define obs_video_tick_sources oracle_vts_tick_sources_c
#include "libobs/obs-video-tick-sources.c.h"
#undef obs_video_tick_sources

struct vts_fixture *oracle_vts_new(void)
{
	struct vts_fixture *f = calloc(1, sizeof(*f));

	if (!f)
		return NULL;
	pthread_mutex_init(&f->data.draw_callbacks_mutex, NULL);
	pthread_mutex_init(&f->data.sources_mutex, NULL);
	darray_init(&f->data.sources_to_tick.da);
	f->seconds_bits = 0x3fc00000u;
	f->profiler_next = 100;
	f->remove_on_tick = -1;
	f->shrink_on_tick = -1;
	return f;
}

void oracle_vts_free(struct vts_fixture *fixture)
{
	if (!fixture)
		return;
	da_free(fixture->data.sources_to_tick);
	pthread_mutex_destroy(&fixture->data.draw_callbacks_mutex);
	pthread_mutex_destroy(&fixture->data.sources_mutex);
	free(fixture);
}

void oracle_vts_set_chain(struct vts_fixture *fixture, const uint32_t *ids, size_t count)
{
	size_t i;

	fixture->data.sources = NULL;
	for (i = 0; i < VTS_SOURCES; i++)
		fixture->nodes[i].source.context.hh_uuid.next = NULL;
	if (count > VTS_SOURCES) {
		fixture->bad = true;
		count = VTS_SOURCES;
	}
	for (i = 0; i < count; i++) {
		if (ids[i] >= VTS_SOURCES) {
			fixture->bad = true;
			continue;
		}
		if (i == 0)
			fixture->data.sources = &fixture->nodes[ids[i]].source;
		else
			fixture->nodes[ids[i - 1]].source.context.hh_uuid.next = &fixture->nodes[ids[i]].source;
	}
}

void oracle_vts_set_snapshot(struct vts_fixture *fixture, const uint32_t *ids, size_t count)
{
	size_t i;

	darray_clear(&fixture->data.sources_to_tick.da);
	if (count > VTS_SOURCES)
		count = VTS_SOURCES;
	for (i = 0; i < count; i++) {
		obs_source_t *source = ids[i] < VTS_SOURCES ? &fixture->nodes[ids[i]].source : NULL;
		darray_push_back(sizeof(source), &fixture->data.sources_to_tick.da, &source);
	}
}

void oracle_vts_set_removed(struct vts_fixture *fixture, uint32_t snapshot, uint32_t tick)
{
	fixture->removed_snapshot = snapshot;
	fixture->removed_tick = tick;
}

void oracle_vts_set_get_ref_null(struct vts_fixture *fixture, uint32_t mask)
{
	fixture->get_ref_null = mask;
}

void oracle_vts_set_remove_on_tick(struct vts_fixture *fixture, int32_t source, uint32_t target)
{
	fixture->remove_on_tick = source;
	fixture->remove_target = target;
}

void oracle_vts_set_shrink_on_tick(struct vts_fixture *fixture, int32_t source, uint32_t to)
{
	fixture->shrink_on_tick = source;
	fixture->shrink_to = to;
}

void oracle_vts_set_profiler(struct vts_fixture *fixture, bool on)
{
	fixture->profiler_on = on;
}

void oracle_vts_set_seconds_bits(struct vts_fixture *fixture, uint32_t bits)
{
	fixture->seconds_bits = bits;
}

uint64_t oracle_vts_run(struct vts_fixture *fixture, uint64_t cur_time, uint64_t last_time, uint64_t interval_ns)
{
	size_t i;

	vts_active = fixture;
	fixture->trace_len = 0;
	fixture->overflow = false;
	fixture->bad = false;
	fixture->remove_fired = false;
	fixture->shrink_fired = false;
	fixture->profiler_next = 100;
	fixture->draw_depth = 0;
	fixture->sources_depth = 0;
	for (i = 0; i < VTS_SOURCES; i++)
		fixture->nodes[i].refs = 0;
	return oracle_vts_tick_sources_c(&fixture->data, cur_time, last_time, interval_ns);
}

size_t oracle_vts_trace_count(struct vts_fixture *fixture)
{
	return fixture->trace_len;
}

bool oracle_vts_trace_at(struct vts_fixture *fixture, size_t index, uint32_t *code, uint32_t *a, uint32_t *b,
			 uint64_t *x, uint64_t *y, uint64_t *z)
{
	const struct vts_event *event;

	if (index >= fixture->trace_len)
		return false;
	event = &fixture->trace[index];
	*code = event->code;
	*a = event->a;
	*b = event->b;
	*x = event->x;
	*y = event->y;
	*z = event->z;
	return true;
}

bool oracle_vts_overflow(struct vts_fixture *fixture)
{
	return fixture->overflow;
}

bool oracle_vts_bad(struct vts_fixture *fixture)
{
	return fixture->bad;
}

size_t oracle_vts_snapshot_count(struct vts_fixture *fixture)
{
	return fixture->data.sources_to_tick.num;
}

int32_t oracle_vts_snapshot_at(struct vts_fixture *fixture, size_t index)
{
	struct darray *da = obs_video_tick_sources_array(&fixture->data);
	obs_source_t **array = (obs_source_t **)da->array;
	size_t i;

	if (index >= da->num)
		return -1;
	for (i = 0; i < VTS_SOURCES; i++) {
		if (&fixture->nodes[i].source == array[index])
			return (int32_t)i;
	}
	fixture->bad = true;
	return -1;
}

int32_t oracle_vts_refs(struct vts_fixture *fixture, uint32_t id)
{
	if (id >= VTS_SOURCES)
		return -1;
	return fixture->nodes[id].refs;
}

uint32_t oracle_vts_removed_tick(struct vts_fixture *fixture)
{
	return fixture->removed_tick;
}

uint32_t oracle_vts_draw_depth(struct vts_fixture *fixture)
{
	return fixture->draw_depth;
}

uint32_t oracle_vts_sources_depth(struct vts_fixture *fixture)
{
	return fixture->sources_depth;
}
