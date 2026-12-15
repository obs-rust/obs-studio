/* Packs a shader's constant values into one buffer per draw
 * (obs-rust/obs-studio#6562). Platform neutral, so the Linux cmocka lane
 * tests it (test/cmocka/test_d3d11_constant_pack.cpp). */

#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <vector>

struct ShaderConstantPack {
	std::vector<uint8_t> data;
	std::vector<uint8_t> lastUploaded;
	bool dirty = true;
	bool uploaded = false;

	/* Pre-sizes internal buffers once at shader build time. */
	void Reserve(size_t size)
	{
		data.reserve(size);
		lastUploaded.reserve(size);
	}

	/* Starts a new pack of `size` bytes. */
	void Reset(size_t size)
	{
		data.clear(); /* keeps capacity: no allocation after the first draw */
		data.reserve(size);
	}

	/* Appends `value` at byte offset `pos`, zero-padding any gap left by
	 * register alignment. */
	void Put(size_t pos, const std::vector<uint8_t> &value)
	{
		if (pos > data.size()) {
			data.resize(pos, 0);
		}
		data.insert(data.end(), value.begin(), value.end());
	}

	/* Marks constant data modified since last GPU upload. */
	void MarkDirty() { dirty = true; }

	/* Invalidates GPU buffer contents (e.g. initial build or device rebuild). */
	void Invalidate()
	{
		dirty = true;
		uploaded = false;
		lastUploaded.clear();
	}

	/* Baseline stub (RED): always repacks every draw. */
	bool CanSkipPack(size_t expectedSize) const
	{
		(void)expectedSize;
		return false;
	}

	/* Baseline stub (RED): always uploads whenever constant data is non-empty. */
	bool NeedsUpload() const { return !data.empty(); }

	/* Records that `data` was uploaded to the GPU constant buffer. */
	void MarkUploaded()
	{
		uploaded = true;
		dirty = false;
	}
};
