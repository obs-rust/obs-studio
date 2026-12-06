/* Test-only oracle: the original shared/happy-eyeballs implementation,
 * unmodified, with every exported symbol renamed to oracle_* so it can link
 * next to the Rust port in one differential test executable.
 *
 * The oracle build also renames os_event_* and os_set_thread_name to its
 * private threading_posix.c / threading_windows.c copies (build.rs), so this
 * C keeps the original event/timer implementation while the Rust side has
 * its own. dstr_*, da_* and the allocator come from obs-util. */

#define happy_eyeballs_create oracle_happy_eyeballs_create
#define happy_eyeballs_connect oracle_happy_eyeballs_connect
#define happy_eyeballs_set_bind_addr oracle_happy_eyeballs_set_bind_addr
#define happy_eyeballs_get_socket_fd oracle_happy_eyeballs_get_socket_fd
#define happy_eyeballs_get_remote_addr oracle_happy_eyeballs_get_remote_addr
#define happy_eyeballs_get_error_code oracle_happy_eyeballs_get_error_code
#define happy_eyeballs_get_error_message oracle_happy_eyeballs_get_error_message
#define happy_eyeballs_get_name_resolution_time_ns oracle_happy_eyeballs_get_name_resolution_time_ns
#define happy_eyeballs_get_connection_time_ns oracle_happy_eyeballs_get_connection_time_ns
#define happy_eyeballs_try oracle_happy_eyeballs_try
#define happy_eyeballs_timedwait oracle_happy_eyeballs_timedwait
#define happy_eyeballs_timedwait_default oracle_happy_eyeballs_timedwait_default
#define happy_eyeballs_destroy oracle_happy_eyeballs_destroy

/* dstr_printf is the variadic C helper the oracle compiles separately
 * (oracle/dstr_libc.c); point the source at that private copy. */
#define dstr_printf oracle_dstr_printf

/* MinGW-w64 sees different types than the MSVC and clang builds do:
 * socklen_t is a signed int there (unsigned elsewhere) and SOCKET is an
 * unsigned long long, so GCC 15.3's -Wsign-conversion and -Wsign-compare
 * fire on conversions the original C makes. The shipped build never
 * compiles this C with MinGW, and the conversions are the original
 * library's, so silence exactly those two around the include, as
 * oracle/audio_callback.c does for obs-audio.c.h. */
#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wsign-conversion"
#pragma GCC diagnostic ignored "-Wsign-compare"
#endif

#include "shared/happy-eyeballs/happy-eyeballs.c.h"
