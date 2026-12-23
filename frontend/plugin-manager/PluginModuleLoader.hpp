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

#include <obs.h>
#include <plugin-manager/PluginManager.hpp>
#include <utility/ModuleLoadLogCapture.hpp>

#include <memory>
#include <string>
#include <string_view>
#include <vector>

using FailureInfo = obs_module_failure_info;
using ModuleLoadInfo = obs_runtime_module_info;
using ModuleFailureList = OBS::ModuleFailureList;

inline std::string trim_module_log_detail(const std::string &detail)
{
	constexpr char whitespace[] = " \t\r\n";
	const size_t first = detail.find_first_not_of(whitespace);
	if (first == std::string::npos) {
		return {};
	}

	const size_t last = detail.find_last_not_of(whitespace);
	return detail.substr(first, last - first + 1);
}

inline int module_log_path_match_rank(const std::string &moduleName, const std::string &path)
{
	const size_t separator = path.find_last_of("/\\");
	const std::string file = separator == std::string::npos ? path : path.substr(separator + 1);

	if (file == moduleName || file == moduleName + ".so" || file == moduleName + ".dll" ||
	    file == moduleName + ".dylib") {
		return 2;
	}
	if (file == "lib" + moduleName + ".so" || file == "lib" + moduleName + ".dylib") {
		return 1;
	}

	return 0;
}

struct ModuleLoadDiagnostic {
	std::string detail;
	int matchRank = 0;
};

inline ModuleLoadDiagnostic unix_module_load_diagnostic(const std::string &moduleName, const std::string &line)
{
	constexpr std::string_view prefix{"os_dlopen("};
	if (line.compare(0, prefix.size(), prefix.data()) != 0) {
		return {};
	}

	const size_t separator = line.find("->", prefix.size());
	const size_t pathEnd = separator == std::string::npos ? std::string::npos : line.find("): ", separator + 2);
	if (pathEnd == std::string::npos) {
		return {};
	}

	const std::string path = line.substr(prefix.size(), separator - prefix.size());
	const int matchRank = module_log_path_match_rank(moduleName, path);
	if (matchRank == 0) {
		return {};
	}

	return {trim_module_log_detail(line.substr(pathEnd + 3)), matchRank};
}

inline ModuleLoadDiagnostic windows_module_load_diagnostic(const std::string &moduleName, const std::string &line)
{
	constexpr std::string_view prefix{"LoadLibrary failed for '"};
	if (line.compare(0, prefix.size(), prefix.data()) != 0) {
		return {};
	}

	const size_t pathEnd = line.rfind("': ");
	if (pathEnd == std::string::npos || pathEnd < prefix.size()) {
		return {};
	}

	const std::string path = line.substr(prefix.size(), pathEnd - prefix.size());
	const int matchRank = module_log_path_match_rank(moduleName, path);
	if (matchRank == 0) {
		return {};
	}

	return {trim_module_log_detail(line.substr(pathEnd + 3)), matchRank};
}

inline ModuleLoadDiagnostic module_open_diagnostic(const std::string &moduleName, const std::string &line)
{
	constexpr std::string_view prefix{"Failed to load module file '"};
	if (line.compare(0, prefix.size(), prefix.data()) != 0) {
		return {};
	}

	const size_t commaEnd = line.rfind("',");
	const size_t parenthesizedEnd = line.rfind("' (");
	size_t pathEnd = std::string::npos;
	if (commaEnd != std::string::npos && (parenthesizedEnd == std::string::npos || commaEnd > parenthesizedEnd)) {
		pathEnd = commaEnd;
	} else if (parenthesizedEnd != std::string::npos) {
		pathEnd = parenthesizedEnd;
	}
	if (pathEnd == std::string::npos || pathEnd < prefix.size()) {
		return {};
	}

	const std::string path = line.substr(prefix.size(), pathEnd - prefix.size());
	const int matchRank = module_log_path_match_rank(moduleName, path);
	if (matchRank == 0) {
		return {};
	}

	const std::string suffix = line.substr(pathEnd + 1);
	if (suffix.compare(0, 1, ",") == 0) {
		return {trim_module_log_detail(suffix.substr(1)), matchRank};
	}
	if (suffix.size() >= 3 && suffix.front() == ' ' && suffix[1] == '(' && suffix.back() == ')') {
		return {trim_module_log_detail(suffix.substr(2, suffix.size() - 3)), matchRank};
	}

	return {};
}

inline std::string module_load_diagnostic(const std::string &moduleName, const std::vector<std::string> &lines)
{
	ModuleLoadDiagnostic best;
	for (const std::string &line : lines) {
		const ModuleLoadDiagnostic candidate = unix_module_load_diagnostic(moduleName, line);
		if (candidate.matchRank > best.matchRank) {
			best = candidate;
		}
	}
	if (!best.detail.empty()) {
		return best.detail;
	}

	best = {};
	for (const std::string &line : lines) {
		const ModuleLoadDiagnostic candidate = windows_module_load_diagnostic(moduleName, line);
		if (candidate.matchRank > best.matchRank) {
			best = candidate;
		}
	}
	if (!best.detail.empty()) {
		return best.detail;
	}

	best = {};
	for (const std::string &line : lines) {
		const ModuleLoadDiagnostic candidate = module_open_diagnostic(moduleName, line);
		if (candidate.matchRank > best.matchRank) {
			best = candidate;
		}
	}

	return best.detail;
}

inline constexpr std::string_view kPathVariable{"OBS_PLUGINS_PATH"};
inline constexpr std::string_view kLegacyBinaryPathVariable{"OBS_LEGACY_PLUGINS_PATH"};
inline constexpr std::string_view kLegacyDataPathVariable{"OBS_LEGACY_PLUGINS_DATA_PATH"};

inline std::string getEnvironmentVariable(std::string_view variableName)
{
	std::unique_ptr<char> variablePointer{};
	variablePointer.reset(getenv(variableName.data()));

	if (!variablePointer) {
		return {};
	}

	std::string result{variablePointer.release()};

	return result;
}

inline int loadPluginsByInfo(const ModuleLoadInfo &info, ModuleFailureList &failedModules)
{
	FailureInfo result = {0};

	moduleLoadLogCaptureBegin();
	obs_load_plugins(const_cast<ModuleLoadInfo *>(std::addressof(info)), std::addressof(result));
	const std::vector<std::string> lines = moduleLoadLogCaptureFinish();

	const size_t failedCount = result.count;
	for (size_t i = 0; i < failedCount; ++i) {
		const char *failedPluginName = result.failed_modules[i];

		if (failedPluginName && *failedPluginName) {
			failedModules.push_back({failedPluginName, module_load_diagnostic(failedPluginName, lines)});
		}
	}

	obs_module_failure_info_free(std::addressof(result));

	return static_cast<int>(failedCount);
}
