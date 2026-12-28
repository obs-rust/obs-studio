/* A deliberate race on a struct that Rust code in libobs writes through a raw
 * pointer (#7940). sanitize.py builds it for the tsan-rust pass: ThreadSanitizer
 * must report it without the lock and stay silent with it. The tsan pass does
 * not instrument Rust, so it misses both the Rust/Rust and the Rust/C case.
 *
 * rust_race_check rust|c race|locked: what the second thread runs, and whether
 * both threads hold one mutex. Prints "done". */
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <util/bitstream.h>

static struct bitstream_reader reader;
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static int locked;

static void *run(void *writes_from_c)
{
	for (int i = 0; i < 2000; i++) {
		if (locked)
			pthread_mutex_lock(&mutex);
		if (writes_from_c)
			reader.pos = 0;
		else
			bitstream_reader_read_bits(&reader, 1);
		if (locked)
			pthread_mutex_unlock(&mutex);
	}
	return NULL;
}

int main(int argc, char **argv)
{
	uint8_t data[4] = {0};
	pthread_t threads[2];

	if (argc != 3)
		return 2;
	locked = strcmp(argv[2], "locked") == 0;
	bitstream_reader_init(&reader, data, sizeof(data));
	if (pthread_create(&threads[0], NULL, run, NULL) != 0 ||
	    pthread_create(&threads[1], NULL, run, strcmp(argv[1], "c") == 0 ? &reader : NULL) != 0)
		return 2;
	pthread_join(threads[0], NULL);
	pthread_join(threads[1], NULL);
	puts("done");
	return 0;
}
