/******************************************************************************
    Copyright (C) 2026 by FiniteSingularity <finitesingularityttv@gmail.com>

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

#include "libobs/build/libobs-ported-core-module-loader-win.pch.h"

/* The Windows core module loader (#7073): loads every module named in
 * obs_core_modules[] from the core module directories next to the executable.
 * Every path template, absolute-path lookup, dstr operation, core module
 * table read, find and log is a step of
 * obs-core-modules-loader-win-adapter.c.h, so the core in
 * rust/obs-core/src/module_load_core_win.rs replaces this file statement for
 * statement. The loop, its order, the break on a missing module and the
 * cleanup order stay here. */

void load_core_modules(obs_find_module_callback2_t callback, void *data);

void load_core_modules(obs_find_module_callback2_t callback, void *data)
{
	char *core_bin_path = core_module_loader_abs_path(core_module_loader_bin());
	char *core_data_path = core_module_loader_abs_path(core_module_loader_data());

	for (unsigned int i = 0; i < core_module_loader_count(); i++) {
		const char *name = core_module_loader_name(i);
		struct dstr bin_path;
		struct dstr data_path;
		core_module_loader_init_copy(&bin_path, core_bin_path);
		core_module_loader_init_copy(&data_path, core_data_path);
		core_module_loader_replace_module(&bin_path, name);
		core_module_loader_replace_module(&data_path, name);
		core_module_loader_forward_slashes(&bin_path);
		core_module_loader_forward_slashes(&data_path);

		bool found = core_module_loader_find(bin_path.array, data_path.array, name, callback, data);

		core_module_loader_free_path(&bin_path);
		core_module_loader_free_path(&data_path);

		if (!found) {
			core_module_loader_log_failed(name);
			break;
		}
	}

	core_module_loader_free_abs_path(core_bin_path);
	core_module_loader_free_abs_path(core_data_path);
}
