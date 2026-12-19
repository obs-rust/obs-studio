#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <new>
#include <string>
#include <thread>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include "VstHotPath.hpp"

/* obs-rust/obs-studio#6570 (meta #6559): VST2 audio hot-path regression tests.
 * Verifies:
 *  1. silenceChannels() zeroes only [0..frames) with IEEE-754 +0.0f and leaves
 *     [frames..BLOCK_SIZE) untouched.
 *  2. processAudioBlocks() bounds clears/copies by actual packet frames, handles
 *     multi-block packets and extra/null planes, and performs zero heap
 *     allocations on the RT audio thread.
 *  3. VstActiveEffectSlot allows lock-free / non-blocking audio-thread reads
 *     under control-thread unload/reload contention while draining in-flight
 *     audio readers before effect teardown (zero UAF / data races).
 *  4. VstCachedNames updates via lifecycle/rename events off the audio thread
 *     and formats editor window titles thread-safely. */

static std::atomic<size_t> g_allocations{0};
static void (*const volatile g_raw_free)(void *) = &std::free;

void *operator new(size_t size)
{
	g_allocations.fetch_add(1, std::memory_order_relaxed);
	if (void *p = std::malloc(size ? size : 1)) {
		return p;
	}
	throw std::bad_alloc();
}

void operator delete(void *p) noexcept
{
	g_raw_free(p);
}

void operator delete(void *p, size_t) noexcept
{
	g_raw_free(p);
}

namespace {

constexpr uint32_t kMockMagic = 0x56737450u;
constexpr uint32_t kPoisonMagic = 0xDEADBEEFu;
constexpr float kSentinelValue = 42.25f;

struct MockEffect {
	uint32_t magic = kMockMagic;
	int numInputs = 2;
	int numOutputs = 2;
	std::atomic<bool> alive{true};
	bool sawNonZeroInputOutput = false;
	bool sawCorruptedSentinel = false;
	uint32_t blockSize = obs_vst::kDefaultBlockSize;
	uint32_t processCalls = 0;
	uint32_t totalFramesProcessed = 0;
	void (*processReplacing)(MockEffect *effect, float **inputs, float **outputs, int sampleFrames) = nullptr;
};

void mockGainAndCheckSentinel(MockEffect *effect, float **inputs, float **outputs, int sampleFrames)
{
	if (!effect || effect->magic != kMockMagic || !effect->alive.load(std::memory_order_acquire)) {
		if (effect) {
			effect->sawCorruptedSentinel = true;
		}
		return;
	}
	const size_t frames = static_cast<size_t>(sampleFrames);
	const size_t blockSize = static_cast<size_t>(effect->blockSize);
	const size_t outChans = static_cast<size_t>(effect->numOutputs);

	for (size_t c = 0; c < outChans; ++c) {
		for (size_t i = 0; i < frames; ++i) {
			if (outputs[c][i] != 0.0f) {
				effect->sawNonZeroInputOutput = true;
			}
			outputs[c][i] = inputs[c][i] * 0.5f + static_cast<float>(c + 1);
		}
		for (size_t i = frames; i < blockSize; ++i) {
			if (outputs[c][i] != kSentinelValue) {
				effect->sawCorruptedSentinel = true;
			}
		}
	}
	effect->processCalls++;
	effect->totalFramesProcessed += static_cast<uint32_t>(frames);
}

void mockSimplePassthrough(MockEffect *effect, float **inputs, float **outputs, int sampleFrames)
{
	if (!effect || effect->magic != kMockMagic || !effect->alive.load(std::memory_order_acquire)) {
		std::abort();
	}
	const size_t frames = static_cast<size_t>(sampleFrames);
	const size_t outChans = static_cast<size_t>(effect->numOutputs);
	for (size_t c = 0; c < outChans; ++c) {
		for (size_t i = 0; i < frames; ++i) {
			outputs[c][i] = inputs[c][i] * 0.25f;
		}
	}
}

} // namespace

