#include "../utility/ExecutableDirectory.hpp"

#include <cstdio>
#include <string>
#include <string_view>

namespace {

int failures = 0;

void check_narrow(std::string_view input, std::string_view expected, const char *label)
{
	const std::string actual = obs::startup::ExecutableDirectoryFromPath(input);
	if (actual != expected) {
		std::fprintf(stderr, "FAIL [%s]: expected '%.*s', got '%s'\n", label, static_cast<int>(expected.size()),
			     expected.data(), actual.c_str());
		failures++;
	}
}

void check_wide(std::wstring_view input, std::wstring_view expected, const char *label)
{
	const std::wstring actual = obs::startup::ExecutableDirectoryFromPath(input);
	if (actual != expected) {
		std::fprintf(stderr, "FAIL [wide %s]: mismatch (expected len=%zu, got len=%zu)\n", label,
			     expected.size(), actual.size());
		failures++;
	}
}

} // namespace

/* Regression tests for issue #7603: Windows startup working directory derived
 * from the running executable path. */
int main()
{
	// Standard installed layout (<install>\bin\64bit\obs64.exe).
	check_narrow("C:\\Program Files\\OBS-Studio-Rust BETA\\bin\\64bit\\obs64.exe",
		     "C:\\Program Files\\OBS-Studio-Rust BETA\\bin\\64bit", "standard install path");
	check_wide(L"C:\\Program Files\\OBS-Studio-Rust BETA\\bin\\64bit\\obs64.exe",
		   L"C:\\Program Files\\OBS-Studio-Rust BETA\\bin\\64bit", "standard install path");

	// Forward and mixed separators.
	check_narrow("C:/Program Files/OBS-Studio-Rust/bin/64bit/obs64.exe",
		     "C:/Program Files/OBS-Studio-Rust/bin/64bit", "forward slashes");
	check_narrow("C:\\Program Files/OBS-Studio-Rust\\bin/64bit\\obs64.exe",
		     "C:\\Program Files/OBS-Studio-Rust\\bin/64bit", "mixed slashes");

	// Drive root must preserve the trailing separator (C:\ not C:).
	check_narrow("C:\\obs64.exe", "C:\\", "drive root backslash");
	check_narrow("C:/obs64.exe", "C:/", "drive root forward slash");
	check_narrow("C:\\\\obs64.exe", "C:\\", "drive root repeated separators");
	check_wide(L"C:\\obs64.exe", L"C:\\", "drive root backslash");

	// Extended-length Win32 paths (\\?\).
	check_narrow("\\\\?\\C:\\Program Files\\OBS\\bin\\64bit\\obs64.exe",
		     "\\\\?\\C:\\Program Files\\OBS\\bin\\64bit", "extended-length path");
	check_narrow("\\\\?\\C:\\obs64.exe", "\\\\?\\C:\\", "extended-length drive root");
	check_narrow("\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\obs64.exe",
		     "\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\", "volume GUID root");
	check_narrow("\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\bin\\obs64.exe",
		     "\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\bin", "volume GUID nested path");
	check_wide(L"\\\\?\\C:\\Program Files\\OBS\\bin\\64bit\\obs64.exe",
		   L"\\\\?\\C:\\Program Files\\OBS\\bin\\64bit", "extended-length path");

	// Single leading root separator.
	check_narrow("\\obs64.exe", "\\", "leading backslash root");
	check_narrow("/obs64.exe", "/", "leading forward slash root");

	// UNC and extended-length UNC paths.
	check_narrow("\\\\server\\share\\obs\\bin\\64bit\\obs64.exe", "\\\\server\\share\\obs\\bin\\64bit",
		     "UNC nested path");
	check_narrow("\\\\server\\share\\obs64.exe", "\\\\server\\share", "UNC share root");
	check_narrow("\\\\?\\UNC\\server\\share\\bin\\64bit\\obs64.exe", "\\\\?\\UNC\\server\\share\\bin\\64bit",
		     "extended UNC nested path");
	check_narrow("\\\\?\\UNC\\server\\share\\obs64.exe", "\\\\?\\UNC\\server\\share", "extended UNC share root");

	// Repeated separators before the executable name.
	check_narrow("C:\\obs\\bin\\64bit\\\\obs64.exe", "C:\\obs\\bin\\64bit", "repeated separators");

	// Long path (> MAX_PATH / 260 characters).
	const std::wstring long_dir = L"C:\\" + std::wstring(280, L'a') + L"\\bin\\64bit";
	check_wide(long_dir + L"\\obs64.exe", long_dir, "long path > MAX_PATH");

	// Degenerate inputs with no valid directory component.
	check_narrow("", "", "empty path");
	check_narrow("obs64.exe", "", "bare filename");
	check_narrow("\\\\obs64.exe", "", "incomplete UNC prefix");
	check_narrow("C:\\obs\\bin\\64bit\\", "", "trailing separator without filename");
	check_wide(L"", L"", "empty path");
	check_wide(L"obs64.exe", L"", "bare filename");

	if (failures > 0) {
		std::fprintf(stderr, "test_executable_directory: %d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_executable_directory: ok");
	return 0;
}
