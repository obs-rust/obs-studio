/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>
    Copyright (C) 2014 by Zachary Lund <admin@computerquip.com>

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

#include "libobs/build/libobs-nix.pch.h"

const char *get_module_extension(void);
const char *get_module_extension(void)
{
	return ".so";
}

static const struct obs_nix_hotkeys_vtable *hotkeys_vtable = NULL;

/*
 *   /usr/local/share/libobs
 *   /usr/share/libobs
 */

char *find_libobs_data_file(const char *file);
char *find_libobs_data_file(const char *file)
{
	struct dstr output;
	dstr_init(&output);

	if (check_path(file, OBS_DATA_PATH "/libobs/", &output))
		return output.array;

	char *relative_data_path = os_get_executable_path_ptr("../" OBS_DATA_PATH "/libobs/");
	if (relative_data_path) {
		bool found = check_path(file, relative_data_path, &output);

		bfree(relative_data_path);

		if (found) {
			return output.array;
		}
	}

	if (OBS_INSTALL_PREFIX[0] != 0) {
		if (check_path(file, OBS_INSTALL_DATA_PATH "/libobs/", &output))
			return output.array;
	}

	dstr_free(&output);
	return NULL;
}

#if defined(__FreeBSD__)
/* The memory of the startup log, for its Rust port (rust/obs-core,
 * nix_system_log): only libsysinfo's own header describes this struct. */
bool obs_nix_memory_info(uint64_t *total, uint64_t *available, uint64_t *buffer, uint32_t *unit);
bool obs_nix_memory_info(uint64_t *total, uint64_t *available, uint64_t *buffer, uint32_t *unit)
{
	struct sysinfo info;
	if (sysinfo(&info) < 0)
		return false;

	*total = (uint64_t)info.totalram;
	*available = (uint64_t)info.freeram;
	*buffer = (uint64_t)info.bufferram;
	*unit = info.mem_unit;
	return true;
}
#endif

/* A headless host has no compositor to supply keyboard events.  Keep the
 * hotkey API usable without opening X11 or dereferencing a null wl_display. */
static bool headless_hotkeys_init(struct obs_core_hotkeys *hotkeys)
{
	UNUSED_PARAMETER(hotkeys);
	return true;
}

static void headless_hotkeys_free(struct obs_core_hotkeys *hotkeys)
{
	UNUSED_PARAMETER(hotkeys);
}

static bool headless_hotkeys_pressed(obs_hotkeys_platform_t *context, obs_key_t key)
{
	UNUSED_PARAMETER(context);
	UNUSED_PARAMETER(key);
	return false;
}

static void headless_hotkeys_key_to_str(obs_key_t key, struct dstr *str)
{
	const char *name = obs_key_to_name(key);
	dstr_copy(str, name ? name : "");
}

static obs_key_t headless_hotkeys_from_virtual(int sym)
{
	UNUSED_PARAMETER(sym);
	return OBS_KEY_NONE;
}

static int headless_hotkeys_to_virtual(obs_key_t key)
{
	UNUSED_PARAMETER(key);
	return 0;
}

static const struct obs_nix_hotkeys_vtable headless_hotkeys_vtable = {
	.init = headless_hotkeys_init,
	.free = headless_hotkeys_free,
	.is_pressed = headless_hotkeys_pressed,
	.key_to_str = headless_hotkeys_key_to_str,
	.key_from_virtual_key = headless_hotkeys_from_virtual,
	.key_to_virtual_key = headless_hotkeys_to_virtual,
};

bool obs_hotkeys_platform_init(struct obs_core_hotkeys *hotkeys)
{
	/* The X11 and Wayland key tables had Volume Up and Down swapped until
	 * #2635. */
	hotkeys->saved_volume_keys_swapped = true;

	if (obs_get_nix_platform() == OBS_NIX_PLATFORM_WAYLAND && !obs_get_nix_platform_display()) {
		hotkeys_vtable = &headless_hotkeys_vtable;
		return hotkeys_vtable->init(hotkeys);
	}

	switch (obs_get_nix_platform()) {
	case OBS_NIX_PLATFORM_X11_EGL:
		hotkeys_vtable = obs_nix_x11_get_hotkeys_vtable();
		break;
	case OBS_NIX_PLATFORM_WAYLAND:
#ifdef ENABLE_WAYLAND
		hotkeys_vtable = obs_nix_wayland_get_hotkeys_vtable();
#else
		hotkeys_vtable = &headless_hotkeys_vtable;
#endif
		break;
	default:
		break;
	}

	return hotkeys_vtable->init(hotkeys);
}

void obs_hotkeys_platform_free(struct obs_core_hotkeys *hotkeys)
{
	hotkeys_vtable->free(hotkeys);
	hotkeys_vtable = NULL;
}

bool obs_hotkeys_platform_is_pressed(obs_hotkeys_platform_t *context, obs_key_t key)
{
	return hotkeys_vtable->is_pressed(context, key);
}

void obs_key_to_str(obs_key_t key, struct dstr *dstr)
{
	hotkeys_vtable->key_to_str(key, dstr);
}

obs_key_t obs_key_from_virtual_key(int sym)
{
	return hotkeys_vtable->key_from_virtual_key(sym);
}

int obs_key_to_virtual_key(obs_key_t key)
{
	return hotkeys_vtable->key_to_virtual_key(key);
}

bool obs_host_monitoring_mix_enabled(void)
{
	return true;
}

void *obs_host_monitoring_mix_timer_create(void)
{
	return NULL;
}

void obs_host_monitoring_mix_timer_destroy(void *timer)
{
	UNUSED_PARAMETER(timer);
}

void obs_host_monitoring_mix_sleep_to_ns(void *timer, uint64_t deadline_ns)
{
	UNUSED_PARAMETER(timer);
	os_sleepto_ns_fast(deadline_ns);
}

/* Graphics thread hooks: high priority for the thread (#7802). The adapter
 * is Rust in hybrid libobs and a no-op in the C reference. */
void obs_host_graphics_thread_begin(void)
{
	obs_nix_graphics_thread_raise_priority();
}

void obs_host_graphics_thread_end(void)
{
	obs_nix_graphics_thread_end_priority();
}

void obs_host_pump_messages(void) {}

/* The obs-host capabilities this host lacks (#1051): no-op headers, built
 * here rather than as unity group members (BUILD.md). */
#include "libobs/obs-host/noop/com.hpp"
#include "libobs/obs-host/noop/default-monitoring-device.hpp"
#include "libobs/obs-host/noop/display-clear-workaround.hpp"
#include "libobs/obs-host/noop/display-srgb-clear.hpp"
#include "libobs/obs-host/noop/graphics-thread.hpp"
#include "libobs/obs-host/noop/module-paths.hpp"
#include "libobs/obs-host/noop/module-symbols.hpp"
#include "libobs/obs-host/noop/shared-texture.hpp"
