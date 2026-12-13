#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include <util/bmem.h>
#include <util/c99defs.h>
#include <util/threading.h>

#include <media-playback/media-playback.h>
#include <media-playback/media.h>

/* #6496: mp_media_get_duration() and mp_media_get_frames() run on the
 * caller's thread (obs-websocket GetMediaInputStatus, transitions), while
 * init_avformat() on the media thread stored a fresh context in m->fmt before
 * avformat_open_input(), which frees it and stores NULL when the open fails.
 * A reader could pass the NULL check and then read freed memory or NULL.
 *
 * The media thread opens a FIFO here. Opening it for writing returns only once
 * the reader has opened it inside avformat_open_input(), which then blocks
 * probing for data. At that point no context may be published: m->fmt stays
 * NULL until the stream info is found. Garbage then makes the open fail. */

/* The media thread's entry, shared with cache.c.h (no header). */
extern bool mp_media_init2(mp_media_t *m);

struct opener {
	mp_media_t *media;
	bool opened;
};

static void *open_media(void *data)
{
	struct opener *opener = data;
	opener->opened = mp_media_init2(opener->media);
	return NULL;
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

	char dir[] = "/tmp/obs-media-fifo-XXXXXX";
	assert_non_null(mkdtemp(dir));
	char path[sizeof(dir) + 16];
	snprintf(path, sizeof(path), "%s/stream", dir);
	assert_int_equal(mkfifo(path, 0600), 0);

	mp_media_t media = {0};
	assert_int_equal(pthread_mutex_init(&media.mutex, NULL), 0);
	media.path = bstrdup(path);
	media.is_local_file = true;

	struct opener opener = {.media = &media};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, open_media, &opener), 0);

	/* Blocks until the media thread has opened the FIFO for reading. */
	int fd = open(path, O_WRONLY);
	assert_true(fd >= 0);

	assert_null(published_fmt(&media));
	assert_int_equal(mp_media_get_duration(&media), 0);
	assert_int_equal(mp_media_get_frames(&media), 0);

	static const char garbage[] = "this is not a media file, it is plain text\n";
	assert_int_equal(write(fd, garbage, sizeof(garbage) - 1), (ssize_t)(sizeof(garbage) - 1));
	close(fd);

	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_false(opener.opened);
	assert_null(published_fmt(&media));
	assert_int_equal(mp_media_get_duration(&media), 0);

	bfree(media.path);
	pthread_mutex_destroy(&media.mutex);
	unlink(path);
	rmdir(dir);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(no_context_is_published_while_the_open_runs),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
