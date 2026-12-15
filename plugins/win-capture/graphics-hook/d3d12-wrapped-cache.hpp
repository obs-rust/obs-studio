#pragma once

#include <cstddef>
#include <cstdint>

template<typename Resource12, typename Resource11, size_t MaxBuffers = 16> struct D3D12WrappedResourceCache {
	static constexpr size_t MAX_BUFFERS = MaxBuffers;

	struct Entry {
		Resource12 *backbuffer12;
		Resource11 *wrapped;
	};

	struct LookupResult {
		Resource11 *wrapped;
		bool cached;
	};

	Entry entries[MAX_BUFFERS];

	template<typename CreateFn, typename ReleaseFn, typename FlushFn>
	LookupResult AcquireOrWrap(uint32_t cur_idx, Resource12 *backbuffer12, CreateFn &&create_wrapped,
				   ReleaseFn &&release_wrapped, FlushFn &&flush_context)
	{
		(void)cur_idx;
		(void)release_wrapped;
		(void)flush_context;
		if (!backbuffer12) {
			return {nullptr, false};
		}

		Resource11 *wrapped = create_wrapped(backbuffer12);
		return {wrapped, false};
	}

	template<typename ReleaseFn> static void FinishFrame(const LookupResult &res, ReleaseFn &&release_wrapped)
	{
		if (res.wrapped && !res.cached) {
			release_wrapped(res.wrapped);
		}
	}

	template<typename ReleaseFn, typename ClearStateAndFlushFn>
	size_t Clear(ReleaseFn &&release_wrapped, ClearStateAndFlushFn &&clear_state_and_flush)
	{
		(void)release_wrapped;
		clear_state_and_flush();
		return 0;
	}

	size_t CachedCount() const { return 0; }
};
