/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Platform-neutral inject-helper command-line allocation and validation (#7540). */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <wchar.h>

#ifdef __cplusplus
extern "C" {
#endif

#define OBS_GC_INJECT_CMDLINE_MAX 4096

typedef void *(*obs_gc_alloc_fn)(size_t size);
typedef void (*obs_gc_free_fn)(void *ptr);

static inline wchar_t *obs_gc_build_inject_command_line_with(const wchar_t *inject_path_w, const wchar_t *hook_dll_w,
							     bool anti_cheat, unsigned long target_id,
							     size_t max_chars, obs_gc_alloc_fn alloc_fn,
							     obs_gc_free_fn free_fn)
{
	(void)free_fn;
	wchar_t *command_line_w = (wchar_t *)alloc_fn(max_chars * sizeof(wchar_t));
	swprintf(command_line_w, max_chars, L"\"%ls\" \"%ls\" %lu %lu", inject_path_w, hook_dll_w,
		 (unsigned long)anti_cheat, target_id);
	return command_line_w;
}

static inline wchar_t *obs_gc_build_inject_command_line(const wchar_t *inject_path_w, const wchar_t *hook_dll_w,
							bool anti_cheat, unsigned long target_id)
{
	return obs_gc_build_inject_command_line_with(inject_path_w, hook_dll_w, anti_cheat, target_id,
						     OBS_GC_INJECT_CMDLINE_MAX, malloc, free);
}

#ifdef __cplusplus
}
#endif
