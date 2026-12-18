/* Original obs_video_tick_callbacks_call() (#7162) and its scripted callback
 * fixture on one real struct obs_core_data. Under cargo test the unmodified
 * libobs/obs-video-tick-callbacks.c.h is compiled reading the fixture's real
 * tick_callbacks darray and calling scripted C callbacks. Each scripted
 * callback records (function, parameter, seconds bits) and may remove or add
 * rows during the pass, mirroring obs_remove_tick_callback() and
 * obs_add_tick_callback() without taking the recursive draw lock that the
 * real caller holds. The safe Rust dispatch runs over the same fixture and
 * its trace and final rows are compared with the original C body.
 *
 * Callback parameters below VTC_SCRIPT_MAX are small script ids: the action
 * configured for that id runs on the callback's invocation (every time, or
 * once at a chosen call number). Larger parameter values are opaque identity
 * only. The fixture has no mutex because dispatch never locks; the test is
 * single-threaded per fixture. Excluded: NULL tick callbacks, concurrent
 * mutation, and invalid fixtures, outside the original's contract. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "video_tick_callbacks_fields.inc"

void oracle_obs_video_tick_callbacks_call(struct obs_core_data *data, float seconds);
#define obs_video_tick_callbacks_call oracle_obs_video_tick_callbacks_call
#include "libobs/obs-video-tick-callbacks.c.h"
#undef obs_video_tick_callbacks_call

#define VTC_FUNCTIONS 4u
#define VTC_SCRIPT_MAX 64u
#define VTC_ACTION_MAX 8u
#define VTC_TRACE_MAX 256u

typedef void (*vtc_tick_fn)(void *, float);

vtc_tick_fn oracle_vtd_fn(unsigned code);
void *oracle_vtd_new(void);
void oracle_vtd_free(void *fixture);
void oracle_vtd_select(void *fixture);
void oracle_vtd_row_add(void *fixture, unsigned code, size_t param);
void oracle_vtd_insert_raw(void *fixture, size_t index, void (*tick)(void *, float), size_t param);
void oracle_vtd_erase_at(void *fixture, size_t index);
size_t oracle_vtd_row_count(void *fixture);
bool oracle_vtd_row_at(void *fixture, size_t index, unsigned *code, size_t *param);
void oracle_vtd_script_reset(void);
bool oracle_vtd_script_remove(size_t id, unsigned code, size_t param);
bool oracle_vtd_script_add(size_t id, unsigned code, size_t param);
bool oracle_vtd_script_fire_at(size_t id, size_t call);
void oracle_vtd_trace_reset(void);
bool oracle_vtd_trace_overflow(void);
size_t oracle_vtd_trace_count(void);
bool oracle_vtd_trace_at(size_t index, unsigned *code, size_t *param, uint32_t *seconds);
void oracle_vtd_dispatch_c(void *fixture, float seconds);

struct vtc_pair {
	unsigned code;
	size_t param;
};

struct vtc_action {
	size_t fire_at;
	size_t remove_count;
	struct vtc_pair removes[VTC_ACTION_MAX];
	size_t add_count;
	struct vtc_pair adds[VTC_ACTION_MAX];
};

struct vtc_event {
	unsigned code;
	size_t param;
	uint32_t seconds;
};

struct vtc_fixture {
	struct obs_core_data data;
	size_t calls[VTC_SCRIPT_MAX];
};

static _Thread_local struct vtc_fixture *vtc_active;
static _Thread_local struct vtc_action vtc_script[VTC_SCRIPT_MAX];
static _Thread_local struct vtc_event vtc_trace[VTC_TRACE_MAX];
static _Thread_local size_t vtc_trace_len;
static _Thread_local bool vtc_overflow;

static void vtc_tick_1(void *param, float seconds);
static void vtc_tick_2(void *param, float seconds);
static void vtc_tick_3(void *param, float seconds);
static void vtc_tick_4(void *param, float seconds);

static vtc_tick_fn vtc_function(unsigned code)
{
	switch (code) {
	case 1u:
		return vtc_tick_1;
	case 2u:
		return vtc_tick_2;
	case 3u:
		return vtc_tick_3;
	case 4u:
		return vtc_tick_4;
	default:
		return NULL;
	}
}

static unsigned vtc_code(vtc_tick_fn tick)
{
	for (unsigned code = 1u; code <= VTC_FUNCTIONS; code++) {
		if (vtc_function(code) == tick)
			return code;
	}
	return 0u;
}

static struct tick_callback vtc_row(unsigned code, size_t param)
{
	struct tick_callback row;

	row.tick = vtc_function(code);
	row.param = (void *)(uintptr_t)param;
	return row;
}

static void vtc_insert_row(struct obs_core_data *data, size_t index, unsigned code, size_t param)
{
	struct tick_callback row = vtc_row(code, param);

	if (!row.tick)
		return;
	da_insert(data->tick_callbacks, index, &row);
}

static void vtc_erase_row(struct obs_core_data *data, unsigned code, size_t param)
{
	struct tick_callback row = vtc_row(code, param);

	if (!row.tick)
		return;
	da_erase_item(data->tick_callbacks, &row);
}

static void vtc_invoke(unsigned code, void *param, float seconds)
{
	uint32_t bits;

	memcpy(&bits, &seconds, sizeof(bits));
	if (vtc_trace_len < VTC_TRACE_MAX) {
		struct vtc_event *event = &vtc_trace[vtc_trace_len++];

		event->code = code;
		event->param = (size_t)(uintptr_t)param;
		event->seconds = bits;
	} else {
		vtc_overflow = true;
	}

	const size_t id = (size_t)(uintptr_t)param;
	if (!vtc_active || id >= VTC_SCRIPT_MAX)
		return;
	struct vtc_fixture *fixture = vtc_active;
	struct vtc_action *action = &vtc_script[id];
	fixture->calls[id]++;
	if (action->fire_at != 0 && fixture->calls[id] != action->fire_at)
		return;
	for (size_t i = 0; i < action->remove_count; i++)
		vtc_erase_row(&fixture->data, action->removes[i].code, action->removes[i].param);
	for (size_t i = 0; i < action->add_count; i++)
		vtc_insert_row(&fixture->data, 0, action->adds[i].code, action->adds[i].param);
}

static void vtc_tick_1(void *param, float seconds)
{
	vtc_invoke(1u, param, seconds);
}

static void vtc_tick_2(void *param, float seconds)
{
	vtc_invoke(2u, param, seconds);
}

static void vtc_tick_3(void *param, float seconds)
{
	vtc_invoke(3u, param, seconds);
}

static void vtc_tick_4(void *param, float seconds)
{
	vtc_invoke(4u, param, seconds);
}

vtc_tick_fn oracle_vtd_fn(unsigned code)
{
	return vtc_function(code);
}

void *oracle_vtd_new(void)
{
	struct vtc_fixture *fixture = calloc(1, sizeof(*fixture));

	return fixture ? &fixture->data : NULL;
}

void oracle_vtd_free(void *fixture)
{
	struct vtc_fixture *owned = fixture;

	if (!owned)
		return;
	da_free(owned->data.tick_callbacks);
	if (vtc_active == owned)
		vtc_active = NULL;
	free(owned);
}

void oracle_vtd_select(void *fixture)
{
	vtc_active = fixture;
}

void oracle_vtd_row_add(void *fixture, unsigned code, size_t param)
{
	struct obs_core_data *data = fixture;

	if (!data)
		return;
	vtc_insert_row(data, 0, code, param);
}

void oracle_vtd_insert_raw(void *fixture, size_t index, void (*tick)(void *, float), size_t param)
{
	struct obs_core_data *data = fixture;
	struct tick_callback row = {tick, (void *)(uintptr_t)param};

	if (!data)
		return;
	da_insert(data->tick_callbacks, index, &row);
}

void oracle_vtd_erase_at(void *fixture, size_t index)
{
	struct obs_core_data *data = fixture;

	if (data && index < data->tick_callbacks.num)
		da_erase(data->tick_callbacks, index);
}

size_t oracle_vtd_row_count(void *fixture)
{
	struct obs_core_data *data = fixture;

	return data ? data->tick_callbacks.num : 0;
}

bool oracle_vtd_row_at(void *fixture, size_t index, unsigned *code, size_t *param)
{
	struct obs_core_data *data = fixture;
	const struct tick_callback *row;

	if (!data || index >= data->tick_callbacks.num)
		return false;
	row = &data->tick_callbacks.array[index];
	if (code)
		*code = vtc_code(row->tick);
	if (param)
		*param = (size_t)(uintptr_t)row->param;
	return true;
}

void oracle_vtd_script_reset(void)
{
	memset(vtc_script, 0, sizeof(vtc_script));
}

bool oracle_vtd_script_remove(size_t id, unsigned code, size_t param)
{
	struct vtc_action *action;

	if (id >= VTC_SCRIPT_MAX || !vtc_function(code))
		return false;
	action = &vtc_script[id];
	if (action->remove_count >= VTC_ACTION_MAX)
		return false;
	action->removes[action->remove_count].code = code;
	action->removes[action->remove_count].param = param;
	action->remove_count++;
	return true;
}

bool oracle_vtd_script_add(size_t id, unsigned code, size_t param)
{
	struct vtc_action *action;

	if (id >= VTC_SCRIPT_MAX || !vtc_function(code))
		return false;
	action = &vtc_script[id];
	if (action->add_count >= VTC_ACTION_MAX)
		return false;
	action->adds[action->add_count].code = code;
	action->adds[action->add_count].param = param;
	action->add_count++;
	return true;
}

bool oracle_vtd_script_fire_at(size_t id, size_t call)
{
	if (id >= VTC_SCRIPT_MAX)
		return false;
	vtc_script[id].fire_at = call;
	return true;
}

void oracle_vtd_trace_reset(void)
{
	vtc_trace_len = 0;
	vtc_overflow = false;
}

bool oracle_vtd_trace_overflow(void)
{
	return vtc_overflow;
}

size_t oracle_vtd_trace_count(void)
{
	return vtc_trace_len;
}

bool oracle_vtd_trace_at(size_t index, unsigned *code, size_t *param, uint32_t *seconds)
{
	const struct vtc_event *event;

	if (index >= vtc_trace_len)
		return false;
	event = &vtc_trace[index];
	if (code)
		*code = event->code;
	if (param)
		*param = event->param;
	if (seconds)
		*seconds = event->seconds;
	return true;
}

void oracle_vtd_dispatch_c(void *fixture, float seconds)
{
	struct obs_core_data *data = fixture;

	vtc_active = fixture;
	oracle_obs_video_tick_callbacks_call(data, seconds);
}
