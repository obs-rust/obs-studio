#include "libobs/build/libobs.pch.h"

/* Same C-owned lock as the original unity-local helpers, via its existing seam. */
extern bool obs_hotkey_seam_lock(void);
extern void obs_hotkey_seam_unlock(void);

enum obs_hotkeys_background_state obs_hotkeys_get_background_state(uint32_t *flags)
{
	if (flags)
		*flags = 0;
	if (!obs_hotkey_seam_lock())
		return OBS_HOTKEYS_BACKGROUND_NATIVE;

	enum obs_hotkeys_background_state state = obs->hotkeys.background.state;
	if (flags)
		*flags = obs->hotkeys.background.flags;
	obs_hotkey_seam_unlock();
	return state;
}
