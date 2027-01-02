#include "../plugin-manager/UpstreamPluginPaths.hpp"

#include <cstdio>
#include <string_view>

namespace {

int failures = 0;

void check(std::string_view folder, std::string_view root, const char *label)
{
	const auto paths = OBS::UpstreamPluginPaths(folder);
	if (!paths) {
		std::fprintf(stderr, "FAIL [%s]: no plugin paths\n", label);
		failures++;
		return;
	}

	const std::string binary = std::string(root) + "/obs-plugins/64bit/";
	const std::string data = std::string(root) + "/data/obs-plugins/%module%";
	if (paths->binary != binary || paths->data != data) {
		std::fprintf(stderr, "FAIL [%s]: got '%s' and '%s'\n", label, paths->binary.c_str(),
			     paths->data.c_str());
		failures++;
	}
}

void check_none(std::string_view folder, const char *label)
{
	if (const auto paths = OBS::UpstreamPluginPaths(folder)) {
		std::fprintf(stderr, "FAIL [%s]: expected no paths, got '%s'\n", label, paths->binary.c_str());
		failures++;
	}
}

} // namespace

/* Issue #8380: plugins installed into upstream OBS Studio's folder were listed
 * as Missing, because OBS-Studio-Rust never searched that folder. */
int main()
{
	check("C:\\Program Files\\obs-studio", "C:/Program Files/obs-studio", "default folder");
	check("C:\\Program Files\\obs-studio\\", "C:/Program Files/obs-studio", "trailing separator");
	check("C:/Program Files/obs-studio//", "C:/Program Files/obs-studio", "forward slashes");
	check("\"D:\\Apps\\OBS Studio\"", "D:/Apps/OBS Studio", "quoted");
	check("d:\\obs", "d:/obs", "lower-case drive");
	check("D:\\", "D:", "drive root");
	check("D:\\Spi\xC3\xA9le\\obs", "D:/Spi\xC3\xA9le/obs", "non-ASCII");
	check("\\\\server\\share\\obs", "//server/share/obs", "network folder");

	check_none("", "empty");
	check_none("\"\"", "empty quotes");
	check_none("\"", "one quote");
	check_none("obs-studio", "relative");
	check_none("..\\..", "parent");
	check_none("C:obs-studio", "drive-relative");
	check_none("C:", "drive only");
	check_none("\\obs-studio", "no drive");
	check_none("\\\\", "separators only");
	// %module% stands for the plugin's name in a search path.
	check_none("C:\\%module%\\obs", "module placeholder");

	if (failures == 0) {
		std::puts("upstream plugin paths: all checks passed");
	}
	return failures == 0 ? 0 : 1;
}
