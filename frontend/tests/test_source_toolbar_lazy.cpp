#include "../components/SourceToolbarLazy.hpp"

#include <QApplication>
#include <QComboBox>
#include <QCoreApplication>
#include <QKeyEvent>
#include <QMetaObject>
#include <QMouseEvent>
#include <QWheelEvent>

#include <chrono>
#include <cstdio>
#include <memory>
#include <string>
#include <thread>
#include <vector>

namespace {

int failures = 0;

void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		++failures;
	}
}

void test_context_bar_coalescer_and_event_loop()
{
	using namespace SourceToolbarLazy;

	ContextBarUpdateCoalescer coalescer;
	QObject receiver;
	int executions = 0;
	bool lastForce = false;

	auto scheduleDeferred = [&](bool force) {
		if (!coalescer.Schedule(force)) {
			return;
		}
		QMetaObject::invokeMethod(
			&receiver,
			[&]() {
				if (std::optional<bool> pendingForce = coalescer.Consume()) {
					++executions;
					lastForce = *pendingForce;
				}
			},
			Qt::QueuedConnection);
	};

	// Simulate rapid triggers in one scene-switch event-loop turn:
	// SelectCurrentScene + on_scenes_currentItemChanged + SourceTree selectionChanged x3.
	scheduleDeferred(false);
	scheduleDeferred(false);
	scheduleDeferred(false);
	scheduleDeferred(false);
	scheduleDeferred(false);

	check(coalescer.ScheduledCount() == 1, "5 duplicate deferred updates schedule only 1 queued callback");
	QCoreApplication::processEvents();
	check(executions == 1, "5 duplicate deferred updates execute UpdateContextBar exactly once");
	check(!lastForce, "coalesced non-forced batch runs with force=false");
	check(!coalescer.IsPending(), "coalescer clears pending flag after flush");

	// Non-forced followed by forced (e.g., SourceTree selection + OBSBasicProperties OK) must preserve force=true.
	executions = 0;
	lastForce = false;
	scheduleDeferred(false);
	scheduleDeferred(true);
	scheduleDeferred(false);
	QCoreApplication::processEvents();
	check(executions == 1, "mixed force=false/true triggers still coalesce into 1 execution");
	check(lastForce, "force=true is sticky across coalesced triggers");

	// Direct UpdateContextBar(false) subsumes a pending force=false deferred update.
	executions = 0;
	scheduleDeferred(false);
	coalescer.CancelSubsumed(false);
	QCoreApplication::processEvents();
	check(executions == 0, "direct UpdateContextBar(false) cancels pending force=false deferred callback");

	// Direct UpdateContextBar(false) does NOT cancel a pending force=true deferred update.
	executions = 0;
	lastForce = false;
	scheduleDeferred(true);
	coalescer.CancelSubsumed(false);
	QCoreApplication::processEvents();
	check(executions == 1 && lastForce,
	      "direct UpdateContextBar(false) preserves pending force=true deferred callback");

	// Direct UpdateContextBar(true) cancels a pending force=true deferred update.
	executions = 0;
	scheduleDeferred(true);
	coalescer.CancelSubsumed(true);
	QCoreApplication::processEvents();
	check(executions == 0, "direct UpdateContextBar(true) cancels pending force=true deferred callback");
}

void test_context_bar_rebuild_policy()
{
	using namespace SourceToolbarLazy;

	int sourceA = 1;
	int sourceB = 2;

	check(!SelectCurrentSceneForcesContextBarRebuild(),
	      "SelectCurrentScene must not pass force=true to UpdateContextBar");

	const bool sceneSwitchForce = SelectCurrentSceneForcesContextBarRebuild();
	check(DecideContextBarRebuild(true, false, &sourceA, &sourceA, sceneSwitchForce) ==
		      ContextBarRebuildAction::ReuseExisting,
	      "scene switch with unchanged active source reuses existing toolbar without rebuild");

	check(DecideContextBarRebuild(false, false, &sourceA, &sourceB, sceneSwitchForce) ==
		      ContextBarRebuildAction::SkipHidden,
	      "hidden context bar skips rebuild on scene switch");

	check(DecideContextBarRebuild(false, false, nullptr, &sourceA, true) == ContextBarRebuildAction::Rebuild,
	      "forced startup/toggle update builds even before window show");

	check(DecideContextBarRebuild(true, false, &sourceA, &sourceA, true) == ContextBarRebuildAction::Rebuild,
	      "explicit force=true (Properties dialog / Undo) still rebuilds unchanged source");

	check(DecideContextBarRebuild(true, false, &sourceA, &sourceB, false) == ContextBarRebuildAction::Rebuild,
	      "changing active source rebuilds toolbar");

	check(DecideContextBarRebuild(true, false, &sourceA, nullptr, false) == ContextBarRebuildAction::ClearNoSource,
	      "deselecting source clears context bar");

	check(DecideContextBarRebuild(true, true, &sourceA, &sourceB, false) == ContextBarRebuildAction::ClearMinimized,
	      "minimized context bar clears widget");
}

