#include "../utility/SourceProfilerResults.hpp"

#include <cstdio>
#include <string>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

static void status_cases()
{
	// An active timed run: seconds left and frames.
	SourceProfilerStatus timed =
		SourceProfilerParseStatus(R"({"active":true,"gpu":false,"frames":120,"seconds_left":6})");
	check(timed.valid, "a status object is valid");
	check(timed.active, "active is read");
	check(!timed.gpu, "gpu is read");
	check(timed.frames == 120, "frames are read");
	check(timed.secondsLeft && *timed.secondsLeft == 6, "seconds_left is read");

	// A run until stopped has no seconds left.
	SourceProfilerStatus open =
		SourceProfilerParseStatus(R"({"active":true,"gpu":true,"frames":5,"seconds_left":null})");
	check(open.valid && open.active && open.gpu, "an open run is active");
	check(!open.secondsLeft, "null seconds_left gives no time left");

	// Before the first run.
	SourceProfilerStatus none =
		SourceProfilerParseStatus(R"({"active":false,"gpu":false,"frames":0,"seconds_left":null})");
	check(none.valid && !none.active && none.frames == 0, "no run yet is valid, not active, 0 frames");

	// Bad data is not valid and turns nothing on.
	SourceProfilerStatus bad = SourceProfilerParseStatus("not json");
	check(!bad.valid && !bad.active, "bad JSON is not valid");
	SourceProfilerStatus nullStatus = SourceProfilerParseStatus(nullptr);
	check(!nullStatus.valid, "no string is not valid");
	SourceProfilerStatus wrongType = SourceProfilerParseStatus(R"({"active":"yes","frames":-1})");
	check(!wrongType.valid, "wrong types are not valid");
}

static const char *results_json = R"({"active":false,"frames":18000,
 "plugins":[
  {"plugin":"distroav","render_avg_ns":1240000,"render_max_ns":41200000,"tick_avg_ns":20000,"late_frames":3},
  {"plugin":"core","render_avg_ns":300000,"render_max_ns":900000,"tick_avg_ns":1000,"late_frames":0}],
 "sources":[
  {"name":"Camera 2","plugin":"distroav","render_avg_ns":1180000,"render_max_ns":41200000,"tick_avg_ns":20000,"late_frames":3,"removed":false},
  {"name":"Text","plugin":"core","render_avg_ns":300000,"render_max_ns":900000,"tick_avg_ns":1000,"late_frames":0,"removed":false},
  {"name":"Camera 1","plugin":"distroav","render_avg_ns":60000,"render_max_ns":70000,"tick_avg_ns":0,"late_frames":0,"removed":true},
  {"name":"Lua clock","plugin":"frontend-tools","render_avg_ns":5000,"render_max_ns":5000,"tick_avg_ns":0,"late_frames":0,"removed":false}]})";

static void results_cases()
{
	std::map<std::string, std::string> names{{"distroav", "DistroAV"}};
	SourceProfilerResults r = SourceProfilerParseResults(results_json, names);
	check(r.valid, "a results object is valid");
	check(!r.active && r.frames == 18000, "active and frames are read");

	// The plugin order of the results stays (highest render time first); a
	// source whose plugin has no line gets one at the end.
	check(r.plugins.size() == 3, "two plugin lines and one from a source");
	if (r.plugins.size() == 3) {
		const SourceProfilerPluginRow &av = r.plugins[0];
		check(av.plugin == "distroav", "first plugin is distroav");
		check(av.displayName == "DistroAV", "a listed module gives its display name");
		check(av.times.renderAvgNs == 1240000 && av.times.renderMaxNs == 41200000 &&
			      av.times.tickAvgNs == 20000 && av.times.lateFrames == 3,
		      "plugin times are read");

		// Sources sit under their plugin, in the order of the results.
		check(av.sources.size() == 2, "distroav has two sources");
		if (av.sources.size() == 2) {
			check(av.sources[0].name == "Camera 2" && !av.sources[0].removed, "first source");
			check(av.sources[0].times.renderAvgNs == 1180000, "source times are read");
			check(av.sources[1].name == "Camera 1" && av.sources[1].removed,
			      "a removed source keeps its line");
		}

		const SourceProfilerPluginRow &core = r.plugins[1];
		check(core.plugin == "core" && core.displayName == "core", "an unlisted plugin shows its name");
		check(core.sources.size() == 1 && core.sources[0].name == "Text", "core has its source");

		const SourceProfilerPluginRow &tools = r.plugins[2];
		check(tools.plugin == "frontend-tools", "the source's plugin gets a line");
		check(tools.times.renderAvgNs == 0 && tools.sources.size() == 1, "that line has no times, one source");
	}

	// No run yet: valid and empty.
	SourceProfilerResults empty =
		SourceProfilerParseResults(R"({"active":false,"frames":0,"plugins":[],"sources":[]})", names);
	check(empty.valid && empty.plugins.empty(), "no run gives no rows");

	// Bad data.
	check(!SourceProfilerParseResults("{", names).valid, "bad JSON is not valid");
	check(!SourceProfilerParseResults(R"({"plugins":{},"sources":[]})", names).valid, "plugins must be a list");
	check(!SourceProfilerParseResults(R"({"active":false,"frames":1,"plugins":[{"plugin":3}],"sources":[]})", names)
		       .valid,
	      "a plugin line needs a name");
}

static void text_cases()
{
	check(SourceProfilerMsText(1240000) == "1.24", "ns to ms with 2 decimals");
	check(SourceProfilerMsText(41200000) == "41.20", "trailing zero kept");
	check(SourceProfilerMsText(0) == "0.00", "zero");
	check(SourceProfilerMsText(1245000) == "1.25", "half rounds up");
	check(SourceProfilerMsText(4999) == "0.00", "below half a hundredth");

	check(SourceProfilerTimeLeftText(252) == "4:12", "minutes and seconds");
	check(SourceProfilerTimeLeftText(5) == "0:05", "seconds padded");
	check(SourceProfilerTimeLeftText(1800) == "30:00", "whole minutes");
	check(SourceProfilerTimeLeftText(3725) == "62:05", "no hours");

	// The duration box: "Until stopped", 1, 5, 10, 30 minutes.
	check(SourceProfilerDurationCount == 5, "five durations");
	check(SourceProfilerDefaultDuration == 2, "5 minutes is the default");
	check(SourceProfilerDurationSeconds(0) == 0, "until stopped is 0");
	check(SourceProfilerDurationSeconds(1) == 60, "1 minute");
	check(SourceProfilerDurationSeconds(2) == 300, "5 minutes");
	check(SourceProfilerDurationSeconds(3) == 600, "10 minutes");
	check(SourceProfilerDurationSeconds(4) == 1800, "30 minutes");
	check(SourceProfilerDurationSeconds(-1) == 300, "out of range gives the default");
	check(SourceProfilerDurationSeconds(5) == 300, "out of range gives the default");
}

int main()
{
	status_cases();
	results_cases();
	text_cases();
	return failures == 0 ? 0 : 1;
}