static void test_silence_channels_bounded_to_frames(void **state)
{
	(void)state;
	constexpr size_t kChannels = 4;
	constexpr size_t kBlock = obs_vst::kDefaultBlockSize;

	std::vector<std::vector<float>> storage(kChannels, std::vector<float>(kBlock, kSentinelValue));
	float *ptrs[kChannels];
	for (size_t c = 0; c < kChannels; ++c) {
		ptrs[c] = storage[c].data();
	}

	const size_t frameCounts[] = {0, 1, 64, 128, 256, 512};
	const uint32_t zeroBits = 0u;

	for (size_t frames : frameCounts) {
		for (size_t c = 0; c < kChannels; ++c) {
			std::fill(storage[c].begin(), storage[c].end(), kSentinelValue);
		}

		const size_t allocsBefore = g_allocations.load(std::memory_order_relaxed);
		obs_vst::silenceChannels(ptrs, kChannels, frames);
		const size_t allocsAfter = g_allocations.load(std::memory_order_relaxed);
		assert_int_equal(allocsAfter - allocsBefore, 0);

		for (size_t c = 0; c < kChannels; ++c) {
			for (size_t i = 0; i < frames; ++i) {
				uint32_t bits = 0;
				std::memcpy(&bits, &storage[c][i], sizeof(bits));
				assert_int_equal(bits, zeroBits);
			}
			for (size_t i = frames; i < kBlock; ++i) {
				assert_true(storage[c][i] == kSentinelValue);
			}
		}
	}
}

