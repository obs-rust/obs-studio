#include "../components/VolumeControlStatePolicy.hpp"
#include "../components/VolumeMeterCacheKey.hpp"
#include "../widgets/DisplayVisibilityPolicy.hpp"

#include <cmath>
#include <cstdint>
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

static VolumeMeterBackgroundKey makeBaseMeterKey(double dpr = 1.0)
{
	VolumeMeterBackgroundKey key;
	key.width = 200;
	key.height = 36;
	key.physicalWidth = static_cast<int>(std::lround(static_cast<double>(key.width) * dpr));
	key.physicalHeight = static_cast<int>(std::lround(static_cast<double>(key.height) * dpr));
	key.dprBits = VolumeMeterCache::NormalizeDoubleBits(dpr);
	key.vertical = false;
	key.channels = 2;
	key.meterThickness = 6;
	key.disabledColors = false;
	key.backgroundColor = 0xFF2B2E38u;
	key.nominalColor = 0xFF267F26u;
	key.warningColor = 0xFF7F7F26u;
	key.errorColor = 0xFF7F2626u;
	key.majorTickColor = 0xFF000000u;
	key.minimumLevelBits = VolumeMeterCache::NormalizeDoubleBits(-60.0);
	key.warningLevelBits = VolumeMeterCache::NormalizeDoubleBits(-20.0);
	key.errorLevelBits = VolumeMeterCache::NormalizeDoubleBits(-9.0);
	const char *fontKey = "Inter,9,-1,5,400,0,0,0,0,0";
	key.fontHash = VolumeMeterCache::HashFontKey(fontKey, std::strlen(fontKey));
	key.tickTokenWidth = 22;
	key.tickTokenHeight = 12;
	return key;
}

