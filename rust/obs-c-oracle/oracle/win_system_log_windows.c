/* Run the original Windows startup log over fixture data. The rules come
 * from win_system_info.c so the reference never calls their Rust shims. */
#define obs_windows_system_info_version oracle_obs_windows_system_info_version
#define obs_windows_system_info_mb oracle_obs_windows_system_info_mb
#define obs_windows_system_info_gaming_logged oracle_obs_windows_system_info_gaming_logged
#define obs_windows_system_info_game_mode_retry oracle_obs_windows_system_info_game_mode_retry
#define obs_windows_system_info_gaming_found oracle_obs_windows_system_info_gaming_found
#define obs_windows_system_info_gaming_value_line oracle_obs_windows_system_info_gaming_value_line
#define obs_windows_system_info_gaming_fallback oracle_obs_windows_system_info_gaming_fallback
#define obs_windows_system_info_gaming_fallback_line oracle_obs_windows_system_info_gaming_fallback_line
#include "libobs/build/libobs-ported-windows-system-log.pch.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

struct oracle_wsl_fixture {
	int32_t major, minor, build, revision;
	int32_t physical, logical;
	uint64_t total, available;
	bool emulated, arm64, b64;
	int32_t status[6];
	uint32_t values[6];
};

struct oracle_wsl_host {
	const struct oracle_wsl_fixture *fixture;
	char trace[4096];
};

#if defined(_MSC_VER)
static __declspec(thread) struct oracle_wsl_host host;
#else
static _Thread_local struct oracle_wsl_host host;
#endif

void oracle_wsl_run(const struct oracle_wsl_fixture *fixture);
void oracle_wsl_reset(void);
const char *oracle_wsl_trace(void);
#if defined(__GNUC__) || defined(__clang__)
__attribute__((__format__(__printf__, 2, 3)))
#endif
void oracle_wsl_blog(int level, const char *format, ...);

void oracle_wsl_reset(void)
{
	host.trace[0] = '\0';
}

const char *oracle_wsl_trace(void)
{
	return host.trace;
}

void oracle_wsl_blog(int level, const char *format, ...)
{
	char text[512];
	va_list args;
	va_start(args, format);
	int n = vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	if (n < 0 || (size_t)n >= sizeof(text))
		abort();

	size_t used = strlen(host.trace);
	size_t room = sizeof(host.trace) - used;
	n = snprintf(host.trace + used, room, "%d|%s|%s\n", level, format, text);
	if (n < 0 || (size_t)n >= room)
		abort();
}

static void oracle_wsl_version(struct win_version_info *ver)
{
	ver->major = host.fixture->major;
	ver->minor = host.fixture->minor;
	ver->build = host.fixture->build;
	ver->revis = host.fixture->revision;
}

static void oracle_wsl_memory(MEMORYSTATUSEX *ms)
{
	ms->ullTotalPhys = host.fixture->total;
	ms->ullAvailPhys = host.fixture->available;
}

static void oracle_wsl_reg_dword(const wchar_t *name, struct reg_dword *out)
{
	static const wchar_t *const names[] = {
		L"AppCaptureEnabled",        L"AllowGameDVR",        L"GameDVR_Enabled",
		L"HistoricalCaptureEnabled", L"AutoGameModeEnabled", L"AllowAutoGameMode",
	};
	for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); i++) {
		if (wcscmp(name, names[i]) == 0) {
			out->status = host.fixture->status[i];
			out->size = sizeof(DWORD);
			out->return_value = host.fixture->values[i];
			return;
		}
	}
	abort();
}

#define blog oracle_wsl_blog
#define get_win_ver oracle_wsl_version
#define get_win_release_id() "fixture"
#define os_get_physical_cores() host.fixture->physical
#define os_get_logical_cores() host.fixture->logical
#define GlobalMemoryStatusEx oracle_wsl_memory
#define os_get_emulation_status() host.fixture->emulated
#define is_arm64_windows() host.fixture->arm64
#define is_64_bit_windows() host.fixture->b64
#define get_reg_dword(key, subkey, name, out) oracle_wsl_reg_dword(name, out)
#define obs_windows_log_processor_info() oracle_wsl_blog(0, "processor")
#define obs_windows_log_admin_status() oracle_wsl_blog(0, "admin")
#define obs_windows_log_security_products() oracle_wsl_blog(0, "security")
#define obs_windows_log_conflicting_software() oracle_wsl_blog(0, "conflicts")
#define log_system_info oracle_wsl_log_system_info
#include "libobs/obs-windows-system-log.c.h"

void oracle_wsl_run(const struct oracle_wsl_fixture *fixture)
{
	oracle_wsl_reset();
	host.fixture = fixture;
	oracle_wsl_log_system_info();
	host.fixture = NULL;
}
