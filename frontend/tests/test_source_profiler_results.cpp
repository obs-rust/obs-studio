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

static const char *gpu_json = R"({"active":true,"frames":4,
 "plugins":[
  {"plugin":"distroav","render_avg_ns":2000000,"render_max_ns":3000000,"gpu_render_avg_ns":1500000,"gpu_render_max_ns":2500000,"tick_avg_ns":100000,"late_frames":0},
  {"plugin":"core","render_avg_ns":5,"render_max_ns":5,"tick_avg_ns":5,"late_frames":0}],
 "sources":[
  {"name":"Camera 2","plugin":"distroav","render_avg_ns":2000000,"render_max_ns":3000000,"gpu_render_avg_ns":1500000,"gpu_render_max_ns":2500000,"tick_avg_ns":100000,"late_frames":0,"removed":false}]})";

static void gpu_cases()
{
	std::map<std::string, std::string> names;
	// GPU time (#5957) on the rows that have it.
	SourceProfilerResults r = SourceProfilerParseResults(gpu_json, names);
	check(r.valid, "results with GPU time are valid");
	check(r.hasGpu, "a row with GPU time shows the GPU column");
	if (r.plugins.size() == 2) {
		const SourceProfilerTimes &av = r.plugins[0].times;
		check(av.gpuAvgNs && *av.gpuAvgNs == 1500000, "the plugin's GPU average is read");
		check(av.gpuMaxNs && *av.gpuMaxNs == 2500000, "the plugin's GPU maximum is read");
		check(!r.plugins[1].times.gpuAvgNs && !r.plugins[1].times.gpuMaxNs, "a row without GPU time has none");
		check(r.plugins[0].sources.size() == 1 && r.plugins[0].sources[0].times.gpuAvgNs &&
			      *r.plugins[0].sources[0].times.gpuAvgNs == 1500000,
		      "the source's GPU average is read");
	} else {
		check(false, "two plugins");
	}

	// Without GPU time anywhere the column is hidden.
	SourceProfilerResults cpu = SourceProfilerParseResults(results_json, names);
	check(cpu.valid && !cpu.hasGpu, "results without GPU time hide the column");

	// One GPU field without the other, or a wrong type, is not valid.
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[{"plugin":"a","render_avg_ns":1,"render_max_ns":1,"gpu_render_avg_ns":1,"tick_avg_ns":1,"late_frames":0}],"sources":[]})",
		       names)
		       .valid,
	      "both GPU fields or none");
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[{"plugin":"a","render_avg_ns":1,"render_max_ns":1,"gpu_render_avg_ns":"1","gpu_render_max_ns":1,"tick_avg_ns":1,"late_frames":0}],"sources":[]})",
		       names)
		       .valid,
	      "GPU fields are numbers");
}