static void testVolumeMeterCacheKey()
{
	using namespace VolumeMeterCache;

	// 1. Initial empty cache forces allocation + repaint.
	VolumeMeterBackgroundCacheState state;
	VolumeMeterBackgroundKey base1x = makeBaseMeterKey(1.0);
	check(state.Evaluate(base1x, false, 0, 0, 1.0, true, false) == VolumeMeterCacheAction::ReallocateAndRepaint,
	      "empty cache allocates and repaints");
	state.Commit(base1x);

	// 2. Identical state hits at 1x DPR for both force=false and force=true.
	check(state.Evaluate(base1x, true, base1x.physicalWidth, base1x.physicalHeight, 1.0, true, false) ==
		      VolumeMeterCacheAction::Hit,
	      "1x identical key hits (force=false)");
	check(state.Evaluate(base1x, true, base1x.physicalWidth, base1x.physicalHeight, 1.0, true, true) ==
		      VolumeMeterCacheAction::Hit,
	      "1x identical key hits even when force=true");

	// 3. HiDPI regression (1.25x, 1.5x, 2.0x): physical pixmap size != logical size must still hit!
	constexpr double kDprs[] = {1.25, 1.5, 2.0};
	for (double dpr : kDprs) {
		VolumeMeterBackgroundCacheState hidpi;
		VolumeMeterBackgroundKey key = makeBaseMeterKey(dpr);
		check(hidpi.Evaluate(key, false, 0, 0, dpr, true, false) ==
			      VolumeMeterCacheAction::ReallocateAndRepaint,
		      "HiDPI first build allocates");
		hidpi.Commit(key);

		check(hidpi.Evaluate(key, true, key.physicalWidth, key.physicalHeight, dpr, true, false) ==
			      VolumeMeterCacheAction::Hit,
		      "HiDPI identical key hits (force=false)");
		check(hidpi.Evaluate(key, true, key.physicalWidth, key.physicalHeight, dpr, true, true) ==
			      VolumeMeterCacheAction::Hit,
		      "HiDPI identical key hits (force=true)");

		// If backing pixmap physical size mismatches, must reallocate.
		check(hidpi.Evaluate(key, true, key.width, key.height, dpr, true, false) ==
			      VolumeMeterCacheAction::ReallocateAndRepaint,
		      "HiDPI backing pixmap physical size mismatch reallocates");
	}

	// 4. Negative zero normalizes identically to positive zero.
	check(NormalizeDoubleBits(-0.0) == NormalizeDoubleBits(0.0), "negative zero normalizes to positive zero");

	// 5. Every single visual attribute change invalidates the cache.
	auto expectRepaintReuse = [&](VolumeMeterBackgroundKey mutated, const char *label) {
		check(state.Evaluate(mutated, true, base1x.physicalWidth, base1x.physicalHeight, 1.0, true, false) ==
			      VolumeMeterCacheAction::RepaintReusePixmap,
		      label);
	};
	auto expectRealloc = [&](VolumeMeterBackgroundKey mutated, const char *label) {
		check(state.Evaluate(mutated, true, base1x.physicalWidth, base1x.physicalHeight, 1.0, true, false) ==
			      VolumeMeterCacheAction::ReallocateAndRepaint,
		      label);
	};

	{
		auto k = base1x;
		k.width = 240;
		k.physicalWidth = 240;
		expectRealloc(k, "width change reallocates");
	}
	{
		auto k = base1x;
		k.height = 48;
		k.physicalHeight = 48;
		expectRealloc(k, "height change reallocates");
	}
	{
		auto k = base1x;
		k.physicalWidth = 400;
		k.physicalHeight = 72;
		k.dprBits = NormalizeDoubleBits(2.0);
		expectRealloc(k, "DPR change reallocates");
	}
	{
		auto k = base1x;
		k.vertical = true;
		expectRepaintReuse(k, "orientation change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.channels = 6;
		expectRepaintReuse(k, "channel count change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.meterThickness = 3;
		expectRepaintReuse(k, "meterThickness change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.disabledColors = true;
		expectRepaintReuse(k, "disabledColors/muted change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.backgroundColor = 0xFF101010u;
		expectRepaintReuse(k, "backgroundColor change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.nominalColor = 0xFF112233u;
		expectRepaintReuse(k, "nominalColor change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.warningColor = 0xFF445566u;
		expectRepaintReuse(k, "warningColor change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.errorColor = 0xFF778899u;
		expectRepaintReuse(k, "errorColor change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.majorTickColor = 0xFFFFFFFFu;
		expectRepaintReuse(k, "majorTickColor change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.minimumLevelBits = NormalizeDoubleBits(-72.0);
		expectRepaintReuse(k, "minimumLevel change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.warningLevelBits = NormalizeDoubleBits(-13.0);
		expectRepaintReuse(k, "warningLevel change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.errorLevelBits = NormalizeDoubleBits(-2.0);
		expectRepaintReuse(k, "errorLevel change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		const char *otherFont = "Inter,11,-1,5,700,0,0,0,0,0";
		k.fontHash = HashFontKey(otherFont, std::strlen(otherFont));
		expectRepaintReuse(k, "fontHash change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.tickTokenWidth = 28;
		expectRepaintReuse(k, "tickTokenWidth change repaints reusing pixmap");
	}
	{
		auto k = base1x;
		k.tickTokenHeight = 16;
		expectRepaintReuse(k, "tickTokenHeight change repaints reusing pixmap");
	}

	// 6. Hidden skip preserves cached key so re-showing with unchanged state is an immediate Hit.
	check(state.Evaluate(base1x, true, base1x.physicalWidth, base1x.physicalHeight, 1.0, false, true) ==
		      VolumeMeterCacheAction::SkipHidden,
	      "hidden meter skips cache rebuild even with force=true");
	check(state.Evaluate(base1x, true, base1x.physicalWidth, base1x.physicalHeight, 1.0, true, false) ==
		      VolumeMeterCacheAction::Hit,
	      "re-shown meter with unchanged key hits cache");

	// 7. Empty size skips even when force=true; zero channels skips when force=false.
	{
		auto emptyKey = base1x;
		emptyKey.width = 0;
		emptyKey.physicalWidth = 0;
		check(state.Evaluate(emptyKey, false, 0, 0, 1.0, true, true) == VolumeMeterCacheAction::SkipEmpty,
		      "empty widget skips even when force=true");
	}
	{
		VolumeMeterBackgroundCacheState zeroCh;
		auto zKey = base1x;
		zKey.channels = 0;
		check(zeroCh.Evaluate(zKey, false, 0, 0, 1.0, true, false) == VolumeMeterCacheAction::SkipNoChannels,
		      "zero channels skips when force=false");
		check(zeroCh.Evaluate(zKey, false, 0, 0, 1.0, true, true) ==
			      VolumeMeterCacheAction::ReallocateAndRepaint,
		      "zero channels with force=true builds once");
		zeroCh.Commit(zKey);
		check(zeroCh.Evaluate(zKey, true, zKey.physicalWidth, zKey.physicalHeight, 1.0, true, true) ==
			      VolumeMeterCacheAction::Hit,
		      "zero channels with force=true hits on repeat");
	}

	// 8. Scene-switch churn simulation: 16 meters x 50 switches at 2x HiDPI -> N -> 1 per meter.
	constexpr int kMeters = 16;
	constexpr int kSwitches = 50;
	VolumeMeterBackgroundCacheState meters[kMeters];
	bool hasPix[kMeters] = {};
	int allocCount = 0;
	int repaintCount = 0;
	VolumeMeterBackgroundKey key2x = makeBaseMeterKey(2.0);
	for (int s = 0; s < kSwitches; ++s) {
		for (int m = 0; m < kMeters; ++m) {
			auto act = meters[m].Evaluate(key2x, hasPix[m], hasPix[m] ? key2x.physicalWidth : 0,
						      hasPix[m] ? key2x.physicalHeight : 0, 2.0, true, true);
			if (act == VolumeMeterCacheAction::ReallocateAndRepaint) {
				allocCount++;
				repaintCount++;
				hasPix[m] = true;
				meters[m].Commit(key2x);
			} else if (act == VolumeMeterCacheAction::RepaintReusePixmap) {
				repaintCount++;
				meters[m].Commit(key2x);
			}
		}
	}
	check(allocCount == kMeters, "50 scene switches across 16 HiDPI meters allocate once per meter");
	check(repaintCount == kMeters, "50 scene switches across 16 HiDPI meters repaint once per meter");
}

static void testVolumeControlStatePolicy()
{
	using namespace VolumeControlPolicy;

	constexpr std::uint32_t kActive = 1u << 0;
	constexpr std::uint32_t kLocked = 1u << 1;
	constexpr std::uint32_t kGlobal = 1u << 2;
	constexpr std::uint32_t kPinned = 1u << 3;
	constexpr std::uint32_t kHidden = 1u << 4;
	constexpr std::uint32_t kUnassigned = 1u << 5;
	constexpr std::uint32_t kPreview = 1u << 6;

	CategoryState cat;
	check(cat.Evaluate(kActive, true) == CategoryUpdateAction::Apply, "first visible category update applies");
	check(cat.Evaluate(kActive, true) == CategoryUpdateAction::SkipUnchanged,
	      "unchanged category status skips repolish");
	check(cat.Evaluate(kActive | kLocked, true) == CategoryUpdateAction::SkipUnchanged,
	      "Locked bit alone does not trigger category repolish");

	// Every category-affecting bit triggers Apply.
	check(cat.Evaluate(kActive | kGlobal, true) == CategoryUpdateAction::Apply, "Global bit change applies");
	check(cat.Evaluate(kActive | kPinned, true) == CategoryUpdateAction::Apply, "Pinned bit change applies");
	check(cat.Evaluate(kActive | kHidden, true) == CategoryUpdateAction::Apply, "Hidden bit change applies");
	check(cat.Evaluate(kActive | kUnassigned, true) == CategoryUpdateAction::Apply,
	      "Unassigned bit change applies");
	check(cat.Evaluate(kPreview, true) == CategoryUpdateAction::Apply, "Preview/Active change applies");

	// Hidden control skips all intermediate updates and catches up once when shown.
	check(cat.Evaluate(kActive, false) == CategoryUpdateAction::DeferHidden, "hidden control defers apply");
	check(cat.Evaluate(kGlobal, false) == CategoryUpdateAction::DeferHidden,
	      "repeated hidden status change still defers");
	check(cat.Evaluate(kGlobal, true) == CategoryUpdateAction::Apply,
	      "showing control with changed status applies once");
	check(cat.Evaluate(kGlobal, true) == CategoryUpdateAction::SkipUnchanged, "subsequent visible call skips");

	// Hidden round-trip back to last applied status skips even on show.
	check(cat.Evaluate(kActive, false) == CategoryUpdateAction::DeferHidden, "hidden flip away defers");
	check(cat.Evaluate(kGlobal, false) == CategoryUpdateAction::DeferHidden, "hidden flip back defers");
	check(cat.Evaluate(kGlobal, true) == CategoryUpdateAction::SkipUnchanged,
	      "showing control whose status returned to last applied skips");

	// Button state dirty check.
	ButtonsState buttons;
	check(buttons.NeedsUpdate(false, false, false), "initial button state needs update");
	buttons.Commit(false, false, false);
	check(!buttons.NeedsUpdate(false, false, false), "unchanged mute/monitor/warning skips button repolish");
	check(buttons.NeedsUpdate(true, false, false), "mute toggle updates buttons");
	check(buttons.NeedsUpdate(false, true, false), "monitor toggle updates buttons");
	check(buttons.NeedsUpdate(false, false, true), "unassigned warning toggle updates buttons");
	buttons.Commit(true, false, false);
	check(!buttons.NeedsUpdate(true, false, false), "committed mute state skips repeat");
}

static void testDisplayVisibilityPolicy()
{
	DisplayVisibilityPolicy policy;

	// Null display: never emits Enable/Disable.
	check(!policy.HasDisplay(), "starts without display");
	check(!policy.EffectiveEnabled(), "null display is not effectively enabled");
	check(policy.SetExposed(false, false) == DisplayEnableAction::None, "null display expose false is no-op");
	check(policy.SetExposed(true, false) == DisplayEnableAction::None, "null display expose true is no-op");

	// Display created while visible & exposed.
	check(policy.OnDisplayCreated(true, true, true, false) == DisplayEnableAction::None,
	      "newly created exposed display stays enabled");
	check(policy.EffectiveEnabled(), "exposed display is effectively enabled");
	check(!policy.IsPausedByVisibility(), "exposed display is not paused");

	// Occlusion (QEvent::Expose -> isExposed=false) pauses swapchain.
	check(policy.SetExposed(false, true) == DisplayEnableAction::Disable, "occlusion disables display");
	check(!policy.EffectiveEnabled(), "occluded display is not effectively enabled");
	check(policy.IsPausedByVisibility(), "occluded display marks pausedByVisibility");
	check(policy.SetExposed(false, false) == DisplayEnableAction::None, "repeated unexposed is idempotent");

	// Un-occlusion resumes immediately.
	check(policy.SetExposed(true, false) == DisplayEnableAction::Enable, "re-expose re-enables display");
	check(policy.EffectiveEnabled(), "re-exposed display is effectively enabled");
	check(!policy.IsPausedByVisibility(), "re-exposed display clears pausedByVisibility");

	// Minimize / restore transitions.
	check(policy.SetMinimized(true, true) == DisplayEnableAction::Disable, "minimize disables display");
	check(policy.SetMinimized(false, false) == DisplayEnableAction::Enable, "restore re-enables display");

	// Hide / show transitions.
	check(policy.SetVisible(false, true) == DisplayEnableAction::Disable, "hide disables display");
	check(policy.SetVisible(true, false) == DisplayEnableAction::Enable, "show re-enables display");

	// Explicit user disable while exposed must NEVER be overridden by expose transitions.
	check(policy.SetRequestedEnabled(false) == DisplayEnableAction::Disable,
	      "explicit user disable disables display");
	check(!policy.IsPausedByVisibility(), "explicit user disable is not occlusion pause");
	check(policy.SetExposed(false, false) == DisplayEnableAction::None, "occluding user-disabled display is no-op");
	check(policy.SetExposed(true, false) == DisplayEnableAction::None,
	      "re-exposing user-disabled display must stay disabled");
	check(!policy.EffectiveEnabled(), "user-disabled display remains disabled");

	// Explicit user re-enable WHILE occluded resumes ONLY when exposed.
	check(policy.SetExposed(false, false) == DisplayEnableAction::None, "occlude while user-disabled");
	check(policy.SetRequestedEnabled(true) == DisplayEnableAction::None,
	      "re-enabling while occluded stays paused until exposed");
	check(policy.IsPausedByVisibility(), "re-enabled while occluded is marked pausedByVisibility");
	check(!policy.EffectiveEnabled(), "still not effectively enabled while occluded");
	check(policy.SetExposed(true, false) == DisplayEnableAction::Enable,
	      "exposing after occluded re-enable finally enables display");

	// Explicit user disable WHILE occluded is not lost when later exposed.
	check(policy.SetExposed(false, true) == DisplayEnableAction::Disable, "occlude enabled display");
	check(policy.SetRequestedEnabled(false) == DisplayEnableAction::None,
	      "disabling while occluded emits no redundant call");
	check(policy.SetExposed(true, false) == DisplayEnableAction::None,
	      "exposing after disable-while-occluded stays disabled");

	// Explicit disable survives display destruction & recreation.
	policy.OnDisplayDestroyed();
	check(!policy.HasDisplay(), "OnDisplayDestroyed clears hasDisplay");
	check(policy.OnDisplayCreated(true, true, true, false) == DisplayEnableAction::Disable,
	      "explicit disable is re-applied after display recreation");
	check(!policy.EffectiveEnabled(), "recreated display honors explicit disable");

	// Direct external obs_display_set_enabled() caller (OBSBasic::EnablePreviewDisplay) compatibility.
	{
		DisplayVisibilityPolicy ext;
		check(ext.OnDisplayCreated(true, true, true, false) == DisplayEnableAction::None,
		      "external-mode display created enabled");

		// External disables preview and hides widget.
		check(ext.SetVisible(false, /*currentObsEnabled=*/false) == DisplayEnableAction::None,
		      "external disable + hide records requestedEnabled=false");
		check(!ext.IsRequestedEnabled(), "external disable updates requestedEnabled");
		check(ext.SetVisible(true, /*currentObsEnabled=*/false) == DisplayEnableAction::None,
		      "showing without external re-enable does not override external disable");

		// External re-enables preview and shows widget while STILL occluded:
		// must pause immediately and resume only when exposed.
		check(ext.UpdateVisibility(true, /*isExposed=*/false, false, /*currentObsEnabled=*/true) ==
			      DisplayEnableAction::Disable,
		      "external re-enable while occluded pauses until exposed");
		check(ext.SetExposed(true, false) == DisplayEnableAction::Enable,
		      "external re-enable resumes when exposed");

		// Linux PlatformResetsHiddenDisplay() recreation without explicit request adopts fresh display state.
		check(ext.SetVisible(false, /*currentObsEnabled=*/false) == DisplayEnableAction::None,
		      "external disable before Linux reset");
		ext.OnDisplayDestroyed();
		check(ext.OnDisplayCreated(true, true, true, false) == DisplayEnableAction::None,
		      "Linux recreated display without explicit request adopts initialObsEnabled=true");
		check(ext.EffectiveEnabled(), "Linux recreated display is enabled");
	}

	// Display created while window is minimized pauses immediately and resumes on restore.
	{
		DisplayVisibilityPolicy minPolicy;
		check(minPolicy.OnDisplayCreated(true, true, true, /*isMinimized=*/true) ==
			      DisplayEnableAction::Disable,
		      "display created while minimized pauses immediately");
		check(minPolicy.SetMinimized(false, false) == DisplayEnableAction::Enable,
		      "un-minimizing resumes display");
	}
}

int main()
{
	testVolumeMeterCacheKey();
	testVolumeControlStatePolicy();
	testDisplayVisibilityPolicy();

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_volume_meter_cache_and_display_policy: ok");
	return 0;
}
