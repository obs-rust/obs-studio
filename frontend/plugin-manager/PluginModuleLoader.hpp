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

#include <cstdarg>
#include <cstdio>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <vector>

using FailureInfo = obs_module_failure_info;
using ModuleLoadInfo = obs_runtime_module_info;
using ModuleFailureList = OBS::ModuleFailureList;

inline std::string trim_module_log_detail(std::string detail)
{
	constexpr char whitespace[] = " \t\r\n";
	const size_t first = detail.find_first_not_of(whitespace);
	if (first == std::string::npos) {
		return {};
	}

	const size_t last = detail.find_last_not_of(whitespace);
	return detail.substr(first, last - first + 1);
}

inline bool module_log_path_matches(const std::string &moduleName, const std::string &path)
{
	const size_t separator = path.find_last_of("/\\");
	const std::string file = separator == std::string::npos ? path : path.substr(separator + 1);

	return file == moduleName || file == moduleName + ".so" || file == moduleName + ".dll" ||
	       file == moduleName + ".dylib" || file == "lib" + moduleName + ".so" ||
	       file == "lib" + moduleName + ".dylib" || path.find("/" + moduleName + "/") != std::string::npos ||
	       path.find("\\" + moduleName + "\\") != std::string::npos;
}

inline std::string unix_module_load_diagnostic(const std::string &moduleName, const std::string &line)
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
	if (!module_log_path_matches(moduleName, path)) {
		return {};
	}

	return trim_module_log_detail(line.substr(pathEnd + 3));
}

inline std::string windows_module_load_diagnostic(const std::string &moduleName, const std::string &line)
{
	constexpr std::string_view prefix{"LoadLibrary failed for '"};
	if (line.compare(0, prefix.size(), prefix.data()) != 0) {
		return {};
	}

	const size_t pathEnd = line.find('\'', prefix.size());
	if (pathEnd == std::string::npos || line.compare(pathEnd, 3, "': ") != 0) {
		return {};
	}

	const std::string path = line.substr(prefix.size(), pathEnd - prefix.size());
	if (!module_log_path_matches(moduleName, path)) {
		return {};
	}

	return trim_module_log_detail(line.substr(pathEnd + 3));
}

inline std::string module_open_diagnostic(const std::string &moduleName, const std::string &line)
{
	constexpr std::string_view prefix{"Failed to load module file '"};
	if (line.compare(0, prefix.size(), prefix.data()) != 0) {
		return {};
	}

	const size_t pathEnd = line.find('\'', prefix.size());
	if (pathEnd == std::string::npos) {
		return {};
	}

	const std::string path = line.substr(prefix.size(), pathEnd - prefix.size());
	if (!module_log_path_matches(moduleName, path)) {
		return {};
	}

	const std::string suffix = line.substr(pathEnd + 1);
	if (suffix.compare(0, 1, ",") == 0) {
		return trim_module_log_detail(suffix.substr(1));
	}
	if (suffix.size() >= 3 && suffix.front() == ' ' && suffix[1] == '(' && suffix.back() == ')') {
		return trim_module_log_detail(suffix.substr(2, suffix.size() - 3));
	}

	return {};
}

inline std::string module_load_diagnostic(const std::string &moduleName, const std::vector<std::string> &lines)
{
	for (const std::string &line : lines) {
		const std::string detail = unix_module_load_diagnostic(moduleName, line);
		if (!detail.empty()) {
			return detail;
		}
	}

	for (const std::string &line : lines) {
		const std::string detail = windows_module_load_diagnostic(moduleName, line);
		if (!detail.empty()) {
			return detail;
		}
	}

	for (const std::string &line : lines) {
		const std::string detail = module_open_diagnostic(moduleName, line);
		if (!detail.empty()) {
			return detail;
		}
	}

	return {};
}

struct ModuleLoadLogCapture {
	std::vector<std::string> lines;
	std::mutex mutex;
	log_handler_t previousHandler{};
	void *previousParam{};
};

inline ModuleLoadLogCapture &module_load_log_capture()
{
	static ModuleLoadLogCapture capture;
	return capture;
}

inline std::mutex &module_load_log_capture_lock()
{
	static std::mutex mutex;
	return mutex;
}

inline bool module_load_log_line_is_diagnostic(const char *line)
{
	constexpr std::string_view unixPrefix{"os_dlopen("};
	constexpr std::string_view windowsPrefix{"LoadLibrary failed for '"};
	constexpr std::string_view openPrefix{"Failed to load module file '"};
	const std::string_view text{line};

	return text.compare(0, unixPrefix.size(), unixPrefix) == 0 ||
	       text.compare(0, windowsPrefix.size(), windowsPrefix) == 0 ||
	       text.compare(0, openPrefix.size(), openPrefix) == 0;
}

inline void module_load_log_handler(int level, const char *format, va_list args, void *param)
{
	auto *capture = static_cast<ModuleLoadLogCapture *>(param);
	char formatted[8192];
	va_list copy;
	va_copy(copy, args);
	const int length = vsnprintf(formatted, sizeof(formatted), format, copy);
	va_end(copy);

	log_handler_t previousHandler = nullptr;
	void *previousParam = nullptr;
	{
		std::lock_guard<std::mutex> lock{capture->mutex};
		if (length > 0 && module_load_log_line_is_diagnostic(formatted)) {
			const size_t size = static_cast<size_t>(length) < sizeof(formatted)
						    ? static_cast<size_t>(length)
						    : sizeof(formatted) - 1;
			capture->lines.emplace_back(formatted, size);
		}
		previousHandler = capture->previousHandler;
		previousParam = capture->previousParam;
	}

	if (previousHandler) {
		previousHandler(level, format, args, previousParam);
	}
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
	ModuleLoadLogCapture &capture = module_load_log_capture();

	std::lock_guard<std::mutex> serializationLock{module_load_log_capture_lock()};
	log_handler_t previousHandler = nullptr;
	void *previousParam = nullptr;
	base_get_log_handler(std::addressof(previousHandler), std::addressof(previousParam));
	{
		std::lock_guard<std::mutex> captureLock{capture.mutex};
		capture.lines.clear();
		capture.previousHandler = previousHandler;
		capture.previousParam = previousParam;
	}

	base_set_log_handler(module_load_log_handler, std::addressof(capture));
	obs_load_plugins(const_cast<ModuleLoadInfo *>(std::addressof(info)), std::addressof(result));
	base_set_log_handler(previousHandler, previousParam);

	std::vector<std::string> lines;
	{
		std::lock_guard<std::mutex> captureLock{capture.mutex};
		lines = capture.lines;
		capture.previousHandler = nullptr;
		capture.previousParam = nullptr;
	}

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