static const char *queue_json = R"({"active":false,"frames":3,
 "plugins":[
  {"plugin":"distroav","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"queue_max":4,"dropped_frames":3,"refused_frames":1},
  {"plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0}],
 "sources":[
  {"name":"Cam","plugin":"distroav","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"queue_avg_milli":2333,"queue_max":4,"dropped_frames":3,"refused_frames":1,"input_fps_milli":60000,"rendered_fps_milli":20000,"removed":false},
  {"name":"Text","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"removed":false}]})";

static void queue_cases()
{
	std::map<std::string, std::string> names;
	// The frame queue (#5992) on the rows of async sources.
	SourceProfilerResults r = SourceProfilerParseResults(queue_json, names);
	check(r.valid, "results with a frame queue are valid");
	check(r.hasQueue, "a row with a frame queue shows the queue columns");
	if (r.plugins.size() == 2 && r.plugins[0].sources.size() == 1 && r.plugins[1].sources.size() == 1) {
		const auto &plugin = r.plugins[0].times.queue;
		check(plugin && plugin->max == 4 && plugin->dropped == 3 && plugin->refused == 1,
		      "the plugin's queue is read");
		const auto &source = r.plugins[0].sources[0].times.queue;
		check(source && source->avgMilli == 2333 && source->max == 4 && source->dropped == 3 &&
			      source->refused == 1 && source->inputFpsMilli == 60000 &&
			      source->renderedFpsMilli == 20000,
		      "the source's queue is read");
		check(!r.plugins[1].times.queue && !r.plugins[1].sources[0].times.queue,
		      "rows without a frame queue have none");
	} else {
		check(false, "two plugins with one source each");
	}

	SourceProfilerResults cpu = SourceProfilerParseResults(results_json, names);
	check(cpu.valid && !cpu.hasQueue, "results without a frame queue hide the columns");

	// A source row with only some queue fields is not valid.
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[],"sources":[{"name":"a","plugin":"p","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"queue_max":2,"removed":false}]})",
		       names)
		       .valid,
	      "all queue fields or none");
}

static const char *audio_json = R"({"active":false,"frames":3,
 "plugins":[
  {"plugin":"linux-alsa","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":1,"late_frames":0,"audio_queued_max_ns":20000000,"audio_buffering_added_ns":30000000,"audio_dropped_ns":12000000,"audio_restarts":1},
  {"plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0}],
 "sources":[
  {"name":"Mic","plugin":"linux-alsa","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":1,"late_frames":0,"audio_queued_avg_ns":11666666,"audio_queued_max_ns":20000000,"audio_buffering_added_ns":30000000,"audio_dropped_ns":12000000,"audio_restarts":1,"removed":false},
  {"name":"Text","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"removed":false}]})";

static void audio_cases()
{
	std::map<std::string, std::string> names;
	// The audio queue (#5996) on the rows of sources with audio.
	SourceProfilerResults r = SourceProfilerParseResults(audio_json, names);
	check(r.valid, "results with an audio queue are valid");
	check(r.hasAudio, "a row with an audio queue shows the audio columns");
	if (r.plugins.size() == 2 && r.plugins[0].sources.size() == 1 && r.plugins[1].sources.size() == 1) {
		const auto &plugin = r.plugins[0].times.audio;
		check(plugin && plugin->queuedMaxNs == 20000000 && plugin->bufferingNs == 30000000 &&
			      plugin->droppedNs == 12000000 && plugin->restarts == 1,
		      "the plugin's audio queue is read");
		const auto &source = r.plugins[0].sources[0].times.audio;
		check(source && source->queuedAvgNs == 11666666 && source->queuedMaxNs == 20000000,
		      "the source's audio queue is read");
		check(!r.plugins[1].times.audio && !r.plugins[1].sources[0].times.audio,
		      "rows without audio have no audio queue");
	} else {
		check(false, "two plugins with one source each");
	}

	SourceProfilerResults none = SourceProfilerParseResults(results_json, names);
	check(none.valid && !none.hasAudio, "results without audio hide the audio columns");

	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[{"plugin":"p","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"audio_restarts":2}],"sources":[]})",
		       names)
		       .valid,
	      "all audio fields or none");
}

static const char *audio_filter_json = R"({"active":false,"frames":3,
 "plugins":[
  {"plugin":"obs-filters","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":1,"late_frames":0,"audio_filter_ns":1333333,"audio_filter_max_ns":400000,"audio_filter_calls":30},
  {"plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0}],
 "sources":[
  {"name":"Noise Suppression","plugin":"obs-filters","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":1,"late_frames":0,"audio_filter_ns":833333,"audio_filter_max_ns":300000,"audio_filter_calls":20,"removed":false},
  {"name":"Text","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"removed":false}]})";

static void audio_filter_cases()
{
	std::map<std::string, std::string> names;
	// The audio filter time (#6015) on the rows of audio filters.
	SourceProfilerResults r = SourceProfilerParseResults(audio_filter_json, names);
	check(r.valid, "results with audio filter time are valid");
	check(r.hasAudioFilter, "a row with audio filter time shows the audio filter column");
	if (r.plugins.size() == 2 && r.plugins[0].sources.size() == 1 && r.plugins[1].sources.size() == 1) {
		const auto &plugin = r.plugins[0].times.audioFilter;
		check(plugin && plugin->ns == 1333333 && plugin->maxNs == 400000 && plugin->calls == 30,
		      "the plugin's audio filter time is read");
		const auto &source = r.plugins[0].sources[0].times.audioFilter;
		check(source && source->ns == 833333 && source->maxNs == 300000 && source->calls == 20,
		      "the filter's audio filter time is read");
		check(!r.plugins[1].times.audioFilter && !r.plugins[1].sources[0].times.audioFilter,
		      "rows without an audio filter have no audio filter time");
	} else {
		check(false, "two plugins with one source each");
	}

	SourceProfilerResults none = SourceProfilerParseResults(results_json, names);
	check(none.valid && !none.hasAudioFilter, "results without audio filters hide the audio filter column");

	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[{"plugin":"p","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"audio_filter_calls":2}],"sources":[]})",
		       names)
		       .valid,
	      "all audio filter fields or none");
}

static const char *encoder_json = R"({"active":false,"frames":3,
 "plugins":[
  {"plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0},
  {"plugin":"obs-x264","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":0,"late_frames":0,"encode_ns":833333,"encode_max_ns":300000,"encode_calls":20}],
 "sources":[
  {"name":"Scene","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"removed":false}],
 "encoders":[
  {"name":"Video","plugin":"obs-x264","type":"video","encode_ns":833333,"encode_max_ns":300000,"encode_calls":20,"removed":false},
  {"name":"Audio","plugin":"obs-ffmpeg","type":"audio","encode_ns":500000,"encode_max_ns":400000,"encode_calls":10,"removed":true}]})";

static void encoder_cases()
{
	std::map<std::string, std::string> names;
	// The encoder time (#6046) on plugin rows and the encoders' rows.
	SourceProfilerResults r = SourceProfilerParseResults(encoder_json, names);
	check(r.valid, "results with encoders are valid");
	check(r.hasEncode, "a row with encode time shows the encode column");
	if (r.plugins.size() == 3 && r.plugins[1].sources.size() == 1 && r.plugins[2].sources.size() == 1) {
		check(!r.plugins[0].times.encode, "a plugin without encoders has no encode time");
		const auto &x264 = r.plugins[1];
		check(x264.times.encode && x264.times.encode->ns == 833333 && x264.times.encode->maxNs == 300000 &&
			      x264.times.encode->calls == 20,
		      "the plugin's encode time is read");
		const auto &video = x264.sources[0];
		check(video.encoder && video.video && !video.removed && video.name == "Video",
		      "a video encoder is a row under its plugin");
		check(video.times.encode && video.times.encode->ns == 833333 && video.times.encode->calls == 20,
		      "the encoder's encode time is read");
		const auto &audio = r.plugins[2];
		check(audio.plugin == "obs-ffmpeg" && audio.sources[0].encoder && !audio.sources[0].video &&
			      audio.sources[0].removed,
		      "an audio encoder of a plugin without a line gets the plugin's row, removed kept");
	} else {
		check(false, "three plugins, the encoders under theirs");
	}

	SourceProfilerResults none = SourceProfilerParseResults(results_json, names);
	check(none.valid && !none.hasEncode, "results without encoders hide the encode column");

	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[{"plugin":"p","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"encode_calls":2}],"sources":[]})",
		       names)
		       .valid,
	      "all encode fields or none");
	check(!SourceProfilerParseResults(R"({"active":false,"frames":1,"plugins":[],"sources":[],"encoders":{}})",
					  names)
		       .valid,
	      "encoders is a list");
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[],"sources":[],"encoders":[{"name":"V","plugin":"p","type":"video","encode_ns":1,"encode_max_ns":1,"removed":false}]})",
		       names)
		       .valid,
	      "an encoder row has all its fields");
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[],"sources":[],"encoders":[{"name":"V","plugin":"p","type":"subtitle","encode_ns":1,"encode_max_ns":1,"encode_calls":1,"removed":false}]})",
		       names)
		       .valid,
	      "an encoder is video or audio");
}

static const char *output_json = R"({"active":false,"frames":3,
 "plugins":[
  {"plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0},
  {"plugin":"obs-avip","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":0,"late_frames":0,"output_ns":833333,"output_max_ns":300000,"output_calls":20}],
 "sources":[
  {"name":"Scene","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"removed":false}],
 "outputs":[
  {"name":"NDI","plugin":"obs-avip","type":"raw","output_ns":833333,"output_max_ns":300000,"output_calls":20,"removed":false},
  {"name":"Recording","plugin":"obs-ffmpeg","type":"encoded","output_ns":500000,"output_max_ns":400000,"output_calls":10,"removed":true}]})";

static void output_cases()
{
	std::map<std::string, std::string> names;
	// The output time (#6057) on plugin rows and the outputs' rows.
	SourceProfilerResults r = SourceProfilerParseResults(output_json, names);
	check(r.valid, "results with outputs are valid");
	check(r.hasOutput, "a row with output time shows the output column");
	check(!r.hasEncode, "output time is not encode time");
	if (r.plugins.size() == 3 && r.plugins[1].sources.size() == 1 && r.plugins[2].sources.size() == 1) {
		check(!r.plugins[0].times.output, "a plugin without outputs has no output time");
		const auto &avip = r.plugins[1];
		check(avip.times.output && avip.times.output->ns == 833333 && avip.times.output->maxNs == 300000 &&
			      avip.times.output->calls == 20,
		      "the plugin's output time is read");
		const auto &ndi = avip.sources[0];
		check(ndi.output && !ndi.encoded && !ndi.encoder && !ndi.removed && ndi.name == "NDI",
		      "a raw output is a row under its plugin");
		check(ndi.times.output && ndi.times.output->ns == 833333 && ndi.times.output->calls == 20,
		      "the output's output time is read");
		const auto &rec = r.plugins[2];
		check(rec.plugin == "obs-ffmpeg" && rec.sources[0].output && rec.sources[0].encoded &&
			      rec.sources[0].removed,
		      "an encoded output of a plugin without a line gets the plugin's row, removed kept");
	} else {
		check(false, "three plugins, the outputs under theirs");
	}

	SourceProfilerResults none = SourceProfilerParseResults(results_json, names);
	check(none.valid && !none.hasOutput, "results without outputs hide the output column");

	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[{"plugin":"p","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"output_calls":2}],"sources":[]})",
		       names)
		       .valid,
	      "all output fields or none");
	check(!SourceProfilerParseResults(R"({"active":false,"frames":1,"plugins":[],"sources":[],"outputs":{}})",
					  names)
		       .valid,
	      "outputs is a list");
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[],"sources":[],"outputs":[{"name":"O","plugin":"p","type":"video","output_ns":1,"output_max_ns":1,"output_calls":1,"removed":false}]})",
		       names)
		       .valid,
	      "an output is raw or encoded");
}

static const char *settings_json = R"({"active":false,"frames":3,
 "plugins":[
  {"plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0},
  {"plugin":"obs-x264","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":0,"late_frames":0,"update_ns":3000000,"update_max_ns":2000000,"update_calls":2,"properties_ns":5000000,"properties_max_ns":5000000,"properties_calls":1}],
 "sources":[
  {"name":"Scene","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"removed":false}],
 "settings":[
  {"name":"x264","plugin":"obs-x264","type":"encoder","update_ns":3000000,"update_max_ns":2000000,"update_calls":2,"properties_ns":5000000,"properties_max_ns":5000000,"properties_calls":1},
  {"name":"Mic","plugin":"linux-pulseaudio","type":"source","update_ns":1000000,"update_max_ns":1000000,"update_calls":1,"properties_ns":0,"properties_max_ns":0,"properties_calls":0}]})";

static void settings_cases()
{
	std::map<std::string, std::string> names;
	// The settings time (#6085) on plugin rows and the settings rows.
	SourceProfilerResults r = SourceProfilerParseResults(settings_json, names);
	check(r.valid, "results with settings are valid");
	check(r.hasSettings, "a row with settings time shows the settings column");
	check(!r.hasEncode && !r.hasOutput, "settings time is not encode or output time");
	if (r.plugins.size() == 3 && r.plugins[1].sources.size() == 1 && r.plugins[2].sources.size() == 1) {
		check(!r.plugins[0].times.update && !r.plugins[0].times.properties,
		      "a plugin without settings calls has no settings time");
		const auto &x264 = r.plugins[1];
		check(x264.times.update && x264.times.update->ns == 3000000 && x264.times.update->maxNs == 2000000 &&
			      x264.times.update->calls == 2,
		      "the plugin's update time is read");
		check(x264.times.properties && x264.times.properties->maxNs == 5000000 &&
			      x264.times.properties->calls == 1,
		      "the plugin's properties time is read");
		const auto &encoder = x264.sources[0];
		check(encoder.settings && encoder.kind == "encoder" && !encoder.encoder && !encoder.output &&
			      encoder.name == "x264",
		      "an encoder's settings row is under its plugin");
		check(source_profiler_results_detail::SettingsMaxNs(encoder.times) == 5000000,
		      "the column shows the slower callback");
		const auto &mic = r.plugins[2];
		check(mic.plugin == "linux-pulseaudio" && mic.sources[0].settings && mic.sources[0].kind == "source",
		      "a settings row of a plugin without a line gets the plugin's row");
		check(mic.sources[0].times.update && !mic.sources[0].times.properties,
		      "a callback without calls has no time");
		check(source_profiler_results_detail::SettingsMaxNs(mic.sources[0].times) == 1000000,
		      "the column shows the only callback");
	} else {
		check(false, "three plugins, the settings rows under theirs");
	}

	SourceProfilerResults none = SourceProfilerParseResults(results_json, names);
	check(none.valid && !none.hasSettings, "results without settings hide the settings column");

	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[{"plugin":"p","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"update_calls":2}],"sources":[]})",
		       names)
		       .valid,
	      "all update fields or none");
	check(!SourceProfilerParseResults(R"({"active":false,"frames":1,"plugins":[],"sources":[],"settings":{}})",
					  names)
		       .valid,
	      "settings is a list");
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[],"sources":[],"settings":[{"name":"S","plugin":"p","type":"filter","update_ns":1,"update_max_ns":1,"update_calls":1,"properties_ns":0,"properties_max_ns":0,"properties_calls":0}]})",
		       names)
		       .valid,
	      "a settings row is a source, encoder or output");
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[],"sources":[],"settings":[{"name":"S","plugin":"p","type":"source","update_ns":1,"update_max_ns":1,"update_calls":1}]})",
		       names)
		       .valid,
	      "a settings row has both callbacks");
}

