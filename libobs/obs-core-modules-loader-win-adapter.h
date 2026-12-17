#pragma once

#include <obs.h>

struct dstr;

/* The C half of obs-core-modules-loader-win.c.h (#7073): the two module path
 * templates, the absolute-path lookup, the dstr copy, substitution and
 * backslash conversion, the core module table reads, find_core_module() and
 * the failure log, one step each. The reference file keeps the loop, its order,
 * the break on a missing module and the cleanup order; the safe core in
 * rust/obs-core/src/module_load_core_win.rs makes the decisions and asks for
 * these steps in the C's order, so the two can be compared call for call. */

const char *core_module_loader_bin(void);
const char *core_module_loader_data(void);
char *core_module_loader_abs_path(const char *path);
void core_module_loader_init_copy(struct dstr *path, const char *src);
void core_module_loader_replace_module(struct dstr *path, const char *name);
void core_module_loader_forward_slashes(struct dstr *path);
void core_module_loader_free_path(struct dstr *path);
void core_module_loader_free_abs_path(char *path);
unsigned int core_module_loader_count(void);
const char *core_module_loader_name(unsigned int index);
bool core_module_loader_find(const char *binary, const char *data_path, const char *name,
			     obs_find_module_callback2_t callback, void *param);
void core_module_loader_log_failed(const char *name);
