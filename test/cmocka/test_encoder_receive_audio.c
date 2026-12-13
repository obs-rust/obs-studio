/* What an audio encoder plugin sees of receive_audio() (#6696).
 *
 * receive_audio() in obs-encoder-receive-audio.c.h is the raw-audio
 * callback of an audio encoder. An audio encoder paired with a video
 * encoder buffers its audio until the video encoder's first frame sets the
 * video's start time; the next packet after that start replays the buffered
 * audio from the start (start_from_buffer()), so the audio the plugin gets
 * begins at the video's first frame. Then each frame of framesize samples
 * goes to the plugin with a pts that starts at 0 and steps by framesize.
 *
 * The test drives both media itself: an audio output whose input callback
 * writes a ramp (sample n of the stream is n / 2^23 on both channels, and
 * each packet's time is on the output's own sample clock) and a 50 fps
 * video output whose frames carry their own timestamp in their first bytes,
 * timestamps that start 293 ms behind the clock, so the video encoder waits
 * for the paired audio and starts inside the audio buffered by then. One
 * encoded output has a video and an audio encoder, which pairs them. Core
 * video needs a graphics module and libobs needs an X display on Linux, so
 * the test skips without one (run under xvfb-run). */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <obs-module.h>
#include <media-io/audio-io.h>
#include <media-io/video-frame.h>
#include <util/platform.h>
#include <util/threading.h>
#include <util/util_uint64.h>

#define OUTPUT_ID "test_receive_audio_output"
#define VENC_ID "test_receive_audio_video"
#define AENC_ID "test_receive_audio_audio"
#define WIDTH 64
#define FRAME_MS 20
#define VIDEO_BEHIND_NS 293000000ULL
#define RATE 48000
#define FRAMESIZE 1024
#define WAIT_MS 5000
#define MAX_PACKETS 2048
#define MAX_AUDIO 64
#define WANT_AUDIO 8
#define RAMP_SCALE 8388608.0f

static struct harness {
	video_t *video;
	audio_t *audio;
	uint64_t next_ts;
	obs_output_t *output;
	pthread_mutex_t mutex;
	/* The audio output's packets: their time and first sample. */
	uint64_t packet_ts[MAX_PACKETS];
	uint64_t packet_n[MAX_PACKETS];
	size_t packets;
	uint64_t ramp;
	/* The video encoder's first frame's timestamp. */
	uint64_t video_start;
	size_t video_encodes;
	/* What the audio plugin got: pts, frames, the first sample of each
	 * channel, and whether every sample followed the one before. */
	int64_t audio_pts[MAX_AUDIO];
	uint32_t audio_frames[MAX_AUDIO];
	uint64_t audio_first[MAX_AUDIO][2];
	bool audio_ramp[MAX_AUDIO];
	size_t audio_encodes;
} h;

static const char *test_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "receive audio test";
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

static uint8_t payload[4] = {0x00, 0x00, 0x01, 0x65};

static bool video_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	pthread_mutex_lock(&h.mutex);
	if (!h.video_encodes++)
		memcpy(&h.video_start, frame->data[0], sizeof(h.video_start));
	pthread_mutex_unlock(&h.mutex);

	packet->type = OBS_ENCODER_VIDEO;
	packet->data = payload;
	packet->size = sizeof(payload);
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->keyframe = true;
	*received = true;
	return true;
}

static uint64_t ramp_index(float value)
{
	return (uint64_t)(value * RAMP_SCALE);
}

static bool audio_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	const float *ch[2] = {(const float *)frame->data[0], (const float *)frame->data[1]};
	bool ramp = ch[0] && ch[1];
	for (uint32_t i = 1; ramp && i < frame->frames; i++)
		ramp = ramp_index(ch[0][i]) == ramp_index(ch[0][0]) + i && ramp_index(ch[1][i]) == ramp_index(ch[0][i]);

	pthread_mutex_lock(&h.mutex);
	size_t k = h.audio_encodes++;
	if (k < MAX_AUDIO) {
		h.audio_pts[k] = frame->pts;
		h.audio_frames[k] = frame->frames;
		h.audio_first[k][0] = ch[0] ? ramp_index(ch[0][0]) : UINT64_MAX;
		h.audio_first[k][1] = ch[1] ? ramp_index(ch[1][0]) : UINT64_MAX;
		h.audio_ramp[k] = ramp;
	}
	pthread_mutex_unlock(&h.mutex);

	packet->type = OBS_ENCODER_AUDIO;
	packet->data = payload;
	packet->size = sizeof(payload);
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->keyframe = true;
	*received = true;
	return true;
}

