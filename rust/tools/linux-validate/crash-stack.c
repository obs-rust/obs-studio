/* Prints the stack of a Tier 2 test that ends with a signal (#7674).
 *
 * cmocka catches the signal itself, prints one line and leaves the test, so
 * nothing else gets to see the crash. validate.sh preloads this library into the
 * tests: its signal() keeps cmocka's handler and calls it after the stack is
 * printed, so the result of the test stays the same.
 *
 * The lines have addresses only, no memory contents. crash_stacks.py builds this
 * file and turns the addresses into names. ci/test_tier2_crash_stack.py is the
 * test. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <execinfo.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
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

static void put(const char *line, int size)
{
	if (size > 0 && write(STDERR_FILENO, line, (size_t)size) < 0)
		return;
}

/* The address of the instruction that crashed. */
static uintptr_t crash_address(const ucontext_t *context)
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

static void print_stack(int sig, const ucontext_t *context)
{
	char line[1024];
	char program[512];
	void *frames[MAX_FRAMES];
	const char *libraries = getenv("LD_LIBRARY_PATH");
	const ssize_t length = readlink("/proc/self/exe", program, sizeof(program) - 1);
	program[length > 0 ? length : 0] = 0;

	int size = snprintf(line, sizeof(line), "crash-stack: signal %d in %s, libraries from %s\n", sig, program,
			    libraries ? libraries : "the system");
	put(line, size < (int)sizeof(line) ? size : (int)sizeof(line) - 1);

	/* Leave out this handler: start where the program crashed. */
	const int num = backtrace(frames, MAX_FRAMES);
	int first = 0;
	while (first < num && (uintptr_t)frames[first] != crash_address(context))
		first++;
	if (first == num)
		first = 0;

	for (int i = first; i < num; i++) {
		Dl_info info;
		/* The others are return addresses: one byte back is the call. */
		const uintptr_t address = (uintptr_t)frames[i] - (i > first);
		if (dladdr((void *)address, &info) && info.dli_fname)
			size = snprintf(line, sizeof(line), "crash-stack: #%d 0x%zx %s\n", i - first,
					(size_t)(address - (uintptr_t)info.dli_fbase), info.dli_fname);
		else
			size = snprintf(line, sizeof(line), "crash-stack: #%d 0x%zx ?\n", i - first, (size_t)address);
		put(line, size < (int)sizeof(line) ? size : (int)sizeof(line) - 1);
	}
}

static void on_crash(int sig, siginfo_t *info, void *context)
{
	(void)info;
	const handler_t handler = handlers[crash_index(sig)];

	if (!printing) {
		printing = 1;
		print_stack(sig, context);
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
}
