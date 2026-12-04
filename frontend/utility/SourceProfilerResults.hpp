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

/* The frame queue of an async video source (#5992). A plugin row has the
 * highest queue and the dropped and refused frames of its sources; the
 * average and the rates are integer thousandths, on source rows only. */
struct SourceProfilerQueue {
	uint64_t avgMilli = 0;
	uint64_t max = 0;
	uint64_t dropped = 0;
	uint64_t refused = 0;
	uint64_t inputFpsMilli = 0;
	uint64_t renderedFpsMilli = 0;
};

/* The audio queue of a source with audio (#5996), in ns. A plugin row has
 * the highest buffered audio of its sources and the sums of the rest; the
 * average is on source rows only. */
struct SourceProfilerAudio {
	uint64_t queuedAvgNs = 0;
	uint64_t queuedMaxNs = 0;
	uint64_t bufferingNs = 0;
	uint64_t droppedNs = 0;
	uint64_t restarts = 0;
};

/* The time in an audio filter's filter_audio (#6015): per frame and the
 * slowest call in ns, and the calls. A plugin row has the sums of its
 * filters and the slowest call. */
struct SourceProfilerAudioFilter {
	uint64_t ns = 0;
	uint64_t maxNs = 0;
	uint64_t calls = 0;
};

/* The time in encode calls (#6046): per frame and the slowest call in ns,
 * and the calls. A plugin row has the sums of its encoders and the slowest
 * call. */
struct SourceProfilerEncode {
	uint64_t ns = 0;
	uint64_t maxNs = 0;
	uint64_t calls = 0;
};

/* The GPU resources made through libobs (#6087): bytes and resources live
 * at the end of the run, the highest live bytes during it, and the creates
 * and destroys in it. A plugin row has the sums of its sources. */
struct SourceProfilerGpuMemory {
	uint64_t bytes = 0;
	uint64_t peakBytes = 0;
	uint64_t resources = 0;
	uint64_t creates = 0;
	uint64_t destroys = 0;
};

struct SourceProfilerTimes {
	uint64_t renderAvgNs = 0;
	uint64_t renderMaxNs = 0;
	uint64_t tickAvgNs = 0;
	uint64_t lateFrames = 0;
	/* GPU self time (#5957): only on a row with GPU frames. */
	std::optional<uint64_t> gpuAvgNs;
	std::optional<uint64_t> gpuMaxNs;
	/* Only on a row of an async video source, or its plugin's. */
	std::optional<SourceProfilerQueue> queue;
	/* Only on a row of a source with audio, or its plugin's. */
	std::optional<SourceProfilerAudio> audio;
	/* Only on a row of an audio filter, or its plugin's. */
	std::optional<SourceProfilerAudioFilter> audioFilter;
	/* Only on an encoder's row, or its plugin's. */
	std::optional<SourceProfilerEncode> encode;
	/* The time in an output's data calls (#6057), as the encode time: only
	 * on an output's row, or its plugin's. */
	std::optional<SourceProfilerEncode> output;
	/* The time in update and get_properties calls (#6085): over the run,
	 * not per frame, the slowest call and the calls; only on a settings
	 * row, or its plugin's, and only for a callback with calls. */
	std::optional<SourceProfilerEncode> update;
	std::optional<SourceProfilerEncode> properties;
	/* GPU memory (#6087): only on a row with GPU resources in the run, or
	 * its plugin's. */
	std::optional<SourceProfilerGpuMemory> gpuMemory;
};

