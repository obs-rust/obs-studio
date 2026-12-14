/* Exercise the real private output callbacks with a throttled helper. */
#include "obs-ffmpeg-mux.c.h"
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

enum scenario { IDLE, BURST, SHORT_WRITE, EXIT_ERROR, OVERSIZE, FULL, SPLIT, PENDING, ENCODER_ERROR, TIMED };
static enum scenario scenario;
static pthread_t producer;
static os_event_t *release_sink, *finished;
static int writes, errors, ends, code, changes, headers;
static bool on_producer, bad_packet, filename;

const char *obs_module_text(const char *key)
{
	return key;
}

obs_data_t *obs_output_get_settings(const obs_output_t *output)
{
	(void)output;
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "directory", "/tmp");
	obs_data_set_string(settings, "format", "mux-test");
	obs_data_set_string(settings, "extension", "mkv");
	return settings;
}

obs_encoder_t *obs_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	(void)output;
	return scenario == PENDING && !idx ? (obs_encoder_t *)&producer : NULL;
}

bool obs_encoder_get_extra_data(const obs_encoder_t *encoder, uint8_t **data, size_t *size)
{
	(void)encoder;
	static uint8_t header = 255;
	*data = &header;
	*size = 1;
	return true;
}

size_t os_process_pipe_write(os_process_pipe_t *pipe, const uint8_t *data, size_t size)
{
	(void)pipe;
	if (!writes) {
		on_producer = pthread_equal(producer, pthread_self()) != 0;
		if (scenario == BURST)
			os_sleep_ms(100);
		if (!on_producer)
			os_event_wait(release_sink);
	}
	if (filename) {
		filename = false;
		bad_packet |= size != strlen("/tmp/mux-test.mkv") || memcmp(data, "/tmp/mux-test.mkv", size);
		return size;
	}
	struct ffm_packet_info h;
	if (size < sizeof(h))
		return 0;
	memcpy(&h, data, sizeof(h));
	if (h.type == FFM_PACKET_CHANGE_FILE) {
		changes++;
		bad_packet |= writes != 4;
		filename = true;
		return size;
	}
	if (size != sizeof(h) + 1)
		return 0;
	uint8_t byte = data[sizeof(h)];
	if (changes && !headers) {
		headers++;
		bad_packet |= byte != 255;
		return size;
	}
	int expected = writes - (changes ? 4 : 0);
	bad_packet |= h.pts != expected || h.dts != expected || h.size != 1 || h.type != FFM_PACKET_VIDEO ||
		      byte != (uint8_t)writes;
	++writes;
	return scenario == SHORT_WRITE ? size - 1 : size;
}

int os_process_pipe_destroy(os_process_pipe_t *pipe)
{
	return pipe && scenario == EXIT_ERROR ? FFM_UNSUPPORTED : 0;
}

size_t os_process_pipe_read_err(os_process_pipe_t *pipe, uint8_t *data, size_t size)
{
	(void)pipe;
	(void)data;
	(void)size;
	return 0;
}

void obs_output_signal_stop(obs_output_t *output, int error)
{
	(void)output;
	code = error;
	++errors;
	os_event_signal(finished);
}

void obs_output_end_data_capture(obs_output_t *output)
{
	(void)output;
	++ends;
	os_event_signal(finished);
}

static void run(struct ffmpeg_muxer *s, enum scenario test, int expected_error)
{
	scenario = test;
	writes = errors = ends = changes = headers = code = 0;
	on_producer = bad_packet = filename = false;
	assert_int_equal(os_event_init(&finished, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&release_sink, OS_EVENT_TYPE_MANUAL), 0);
	s->active = s->capturing = s->sent_headers = s->allow_overwrite = true;
	s->split_file = test == SPLIT || test == PENDING;
	s->pipe = (os_process_pipe_t *)s;
	output_stop_reset(&s->stop_state);
	ts_offset_clear(s);
	assert_true(mux_writer_start(s));
	uint64_t start = os_gettime_ns();
	int packets = test == FULL ? 4096 : test == IDLE ? 0 : 8;
	for (int i = 0; i < packets; ++i) {
		if (i == 3 && s->split_file) {
			calldata_t cd = {0};
			split_file_proc(s, &cd);
			calldata_free(&cd);
		}
		if (i == 5 && test == TIMED)
			ffmpeg_mux_stop(s, 7000);
		long *refs = bmalloc(sizeof(long) + 1);
		*refs = 1;
		struct encoder_packet p = {.data = (uint8_t *)(refs + 1),
					   .size = 1,
					   .type = OBS_ENCODER_VIDEO,
					   .pts = i,
					   .dts = i,
					   .sys_dts_usec = i,
					   .timebase_den = 1,
					   .keyframe = i % 2 == 0};
		*p.data = (uint8_t)i;
		ffmpeg_mux_data(s, &p);
		obs_encoder_packet_release(&p);
	}
	uint64_t elapsed = os_gettime_ns() - start;
	if (test == OVERSIZE) {
		struct encoder_packet huge = {.size = 64u * 1024u * 1024u + 1};
		ffmpeg_mux_data(s, &huge);
	}
	if (test == ENCODER_ERROR)
		ffmpeg_mux_data(s, NULL);
	if (test != TIMED)
		ffmpeg_mux_stop(s, 0);
	os_event_signal(release_sink);
	/* Joining also closes the queue. Require completion without its help. */
	assert_int_equal(os_event_timedwait(finished, 5000), 0);
	mux_writer_join(s);
	os_event_destroy(finished);
	os_event_destroy(release_sink);
	if (test == BURST)
		print_message("producer burst %llu ns\n", (unsigned long long)elapsed);
	assert_false(on_producer);
	assert_false(bad_packet || filename);
	assert_int_equal(changes, test == SPLIT);
	assert_int_equal(headers, changes);
	if (test == FULL)
		assert_int_equal(writes, 512);
	else
		assert_int_equal(writes, test == SHORT_WRITE ? 1 : test == TIMED ? 7 : packets);
	assert_int_equal(errors, !!expected_error);
	assert_int_equal(code, expected_error);
	assert_int_equal(ends, !expected_error);
	assert_int_equal(ffmpeg_mux_total_bytes(s), test == SHORT_WRITE ? 0 : writes + headers);
}

static void writer(void **state)
{
	(void)state;
	producer = pthread_self();
	struct ffmpeg_muxer *s = bzalloc(sizeof(*s));
	s->writer = mux_writer_create();
	assert_non_null(s->writer);
	run(s, BURST, 0);
	run(s, IDLE, 0);
	run(s, SHORT_WRITE, OBS_OUTPUT_ENCODE_ERROR);
	run(s, EXIT_ERROR, OBS_OUTPUT_UNSUPPORTED);
	run(s, OVERSIZE, OBS_OUTPUT_ERROR);
	run(s, FULL, OBS_OUTPUT_ERROR);
	run(s, SPLIT, 0);
	run(s, PENDING, 0);
	run(s, ENCODER_ERROR, OBS_OUTPUT_ENCODE_ERROR);
	run(s, TIMED, 0);
	ffmpeg_mux_destroy(s);
}

int main(void)
{
	const struct CMUnitTest tests[] = {cmocka_unit_test(writer)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
