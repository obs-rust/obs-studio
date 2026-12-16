#pragma once

/* Cross-platform parser and HTML formatter for OBS-Studio-Rust's signed
 * manifest.json (#6911). Kept separate from obs-rust-update.hpp so the
 * lightweight version/URL header stays dependency-free. */

#include "frontend/utility/obs-rust-update.hpp"

#include <nlohmann/json.hpp>

#include <string>

struct ObsRustUpdateInfo {
	std::string version;
	std::string tag;
	std::string channel;
	std::string notes;
	std::string releaseUrl;
};

inline bool ParseObsRustManifestMetadata(const std::string &, ObsRustUpdateInfo &, std::string &error)
{
	error = "not implemented";
	return false;
}

inline std::string FormatObsRustUpdateNotesHtml(const ObsRustUpdateInfo &, const std::string &, bool)
{
	return {};
}
