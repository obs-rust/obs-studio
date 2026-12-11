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
 * No libobs start-up. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(bframes_before_last_frame_are_written),
		cmocka_unit_test(bframes_written_with_audio_interleaved),
		cmocka_unit_test(stop_on_pframe_unchanged),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
