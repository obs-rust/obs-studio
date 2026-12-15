/* End-to-end multi-output shared encoder packet fan-out & copy-on-write
 * isolation test (#6573, Refs #6559).
 *
 * Drives real libobs (both hybrid Rust libobs and libobs-c-reference) with one
 * shared H.264 video encoder and one shared AAC audio encoder fanning out to 4
 * simultaneous outputs:
 *   - Output 0: interleaved AV output with live closed-caption injection
 *               (obs_output_output_caption_text2 -> add_caption COW),
 *   - Output 1: interleaved AV output retaining packets asynchronously via
 *               obs_encoder_packet_ref past sibling stop/teardown,
 *   - Output 2: interleaved AV output with the shared video encoder bound to
 *               video track slot 1 (verifying per-output track_idx & offsets),
 *   - Output 3: delayed interleaved AV output (obs_output_set_delay) sharing
 *               the same encoder through process_delay().
 *
 * Also exercises a second H.264 video encoder supplying get_sei_data() so
 * send_first_video_packet() SEI prepend runs across simultaneous outputs.
 * Verifies byte-exact payload integrity, caption isolation, independent track
 * metadata, mixed release order, and zero UAF/leaks under ASan/UBSan/LSan. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <media-io/video-frame.h>
#include <util/threading.h>

#define FPS 50
#define AUDIO_FRAME 960 /* 20 ms at 48 kHz */
#define BLOCK_NS (1024ULL * 1000000000ULL / 48000ULL)
#define FRAME_NS (1000000000ULL / FPS)
#define KEYFRAME_INTERVAL 3
#define PAYLOAD_BYTES (64U * 1024U)
#define STEPS 12
#define MAX_RETAINED 64
#define NUM_OUTPUTS 4

struct output_sink {
	size_t id;
	bool retain_video;
	pthread_mutex_t mutex;
	size_t video_count;
	size_t audio_count;
	size_t captioned_count;
	size_t bad_payloads;
	size_t bad_tracks;
	size_t expected_video_track;
	struct encoder_packet retained[MAX_RETAINED];
	uint32_t retained_frame[MAX_RETAINED];
	size_t num_retained;
	os_event_t *deactivated;
};

static struct {
	obs_output_t *outputs[NUM_OUTPUTS];
	struct output_sink sinks[NUM_OUTPUTS];
	obs_encoder_t *video_encoder;
	obs_encoder_t *sei_video_encoder;
	obs_encoder_t *audio_encoder;
	video_t *video;
	audio_t *audio;
	os_event_t *audio_command;
	os_event_t *audio_done;
	os_event_t *video_done;
	atomic_bool audio_enabled;
	atomic_bool shutdown;
	uint64_t audio_timestamp;
	int64_t audio_dts;
	bool audio_pending;
	uint32_t video_index;
	uint64_t clock;
	uint8_t video_payload[PAYLOAD_BYTES];
	uint8_t sei_bytes[16];
} harness;

static void fill_video_payload(uint8_t *buf, size_t size, uint32_t frame_idx)
{
	/* Annex-B start code + IDR NAL header (0x65), frame index, deterministic pattern. */
	buf[0] = 0x00;
	buf[1] = 0x00;
	buf[2] = 0x00;
	buf[3] = 0x01;
	buf[4] = 0x65;
	memcpy(buf + 5, &frame_idx, sizeof(frame_idx));
	const uint8_t seed = (uint8_t)((frame_idx * 29U + 7U) & 0xFFU);
	for (size_t i = 5 + sizeof(frame_idx); i < size; i++) {
		buf[i] = (uint8_t)((seed + (uint8_t)(i % 251U)) & 0xFFU);
	}
}

static bool verify_video_payload(const uint8_t *buf, size_t size, uint32_t frame_idx)
{
	if (size < PAYLOAD_BYTES)
		return false;
	if (buf[0] != 0x00 || buf[1] != 0x00 || buf[2] != 0x00 || buf[3] != 0x01 || buf[4] != 0x65)
		return false;
	uint32_t got_idx = 0;
	memcpy(&got_idx, buf + 5, sizeof(got_idx));
	if (got_idx != frame_idx)
		return false;
	const uint8_t seed = (uint8_t)((frame_idx * 29U + 7U) & 0xFFU);
	for (size_t i = 5 + sizeof(frame_idx); i < PAYLOAD_BYTES; i++) {
		if (buf[i] != (uint8_t)((seed + (uint8_t)(i % 251U)) & 0xFFU))
			return false;
	}
	return true;
}

