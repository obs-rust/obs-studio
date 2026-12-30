/* The HDR metadata of an RTMP stream belongs to the video that is streamed
 * (obs-rust/obs-studio#8164).
 *
 * send_video_metadata() looks at the encoder's video to see if it is HDR, but
 * took the colors and the bit depth that it sends from the main canvas. For an
 * HDR encoder on a second canvas next to an SDR main one the server got the SDR
 * values.
 *
 * The test builds the real rtmp-stream.c into this executable, with fakes for
 * the encoders, their videos and the function that writes the metadata. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <signal.h>
#include <sys/socket.h>
#include <unistd.h>

#define obs_output_get_video_encoder2 fake_output_get_video_encoder2
#define obs_encoder_video fake_encoder_video
#define obs_get_video fake_get_video
#define video_output_get_info fake_video_output_get_info
#define obs_get_video_hdr_nominal_peak_level fake_hdr_peak
#define flv_packet_metadata fake_flv_packet_metadata

#include "rtmp-stream.c"

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

static struct video_output_info main_video, encoder_video;
static int fake_encoder; /* only its address is used */

static struct {
	int calls;
	int bits, primaries, transfer, space, max_luminance;
	size_t track;
} sent;

obs_encoder_t *fake_output_get_video_encoder2(const obs_output_t *output, size_t idx)
{
	(void)output;
	(void)idx;
	return (obs_encoder_t *)&fake_encoder;
}

video_t *fake_encoder_video(const obs_encoder_t *encoder)
{
	(void)encoder;
	return (video_t *)&encoder_video;
}

video_t *fake_get_video(void)
{
	return (video_t *)&main_video;
}

const struct video_output_info *fake_video_output_get_info(const video_t *video)
{
	return (const struct video_output_info *)video;
}

float fake_hdr_peak(void)
{
	return 700.0f;
}

void fake_flv_packet_metadata(enum video_id_t codec_id, uint8_t **output, size_t *size, int bits_per_raw_sample,
			      uint8_t color_primaries, int color_trc, int color_space, int min_luminance,
			      int max_luminance, size_t idx)
{
	(void)codec_id;
	(void)min_luminance;
	sent.calls++;
	sent.bits = bits_per_raw_sample;
	sent.primaries = color_primaries;
	sent.transfer = color_trc;
	sent.space = color_space;
	sent.max_luminance = max_luminance;
	sent.track = idx;

	/* an FLV tag of a video with 40 bytes, for RTMP_Write() */
	*size = 11 + 40 + 4;
	*output = bzalloc(*size);
	(*output)[0] = 9;
	(*output)[3] = 40;
	(*output)[*size - 1] = 11 + 40;
}

/* Sends the metadata of a track to the other end of a socket pair. */
static void send_metadata(size_t track)
{
	memset(&sent, 0, sizeof(sent));
	struct rtmp_stream *stream = bzalloc(sizeof(*stream));
	stream->video_codec[track] = CODEC_AV1;
	RTMP_Init(&stream->rtmp);
	int sv[2];
	assert_int_equal(socketpair(AF_UNIX, SOCK_STREAM, 0, sv), 0);
	stream->rtmp.m_sb.sb_socket = sv[0];

	(void)send_video_metadata(stream, track);

	/* Like the output's disconnect: frees the channels that RTMP_Write()
	 * allocated and closes this end of the pair (obs-rust/obs-studio#8347). */
	RTMP_Close(&stream->rtmp);
	RTMP_TLS_Free(&stream->rtmp);
	close(sv[1]);
	bfree(stream);
	fprintf(stderr, "%d calls, %d bits, primaries %d, transfer %d, matrix %d, up to %d nits\n", sent.calls,
		sent.bits, sent.primaries, sent.transfer, sent.space, sent.max_luminance);
}

static void check_pq(void)
{
	assert_int_equal(sent.calls, 1);
	assert_int_equal(sent.bits, 10);
	assert_int_equal(sent.primaries, OBSCOL_PRI_BT2020);
	assert_int_equal(sent.transfer, OBSCOL_TRC_SMPTE2084);
	assert_int_equal(sent.space, OBSCOL_SPC_BT2020_NCL);
	assert_int_equal(sent.max_luminance, 700);
}

static void an_hdr_main_canvas(void **state)
{
	(void)state;
	main_video = (struct video_output_info){.format = VIDEO_FORMAT_P010, .colorspace = VIDEO_CS_2100_PQ};
	encoder_video = main_video;
	send_metadata(0);
	check_pq();
}

static void an_hdr_canvas_next_to_an_sdr_one(void **state)
{
	(void)state;
	main_video = (struct video_output_info){.format = VIDEO_FORMAT_NV12, .colorspace = VIDEO_CS_709};
	encoder_video = (struct video_output_info){.format = VIDEO_FORMAT_P010, .colorspace = VIDEO_CS_2100_PQ};
	send_metadata(1);
	check_pq();
	assert_int_equal(sent.track, 1);
}

static void a_pq_canvas_next_to_an_hlg_one(void **state)
{
	(void)state;
	main_video = (struct video_output_info){.format = VIDEO_FORMAT_P010, .colorspace = VIDEO_CS_2100_HLG};
	encoder_video = (struct video_output_info){.format = VIDEO_FORMAT_P010, .colorspace = VIDEO_CS_2100_PQ};
	send_metadata(0);
	check_pq();
}

/* Guard: an SDR video has no metadata, whatever the main canvas is. */
static void an_sdr_canvas_next_to_an_hdr_one(void **state)
{
	(void)state;
	main_video = (struct video_output_info){.format = VIDEO_FORMAT_P010, .colorspace = VIDEO_CS_2100_PQ};
	encoder_video = (struct video_output_info){.format = VIDEO_FORMAT_NV12, .colorspace = VIDEO_CS_709};
	send_metadata(0);
	assert_int_equal(sent.calls, 0);
}

int main(void)
{
	/* Like OBS: a write to a closed connection fails instead of killing
	 * the process. */
	signal(SIGPIPE, SIG_IGN);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(an_hdr_main_canvas),
		cmocka_unit_test(an_hdr_canvas_next_to_an_sdr_one),
		cmocka_unit_test(a_pq_canvas_next_to_an_hlg_one),
		cmocka_unit_test(an_sdr_canvas_next_to_an_hdr_one),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
