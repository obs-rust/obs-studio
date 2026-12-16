#pragma once

/* Whether a VST 2.x module path from a filter's settings lies inside one of
 * the plug-in folders the filter's plug-in list is built from (#6488).
 *
 * A scene collection names the module by path, and loading it runs the
 * module's code. The properties list only offers modules found under
 * VstPlatformSearchDirs(), so a path outside them never came from the UI.
 * Header-only and free of Qt, so a plain test can include it. */

#include <string>
#include <vector>

inline bool VstPathInsideDirs(const std::string &path, const std::vector<std::string> &dirs)
{
	(void)path;
	(void)dirs;
	return true; /* RED: every path is accepted, as before. */
}
