/* Original whole query and real adapters over a thread-local recording core. */
#include "libobs/build/libobs.pch.h"
#include <assert.h>
#include <stddef.h>

static _Thread_local struct obs_core state_core;
static _Thread_local bool state_success, state_held;
static _Thread_local int state_expected;
static _Thread_local uint32_t state_flags;
static _Thread_local uint32_t *state_output;
static _Thread_local size_t state_counts[3];

static struct obs_core *state_read_core(void)
{
	assert(state_held);
	state_counts[2]++;
	return &state_core;
}

static bool state_lock(void)
{
	assert(!state_held && state_counts[0] == 0 && state_counts[2] == 0);
	if (state_output)
		assert(*state_output == 0);
	state_counts[0]++;
	state_held = state_success;
	state_core.hotkeys.background.state = (enum obs_hotkeys_background_state)state_expected;
	state_core.hotkeys.background.flags = state_flags;
	return state_success;
}

static void state_unlock(void)
{
	assert(state_held && state_counts[0] == 1 && state_counts[1] == 0);
	assert(state_counts[2] == (state_output ? 2u : 1u));
	if (state_output)
		assert(*state_output == state_flags);
	state_core.hotkeys.background.state = OBS_HOTKEYS_BACKGROUND_NATIVE;
	state_core.hotkeys.background.flags = 0;
	state_held = false;
	state_counts[1]++;
}

enum obs_hotkeys_background_state oracle_obs_hotkeys_get_background_state(uint32_t *flags);

#define obs state_read_core()
#define obs_hotkey_seam_lock state_lock
#define obs_hotkey_seam_unlock state_unlock
#define obs_hotkeys_get_background_state oracle_obs_hotkeys_get_background_state
#include "libobs/obs-hotkey-background-state.c.h"
#undef obs_hotkeys_get_background_state
#include "hotkey_background_state_fields.inc"
#undef obs_hotkey_seam_unlock
#undef obs_hotkey_seam_lock
#undef obs

void oracle_hotkey_background_state_prepare(bool success, int state, uint32_t flags, uint32_t *output);
void oracle_hotkey_background_state_prepare(bool success, int state, uint32_t flags, uint32_t *output)
{
	assert(!state_held);
	state_success = success;
	state_expected = state;
	state_flags = flags;
	state_output = output;
	state_counts[0] = state_counts[1] = state_counts[2] = 0;
}

void oracle_hotkey_background_state_counts(size_t *out);
void oracle_hotkey_background_state_counts(size_t *out)
{
	assert(!state_held);
	for (size_t i = 0; i < 3; i++)
		out[i] = state_counts[i];
}

void oracle_hotkey_background_state_layout(size_t *out);
void oracle_hotkey_background_state_layout(size_t *out)
{
	out[0] = sizeof(enum obs_hotkeys_background_state);
	out[1] = _Alignof(enum obs_hotkeys_background_state);
	out[2] = sizeof(state_core.hotkeys.background.flags);
	out[3] = _Alignof(uint32_t);
	out[4] = OBS_HOTKEYS_BACKGROUND_NATIVE;
	out[5] = OBS_HOTKEYS_BACKGROUND_STARTING;
	out[6] = OBS_HOTKEYS_BACKGROUND_UNAVAILABLE;
	out[7] = OBS_HOTKEYS_BACKGROUND_IDLE;
	out[8] = OBS_HOTKEYS_BACKGROUND_WAITING;
	out[9] = OBS_HOTKEYS_BACKGROUND_ACTIVE;
	out[10] = OBS_HOTKEYS_BACKGROUND_DECLINED;
	out[11] = OBS_HOTKEYS_BACKGROUND_CLOSED;
	out[12] = OBS_HOTKEYS_BACKGROUND_FAILED;
}
