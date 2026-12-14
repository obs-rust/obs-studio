/* The interleaver can retain a keyframe while small packets keep arriving. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include "plugins/obs-ffmpeg/ffmpeg-mux/build/ffmpeg-mux.pch.h"

int ffmpeg_mux_main(int argc, char *argv[]);
#define main ffmpeg_mux_main
#include "plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.c.h"
#undef main

static void retained_keyframe_does_not_inflate_audio(void **state)
{
	(void)state;
	AVBufferRef *buffer = NULL;
	assert_true(prepare_packet_buffer(&buffer, 2 * 1024 * 1024));
	buffer->data[0] = 0x47;
	AVBufferRef *held = av_buffer_ref(buffer);
	assert_non_null(held);

	assert_true(prepare_packet_buffer(&buffer, 256));
	assert_true(av_buffer_is_writable(buffer));
	assert_int_equal(buffer->size, 256 + AV_INPUT_BUFFER_PADDING_SIZE);
	buffer->data[0] = 0;
	assert_int_equal(held->data[0], 0x47);

	uint8_t *storage = buffer->data;
	assert_true(prepare_packet_buffer(&buffer, 128));
	assert_ptr_equal(storage, buffer->data);
	assert_false(prepare_packet_buffer(&buffer, UINT32_MAX));
	assert_ptr_equal(storage, buffer->data);
	av_buffer_unref(&held);
	av_buffer_unref(&buffer);
}

int main(void)
{
	const struct CMUnitTest tests[] = {cmocka_unit_test(retained_keyframe_does_not_inflate_audio)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
