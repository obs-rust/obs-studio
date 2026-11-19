#include "libobs/build/libobs.pch.h"

extern bool obs_hotkey_seam_lock(void);
extern void obs_hotkey_seam_unlock(void);

bool obs_hotkey_background_state_lock(void);
void obs_hotkey_background_state_unlock(void);
int obs_hotkey_background_state_read_state(void);
uint32_t obs_hotkey_background_state_read_flags(void);

bool obs_hotkey_background_state_lock(void)
{
	return obs_hotkey_seam_lock();
}

void obs_hotkey_background_state_unlock(void)
{
	obs_hotkey_seam_unlock();
}

int obs_hotkey_background_state_read_state(void)
{
	return (int)obs->hotkeys.background.state;
}

uint32_t obs_hotkey_background_state_read_flags(void)
{
	return obs->hotkeys.background.flags;
}
