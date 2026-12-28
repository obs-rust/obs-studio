/* Stopping an output that records B-frames drops the frames shown just before
 * the last written frame (obsproject/obs-studio#14320).
 *
 * The outputs stopped at the first packet whose decoding timestamp
 * (sys_dts_usec) reached the stop time. An encoder writes a B-frame after
 * the P-frame it is shown before (display order P3 B4 B5 P6 is written
 * P3 P6 B4 B5), so when the stop time fell between P6 and B5 in written
 * order, P6 was kept and B5 was dropped: the file shows P6 after a gap of
 * one frame per dropped B-frame. The FFmpeg muxer (recording and replay
 * buffer), the HLS and MPEG-TS outputs, Hybrid MP4/MOV, FLV and RTMP all made
 * the same check.
 *
 * The test builds flv-output.c into the binary, feeds it an H.264 stream
 * with two B-frames between P-frames, stops it, and reads back the
 * presentation times of the video tags it wrote: they must have no gap.
 * Further cases check the shared stop rule (shared/output-stop) on its own,
 * and that writing the H.264 header of track 0 frees the header it builds
 * (#8039), and that HEVC header data no header can be built from writes no
 * tag (#7862). No libobs start-up: the header case sends the output's encoder
 * queries to the stubs below. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
/* Before cmocka.h: without it cmocka.h typedefs uintptr_t as 32 bits on
 * macOS arm64, and the encoder stub's pointer cast loses its top half
 * (#8087). */
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "plugins/obs-outputs/build/obs-outputs.pch.h"

/* The H.264 encoder of track 0, for write_video_header(). A case can give it
 * other header data. */
static const uint8_t avc_extra[] = {
	0, 0, 0, 1, 0x67, 0x64, 0x00, 0x1f, 0xac, 0xd9, 0x40, 0x50, /* SPS */
	0, 0, 0, 1, 0x68, 0xeb, 0xe3, 0xcb,                         /* PPS */
};
static const uint8_t *stub_extra = avc_extra;
static size_t stub_extra_size = sizeof(avc_extra);
static int stub_encoder;

static obs_encoder_t *stub_output_video(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? (obs_encoder_t *)&stub_encoder : NULL;
}

static bool stub_extra_data(const obs_encoder_t *enc, uint8_t **data, size_t *size)
{
	(void)enc;
	*data = (uint8_t *)(uintptr_t)stub_extra;
	*size = stub_extra_size;
	return true;
}

#define obs_output_get_video_encoder2 stub_output_video
#define obs_encoder_get_extra_data stub_extra_data

#include "flv-output.c.h"

const char *obs_module_text(const char *val)
{
	return val;
}

/* Timebase 1/1000, one frame every 10 ms, two B-frames between P-frames.
 * Frame n is shown at n * 10 ms; the encoder delays decoding timestamps by
 * two frames. */
#define FRAME_MS 10
#define BASE_USEC 5000000LL

struct frame {
	int pts; /* frame index in display order */
	int dts; /* frame index in written order, less the two-frame delay */
	bool keyframe;
};

/* Written order: I0 P3 B1 B2 P6 B4 B5 P9 B7 B8 P12 */
static const struct frame frames[] = {
	{0, -2, true}, {3, -1, false}, {1, 0, false}, {2, 1, false}, {6, 2, false},  {4, 3, false},
	{5, 4, false}, {9, 5, false},  {7, 6, false}, {8, 7, false}, {12, 8, false},
};

static uint8_t idr_nal[] = {0, 0, 0, 1, 0x65, 0x88, 0x84};
static uint8_t slice_nal[] = {0, 0, 0, 1, 0x41, 0x9a, 0x02};
static uint8_t aac_frame[] = {0x21, 0x10, 0x05};

static struct encoder_packet video_packet(const struct frame *f)
{
	struct encoder_packet pkt;
	memset(&pkt, 0, sizeof(pkt));
	pkt.type = OBS_ENCODER_VIDEO;
	pkt.timebase_num = 1;
	pkt.timebase_den = 1000;
	pkt.pts = f->pts * FRAME_MS;
	pkt.dts = f->dts * FRAME_MS;
	pkt.dts_usec = pkt.dts * 1000;
	pkt.sys_dts_usec = BASE_USEC + pkt.dts_usec;
	pkt.keyframe = f->keyframe;
	pkt.data = f->keyframe ? idr_nal : slice_nal;
	pkt.size = f->keyframe ? sizeof(idr_nal) : sizeof(slice_nal);
	return pkt;
}

