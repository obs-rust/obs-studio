/* The numbers of the RTMP output (obs-rust/obs-studio#8166): the bitrates it
 * takes from a service's table for dynamic bitrate, the bytes it counts, and
 * the congestion it reports.
 *
 * The test builds the real rtmp-stream.c into this executable. The output,
 * encoder and service are small fakes, so no network, display or video is
 * needed. See test_rtmp_dbr_user_bitrate.c, which covers a bitrate that the
 * user changes while live. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

/* Route the libobs calls the dynamic bitrate code makes to the fakes below.
 * The rest of rtmp-stream.c links against libobs as usual. */
#define obs_output_get_name fake_output_get_name
#define obs_output_get_delay fake_output_get_delay
#define obs_output_get_settings fake_output_get_settings
#define obs_output_get_video_encoder2 fake_output_get_video_encoder2
#define obs_output_get_audio_encoder fake_output_get_audio_encoder
#define obs_output_get_service fake_output_get_service
#define obs_encoder_get_name fake_encoder_get_name
#define obs_encoder_get_codec fake_encoder_get_codec
#define obs_encoder_update fake_encoder_update
#define obs_encoder_get_settings fake_encoder_get_settings
#define obs_encoder_get_caps fake_encoder_get_caps
#define obs_service_get_connect_info fake_service_get_connect_info
/* What reaches the server. */
#define RTMP_Write fake_RTMP_Write

#include "rtmp-stream.c"

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

/* ------------------------------------------------------------------------- */
/* fakes */

struct fake_encoder {
	obs_data_t *settings;
};

static struct fake_encoder video_encoder;
static obs_data_t *output_settings;
static int fake_output;  /* only its address is used */
static int fake_service; /* only its address is used */

#define FAKE_OUTPUT ((obs_output_t *)&fake_output)
#define FAKE_ENCODER ((obs_encoder_t *)&video_encoder)

const char *fake_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "dbr test";
}

uint32_t fake_output_get_delay(const obs_output_t *output)
{
	(void)output;
	return 0;
}

obs_data_t *fake_output_get_settings(const obs_output_t *output)
{
	(void)output;
	obs_data_addref(output_settings);
	return output_settings;
}

obs_encoder_t *fake_output_get_video_encoder2(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? FAKE_ENCODER : NULL;
}

obs_encoder_t *fake_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	(void)output;
	(void)idx;
	return NULL;
}

obs_service_t *fake_output_get_service(const obs_output_t *output)
{
	(void)output;
	return (obs_service_t *)&fake_service;
}

const char *fake_service_get_connect_info(const obs_service_t *service, uint32_t type)
{
	(void)service;
	return type == OBS_SERVICE_CONNECT_INFO_SERVER_URL ? "rtmp://127.0.0.1/live" : "key";
}

const char *fake_encoder_get_name(const obs_encoder_t *encoder)
{
	(void)encoder;
	return "video encoder";
}

const char *fake_encoder_get_codec(const obs_encoder_t *encoder)
{
	(void)encoder;
	return "h264";
}

uint32_t fake_encoder_get_caps(const obs_encoder_t *encoder)
{
	(void)encoder;
	return OBS_ENCODER_CAP_DYN_BITRATE;
}

/* Like libobs: the new values are merged into the encoder's settings. */
void fake_encoder_update(obs_encoder_t *encoder, obs_data_t *settings)
{
	struct fake_encoder *enc = (struct fake_encoder *)encoder;
	if (settings != enc->settings)
		obs_data_apply(enc->settings, settings);
}

obs_data_t *fake_encoder_get_settings(const obs_encoder_t *encoder)
{
	const struct fake_encoder *enc = (const struct fake_encoder *)encoder;
	obs_data_addref(enc->settings);
	return enc->settings;
}

static size_t bytes_written;

