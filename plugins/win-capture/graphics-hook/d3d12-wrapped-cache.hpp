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
		if (!backbuffer12) {
			return {nullptr, false};
		}

		if (cur_idx >= MAX_BUFFERS) {
			Resource11 *wrapped = create_wrapped(backbuffer12);
			return {wrapped, false};
		}

		Entry &slot = entries[cur_idx];
		if (slot.wrapped != nullptr && slot.backbuffer12 == backbuffer12) {
			return {slot.wrapped, true};
		}

		if (slot.wrapped != nullptr) {
			release_wrapped(slot.wrapped);
			slot.wrapped = nullptr;
			slot.backbuffer12 = nullptr;
			flush_context();
		}

		Resource11 *wrapped = create_wrapped(backbuffer12);
		if (!wrapped) {
			return {nullptr, false};
		}

		slot.backbuffer12 = backbuffer12;
		slot.wrapped = wrapped;
		return {wrapped, true};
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
		size_t released = 0;
		for (size_t i = 0; i < MAX_BUFFERS; ++i) {
			if (entries[i].wrapped != nullptr) {
				release_wrapped(entries[i].wrapped);
				entries[i].wrapped = nullptr;
				entries[i].backbuffer12 = nullptr;
				++released;
			}
		}

		clear_state_and_flush();
		return released;
	}

	size_t CachedCount() const
	{
		size_t count = 0;
		for (size_t i = 0; i < MAX_BUFFERS; ++i) {
			if (entries[i].wrapped != nullptr) {
				++count;
			}
		}
		return count;
	}
};
