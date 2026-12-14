#include <utility/ConfigMigration.hpp>

#include <algorithm>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string>

namespace fs = std::filesystem;

static void write(const fs::path &path, const std::string &text)
{
	fs::create_directories(path.parent_path());
	std::ofstream(path) << text;
}

static std::string read(const fs::path &path)
{
	std::ifstream stream(path);
	return std::string(std::istreambuf_iterator<char>(stream), {});
}

static void require(bool condition, const char *message)
{
	if (!condition) {
		throw std::runtime_error(message);
	}
}

int main(int argc, char **argv)
{
	if (argc != 3) {
		return 2;
	}
	const fs::path root(argv[1]);
	if (fs::exists(root)) {
		return 2;
	}
	fs::create_directories(root);
	struct Cleanup {
		fs::path path;
		~Cleanup()
		{
			std::error_code error;
			fs::remove_all(path, error);
		}
	} cleanup{root};
	const std::string mode(argv[2]);
	const auto source = root / "obs-studio";
	const auto destination = root / "obs-studio-rust";
	try {
		if (mode == "locations" || mode == "locations-existing" || mode == "locations-failure") {
			const auto selected = root / "selected";
			write(source / "global.ini", "original global");
			write(selected / "obs-studio/user.ini", "selected configuration");
			if (mode == "locations-existing") {
				write(selected / "obs-studio-rust/user.ini", "existing selected Rust");
			}
			bool failed = false;
			try {
				MigrateAppConfigLocations(root, {root, selected}, [&](const fs::path &copy) {
					if (mode == "locations-failure") {
						throw std::runtime_error(
							"injected failure after other roots were copied");
					}
					write(copy / "global.ini", selected.u8string());
				});
			} catch (const std::runtime_error &) {
				failed = true;
			}
			if (mode == "locations-failure") {
				require(failed && !fs::exists(destination) && !fs::exists(selected / "obs-studio-rust"),
					"failed multi-root import left a published config");
			} else {
				const auto expected = mode == "locations-existing" ? "existing selected Rust"
										   : "selected configuration";
				require(!failed && read(selected / "obs-studio-rust/user.ini") == expected,
					"selected storage root was lost or existing Rust settings overwritten");
				require(read(destination / "global.ini") == selected.u8string(),
					"storage choice was not preserved");
			}
			require(read(source / "global.ini") == "original global", "original global modified");
			require(read(selected / "obs-studio/user.ini") == "selected configuration",
				"original selected config modified");
			return 0;
		}
		if (mode != "absent") {
			write(source / "global.ini", "upstream global");
			write(source / "user.ini", "upstream user");
			write(source / ".sentinel/run_old", "upstream active session");
			write(source / "basic/scenes/original.json", "upstream scene");
		}
		if (mode == "existing") {
			write(destination / "global.ini", "existing Rust");
		}
		// CEF leaves these in plugin_config/obs-browser: two dangling links and
		// one to a socket in the temp directory (/dev/null, a device that is
		// neither a file nor a directory, stands in for it here).
		const auto browser = source / "plugin_config/obs-browser";
		if (mode == "cef-singletons") {
			fs::create_directories(browser);
			fs::create_symlink("host-12345", browser / "SingletonLock");
			fs::create_symlink("15133158860440262736", browser / "SingletonCookie");
			fs::create_symlink("/dev/null", browser / "SingletonSocket");
			write(browser / "Cookies", "browser cookies");
		}
		// The browser makes its caches again. Their paths are the longest ones
		// in the settings and they hold most of the data (#6814).
		const fs::path profile = "plugin_config/obs-browser/obs_profile_cookies_0123456789ABCDEF";
		const char *const caches[] = {"Cache/Cache_Data/index", "Code Cache/js/index", "GPUCache/index",
					      "Service Worker/CacheStorage/0/index-dir/the-real-index"};
		if (mode == "browser-cache") {
			for (const char *cache : caches) {
				write(source / profile / cache, "browser cache");
			}
			write(source / profile / "Network/Cookies", "browser cookies");
			write(source / profile / "Local Storage/leveldb/CURRENT", "browser storage");
			write(source / "plugin_config/other-plugin/Cache/index", "other plugin");
		}
		// A path that Windows accepts below obs-studio (at most 259 characters)
		// and below obs-studio-rust, but not below a folder with a longer name.
		fs::path deep = "plugin_config/other-plugin";
		if (mode == "long-path") {
			const size_t used = (source / deep).native().size() + 1;
			require(used < 245, "the test directory is too long for this test");
			deep /= std::string(std::min<size_t>(254 - used, 200), 'f');
			write(source / deep, "deep setting");
		}
		// What a process that ended during the copy leaves behind (#6815), also
		// under the name that releases up to 1.0.1-beta.20261214 used.
		if (mode == "interrupted") {
			for (const char *name : {"obs-rs.tmp", "obs-studio-rust.migration"}) {
				write(root / name / "global.ini", "partial global");
				write(root / name / "partial.txt", "partial copy");
			}
		}
		const auto custom = root / "custom/obs-studio/basic/scenes";
		if (mode == "custom") {
			write(custom / "chosen.json", "custom scene");
		}
		std::vector<std::pair<fs::path, fs::path>> overrides;
		if (mode == "custom" || mode == "empty-custom") {
			overrides.emplace_back(custom, "basic/scenes");
		}
		bool finalized = false;
		bool failed = false;
		ConfigMigrationResult result = ConfigMigrationResult::NoSource;
		try {
			result = MigrateAppConfig(source, destination, overrides, [&](const fs::path &copy) {
				finalized = true;
				require(read(copy / "global.ini") == "upstream global", "global settings missing");
				require(mode != "long-path" ||
						copy.filename().native().size() <= source.filename().native().size(),
					"the temporary folder makes the paths longer than the original ones");
				if (mode == "failure") {
					throw std::runtime_error("injected finalization failure");
				}
				write(copy / "global.ini", "isolated Locations");
			});
		} catch (const std::runtime_error &error) {
			std::cerr << "import failed: " << error.what() << "\n";
			failed = true;
		}
		if (mode == "failure") {
			require(failed && finalized, "finalization failure was not propagated");
			require(!fs::exists(destination), "failed migration exposed partial config");
		} else if (mode == "absent") {
			require(result == ConfigMigrationResult::NoSource && !finalized, "absent source imported");
			require(!fs::exists(destination), "absent source created config");
		} else if (mode == "existing") {
			require(result == ConfigMigrationResult::Existing && !finalized, "existing config imported");
			require(read(destination / "global.ini") == "existing Rust", "existing Rust overwritten");
		} else {
			require(result == ConfigMigrationResult::Imported && finalized, "first run did not import");
			require(!fs::exists(destination / ".sentinel"), "upstream crash sentinel was imported");
			require(read(destination / "user.ini") == "upstream user", "user settings missing");
			if (mode == "custom") {
				require(read(destination / "basic/scenes/chosen.json") == "custom scene",
					"custom root ignored");
				require(!fs::exists(destination / "basic/scenes/original.json"),
					"unselected scenes retained");
			} else if (mode == "empty-custom") {
				require(!fs::exists(destination / "basic/scenes"),
					"empty custom root mixed with defaults");
			} else {
				require(read(destination / "basic/scenes/original.json") == "upstream scene",
					"scene missing");
			}
			if (mode == "cef-singletons") {
				require(read(destination / "plugin_config/obs-browser/Cookies") == "browser cookies",
					"browser settings missing");
				for (const char *name : {"SingletonLock", "SingletonCookie", "SingletonSocket"}) {
					require(fs::symlink_status(destination / "plugin_config/obs-browser" / name)
								.type() == fs::file_type::not_found,
						"CEF runtime link was imported");
				}
			}
			if (mode == "browser-cache") {
				for (const char *cache : caches) {
					require(!fs::exists(destination / profile / *fs::path(cache).begin()),
						"browser cache was imported");
				}
				require(read(destination / profile / "Network/Cookies") == "browser cookies",
					"browser cookies missing");
				require(read(destination / profile / "Local Storage/leveldb/CURRENT") ==
						"browser storage",
					"browser storage missing");
				require(read(destination / "plugin_config/other-plugin/Cache/index") == "other plugin",
					"settings of another plugin missing");
			}
			if (mode == "long-path") {
				require(read(destination / deep) == "deep setting", "setting with a long path missing");
			}
			if (mode == "interrupted") {
				require(!fs::exists(destination / "partial.txt"), "partial copy was imported");
			}
			write(destination / "user.ini", "Rust changed");
		}
		if (mode != "absent") {
			require(read(source / "global.ini") == "upstream global", "upstream global changed");
			require(read(source / "user.ini") == "upstream user", "upstream user changed");
		}
		require(!fs::exists(root / "obs-studio-rust.migration") && !fs::exists(root / "obs-rs.tmp"),
			"migration staging directory left behind");
	} catch (const std::exception &error) {
		std::cerr << error.what() << '\n';
		return 1;
	}
}