static const char *test_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "encoder packet fanout test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void test_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static size_t audio_frame_size(void *data)
{
	UNUSED_PARAMETER(data);
	return AUDIO_FRAME;
}

static bool get_sei_data(void *data, uint8_t **sei, size_t *size)
{
	UNUSED_PARAMETER(data);
	*sei = harness.sei_bytes;
	*size = sizeof(harness.sei_bytes);
	return true;
}

static bool encode_packet(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	static uint32_t audio_payload = 0xA0D10001U;

	packet->type = obs_encoder_get_type(data);
	if (packet->type == OBS_ENCODER_VIDEO) {
		fill_video_payload(harness.video_payload, sizeof(harness.video_payload), harness.video_index);
		packet->data = harness.video_payload;
		packet->size = sizeof(harness.video_payload);
		packet->pts = frame->pts;
		packet->dts = frame->pts;
		packet->keyframe = (harness.video_index % KEYFRAME_INTERVAL) == 0;
		/* priority <= 1 allows obs_output_caption_begin() to inject AVC SEI captions. */
		packet->priority = 0;
		*received = true;
	} else {
		*received = harness.audio_pending;
		if (!*received)
			return true;
		harness.audio_pending = false;
		packet->data = (uint8_t *)&audio_payload;
		packet->size = sizeof(audio_payload);
		packet->pts = harness.audio_dts;
		packet->dts = harness.audio_dts;
		packet->keyframe = true;
	}
	return true;
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	size_t idx = (size_t)obs_data_get_int(settings, "sink_idx");
	if (idx >= NUM_OUTPUTS)
		return NULL;
	harness.sinks[idx].id = idx;
	UNUSED_PARAMETER(output);
	return &harness.sinks[idx];
}

static bool output_start(void *data)
{
	struct output_sink *sink = data;
	obs_output_t *out = harness.outputs[sink->id];
	return obs_output_can_begin_data_capture(out, 0) && obs_output_initialize_encoders(out, 0) &&
	       obs_output_begin_data_capture(out, 0);
}

static void output_stop(void *data, uint64_t timestamp)
{
	UNUSED_PARAMETER(timestamp);
	struct output_sink *sink = data;
	obs_output_end_data_capture(harness.outputs[sink->id]);
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	struct output_sink *sink = data;
	if (!packet || !packet->data)
		return;

	pthread_mutex_lock(&sink->mutex);
	if (packet->type == OBS_ENCODER_VIDEO) {
		sink->video_count++;
		if (packet->track_idx != sink->expected_video_track)
			sink->bad_tracks++;

		/* If SEI prefix was prepended on first keyframe, skip it before payload check. */
		const uint8_t *body = packet->data;
		size_t body_size = packet->size;
		if (body_size >= sizeof(harness.sei_bytes) + PAYLOAD_BYTES &&
		    memcmp(body, harness.sei_bytes, sizeof(harness.sei_bytes)) == 0) {
			body += sizeof(harness.sei_bytes);
			body_size -= sizeof(harness.sei_bytes);
		}

		if (body_size < PAYLOAD_BYTES) {
			sink->bad_payloads++;
		} else {
			uint32_t frame_idx = 0;
			memcpy(&frame_idx, body + 5, sizeof(frame_idx));
			if (!verify_video_payload(body, body_size, frame_idx))
				sink->bad_payloads++;

			if (body_size > PAYLOAD_BYTES) {
				/* Trailing bytes from add_caption() must start with AVC SEI NAL. */
				if (body_size < PAYLOAD_BYTES + 5 || body[PAYLOAD_BYTES] != 0x00 ||
				    body[PAYLOAD_BYTES + 1] != 0x00 || body[PAYLOAD_BYTES + 2] != 0x00 ||
				    body[PAYLOAD_BYTES + 3] != 0x01 || body[PAYLOAD_BYTES + 4] != 0x06) {
					sink->bad_payloads++;
				} else {
					sink->captioned_count++;
				}
			}

			if (sink->retain_video && sink->num_retained < MAX_RETAINED) {
				obs_encoder_packet_ref(&sink->retained[sink->num_retained], packet);
				sink->retained_frame[sink->num_retained] = frame_idx;
				sink->num_retained++;
			}
		}
	} else {
		sink->audio_count++;
	}
	pthread_mutex_unlock(&sink->mutex);
}

