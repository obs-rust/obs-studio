#include "../utility/SourceProfilerSettings.hpp"

#include <cstdio>
#include <cstring>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

static bool same(const char *a, const char *b)
{
	return std::strcmp(a, b) == 0;
}

int main()
{
	// Off by default: nothing runs.
	SourceProfilerMode off = SourceProfilerModeFromSaved(false, false);
	check(!off.cpu && !off.gpu, "off gives no profiling");
	check(same(SourceProfilerLogState(off), "off"), "off logs \"off\"");

	// The first checkbox alone: CPU time.
	SourceProfilerMode cpu = SourceProfilerModeFromSaved(true, false);
	check(cpu.cpu && !cpu.gpu, "profiler on gives CPU time only");
	check(same(SourceProfilerLogState(cpu), "on (CPU)"), "CPU logs \"on (CPU)\"");

	// Both checkboxes: CPU and GPU time.
	SourceProfilerMode both = SourceProfilerModeFromSaved(true, true);
	check(both.cpu && both.gpu, "both on gives CPU and GPU time");
	check(same(SourceProfilerLogState(both), "on (CPU and GPU)"), "both log \"on (CPU and GPU)\"");

	// GPU timing needs the profiler: a saved GPU value with the profiler off
	// (the dialog greys the checkbox out but keeps its value) turns nothing on.
	SourceProfilerMode gpuOnly = SourceProfilerModeFromSaved(false, true);
	check(!gpuOnly.cpu && !gpuOnly.gpu, "GPU without the profiler gives no profiling");
	check(same(SourceProfilerLogState(gpuOnly), "off"), "GPU without the profiler logs \"off\"");

	return failures == 0 ? 0 : 1;
}
