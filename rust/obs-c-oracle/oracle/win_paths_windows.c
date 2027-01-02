/* Compare the real host lookup and force each possible hit without changing
 * the working directory or installing files beside the test executable. */
#include "libobs/util/platform.h"

#if defined(_MSC_VER)
static __declspec(thread) unsigned hit, probes;
#else
static _Thread_local unsigned hit, probes;
#endif

static bool oracle_win_paths_exists(const char *path)
{
	return hit ? ++probes == hit : os_file_exists(path);
}

/* check_path is inline in obs-internal.h. Keep its actual dstr operations. */
#define os_file_exists oracle_win_paths_exists
#include "libobs/build/libobs-ported-windows-paths.pch.h"
#undef os_file_exists

#define get_module_extension oracle_win_paths_extension
#define find_libobs_data_file oracle_win_paths_find
#include "libobs/obs-windows-paths.c.h"

char *oracle_win_paths_probe(const char *file, unsigned nth, unsigned *count);
char *oracle_win_paths_probe(const char *file, unsigned nth, unsigned *count)
{
	hit = nth;
	probes = 0;
	char *result = oracle_win_paths_find(file);
	hit = 0;
	*count = probes;
	return result;
}