int fake_RTMP_Write(RTMP *r, const char *buf, int size, int stream_idx)
{
	(void)r;
	(void)buf;
	(void)stream_idx;
	bytes_written += (size_t)size;
	return size;
}

/* ------------------------------------------------------------------------- */
/* helpers */

static long encoder_bitrate(void)
{
	return (long)obs_data_get_int(video_encoder.settings, "bitrate");
}

/* The send buffer holds 500 ms of video while the measured send rate is
 * est_kbps: the output lowers the bitrate. */
static void congestion(struct rtmp_stream *stream, long est_kbps)
{
	for (int i = 0; i < 6; i++) {
		struct encoder_packet packet = {
			.type = OBS_ENCODER_VIDEO,
			.dts_usec = i * 100000,
			.keyframe = false,
		};
		deque_push_back(&stream->packets, &packet, sizeof(packet));
	}
	stream->last_dts_usec = 500000;

	pthread_mutex_lock(&stream->dbr_mutex);
	stream->dbr_est_bitrate = est_kbps;
	pthread_mutex_unlock(&stream->dbr_mutex);

	check_to_drop_frames(stream, false);
	free_packets(stream);
}

/* With a table of bitrates, as a service sends it (multitrack video), or
 * without one. */
static struct rtmp_stream *start_stream(long kbps, const char *table)
{
	video_encoder.settings = obs_data_create();
	obs_data_set_int(video_encoder.settings, "bitrate", kbps);

	output_settings = obs_data_create();
	obs_data_set_bool(output_settings, OPT_DYN_BITRATE, true);
	if (table)
		obs_data_set_string(output_settings, OPT_DYN_BITRATE_INTERPOLATION_TABLE_DATA, table);
	obs_data_set_int(output_settings, OPT_DROP_THRESHOLD, 700);
	obs_data_set_int(output_settings, OPT_PFRAME_DROP_THRESHOLD, 900);

	struct rtmp_stream *stream = bzalloc(sizeof(*stream));
	stream->output = FAKE_OUTPUT;
	assert_int_equal(pthread_mutex_init(&stream->packets_mutex, NULL), 0);
	assert_int_equal(pthread_mutex_init(&stream->dbr_mutex, NULL), 0);
	assert_int_equal(os_event_init(&stream->stop_event, OS_EVENT_TYPE_MANUAL), 0);

	assert_true(init_connect(stream));
	return stream;
}

static void end_stream(struct rtmp_stream *stream)
{
	free_packets(stream);
	deque_free(&stream->packets);
	deque_free(&stream->dbr_frames);
	da_free(stream->dbr_interpolation_table);
	dstr_free(&stream->path);
	dstr_free(&stream->key);
	dstr_free(&stream->username);
	dstr_free(&stream->password);
	dstr_free(&stream->bind_ip);
	os_event_destroy(stream->stop_event);
	pthread_mutex_destroy(&stream->dbr_mutex);
	pthread_mutex_destroy(&stream->packets_mutex);
	bfree(stream);

	obs_data_release(output_settings);
	obs_data_release(video_encoder.settings);
	output_settings = NULL;
	video_encoder.settings = NULL;
}

/* ------------------------------------------------------------------------- */
/* cases */

/* The bitrate that a stream at 6000 kbps gets when the connection carries
 * est_kbps. */
static long lowered_to(const char *table, long est_kbps)
{
	struct rtmp_stream *stream = start_stream(6000, table);
	assert_true(stream->dbr_enabled);
	congestion(stream, est_kbps);
	const long bitrate = encoder_bitrate();
	end_stream(stream);
	return bitrate;
}

/* Control: a table with a zero level, as the services send it. */
static void table_with_a_zero_level(void **state)
{
	(void)state;
	assert_int_equal(lowered_to(NULL, 500), 500);
	assert_int_equal(lowered_to("[[0, 3000, 6000]]", 500), 500);
	assert_int_equal(lowered_to("[[0, 3000, 6000]]", 4500), 4500);
}