static struct encoder_packet audio_packet(int ms)
{
	struct encoder_packet pkt;
	memset(&pkt, 0, sizeof(pkt));
	pkt.type = OBS_ENCODER_AUDIO;
	pkt.timebase_num = 1;
	pkt.timebase_den = 1000;
	pkt.pts = ms;
	pkt.dts = ms;
	pkt.dts_usec = ms * 1000LL;
	pkt.sys_dts_usec = BASE_USEC + pkt.dts_usec;
	pkt.data = aac_frame;
	pkt.size = sizeof(aac_frame);
	return pkt;
}

/* write_file_info() patches the duration into the FLV header at offset 58
 * when the output stops; this much padding stands in for that header. */
#define HEADER_PAD 128

struct written {
	int video_pts[32]; /* presentation times of the video tags */
	size_t video;
	size_t audio;
};

static void read_tags(FILE *file, struct written *out)
{
	memset(out, 0, sizeof(*out));
	assert_int_equal(fseek(file, HEADER_PAD, SEEK_SET), 0);

	uint8_t hdr[11];
	while (fread(hdr, 1, sizeof(hdr), file) == sizeof(hdr)) {
		uint32_t size = ((uint32_t)hdr[1] << 16) | ((uint32_t)hdr[2] << 8) | hdr[3];
		int32_t ts = (int32_t)(((uint32_t)hdr[7] << 24) | ((uint32_t)hdr[4] << 16) | ((uint32_t)hdr[5] << 8) |
				       hdr[6]);
		uint8_t body[64];
		assert_true(size <= sizeof(body));
		assert_int_equal(fread(body, 1, size, file), size);
		uint8_t prev[4];
		assert_int_equal(fread(prev, 1, sizeof(prev), file), sizeof(prev));

		if (hdr[0] == RTMP_PACKET_TYPE_VIDEO) {
			int32_t cts = (int32_t)(((uint32_t)body[2] << 16) | ((uint32_t)body[3] << 8) | body[4]);
			if (cts & 0x800000)
				cts -= 0x1000000;
			assert_true(out->video < 32);
			out->video_pts[out->video++] = ts + cts; /* ms */
		} else if (hdr[0] == RTMP_PACKET_TYPE_AUDIO) {
			out->audio++;
		}
	}
}

static int cmp_int(const void *a, const void *b)
{
	return *(const int *)a - *(const int *)b;
}

/* Feeds every frame (and, with `with_audio`, an audio packet 1 ms after each
 * video packet), stopping at `stop_frame` (a decoding time, in frames), and
 * reads back what the output wrote. */
static void record_to(int stop_frame, bool with_audio, struct written *out)
{
	/* in the working directory: every host can write there */
	const char *path = "test_output_bframe_stop.flv";

	struct flv_output *stream = flv_output_create(NULL, NULL);
	stream->file = fopen(path, "w+b");
	assert_non_null(stream->file);
	static const uint8_t pad[HEADER_PAD];
	assert_int_equal(fwrite(pad, 1, sizeof(pad), stream->file), sizeof(pad));

	stream->active = true;
	stream->sent_headers = true;
	stream->video_codec[0] = CODEC_H264;
	stream->audio_codec[0] = AUDIO_CODEC_AAC;

	bool stopped = false;
	for (size_t i = 0; i < sizeof(frames) / sizeof(frames[0]); i++) {
		if (i == 2)
			flv_output_stop(stream, (uint64_t)(BASE_USEC + stop_frame * FRAME_MS * 1000LL) * 1000ULL);
		struct encoder_packet v = video_packet(&frames[i]);
		flv_output_data(stream, &v);
		if (with_audio && flv_active(stream)) {
			struct encoder_packet a = audio_packet(frames[i].dts * FRAME_MS + 1);
			flv_output_data(stream, &a);
		}
		if (!flv_active(stream)) {
			stopped = true;
			break;
		}
	}
	/* flv_output_actual_stop() closed the file */
	assert_true(stopped);
	flv_output_destroy(stream);

	FILE *file = fopen(path, "rb");
	assert_non_null(file);
	read_tags(file, out);
	fclose(file);
	remove(path);

	/* presentation times relative to the first frame, in frames */
	qsort(out->video_pts, out->video, sizeof(int), cmp_int);
	int first = out->video ? out->video_pts[0] : 0;
	for (size_t i = 0; i < out->video; i++)
		out->video_pts[i] = (out->video_pts[i] - first) / FRAME_MS;
}

