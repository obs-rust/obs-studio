#include "libobs/build/libobs-rust-win-crash-handler.pch.h"

/* The hybrid's C half of the crash handler: the filter Windows calls and the
 * one-time registration of that filter. The body is the safe core in
 * rust/obs-core/src/win_crash_handler.rs, reached through
 * rust/obs-core/src/ffi/win_crash_handler.rs; the adapter's Windows calls stay
 * in obs-win-crash-handler-adapter.h, built external by this group. */

/* The Rust body's exception-handler entry, hidden in rust-hidden.d. */
extern LONG obs_win_crash_handler_exception_handler(struct exception_handler_data *data, PEXCEPTION_POINTERS exception);

static LONG CALLBACK obs_win_crash_handler_filter(PEXCEPTION_POINTERS exception)
{
	struct exception_handler_data data = {0};

	return obs_win_crash_handler_exception_handler(&data, exception);
}

/* initialize_crash_handler()'s install step: the Rust body owns the
 * initialized gate, this translation unit owns the filter's address. */
void obs_win_crash_handler_host_install_filter(void)
{
	SetUnhandledExceptionFilter(obs_win_crash_handler_filter);
}