static bool audio_input(void *data, uint64_t start, uint64_t end, uint64_t *timestamp, uint32_t mixers,
			struct audio_output_data *mixes)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(start);
	UNUSED_PARAMETER(end);
	UNUSED_PARAMETER(mixes);
	if (!atomic_load(&harness.audio_enabled) || atomic_load(&harness.shutdown) || !(mixers & 1U))
		return false;
	os_event_wait(harness.audio_command);
	if (atomic_load(&harness.shutdown))
		return false;
	*timestamp = harness.audio_timestamp;
	harness.audio_pending = harness.audio_dts >= 0;
	return true;
}

static void audio_done(void *data, size_t mix, struct audio_data *audio)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(mix);
	UNUSED_PARAMETER(audio);
	os_event_signal(harness.audio_done);
}

static void video_done(void *data, struct video_data *video)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(video);
	os_event_signal(harness.video_done);
}

static void on_deactivate(void *data, calldata_t *params)
{
	UNUSED_PARAMETER(params);
	struct output_sink *sink = data;
	os_event_signal(sink->deactivated);
}

static void submit_audio(uint64_t timestamp, int64_t dts)
{
	harness.audio_timestamp = timestamp;
	harness.audio_dts = dts;
	os_event_signal(harness.audio_command);
	assert_int_equal(os_event_timedwait(harness.audio_done, 5000), 0);
}

static void submit_video(uint64_t timestamp, uint32_t index)
{
	struct video_frame frame;
	harness.video_index = index;
	assert_true(video_output_lock_frame(harness.video, &frame, 1, timestamp));
	memset(frame.data[0], 0, (size_t)frame.linesize[0] * 64U);
	video_output_unlock_frame(harness.video);
	assert_int_equal(os_event_timedwait(harness.video_done, 5000), 0);
}