static void test_process_blocks_bounded_clear_and_zero_alloc(void **state)
{
	(void)state;
	constexpr size_t kChannels = 4;
	constexpr size_t kMaxPlanes = 8;
	constexpr size_t kBlock = obs_vst::kDefaultBlockSize;

	MockEffect effect;
	effect.numInputs = 4;
	effect.numOutputs = 2;
	effect.processReplacing = mockGainAndCheckSentinel;

	std::vector<std::vector<float>> inStorage(kChannels, std::vector<float>(kBlock, 0.0f));
	std::vector<std::vector<float>> outStorage(kChannels, std::vector<float>(kBlock, kSentinelValue));
	float *inPtrs[kChannels];
	float *outPtrs[kChannels];
	float *refPtrs[kChannels];
	for (size_t c = 0; c < kChannels; ++c) {
		inPtrs[c] = inStorage[c].data();
		outPtrs[c] = outStorage[c].data();
		refPtrs[c] = nullptr;
	}

	obs_vst::ActiveEffectPayload<MockEffect> payload;
	payload.effect = &effect;
	payload.inputs = inPtrs;
	payload.outputs = outPtrs;
	payload.channelrefs = refPtrs;
	payload.numChannels = kChannels;

	// Verify single-pass sub-block packets leave [frames..BLOCK_SIZE) sentinel untouched.
	const uint32_t subBlockSizes[] = {64u, 128u, 256u, 512u};
	for (uint32_t frames : subBlockSizes) {
		for (size_t c = 0; c < kChannels; ++c) {
			std::fill(outStorage[c].begin(), outStorage[c].end(), kSentinelValue);
		}
		std::vector<float> audioCh0(frames);
		std::vector<float> audioCh1(frames);
		for (uint32_t i = 0; i < frames; ++i) {
			audioCh0[i] = static_cast<float>(i) * 0.01f;
			audioCh1[i] = static_cast<float>(i) * -0.02f;
		}
		uint8_t *audioPlanes[kMaxPlanes] = {};
		audioPlanes[0] = reinterpret_cast<uint8_t *>(audioCh0.data());
		audioPlanes[1] = reinterpret_cast<uint8_t *>(audioCh1.data());

		effect.sawNonZeroInputOutput = false;
		effect.sawCorruptedSentinel = false;
		effect.processCalls = 0;
		effect.totalFramesProcessed = 0;

		obs_vst::processAudioBlocks(payload, audioPlanes, kMaxPlanes, frames, kBlock);

		assert_false(effect.sawNonZeroInputOutput);
		assert_false(effect.sawCorruptedSentinel);
		assert_int_equal(effect.processCalls, 1);
		assert_int_equal(effect.totalFramesProcessed, frames);

		for (uint32_t i = 0; i < frames; ++i) {
			const float expected0 = (static_cast<float>(i) * 0.01f) * 0.5f + 1.0f;
			const float expected1 = (static_cast<float>(i) * -0.02f) * 0.5f + 2.0f;
			assert_true(std::fabs(audioCh0[i] - expected0) < 1e-6f);
			assert_true(std::fabs(audioCh1[i] - expected1) < 1e-6f);
		}
		// Sentinel tail [frames..kBlock) must remain untouched.
		for (size_t c = 0; c < kChannels; ++c) {
			for (size_t i = frames; i < kBlock; ++i) {
				assert_true(outStorage[c][i] == kSentinelValue);
			}
		}
	}

	// Verify multi-block packets (768 = 512 + 256, 1024 = 512 + 512, 1300 = 512 + 512 + 276).
	const uint32_t multiSizes[] = {768u, 1024u, 1300u};
	for (uint32_t frames : multiSizes) {
		std::vector<float> audioCh0(frames);
		std::vector<float> audioCh1(frames);
		for (uint32_t i = 0; i < frames; ++i) {
			audioCh0[i] = static_cast<float>(i % 97) * 0.1f;
			audioCh1[i] = static_cast<float>(i % 53) * -0.1f;
		}
		uint8_t *audioPlanes[kMaxPlanes] = {};
		audioPlanes[0] = reinterpret_cast<uint8_t *>(audioCh0.data());
		audioPlanes[1] = reinterpret_cast<uint8_t *>(audioCh1.data());

		effect.processReplacing = mockSimplePassthrough;
		obs_vst::processAudioBlocks(payload, audioPlanes, kMaxPlanes, frames, kBlock);

		for (uint32_t i = 0; i < frames; ++i) {
			const float expected0 = (static_cast<float>(i % 97) * 0.1f) * 0.25f;
			const float expected1 = (static_cast<float>(i % 53) * -0.1f) * 0.25f;
			assert_true(std::fabs(audioCh0[i] - expected0) < 1e-6f);
			assert_true(std::fabs(audioCh1[i] - expected1) < 1e-6f);
		}
	}

	// Steady-state zero heap allocations across 1,000 audio packets.
	std::vector<float> steadyCh0(768, 0.5f);
	std::vector<float> steadyCh1(768, -0.5f);
	uint8_t *steadyPlanes[kMaxPlanes] = {};
	steadyPlanes[0] = reinterpret_cast<uint8_t *>(steadyCh0.data());
	steadyPlanes[1] = reinterpret_cast<uint8_t *>(steadyCh1.data());

	const uint32_t packetPattern[] = {64u, 128u, 256u, 512u, 768u};
	const size_t allocsBefore = g_allocations.load(std::memory_order_relaxed);
	for (int iter = 0; iter < 1000; ++iter) {
		const uint32_t n = packetPattern[static_cast<size_t>(iter) % 5u];
		obs_vst::processAudioBlocks(payload, steadyPlanes, kMaxPlanes, n, kBlock);
	}
	const size_t allocsAfter = g_allocations.load(std::memory_order_relaxed);
	assert_int_equal(allocsAfter - allocsBefore, 0);
}

