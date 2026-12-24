#pragma once

/* The fixture host of the log_system_info() oracles (#7698): the original
 * libobs/obs-nix-system-log.c.h compiled with its file reads, system calls,
 * environment and log replaced by the ones here, so that every #if branch of
 * it runs on Linux:
 *
 * - nix_system_log_posix.c: the Linux branch, and the fixture itself;
 * - nix_system_log_freebsd_posix.c and nix_system_log_openbsd_posix.c: the
 *   same file with that system's macro instead of __linux__.
 *
 * Each wrapper includes this header, sets its system's macros and includes
 * the original. The line rules are the original C (nix_system_info.c,
 * nix_log_rules.c); dstr, strlist_split() and the config file reader are the
 * ones the test binary links, which have parity tests of their own. */

#define obs_nix_system_info_is_name oracle_obs_nix_system_info_is_name
#define obs_nix_system_info_is_physical_id oracle_obs_nix_system_info_is_physical_id
#define obs_nix_system_info_is_speed oracle_obs_nix_system_info_is_speed
#define obs_nix_system_info_value oracle_obs_nix_system_info_value
#define obs_nix_system_info_physical_id oracle_obs_nix_system_info_physical_id
#define obs_nix_system_info_prints oracle_obs_nix_system_info_prints
#define obs_nix_system_info_is_dmesg_cpu oracle_obs_nix_system_info_is_dmesg_cpu
#define obs_nix_system_info_dmesg_speed oracle_obs_nix_system_info_dmesg_speed
#define obs_nix_system_info_total_mb oracle_obs_nix_system_info_total_mb
#define obs_nix_system_info_free_mb oracle_obs_nix_system_info_free_mb
#define obs_nix_system_info_physmem_mb oracle_obs_nix_system_info_physmem_mb
#define obs_nix_system_info_os_release_field oracle_obs_nix_system_info_os_release_field
#define obs_nix_system_info_os_release_value oracle_obs_nix_system_info_os_release_value
#define obs_nix_system_info_version_fallback oracle_obs_nix_system_info_version_fallback
#define obs_nix_system_info_extension_name oracle_obs_nix_system_info_extension_name
#define obs_nix_system_info_desktop_form oracle_obs_nix_system_info_desktop_form

#include "libobs/build/libobs-ported-nix-system-log.pch.h"

/* A file: bytes is NULL when it cannot be opened. */
struct oracle_nsl_file {
	const char *bytes;
	size_t size;
};

/* What the host answers; rust/obs-c-oracle/src/nix_system_log.rs mirrors it. */
struct oracle_nsl_fixture {
	/* /proc/cpuinfo, or /var/run/dmesg.boot */
	struct oracle_nsl_file processor;
	struct oracle_nsl_file os_release;
	/* The text of /.flatpak-info, or NULL when it cannot be opened */
	const char *flatpak;
	const char *model;
	const char *current_desktop;
	const char *session_desktop;
	const char *session_type;
	/* NULL: uname() fails */
	const char *sysname;
	const char *release;
	uint64_t total;
	uint64_t available;
	uint64_t buffer;
	int64_t physmem;
	uint32_t unit;
	int physical;
	int logical;
	bool has_memory;
	bool flatpak_exists;
	bool x11;
	/* Each logged line; obs_nix_x11_log_info() is level 0. */
	void (*line)(void *param, int level, const char *format, const char *text);
	void *param;
};

/* Sets this thread's fixture; it must outlive every call that logs. */
void oracle_nsl_use(const struct oracle_nsl_fixture *fixture);

void oracle_nsl_log_linux(void);
void oracle_nsl_log_freebsd(void);
void oracle_nsl_log_openbsd(void);

__attribute__((__format__(__printf__, 2, 3))) void oracle_nsl_blog(int level, const char *format, ...);

FILE *oracle_nsl_fopen(const char *path);
int oracle_nsl_access(const char *path);
char *oracle_nsl_getenv(const char *name);
int oracle_nsl_uname(struct utsname *info);
int oracle_nsl_sysinfo(struct sysinfo *info);
int oracle_nsl_sysctl(int name, void *old, size_t *size);
int oracle_nsl_config_open(config_t **config, const char *path);
int oracle_nsl_cores(bool physical);
enum obs_nix_platform_type oracle_nsl_platform(void);
void oracle_nsl_x11_log_info(void);

/* sysctl() names, with OpenBSD's values. */
#define CTL_HW 6
#define HW_MODEL 2
#define HW_PHYSMEM64 19

/* Function-like, so that `struct sysinfo` keeps its name. */
#define blog oracle_nsl_blog
#define fopen(path, mode) oracle_nsl_fopen(path)
#define access(path, mode) oracle_nsl_access(path)
#define getenv(name) oracle_nsl_getenv(name)
#define uname(info) oracle_nsl_uname(info)
#define sysinfo(info) oracle_nsl_sysinfo(info)
#define sysctl(mib, count, old, size, new_value, new_size) \
	oracle_nsl_sysctl((mib)[0] == CTL_HW ? (mib)[1] : -1, old, size)
#define config_open(config, path, mode) oracle_nsl_config_open(config, path)
#define os_get_physical_cores() oracle_nsl_cores(true)
#define os_get_logical_cores() oracle_nsl_cores(false)
#define obs_get_nix_platform() oracle_nsl_platform()
#define obs_nix_x11_log_info() oracle_nsl_x11_log_info()
