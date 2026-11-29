#pragma once

/* Plugin Manager -> Performance (#5952): the status and results JSON of a
 * source profiler run (docs/source-profiler.md, #5939) as rows and text for
 * the page. No Qt, no libobs, so a plain test checks it. */

#include <nlohmann/json.hpp>

#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <vector>

struct SourceProfilerStatus {
	bool valid = false;
	bool active = false;
	bool gpu = false;
	uint64_t frames = 0;
	std::optional<uint64_t> secondsLeft;
};

struct SourceProfilerTimes {
	uint64_t renderAvgNs = 0;
	uint64_t renderMaxNs = 0;
	uint64_t tickAvgNs = 0;
	uint64_t lateFrames = 0;
};

struct SourceProfilerSourceRow {
	std::string name;
	bool removed = false;
	SourceProfilerTimes times;
};

struct SourceProfilerPluginRow {
	std::string plugin;
	std::string displayName;
	SourceProfilerTimes times;
	std::vector<SourceProfilerSourceRow> sources;
};

struct SourceProfilerResults {
	bool valid = false;
	bool active = false;
	uint64_t frames = 0;
	std::vector<SourceProfilerPluginRow> plugins;
};

/* The duration box: "Until stopped", 1, 5, 10 and 30 minutes. */
constexpr int SourceProfilerDurationCount = 5;
constexpr int SourceProfilerDefaultDuration = 2;

inline uint32_t SourceProfilerDurationSeconds(int index)
{
	constexpr uint32_t seconds[SourceProfilerDurationCount] = {0, 60, 300, 600, 1800};
	if (index < 0 || index >= SourceProfilerDurationCount) {
		index = SourceProfilerDefaultDuration;
	}
	return seconds[index];
}

namespace source_profiler_results_detail {

inline bool ReadU64(const nlohmann::json &object, const char *key, uint64_t &out)
{
	auto it = object.find(key);
	if (it == object.end() || !it->is_number_unsigned()) {
		return false;
	}
	out = it->get<uint64_t>();
	return true;
}

inline bool ReadBool(const nlohmann::json &object, const char *key, bool &out)
{
	auto it = object.find(key);
	if (it == object.end() || !it->is_boolean()) {
		return false;
	}
	out = it->get<bool>();
	return true;
}

inline bool ReadString(const nlohmann::json &object, const char *key, std::string &out)
{
	auto it = object.find(key);
	if (it == object.end() || !it->is_string()) {
		return false;
	}
	out = it->get<std::string>();
	return true;
}

inline bool ReadTimes(const nlohmann::json &object, SourceProfilerTimes &times)
{
	return ReadU64(object, "render_avg_ns", times.renderAvgNs) &&
	       ReadU64(object, "render_max_ns", times.renderMaxNs) && ReadU64(object, "tick_avg_ns", times.tickAvgNs) &&
	       ReadU64(object, "late_frames", times.lateFrames);
}

inline nlohmann::json Parse(const char *json)
{
	if (!json) {
		return nlohmann::json(nlohmann::json::value_t::discarded);
	}
	return nlohmann::json::parse(json, nullptr, false);
}

} // namespace source_profiler_results_detail

inline SourceProfilerStatus SourceProfilerParseStatus(const char *json)
{
	namespace d = source_profiler_results_detail;
	SourceProfilerStatus status;
	nlohmann::json object = d::Parse(json);
	if (!object.is_object()) {
		return {};
	}

	if (!d::ReadBool(object, "active", status.active) || !d::ReadBool(object, "gpu", status.gpu) ||
	    !d::ReadU64(object, "frames", status.frames)) {
		return {};
	}

	auto left = object.find("seconds_left");
	if (left != object.end() && left->is_number_unsigned()) {
		status.secondsLeft = left->get<uint64_t>();
	} else if (left != object.end() && !left->is_null()) {
		return {};
	}

	status.valid = true;
	return status;
}

inline SourceProfilerResults SourceProfilerParseResults(const char *json,
							const std::map<std::string, std::string> &displayNames)
{
	namespace d = source_profiler_results_detail;
	SourceProfilerResults results;
	nlohmann::json object = d::Parse(json);
	if (!object.is_object()) {
		return {};
	}
	if (!d::ReadBool(object, "active", results.active) || !d::ReadU64(object, "frames", results.frames)) {
		return {};
	}

	auto plugins = object.find("plugins");
	auto sources = object.find("sources");
	if (plugins == object.end() || !plugins->is_array() || sources == object.end() || !sources->is_array()) {
		return {};
	}

	auto addPlugin = [&](const std::string &plugin) -> SourceProfilerPluginRow & {
		SourceProfilerPluginRow row;
		row.plugin = plugin;
		auto name = displayNames.find(plugin);
		row.displayName = name != displayNames.end() && !name->second.empty() ? name->second : plugin;
		results.plugins.push_back(std::move(row));
		return results.plugins.back();
	};
	auto findPlugin = [&](const std::string &plugin) -> SourceProfilerPluginRow * {
		for (SourceProfilerPluginRow &row : results.plugins) {
			if (row.plugin == plugin) {
				return &row;
			}
		}
		return nullptr;
	};

	for (const nlohmann::json &line : *plugins) {
		std::string plugin;
		SourceProfilerTimes times;
		if (!line.is_object() || !d::ReadString(line, "plugin", plugin) || !d::ReadTimes(line, times)) {
			return {};
		}
		addPlugin(plugin).times = times;
	}

	for (const nlohmann::json &line : *sources) {
		SourceProfilerSourceRow source;
		std::string plugin;
		if (!line.is_object() || !d::ReadString(line, "name", source.name) ||
		    !d::ReadString(line, "plugin", plugin) || !d::ReadTimes(line, source.times) ||
		    !d::ReadBool(line, "removed", source.removed)) {
			return {};
		}
		SourceProfilerPluginRow *row = findPlugin(plugin);
		if (!row) {
			row = &addPlugin(plugin);
		}
		row->sources.push_back(std::move(source));
	}

	results.valid = true;
	return results;
}

/* Integer ns as ms with 2 decimals, half up: 1245000 -> "1.25". */
inline std::string SourceProfilerMsText(uint64_t ns)
{
	uint64_t hundredths = ns / 10000 + (ns % 10000 >= 5000 ? 1 : 0);
	std::string fraction = std::to_string(hundredths % 100);
	if (fraction.size() < 2) {
		fraction.insert(0, 1, '0');
	}
	return std::to_string(hundredths / 100) + "." + fraction;
}

/* Whole seconds as m:ss, without hours: 3725 -> "62:05". */
inline std::string SourceProfilerTimeLeftText(uint64_t seconds)
{
	std::string secs = std::to_string(seconds % 60);
	if (secs.size() < 2) {
		secs.insert(0, 1, '0');
	}
	return std::to_string(seconds / 60) + ":" + secs;
}
