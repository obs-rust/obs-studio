/* Preserve all existing assertions; select the private Rust entry and the real
 * adapters over the characterization's recording core and lock. */
#define HOTKEY_BACKGROUND_STATE_EXTERNAL
#define obs_hotkeys_get_background_state obs_hotkeys_get_background_state_rust
#include "test/cmocka/test_hotkey_background_state.c"
#undef obs_hotkeys_get_background_state
#undef HOTKEY_BACKGROUND_STATE_EXTERNAL

bool obs_hotkey_seam_lock(void)
{
	return lock();
}

void obs_hotkey_seam_unlock(void)
{
	unlock();
}

#define obs record_core()
#include "libobs/obs-hotkey-background-state-fields.c.h"
#undef obs