static void test_active_slot_nonblocking_during_control_unload(void **state)
{
	(void)state;
	obs_vst::VstActiveEffectSlot<MockEffect> slot;

	// Initially empty: tryAcquire returns false immediately.
	{
		auto guard = slot.tryAcquire();
		assert_false(static_cast<bool>(guard));
		assert_false(slot.isPublished());
	}

	MockEffect effect;
	obs_vst::ActiveEffectPayload<MockEffect> payload;
	payload.effect = &effect;
	payload.numChannels = 2;

	slot.publish(payload);
	assert_true(slot.isPublished());

	// Hold an in-flight audio guard on this thread, then start unpublishAndWait() on control thread.
	std::atomic<bool> controlStarted{false};
	std::atomic<bool> controlFinished{false};

	{
		auto inFlightGuard = slot.tryAcquire();
		assert_true(static_cast<bool>(inFlightGuard));
		assert_ptr_equal(inFlightGuard->effect, &effect);

		std::thread controlThread([&]() {
			controlStarted.store(true, std::memory_order_release);
			slot.unpublishAndWait();
			controlFinished.store(true, std::memory_order_release);
		});

		// Wait until controlThread has cleared the published bit and is waiting for inFlightGuard.
		while (slot.isPublished()) {
			std::this_thread::yield();
		}
		assert_true(controlStarted.load(std::memory_order_acquire));
		assert_false(controlFinished.load(std::memory_order_acquire));

		// Audio path MUST NOT block when calling tryAcquire() while control is draining!
		const auto t0 = std::chrono::steady_clock::now();
		const size_t allocsBefore = g_allocations.load(std::memory_order_relaxed);
		auto secondGuard = slot.tryAcquire();
		const size_t allocsAfter = g_allocations.load(std::memory_order_relaxed);
		const auto elapsedMs =
			std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - t0)
				.count();

		assert_false(static_cast<bool>(secondGuard));
		assert_int_equal(allocsAfter - allocsBefore, 0);
		assert_true(elapsedMs < 50);
		assert_false(controlFinished.load(std::memory_order_acquire));

		// Releasing inFlightGuard allows controlThread to complete unpublishAndWait().
		inFlightGuard.reset();
		controlThread.join();
		assert_true(controlFinished.load(std::memory_order_acquire));
	}

	assert_false(slot.isPublished());
}

static void test_active_slot_concurrent_process_and_unload_reload(void **state)
{
	(void)state;
	constexpr size_t kChannels = 2;
	constexpr size_t kMaxPlanes = 8;
	constexpr size_t kBlock = obs_vst::kDefaultBlockSize;

	obs_vst::VstActiveEffectSlot<MockEffect> slot;
	std::atomic<bool> stopAudio{false};
	std::atomic<uint64_t> audioProcessedCount{0};
	std::atomic<uint64_t> audioBypassCount{0};

	std::thread audioThread([&]() {
		float ch0[128];
		float ch1[128];
		uint8_t *planes[kMaxPlanes] = {};
		planes[0] = reinterpret_cast<uint8_t *>(ch0);
		planes[1] = reinterpret_cast<uint8_t *>(ch1);

		while (!stopAudio.load(std::memory_order_acquire)) {
			for (size_t i = 0; i < 128; ++i) {
				ch0[i] = 1.0f;
				ch1[i] = -1.0f;
			}
			auto guard = slot.tryAcquire();
			if (guard) {
				obs_vst::processAudioBlocks(*guard, planes, kMaxPlanes, 128u, kBlock);
				audioProcessedCount.fetch_add(1, std::memory_order_relaxed);
			} else {
				audioBypassCount.fetch_add(1, std::memory_order_relaxed);
				std::this_thread::yield();
			}
		}
	});

	// Control thread repeatedly allocates, publishes, unpublishes+drains, poisons, and frees effects.
	for (int cycle = 0; cycle < 200; ++cycle) {
		auto *effect = new MockEffect();
		effect->numInputs = 2;
		effect->numOutputs = 2;
		effect->processReplacing = mockSimplePassthrough;

		std::vector<float> in0(kBlock, 0.0f);
		std::vector<float> in1(kBlock, 0.0f);
		std::vector<float> out0(kBlock, 0.0f);
		std::vector<float> out1(kBlock, 0.0f);
		float *inPtrs[kChannels] = {in0.data(), in1.data()};
		float *outPtrs[kChannels] = {out0.data(), out1.data()};
		float *refPtrs[kChannels] = {nullptr, nullptr};

		obs_vst::ActiveEffectPayload<MockEffect> payload;
		payload.effect = effect;
		payload.inputs = inPtrs;
		payload.outputs = outPtrs;
		payload.channelrefs = refPtrs;
		payload.numChannels = kChannels;

		slot.publish(payload);

		const uint64_t before = audioProcessedCount.load(std::memory_order_relaxed);
		for (int spin = 0; spin < 2000 && audioProcessedCount.load(std::memory_order_relaxed) == before;
		     ++spin) {
			std::this_thread::yield();
		}

		slot.unpublishAndWait();

		// Once unpublishAndWait() returns, NO audio thread may access effect or buffers.
		// Poisoning and deleting immediately catches any UAF under ASan / TSan / assertions.
		effect->alive.store(false, std::memory_order_release);
		effect->magic = kPoisonMagic;
		delete effect;
	}

	stopAudio.store(true, std::memory_order_release);
	audioThread.join();

	assert_true(audioProcessedCount.load(std::memory_order_relaxed) > 0);
}

