/* Keeps the frontend's configuration roots private to their user (#6526).
 *
 * A configuration root holds the stream keys and WHIP bearer tokens
 * (basic/profiles/<name>/service.json), the services' OAuth tokens
 * (basic.ini) and the obs-websocket password
 * (plugin_config/obs-websocket/config.json). os_mkdir() creates directories
 * 0755 on POSIX hosts, so under the usual umask 022 any local user who can
 * enter the home directory could read all of them. Removing group and other
 * access from the root protects everything below it, whatever modes its
 * files were written with.
 *
 * Qt-free, so a C test builds the host file on its own. One host file per
 * OS: config-dir-private-host-posix.c.h and config-dir-private-host-windows.c.h. */

#pragma once

#ifdef __cplusplus
extern "C" {
#endif

enum config_dir_privacy {
	/* The directory had no group or other access: nothing changed. */
	CONFIG_DIR_ALREADY_PRIVATE,
	/* Group and other access were removed; the owner's bits and the
	 * setuid, setgid and sticky bits are kept. */
	CONFIG_DIR_MADE_PRIVATE,
	/* The directory belongs to another user: left alone. */
	CONFIG_DIR_NOT_OWNED,
	/* The host's access control decides (Windows: the user's AppData ACL):
	 * nothing changed. */
	CONFIG_DIR_HOST_ACL,
	/* path is NULL, missing or not a directory, or a call failed; errno
	 * says why. */
	CONFIG_DIR_ERROR,
};

/* Removes group and other access from the directory path when the current
 * user owns it. path must name a directory that already exists. */
enum config_dir_privacy config_dir_make_private(const char *path);

#ifdef __cplusplus
}
#endif
