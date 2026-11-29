#pragma once

/* The source profiler setting (Settings -> Advanced -> General): what the
 * saved values turn on, and how the log names it (#5890, #5925). */
struct SourceProfilerMode {
	bool cpu;
	bool gpu;
};

/* RED stub (#5925). */
inline SourceProfilerMode SourceProfilerModeFromSaved(bool profiler, bool gpu)
{
	(void)profiler;
	(void)gpu;
	return {false, false};
}

inline const char *SourceProfilerLogState(SourceProfilerMode mode)
{
	(void)mode;
	return "";
}
