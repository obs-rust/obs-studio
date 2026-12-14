#pragma once

#include <obs-data.h>
#include <util/bmem.h>
#include <util/platform.h>

#include <jansson.h>

#include <filesystem>
#include <memory>
#include <optional>
#include <string>

namespace scene_collection {
inline std::optional<std::string> readName(const char *file)
{
	// Match both libobs loaders, including BOM handling and duplicate rejection.
	// A prefix match would hide corrupt tails and prevent .bak recovery.
	std::unique_ptr<char, decltype(&bfree)> text(os_quick_read_utf8_file(file), bfree);
	if (!text) {
		return std::nullopt;
	}

	std::unique_ptr<json_t, decltype(&json_decref)> root(json_loads(text.get(), JSON_REJECT_DUPLICATES, nullptr),
							     json_decref);
	if (!root) {
		return std::nullopt;
	}

	// Valid arrays and absent or non-string names use the filename stem.
	const char *name = json_string_value(json_object_get(root.get(), "name"));
	return name ? name : "";
}

inline std::string displayName(const std::filesystem::path &path)
{
	const auto file = path.u8string();
	auto name = readName(file.c_str());
	if (!name) {
		std::unique_ptr<obs_data_t, decltype(&obs_data_release)> data(
			obs_data_create_from_json_file_safe(file.c_str(), "bak"), obs_data_release);
		name = obs_data_get_string(data.get(), "name");
	}
	return name->empty() ? path.stem().u8string() : std::move(*name);
}
} // namespace scene_collection
