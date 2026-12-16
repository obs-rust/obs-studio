/* Unit tests for OBS-Studio-Rust cross-platform update policy, manifest parsing,
 * 24h interval gating, macOS first-click rule, and UpdateBadgePolicy (#6911). */

#include "../utility/ObsRustUpdateManifest.hpp"
#include "../utility/UpdateBadgePolicy.hpp"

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

static void test_manifest_parsing()
{
	// Linux / cross-platform manifest: no "windows" object required.
	const std::string linuxManifest = R"({
		"version": "1.0.2",
		"tag": "obs-studio-rust-v1.0.2",
		"channel": "stable",
		"notes": "<p>OBS-Studio-Rust 1.0.2</p>"
	})";
	ObsRustUpdateInfo info;
	std::string err;
	check(ParseObsRustManifestMetadata(linuxManifest, info, err), "parses manifest without windows field");
	check(info.version == "1.0.2", "parsed version matches");
	check(info.tag == "obs-studio-rust-v1.0.2", "parsed tag matches");
	check(info.channel == "stable", "parsed channel matches");
	check(info.notes == "<p>OBS-Studio-Rust 1.0.2</p>", "parsed notes matches");
	check(info.releaseUrl == "https://github.com/obs-rust/obs-studio/releases/tag/obs-studio-rust-v1.0.2",
	      "computed verified release URL");

	// Nightly prerelease manifest with windows object omitted.
	const std::string nightlyManifest = R"({
		"version": "1.0.3-beta.20261216",
		"tag": "obs-studio-rust-v1.0.3-beta.20261216",
		"channel": "nightly"
	})";
	ObsRustUpdateInfo nightlyInfo;
	check(ParseObsRustManifestMetadata(nightlyManifest, nightlyInfo, err), "parses nightly prerelease manifest");
	check(nightlyInfo.channel == "nightly", "nightly channel preserved");
	check(nightlyInfo.notes.empty(), "missing notes defaults to empty");

	// Default channel when omitted.
	const std::string defaultChannel = R"({
		"version": "1.1.0",
		"tag": "obs-studio-rust-v1.1.0"
	})";
	ObsRustUpdateInfo defInfo;
	check(ParseObsRustManifestMetadata(defaultChannel, defInfo, err), "omitted channel defaults to stable");
	check(defInfo.channel == "stable", "default channel is stable");

	// Rejects invalid / tampered manifests.
	ObsRustUpdateInfo bad;
	check(!ParseObsRustManifestMetadata("{not json", bad, err), "rejects malformed json");
	check(!ParseObsRustManifestMetadata(R"({"version":"1.0.2","tag":"obs-studio-rust-v1.0.3"})", bad, err),
	      "rejects mismatched version and tag");
	check(!ParseObsRustManifestMetadata(R"({"version":"bad","tag":"obs-studio-rust-vbad"})", bad, err),
	      "rejects invalid semver");
	check(!ParseObsRustManifestMetadata(R"({"version":"1.0.2","tag":"obs-studio-rust-v1.0.2","channel":"beta"})",
					    bad, err),
	      "rejects unknown channel");

	// HTML summary includes current version, available version, channel, and download guidance on Linux.
	std::string html = FormatObsRustUpdateNotesHtml(info, "1.0.0", true);
	check(html.find("1.0.0") != std::string::npos, "HTML includes current version");
	check(html.find("1.0.2") != std::string::npos, "HTML includes available version");
	check(html.find("AppImage") != std::string::npos, "Linux HTML mentions AppImage/Flatpak/.deb guidance");
}

static void test_urls_and_branches()
{
	check(ObsRustReleasePageUrl("obs-studio-rust-v1.0.2") ==
		      "https://github.com/obs-rust/obs-studio/releases/tag/obs-studio-rust-v1.0.2",
	      "valid stable release URL");
	check(ObsRustReleasePageUrl("obs-studio-rust-v1.0.2-beta.20261216") ==
		      "https://github.com/obs-rust/obs-studio/releases/tag/obs-studio-rust-v1.0.2-beta.20261216",
	      "valid nightly release URL");
	check(ObsRustReleasePageUrl("obs-studio-rust-v1.0.2/../evil").empty(), "rejects path traversal in tag");
	check(ObsRustReleasePageUrl("v1.0.2").empty(), "rejects non-obs-rust tag");
	check(ObsRustReleasePageUrl("obs-studio-rust-v1.0.2?foo=bar").empty(), "rejects query string in tag");

	check(NormalizeObsRustBranch("stable") == "stable", "normalizes stable");
	check(NormalizeObsRustBranch("nightly") == "nightly", "normalizes nightly");
	check(NormalizeObsRustBranch("beta") == "stable", "unknown beta falls back to stable");
	check(NormalizeObsRustBranch("") == "stable", "empty branch falls back to stable");
	check(NormalizeObsRustBranch(nullptr) == "stable", "null branch falls back to stable");
}

