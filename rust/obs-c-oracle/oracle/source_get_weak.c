/* Original acquisition, real private layouts and native C long atomics. */
#include "obs-internal.h"
#include <stdlib.h>
#include <string.h>

static void source_get_weak_original_addref(obs_weak_source_t *weak)
{
	if (weak)
		obs_weak_ref_addref(&weak->ref);
}
obs_weak_source_t *oracle_obs_source_get_weak_source(obs_source_t *source);
#define obs_source_get_weak_source oracle_obs_source_get_weak_source
#define obs_weak_source_addref source_get_weak_original_addref
#include "source-get-weak.inc"
#undef obs_weak_source_addref
#undef obs_source_get_weak_source
#include "source_get_weak_fields.inc"

typedef obs_weak_source_t *(*source_get_weak_entry)(obs_source_t *);

/* Return token identity and complete unchanged-source/control checks, while
 * exposing the strong/weak counters after every call, including NULL cases. */
bool oracle_source_get_weak_run(source_get_weak_entry entry, long strong, long weak, unsigned count, bool present,
				bool control_present, bool stored_present, long *trace);
bool oracle_source_get_weak_run(source_get_weak_entry entry, long strong, long weak, unsigned count, bool present,
				bool control_present, bool stored_present, long *trace)
{
	struct obs_source source = {0};
	struct obs_source before;
	struct obs_weak_source control = {0};
	struct obs_weak_source expected = {0};
	os_atomic_set_long(&control.ref.refs, strong);
	os_atomic_set_long(&control.ref.weak_refs, weak);
	control.source = stored_present ? &source : NULL;
	source.context.control = control_present ? (struct obs_weak_object *)&control : NULL;
	memcpy(&before, &source, sizeof(source));
	memcpy(&expected, &control, sizeof(control));
	for (unsigned i = 0; i < count; i++) {
		obs_weak_source_t *result = entry(present ? &source : NULL);
		if (result != (present && control_present ? &control : NULL))
			return false;
		if (present && control_present)
			expected.ref.weak_refs++;
		trace[2 * i] = control.ref.refs;
		trace[2 * i + 1] = control.ref.weak_refs;
		if (memcmp(&source, &before, sizeof(source)) || memcmp(&control, &expected, sizeof(control)))
			return false;
	}
	return true;
}

void oracle_source_get_weak_long_layout(size_t *layout);
void oracle_source_get_weak_long_layout(size_t *layout)
{
	layout[0] = sizeof(long);
	layout[1] = _Alignof(long);
}

#if defined(__GNUC__) || defined(__clang__)
static void source_get_weak_capture_log(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void source_get_weak_capture_log(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)format;
	(void)args;
	(*(unsigned *)param)++;
}
typedef void (*source_get_weak_get_log)(log_handler_t *, void **);
typedef void (*source_get_weak_set_log)(log_handler_t, void *);
bool oracle_source_get_weak_no_logs(source_get_weak_entry entry, source_get_weak_get_log get,
				    source_get_weak_set_log set);
bool oracle_source_get_weak_no_logs(source_get_weak_entry entry, source_get_weak_get_log get,
				    source_get_weak_set_log set)
{
	log_handler_t old_handler;
	void *old_param;
	get(&old_handler, &old_param);
	unsigned logs = 0;
	set(source_get_weak_capture_log, &logs);
	long trace[6] = {0};
	bool ok = oracle_source_get_weak_run(entry, 7, 3, 3, false, false, false, trace) &&
		  oracle_source_get_weak_run(entry, 7, 3, 3, true, false, false, trace) &&
		  oracle_source_get_weak_run(entry, 7, 3, 3, true, true, true, trace);
	set(old_handler, old_param);
	return ok && logs == 0;
}