static void test_cached_names_lifecycle_and_concurrency(void **state)
{
	(void)state;
	obs_vst::VstCachedNames names;

	// Default fallback before any parent or filter name is set.
	assert_string_equal(names.formatEditorTitle("ReaEQ").c_str(), "VST 2.x - ReaEQ");

	// Filter created with its own name (no parent attached yet).
	names.setFilterName("Voice EQ");
	assert_string_equal(names.formatEditorTitle("ReaEQ").c_str(), "VST 2.x: Voice EQ - ReaEQ");

	// Filter attached to parent source via filter_add.
	names.setSourceName("Mic/Aux");
	assert_string_equal(names.formatEditorTitle("ReaEQ").c_str(), "Mic/Aux: Voice EQ - ReaEQ");

	// Parent renamed via rename signal.
	names.setSourceName("Podcast Mic");
	assert_string_equal(names.formatEditorTitle("ReaEQ").c_str(), "Podcast Mic: Voice EQ - ReaEQ");

	// Filter renamed via rename signal.
	names.setFilterName("De-Esser");
	assert_string_equal(names.formatEditorTitle("ReaEQ").c_str(), "Podcast Mic: De-Esser - ReaEQ");

	// Filter detached from parent via filter_remove.
	names.clearSourceName();
	assert_string_equal(names.formatEditorTitle("ReaEQ").c_str(), "VST 2.x: De-Esser - ReaEQ");

	// Reparented to another source.
	names.setSourceName("Desktop Audio");
	assert_string_equal(names.formatEditorTitle("ReaEQ").c_str(), "Desktop Audio: De-Esser - ReaEQ");

	// Null/empty inputs handled gracefully.
	names.setFilterName(nullptr);
	assert_string_equal(names.formatEditorTitle("ReaEQ").c_str(), "Desktop Audio - ReaEQ");
	names.setSourceName("");
	assert_string_equal(names.formatEditorTitle(nullptr).c_str(), "VST 2.x - ");

	// Concurrent rename writer vs GUI title reader (race-free under TSan/ASan).
	// The renamer waits for the first read, so the reads overlap the renames
	// even when both threads share one CPU (#7285).
	std::atomic<bool> stop{false};
	std::atomic<bool> reading{false};
	std::thread renamer([&]() {
		while (!reading.load(std::memory_order_acquire)) {
			std::this_thread::yield();
		}
		for (int i = 0; i < 5000; ++i) {
			names.setSourceName((i & 1) ? "Mic A" : "Mic B");
			names.setFilterName((i & 1) ? "Filter 1" : "Filter 2");
		}
		stop.store(true, std::memory_order_release);
	});

	size_t reads = 0;
	do {
		std::string title = names.formatEditorTitle("Synth");
		assert_true(title.find("Synth") != std::string::npos);
		reads++;
		reading.store(true, std::memory_order_release);
	} while (!stop.load(std::memory_order_acquire));
	renamer.join();
	assert_true(reads > 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_silence_channels_bounded_to_frames),
		cmocka_unit_test(test_process_blocks_bounded_clear_and_zero_alloc),
		cmocka_unit_test(test_active_slot_nonblocking_during_control_unload),
		cmocka_unit_test(test_active_slot_concurrent_process_and_unload_reload),
		cmocka_unit_test(test_cached_names_lifecycle_and_concurrency),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
