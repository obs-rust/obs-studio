#include "../utility/MixerLayoutPolicy.hpp"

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
	using namespace MixerLayoutPolicy;

	int a = 0, b = 0;
	Snapshot base;
	base.valid = true;
	base.entries = {{&a, 0, 1u, 11u}, {&b, 40, 0u, 22u}};

	Snapshot never;
	check(NeedsRelayout(never, base), "first layout always runs");

	Snapshot same = base;
	// The point of #6578: a repeated update with nothing changed does no widget work.
	check(!NeedsRelayout(base, same), "unchanged snapshot skips relayout");

	Snapshot invalid = base;
	invalid.valid = false;
	check(NeedsRelayout(base, invalid), "invalidated snapshot forces relayout");
	check(NeedsRelayout(invalid, base), "previous invalidated forces relayout");

	Snapshot s = base;
	s.vertical = true;
	check(NeedsRelayout(base, s), "orientation change relayouts");

	s = base;
	s.flags = 1;
	check(NeedsRelayout(base, s), "show/keep flag change relayouts");

	s = base;
	std::swap(s.entries[0], s.entries[1]);
	check(NeedsRelayout(base, s), "order change relayouts");

	s = base;
	s.entries[1].statusBits = 4;
	check(NeedsRelayout(base, s), "status change relayouts");

	s = base;
	s.entries[0].nameHash = 99;
	check(NeedsRelayout(base, s), "rename relayouts");

	s = base;
	s.entries[1].sortingWeight = 20;
	check(NeedsRelayout(base, s), "weight change relayouts");

	s = base;
	s.entries.pop_back();
	check(NeedsRelayout(base, s), "removed control relayouts");

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_mixer_layout_policy: ok");
	return 0;
}