struct SimulatedComboToolbar {
	QComboBox combo;
	SourceToolbarLazy::PropertyLoadGuard guard;
	SourceToolbarLazy::LazyComboPopupFilter *filter = nullptr;
	int propertyProbeCalls = 0;
	int currentIndexChangedSignals = 0;
	std::string currentSetting;
	std::vector<std::pair<std::string, std::string>> enumeratedItems;

	SimulatedComboToolbar(std::string initialSetting, std::vector<std::pair<std::string, std::string>> items)
		: currentSetting(std::move(initialSetting)),
		  enumeratedItems(std::move(items))
	{
		QObject::connect(&combo, QOverload<int>::of(&QComboBox::currentIndexChanged),
				 [this](int) { ++currentIndexChangedSignals; });

		// Immediate initialization from in-memory obs_data_t only.
		SourceToolbarLazy::SeedLazyComboBox(&combo, currentSetting);

		filter = new SourceToolbarLazy::LazyComboPopupFilter(&combo, [this]() { PopulateOnDemand(); });
	}

	void PopulateOnDemand()
	{
		if (guard.IsLoaded()) {
			return;
		}
		const auto token = guard.BeginRequest();
		++propertyProbeCalls;
		ApplyEnumeratedItems(token, enumeratedItems);
	}

	bool ApplyEnumeratedItems(const SourceToolbarLazy::PropertyLoadToken &token,
				  const std::vector<std::pair<std::string, std::string>> &items)
	{
		if (!guard.AcceptResult(token)) {
			return false;
		}

		combo.blockSignals(true);
		combo.clear();
		int curIdx = -1;
		for (size_t i = 0; i < items.size(); ++i) {
			if (items[i].second == currentSetting) {
				curIdx = static_cast<int>(i);
			}
			combo.addItem(QString::fromStdString(items[i].first), QString::fromStdString(items[i].second));
		}
		if (curIdx >= 0) {
			combo.setCurrentIndex(curIdx);
		}
		combo.blockSignals(false);
		return true;
	}
};

