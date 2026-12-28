/* Test-only oracle: the original libobs/obs-nix-system-log.c.h as Linux
 * compiles it, over the fixture host of nix_system_log_host.h, which this
 * file defines. */
#if defined(__linux__)

#ifndef _GNU_SOURCE
#define _GNU_SOURCE /* memfd_create() */
#endif
#include "nix_system_log_host.h"

#define log_system_info oracle_nsl_log_linux
#include "libobs/obs-nix-system-log.c.h"
#undef log_system_info

#undef obs_nix_x11_log_info

#include <sys/mman.h>

static _Thread_local const struct oracle_nsl_fixture *nsl;

void oracle_nsl_use(const struct oracle_nsl_fixture *fixture)
{
	nsl = fixture;
}

void oracle_nsl_blog(int level, const char *format, ...)
{
	char text[4096];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	nsl->line(nsl->param, level, format, text);
}

/* A stream over an in-memory copy of the fixture's file, NUL bytes included. */
FILE *oracle_nsl_fopen(const char *path)
{
	const struct oracle_nsl_file *file;
	if (strcmp(path, "/proc/cpuinfo") == 0 || strcmp(path, "/var/run/dmesg.boot") == 0)
		file = &nsl->processor;
	else if (strcmp(path, "/etc/os-release") == 0)
		file = &nsl->os_release;
	else
		abort();
	if (!file->bytes)
		return NULL;

	int fd = memfd_create("oracle_nsl", MFD_CLOEXEC);
	if (fd < 0 || write(fd, file->bytes, file->size) != (ssize_t)file->size || lseek(fd, 0, SEEK_SET) != 0)
		abort();
	return fdopen(fd, "r");
}

int oracle_nsl_access(const char *path)
{
	if (strcmp(path, "/.flatpak-info") != 0)
		abort();
	return nsl->flatpak_exists ? 0 : -1;
}

char *oracle_nsl_getenv(const char *name)
{
	const char *value;
	if (strcmp(name, "XDG_CURRENT_DESKTOP") == 0)
		value = nsl->current_desktop;
	else if (strcmp(name, "XDG_SESSION_DESKTOP") == 0)
		value = nsl->session_desktop;
	else if (strcmp(name, "XDG_SESSION_TYPE") == 0)
		value = nsl->session_type;
	else
		abort();
	return (char *)(uintptr_t)value;
}

int oracle_nsl_uname(struct utsname *info)
{
	if (!nsl->sysname || !nsl->release)
		return -1;
	snprintf(info->sysname, sizeof(info->sysname), "%s", nsl->sysname);
	snprintf(info->release, sizeof(info->release), "%s", nsl->release);
	return 0;
}

int oracle_nsl_sysinfo(struct sysinfo *info)
{
	if (!nsl->has_memory)
		return -1;
	memset(info, 0, sizeof(*info));
	info->totalram = nsl->total;
	info->freeram = nsl->available;
	info->bufferram = nsl->buffer;
	info->mem_unit = nsl->unit;
	return 0;
}

int oracle_nsl_sysctl(int name, void *old, size_t *size)
{
	if (name == HW_PHYSMEM64) {
		if (!nsl->has_memory)
			return -1;
		if (*size != sizeof(nsl->physmem))
			abort();
		memcpy(old, &nsl->physmem, sizeof(nsl->physmem));
		return 0;
	}
	/* The C ignores a failure of HW_MODEL and then reads an uninitialized
	 * size, so no fixture asks for one. */
	if (name != HW_MODEL || !nsl->model)
		abort();
	if (old)
		memcpy(old, nsl->model, *size);
	else
		*size = strlen(nsl->model) + 1;
	return 0;
}

int oracle_nsl_config_open(config_t **config, const char *path)
{
	if (strcmp(path, "/.flatpak-info") != 0)
		abort();
	if (!nsl->flatpak)
		return CONFIG_FILENOTFOUND;
	return config_open_string(config, nsl->flatpak);
}

int oracle_nsl_cores(bool physical)
{
	return physical ? nsl->physical : nsl->logical;
}

enum obs_nix_platform_type oracle_nsl_platform(void)
{
	return nsl->x11 ? OBS_NIX_PLATFORM_X11_EGL : OBS_NIX_PLATFORM_WAYLAND;
}

void oracle_nsl_x11_log_info(void)
{
	nsl->line(nsl->param, 0, "", "");
}

/* obs-nix-x11.c.h's, which the Rust log_system_info() calls inside libobs. No
 * test calls it; the test binary only has to link. */
void obs_nix_x11_log_info(void)
{
	abort();
}

#else
typedef int oracle_nsl_linux_only;
#endif
