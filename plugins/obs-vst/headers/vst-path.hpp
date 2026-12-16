#pragma once

/* Whether a VST 2.x module path from a filter's settings lies inside one of
 * the plug-in folders the filter's plug-in list is built from (#6488).
 *
 * A scene collection names the module by path, and loading it runs the
 * module's code. The properties list only offers modules found under
 * VstPlatformSearchDirs(), so a path outside them never came from the UI.
 * Header-only and free of Qt, so a plain test can include it.
 *
 * The check is lexical: the path must be absolute, must not contain "..",
 * and must lie below a folder element by element, so "vst-extra" is not
 * inside "vst". A link the user placed inside a folder is their choice. */

#include <exception>
#include <filesystem>
#include <string>
#include <vector>

inline bool VstPathInsideDirs(const std::string &path, const std::vector<std::string> &dirs)
{
	namespace fs = std::filesystem;
	try {
		const fs::path module = fs::u8path(path);
		if (!module.is_absolute()) {
			return false;
		}
		for (const fs::path &part : module) {
			if (part == "..") {
				return false;
			}
		}
		for (const std::string &dir : dirs) {
			if (dir.empty()) {
				continue;
			}
			const fs::path folder = fs::u8path(dir).lexically_normal();
			if (!folder.is_absolute()) {
				continue;
			}
			/* Empty for another drive, "." for the folder itself, and
			 * "../..." for anything outside it. */
			const fs::path inner = module.lexically_normal().lexically_relative(folder);
			if (!inner.empty() && inner != "." && *inner.begin() != "..") {
				return true;
			}
		}
	} catch (const std::exception &) {
		/* A path the platform cannot represent is not a plug-in folder's. */
	}
	return false;
}
