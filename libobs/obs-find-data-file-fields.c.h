#include "libobs/build/libobs.pch.h"

/* The private adapters of the Rust obs_find_data_file() (obs-find-data-file.c.h,
 * #6207): the host's libobs data directory lookup, the probe of one added
 * data path, the error log and the scratch string's free. The list is
 * obs-data-paths-fields.c.h's, read through its entry adapter; Rust decides
 * what is asked, in which order, and when the search ends. */
extern char *find_libobs_data_file(const char *file);
const char *obs_data_paths_entry(size_t index);

char *obs_find_data_file_libobs(const char *file);
char *obs_find_data_file_libobs(const char *file)
{
	return find_libobs_data_file(file);
}

bool obs_find_data_file_check(const char *file, size_t index, struct dstr *path);
bool obs_find_data_file_check(const char *file, size_t index, struct dstr *path)
{
	return check_path(file, obs_data_paths_entry(index), path);
}

void obs_find_data_file_log_missing(const char *file);
void obs_find_data_file_log_missing(const char *file)
{
	blog(LOG_ERROR, "Failed to find file '%s' in libobs data directory", file);
}

void obs_find_data_file_free(struct dstr *path);
void obs_find_data_file_free(struct dstr *path)
{
	dstr_free(path);
}
