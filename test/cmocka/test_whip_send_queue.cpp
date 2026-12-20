// C++ headers go before cmocka.h because cmocka.h defines macros that clash
// with standard library headers and needs stdint.h first on macOS.
#include "whip-rtp-timestamp.h"
#include "whip-send-queue.h"

#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <mutex>
#include <stdexcept>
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

namespace {

struct TestPacketMeta {
	uint32_t timestamp = 0;
	uint32_t track_id = 0;
	bool is_video = false;
	uint16_t *layer_seq = nullptr;
	uint32_t ssrc = 0;
	std::string rid;
	uint16_t fragment_count = 1;
};

struct RecordedPacket {
	uint32_t track_id = 0;
	uint32_t timestamp = 0;
	uint32_t ssrc = 0;
	uint16_t start_seq = 0;
	std::string rid;
	std::vector<uint8_t> payload;
};

/*
 * Allocate a refcounted encoder_packet matching libobs's
 * obs_encoder_packet_create_instance() layout so libobs's real
 * obs_encoder_packet_ref() / obs_encoder_packet_release() manage its lifetime.
 */
struct encoder_packet make_refcounted_packet(const std::vector<uint8_t> &payload, enum obs_encoder_type type,
					     int64_t dts_usec)
{
	struct encoder_packet pkt = {};
	pkt.type = type;
	pkt.dts_usec = dts_usec;
	pkt.pts = dts_usec;
	pkt.dts = dts_usec;
	pkt.size = payload.size();
	if (!payload.empty()) {
		long *p_refs = static_cast<long *>(bmalloc(payload.size() + sizeof(long)));
		*p_refs = 1;
		pkt.data = reinterpret_cast<uint8_t *>(p_refs + 1);
		memcpy(pkt.data, payload.data(), payload.size());
	}
	return pkt;
}

/*
 * One-shot gate between the test thread and the send worker. WaitFor() polls
 * an atomic flag under a deadline instead of std::condition_variable::wait_for:
 * the MSVC STL links its timed wait (_Cnd_timedwait_for_unchecked) statically
 * and assumes msvcp140's real _Mtx_t/_Cnd_t layout, which Wine's builtin
 * msvcp140 only matches from Wine 10.1 on (wine 757bd790, 40b0ede2). Under
 * Wine 10.0, the Windows Tier 2 lane, a timed waiter never really releases
 * its mutex, so the other thread blocks in Open() until the wait times out.
 * The bound only turns a hang into a failure.
 */
class SyncGate {
public:
	void Open() { open_.store(true, std::memory_order_release); }

