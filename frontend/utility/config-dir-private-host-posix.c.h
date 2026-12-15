#include "frontend/build/frontend-utility-config-dir-private-host-posix.pch.h"

#define CONFIG_DIR_GROUP_OTHER ((mode_t)(S_IRWXG | S_IRWXO))

/* Through one descriptor, so the directory that is checked is the one that
 * changes. Opening it follows a symbolic link, as every later open of a file
 * below it does, and O_DIRECTORY refuses anything but a directory. */
enum config_dir_privacy config_dir_make_private(const char *path)
{
	if (!path) {
		errno = EINVAL;
		return CONFIG_DIR_ERROR;
	}

	int fd = open(path, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
	if (fd < 0) {
		return CONFIG_DIR_ERROR;
	}

	enum config_dir_privacy result;
	struct stat st;
	if (fstat(fd, &st) != 0) {
		result = CONFIG_DIR_ERROR;
	} else if (st.st_uid != geteuid()) {
		result = CONFIG_DIR_NOT_OWNED;
	} else if (!(st.st_mode & CONFIG_DIR_GROUP_OTHER)) {
		result = CONFIG_DIR_ALREADY_PRIVATE;
	} else if (fchmod(fd, (st.st_mode & 07777) & ~CONFIG_DIR_GROUP_OTHER) != 0) {
		result = CONFIG_DIR_ERROR;
	} else {
		result = CONFIG_DIR_MADE_PRIVATE;
	}

	int saved = errno;
	close(fd);
	errno = saved;
	return result;
}

#undef CONFIG_DIR_GROUP_OTHER
