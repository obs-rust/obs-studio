/* Prints the stack of a Tier 2 test that ends with a signal (#7674), and the
 * stacks of all threads of a test that runs out of time (#7726).
 *
 * cmocka catches the signal itself, prints one line and leaves the test, so
 * nothing else gets to see the crash. validate.sh preloads this library into the
 * tests: its signal() keeps cmocka's handler and calls it after the stack is
 * printed, so the result of the test stays the same.
 *
 * Before CTest kills a test for its time, it sends SIGUSR1 (timeout-stacks.cmake).
 * Then one thread after the other prints its stack, and the test goes on until it
 * is killed. The command can be a wrapper, so its children get the signal too.
 *
 * The lines have addresses only, no memory contents. crash_stacks.py builds this
 * file and turns the addresses into names. ci/test_tier2_crash_stack.py and
 * ci/test_tier2_timeout_stacks.py are the tests. */
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <execinfo.h>
#include <fcntl.h>
#include <signal.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>

#define EXPORT __attribute__((visibility("default")))
#define MAX_FRAMES 64

typedef void (*handler_t)(int);

static const int crashes[] = {SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT};
#define NUM_CRASHES (sizeof(crashes) / sizeof(crashes[0]))

/* The program's own handlers. SIG_DFL is NULL. */
static handler_t handlers[NUM_CRASHES];
static volatile sig_atomic_t printing;

static int crash_index(int sig)
{
	for (size_t i = 0; i < NUM_CRASHES; i++) {
		if (crashes[i] == sig)
			return (int)i;
	}
	return -1;
}

/* One line, with the process it is from: several can print at once. */
__attribute__((format(printf, 1, 2))) static void put(const char *format, ...)
{
	char line[1024];
	const int start = snprintf(line, sizeof(line), "crash-stack[%d]: ", (int)getpid());
	va_list args;
	va_start(args, format);
	int size = start + vsnprintf(line + start, sizeof(line) - (size_t)start - 1, format, args);
	va_end(args);
	if (size > (int)sizeof(line) - 2)
		size = (int)sizeof(line) - 2;
	line[size] = '\n';
	if (write(STDERR_FILENO, line, (size_t)size + 1) < 0)
		return;
}

/* The address of the instruction that the signal interrupted. */
static uintptr_t interrupted_at(const ucontext_t *context)
{
#if defined(__x86_64__)
	return (uintptr_t)context->uc_mcontext.gregs[REG_RIP];
#elif defined(__aarch64__)
	return (uintptr_t)context->uc_mcontext.pc;
#else
	(void)context;
	return 0;
#endif
}

static void print_program(const char *what)
{
	char program[512];
	const char *libraries = getenv("LD_LIBRARY_PATH");
	const ssize_t length = readlink("/proc/self/exe", program, sizeof(program) - 1);
	program[length > 0 ? length : 0] = 0;
	put("%s in %s, libraries from %s", what, program, libraries ? libraries : "the system");
}

static void print_stack(const ucontext_t *context)
{
	void *frames[MAX_FRAMES];

	/* Leave out this handler: start where the program was. */
	const int num = backtrace(frames, MAX_FRAMES);
	int first = 0;
	while (first < num && (uintptr_t)frames[first] != interrupted_at(context))
		first++;
	if (first == num)
		first = 0;

	for (int i = first; i < num; i++) {
		Dl_info info;
		/* The others are return addresses: one byte back is the call. */
		const uintptr_t address = (uintptr_t)frames[i] - (i > first);
		if (dladdr((void *)address, &info) && info.dli_fname)
			put("#%d 0x%zx %s [%s]", i - first, (size_t)(address - (uintptr_t)info.dli_fbase),
			    info.dli_fname, info.dli_sname ? info.dli_sname : "");
		else
			put("#%d 0x%zx ? []", i - first, (size_t)address);
	}
}

static void on_crash(int sig, siginfo_t *info, void *context)
{
	(void)info;
	const handler_t handler = handlers[crash_index(sig)];

	if (!printing) {
		printing = 1;
		char what[32];
		snprintf(what, sizeof(what), "signal %d", sig);
		print_program(what);
		print_stack(context);
		printing = 0;
		if (handler == SIG_IGN)
			return;
		if (handler != SIG_DFL) {
			handler(sig);
			return;
		}
	}
	/* no handler, or a crash while printing */
	sigaction(sig, &(struct sigaction){.sa_handler = SIG_DFL}, NULL);
	raise(sig);
}

static void catch_crash(int sig)
{
	sigaction(sig, &(struct sigaction){.sa_sigaction = on_crash, .sa_flags = SA_SIGINFO | SA_NODEFER}, NULL);
}

/* ---- Out of time ---- */

/* The thread that prints: its id while it is asked, and less than 0 while it
 * prints. */
static atomic_int turn;
static atomic_flag asked = ATOMIC_FLAG_INIT;

static void wait_ms(long ms)
{
	nanosleep(&(struct timespec){.tv_nsec = ms * 1000000}, NULL);
}

/* Reads a small file of /proc without malloc(), which a thread may be in. */
static void read_file(const char *path, char *text, size_t size)
{
	ssize_t got = 0;
	const int fd = open(path, O_RDONLY | O_CLOEXEC);
	if (fd >= 0) {
		got = read(fd, text, size - 1);
		close(fd);
	}
	text[got > 0 ? got : 0] = 0;
}