	bool WaitFor(std::chrono::milliseconds timeout)
	{
		const auto deadline = std::chrono::steady_clock::now() + timeout;
		while (!open_.load(std::memory_order_acquire)) {
			if (std::chrono::steady_clock::now() >= deadline) {
				return false;
			}
			std::this_thread::sleep_for(std::chrono::milliseconds(1));
		}
		return true;
	}

private:
	std::atomic<bool> open_{false};
};

int run_benchmark_if_requested()
{
	const char *bench_env = std::getenv("WHIP_SEND_QUEUE_BENCH");
	if (!bench_env || bench_env[0] != '1') {
		return -1;
	}

	constexpr size_t burst_count = 8;
	const std::thread::id producer_tid = std::this_thread::get_id();
	std::atomic<bool> on_producer{false};
	std::atomic<size_t> sent_count{0};

	WHIPSendQueue<TestPacketMeta> queue(64, 1024 * 1024);
	if (!queue.Start([&](const struct encoder_packet &, TestPacketMeta &) -> WHIPSendOutcome {
		    const size_t idx = sent_count.fetch_add(1, std::memory_order_relaxed);
		    if (idx == 0) {
			    on_producer.store(std::this_thread::get_id() == producer_tid, std::memory_order_relaxed);
			    std::this_thread::sleep_for(std::chrono::milliseconds(100));
		    }
		    return WHIPSendOutcome::Sent();
	    })) {
		fprintf(stderr, "benchmark queue start failed\n");
		return 1;
	}

	std::vector<struct encoder_packet> packets;
	packets.reserve(burst_count);
	for (size_t i = 0; i < burst_count; ++i) {
		std::vector<uint8_t> payload(1200, static_cast<uint8_t>(i + 1));
		packets.push_back(make_refcounted_packet(payload, OBS_ENCODER_VIDEO, static_cast<int64_t>(i * 16667)));
	}

	const auto t0 = std::chrono::steady_clock::now();
	for (size_t i = 0; i < burst_count; ++i) {
		TestPacketMeta meta = {};
		meta.timestamp = static_cast<uint32_t>(i * 1500);
		meta.is_video = true;
		if (queue.Enqueue(&packets[i], std::move(meta)) != WHIPSendEnqueueResult::Enqueued) {
			fprintf(stderr, "benchmark enqueue %zu failed\n", i);
			return 1;
		}
	}
	const auto t1 = std::chrono::steady_clock::now();

	for (auto &pkt : packets) {
		obs_encoder_packet_release(&pkt);
	}
	queue.Stop(true);

	const auto elapsed_us = std::chrono::duration_cast<std::chrono::microseconds>(t1 - t0).count();
	const WHIPSendQueueStats stats = queue.Stats();
	fprintf(stdout, "BENCH producer_us=%lld sent=%zu on_producer=%d\n", static_cast<long long>(elapsed_us),
		stats.sent_packets, on_producer.load(std::memory_order_relaxed) ? 1 : 0);
	fflush(stdout);
	return 0;
}

} // namespace

static void test_throttled_send_off_producer_thread(void **state)
{
	(void)state;
	const long allocs_before = bnum_allocs();
	const std::thread::id producer_tid = std::this_thread::get_id();

	SyncGate first_send_entered;
	SyncGate release_sink;
	std::mutex rec_mutex;
	std::vector<RecordedPacket> recorded;
	std::atomic<bool> sent_on_producer{false};
	std::atomic<size_t> calls{0};

	WHIPSendQueue<TestPacketMeta> queue(32, 1024 * 1024);
	assert_true(queue.Start([&](const struct encoder_packet &pkt, TestPacketMeta &meta) -> WHIPSendOutcome {
		const size_t call_idx = calls.fetch_add(1, std::memory_order_relaxed);
		const bool same_thread = (std::this_thread::get_id() == producer_tid);
		if (same_thread) {
			sent_on_producer.store(true, std::memory_order_relaxed);
		}
		if (call_idx == 0) {
			first_send_entered.Open();
			if (same_thread) {
				/* Baseline synchronous path: simulate throttled send without self-deadlock. */
				std::this_thread::sleep_for(std::chrono::milliseconds(100));
			} else {
				if (!release_sink.WaitFor(std::chrono::seconds(5))) {
					return WHIPSendOutcome::Fatal("sink gate timed out");
				}
			}
		}

		RecordedPacket rec;
		rec.track_id = meta.track_id;
		rec.timestamp = meta.timestamp;
		rec.payload.assign(pkt.data, pkt.data + pkt.size);
		{
			std::lock_guard<std::mutex> lock(rec_mutex);
			recorded.push_back(std::move(rec));
		}
		return WHIPSendOutcome::Sent();
	}));

	constexpr size_t burst = 8;
	for (size_t i = 0; i < burst; ++i) {
		std::vector<uint8_t> data = {static_cast<uint8_t>(0xA0 + i), static_cast<uint8_t>(i),
					     static_cast<uint8_t>(0xFF - i)};
		struct encoder_packet pkt =
			make_refcounted_packet(data, OBS_ENCODER_VIDEO, static_cast<int64_t>(i * 33333));
		TestPacketMeta meta = {};
		meta.track_id = 1;
		meta.timestamp = static_cast<uint32_t>(1000 + i * 3000);
		meta.is_video = true;

		const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, std::move(meta));
		/* Producer releases its reference immediately; worker must retain ownership via refcount. */
		obs_encoder_packet_release(&pkt);
		assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::Enqueued));
	}

	/* All 8 packets were enqueued BEFORE release_sink was opened. */
	assert_true(first_send_entered.WaitFor(std::chrono::seconds(5)));
	release_sink.Open();
	queue.Stop(true);

	assert_false(sent_on_producer.load(std::memory_order_relaxed));

	const WHIPSendQueueStats stats = queue.Stats();
	assert_int_equal(static_cast<int>(stats.sent_packets), static_cast<int>(burst));
	assert_int_equal(static_cast<int>(stats.sent_bytes), static_cast<int>(burst * 3));
	assert_int_equal(static_cast<int>(stats.dropped_packets), 0);
	assert_int_equal(static_cast<int>(stats.send_errors), 0);
	assert_int_equal(static_cast<int>(recorded.size()), static_cast<int>(burst));

	for (size_t i = 0; i < burst; ++i) {
		assert_int_equal(static_cast<int>(recorded[i].track_id), 1);
		assert_int_equal(static_cast<int>(recorded[i].timestamp), static_cast<int>(1000 + i * 3000));
		assert_int_equal(static_cast<int>(recorded[i].payload.size()), 3);
		assert_int_equal(recorded[i].payload[0], static_cast<uint8_t>(0xA0 + i));
		assert_int_equal(recorded[i].payload[1], static_cast<uint8_t>(i));
		assert_int_equal(recorded[i].payload[2], static_cast<uint8_t>(0xFF - i));
	}

	assert_int_equal(bnum_allocs(), allocs_before);
}

