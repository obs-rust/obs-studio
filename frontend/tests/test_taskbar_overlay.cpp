/* The taskbar overlay releases its COM object on every return path and does
 * not touch the overlay when creation fails (obs-rust/obs-studio#7872). */
#include "../utility/TaskbarOverlay.hpp"

#include <cstdio>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

struct FakeWindow {};
struct FakeIcon {};

struct FakeTaskbar {
	int hrInit = 0;
	int initCalls = 0;
	int overlayCalls = 0;
	int releaseCalls = 0;
	FakeWindow *lastWindow = nullptr;
	FakeIcon *lastIcon = nullptr;
	const wchar_t *lastTip = L"unset";

	int HrInit()
	{
		initCalls++;
		return hrInit;
	}

	int SetOverlayIcon(FakeWindow *window, FakeIcon *icon, const wchar_t *tip)
	{
		overlayCalls++;
		lastWindow = window;
		lastIcon = icon;
		lastTip = tip;
		return 0;
	}

	int Release()
	{
		releaseCalls++;
		return 0;
	}
};

using namespace TaskbarOverlay;

static void test_create_failure_leaves_overlay_unchanged()
{
	FakeWindow window;
	int createCalls = 0;
	int iconCalls = 0;
	int destroyCalls = 0;

	const bool applied = Apply<FakeTaskbar>(
		Status::Active, &window,
		[&](FakeTaskbar **object) {
			createCalls++;
			*object = nullptr;
			return false;
		},
		[&](Status) {
			iconCalls++;
			return IconResult<FakeIcon *>{true, nullptr};
		},
		[&](FakeIcon *) { destroyCalls++; });

	check(!applied, "failed creation reports that no overlay was set");
	check(createCalls == 1, "failed creation tries the factory once");
	check(iconCalls == 0, "failed creation does not load or convert an icon");
	check(destroyCalls == 0, "failed creation destroys no icon");
}

static void test_hr_init_failure_releases_once()
{
	FakeTaskbar taskbar;
	taskbar.hrInit = -1;
	FakeWindow window;
	int iconCalls = 0;
	int destroyCalls = 0;

	const bool applied = Apply<FakeTaskbar>(
		Status::Active, &window,
		[&](FakeTaskbar **object) {
			*object = &taskbar;
			return true;
		},
		[&](Status) {
			iconCalls++;
			return IconResult<FakeIcon *>{true, nullptr};
		},
		[&](FakeIcon *) { destroyCalls++; });

	check(!applied, "failed HrInit reports that no overlay was set");
	check(taskbar.initCalls == 1, "HrInit is called once");
	check(iconCalls == 0, "failed HrInit does not load or convert an icon");
	check(destroyCalls == 0, "failed HrInit destroys no icon");
	check(taskbar.overlayCalls == 0, "failed HrInit leaves the overlay unchanged");
	check(taskbar.releaseCalls == 1, "failed HrInit releases the taskbar object once");
}

static void test_icon_conversion_failure_releases_once()
{
	FakeTaskbar taskbar;
	FakeWindow window;
	int iconCalls = 0;
	int destroyCalls = 0;

	const bool applied = Apply<FakeTaskbar>(
		Status::Active, &window,
		[&](FakeTaskbar **object) {
			*object = &taskbar;
			return true;
		},
		[&](Status status) {
			iconCalls++;
			check(status == Status::Active, "conversion asks for the active icon");
			return IconResult<FakeIcon *>{false, nullptr};
		},
		[&](FakeIcon *) { destroyCalls++; });

	check(!applied, "failed conversion reports that no overlay was set");
	check(iconCalls == 1, "failed conversion tries to convert the icon once");
	check(destroyCalls == 0, "failed conversion destroys no icon");
	check(taskbar.overlayCalls == 0, "failed conversion leaves the overlay unchanged");
	check(taskbar.releaseCalls == 1, "failed conversion releases the taskbar object once");
}

static void test_inactive_clears_overlay_and_releases_once()
{
	FakeTaskbar taskbar;
	FakeWindow window;
	int iconCalls = 0;
	int destroyCalls = 0;

	const bool applied = Apply<FakeTaskbar>(
		Status::Inactive, &window,
		[&](FakeTaskbar **object) {
			*object = &taskbar;
			return true;
		},
		[&](Status) {
			iconCalls++;
			return IconResult<FakeIcon *>{true, nullptr};
		},
		[&](FakeIcon *) { destroyCalls++; });

	check(applied, "inactive status clears the overlay");
	check(taskbar.initCalls == 1, "inactive status initializes the taskbar object");
	check(iconCalls == 0, "inactive status does not load or convert an icon");
	check(taskbar.overlayCalls == 1, "inactive status sets the overlay once");
	check(taskbar.lastWindow == &window, "inactive status clears this window's overlay");
	check(taskbar.lastIcon == nullptr, "inactive status clears the overlay icon");
	check(taskbar.lastTip == nullptr, "inactive status clears the overlay tip");
	check(destroyCalls == 0, "inactive status destroys no icon");
	check(taskbar.releaseCalls == 1, "inactive status releases the taskbar object once");
}

