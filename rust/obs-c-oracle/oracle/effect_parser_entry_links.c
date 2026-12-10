/* Test-only definition, under its real name, of the libobs function
 * the Rust ep_parse shim calls that no other test code defines, so the
 * test binaries link it, and so the C oracle (oracle/effect_parser_entry.c)
 * and the shim run the same code:
 *
 * - gs_preprocessor_name(): the backend name the test sets for its thread,
 *   counting the calls.
 *
 * cf_preprocess() and cf_preprocessor_add_def() now come from obs-util
 * (#1499). The specifier check and the function parser (#3623) are the Rust
 * shims; the C oracle has the original C under oracle_funcs_* names
 * (oracle/effect_parser_funcs.c). */
#include <stddef.h>

#if defined(_MSC_VER)
static __declspec(thread) const char *entry_backend;
static __declspec(thread) unsigned entry_name_calls;
#else
static _Thread_local const char *entry_backend;
static _Thread_local unsigned entry_name_calls;
#endif

const char *gs_preprocessor_name(void);
void oracle_effect_parser_entry_set_backend(const char *name);
unsigned oracle_effect_parser_entry_name_calls(void);

/* The name gs_preprocessor_name() hands back on this thread (NULL for
 * none), with its call count reset. */
void oracle_effect_parser_entry_set_backend(const char *name)
{
	entry_backend = name;
	entry_name_calls = 0;
}

/* How many times this thread called gs_preprocessor_name() since then. */
unsigned oracle_effect_parser_entry_name_calls(void)
{
	return entry_name_calls;
}

const char *gs_preprocessor_name(void)
{
	entry_name_calls++;
	return entry_backend;
}