static void test_strict_per_track_and_simulcast_ordering(void **state)
{
	(void)state;
	const long allocs_before = bnum_allocs();

	struct whip_rtp_clock audio_clock = {1000, 0};
	struct whip_rtp_clock video_clock_0 = {5000, 0};
	struct whip_rtp_clock video_clock_1 = {9000, 0};
	uint16_t seq_layer_0 = 10;
	uint16_t seq_layer_1 = 200;

	std::mutex rec_mutex;
	std::vector<RecordedPacket> recorded;

	WHIPSendQueue<TestPacketMeta> queue(64, 1024 * 1024);
	assert_true(queue.Start([&](const struct encoder_packet &pkt, TestPacketMeta &meta) -> WHIPSendOutcome {
		RecordedPacket rec;
		rec.track_id = meta.track_id;
		rec.timestamp = meta.timestamp;
		rec.ssrc = meta.ssrc;
		rec.rid = meta.rid;
		if (meta.is_video && meta.layer_seq) {
			rec.start_seq = *meta.layer_seq;
			*meta.layer_seq = static_cast<uint16_t>(*meta.layer_seq + meta.fragment_count);
		}
		rec.payload.assign(pkt.data, pkt.data + pkt.size);
		{
			std::lock_guard<std::mutex> lock(rec_mutex);
			recorded.push_back(std::move(rec));
		}
		return WHIPSendOutcome::Sent();
	}));

	struct InputSpec {
		uint32_t track_id;
		enum obs_encoder_type type;
		int64_t dts_usec;
		uint32_t ssrc;
		const char *rid;
		uint16_t *seq_ptr;
		uint16_t fragments;
		uint8_t tag;
	};

	const InputSpec specs[] = {
		{0, OBS_ENCODER_AUDIO, 0, 100, "", nullptr, 1, 0x01},
		{1, OBS_ENCODER_VIDEO, 0, 101, "0", &seq_layer_0, 3, 0x10},
		{2, OBS_ENCODER_VIDEO, 0, 102, "1", &seq_layer_1, 5, 0x20},
		{0, OBS_ENCODER_AUDIO, 20000, 100, "", nullptr, 1, 0x02},
		{1, OBS_ENCODER_VIDEO, 33333, 101, "0", &seq_layer_0, 2, 0x11},
		{2, OBS_ENCODER_VIDEO, 33333, 102, "1", &seq_layer_1, 4, 0x21},
	};

	std::vector<uint32_t> expected_timestamps;
	for (const auto &spec : specs) {
		std::vector<uint8_t> data = {spec.tag, static_cast<uint8_t>(spec.track_id)};
		struct encoder_packet pkt = make_refcounted_packet(data, spec.type, spec.dts_usec);

		TestPacketMeta meta = {};
		meta.track_id = spec.track_id;
		meta.is_video = (spec.type == OBS_ENCODER_VIDEO);
		meta.ssrc = spec.ssrc;
		meta.rid = spec.rid;
		meta.layer_seq = spec.seq_ptr;
		meta.fragment_count = spec.fragments;
		if (spec.track_id == 0) {
			meta.timestamp = whip_rtp_clock_next(&audio_clock, spec.dts_usec, 48000);
		} else if (spec.track_id == 1) {
			meta.timestamp = whip_rtp_clock_next(&video_clock_0, spec.dts_usec, 90000);
		} else {
			meta.timestamp = whip_rtp_clock_next(&video_clock_1, spec.dts_usec, 90000);
		}
		expected_timestamps.push_back(meta.timestamp);

		const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, std::move(meta));
		obs_encoder_packet_release(&pkt);
		assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::Enqueued));
	}

	queue.Stop(true);

	assert_int_equal(static_cast<int>(recorded.size()), 6);
	for (size_t i = 0; i < 6; ++i) {
		assert_int_equal(static_cast<int>(recorded[i].track_id), static_cast<int>(specs[i].track_id));
		assert_int_equal(static_cast<int>(recorded[i].timestamp), static_cast<int>(expected_timestamps[i]));
		assert_int_equal(static_cast<int>(recorded[i].ssrc), static_cast<int>(specs[i].ssrc));
		assert_string_equal(recorded[i].rid.c_str(), specs[i].rid);
		assert_int_equal(recorded[i].payload[0], specs[i].tag);
	}
	assert_int_equal(recorded[1].start_seq, 10);
	assert_int_equal(recorded[4].start_seq, 13);
	assert_int_equal(seq_layer_0, 15);
	assert_int_equal(recorded[2].start_seq, 200);
	assert_int_equal(recorded[5].start_seq, 205);
	assert_int_equal(seq_layer_1, 209);

	assert_int_equal(bnum_allocs(), allocs_before);
}

