/* sndio: the capture thread counts frames, not samples.
 *
 * sndio_thread() divided the bytes that sio_read() returned by the bytes per
 * sample only, so with more than one channel it told libobs there were
 * rchan times as many frames as were read. libobs then reads rchan times the
 * data from the record buffer (stale bytes, and past its end from 4 channels
 * on: the buffer holds appbufsz * bps * 4 bytes), and the timestamps run
 * rchan times too fast. Upstream obsproject/obs-studio#14388.
 *
 * The real capture code is compiled in. libsndio is replaced by the functions
 * below (declared in sndio-stubs/sndio.h): sio_read() delivers a known number
 * of frames for the channel count that was set, twice, then the device hangs
 * up. obs_source_output_audio is wrapped to keep what OBS receives. No sndio
 * server or sound card is needed. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include "plugins/sndio/sndio-input.c.h"

const char *obs_module_text(const char *val)
{
	return val;
}

#define FRAMES_PER_READ 240u
#define READS 2
#define RATE 48000u
#define NSEC_PER_SEC_TEST 1000000000ULL

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cond = PTHREAD_COND_INITIALIZER;

static unsigned int set_rchan;
static unsigned int set_bps;
static int reads;
static size_t bytes_read[READS];
static int outputs;
static struct obs_source_audio got[READS];
/* Whether each packet carried data, taken while its buffer was live: the
 * capture thread frees the buffer after sio_close(), so got[i].data[0] is
 * not read after the capture ends. */
static bool has_data[READS];
static bool closed;
static int wake_pipe[2] = {-1, -1};

static void reset(void)
{
	pthread_mutex_lock(&lock);
	set_rchan = 0;
	set_bps = 0;
	reads = 0;
	outputs = 0;
	closed = false;
	memset(bytes_read, 0, sizeof(bytes_read));
	memset(got, 0, sizeof(got));
	memset(has_data, 0, sizeof(has_data));
	pthread_mutex_unlock(&lock);
}

void __wrap_obs_source_output_audio(obs_source_t *source, const struct obs_source_audio *audio)
{
	(void)source;
	pthread_mutex_lock(&lock);
	if (outputs < READS) {
		got[outputs] = *audio;
		has_data[outputs] = audio->data[0] != NULL;
		memset(got[outputs].data, 0, sizeof(got[outputs].data));
	}
	outputs++;
	pthread_mutex_unlock(&lock);
}

/* libsndio stand-ins */

struct sio_hdl {
	int unused;
};
static struct sio_hdl fake_hdl;

void sio_initpar(struct sio_par *par)
{
	memset(par, 0xff, sizeof(*par));
}

struct sio_hdl *sio_open(const char *name, unsigned int mode, int nbio)
{
	(void)name;
	(void)mode;
	(void)nbio;
	return &fake_hdl;
}

void sio_close(struct sio_hdl *hdl)
{
	(void)hdl;
	pthread_mutex_lock(&lock);
	closed = true;
	pthread_cond_broadcast(&cond);
	pthread_mutex_unlock(&lock);
}

int sio_setpar(struct sio_hdl *hdl, struct sio_par *par)
{
	(void)hdl;
	par->round = FRAMES_PER_READ;
	par->appbufsz = 2 * FRAMES_PER_READ;
	par->bufsz = par->appbufsz;
	pthread_mutex_lock(&lock);
	set_rchan = par->rchan;
	set_bps = par->bps;
	pthread_mutex_unlock(&lock);
	return 1;
}

int sio_start(struct sio_hdl *hdl)
{
	(void)hdl;
	return 1;
}

int sio_stop(struct sio_hdl *hdl)
{
	(void)hdl;
	return 1;
}

int sio_nfds(struct sio_hdl *hdl)
{
	(void)hdl;
	return 1;
}

/* A pipe with a byte in it: always readable, so poll() returns at once. */
int sio_pollfd(struct sio_hdl *hdl, struct pollfd *pfd, int events)
{
	(void)hdl;
	pfd->fd = wake_pipe[0];
	pfd->events = (short)events;
	return 1;
}

int sio_revents(struct sio_hdl *hdl, struct pollfd *pfd)
{
	(void)hdl;
	(void)pfd;
	pthread_mutex_lock(&lock);
	int r = reads < READS ? POLLIN : POLLHUP;
	pthread_mutex_unlock(&lock);
	return r;
}

