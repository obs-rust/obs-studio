/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#pragma once

#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>

/* State-keyed cache policy for VolumeMeter::updateBackgroundCache() (#6578).
 *
 * Captures every visual input read when painting the static background pixmap
 * (logical & physical pixel size, DPR, orientation, channel count, bar
 * thickness, disabled/muted palette state, resolved RGBA colors, dB level
 * thresholds, and tick label font/metrics). Fixes the HiDPI bug where
 * backgroundCache.size() == size() always missed at dpr != 1.0, skips
 * redundant QPixmap allocations/repaints when inputs are unchanged (even under
 * force=true), reuses the existing QPixmap backing store when physical surface
 * geometry matches, and skips rebuilding while hidden.
 *
 * Header-only and Qt-free so frontend/tests can verify every transition. */
struct VolumeMeterBackgroundKey {
	int width = 0;
	int height = 0;
	int physicalWidth = 0;
	int physicalHeight = 0;
	std::uint64_t dprBits = 0;
	bool vertical = false;
	int channels = 0;
	int meterThickness = 0;
	bool disabledColors = false;
	std::uint32_t backgroundColor = 0;
	std::uint32_t nominalColor = 0;
	std::uint32_t warningColor = 0;
	std::uint32_t errorColor = 0;
	std::uint32_t majorTickColor = 0;
	std::uint64_t minimumLevelBits = 0;
	std::uint64_t warningLevelBits = 0;
	std::uint64_t errorLevelBits = 0;
	std::uint64_t fontHash = 0;
	int tickTokenWidth = 0;
	int tickTokenHeight = 0;

	bool operator==(const VolumeMeterBackgroundKey &o) const
	{
		return width == o.width && height == o.height && physicalWidth == o.physicalWidth &&
		       physicalHeight == o.physicalHeight && dprBits == o.dprBits && vertical == o.vertical &&
		       channels == o.channels && meterThickness == o.meterThickness &&
		       disabledColors == o.disabledColors && backgroundColor == o.backgroundColor &&
		       nominalColor == o.nominalColor && warningColor == o.warningColor &&
		       errorColor == o.errorColor && majorTickColor == o.majorTickColor &&
		       minimumLevelBits == o.minimumLevelBits && warningLevelBits == o.warningLevelBits &&
		       errorLevelBits == o.errorLevelBits && fontHash == o.fontHash &&
		       tickTokenWidth == o.tickTokenWidth && tickTokenHeight == o.tickTokenHeight;
	}

	bool operator!=(const VolumeMeterBackgroundKey &o) const { return !(*this == o); }
};

namespace VolumeMeterCache {

enum class VolumeMeterCacheAction {
	SkipHidden,
	SkipEmpty,
	SkipNoChannels,
	Hit,
	RepaintReusePixmap,
	ReallocateAndRepaint,
};

inline std::uint64_t NormalizeDoubleBits(double value)
{
	if (std::isnan(value)) {
		return 0x7ff8000000000000ULL;
	}
	if (value == 0.0) {
		return 0ULL;
	}
	std::uint64_t bits = 0;
	std::memcpy(&bits, &value, sizeof(bits));
	return bits;
}

inline std::uint64_t HashFontKey(const char *data, std::size_t length)
{
	std::uint64_t hash = 14695981039346656037ULL;
	if (data) {
		for (std::size_t i = 0; i < length; ++i) {
			hash ^= static_cast<std::uint64_t>(static_cast<unsigned char>(data[i]));
			hash *= 1099511628211ULL;
		}
	}
	hash ^= static_cast<std::uint64_t>(length);
	hash *= 1099511628211ULL;
	return hash;
}

struct VolumeMeterBackgroundCacheState {
	bool valid = false;
	VolumeMeterBackgroundKey key{};

	VolumeMeterCacheAction Evaluate(const VolumeMeterBackgroundKey &next, bool hasPixmap, int pixmapPhysicalWidth,
					int pixmapPhysicalHeight, double pixmapDpr, bool isVisible, bool force) const
	{
		if (!isVisible) {
			return VolumeMeterCacheAction::SkipHidden;
		}
		if (next.width <= 0 || next.height <= 0 || next.physicalWidth <= 0 || next.physicalHeight <= 0) {
			return VolumeMeterCacheAction::SkipEmpty;
		}
		if (!force && next.channels <= 0) {
			return VolumeMeterCacheAction::SkipNoChannels;
		}

		const bool pixmapMatchesSurface = hasPixmap && pixmapPhysicalWidth == next.physicalWidth &&
						  pixmapPhysicalHeight == next.physicalHeight &&
						  NormalizeDoubleBits(pixmapDpr) == next.dprBits;

		if (valid && pixmapMatchesSurface && key == next) {
			return VolumeMeterCacheAction::Hit;
		}

		if (pixmapMatchesSurface) {
			return VolumeMeterCacheAction::RepaintReusePixmap;
		}

		return VolumeMeterCacheAction::ReallocateAndRepaint;
	}

	void Commit(const VolumeMeterBackgroundKey &next)
	{
		key = next;
		valid = true;
	}

	void Invalidate() { valid = false; }
};

} // namespace VolumeMeterCache
