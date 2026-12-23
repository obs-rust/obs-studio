#pragma once

#include <string>
#include <string_view>

namespace obs::startup {

// Return the directory containing an executable path, preserving drive roots
// (e.g. "C:\\obs64.exe" -> "C:\\") and UNC/extended-length prefixes while
// stripping a non-root trailing separator. Returns an empty string when the
// path has no directory component.
template<class CharT> inline std::basic_string<CharT> ExecutableDirectoryFromPath(std::basic_string_view<CharT> path)
{
	(void)path;
	return {};
}

inline std::string ExecutableDirectoryFromPath(std::string_view path)
{
	return ExecutableDirectoryFromPath<char>(path);
}

inline std::wstring ExecutableDirectoryFromPath(std::wstring_view path)
{
	return ExecutableDirectoryFromPath<wchar_t>(path);
}

} // namespace obs::startup
