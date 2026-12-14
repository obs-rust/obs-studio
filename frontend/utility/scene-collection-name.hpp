#pragma once

#include <obs-data.h>

#include <filesystem>
#include <memory>
#include <optional>
#include <string>

namespace scene_collection {
inline std::optional<std::string> readName(const char *)
{
	return std::nullopt;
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