static int setup(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(obs_startup("en-US", NULL, NULL));

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = FPS,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_RGBA,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_FULL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	assert_int_equal(obs_reset_video(&ovi), OBS_VIDEO_SUCCESS);

	/* Deterministic SEI prefix for send_first_video_packet() test case. */
	harness.sei_bytes[0] = 0x00;
	harness.sei_bytes[1] = 0x00;
	harness.sei_bytes[2] = 0x00;
	harness.sei_bytes[3] = 0x01;
	harness.sei_bytes[4] = 0x06;
	for (size_t i = 5; i < sizeof(harness.sei_bytes); i++)
		harness.sei_bytes[i] = (uint8_t)(0xE0U + i);

	struct obs_encoder_info video_enc = {
		.id = "test_fanout_video",
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = test_name,
		.create = encoder_create,
		.destroy = test_destroy,
		.encode = encode_packet,
	};
	obs_register_encoder(&video_enc);

	video_enc.id = "test_fanout_video_sei";
	video_enc.get_sei_data = get_sei_data;
	obs_register_encoder(&video_enc);

	struct obs_encoder_info audio_enc = {
		.id = "test_fanout_audio",
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = test_name,
		.create = encoder_create,
		.destroy = test_destroy,
		.encode = encode_packet,
		.get_frame_size = audio_frame_size,
	};
	obs_register_encoder(&audio_enc);

	struct obs_output_info out_info = {
		.id = "test_fanout_output",
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK_AV,
		.get_name = test_name,
		.create = output_create,
		.destroy = test_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_encoded_packet,
	};
	obs_register_output(&out_info);

	for (size_t i = 0; i < NUM_OUTPUTS; i++) {
		assert_int_equal(pthread_mutex_init(&harness.sinks[i].mutex, NULL), 0);
		assert_int_equal(os_event_init(&harness.sinks[i].deactivated, OS_EVENT_TYPE_AUTO), 0);
	}
	assert_int_equal(os_event_init(&harness.audio_command, OS_EVENT_TYPE_AUTO), 0);
	assert_int_equal(os_event_init(&harness.audio_done, OS_EVENT_TYPE_AUTO), 0);
	assert_int_equal(os_event_init(&harness.video_done, OS_EVENT_TYPE_AUTO), 0);

	struct video_output_info vi = {
		.name = "fanout video",
		.format = VIDEO_FORMAT_RGBA,
		.fps_num = FPS,
		.fps_den = 1,
		.width = 64,
		.height = 64,
		.cache_size = 2,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_FULL,
	};
	assert_int_equal(video_output_open(&harness.video, &vi), VIDEO_OUTPUT_SUCCESS);

	struct audio_output_info ai = {
		.name = "fanout audio",
		.samples_per_sec = 48000,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.speakers = SPEAKERS_STEREO,
		.input_callback = audio_input,
	};
	assert_int_equal(audio_output_open(&harness.audio, &ai), AUDIO_OUTPUT_SUCCESS);
	assert_true(audio_output_connect(harness.audio, 0, NULL, audio_done, NULL));

	harness.video_encoder = obs_video_encoder_create("test_fanout_video", "shared video", NULL, NULL);
	assert_non_null(harness.video_encoder);
	obs_encoder_set_video(harness.video_encoder, harness.video);

	harness.sei_video_encoder = obs_video_encoder_create("test_fanout_video_sei", "shared sei video", NULL, NULL);
	assert_non_null(harness.sei_video_encoder);
	obs_encoder_set_video(harness.sei_video_encoder, harness.video);

	harness.audio_encoder = obs_audio_encoder_create("test_fanout_audio", "shared audio", NULL, 0, NULL);
	assert_non_null(harness.audio_encoder);
	obs_encoder_set_audio(harness.audio_encoder, harness.audio);

	harness.clock = 1000000000ULL;
	return 0;
}

static int teardown(void **state)
{
	UNUSED_PARAMETER(state);
	atomic_store(&harness.shutdown, true);
	if (harness.audio_command)
		os_event_signal(harness.audio_command);

	for (size_t i = 0; i < NUM_OUTPUTS; i++) {
		if (harness.outputs[i]) {
			if (obs_output_active(harness.outputs[i]))
				obs_output_force_stop(harness.outputs[i]);
			obs_output_release(harness.outputs[i]);
			harness.outputs[i] = NULL;
		}
		for (size_t j = 0; j < harness.sinks[i].num_retained; j++)
			obs_encoder_packet_release(&harness.sinks[i].retained[j]);
		harness.sinks[i].num_retained = 0;
	}

	obs_encoder_release(harness.video_encoder);
	obs_encoder_release(harness.sei_video_encoder);
	obs_encoder_release(harness.audio_encoder);
	audio_output_close(harness.audio);
	video_output_close(harness.video);
	os_event_destroy(harness.audio_command);
	os_event_destroy(harness.audio_done);
	os_event_destroy(harness.video_done);
	for (size_t i = 0; i < NUM_OUTPUTS; i++) {
		os_event_destroy(harness.sinks[i].deactivated);
		pthread_mutex_destroy(&harness.sinks[i].mutex);
	}
	if (obs_initialized())
		obs_shutdown();
	return 0;
}

static void reset_sink(struct output_sink *sink, size_t expected_video_track, bool retain_video)
{
	pthread_mutex_lock(&sink->mutex);
	for (size_t j = 0; j < sink->num_retained; j++)
		obs_encoder_packet_release(&sink->retained[j]);
	sink->num_retained = 0;
	sink->video_count = 0;
	sink->audio_count = 0;
	sink->captioned_count = 0;
	sink->bad_payloads = 0;
	sink->bad_tracks = 0;
	sink->expected_video_track = expected_video_track;
	sink->retain_video = retain_video;
	pthread_mutex_unlock(&sink->mutex);
}

