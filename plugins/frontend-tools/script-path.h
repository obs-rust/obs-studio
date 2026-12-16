#pragma once

/* Whether a script path a scene collection names is on another machine
 * (#6488). Loading a collection runs every script it names, and a network
 * path needs no file on this computer: \\server\share\x.lua, //server/x.lua,
 * or the long forms \\?\UNC\server\... and the device namespace \\.\...
 * A drive-letter long path (\\?\C:\...) is local. Header-only C, so a plain
 * test can include it. */

#include <stdbool.h>
#include <stddef.h>

static inline bool script_path_separator(char c)
{
	return c == '/' || c == '\\';
}

static inline bool script_path_is_network(const char *path)
{
	if (!path || !script_path_separator(path[0]) || !script_path_separator(path[1])) {
		return false;
	}
	/* \\?\ and \\.\ prefixes: only a drive-letter path after \\?\ is
	 * local; \\?\UNC\, volume GUIDs and the device namespace are not. */
	if ((path[2] == '?' || path[2] == '.') && script_path_separator(path[3])) {
		const char *rest = path + 4;
		bool drive = ((rest[0] >= 'A' && rest[0] <= 'Z') || (rest[0] >= 'a' && rest[0] <= 'z')) &&
			     rest[1] == ':';
		return !(path[2] == '?' && drive);
	}
	return true;
}
