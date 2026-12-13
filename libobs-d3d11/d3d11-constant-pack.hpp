/* Packs a shader's constant values into one buffer per draw
 * (obs-rust/obs-studio#6562). Platform neutral, so the Linux cmocka lane
 * tests it (test/cmocka/test_d3d11_constant_pack.cpp). */

#pragma once

#include <cstddef>
#include <cstdint>
#include <vector>

struct ShaderConstantPack {
	std::vector<uint8_t> data;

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
};
