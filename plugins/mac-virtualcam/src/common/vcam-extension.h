#pragma once

/* OBS Virtual Camera on macOS (obs-rust/obs-studio#8465): whether the running
 * app contains the camera extension it would ask macOS to activate. Plain C so
 * the cmocka test runs without a Mac. */

#include <stdbool.h>

static inline bool vcam_extension_bundled(const char *app_path, const char *extension_id)
{
	(void)app_path;
	(void)extension_id;
	return true;
}
