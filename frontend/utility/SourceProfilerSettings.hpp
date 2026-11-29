#pragma once

/* The source profiler setting (Settings -> Advanced -> General): what the
 * saved values turn on, and how the log names it (#5890, #5925). */
struct SourceProfilerMode {
	bool cpu;
	bool gpu;
};

/* GPU timing needs the profiler: the dialog greys "Also measure GPU time"
 * out while the profiler is off, but keeps its saved value. */
inline SourceProfilerMode SourceProfilerModeFromSaved(bool profiler, bool gpu)
{
	return {profiler, profiler && gpu};
}

inline const char *SourceProfilerLogState(SourceProfilerMode mode)
{
	return mode.gpu ? "on (CPU and GPU)" : mode.cpu ? "on (CPU)" : "off";
}
