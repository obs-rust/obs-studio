/*****************************************************************************
Copyright (C) 2026 obs-rust contributors.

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
*****************************************************************************/

#pragma once

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <thread>
#include <utility>

namespace obs_vst {

inline constexpr uint32_t kDefaultBlockSize = 512u;

/* Zeroes exactly `numFrames` IEEE-754 float samples per channel (+0.0f is
 * all-bits-zero). Samples at indices >= numFrames are intentionally untouched. */
inline void silenceChannels(float *const *channelData, size_t numChannels, size_t numFrames) noexcept
{
	if (!channelData || numChannels == 0 || numFrames == 0) {
		return;
	}
	const size_t bytes = numFrames * sizeof(float);
	for (size_t channel = 0; channel < numChannels; ++channel) {
		if (channelData[channel]) {
			std::memset(channelData[channel], 0, bytes);
		}
	}
}

/* Immutable audio-thread snapshot published by the control thread only after
 * the effect and its channel buffers are fully initialized. */
template<typename EffectT> struct ActiveEffectPayload {
	EffectT *effect = nullptr;
	float **inputs = nullptr;
	float **outputs = nullptr;
	float **channelrefs = nullptr;
	size_t numChannels = 0;
};

/* Processes `totalFrames` planar audio samples in chunks of at most
 * `blockSize`, bounding output clears and copy-backs to the actual frame count
 * of each pass and performing zero heap allocations. */
template<typename EffectT>
inline void processAudioBlocks(const ActiveEffectPayload<EffectT> &payload, uint8_t *const *audioData, size_t maxPlanes,
			       uint32_t totalFrames, uint32_t blockSize = kDefaultBlockSize) noexcept
{
	if (!payload.effect || !payload.effect->processReplacing || payload.numChannels == 0 || !audioData ||
	    totalFrames == 0 || blockSize == 0) {
		return;
	}

	const uint32_t passes = (totalFrames - 1u) / blockSize + 1u;
	const uint32_t extra = totalFrames % blockSize;
	const size_t effectOutputs = payload.effect->numOutputs > 0 ? static_cast<size_t>(payload.effect->numOutputs)
								    : 0u;
	const size_t copyChannels = (std::min)(effectOutputs, (std::min)(payload.numChannels, maxPlanes));

	for (uint32_t pass = 0; pass < passes; ++pass) {
		const uint32_t frames = (pass == passes - 1u && extra != 0u) ? extra : blockSize;
		const size_t frameOffset = static_cast<size_t>(pass) * static_cast<size_t>(blockSize);

		silenceChannels(payload.outputs, payload.numChannels, static_cast<size_t>(frames));

		for (size_t d = 0; d < payload.numChannels; ++d) {
			if (d < maxPlanes && audioData[d] != nullptr) {
				payload.channelrefs[d] = reinterpret_cast<float *>(audioData[d]) + frameOffset;
			} else {
				payload.channelrefs[d] = payload.inputs[d];
			}
		}

		payload.effect->processReplacing(payload.effect, payload.channelrefs, payload.outputs,
						 static_cast<int>(frames));

		const size_t copyBytes = static_cast<size_t>(frames) * sizeof(float);
		for (size_t c = 0; c < copyChannels; ++c) {
			if (audioData[c] != nullptr) {
				std::memcpy(payload.channelrefs[c], payload.outputs[c], copyBytes);
			}
		}
	}
}

/* Lock-free audio-thread reader guard with atomic publish and drain.
 *
 * State layout (uint64_t):
 *   - Bit 0 (kPublishedBit): 1 when published and accepting audio readers.
 *   - Bits 1..63 (kReaderUnit = 2): number of active in-flight audio readers.
 *
 * RT audio thread calls `tryAcquire()` and destroys the returned `Guard`:
 *   - Never acquires any mutex and never blocks on control-thread teardown.
 *   - Steady-state uncontended cost is one CAS + one fetch_sub.
 *
 * Control thread calls `publish()` and `unpublishAndWait()`:
 *   - Serialized by `controlMutex_` (never touched by the audio thread).
 *   - `unpublishAndWait()` clears kPublishedBit and drains all in-flight audio
 *     readers with acquire-release synchronization before returning, ensuring
 *     the effect and its buffers can be destroyed with zero UAF or races. */
template<typename EffectT> class VstActiveEffectSlot {
public:
	class Guard {
	public:
		Guard() noexcept = default;
		Guard(VstActiveEffectSlot *slot, const ActiveEffectPayload<EffectT> *payload) noexcept
			: slot_(slot),
			  payload_(payload)
		{
		}

		~Guard() noexcept { reset(); }

		Guard(const Guard &) = delete;
		Guard &operator=(const Guard &) = delete;

		Guard(Guard &&other) noexcept : slot_(other.slot_), payload_(other.payload_)
		{
			other.slot_ = nullptr;
			other.payload_ = nullptr;
		}

		Guard &operator=(Guard &&other) noexcept
		{
			if (this != &other) {
				reset();
				slot_ = other.slot_;
				payload_ = other.payload_;
				other.slot_ = nullptr;
				other.payload_ = nullptr;
			}
			return *this;
		}

		void reset() noexcept
		{
			if (slot_) {
				slot_->release();
				slot_ = nullptr;
				payload_ = nullptr;
			}
		}

		explicit operator bool() const noexcept { return payload_ != nullptr; }
		const ActiveEffectPayload<EffectT> *operator->() const noexcept { return payload_; }
		const ActiveEffectPayload<EffectT> &operator*() const noexcept { return *payload_; }

	private:
		VstActiveEffectSlot *slot_ = nullptr;
		const ActiveEffectPayload<EffectT> *payload_ = nullptr;
	};

	VstActiveEffectSlot() noexcept = default;
	~VstActiveEffectSlot() { unpublishAndWait(); }

	VstActiveEffectSlot(const VstActiveEffectSlot &) = delete;
	VstActiveEffectSlot &operator=(const VstActiveEffectSlot &) = delete;

	Guard tryAcquire() noexcept
	{
		uint64_t state = state_.load(std::memory_order_acquire);
		while ((state & kPublishedBit) != 0u) {
			if (state_.compare_exchange_weak(state, state + kReaderUnit, std::memory_order_acquire,
							 std::memory_order_relaxed)) {
				return Guard(this, &payload_);
			}
		}
		return Guard();
	}

	void publish(const ActiveEffectPayload<EffectT> &payload)
	{
		std::lock_guard<std::mutex> lock(controlMutex_);
		unpublishAndWaitLocked();
		payload_ = payload;
		state_.store(kPublishedBit, std::memory_order_release);
	}

	void unpublishAndWait()
	{
		std::lock_guard<std::mutex> lock(controlMutex_);
		unpublishAndWaitLocked();
	}

	bool isPublished() const noexcept { return (state_.load(std::memory_order_acquire) & kPublishedBit) != 0u; }

private:
	static constexpr uint64_t kPublishedBit = 1u;
	static constexpr uint64_t kReaderUnit = 2u;

	void release() noexcept { state_.fetch_sub(kReaderUnit, std::memory_order_release); }

	void unpublishAndWaitLocked() noexcept
	{
		const uint64_t prev = state_.fetch_and(~kPublishedBit, std::memory_order_acq_rel);
		if ((prev & ~kPublishedBit) == 0u) {
			return;
		}
		while ((state_.load(std::memory_order_acquire) & ~kPublishedBit) != 0u) {
			std::this_thread::yield();
		}
	}

	std::atomic<uint64_t> state_{0u};
	std::mutex controlMutex_;
	ActiveEffectPayload<EffectT> payload_{};
};

/* Thread-safe cache of parent source and filter names updated only on
 * lifecycle/rename callbacks and read on the GUI thread when opening the
 * editor window (never touched on the RT audio thread). */
class VstCachedNames {
public:
	void setSourceName(const char *name)
	{
		std::lock_guard<std::mutex> lock(mutex_);
		if (name && *name) {
			sourceName_.assign(name);
		} else {
			sourceName_.clear();
		}
	}

	void setFilterName(const char *name)
	{
		std::lock_guard<std::mutex> lock(mutex_);
		if (name && *name) {
			filterName_.assign(name);
		} else {
			filterName_.clear();
		}
	}

	void clearSourceName()
	{
		std::lock_guard<std::mutex> lock(mutex_);
		sourceName_.clear();
	}

	std::pair<std::string, std::string> snapshot() const
	{
		std::lock_guard<std::mutex> lock(mutex_);
		return {sourceName_, filterName_};
	}

	std::string formatEditorTitle(const char *effectName) const
	{
		std::lock_guard<std::mutex> lock(mutex_);
		const std::string &src = sourceName_.empty() ? fallbackSourceName() : sourceName_;
		const char *fx = effectName ? effectName : "";
		if (filterName_.empty()) {
			return src + " - " + fx;
		}
		return src + ": " + filterName_ + " - " + fx;
	}

private:
	static const std::string &fallbackSourceName()
	{
		static const std::string kFallback = "VST 2.x";
		return kFallback;
	}

	mutable std::mutex mutex_;
	std::string sourceName_;
	std::string filterName_;
};

} // namespace obs_vst