static void test_bounded_packet_and_byte_overflow_drops_nonblocking(void **state)
{
	(void)state;
	const long allocs_before = bnum_allocs();
	const std::thread::id producer_tid = std::this_thread::get_id();

	/* Part 1: packet count bound (max_packets = 4, including in-flight). */
	{
		SyncGate release_sink;
		std::mutex rec_mutex;
		std::vector<uint8_t> received;
		std::atomic<size_t> calls{0};

		WHIPSendQueue<TestPacketMeta> queue(4, 1024 * 1024);
		assert_true(queue.Start([&](const struct encoder_packet &pkt, TestPacketMeta &) -> WHIPSendOutcome {
			if (calls.fetch_add(1, std::memory_order_relaxed) == 0 &&
			    std::this_thread::get_id() != producer_tid) {
				if (!release_sink.WaitFor(std::chrono::seconds(5))) {
					return WHIPSendOutcome::Fatal("sink gate timed out");
				}
			}
			std::lock_guard<std::mutex> lock(rec_mutex);
			received.push_back(pkt.data[0]);
			return WHIPSendOutcome::Sent();
		}));

		for (size_t i = 0; i < 6; ++i) {
			std::vector<uint8_t> payload = {static_cast<uint8_t>(i)};
			const enum obs_encoder_type type = (i == 5) ? OBS_ENCODER_AUDIO : OBS_ENCODER_VIDEO;
			struct encoder_packet pkt =
				make_refcounted_packet(payload, type, static_cast<int64_t>(i * 1000));
			TestPacketMeta meta = {};
			meta.is_video = (type == OBS_ENCODER_VIDEO);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, std::move(meta));
			obs_encoder_packet_release(&pkt);

			const WHIPSendEnqueueResult expected = (i < 4) ? WHIPSendEnqueueResult::Enqueued
								       : WHIPSendEnqueueResult::DroppedFull;
			assert_int_equal(static_cast<int>(res), static_cast<int>(expected));
		}

		release_sink.Open();
		queue.Stop(true);

		const WHIPSendQueueStats stats = queue.Stats();
		assert_int_equal(static_cast<int>(stats.sent_packets), 4);
		assert_int_equal(static_cast<int>(stats.dropped_packets), 2);
		assert_int_equal(static_cast<int>(stats.dropped_video_packets), 1);
		assert_int_equal(static_cast<int>(stats.peak_packets), 4);
		assert_int_equal(static_cast<int>(received.size()), 4);
		for (size_t i = 0; i < 4; ++i) {
			assert_int_equal(received[i], static_cast<uint8_t>(i));
		}
	}

	/* Part 2: byte bound (max_bytes = 64) + oversized single packet (65 bytes). */
	{
		SyncGate release_sink;
		std::atomic<size_t> calls{0};

		WHIPSendQueue<TestPacketMeta> queue(16, 64);
		assert_true(queue.Start([&](const struct encoder_packet &, TestPacketMeta &) -> WHIPSendOutcome {
			if (calls.fetch_add(1, std::memory_order_relaxed) == 0 &&
			    std::this_thread::get_id() != producer_tid) {
				if (!release_sink.WaitFor(std::chrono::seconds(5))) {
					return WHIPSendOutcome::Fatal("sink gate timed out");
				}
			}
			return WHIPSendOutcome::Sent();
		}));

		/* Oversized single packet rejected immediately even when idle. */
		{
			std::vector<uint8_t> big(65, 0xCC);
			struct encoder_packet pkt = make_refcounted_packet(big, OBS_ENCODER_VIDEO, 0);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::DroppedFull));
		}

		/* Two 32-byte packets fill the 64-byte budget; a 1-byte third packet overflows. */
		for (int i = 0; i < 2; ++i) {
			std::vector<uint8_t> chunk(32, static_cast<uint8_t>(i + 1));
			struct encoder_packet pkt = make_refcounted_packet(chunk, OBS_ENCODER_VIDEO, i * 1000);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::Enqueued));
		}
		{
			std::vector<uint8_t> extra(1, 0xEE);
			struct encoder_packet pkt = make_refcounted_packet(extra, OBS_ENCODER_VIDEO, 3000);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::DroppedFull));
		}

		release_sink.Open();
		queue.Stop(true);

		const WHIPSendQueueStats stats = queue.Stats();
		assert_int_equal(static_cast<int>(stats.sent_packets), 2);
		assert_int_equal(static_cast<int>(stats.sent_bytes), 64);
		assert_int_equal(static_cast<int>(stats.dropped_packets), 2);
		assert_int_equal(static_cast<int>(stats.dropped_bytes), 66);
		assert_int_equal(static_cast<int>(stats.peak_bytes), 64);
	}

	assert_int_equal(bnum_allocs(), allocs_before);
}

