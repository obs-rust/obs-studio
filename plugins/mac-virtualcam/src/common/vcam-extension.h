#pragma once

/* OBS Virtual Camera on macOS (obs-rust/obs-studio#8465): whether the running
 * app contains the camera extension it would ask macOS to activate. Plain C so
 * the cmocka test runs without a Mac. */

#include <stdbool.h>
#include <stdio.h>
#include <sys/stat.h>

/* macOS looks for a system extension under the app by its bundle identifier,
 * which is also the name of its folder. */
static inline bool vcam_extension_bundled(const char *app_path, const char *extension_id)
{
	char plist[4096];
	struct stat info;

	if (!app_path || !extension_id || !*extension_id) {
		return false;
	}
	int length = snprintf(plist, sizeof(plist),
			      "%s/Contents/Library/SystemExtensions/%s.systemextension/Contents/Info.plist", app_path,
			      extension_id);
	return length > 0 && (size_t)length < sizeof(plist) && stat(plist, &info) == 0;
}
