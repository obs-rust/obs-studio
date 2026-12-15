/* Packs a shader's constant values into one buffer per draw
 * (obs-rust/obs-studio#6562). Platform neutral, so the Linux cmocka lane
 * tests it (test/cmocka/test_d3d11_constant_pack.cpp and
 * test/cmocka/test_d3d11_upload_and_pipeline_state.cpp). */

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

	/* Pre-sizes internal buffers once at shader build time so draws allocate
	 * no heap memory even on the first upload. */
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

	/* Invalidates GPU buffer contents (initial build or device Rebuild()). */
	void Invalidate()
	{
		dirty = true;
		uploaded = false;
		lastUploaded.clear();
	}

	/* True once all constant params have been validated and uploaded and no
	 * constant param has changed since that upload. */
	bool CanSkipPack(size_t expectedSize) const
	{
		return uploaded && !dirty && lastUploaded.size() == expectedSize;
	}

	/* True when `data` must be mapped and copied into the GPU constant buffer.
	 * Skips Map(WRITE_DISCARD) when a param changed and reverted to the exact
	 * bytes already in the GPU buffer, or when the shader has no constants. */
	bool NeedsUpload() const
	{
		if (data.empty()) {
			return false;
		}
		if (!uploaded || lastUploaded.size() != data.size()) {
			return true;
		}
		return std::memcmp(lastUploaded.data(), data.data(), data.size()) != 0;
	}

	/* Records that `data` is now live in the GPU constant buffer. Call only
	 * after Map/memcpy/Unmap succeeds (or when NeedsUpload() was false). */
	void MarkUploaded()
	{
		if (data.empty()) {
			lastUploaded.clear();
		} else {
			if (lastUploaded.size() != data.size()) {
				lastUploaded.resize(data.size());
			}
			std::memcpy(lastUploaded.data(), data.data(), data.size());
		}
		uploaded = true;
		dirty = false;
	}
};