static void test_send_error_and_exception_propagation(void **state)
{
	(void)state;
	const long allocs_before = bnum_allocs();
	const std::thread::id producer_tid = std::this_thread::get_id();

	/* Part 1: non-fatal error return and thrown std::exception both propagate without killing worker. */
	{
		std::mutex err_mutex;
		std::vector<std::pair<std::string, bool>> errors;
		std::atomic<size_t> calls{0};

		WHIPSendQueue<TestPacketMeta> queue(16, 65536);
		assert_true(queue.Start(
			[&](const struct encoder_packet &, TestPacketMeta &) -> WHIPSendOutcome {
				const size_t idx = calls.fetch_add(1, std::memory_order_relaxed);
				if (idx == 0) {
					return WHIPSendOutcome::Error("srtp encrypt failed");
				}
				if (idx == 1) {
					throw std::runtime_error("track closed");
				}
				if (idx == 2) {
					return WHIPSendOutcome::Skipped();
				}
				return WHIPSendOutcome::Sent();
			},
			[&](const std::string &msg, bool fatal) {
				std::lock_guard<std::mutex> lock(err_mutex);
				errors.emplace_back(msg, fatal);
			}));

		for (int i = 0; i < 4; ++i) {
			std::vector<uint8_t> payload(10, static_cast<uint8_t>(i));
			struct encoder_packet pkt = make_refcounted_packet(payload, OBS_ENCODER_VIDEO, i * 1000);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::Enqueued));
		}

		queue.Stop(true);

		const WHIPSendQueueStats stats = queue.Stats();
		assert_int_equal(static_cast<int>(stats.sent_packets), 1);
		assert_int_equal(static_cast<int>(stats.sent_bytes), 10);
		assert_int_equal(static_cast<int>(stats.skipped_packets), 1);
		assert_int_equal(static_cast<int>(stats.send_errors), 2);
		assert_false(stats.failed);
		assert_int_equal(static_cast<int>(errors.size()), 2);
		assert_string_equal(errors[0].first.c_str(), "srtp encrypt failed");
		assert_false(errors[0].second);
		assert_string_equal(errors[1].first.c_str(), "track closed");
		assert_false(errors[1].second);
	}

	/* Part 2: fatal error latches failed state, drops queued packets cleanly, rejects subsequent enqueues. */
	{
		SyncGate release_sink;
		SyncGate fatal_seen;
		std::mutex err_mutex;
		std::vector<std::pair<std::string, bool>> errors;
		std::atomic<size_t> calls{0};

		WHIPSendQueue<TestPacketMeta> queue(16, 65536);
		assert_true(queue.Start(
			[&](const struct encoder_packet &, TestPacketMeta &) -> WHIPSendOutcome {
				calls.fetch_add(1, std::memory_order_relaxed);
				if (std::this_thread::get_id() != producer_tid) {
					if (!release_sink.WaitFor(std::chrono::seconds(5))) {
						return WHIPSendOutcome::Fatal("sink gate timed out");
					}
				}
				return WHIPSendOutcome::Fatal("transport fatal");
			},
			[&](const std::string &msg, bool fatal) {
				{
					std::lock_guard<std::mutex> lock(err_mutex);
					errors.emplace_back(msg, fatal);
				}
				if (fatal) {
					fatal_seen.Open();
				}
			}));

		for (int i = 0; i < 4; ++i) {
			std::vector<uint8_t> payload(8, static_cast<uint8_t>(i));
			struct encoder_packet pkt = make_refcounted_packet(payload, OBS_ENCODER_VIDEO, i * 1000);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			if (i == 0) {
				assert_int_equal(static_cast<int>(res),
						 static_cast<int>(WHIPSendEnqueueResult::Enqueued));
			}
		}

		release_sink.Open();
		assert_true(fatal_seen.WaitFor(std::chrono::seconds(5)));

		{
			std::vector<uint8_t> after_payload(4, 0x99);
			struct encoder_packet pkt = make_refcounted_packet(after_payload, OBS_ENCODER_VIDEO, 9000);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::Failed));
		}

		queue.Stop(true);

		const WHIPSendQueueStats stats = queue.Stats();
		assert_true(stats.failed);
		assert_string_equal(stats.last_error.c_str(), "transport fatal");
		assert_int_equal(static_cast<int>(calls.load(std::memory_order_relaxed)), 1);
		assert_int_equal(static_cast<int>(stats.sent_packets), 0);
		assert_int_equal(static_cast<int>(errors.size()), 1);
		assert_true(errors[0].second);
	}

	assert_int_equal(bnum_allocs(), allocs_before);
}

