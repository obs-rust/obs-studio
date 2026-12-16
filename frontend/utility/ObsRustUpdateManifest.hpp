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

inline std::string EscapeObsRustHtml(const std::string &text)
{
	std::string out;
	out.reserve(text.size());
	for (char c : text) {
		switch (c) {
		case '&':
			out += "&amp;";
			break;
		case '<':
			out += "&lt;";
			break;
		case '>':
			out += "&gt;";
			break;
		case '"':
			out += "&quot;";
			break;
		default:
			out += c;
			break;
		}
	}
	return out;
}

inline bool ParseObsRustManifestMetadata(const std::string &text, ObsRustUpdateInfo &out, std::string &error)
{
	out = {};
	error.clear();

	nlohmann::json manifest;
	try {
		manifest = nlohmann::json::parse(text);
	} catch (const nlohmann::json::exception &e) {
		error = std::string("Failed to parse manifest: ") + e.what();
		return false;
	}

	if (!manifest.is_object()) {
		error = "Update manifest is not a JSON object";
		return false;
	}

	try {
		out.version = manifest.at("version").get<std::string>();
		out.tag = manifest.at("tag").get<std::string>();
		out.channel = manifest.value("channel", std::string(OBS_RUST_STABLE_BRANCH));
		out.notes = manifest.value("notes", std::string());
	} catch (const nlohmann::json::exception &e) {
		error = std::string("Missing or invalid field in manifest: ") + e.what();
		return false;
	}

	if (!ObsRustVersionIsValid(out.version) || out.tag != "obs-studio-rust-v" + out.version) {
		error = "Invalid version in update manifest: " + out.version + " (" + out.tag + ")";
		return false;
	}
	if (!ObsRustUpdateBranchIsKnown(out.channel)) {
		error = "Unknown update channel in manifest: " + out.channel;
		return false;
	}

	out.releaseUrl = ObsRustReleasePageUrl(out.tag);
	if (out.releaseUrl.empty()) {
		error = "Invalid release tag URL in update manifest: " + out.tag;
		return false;
	}

	return true;
}

inline std::string FormatObsRustUpdateNotesHtml(const ObsRustUpdateInfo &info, const std::string &currentVersion,
						bool downloadOnlyMode)
{
	const std::string channelLabel = info.channel == OBS_RUST_NIGHTLY_BRANCH ? "Nightly" : "Stable";
	std::string html;
	html += "<p><b>Current version:</b> " + EscapeObsRustHtml(currentVersion) + "<br/>";
	html += "<b>Available version:</b> " + EscapeObsRustHtml(info.version) + " (" + channelLabel + ")</p>";
	if (!info.notes.empty()) {
		html += info.notes;
	} else if (!info.releaseUrl.empty()) {
		const std::string escapedUrl = EscapeObsRustHtml(info.releaseUrl);
		html += "<p><a href=\"" + escapedUrl + "\">" + escapedUrl + "</a></p>";
	}
	if (downloadOnlyMode) {
		html += "<p>Choose <b>Download Update</b> to open the verified GitHub release page for the latest "
			"AppImage, Flatpak, or .deb package.</p>";
	}
	return html;
}