/* FRAMES_PER_READ whole frames of the format that was set, each sample
 * numbered, or less when the plugin's buffer is smaller. */
size_t sio_read(struct sio_hdl *hdl, void *buf, size_t nbytes)
{
	(void)hdl;
	pthread_mutex_lock(&lock);
	size_t frame_size = (size_t)set_bps * set_rchan;
	size_t n = (size_t)FRAMES_PER_READ * frame_size;
	if (n > nbytes)
		n = nbytes / frame_size * frame_size;
	memset(buf, 0x11, n);
	if (reads < READS)
		bytes_read[reads] = n;
	reads++;
	pthread_mutex_unlock(&lock);
	return n;
}

int sio_eof(struct sio_hdl *hdl)
{
	(void)hdl;
	return 0;
}

/* Runs the source with the given channel count until the device hangs up. */
static void capture(unsigned int channels)
{
	reset();

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "device", SIO_DEVANY);
	obs_data_set_int(settings, "rate", RATE);
	obs_data_set_int(settings, "bits", 16);
	obs_data_set_int(settings, "channels", channels);

	void *data = sndio_output_capture.create(settings, NULL);
	assert_non_null(data);

	struct timespec deadline;
	clock_gettime(CLOCK_REALTIME, &deadline);
	deadline.tv_sec += 10;
	pthread_mutex_lock(&lock);
	int rc = 0;
	while (!closed && rc == 0)
		rc = pthread_cond_timedwait(&cond, &lock, &deadline);
	bool thread_done = closed;
	pthread_mutex_unlock(&lock);
	assert_true(thread_done);

	sndio_output_capture.destroy(data);
	obs_data_release(settings);
}

/* Each packet's frame count is what sio_read() returned, in frames; libobs
 * reads no byte that was not read from the device, and the second packet's
 * timestamp is the first one's plus the first packet's duration. The
 * capture thread has ended (sio_close() handed off under the lock), so the
 * results are read without it. */
static void check_packets(unsigned int channels)
{
	assert_int_equal(outputs, READS);
	assert_int_equal(set_rchan, channels);
	for (int i = 0; i < READS; i++) {
		size_t frame_size = (size_t)set_bps * channels;
		assert_int_equal(bytes_read[i] % frame_size, 0);
		assert_int_equal(got[i].frames, bytes_read[i] / frame_size);
		assert_true((size_t)got[i].frames * frame_size <= bytes_read[i]);
		assert_int_equal(got[i].format, AUDIO_FORMAT_16BIT);
		assert_int_equal(got[i].samples_per_sec, RATE);
		assert_true(has_data[i]);
	}
	uint64_t frames_read = bytes_read[0] / ((size_t)set_bps * channels);
	uint64_t expected_step = util_mul_div64(frames_read, NSEC_PER_SEC_TEST, RATE);
	assert_int_equal(got[1].timestamp - got[0].timestamp, expected_step);
}

/* Control: one channel, where samples and frames are the same. */
static void test_mono_frames(void **state)
{
	(void)state;
	capture(1);
	check_packets(1);
	assert_int_equal(got[0].speakers, SPEAKERS_MONO);
	assert_int_equal(got[0].frames, FRAMES_PER_READ);
}

static void test_stereo_frames(void **state)
{
	(void)state;
	capture(2);
	check_packets(2);
	assert_int_equal(got[0].speakers, SPEAKERS_STEREO);
	assert_int_equal(got[0].frames, FRAMES_PER_READ);
}

static void test_four_channel_frames(void **state)
{
	(void)state;
	capture(4);
	check_packets(4);
	assert_int_equal(got[0].speakers, SPEAKERS_4POINT0);
}

static int setup(void **state)
{
	(void)state;
	if (pipe(wake_pipe) != 0)
		return -1;
	return write(wake_pipe[1], "x", 1) == 1 ? 0 : -1;
}

static int teardown(void **state)
{
	(void)state;
	close(wake_pipe[0]);
	close(wake_pipe[1]);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_mono_frames),
		cmocka_unit_test(test_stereo_frames),
		cmocka_unit_test(test_four_channel_frames),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
