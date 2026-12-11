#include "../utility/ThumbnailTimerPolicy.hpp"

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
	using namespace ThumbnailTimerPolicy;

	// No thumbnails: the timer stops, so an idle OBS has no 10 Hz wakeup (#6578).
	check(NextIntervalMs(0, false, false) == 0, "no items stops the timer");
	check(NextIntervalMs(0, true, false) == 0, "no items stops the timer even with a stale priority flag");
	check(NextIntervalMs(0, false, true) == 0, "no items stops the timer even with a quick update");

	// Items present: pending work ticks fast, otherwise the slow refresh.
	check(NextIntervalMs(1, true, false) == kMinimumIntervalMs, "priority work ticks fast");
	check(NextIntervalMs(3, false, true) == kMinimumIntervalMs, "default pixmap ticks fast");
	check(NextIntervalMs(3, false, false) == kIdleIntervalMs, "settled items tick slowly");

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_thumbnail_timer_policy: ok");
	return 0;
}
