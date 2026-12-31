#pragma once

#include <optional>
#include <string>
#include <string_view>

namespace OBS {

struct LegacyPluginPaths {
	std::string binary;
	std::string data;
};

// Where plugins installed into upstream OBS Studio's own folder are
// (obs-rust/obs-studio#8380). `installFolder` is the folder its Windows
// installer records in the registry. Nothing when that is not a full path.
inline std::optional<LegacyPluginPaths> UpstreamPluginPaths(std::string_view)
{
	return std::nullopt;
}

} // namespace OBS
