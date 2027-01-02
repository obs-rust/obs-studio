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

#include "libobs/build/libobs-ported-windows-paths.pch.h"

const char *get_module_extension(void);
const char *get_module_extension(void)
{
	return ".dll";
}

/* on windows, points to [base directory]/data/libobs */
char *find_libobs_data_file(const char *file);
char *find_libobs_data_file(const char *file)
{
	struct dstr path;
	dstr_init(&path);

	if (check_path(file, "../../data/libobs/", &path))
		return path.array;

	char *relative_data_path = os_get_executable_path_ptr("../../data/libobs/");
	if (relative_data_path) {
		bool found = check_path(file, relative_data_path, &path);
		bfree(relative_data_path);
		if (found)
			return path.array;
	}

	dstr_free(&path);
	return NULL;
}