static const char *gpu_memory_json = R"({"active":false,"frames":3,
 "plugins":[
  {"plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"gpu_mem_bytes":16384,"gpu_mem_peak_bytes":32768,"gpu_mem_resources":1,"gpu_mem_creates":4,"gpu_mem_destroys":4},
  {"plugin":"image-source","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"gpu_mem_bytes":8294400,"gpu_mem_peak_bytes":8294400,"gpu_mem_resources":1,"gpu_mem_creates":1,"gpu_mem_destroys":0}],
 "sources":[
  {"name":"Scene","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"removed":false},
  {"name":"Blur","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"removed":false}],
 "gpu_memory":[
  {"name":"Logo","plugin":"image-source","bytes":8294400,"peak_bytes":8294400,"resources":1,"creates":1,"destroys":0,"removed":true},
  {"name":"Blur","plugin":"core","bytes":16384,"peak_bytes":32768,"resources":1,"creates":4,"destroys":4,"removed":false}]})";

static void gpu_memory_cases()
{
	std::map<std::string, std::string> names;
	// GPU memory (#6087) on plugin rows, on source rows and on own rows.
	SourceProfilerResults r = SourceProfilerParseResults(gpu_memory_json, names);
	check(r.valid, "results with GPU memory are valid");
	check(r.hasGpuMemory, "a row with GPU memory shows the GPU memory column");
	if (r.plugins.size() == 2 && r.plugins[0].sources.size() == 2 && r.plugins[1].sources.size() == 1) {
		const auto &core = r.plugins[0];
		check(core.times.gpuMemory && core.times.gpuMemory->bytes == 16384 &&
			      core.times.gpuMemory->peakBytes == 32768 && core.times.gpuMemory->resources == 1 &&
			      core.times.gpuMemory->creates == 4 && core.times.gpuMemory->destroys == 4,
		      "the plugin's GPU memory is read");
		check(!core.sources[0].times.gpuMemory, "a source without GPU resources has no GPU memory");
		const auto &blur = core.sources[1];
		check(blur.name == "Blur" && !blur.gpuMemoryOnly && blur.times.gpuMemory &&
			      blur.times.gpuMemory->peakBytes == 32768,
		      "GPU memory goes on the source's own row");
		const auto &logo = r.plugins[1].sources[0];
		check(logo.name == "Logo" && logo.gpuMemoryOnly && logo.removed && logo.times.gpuMemory &&
			      logo.times.gpuMemory->bytes == 8294400 && logo.times.gpuMemory->destroys == 0,
		      "a source with GPU memory only gets a row, removed");
	} else {
		check(false, "two plugins, the GPU memory on the sources' rows");
	}

	SourceProfilerResults none = SourceProfilerParseResults(results_json, names);
	check(none.valid && !none.hasGpuMemory, "results without GPU memory hide the GPU memory column");

	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[{"plugin":"p","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"gpu_mem_bytes":2}],"sources":[]})",
		       names)
		       .valid,
	      "all GPU memory fields or none");
	check(!SourceProfilerParseResults(R"({"active":false,"frames":1,"plugins":[],"sources":[],"gpu_memory":{}})",
					  names)
		       .valid,
	      "gpu_memory is a list");
	check(!SourceProfilerParseResults(
		       R"({"active":false,"frames":1,"plugins":[],"sources":[],"gpu_memory":[{"name":"S","plugin":"p","bytes":1,"peak_bytes":1,"resources":1,"creates":1,"destroys":0}]})",
		       names)
		       .valid,
	      "a GPU memory row has removed");
	check(SourceProfilerMbText(1048576) == "1.04" && SourceProfilerMbText(9999) == "0.00" &&
		      SourceProfilerMbText(8294400) == "8.29",
	      "bytes to MB with 2 decimals, rounded down");
}

static void text_cases()
{
	check(SourceProfilerMsText(1240000) == "1.24", "ns to ms with 2 decimals");
	check(SourceProfilerMsText(41200000) == "41.20", "trailing zero kept");
	check(SourceProfilerMsText(0) == "0.00", "zero");
	check(SourceProfilerMsText(1245000) == "1.25", "half rounds up");
	check(SourceProfilerMsText(4999) == "0.00", "below half a hundredth");

	check(SourceProfilerMilliText(59940) == "59.94", "thousandths with 2 decimals");
	check(SourceProfilerMilliText(2335) == "2.34", "thousandths: half rounds up");
	check(SourceProfilerMilliText(0) == "0.00", "thousandths: zero");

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
	gpu_cases();
	queue_cases();
	audio_cases();
	audio_filter_cases();
	encoder_cases();
	output_cases();
	settings_cases();
	gpu_memory_cases();
	text_cases();
	return failures == 0 ? 0 : 1;
}
