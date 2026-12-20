#include "scene-collection-name.hpp"

#include <chrono>
#include <fstream>
#include <iostream>

namespace fs = std::filesystem;

int main()
{
	const auto dir =
		fs::temp_directory_path() /
		("obs-collection-" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
	if (!fs::create_directory(dir)) {
		return 1;
	}
	const auto file = dir / "Fallback.json";
	const auto backup = dir / "Fallback.json.bak";
	const auto path = file.u8string();
	int failures = 0;
	auto check = [&](bool ok, const char *label) {
		if (!ok) {
			std::cerr << label << '\n';
			++failures;
		}
	};
	auto write = [&](const fs::path &target, const std::string &text) {
		std::ofstream stream(target, std::ios::binary);
		stream.exceptions(std::ios::failbit | std::ios::badbit);
		stream << text;
	};
	auto valid = [&](const std::string &json, const std::string &expected) {
		write(file, json);
		check(scene_collection::readName(path.c_str()) == expected, "valid file missed fast path");
		obs_data_t *data = obs_data_create_from_json_file_safe(path.c_str(), "bak");
		check(data && expected == obs_data_get_string(data, "name"), "libobs mismatch");
		obs_data_release(data);
		check(scene_collection::displayName(file) == (expected.empty() ? "Fallback" : expected),
		      "wrong display name");
	};

	write(backup, R"({"name":"Backup"})");
	valid(R"({"sources":[{"name":"Nested"}],"n\u0061me":"A\"\\\/\n\uD83D\uDE80"})", "A\"\\/\n\xf0\x9f\x9a\x80");
	valid("\xef\xbb\xbf"
	      R"({"name":"Caf)"
	      "\xc3\xa9"
	      R"("})",
	      "Caf\xc3\xa9");
	valid(R"({"name":"Edited","settings":{"name":"Other"}})", "Edited");
	valid(R"({"sources":[{"name":"Nested"}]})", "");
	valid(R"({"name":42})", "");
	valid(R"({"name":""})", "");
	valid(R"([{"name":"Other"}])", "");
	valid(R"({"text":"\"name\": \"Fake\"","padding":")" + std::string(65536, 'x') + R"(","name":"Late"})", "Late");
	// The file API passes a C string to Jansson, including for embedded NULs.
	valid(std::string(R"({"name":"First"})") + '\0' + "junk", "First");
	check(fs::exists(backup), "valid primary consumed backup");

	for (const char *bad : {R"({"name":"Early",)", R"({"name":"Early"} garbage)",
				R"({"name":"Early","x":{"k":1,"k":2}})", R"({"name":"Early","name":"Late"})",
				R"({"name":"\uD800"})", R"({"name":"\u0000"})", "{\"name\":\"\xff\"}", ""}) {
		write(file, bad);
		write(backup, R"({"name":"Recovered","version":42})");
		check(!scene_collection::readName(path.c_str()), "invalid primary accepted");
		check(scene_collection::displayName(file) == "Recovered" && !fs::exists(backup), "backup recovery");
		obs_data_t *active = obs_data_create_from_json_file_safe(path.c_str(), "bak");
		check(active && obs_data_get_int(active, "version") == 42, "active load after recovery");
		obs_data_release(active);
	}
	write(file, "{");
	check(scene_collection::displayName(file) == "Fallback", "corrupt primary without backup");
	write(backup, "{");
	check(scene_collection::displayName(file) == "Fallback" && !fs::exists(backup), "invalid backup");
	fs::remove(file);
	check(scene_collection::displayName(file) == "Fallback", "removed file");
	write(file, R"({"name":"Recreated"})");
	check(scene_collection::displayName(file) == "Recreated", "recreated file");
	fs::remove(file);
	fs::remove(dir);
	return failures ? 1 : 0;
}
