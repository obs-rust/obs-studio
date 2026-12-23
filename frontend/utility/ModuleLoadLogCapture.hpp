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

#pragma once

#include <string>
#include <string_view>
#include <utility>
#include <vector>

struct ModuleLoadLogThreadCapture {
	bool active = false;
	std::vector<std::string> lines;
};

inline thread_local ModuleLoadLogThreadCapture moduleLoadLogThreadCapture;

inline bool moduleLoadLogLineIsDiagnostic(const char *line)
{
	constexpr std::string_view unixPrefix{"os_dlopen("};
	constexpr std::string_view windowsPrefix{"LoadLibrary failed for '"};
	constexpr std::string_view openPrefix{"Failed to load module file '"};
	const std::string_view text{line};

	return text.compare(0, unixPrefix.size(), unixPrefix) == 0 ||
	       text.compare(0, windowsPrefix.size(), windowsPrefix) == 0 ||
	       text.compare(0, openPrefix.size(), openPrefix) == 0;
}

inline void moduleLoadLogCaptureBegin()
{
	moduleLoadLogThreadCapture.lines.clear();
	moduleLoadLogThreadCapture.active = true;
}

inline std::vector<std::string> moduleLoadLogCaptureFinish()
{
	moduleLoadLogThreadCapture.active = false;
	std::vector<std::string> lines = std::move(moduleLoadLogThreadCapture.lines);
	moduleLoadLogThreadCapture.lines.clear();
	return lines;
}

inline void moduleLoadLogCaptureObserve(const char *line)
{
	if (moduleLoadLogThreadCapture.active && moduleLoadLogLineIsDiagnostic(line)) {
		moduleLoadLogThreadCapture.lines.emplace_back(line);
	}
}