static void thread_name(int tid, char *name, size_t size)
{
	char path[64];
	snprintf(path, sizeof(path), "/proc/self/task/%d/comm", tid);
	read_file(path, name, size);
	name[strcspn(name, "\n")] = 0;
}

static void print_thread(int tid, const ucontext_t *context)
{
	char name[32];
	thread_name(tid, name, sizeof(name));
	put("thread %d (%s)", tid, name);
	print_stack(context);
}

/* If SIGUSR1 is in one of the signal sets of a /proc status file, SigBlk or
 * SigCgt. */
static bool in_signal_set(const char *status_path, const char *set)
{
	char status[4096];
	read_file(status_path, status, sizeof(status));
	const char *found = strstr(status, set);
	return found && (strtoull(found + strlen(set), NULL, 16) >> (SIGUSR1 - 1) & 1);
}

static void ask_thread(int tid)
{
	char path[64];
	char name[32];
	thread_name(tid, name, sizeof(name));

	/* There can be one such thread for each CPU: do not wait for them. */
	snprintf(path, sizeof(path), "/proc/self/task/%d/status", tid);
	if (in_signal_set(path, "SigBlk:")) {
		put("thread %d (%s): no answer, it blocks the signal", tid, name);
		return;
	}

	atomic_store(&turn, tid);
	if (syscall(SYS_tgkill, getpid(), tid, SIGUSR1) != 0) {
		atomic_store(&turn, 0); /* it has ended */
		return;
	}
	for (int i = 0; i < 200 && atomic_load(&turn) == tid; i++)
		wait_ms(1);

	int expected = tid;
	if (atomic_compare_exchange_strong(&turn, &expected, 0)) {
		put("thread %d (%s): no answer in 0.2 s", tid, name);
		return;
	}
	for (int i = 0; i < 1000 && atomic_load(&turn) != 0; i++)
		wait_ms(1);
}

/* Only children that wait for the signal: it would end the others. */
static void ask_children(int tid)
{
	char path[64];
	char children[1024];
	snprintf(path, sizeof(path), "/proc/self/task/%d/children", tid);
	read_file(path, children, sizeof(children));

	char *next = children;
	for (long pid = strtol(next, &next, 10); pid > 0; pid = strtol(next, &next, 10)) {
		snprintf(path, sizeof(path), "/proc/%ld/status", pid);
		if (in_signal_set(path, "SigCgt:"))
			kill((pid_t)pid, SIGUSR1);
	}
}

static void for_each_other_thread(void (*ask)(int tid), int self)
{
	_Alignas(struct dirent64) char entries[2048];
	const int fd = open("/proc/self/task", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
	long size;
	while (fd >= 0 && (size = syscall(SYS_getdents64, fd, entries, sizeof(entries))) > 0) {
		for (long at = 0; at < size;) {
			const struct dirent64 *entry = (const struct dirent64 *)(entries + at);
			const int tid = atoi(entry->d_name);
			if (tid > 0 && tid != self)
				ask(tid);
			at += entry->d_reclen;
		}
	}
	if (fd >= 0)
		close(fd);
}

static void on_timeout(int sig, siginfo_t *info, void *context)
{
	(void)sig;
	(void)info;
	const int error = errno;
	const int self = (int)syscall(SYS_gettid);

	int expected = self;
	if (atomic_compare_exchange_strong(&turn, &expected, -self)) {
		print_thread(self, context);
		atomic_store(&turn, 0);
	} else if (!atomic_flag_test_and_set(&asked)) {
		print_program("out of time");
		print_thread(self, context);
		for_each_other_thread(ask_thread, self);
		ask_children(self);
		for_each_other_thread(ask_children, self);
	}
	errno = error;
}

EXPORT handler_t signal(int sig, handler_t handler)
{
	const int i = crash_index(sig);
	if (i < 0) {
		handler_t (*next)(int, handler_t) = (handler_t (*)(int, handler_t))dlsym(RTLD_NEXT, "signal");
		return next(sig, handler);
	}

	const handler_t before = handlers[i];
	handlers[i] = handler;
	catch_crash(sig);
	return before;
}

/* ASan ends a program that has a library before its own, unless told not to. */
EXPORT const char *__asan_default_options(void);
EXPORT const char *__asan_default_options(void)
{
	return "verify_asan_link_order=0";
}

__attribute__((constructor)) static void start(void)
{
	void *frame;
	backtrace(&frame, 1); /* loads libgcc now, not in the handler */

	for (size_t i = 0; i < NUM_CRASHES; i++) {
		struct sigaction current;
		/* ASan's own report is better than this one. */
		if (sigaction(crashes[i], NULL, &current) == 0 && !(current.sa_flags & SA_SIGINFO) &&
		    current.sa_handler == SIG_DFL)
			catch_crash(crashes[i]);
	}

	struct sigaction current;
	if (sigaction(SIGUSR1, NULL, &current) == 0 && !(current.sa_flags & SA_SIGINFO) &&
	    current.sa_handler == SIG_DFL)
		sigaction(SIGUSR1, &(struct sigaction){.sa_sigaction = on_timeout, .sa_flags = SA_SIGINFO | SA_RESTART},
			  NULL);
}
