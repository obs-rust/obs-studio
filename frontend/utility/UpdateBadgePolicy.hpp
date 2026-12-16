#pragma once

/* Pure policy for the status-bar UpdateBadgeButton (#6911). Kept free of Qt
 * headers so plain C++ unit tests and the widget share one source of truth. */

#include <cstdint>

namespace UpdateBadgePolicy {

struct State {
	bool updateAvailable = false;
	bool widgetShown = false;
	bool windowMinimized = false;
	bool reducedMotion = false;
};

/* Subtle neon-orange sheen (~20 Hz when visible, 0 Hz when hidden/minimized/
 * reduced-motion/up-to-date, respecting #1273 and #6578). */
inline constexpr int kAnimationIntervalMs = 50;
inline constexpr float kPhaseStep = 0.015f;

/* OBS-Studio-Rust brand neon-orange palette (matches obs-rust.com --rust / --rust-hi). */
inline constexpr uint32_t kColorBaseRgb = 0xe8631a;
inline constexpr uint32_t kColorMidRgb = 0xff8a3d;
inline constexpr uint32_t kColorHighlightRgb = 0xffa05c;

inline bool ShouldBeVisible(const State &state)
{
	return state.updateAvailable;
}

inline bool ShouldAnimate(const State &state)
{
	return state.updateAvailable && state.widgetShown && !state.windowMinimized && !state.reducedMotion;
}

inline int AnimationIntervalMs(const State &state)
{
	return ShouldAnimate(state) ? kAnimationIntervalMs : 0;
}

inline float AdvancePhase(float phase)
{
	float next = phase + kPhaseStep;
	if (next >= 1.0f || next < 0.0f) {
		next = next - static_cast<float>(static_cast<int>(next));
		if (next < 0.0f) {
			next += 1.0f;
		}
	}
	return next;
}

} // namespace UpdateBadgePolicy
