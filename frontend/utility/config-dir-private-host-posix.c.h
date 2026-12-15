#include "frontend/build/frontend-utility-config-dir-private-host-posix.pch.h"

enum config_dir_privacy config_dir_make_private(const char *path)
{
	(void)path;
	return CONFIG_DIR_ALREADY_PRIVATE;
}
