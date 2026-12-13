#include "../utility/GpuStatusTimerPolicy.hpp"

#include <cstdio>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

int main()
{
	using namespace GpuStatusTimerPolicy;

	// Hidden status bar (View menu, or a minimized window): no 1 Hz GPU wakeup (#6578).
	check(IntervalMs(true, false) == 0, "hidden status bar stops the timer");
	check(IntervalMs(false, true) == 0, "no GPU status backend never runs the timer");
	check(IntervalMs(false, false) == 0, "unavailable and hidden stops the timer");

	// Visible with a backend: sample once a second, like the CPU label.
	check(IntervalMs(true, true) == kSampleIntervalMs, "visible status bar samples every second");

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_gpu_status_timer_policy: ok");
	return 0;
}
