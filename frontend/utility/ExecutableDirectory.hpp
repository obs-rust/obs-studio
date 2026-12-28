#pragma once

#include <cstddef>
#include <string>
#include <string_view>

namespace obs::startup {

template<class CharT> inline bool IsPathSeparator(CharT ch)
{
	return ch == static_cast<CharT>('/') || ch == static_cast<CharT>('\\');
}

template<class CharT> inline bool IsVolumeGuidRoot(std::basic_string_view<CharT> dir)
{
	// Matches "\\?\Volume{...}\" (extended-length Windows volume GUID root).
	constexpr char prefix[] = "\\\\?\\Volume{";
	constexpr std::size_t prefix_len = sizeof(prefix) - 1;
	if (dir.size() <= prefix_len + 2 || !IsPathSeparator(dir.back()) ||
	    dir[dir.size() - 2] != static_cast<CharT>('}')) {
		return false;
	}
	for (std::size_t i = 0; i < prefix_len; ++i) {
		if (dir[i] != static_cast<CharT>(prefix[i])) {
			return false;
		}
	}
	for (std::size_t i = prefix_len; i + 2 < dir.size(); ++i) {
		if (IsPathSeparator(dir[i])) {
			return false;
		}
	}
	return true;
}

// Return the directory containing an executable path, preserving drive roots
// (e.g. "C:\\obs64.exe" -> "C:\\"), volume GUID roots, and UNC/extended-length
// prefixes while stripping a non-root trailing separator. Returns an empty
// string when the path has no directory component.
template<class CharT> inline std::basic_string<CharT> ExecutableDirectoryFromPath(std::basic_string_view<CharT> path)
{
	if (path.empty() || IsPathSeparator(path.back())) {
		return {};
	}

	std::size_t sep = path.size();
	while (sep > 0 && !IsPathSeparator(path[sep - 1])) {
		--sep;
	}
	if (sep == 0) {
		return {};
	}

	// Collapse repeated separators immediately before the filename.
	std::size_t end = sep;
	while (end > 1 && IsPathSeparator(path[end - 2])) {
		--end;
	}

	// Bare leading root or incomplete UNC prefix (e.g. "\\\\obs64.exe").
	if (end == 1) {
		if (sep > 1) {
			return {};
		}
		return std::basic_string<CharT>(path.substr(0, 1));
	}

	// Preserve the trailing separator on drive roots ("C:\\", "\\\\?\\C:\\")
	// and volume GUID roots ("\\\\?\\Volume{...}\\").
	if (path[end - 2] == static_cast<CharT>(':') || IsVolumeGuidRoot(path.substr(0, end))) {
		return std::basic_string<CharT>(path.substr(0, end));
	}

	return std::basic_string<CharT>(path.substr(0, end - 1));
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