void test_lazy_combo_zero_sync_probes_and_popup_demand()
{
	using namespace SourceToolbarLazy;

	check(!EagerLoadPropertiesOnConstruct(), "SourceToolbar must not eagerly call obs_source_properties on show");

	check(FormatLazyComboDisplayText("12345\r\nFirefox\r\nNavigator") == "Firefox",
	      "xcomposite window setting formats to readable window title");
	check(FormatLazyComboDisplayText("alsa_input.pci-0000") == "alsa_input.pci-0000",
	      "plain device id passes through unchanged");
	check(FormatLazyComboDisplayText("").isEmpty(), "empty setting formats to empty string");

	const std::vector<std::pair<std::string, std::string>> devices = {
		{"Default Microphone", "default"},
		{"USB Audio Codec", "usb_mic_1"},
		{"Studio Interface", "studio_xlr"},
	};

	// 1. Construct & show toolbar: 0 synchronous obs_source_properties calls!
	SimulatedComboToolbar toolbar("usb_mic_1", devices);
	toolbar.combo.show();
	QCoreApplication::processEvents();

	check(toolbar.propertyProbeCalls == 0, "showing combo toolbar makes 0 synchronous obs_source_properties calls");
	check(toolbar.combo.count() == 1, "seed combo has 1 immediate placeholder entry from in-memory settings");
	check(toolbar.combo.currentData().toString() == "usb_mic_1",
	      "seed combo preserves exact current setting in itemData");
	check(toolbar.currentIndexChangedSignals == 0, "seeding combo does not emit spurious currentIndexChanged");

	// Non-activating keys (Tab / Escape) must NOT trigger property enumeration.
	QKeyEvent tabEvent(QEvent::KeyPress, Qt::Key_Tab, Qt::NoModifier);
	QCoreApplication::sendEvent(&toolbar.combo, &tabEvent);
	QKeyEvent escEvent(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
	QCoreApplication::sendEvent(&toolbar.combo, &escEvent);
	check(toolbar.propertyProbeCalls == 0, "Tab/Escape key focus traversal does not probe properties");

	// Right-click must NOT trigger property enumeration.
	QMouseEvent rightClick(QEvent::MouseButtonPress, QPointF(4.0, 4.0), QPointF(4.0, 4.0), Qt::RightButton,
			       Qt::RightButton, Qt::NoModifier);
	QCoreApplication::sendEvent(&toolbar.combo, &rightClick);
	check(toolbar.propertyProbeCalls == 0, "right-click on combo does not probe properties");

	// 2. Left-click opens popup -> populates lazily exactly once!
	QMouseEvent leftClick(QEvent::MouseButtonPress, QPointF(4.0, 4.0), QPointF(4.0, 4.0), Qt::LeftButton,
			      Qt::LeftButton, Qt::NoModifier);
	QCoreApplication::sendEvent(&toolbar.combo, &leftClick);
	toolbar.combo.hidePopup();
	QCoreApplication::processEvents();

	check(toolbar.propertyProbeCalls == 1, "first left-click triggers lazy obs_source_properties probe once");
	check(toolbar.combo.count() == 3, "lazy load populates full enumerated device list");
	check(toolbar.combo.currentText() == "USB Audio Codec",
	      "lazy load selects human-readable label for current id");
	check(toolbar.combo.currentData().toString() == "usb_mic_1",
	      "lazy load preserves current setting id after full population");
	check(toolbar.currentIndexChangedSignals == 0,
	      "lazy load blocks signals so source settings are not rewritten spuriously");

	// 3. Second popup open reuses cached properties (no second probe).
	QCoreApplication::sendEvent(&toolbar.combo, &leftClick);
	toolbar.combo.hidePopup();
	check(toolbar.propertyProbeCalls == 1, "subsequent popup open does not re-probe cached properties");

	// 4. Programmatic showPopup() also triggers lazy load.
	SimulatedComboToolbar programmaticToolbar("studio_xlr", devices);
	programmaticToolbar.combo.show();
	QCoreApplication::processEvents();
	check(programmaticToolbar.propertyProbeCalls == 0, "programmatic test starts with 0 probes");
	programmaticToolbar.combo.showPopup();
	programmaticToolbar.combo.hidePopup();
	QCoreApplication::processEvents();
	check(programmaticToolbar.propertyProbeCalls == 1, "direct showPopup() triggers lazy probe once");
	check(programmaticToolbar.combo.count() == 3, "direct showPopup() populates all items");
	check(programmaticToolbar.combo.currentText() == "Studio Interface",
	      "direct showPopup() preserves selected setting");

	// 5. Keyboard activation (Down arrow) also triggers lazy load.
	SimulatedComboToolbar keyToolbar("default", devices);
	keyToolbar.combo.show();
	QKeyEvent downKey(QEvent::KeyPress, Qt::Key_Down, Qt::NoModifier);
	QCoreApplication::sendEvent(&keyToolbar.combo, &downKey);
	check(keyToolbar.propertyProbeCalls == 1, "Down arrow key triggers lazy probe once");
	check(keyToolbar.combo.count() == 3, "Down arrow key populates full combo list");
}

void test_stale_generation_and_destroyed_toolbar_discard()
{
	using namespace SourceToolbarLazy;

	const std::vector<std::pair<std::string, std::string>> sourceAItems = {
		{"Source A Device 1", "a1"},
		{"Source A Device 2", "a2"},
	};
	const std::vector<std::pair<std::string, std::string>> sourceBItems = {
		{"Source B Window 1", "b1"},
		{"Source B Window 2", "b2"},
	};

	// Case 1: In-flight async probe invalidated by source switch / newer request.
	SimulatedComboToolbar toolbar("b2", sourceBItems);
	const PropertyLoadToken staleTokenA = toolbar.guard.BeginRequest();
	check(!staleTokenA.IsStale(), "fresh request token is initially valid");

	// User switches source before probe A returns -> guard invalidates and begins probe B.
	toolbar.guard.Invalidate();
	check(staleTokenA.IsStale(), "previous generation token becomes stale immediately on Invalidate()");

	const PropertyLoadToken currentTokenB = toolbar.guard.BeginRequest();
	check(!currentTokenB.IsStale(), "new generation token is valid");

	// Stale probe A reply arrives late -> MUST be discarded!
	const bool acceptedStale = toolbar.ApplyEnumeratedItems(staleTokenA, sourceAItems);
	check(!acceptedStale, "stale generation reply is discarded by AcceptResult()");
	check(toolbar.combo.count() == 1 && toolbar.combo.currentData().toString() == "b2",
	      "discarded stale reply does not overwrite combo with old source items");

	// Current probe B reply arrives -> accepted cleanly!
	const bool acceptedCurrent = toolbar.ApplyEnumeratedItems(currentTokenB, sourceBItems);
	check(acceptedCurrent, "current generation reply is accepted");
	check(toolbar.combo.count() == 2 && toolbar.combo.currentText() == "Source B Window 2",
	      "accepted current reply populates combo accurately");

	// Case 2: Toolbar destroyed before async probe returns (user switched away or closed OBS).
	PropertyLoadToken danglingToken;
	{
		auto tempGuard = std::make_unique<PropertyLoadGuard>();
		danglingToken = tempGuard->BeginRequest();
		check(!danglingToken.IsStale(), "token is valid while toolbar guard is alive");
	}
	check(danglingToken.IsStale(), "token becomes stale when toolbar guard is destroyed");
}

void measure_scene_switch_cost()
{
	using namespace SourceToolbarLazy;

	// Honest microbenchmark comparing baseline (3x uncoalesced UpdateContextBar with force=true
	// + synchronous 1 ms obs_source_properties probe per toolbar creation) vs optimized
	// (coalesced UpdateContextBarDeferred + unchanged-source reuse + lazy properties on popup).
	constexpr int kSceneSwitches = 30;
	constexpr auto kSimulatedProbeCost = std::chrono::microseconds(1000);

	auto simulateProbe = [&]() {
		const auto end = std::chrono::steady_clock::now() + kSimulatedProbeCost;
		while (std::chrono::steady_clock::now() < end) {
			std::this_thread::yield();
		}
	};

	int srcA = 1;
	int srcB = 2;

	// Baseline: 3 triggers per switch (SelectCurrentScene(true), on_scenes_currentItemChanged(), SourceTree),
	// alternating same-source & different-source switches, eager obs_source_properties on every rebuild.
	int baselineUpdateCalls = 0;
	int baselineRebuilds = 0;
	int baselinePropCalls = 0;
	const auto t0 = std::chrono::steady_clock::now();
	for (int i = 0; i < kSceneSwitches; ++i) {
		const void *prev = (i % 2 == 0) ? static_cast<const void *>(&srcA) : static_cast<const void *>(&srcB);
		const void *next = (i % 3 == 0) ? prev
						: ((prev == &srcA) ? static_cast<const void *>(&srcB)
								   : static_cast<const void *>(&srcA));
		// Trigger 1: SelectCurrentScene -> UpdateContextBar(true)
		++baselineUpdateCalls;
		++baselineRebuilds;
		++baselinePropCalls;
		simulateProbe();
		// Trigger 2: on_scenes_currentItemChanged -> UpdateContextBar(false)
		++baselineUpdateCalls;
		if (prev != next) {
			// Toolbar already updated by trigger 1, still paid UpdateContextBar overhead.
		}
		// Trigger 3: SourceTree::selectionChanged -> UpdateContextBarDeferred(false)
		++baselineUpdateCalls;
	}
	const auto t1 = std::chrono::steady_clock::now();

	// Optimized: all 3 triggers coalesce into 1 UpdateContextBar(false); unchanged sources reuse;
	// new toolbars seed from obs_data_t with 0 synchronous obs_source_properties calls.
	ContextBarUpdateCoalescer coalescer;
	int optUpdateCalls = 0;
	int optRebuilds = 0;
	int optPropCalls = 0;
	const auto t2 = std::chrono::steady_clock::now();
	for (int i = 0; i < kSceneSwitches; ++i) {
		const void *prev = (i % 2 == 0) ? static_cast<const void *>(&srcA) : static_cast<const void *>(&srcB);
		const void *next = (i % 3 == 0) ? prev
						: ((prev == &srcA) ? static_cast<const void *>(&srcB)
								   : static_cast<const void *>(&srcA));
		coalescer.Schedule(SelectCurrentSceneForcesContextBarRebuild());
		coalescer.Schedule(false);
		coalescer.Schedule(false);
		while (std::optional<bool> pendingForce = coalescer.Consume()) {
			++optUpdateCalls;
			const auto action = DecideContextBarRebuild(true, false, prev, next, *pendingForce);
			if (action == ContextBarRebuildAction::Rebuild) {
				++optRebuilds;
				if (EagerLoadPropertiesOnConstruct()) {
					++optPropCalls;
					simulateProbe();
				}
			}
		}
	}
	const auto t3 = std::chrono::steady_clock::now();

	const double baselineMs = std::chrono::duration<double, std::milli>(t1 - t0).count();
	const double optMs = std::chrono::duration<double, std::milli>(t3 - t2).count();
	std::printf("test_source_toolbar_lazy: switches=%d baseline_updates=%d opt_updates=%d "
		    "baseline_rebuilds=%d opt_rebuilds=%d baseline_sync_props=%d opt_sync_props=%d "
		    "baseline_ms=%.2f opt_ms=%.4f\n",
		    kSceneSwitches, baselineUpdateCalls, optUpdateCalls, baselineRebuilds, optRebuilds,
		    baselinePropCalls, optPropCalls, baselineMs, optMs);
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	test_context_bar_coalescer_and_event_loop();
	test_context_bar_rebuild_policy();
	test_lazy_combo_zero_sync_probes_and_popup_demand();
	test_stale_generation_and_destroyed_toolbar_discard();
	measure_scene_switch_cost();

	if (failures != 0) {
		std::fprintf(stderr, "test_source_toolbar_lazy: %d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_source_toolbar_lazy: ok");
	return 0;
}
