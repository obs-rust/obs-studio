/* pthread_clockjoin_np() for the TSan pass (#7906). GCC's libtsan does not
 * intercept it, so a thread that Qt 6.9 or later joined with it stays "live"
 * for TSan, and the next thread with the same id ends the process with a
 * failed CHECK. libtsan does intercept pthread_timedjoin_np(), so this
 * definition, linked into each executable, passes the join on to that one.
 *
 * It hides no report: TSan sees one more join. sanitize.py leaves it out when
 * libtsan knows the function (LLVM's does); then this file can go.
 * clockjoin_check.c is its test. */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <time.h>

#define NSEC_PER_SEC 1000000000

int pthread_clockjoin_np(pthread_t thread, void **result, clockid_t clock, const struct timespec *deadline)
{
	if (clock != CLOCK_MONOTONIC && clock != CLOCK_REALTIME) {
		return EINVAL;
	}
	/* No deadline waits for ever; glibc judges an invalid one itself. */
	if (clock == CLOCK_REALTIME || !deadline || deadline->tv_nsec < 0 || deadline->tv_nsec >= NSEC_PER_SEC) {
		return pthread_timedjoin_np(thread, result, deadline);
	}

	/* pthread_timedjoin_np() reads the deadline on CLOCK_REALTIME. */
	struct timespec now, real;
	clock_gettime(CLOCK_MONOTONIC, &now);
	clock_gettime(CLOCK_REALTIME, &real);

	long nsec = real.tv_nsec + deadline->tv_nsec - now.tv_nsec;
	time_t sec = real.tv_sec - now.tv_sec;
	if (nsec < 0) {
		nsec += NSEC_PER_SEC;
		sec--;
	} else if (nsec >= NSEC_PER_SEC) {
		nsec -= NSEC_PER_SEC;
		sec++;
	}
	if (__builtin_add_overflow(sec, deadline->tv_sec, &sec)) {
		return pthread_timedjoin_np(thread, result, NULL);
	}

	struct timespec converted = {sec, nsec};
	return pthread_timedjoin_np(thread, result, &converted);
}
