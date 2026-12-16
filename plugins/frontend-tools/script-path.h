#pragma once

/* Whether a script path a scene collection names is on another machine
 * (#6488). Loading a collection runs every script it names, and a network
 * path needs no file on this computer: \\server\share\x.lua, //server/x.lua,
 * or the long forms \\?\UNC\server\... and the device namespace \\.\...
 * A drive-letter long path (\\?\C:\...) is local. Header-only C, so a plain
 * test can include it. */

#include <stdbool.h>
#include <stddef.h>

static inline bool script_path_is_network(const char *path)
{
	(void)path;
	return false; /* RED: every path loads, as before. */
}
