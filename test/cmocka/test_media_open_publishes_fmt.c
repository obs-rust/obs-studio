#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include <util/bmem.h>
#include <util/c99defs.h>
#include <util/platform.h>
#include <util/threading.h>

#include <media-playback/media-playback.h>
#include <media-playback/media.h>

/* #6496: mp_media_get_duration() and mp_media_get_frames() run on the
 * caller's thread (obs-websocket GetMediaInputStatus, transitions), while
 * init_avformat() on the media thread stored a fresh context in m->fmt before
 * avformat_open_input(), which frees it and stores NULL when the open fails.
 * A reader could pass the NULL check and then read freed memory or NULL.
 *
 * The media thread opens a FIFO here. Opening it for writing succeeds only once
 * the reader has opened it inside avformat_open_input(), which then blocks
 * probing for data. At that point no context may be published: m->fmt stays
 * NULL until the stream info is found. Closing the FIFO without writing then
 * makes the open fail: an empty stream has no format on any FFmpeg version,
 * where a text-ish demuxer might one day claim a few bytes of garbage.
 *
 * #6889: every wait here has a bound and names the step that ran out, so a
 * hang fails in seconds with a reason instead of at CTest's timeout. */

#define WAIT_LIMIT_S 10
#define WAIT_LIMIT_NS (WAIT_LIMIT_S * 1000000000ULL)
#define FIFO_DIR_TEMPLATE "/tmp/obs-media-fifo-XXXXXX"

/* The media thread's entry, shared with cache.c.h (no header). */
extern bool mp_media_init2(mp_media_t *m);

struct opener {
	mp_media_t *media;
	bool opened;
	volatile bool done;
};

static void *open_media(void *data)
{
	struct opener *opener = data;
	opener->opened = mp_media_init2(opener->media);
	os_atomic_store_bool(&opener->done, true);
	return NULL;
}

struct fifo_open {
	char dir[sizeof(FIFO_DIR_TEMPLATE)];
	char path[sizeof(FIFO_DIR_TEMPLATE) + 16];
	mp_media_t media;
	struct opener opener;
	pthread_t thread;
};

static void make_fifo(struct fifo_open *f)
{
	memcpy(f->dir, FIFO_DIR_TEMPLATE, sizeof(FIFO_DIR_TEMPLATE));
	assert_non_null(mkdtemp(f->dir));
	snprintf(f->path, sizeof(f->path), "%s/stream", f->dir);
	assert_int_equal(mkfifo(f->path, 0600), 0);
}

static void start_open(struct fifo_open *f)
{
	assert_int_equal(pthread_mutex_init(&f->media.mutex, NULL), 0);
	f->media.path = bstrdup(f->path);
	f->media.is_local_file = true;
	f->opener.media = &f->media;
	assert_int_equal(pthread_create(&f->thread, NULL, open_media, &f->opener), 0);
}

/* Opens the write end once the FIFO has a reader. A non-blocking open fails
 * with ENXIO while it has none, where a blocking one waits for it forever. */
static int open_writer(struct fifo_open *f)
{
	uint64_t start = os_gettime_ns();
	for (;;) {
		int fd = open(f->path, O_WRONLY | O_NONBLOCK);
		if (fd >= 0)
			return fd;
		if (errno != ENXIO)
			fail_msg("opening the FIFO for writing failed: %s", strerror(errno));
		if (os_atomic_load_bool(&f->opener.done))
			fail_msg("the media thread finished (opened: %d) without opening the FIFO", f->opener.opened);
		if (os_gettime_ns() - start > WAIT_LIMIT_NS)
			fail_msg("the media thread did not open the FIFO for reading within %d s", WAIT_LIMIT_S);
		os_sleep_ms(1);
	}
}

/* Waits for the media thread to leave the open, then joins it. A media thread
 * that opened the FIFO only after the writer closed waits in open() for the
 * next writer, so while it runs, a writer opens and closes again every
 * POKE_INTERVAL_NS: the media thread's open then returns and it reads EOF.
 * The test writes nothing, so this cannot give the probe any data. */
#define POKE_INTERVAL_NS 50000000ULL

static void finish_open(struct fifo_open *f)
{
	uint64_t start = os_gettime_ns();
	uint64_t last_poke = start;
	while (!os_atomic_load_bool(&f->opener.done)) {
		uint64_t now = os_gettime_ns();
		if (now - start > WAIT_LIMIT_NS)
			fail_msg("the media thread was still opening the FIFO %d s after the writer closed",
				 WAIT_LIMIT_S);
		if (now - last_poke > POKE_INTERVAL_NS) {
			int fd = open(f->path, O_WRONLY | O_NONBLOCK);
			if (fd >= 0)
				close(fd);
			last_poke = now;
		}
		os_sleep_ms(1);
	}
	assert_int_equal(pthread_join(f->thread, NULL), 0);
}

static void remove_fifo(struct fifo_open *f)
{
	bfree(f->media.path);
	pthread_mutex_destroy(&f->media.mutex);
	unlink(f->path);
	rmdir(f->dir);
}

static void *published_fmt(mp_media_t *media)
{
	pthread_mutex_lock(&media->mutex);
	void *fmt = media->fmt;
	pthread_mutex_unlock(&media->mutex);
	return fmt;
}

static void no_context_is_published_while_the_open_runs(void **state)
{
	UNUSED_PARAMETER(state);

	struct fifo_open f = {0};
	make_fifo(&f);
	start_open(&f);

	/* Returns once the media thread has opened the FIFO for reading. */
	int fd = open_writer(&f);

	assert_null(published_fmt(&f.media));
	assert_int_equal(mp_media_get_duration(&f.media), 0);
	assert_int_equal(mp_media_get_frames(&f.media), 0);

	close(fd);

	finish_open(&f);
	assert_false(f.opener.opened);
	assert_null(published_fmt(&f.media));
	assert_int_equal(mp_media_get_duration(&f.media), 0);

	remove_fifo(&f);
}

/* #6889: the writer opens as soon as the FIFO has any reader. If that reader
 * is not the media thread (something else on the host opened the FIFO first),
 * the writer can close before the media thread opens it, and the media thread
 * then waits in open() for a writer that is gone. The test holds a reader of
 * its own and opens and closes the writer before the media thread starts, so
 * that order is certain here. */
static void an_open_that_starts_after_the_writer_closed_still_ends(void **state)
{
	UNUSED_PARAMETER(state);

	struct fifo_open f = {0};
	make_fifo(&f);

	int reader = open(f.path, O_RDONLY | O_NONBLOCK);
	assert_true(reader >= 0);
	int fd = open(f.path, O_WRONLY | O_NONBLOCK);
	assert_true(fd >= 0);
	close(fd);

	start_open(&f);
	finish_open(&f);
	assert_false(f.opener.opened);
	assert_null(published_fmt(&f.media));

	close(reader);
	remove_fifo(&f);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(no_context_is_published_while_the_open_runs),
		cmocka_unit_test(an_open_that_starts_after_the_writer_closed_still_ends),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