/* The stop time falls between P6 and B5 in written order: B4 and B5 are
 * shown before P6, so all of frames 0-6 must be in the file. */
static void bframes_before_last_frame_are_written(void **state)
{
	(void)state;
	struct written w;
	record_to(4, false, &w);

	assert_int_equal(w.video, 7);
	for (size_t i = 0; i < w.video; i++)
		assert_int_equal(w.video_pts[i], (int)i);
}

/* The same with audio between the video packets: audio past the stop time
 * is not written, and the trailing B-frames still are. */
static void bframes_written_with_audio_interleaved(void **state)
{
	(void)state;
	struct written w;
	record_to(4, true, &w);

	assert_int_equal(w.video, 7);
	for (size_t i = 0; i < w.video; i++)
		assert_int_equal(w.video_pts[i], (int)i);
	/* audio decoded before the stop time: dts -2..3 frames, plus 1 ms */
	assert_int_equal(w.audio, 6);
}

/* Unchanged: a stop time that falls on a P-frame in written order keeps
 * every frame shown before it and nothing after. */
static void stop_on_pframe_unchanged(void **state)
{
	(void)state;
	struct written w;
	record_to(5, false, &w);

	assert_int_equal(w.video, 7);
	for (size_t i = 0; i < w.video; i++)
		assert_int_equal(w.video_pts[i], (int)i);
}

/* The shared rule on its own (shared/output-stop/output-stop.h), which the
 * other six outputs call the same way. */

static struct encoder_packet at(enum obs_encoder_type type, size_t track, int64_t pts, int64_t sys_dts_usec)
{
	struct encoder_packet pkt;
	memset(&pkt, 0, sizeof(pkt));
	pkt.type = type;
	pkt.track_idx = track;
	pkt.pts = pts;
	pkt.sys_dts_usec = sys_dts_usec;
	return pkt;
}

/* Before the stop time everything is written; an audio-only output ends at
 * the first packet at or past it, as before. */
static void rule_audio_only_ends_at_stop_time(void **state)
{
	(void)state;
	struct output_stop stop;
	output_stop_reset(&stop);

	struct encoder_packet a = at(OBS_ENCODER_AUDIO, 0, 0, 999);
	assert_int_equal(output_stop_check(&stop, &a, 1000), OUTPUT_STOP_WRITE);
	output_stop_written(&stop, &a);
	a = at(OBS_ENCODER_AUDIO, 0, 1000, 1000);
	assert_int_equal(output_stop_check(&stop, &a, 1000), OUTPUT_STOP_END);
}

/* Video tracks are followed apart: a trailing B-frame of track 1 is written
 * by the newest frame of track 1, not of track 0, and a track with nothing
 * written yet ends the output. */
static void rule_follows_each_video_track(void **state)
{
	(void)state;
	struct output_stop stop;
	output_stop_reset(&stop);

	struct encoder_packet v = at(OBS_ENCODER_VIDEO, 0, 900, 500);
	output_stop_written(&stop, &v);
	v = at(OBS_ENCODER_VIDEO, 1, 600, 500);
	output_stop_written(&stop, &v);

	v = at(OBS_ENCODER_VIDEO, 1, 700, 1000);
	assert_int_equal(output_stop_check(&stop, &v, 1000), OUTPUT_STOP_END);
	v = at(OBS_ENCODER_VIDEO, 1, 500, 1000);
	assert_int_equal(output_stop_check(&stop, &v, 1000), OUTPUT_STOP_WRITE);
	v = at(OBS_ENCODER_VIDEO, 2, 0, 1000);
	assert_int_equal(output_stop_check(&stop, &v, 1000), OUTPUT_STOP_END);

	/* audio past the stop time waits for the video to end */
	struct encoder_packet a = at(OBS_ENCODER_AUDIO, 0, 1000, 1000);
	assert_int_equal(output_stop_check(&stop, &a, 1000), OUTPUT_STOP_SKIP);
}

/* A forced stop (stop time 0) ends at the next packet, B-frame or audio:
 * nothing may come after it. */