/* A source's row, or an encoder's (#6046), under its plugin */
struct SourceProfilerSourceRow {
	std::string name;
	bool removed = false;
	/* An encoder's row: its times have only the encode time. */
	bool encoder = false;
	bool video = false;
	/* An output's row (#6057): its times have only the output time. */
	bool output = false;
	bool encoded = false;
	/* A settings row (#6085): its times have only the settings time; kind
	 * is "source", "encoder" or "output". */
	bool settings = false;
	std::string kind;
	/* A source with GPU memory but no other values in the run (#6087):
	 * its times have only the GPU memory. */
	bool gpuMemoryOnly = false;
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
	/* A row has GPU time: the page shows the GPU column. */
	bool hasGpu = false;
	/* A row has a frame queue: the page shows the queue columns. */
	bool hasQueue = false;
	/* A row has an audio queue: the page shows the audio columns. */
	bool hasAudio = false;
	/* A row has audio filter time: the page shows the audio filter column. */
	bool hasAudioFilter = false;
	/* A row has encode time: the page shows the encode column. */
	bool hasEncode = false;
	/* A row has output time: the page shows the output column. */
	bool hasOutput = false;
	/* A row has settings time: the page shows the settings column. */
	bool hasSettings = false;
	/* A row has GPU memory: the page shows the GPU memory column. */
	bool hasGpuMemory = false;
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

/* GPU self time (#5957): both fields or none. */
inline bool ReadGpu(const nlohmann::json &object, SourceProfilerTimes &times)
{
	const bool hasAvg = object.contains("gpu_render_avg_ns");
	if (hasAvg != object.contains("gpu_render_max_ns")) {
		return false;
	}
	if (!hasAvg) {
		return true;
	}
	uint64_t avg = 0;
	uint64_t max = 0;
	if (!ReadU64(object, "gpu_render_avg_ns", avg) || !ReadU64(object, "gpu_render_max_ns", max)) {
		return false;
	}
	times.gpuAvgNs = avg;
	times.gpuMaxNs = max;
	return true;
}

/* The frame queue (#5992): all its fields or none. A plugin row has the
 * highest queue and the dropped and refused frames; a source row also the
 * average and the rates. */
inline bool ReadQueue(const nlohmann::json &object, bool sourceRow, SourceProfilerTimes &times)
{
	const char *keys[] = {"queue_max",       "dropped_frames",  "refused_frames",
			      "queue_avg_milli", "input_fps_milli", "rendered_fps_milli"};
	const size_t count = sourceRow ? 6 : 3;
	size_t present = 0;
	for (size_t i = 0; i < count; i++) {
		if (object.contains(keys[i])) {
			present++;
		}
	}
	if (present == 0) {
		return true;
	}
	SourceProfilerQueue queue;
	uint64_t *values[] = {&queue.max,      &queue.dropped,       &queue.refused,
			      &queue.avgMilli, &queue.inputFpsMilli, &queue.renderedFpsMilli};
	for (size_t i = 0; i < count; i++) {
		if (!ReadU64(object, keys[i], *values[i])) {
			return false;
		}
	}
	times.queue = queue;
	return true;
}

/* The audio queue (#5996): all its fields or none. A source row also has
 * the average buffered audio. */
inline bool ReadAudio(const nlohmann::json &object, bool sourceRow, SourceProfilerTimes &times)
{
	const char *keys[] = {"audio_queued_max_ns", "audio_buffering_added_ns", "audio_dropped_ns", "audio_restarts",
			      "audio_queued_avg_ns"};
	const size_t count = sourceRow ? 5 : 4;
	size_t present = 0;
	for (size_t i = 0; i < count; i++) {
		if (object.contains(keys[i])) {
			present++;
		}
	}
	if (present == 0) {
		return true;
	}
	SourceProfilerAudio audio;
	uint64_t *values[] = {&audio.queuedMaxNs, &audio.bufferingNs, &audio.droppedNs, &audio.restarts,
			      &audio.queuedAvgNs};
	for (size_t i = 0; i < count; i++) {
		if (!ReadU64(object, keys[i], *values[i])) {
			return false;
		}
	}
	times.audio = audio;
	return true;
}

/* The audio filter time (#6015): all its fields or none, on plugin and
 * source rows alike. */
inline bool ReadAudioFilter(const nlohmann::json &object, SourceProfilerTimes &times)
{
	const char *keys[] = {"audio_filter_ns", "audio_filter_max_ns", "audio_filter_calls"};
	size_t present = 0;
	for (const char *key : keys) {
		if (object.contains(key)) {
			present++;
		}
	}
	if (present == 0) {
		return true;
	}
	SourceProfilerAudioFilter filter;
	uint64_t *values[] = {&filter.ns, &filter.maxNs, &filter.calls};
	for (size_t i = 0; i < 3; i++) {
		if (!ReadU64(object, keys[i], *values[i])) {
			return false;
		}
	}
	times.audioFilter = filter;
	return true;
}

/* A time of counted calls, the encode time (#6046) or the output time
 * (#6057): all its fields (<prefix>_ns, _max_ns, _calls) or none, on plugin
 * and object rows alike. */
inline bool ReadCalls(const nlohmann::json &object, const char *prefix, std::optional<SourceProfilerEncode> &out)
{
	const std::string base{prefix};
	const std::string keys[] = {base + "_ns", base + "_max_ns", base + "_calls"};
	size_t present = 0;
	for (const std::string &key : keys) {
		if (object.contains(key)) {
			present++;
		}
	}
	if (present == 0) {
		return true;
	}
	SourceProfilerEncode calls;
	uint64_t *values[] = {&calls.ns, &calls.maxNs, &calls.calls};
	for (size_t i = 0; i < 3; i++) {
		if (!ReadU64(object, keys[i].c_str(), *values[i])) {
			return false;
		}
	}
	out = calls;
	return true;
}

inline bool ReadEncode(const nlohmann::json &object, SourceProfilerTimes &times)
{
	return ReadCalls(object, "encode", times.encode);
}

inline bool ReadOutput(const nlohmann::json &object, SourceProfilerTimes &times)
{
	return ReadCalls(object, "output", times.output);
}

/* The settings time (#6085) of a plugin row: each callback's fields only
 * when it had calls. */
inline bool ReadSettings(const nlohmann::json &object, SourceProfilerTimes &times)
{
	return ReadCalls(object, "update", times.update) && ReadCalls(object, "properties", times.properties);
}

/* GPU memory (#6087): the five fields after `prefix`, all or none. */
inline bool ReadGpuMemory(const nlohmann::json &object, const std::string &prefix,
			  std::optional<SourceProfilerGpuMemory> &out)
{
	const char *names[] = {"bytes", "peak_bytes", "resources", "creates", "destroys"};
	size_t present = 0;
	for (const char *name : names) {
		if (object.contains(prefix + name)) {
			present++;
		}
	}
	if (present == 0) {
		return true;
	}
	SourceProfilerGpuMemory memory;
	if (present != 5 || !ReadU64(object, (prefix + "bytes").c_str(), memory.bytes) ||
	    !ReadU64(object, (prefix + "peak_bytes").c_str(), memory.peakBytes) ||
	    !ReadU64(object, (prefix + "resources").c_str(), memory.resources) ||
	    !ReadU64(object, (prefix + "creates").c_str(), memory.creates) ||
	    !ReadU64(object, (prefix + "destroys").c_str(), memory.destroys)) {
		return false;
	}
	out = memory;
	return true;
}

inline bool ReadTimes(const nlohmann::json &object, SourceProfilerTimes &times)
{
	return ReadU64(object, "render_avg_ns", times.renderAvgNs) &&
	       ReadU64(object, "render_max_ns", times.renderMaxNs) && ReadU64(object, "tick_avg_ns", times.tickAvgNs) &&
	       ReadU64(object, "late_frames", times.lateFrames) && ReadGpu(object, times);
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

namespace source_profiler_results_detail {

/* The plugin's row, added at the end with its display name when it has none. */
inline SourceProfilerPluginRow &PluginRow(SourceProfilerResults &results, const std::string &plugin,
					  const std::map<std::string, std::string> &displayNames)
{
	for (SourceProfilerPluginRow &row : results.plugins) {
		if (row.plugin == plugin) {
			return row;
		}
	}
	SourceProfilerPluginRow row;
	row.plugin = plugin;
	auto name = displayNames.find(plugin);
	row.displayName = name != displayNames.end() && !name->second.empty() ? name->second : plugin;
	results.plugins.push_back(std::move(row));
	return results.plugins.back();
}

inline bool ReadPluginLines(const nlohmann::json &lines, SourceProfilerResults &results,
			    const std::map<std::string, std::string> &displayNames)
{
	for (const nlohmann::json &line : lines) {
		std::string plugin;
		SourceProfilerTimes times;
		if (!line.is_object() || !ReadString(line, "plugin", plugin) || !ReadTimes(line, times) ||
		    !ReadQueue(line, false, times) || !ReadAudio(line, false, times) || !ReadAudioFilter(line, times) ||
		    !ReadEncode(line, times) || !ReadOutput(line, times) || !ReadSettings(line, times) ||
		    !ReadGpuMemory(line, "gpu_mem_", times.gpuMemory)) {
			return false;
		}
		results.hasGpuMemory = results.hasGpuMemory || times.gpuMemory.has_value();
		results.hasGpu = results.hasGpu || times.gpuAvgNs.has_value();
		results.hasQueue = results.hasQueue || times.queue.has_value();
		results.hasAudio = results.hasAudio || times.audio.has_value();
		results.hasAudioFilter = results.hasAudioFilter || times.audioFilter.has_value();
		results.hasEncode = results.hasEncode || times.encode.has_value();
		results.hasOutput = results.hasOutput || times.output.has_value();
		results.hasSettings = results.hasSettings || times.update.has_value() || times.properties.has_value();
		PluginRow(results, plugin, displayNames).times = times;
	}
	return true;
}

inline bool ReadSourceLines(const nlohmann::json &lines, SourceProfilerResults &results,
			    const std::map<std::string, std::string> &displayNames)
{
	for (const nlohmann::json &line : lines) {
		SourceProfilerSourceRow source;
		std::string plugin;
		if (!line.is_object() || !ReadString(line, "name", source.name) ||
		    !ReadString(line, "plugin", plugin) || !ReadTimes(line, source.times) ||
		    !ReadQueue(line, true, source.times) || !ReadAudio(line, true, source.times) ||
		    !ReadAudioFilter(line, source.times) || !ReadBool(line, "removed", source.removed)) {
			return false;
		}
		results.hasGpu = results.hasGpu || source.times.gpuAvgNs.has_value();
		results.hasQueue = results.hasQueue || source.times.queue.has_value();
		results.hasAudio = results.hasAudio || source.times.audio.has_value();
		results.hasAudioFilter = results.hasAudioFilter || source.times.audioFilter.has_value();
		PluginRow(results, plugin, displayNames).sources.push_back(std::move(source));
	}
	return true;
}

/* The encoders (#6046) or the outputs (#6057), each a row under its plugin
 * with only its time: name, plugin, type (video or audio; raw or encoded),
 * the time fields and removed, all required. */
inline bool ReadCallLines(const nlohmann::json &lines, bool encoders, SourceProfilerResults &results,
			  const std::map<std::string, std::string> &displayNames)
{
	const char *prefix = encoders ? "encode" : "output";
	const char *flagType = encoders ? "video" : "encoded";
	const char *otherType = encoders ? "audio" : "raw";
	for (const nlohmann::json &line : lines) {
		SourceProfilerSourceRow row;
		std::string plugin;
		std::string type;
		std::optional<SourceProfilerEncode> &time = encoders ? row.times.encode : row.times.output;
		if (!line.is_object() || !ReadString(line, "name", row.name) || !ReadString(line, "plugin", plugin) ||
		    !ReadString(line, "type", type) || (type != flagType && type != otherType) ||
		    !line.contains(std::string{prefix} + "_calls") || !ReadCalls(line, prefix, time) ||
		    !ReadBool(line, "removed", row.removed)) {
			return false;
		}
		if (encoders) {
			row.encoder = true;
			row.video = type == flagType;
			results.hasEncode = true;
		} else {
			row.output = true;
			row.encoded = type == flagType;
			results.hasOutput = true;
		}
		PluginRow(results, plugin, displayNames).sources.push_back(std::move(row));
	}
	return true;
}

/* The objects with settings calls (#6085), each a row under its plugin with
 * only its settings time: name, plugin, type (source, encoder or output)
 * and both callbacks' fields, all required; a callback without calls has
 * no time on the row. */
inline bool ReadSettingsLines(const nlohmann::json &lines, SourceProfilerResults &results,
			      const std::map<std::string, std::string> &displayNames)
{
	for (const nlohmann::json &line : lines) {
		SourceProfilerSourceRow row;
		std::string plugin;
		if (!line.is_object() || !ReadString(line, "name", row.name) || !ReadString(line, "plugin", plugin) ||
		    !ReadString(line, "type", row.kind) ||
		    (row.kind != "source" && row.kind != "encoder" && row.kind != "output") ||
		    !line.contains("update_calls") || !line.contains("properties_calls") ||
		    !ReadSettings(line, row.times)) {
			return false;
		}
		if (row.times.update && !row.times.update->calls) {
			row.times.update.reset();
		}
		if (row.times.properties && !row.times.properties->calls) {
			row.times.properties.reset();
		}
		row.settings = true;
		results.hasSettings = true;
		PluginRow(results, plugin, displayNames).sources.push_back(std::move(row));
	}
	return true;
}

/* The sources with GPU memory in the run (#6087): name, plugin, the five
 * values and removed, all required. Each goes on its source's row under
 * its plugin, or a row of its own when the run has no other values of
 * it. */
inline bool ReadGpuMemoryLines(const nlohmann::json &lines, SourceProfilerResults &results,
			       const std::map<std::string, std::string> &displayNames)
{
	for (const nlohmann::json &line : lines) {
		std::string name;
		std::string plugin;
		std::optional<SourceProfilerGpuMemory> memory;
		bool removed = false;
		if (!line.is_object() || !ReadString(line, "name", name) || !ReadString(line, "plugin", plugin) ||
		    !line.contains("bytes") || !ReadGpuMemory(line, "", memory) ||
		    !ReadBool(line, "removed", removed)) {
			return false;
		}
		results.hasGpuMemory = true;
		SourceProfilerPluginRow &row = PluginRow(results, plugin, displayNames);
		SourceProfilerSourceRow *source = nullptr;
		for (SourceProfilerSourceRow &candidate : row.sources) {
			if (candidate.name == name && !candidate.encoder && !candidate.output && !candidate.settings &&
			    !candidate.times.gpuMemory) {
				source = &candidate;
				break;
			}
		}
		if (!source) {
			SourceProfilerSourceRow own;
			own.name = name;
			own.gpuMemoryOnly = true;
			row.sources.push_back(std::move(own));
			source = &row.sources.back();
		}
		source->removed = source->removed || removed;
		source->times.gpuMemory = memory;
	}
	return true;
}

/* The slowest settings call of a row (#6085), update or get_properties */
inline uint64_t SettingsMaxNs(const SourceProfilerTimes &times)
{
	const uint64_t update = times.update ? times.update->maxNs : 0;
	const uint64_t properties = times.properties ? times.properties->maxNs : 0;
	return update > properties ? update : properties;
}

inline bool IsArray(const nlohmann::json &object, const char *key)
{
	auto it = object.find(key);
	return it != object.end() && it->is_array();
}

/* The lists that are there only when an object had something to report:
 * encoders (#6046) and outputs (#6057) with calls, settings rows (#6085)
 * with a call, GPU memory (#6087) with a resource. Absent is fine; present
 * must be a valid list. */
inline bool ReadOptionalLists(const nlohmann::json &object, SourceProfilerResults &results,
			      const std::map<std::string, std::string> &displayNames)
{
	if (object.contains("encoders") &&
	    (!IsArray(object, "encoders") || !ReadCallLines(object["encoders"], true, results, displayNames))) {
		return false;
	}
	if (object.contains("outputs") &&
	    (!IsArray(object, "outputs") || !ReadCallLines(object["outputs"], false, results, displayNames))) {
		return false;
	}
	if (object.contains("settings") &&
	    (!IsArray(object, "settings") || !ReadSettingsLines(object["settings"], results, displayNames))) {
		return false;
	}
	return !object.contains("gpu_memory") ||
	       (IsArray(object, "gpu_memory") && ReadGpuMemoryLines(object["gpu_memory"], results, displayNames));
}

} // namespace source_profiler_results_detail

inline SourceProfilerResults SourceProfilerParseResults(const char *json,
							const std::map<std::string, std::string> &displayNames)
{
	namespace d = source_profiler_results_detail;
	SourceProfilerResults results;
	nlohmann::json object = d::Parse(json);
	if (!object.is_object() || !d::ReadBool(object, "active", results.active) ||
	    !d::ReadU64(object, "frames", results.frames) || !d::IsArray(object, "plugins") ||
	    !d::IsArray(object, "sources")) {
		return {};
	}
	if (!d::ReadPluginLines(object["plugins"], results, displayNames) ||
	    !d::ReadSourceLines(object["sources"], results, displayNames)) {
		return {};
	}
	if (!d::ReadOptionalLists(object, results, displayNames)) {
		return {};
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

/* Bytes as MB (1,000,000 bytes) with 2 decimals, rounded down as the exit
 * totals' "gpu memory" part (#6087): 1048576 -> "1.04". */
inline std::string SourceProfilerMbText(uint64_t bytes)
{
	const uint64_t hundredths = bytes / 10000;
	std::string fraction = std::to_string(hundredths % 100);
	if (fraction.size() < 2) {
		fraction.insert(0, 1, '0');
	}
	return std::to_string(hundredths / 100) + "." + fraction;
}

/* Integer thousandths with 2 decimals, half up: 59940 -> "59.94". */
inline std::string SourceProfilerMilliText(uint64_t milli)
{
	uint64_t hundredths = milli / 10 + (milli % 10 >= 5 ? 1 : 0);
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
