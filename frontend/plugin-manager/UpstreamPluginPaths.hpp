#pragma once

#include <algorithm>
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
inline std::optional<LegacyPluginPaths> UpstreamPluginPaths(std::string_view installFolder)
{
	if (installFolder.size() >= 2 && installFolder.front() == '"' && installFolder.back() == '"') {
		installFolder = installFolder.substr(1, installFolder.size() - 2);
	}

	std::string root{installFolder};
	std::replace(root.begin(), root.end(), '\\', '/');

	const bool hasDrive = root.size() >= 3 && root[1] == ':' && root[2] == '/' &&
			      ((root[0] >= 'A' && root[0] <= 'Z') || (root[0] >= 'a' && root[0] <= 'z'));
	const bool isNetworkPath = root.size() >= 3 && root[0] == '/' && root[1] == '/' && root[2] != '/';
	if (!hasDrive && !isNetworkPath) {
		return std::nullopt;
	}

	// libobs puts the plugin's name in place of every %module% of a path.
	if (root.find("%module%") != std::string::npos) {
		return std::nullopt;
	}

	while (root.back() == '/') {
		root.pop_back();
	}

	return LegacyPluginPaths{root + "/obs-plugins/64bit/", root + "/data/obs-plugins/%module%"};
}

} // namespace OBS
