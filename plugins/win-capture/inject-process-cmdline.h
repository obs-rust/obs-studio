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

/* Validate converted wide paths, allocate a command-line buffer, and format
 * `"<inject_path>" "<hook_dll>" <anti_cheat> <target_id>` into it.
 *
 * Returns a newly allocated NUL-terminated wide string on success (caller frees
 * with the matching free function), or NULL if either path is NULL/empty,
 * allocation fails, or formatting fails/truncates. */
static inline wchar_t *obs_gc_build_inject_command_line_with(const wchar_t *inject_path_w, const wchar_t *hook_dll_w,
							     bool anti_cheat, unsigned long target_id, size_t max_chars,
							     obs_gc_alloc_fn alloc_fn, obs_gc_free_fn free_fn)
{
	if (!inject_path_w || !inject_path_w[0] || !hook_dll_w || !hook_dll_w[0]) {
		return NULL;
	}

	if (max_chars == 0 || max_chars > SIZE_MAX / sizeof(wchar_t) || !alloc_fn || !free_fn) {
		return NULL;
	}

	wchar_t *command_line_w = (wchar_t *)alloc_fn(max_chars * sizeof(wchar_t));
	if (!command_line_w) {
		return NULL;
	}

	int written = swprintf(command_line_w, max_chars, L"\"%ls\" \"%ls\" %lu %lu", inject_path_w, hook_dll_w,
			       (unsigned long)anti_cheat, target_id);
	if (written < 0 || (size_t)written >= max_chars) {
		free_fn(command_line_w);
		return NULL;
	}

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