static obs_output_t *create_sink_output(size_t idx, obs_encoder_t *venc, size_t video_slot, bool retain_video,
					uint32_t delay_sec)
{
	reset_sink(&harness.sinks[idx], video_slot, retain_video);
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "sink_idx", (long long)idx);
	char name[32];
	snprintf(name, sizeof(name), "fanout_out_%zu", idx);
	obs_output_t *out = obs_output_create("test_fanout_output", name, settings, NULL);
	obs_data_release(settings);
	assert_non_null(out);
	obs_output_set_video_encoder2(out, venc, video_slot);
	obs_output_set_audio_encoder(out, harness.audio_encoder, 0);
	if (delay_sec > 0)
		obs_output_set_delay(out, delay_sec, 0);
	signal_handler_connect(obs_output_get_signal_handler(out), "deactivate", on_deactivate, &harness.sinks[idx]);
	harness.outputs[idx] = out;
	return out;
}

static void stop_and_release_output(size_t idx, bool force)
{
	obs_output_t *out = harness.outputs[idx];
	if (!out)
		return;
	if (force)
		obs_output_force_stop(out);
	else
		obs_output_stop(out);
	assert_int_equal(os_event_timedwait(harness.sinks[idx].deactivated, 5000), 0);
	obs_output_release(out);
	harness.outputs[idx] = NULL;
}

static void multi_output_fanout_caption_isolation_and_async_retention(void **state)
{
	UNUSED_PARAMETER(state);

	/* 4 simultaneous outputs sharing the exact same H.264 + AAC encoders:
	 *   0: interleaved + live caption injection (track 0)
	 *   1: interleaved + async packet retention via obs_encoder_packet_ref (track 0)
	 *   2: interleaved on video track slot 1 (track 1)
	 *   3: delayed (1 s) interleaved sharing via process_delay (track 0) */
	create_sink_output(0, harness.video_encoder, 0, false, 0);
	create_sink_output(1, harness.video_encoder, 0, true, 0);
	create_sink_output(2, harness.video_encoder, 1, false, 0);
	create_sink_output(3, harness.video_encoder, 0, false, 1);

	for (size_t i = 0; i < NUM_OUTPUTS; i++)
		assert_true(obs_output_start(harness.outputs[i]));

	/* Queue a live closed caption on Output 0 ONLY. */
	obs_output_output_caption_text2(harness.outputs[0], "Hello Fanout Caption", 0.5);

	assert_true(video_output_connect(harness.video, NULL, video_done, NULL));
	atomic_store(&harness.audio_enabled, true);

	uint64_t audio_ts = harness.clock;
	uint64_t video_ts = harness.clock;
	for (uint32_t step = 0; step < STEPS; step++) {
		submit_audio(audio_ts, (int64_t)step * AUDIO_FRAME);
		audio_ts += BLOCK_NS;
		submit_video(video_ts, step);
		video_ts += FRAME_NS;
	}
	harness.clock = (audio_ts > video_ts ? audio_ts : video_ts) + 1000000000ULL;

	video_output_disconnect(harness.video, video_done, NULL);
	atomic_store(&harness.audio_enabled, false);

	/* Stop and destroy sibling outputs 0, 2, and delayed output 3 FIRST while
	 * Output 1 still holds its obs_encoder_packet_ref()'d video packets! */
	stop_and_release_output(0, false);
	stop_and_release_output(2, false);
	stop_and_release_output(3, true); /* exercises obs_output_cleanup_delay() */
	stop_and_release_output(1, false);

	/* Verify Output 0 received captioned video packets with zero corruption. */
	assert_true(harness.sinks[0].video_count > 0);
	assert_true(harness.sinks[0].captioned_count > 0);
	assert_int_equal(harness.sinks[0].bad_payloads, 0);
	assert_int_equal(harness.sinks[0].bad_tracks, 0);

	/* Verify Output 1 received unmodified video packets (NO captions from Output 0). */
	assert_true(harness.sinks[1].video_count > 0);
	assert_int_equal(harness.sinks[1].captioned_count, 0);
	assert_int_equal(harness.sinks[1].bad_payloads, 0);
	assert_int_equal(harness.sinks[1].bad_tracks, 0);

	/* Verify Output 2 received unmodified video packets on track_idx == 1. */
	assert_true(harness.sinks[2].video_count > 0);
	assert_int_equal(harness.sinks[2].captioned_count, 0);
	assert_int_equal(harness.sinks[2].bad_payloads, 0);
	assert_int_equal(harness.sinks[2].bad_tracks, 0);

	/* Verify Output 1's asynchronously retained packets are still 100% intact
	 * after all sibling outputs have been destroyed, then release in reverse order. */
	assert_true(harness.sinks[1].num_retained > 0);
	for (size_t j = harness.sinks[1].num_retained; j > 0; j--) {
		struct encoder_packet *pkt = &harness.sinks[1].retained[j - 1];
		uint32_t expected_frame = harness.sinks[1].retained_frame[j - 1];
		assert_int_equal(pkt->size, PAYLOAD_BYTES);
		assert_true(verify_video_payload(pkt->data, pkt->size, expected_frame));
		obs_encoder_packet_release(pkt);
	}
	harness.sinks[1].num_retained = 0;
}