static size_t audio_frame_size(void *data)
{
	UNUSED_PARAMETER(data);
	return FRAMESIZE;
}

static bool audio_input(void *param, uint64_t start_ts, uint64_t end_ts, uint64_t *new_ts, uint32_t active_mixers,
			struct audio_output_data *mixes)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(end_ts);
	UNUSED_PARAMETER(active_mixers);

	pthread_mutex_lock(&h.mutex);
	uint64_t n = h.ramp;
	if (h.packets < MAX_PACKETS) {
		h.packet_ts[h.packets] = start_ts;
		h.packet_n[h.packets] = n;
		h.packets++;
	}
	h.ramp += AUDIO_OUTPUT_FRAMES;
	pthread_mutex_unlock(&h.mutex);

	for (size_t c = 0; c < 2; c++) {
		float *out = mixes[0].data[c];
		for (size_t i = 0; i < AUDIO_OUTPUT_FRAMES; i++)
			out[i] = (float)(n + i) / RAMP_SCALE;
	}
	*new_ts = start_ts;
	return true;
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	return output;
}

static bool output_start(void *data)
{
	obs_output_t *output = data;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	if (!obs_output_initialize_encoders(output, 0))
		return false;
	return obs_output_begin_data_capture(output, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	obs_output_end_data_capture(data);
}

static void output_packet(void *data, struct encoder_packet *packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
}

static size_t audio_count(void)
{
	pthread_mutex_lock(&h.mutex);
	size_t count = h.audio_encodes;
	pthread_mutex_unlock(&h.mutex);
	return count;
}

static void feed_frame(void)
{
	struct video_frame frame;
	if (video_output_lock_frame(h.video, &frame, 1, h.next_ts)) {
		memset(frame.data[0], 0, frame.linesize[0] * WIDTH);
		memcpy(frame.data[0], &h.next_ts, sizeof(h.next_ts));
		video_output_unlock_frame(h.video);
	}
	h.next_ts += FRAME_MS * 1000000ULL;
	os_sleep_ms(FRAME_MS);
}

static bool feed_until(bool (*done)(void))
{
	for (int t = 0; t < WAIT_MS; t += FRAME_MS) {
		if (done())
			return true;
		feed_frame();
	}
	return done();
}

static bool enough_audio(void)
{
	return audio_count() >= WANT_AUDIO;
}

static bool output_inactive(void)
{
	return !obs_output_active(h.output);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(obs_startup("en-US", NULL, NULL));
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 50,
		.fps_den = 1,
		.base_width = WIDTH,
		.base_height = WIDTH,
		.output_width = WIDTH,
		.output_height = WIDTH,
		.output_format = VIDEO_FORMAT_RGBA,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_FULL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	assert_int_equal(obs_reset_video(&ovi), OBS_VIDEO_SUCCESS);

	struct obs_encoder_info venc = {
		.id = VENC_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = test_name,
		.create = encoder_create,
		.destroy = test_destroy,
		.encode = video_encode,
	};
	obs_register_encoder(&venc);

	struct obs_encoder_info aenc = {
		.id = AENC_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = test_name,
		.create = encoder_create,
		.destroy = test_destroy,
		.encode = audio_encode,
		.get_frame_size = audio_frame_size,
	};
	obs_register_encoder(&aenc);

	struct obs_output_info output = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED,
		.get_name = test_name,
		.create = output_create,
		.destroy = test_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);

	assert_int_equal(pthread_mutex_init(&h.mutex, NULL), 0);

	struct video_output_info vi = {
		.name = "driven video",
		.format = VIDEO_FORMAT_RGBA,
		.fps_num = 50,
		.fps_den = 1,
		.width = WIDTH,
		.height = WIDTH,
		.cache_size = 8,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_FULL,
	};
	assert_int_equal(video_output_open(&h.video, &vi), VIDEO_OUTPUT_SUCCESS);

	struct audio_output_info ai = {
		.name = "ramp audio",
		.samples_per_sec = RATE,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.speakers = SPEAKERS_STEREO,
		.input_callback = audio_input,
	};
	assert_int_equal(audio_output_open(&h.audio, &ai), AUDIO_OUTPUT_SUCCESS);
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	audio_output_close(h.audio);
	video_output_close(h.video);
	pthread_mutex_destroy(&h.mutex);
	obs_shutdown();
	return 0;
}

