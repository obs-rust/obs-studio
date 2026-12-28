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
 * This keeps the newest configs that are no longer current, and frees them
 * with itself. OBSApp owns it, so that is after obs_shutdown() has stopped
 * the plugins. UI thread only. */
class ReplacedConfigs {
	std::deque<ConfigFile> configs;

public:
	/* A user can switch profiles for weeks (a macro, a stream deck), so not
	 * every config is kept until OBS quits. A config takes up to about
	 * 130 KB, so these take up to about 8 MB. A request would have to last
	 * for this many profile switches to lose its config. */
	static constexpr std::size_t limit = 64;

	void Keep(ConfigFile &&config)
	{
		if (!config) {
			return;
		}
		configs.emplace_back(std::move(config));
		if (configs.size() > limit) {
			configs.pop_front();
		}
	}

	/* Makes `next` the current config and keeps the one it replaces. */
	void Replace(ConfigFile &current, ConfigFile &&next)
	{
		ConfigFile replaced(std::move(next));
		current.Swap(replaced);
		Keep(std::move(replaced));
	}
};