static void multi_output_fanout_with_first_keyframe_sei_prepend(void **state)
{
	UNUSED_PARAMETER(state);

	/* 3 simultaneous outputs sharing an encoder that implements get_sei_data().
	 * Exercises send_first_video_packet() SEI prepend alongside shared fan-out. */
	create_sink_output(0, harness.sei_video_encoder, 0, false, 0);
	create_sink_output(1, harness.sei_video_encoder, 0, true, 0);
	create_sink_output(2, harness.sei_video_encoder, 1, false, 0);

	for (size_t i = 0; i < 3; i++)
		assert_true(obs_output_start(harness.outputs[i]));

	assert_true(video_output_connect(harness.video, NULL, video_done, NULL));
	atomic_store(&harness.audio_enabled, true);

	uint64_t audio_ts = harness.clock;
	uint64_t video_ts = harness.clock;
	for (uint32_t step = 0; step < STEPS; step++) {
		submit_audio(audio_ts, (int64_t)step * AUDIO_FRAME);
		audio_ts += BLOCK_NS;
		submit_video(video_ts, step);
		video_ts += FRAME_NS;
	}
	harness.clock = (audio_ts > video_ts ? audio_ts : video_ts) + 1000000000ULL;

	video_output_disconnect(harness.video, video_done, NULL);
	atomic_store(&harness.audio_enabled, false);

	stop_and_release_output(2, false);
	stop_and_release_output(0, false);
	stop_and_release_output(1, false);

	for (size_t i = 0; i < 3; i++) {
		assert_true(harness.sinks[i].video_count > 0);
		assert_int_equal(harness.sinks[i].bad_payloads, 0);
		assert_int_equal(harness.sinks[i].bad_tracks, 0);
	}

	assert_true(harness.sinks[1].num_retained > 0);
	for (size_t j = 0; j < harness.sinks[1].num_retained; j++) {
		struct encoder_packet *pkt = &harness.sinks[1].retained[j];
		const uint8_t *body = pkt->data;
		size_t body_size = pkt->size;
		if (body_size >= sizeof(harness.sei_bytes) + PAYLOAD_BYTES &&
		    memcmp(body, harness.sei_bytes, sizeof(harness.sei_bytes)) == 0) {
			body += sizeof(harness.sei_bytes);
			body_size -= sizeof(harness.sei_bytes);
		}
		assert_int_equal(body_size, PAYLOAD_BYTES);
		assert_true(verify_video_payload(body, body_size, harness.sinks[1].retained_frame[j]));
		obs_encoder_packet_release(pkt);
	}
	harness.sinks[1].num_retained = 0;
}

int main(void)
{
	if (!getenv("DISPLAY"))
		return 77; /* Run with xvfb-run on headless Linux hosts. */
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(multi_output_fanout_caption_isolation_and_async_retention),
		cmocka_unit_test(multi_output_fanout_with_first_keyframe_sei_prepend),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
