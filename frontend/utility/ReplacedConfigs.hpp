#pragma once

#include <util/util.hpp>

#include <cstddef>
#include <deque>
#include <utility>

/* obs_frontend_get_profile_config() hands plugins the bare pointer of the
 * current profile's config. Nothing tells OBS when a plugin is done with it:
 * a request thread of obs-websocket may still write to it while the UI thread
 * activates another profile (#7901) or closes the main window (#7879).
 *
 * This holds the configs that are no longer current. UI thread only. */
class ReplacedConfigs {
	std::deque<ConfigFile> configs;

public:
	/* A user can switch profiles for weeks (a macro, a stream deck), so not
	 * every config is kept until OBS quits. A config takes up to about
	 * 130 KB. */
	static constexpr std::size_t limit = 64;

	void Keep(ConfigFile &&config) { configs.emplace_back(std::move(config)); }

	/* Makes `next` the current config. */
	void Replace(ConfigFile &current, ConfigFile &&next)
	{
		ConfigFile replaced(std::move(next));
		current.Swap(replaced);
	}
};