static void test_stop_drain_vs_drop_and_restart(void **state)
{
	(void)state;
	const long allocs_before = bnum_allocs();
	const std::thread::id producer_tid = std::this_thread::get_id();

	/* Part 1: Stop(false) discards queued packets while cleanly joining in-flight packet. */
	{
		SyncGate entered;
		SyncGate release_sink;
		std::atomic<size_t> calls{0};

		WHIPSendQueue<TestPacketMeta> queue(16, 65536);
		assert_true(queue.Start([&](const struct encoder_packet &, TestPacketMeta &) -> WHIPSendOutcome {
			const size_t idx = calls.fetch_add(1, std::memory_order_relaxed);
			if (idx == 0) {
				entered.Open();
				if (std::this_thread::get_id() != producer_tid) {
					if (!release_sink.WaitFor(std::chrono::seconds(5))) {
						return WHIPSendOutcome::Fatal("sink gate timed out");
					}
				}
			}
			return WHIPSendOutcome::Sent();
		}));

		for (int i = 0; i < 6; ++i) {
			std::vector<uint8_t> payload(16, static_cast<uint8_t>(i));
			struct encoder_packet pkt = make_refcounted_packet(payload, OBS_ENCODER_VIDEO, i * 1000);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::Enqueued));
		}

		assert_true(entered.WaitFor(std::chrono::seconds(5)));

		std::thread stopper([&]() { queue.Stop(false); });

		/* Wait deterministically until Stop(false) marks queue stopped and discards packets 1..5. */
		bool saw_stopped = false;
		const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
		while (std::chrono::steady_clock::now() < deadline) {
			std::vector<uint8_t> probe(1, 0xFF);
			struct encoder_packet pkt = make_refcounted_packet(probe, OBS_ENCODER_VIDEO, 99999);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			if (res == WHIPSendEnqueueResult::Stopped) {
				saw_stopped = true;
				break;
			}
			std::this_thread::yield();
		}
		assert_true(saw_stopped);

		release_sink.Open();
		stopper.join();

		const WHIPSendQueueStats stats = queue.Stats();
		assert_int_equal(static_cast<int>(calls.load(std::memory_order_relaxed)), 1);
		assert_int_equal(static_cast<int>(stats.sent_packets), 1);

		/* Restart on the same queue instance must work cleanly. */
		std::atomic<size_t> second_run_calls{0};
		assert_true(queue.Start([&](const struct encoder_packet &, TestPacketMeta &) -> WHIPSendOutcome {
			second_run_calls.fetch_add(1, std::memory_order_relaxed);
			return WHIPSendOutcome::Sent();
		}));
		for (int i = 0; i < 3; ++i) {
			std::vector<uint8_t> payload(4, static_cast<uint8_t>(i));
			struct encoder_packet pkt = make_refcounted_packet(payload, OBS_ENCODER_AUDIO, i * 20000);
			const WHIPSendEnqueueResult res = queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
			assert_int_equal(static_cast<int>(res), static_cast<int>(WHIPSendEnqueueResult::Enqueued));
		}
		queue.Stop(true);
		assert_int_equal(static_cast<int>(second_run_calls.load(std::memory_order_relaxed)), 3);
	}

	/* Part 2: Destructor cleans up queued packets without leaking when Stop() wasn't called explicitly. */
	{
		WHIPSendQueue<TestPacketMeta> queue(16, 65536);
		assert_true(queue.Start([&](const struct encoder_packet &, TestPacketMeta &) -> WHIPSendOutcome {
			return WHIPSendOutcome::Sent();
		}));
		for (int i = 0; i < 4; ++i) {
			std::vector<uint8_t> payload(8, static_cast<uint8_t>(i));
			struct encoder_packet pkt = make_refcounted_packet(payload, OBS_ENCODER_VIDEO, i * 1000);
			(void)queue.Enqueue(&pkt, TestPacketMeta{});
			obs_encoder_packet_release(&pkt);
		}
	}

	assert_int_equal(bnum_allocs(), allocs_before);
}

int main(void)
{
	const int bench_rc = run_benchmark_if_requested();
	if (bench_rc >= 0) {
		return bench_rc;
	}

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_throttled_send_off_producer_thread),
		cmocka_unit_test(test_strict_per_track_and_simulcast_ordering),
		cmocka_unit_test(test_bounded_packet_and_byte_overflow_drops_nonblocking),
		cmocka_unit_test(test_send_error_and_exception_propagation),
		cmocka_unit_test(test_stop_drain_vs_drop_and_restart),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
