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

inline uint32_t SourceProfilerDurationSeconds(int)
{
	return 0;
}

inline SourceProfilerStatus SourceProfilerParseStatus(const char *)
{
	return {};
}

inline SourceProfilerResults SourceProfilerParseResults(const char *, const std::map<std::string, std::string> &)
{
	return {};
}

inline std::string SourceProfilerMsText(uint64_t)
{
	return {};
}

inline std::string SourceProfilerTimeLeftText(uint64_t)
{
	return {};
}