static void rule_forced_stop_ends_at_once(void **state)
{
	(void)state;
	struct output_stop stop;
	output_stop_reset(&stop);

	struct encoder_packet v = at(OBS_ENCODER_VIDEO, 0, 900, 500);
	output_stop_written(&stop, &v);

	v = at(OBS_ENCODER_VIDEO, 0, 800, 600);
	assert_int_equal(output_stop_check(&stop, &v, 0), OUTPUT_STOP_END);
	struct encoder_packet a = at(OBS_ENCODER_AUDIO, 0, 600, 600);
	assert_int_equal(output_stop_check(&stop, &a, 0), OUTPUT_STOP_END);
}

/* A restarted output starts from nothing: the previous run's frames do not
 * keep it writing. */
static void rule_reset_forgets_written_frames(void **state)
{
	(void)state;
	struct output_stop stop;
	output_stop_reset(&stop);

	struct encoder_packet v = at(OBS_ENCODER_VIDEO, 0, 900, 500);
	output_stop_written(&stop, &v);
	output_stop_reset(&stop);

	v = at(OBS_ENCODER_VIDEO, 0, 100, 1000);
	assert_int_equal(output_stop_check(&stop, &v, 1000), OUTPUT_STOP_END);
}

/* write_video_header() builds the H.264 header of track 0 with
 * obs_parse_avc_header(), which allocates it, and write_packet() does not
 * free it: every FLV recording leaked it once (#8039). */
static void track0_h264_header_is_freed(void **state)
{
	(void)state;
	const char *path = "test_output_bframe_stop_header.flv";

	struct flv_output *stream = flv_output_create(NULL, NULL);
	stream->file = fopen(path, "w+b");
	assert_non_null(stream->file);
	stream->video_codec[0] = CODEC_H264;

	for (int i = 0; i < 3; i++) {
		const long before = bnum_allocs();
		assert_true(write_video_header(stream, 0));
		assert_int_equal(bnum_allocs(), before);
	}

	/* the tag holds the AVC decoder configuration record */
	assert_true(ftell(stream->file) > 0);
	fclose(stream->file);
	stream->file = NULL;
	flv_output_destroy(stream);
	remove(path);
}

#ifdef ENABLE_HEVC
/* HEVC header data with a start code but no PPS: no decoder configuration
 * record can be built from it (#7862). */
static const uint8_t hevc_no_pps[] = {
	0,    0,    0,    1,    0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00,
	0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x90, 0x09, /* VPS */
	0,    0,    0,    1,    0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00,
	0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0xa0, 0x10, 0x20, 0x20, 0x59, 0x65, 0x64, 0x92, 0x4c, 0xaf,
	0x01, 0x68, 0x08, 0x00, 0x00, 0x03, 0x00, 0x08, 0x00, 0x00, 0x03, 0x00, 0xf0, 0x40, /* SPS */
};

/* write_video_header() writes no sequence start tag when no HEVC header can be
 * built from the encoder's data, and says it failed. Before, it wrote a tag
 * whose size counted the parameter sets it did not hold, and an FLV reader
 * lost its place in the file (#7862). */
static void unusable_hevc_header_writes_no_tag(void **state)
{
	(void)state;
	const char *path = "test_output_bframe_stop_hevc.flv";

	const long before = bnum_allocs();
	struct flv_output *stream = flv_output_create(NULL, NULL);
	stream->file = fopen(path, "w+b");
	assert_non_null(stream->file);
	stream->video_codec[0] = CODEC_HEVC;
	stub_extra = hevc_no_pps;
	stub_extra_size = sizeof(hevc_no_pps);

	const bool written = write_video_header(stream, 0);
	const long written_bytes = ftell(stream->file);

	stub_extra = avc_extra;
	stub_extra_size = sizeof(avc_extra);
	fclose(stream->file);
	stream->file = NULL;
	flv_output_destroy(stream);
	remove(path);

	assert_int_equal(written_bytes, 0);
	assert_false(written);
	assert_int_equal(bnum_allocs(), before);
}
#endif

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(bframes_before_last_frame_are_written),
		cmocka_unit_test(bframes_written_with_audio_interleaved),
		cmocka_unit_test(stop_on_pframe_unchanged),
		cmocka_unit_test(rule_audio_only_ends_at_stop_time),
		cmocka_unit_test(rule_follows_each_video_track),
		cmocka_unit_test(rule_forced_stop_ends_at_once),
		cmocka_unit_test(rule_reset_forgets_written_frames),
		cmocka_unit_test(track0_h264_header_is_freed),
#ifdef ENABLE_HEVC
		cmocka_unit_test(unusable_hevc_header_writes_no_tag),
#endif
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