/* The ramp index of the stream at time ts: the packet that holds it, plus
 * the frames from the packet's time (util_mul_div64 rounds down). */
static uint64_t ramp_at(const struct harness *s, uint64_t ts)
{
	size_t j = 0;
	for (size_t i = 0; i < s->packets && i < MAX_PACKETS; i++)
		if (s->packet_ts[i] <= ts)
			j = i;
	return s->packet_n[j] + util_mul_div64(ts - s->packet_ts[j], RATE, 1000000000ULL);
}

/* What the callbacks recorded, copied under the mutex so a failed assert
 * never leaves it locked (the audio thread still takes it). */
static struct harness snap;

/* Starts the output with the video behind the audio, feeds frames until
 * WANT_AUDIO audio encodes, and stops. */
static void paired_audio_starts_at_the_video_from_the_buffer(void **state)
{
	UNUSED_PARAMETER(state);
	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "video", NULL, NULL);
	assert_non_null(venc);
	obs_encoder_set_video(venc, h.video);
	obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "audio", NULL, 0, NULL);
	assert_non_null(aenc);
	obs_encoder_set_audio(aenc, h.audio);
	h.output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	assert_non_null(h.output);
	obs_output_set_video_encoder(h.output, venc);
	obs_output_set_audio_encoder(h.output, aenc, 0);

	h.next_ts = os_gettime_ns() - VIDEO_BEHIND_NS;
	assert_true(obs_output_start(h.output));
	bool got = feed_until(enough_audio);
	obs_output_stop(h.output);
	bool stopped = feed_until(output_inactive);
	os_sleep_ms(200);

	obs_output_release(h.output);
	h.output = NULL;

	obs_encoder_release(aenc);
	obs_encoder_release(venc);

	pthread_mutex_lock(&h.mutex);
	snap = h;
	pthread_mutex_unlock(&h.mutex);

	print_message("%zu audio encodes, %zu video encodes, %zu packets\n", snap.audio_encodes, snap.video_encodes,
		      snap.packets);
	assert_true(got);
	assert_true(stopped);
	assert_true(snap.video_encodes > 0);

	/* The first sample the plugin gets is the stream's at the video's
	 * first frame (to the rounding of one sample), taken from the audio
	 * buffered while the video waited. */
	uint64_t expected = ramp_at(&snap, snap.video_start);
	uint64_t first = snap.audio_first[0][0];
	print_message("video start %llu, first sample %llu, expected %llu\n", (unsigned long long)snap.video_start,
		      (unsigned long long)first, (unsigned long long)expected);
	assert_true(first + 1 >= expected && first <= expected + 1);

	/* Every frame: framesize samples of the ramp on both channels, each
	 * frame after the one before, a pts from 0 stepping by framesize. */
	size_t count = snap.audio_encodes < MAX_AUDIO ? snap.audio_encodes : MAX_AUDIO;
	for (size_t k = 0; k < count; k++) {
		assert_int_equal(snap.audio_frames[k], FRAMESIZE);
		assert_int_equal(snap.audio_pts[k], (int64_t)(k * FRAMESIZE));
		assert_true(snap.audio_ramp[k]);
		assert_int_equal(snap.audio_first[k][0], first + k * FRAMESIZE);
		assert_int_equal(snap.audio_first[k][1], first + k * FRAMESIZE);
	}
}

int main(void)
{
	if (!getenv("DISPLAY"))
		return 77; /* Run with xvfb-run on headless Linux hosts. */
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(paired_audio_starts_at_the_video_from_the_buffer),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