/* The connection carries less than the lowest level: the bitrate goes below
 * it, not up to the highest one. */
static void table_without_a_zero_level(void **state)
{
	(void)state;
	assert_int_equal(lowered_to("[[1000, 3000, 6000]]", 4500), 4500);
	assert_int_equal(lowered_to("[[1000, 3000, 6000]]", 500), 500);
}

/* 3000.0 is a number too. It counted as 0, and so did its part of each
 * bitrate next to it. */
static void table_with_decimals(void **state)
{
	(void)state;
	assert_int_equal(lowered_to("[[0, 3000.0, 6000.0]]", 1500), 1500);
	assert_int_equal(lowered_to("[[0, 3000.0, 6000.0]]", 4500), 4500);
}

/* A table with something else in it is not used at all. */
static void unusable_table_turns_dynamic_bitrate_off(void **state)
{
	(void)state;
	static const char *const tables[] = {
		"[[0, \"3000\", 6000]]", "[[0, null, 6000]]", "[[0, -3000, 6000]]", "[[0, 1e300, 6000]]", "[]", "[[]]",
	};
	for (size_t i = 0; i < sizeof(tables) / sizeof(tables[0]); i++) {
		struct rtmp_stream *stream = start_stream(6000, tables[i]);
		if (stream->dbr_enabled)
			print_error("used: %s\n", tables[i]);
		assert_false(stream->dbr_enabled);
		congestion(stream, 500);
		assert_int_equal(encoder_bitrate(), 6000);
		end_stream(stream);
	}
}

/* Each audio track counts for the bitrate that OBS shows, not only the first
 * one. The second is for example Twitch's track for past broadcasts. */
static void every_audio_track_is_counted(void **state)
{
	(void)state;
	struct rtmp_stream *stream = start_stream(6000, NULL);
	stream->new_socket_loop = true; /* no socket to read */
	bytes_written = 0;

	for (size_t track = 0; track < 3; track++) {
		/* A packet's data has its reference count in front, as libobs
		 * allocates it. The output releases it. */
		const size_t size = 400;
		long *refs = bzalloc(sizeof(long) + size);
		*refs = 1;
		struct encoder_packet packet = {
			.data = (uint8_t *)(refs + 1),
			.size = size,
			.type = OBS_ENCODER_AUDIO,
			.timebase_num = 1,
			.timebase_den = 48000,
			.track_idx = track,
		};
		stream->audio_codec[track] = AUDIO_CODEC_AAC;
		if (track == 0)
			assert_true(send_packet(stream, &packet, false) > 0);
		else
			assert_true(send_audio_packet_ex(stream, &packet, false, track) > 0);
		assert_true(bytes_written > size * (track + 1));
		assert_int_equal(rtmp_stream_total_bytes_sent(stream), bytes_written);
	}

	end_stream(stream);
}

/* The socket loop of Windows has no buffer before the stream is connected. */
static void congestion_is_a_number_while_connecting(void **state)
{
	(void)state;
	struct rtmp_stream *stream = start_stream(6000, NULL);
	stream->new_socket_loop = true;
	assert_int_equal(pthread_mutex_init(&stream->write_buf_mutex, NULL), 0);
	assert_true(rtmp_stream_congestion(stream) == 0.0f);

	stream->write_ring.capacity = 1000;
	stream->write_ring.len = 500;
	assert_true(rtmp_stream_congestion(stream) == 0.5f);
	pthread_mutex_destroy(&stream->write_buf_mutex);
	end_stream(stream);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(table_with_a_zero_level),
		cmocka_unit_test(table_without_a_zero_level),
		cmocka_unit_test(table_with_decimals),
		cmocka_unit_test(unusable_table_turns_dynamic_bitrate_off),
		cmocka_unit_test(every_audio_track_is_counted),
		cmocka_unit_test(congestion_is_a_number_while_connecting),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