static void test_update_decisions_and_cadence()
{
	// Strict no-downgrade comparison.
	check(DecideObsRustUpdate("1.0.0", "1.0.1", "", false) == ObsRustUpdateDecision::UpdateAvailable,
	      "newer version is available");
	check(DecideObsRustUpdate("1.0.1", "1.0.1", "", false) == ObsRustUpdateDecision::UpToDate,
	      "equal version is up to date");
	check(DecideObsRustUpdate("1.0.2-beta.20261216", "1.0.1", "", false) == ObsRustUpdateDecision::UpToDate,
	      "older stable never downgrades nightly");
	check(DecideObsRustUpdate("1.0.0", "1.0.1", "1.0.1", false) == ObsRustUpdateDecision::Skipped,
	      "automatic check honors SkipUpdateVersion");
	check(DecideObsRustUpdate("1.0.0", "1.0.1", "1.0.1", true) == ObsRustUpdateDecision::UpdateAvailable,
	      "manual check overrides SkipUpdateVersion");
	check(DecideObsRustUpdate("1.0.0", "1.0.2", "1.0.1", false) == ObsRustUpdateDecision::UpdateAvailable,
	      "newer version overrides old SkipUpdateVersion");
	check(DecideObsRustUpdate("", "1.0.1", "", false) == ObsRustUpdateDecision::UpToDate,
	      "invalid current version does not trigger update");

	// 24-hour interval gating.
	check(kObsRustUpdateCheckIntervalSec == 86400LL, "check interval is 24 hours");
	check(!ShouldRunScheduledUpdateCheck(100000 + 86399, 100000, 100, 100), "skips check before 24h");
	check(ShouldRunScheduledUpdateCheck(100000 + 86400, 100000, 100, 100), "runs check at 24h");
	check(ShouldRunScheduledUpdateCheck(100000 + 10, 100000, 99, 100), "runs immediately after OBS version bump");
	check(ShouldRunScheduledUpdateCheck(100000, 0, 100, 100), "runs when never checked before");

	// macOS first-click rule.
	check(ShouldTriggerSparkleCheckAfterInit(true), "first-init manual check triggers Sparkle immediately");
	check(!ShouldTriggerSparkleCheckAfterInit(false), "first-init background startup relies on Sparkle auto-check");
}

static void test_badge_policy()
{
	using namespace UpdateBadgePolicy;

	State s;
	check(!ShouldBeVisible(s), "badge hidden when up to date");
	check(!ShouldAnimate(s), "badge does not animate when up to date");
	check(AnimationIntervalMs(s) == 0, "0 timer interval when up to date");

	s.updateAvailable = true;
	check(ShouldBeVisible(s), "badge visible when update available");
	check(!ShouldAnimate(s), "hidden widget does not animate");
	check(AnimationIntervalMs(s) == 0, "0 timer interval when widget not shown");

	s.widgetShown = true;
	check(ShouldAnimate(s), "visible widget animates when update available");
	check(AnimationIntervalMs(s) == kAnimationIntervalMs, "active interval matches kAnimationIntervalMs");

	s.windowMinimized = true;
	check(ShouldBeVisible(s), "still marked available while minimized");
	check(!ShouldAnimate(s), "paused when window minimized");
	check(AnimationIntervalMs(s) == 0, "0 timer interval when minimized");

	s.windowMinimized = false;
	s.reducedMotion = true;
	check(ShouldBeVisible(s), "still visible under reduced motion");
	check(!ShouldAnimate(s), "paused under reduced motion");
	check(AnimationIntervalMs(s) == 0, "0 timer interval under reduced motion");

	float p = AdvancePhase(0.995f);
	check(p >= 0.0f && p < 1.0f && p < 0.5f, "phase wraps cleanly into [0, 1)");
}

int main()
{
	test_manifest_parsing();
	test_urls_and_branches();
	test_update_decisions_and_cadence();
	test_badge_policy();

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_obs_rust_update_policy: ok");
	return 0;
}
