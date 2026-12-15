#include "frontend/build/frontend-utility-config-dir-private-host-windows.pch.h"

/* The configuration root lives in the user's AppData, whose ACL already
 * keeps other users out. A portable install keeps the ACL of the folder the
 * user put it in, as before. */
enum config_dir_privacy config_dir_make_private(const char *path)
{
	(void)path;
	return CONFIG_DIR_HOST_ACL;
}
