/* Load the real declarations before mapping the reference's existing seams to
 * the unchanged characterization's unity-local recorder. */
#include "libobs/build/libobs.pch.h"
#define obs_hotkey_seam_lock lock
#define obs_hotkey_seam_unlock unlock
#include "test/cmocka/test_hotkey_background_state.c"
#undef obs_hotkey_seam_unlock
#undef obs_hotkey_seam_lock
