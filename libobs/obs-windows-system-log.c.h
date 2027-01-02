/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs-ported-windows-system-log.pch.h"

static uint32_t win_ver = 0;
static uint32_t win_build = 0;

static void log_processor_cores(void)
{
	blog(LOG_INFO, "Physical Cores: %d, Logical Cores: %d", os_get_physical_cores(), os_get_logical_cores());
}

static void log_emulation_status(void)
{
	if (os_get_emulation_status()) {
		blog(LOG_WARNING, "Windows ARM64: Running with x64 emulation");
	}
}

static void log_available_memory(void)
{
	MEMORYSTATUSEX ms;
	ms.dwLength = sizeof(ms);

	GlobalMemoryStatusEx(&ms);

#ifdef _WIN64
	const char *note = "";
#else
	const char *note = " (NOTE: 32bit programs cannot use more than 3gb)";
#endif

	blog(LOG_INFO, "Physical Memory: %luMB Total, %luMB Free%s", (DWORD)obs_windows_system_info_mb(ms.ullTotalPhys),
	     (DWORD)obs_windows_system_info_mb(ms.ullAvailPhys), note);
}

static void log_windows_version(void)
{
	struct win_version_info ver;
	get_win_ver(&ver);

	const char *release_id = get_win_release_id();

	bool b64 = is_64_bit_windows();
	const char *windows_bitness = b64 ? "64" : "32";

	bool arm64 = is_arm64_windows();
	const char *arm64_windows = arm64 ? "ARM " : "";

	blog(LOG_INFO, "Windows Version: %d.%d Build %d (release: %s; revision: %d; %s%s-bit)", ver.major, ver.minor,
	     ver.build, release_id, ver.revis, arm64_windows, windows_bitness);
}

#define WIN10_GAME_BAR_REG_KEY L"Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR"
#define WIN10_GAME_DVR_POLICY_REG_KEY L"SOFTWARE\\Policies\\Microsoft\\Windows\\GameDVR"
#define WIN10_GAME_DVR_REG_KEY L"System\\GameConfigStore"
#define WIN10_GAME_MODE_REG_KEY L"Software\\Microsoft\\GameBar"

static void log_gaming_features(void)
{
	if (!obs_windows_system_info_gaming_logged(win_ver))
		return;

	struct reg_dword game_bar_enabled;
	struct reg_dword game_dvr_allowed;
	struct reg_dword game_dvr_enabled;
	struct reg_dword game_dvr_bg_recording;
	struct reg_dword game_mode_enabled;

	get_reg_dword(HKEY_CURRENT_USER, WIN10_GAME_BAR_REG_KEY, L"AppCaptureEnabled", &game_bar_enabled);
	get_reg_dword(HKEY_CURRENT_USER, WIN10_GAME_DVR_POLICY_REG_KEY, L"AllowGameDVR", &game_dvr_allowed);
	get_reg_dword(HKEY_CURRENT_USER, WIN10_GAME_DVR_REG_KEY, L"GameDVR_Enabled", &game_dvr_enabled);
	get_reg_dword(HKEY_CURRENT_USER, WIN10_GAME_BAR_REG_KEY, L"HistoricalCaptureEnabled", &game_dvr_bg_recording);
	get_reg_dword(HKEY_CURRENT_USER, WIN10_GAME_MODE_REG_KEY, L"AutoGameModeEnabled", &game_mode_enabled);

	if (obs_windows_system_info_game_mode_retry(game_mode_enabled.status)) {
		get_reg_dword(HKEY_CURRENT_USER, WIN10_GAME_MODE_REG_KEY, L"AllowAutoGameMode", &game_mode_enabled);
	}

	blog(LOG_INFO, "Windows 10/11 Gaming Features:");

	/* In OBS_WINDOWS_SYSTEM_INFO_GAME_BAR ... _GAME_MODE order. */
	const struct reg_dword *features[OBS_WINDOWS_SYSTEM_INFO_GAMING_FEATURES] = {
		&game_bar_enabled, &game_dvr_allowed, &game_dvr_enabled, &game_dvr_bg_recording, &game_mode_enabled,
	};

	for (int i = 0; i < OBS_WINDOWS_SYSTEM_INFO_GAMING_FEATURES; i++) {
		const char *label;
		const char *text;

		if (obs_windows_system_info_gaming_found(features[i]->status)) {
			if (obs_windows_system_info_gaming_value_line(i, features[i]->return_value, &label, &text))
				blog(LOG_INFO, "\t%s: %s", label, text);
		} else if (obs_windows_system_info_gaming_fallback(i)) {
			if (obs_windows_system_info_gaming_fallback_line(i, win_build, &label, &text))
				blog(LOG_INFO, "\t%s: %s", label, text);
		}
	}
}

void log_system_info(void);
void log_system_info(void)
{
	struct win_version_info ver;
	get_win_ver(&ver);

	win_ver = obs_windows_system_info_version((uint32_t)ver.major, (uint32_t)ver.minor);
	win_build = (uint32_t)ver.build;

	obs_windows_log_processor_info();
	log_processor_cores();
	log_available_memory();
	log_windows_version();
	log_emulation_status();
	obs_windows_log_admin_status();
	log_gaming_features();
	obs_windows_log_security_products();
	obs_windows_log_conflicting_software();
}

#undef WIN10_GAME_BAR_REG_KEY
#undef WIN10_GAME_DVR_POLICY_REG_KEY
#undef WIN10_GAME_DVR_REG_KEY
#undef WIN10_GAME_MODE_REG_KEY