static void test_active_sets_icon_and_releases_once()
{
	FakeTaskbar taskbar;
	FakeWindow window;
	FakeIcon icon;
	int iconCalls = 0;
	int destroyCalls = 0;
	FakeIcon *destroyed = nullptr;
	Status requested = Status::Inactive;

	const bool applied = Apply<FakeTaskbar>(
		Status::Active, &window,
		[&](FakeTaskbar **object) {
			*object = &taskbar;
			return true;
		},
		[&](Status status) {
			iconCalls++;
			requested = status;
			return IconResult<FakeIcon *>{true, &icon};
		},
		[&](FakeIcon *value) {
			destroyCalls++;
			destroyed = value;
		});

	check(applied, "active status sets the overlay");
	check(iconCalls == 1, "active status converts the icon once");
	check(requested == Status::Active, "active status converts the active icon");
	check(taskbar.overlayCalls == 1, "active status sets the overlay once");
	check(taskbar.lastWindow == &window, "active status sets this window's overlay");
	check(taskbar.lastIcon == &icon, "active status passes the converted icon");
	check(taskbar.lastTip == nullptr, "active status passes no tooltip");
	check(destroyCalls == 1, "active status destroys the converted icon once");
	check(destroyed == &icon, "active status destroys the converted icon");
	check(taskbar.releaseCalls == 1, "active status releases the taskbar object once");
}

static void test_paused_sets_icon_and_releases_once()
{
	FakeTaskbar taskbar;
	FakeWindow window;
	FakeIcon icon;
	int iconCalls = 0;
	int destroyCalls = 0;
	Status requested = Status::Inactive;

	const bool applied = Apply<FakeTaskbar>(
		Status::Paused, &window,
		[&](FakeTaskbar **object) {
			*object = &taskbar;
			return true;
		},
		[&](Status status) {
			iconCalls++;
			requested = status;
			return IconResult<FakeIcon *>{true, &icon};
		},
		[&](FakeIcon *) { destroyCalls++; });

	check(applied, "paused status sets the overlay");
	check(iconCalls == 1, "paused status converts the icon once");
	check(requested == Status::Paused, "paused status converts the paused icon");
	check(taskbar.overlayCalls == 1, "paused status sets the overlay once");
	check(taskbar.lastIcon == &icon, "paused status passes the converted icon");
	check(destroyCalls == 1, "paused status destroys the converted icon once");
	check(taskbar.releaseCalls == 1, "paused status releases the taskbar object once");
}

static void test_missing_qicon_clears_overlay_and_releases_once()
{
	FakeTaskbar taskbar;
	FakeWindow window;
	int iconCalls = 0;
	int destroyCalls = 0;

	const bool applied = Apply<FakeTaskbar>(
		Status::Active, &window,
		[&](FakeTaskbar **object) {
			*object = &taskbar;
			return true;
		},
		[&](Status) {
			iconCalls++;
			return IconResult<FakeIcon *>{true, nullptr};
		},
		[&](FakeIcon *) { destroyCalls++; });

	check(applied, "a missing QIcon still clears the overlay");
	check(iconCalls == 1, "a missing QIcon checks the icon once");
	check(taskbar.overlayCalls == 1, "a missing QIcon sets the overlay once");
	check(taskbar.lastWindow == &window, "a missing QIcon clears this window's overlay");
	check(taskbar.lastIcon == nullptr, "a missing QIcon clears the overlay icon");
	check(taskbar.lastTip == nullptr, "a missing QIcon clears the overlay tip");
	check(destroyCalls == 0, "a missing QIcon destroys no icon");
	check(taskbar.releaseCalls == 1, "a missing QIcon releases the taskbar object once");
}

int main()
{
	test_create_failure_leaves_overlay_unchanged();
	test_hr_init_failure_releases_once();
	test_icon_conversion_failure_releases_once();
	test_inactive_clears_overlay_and_releases_once();
	test_active_sets_icon_and_releases_once();
	test_paused_sets_icon_and_releases_once();
	test_missing_qicon_clears_overlay_and_releases_once();

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_taskbar_overlay: ok");
	return 0;
}
