#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_encoder_profiler_enum() and
 * obs_output_profiler_enum() (#6655): the list mutex, the list head, an
 * entry's context.next, its owner and the owner's mod_name, its serial,
 * name and kind word, and its profiler atomics (the totals loaded, the
 * slowest call exchanged with 0). The lists, their layout and the atomics
 * stay in C; Rust decides which reads and calls are made, and in which
 * order. list: 0 encoders, 1 outputs. Hidden in libobs: not EXPORT. */

static pthread_mutex_t *obs_profiler_enum_mutex(uint32_t list)
{
	return list ? &obs->data.outputs_mutex : &obs->data.encoders_mutex;
}

void obs_profiler_enum_lock(uint32_t list);
void obs_profiler_enum_lock(uint32_t list)
{
	pthread_mutex_lock(obs_profiler_enum_mutex(list));
}

void obs_profiler_enum_unlock(uint32_t list);
void obs_profiler_enum_unlock(uint32_t list)
{
	pthread_mutex_unlock(obs_profiler_enum_mutex(list));
}

/* context is an encoder's and an output's first member */
struct obs_context_data *obs_profiler_enum_first(uint32_t list);
struct obs_context_data *obs_profiler_enum_first(uint32_t list)
{
	return obs_context_registry_first(list ? OBS_OBJ_TYPE_OUTPUT : OBS_OBJ_TYPE_ENCODER);
}

struct obs_context_data *obs_profiler_enum_next(const struct obs_context_data *context);
struct obs_context_data *obs_profiler_enum_next(const struct obs_context_data *context)
{
	return obs_context_registry_next((struct obs_context_data *)(uintptr_t)context);
}

const obs_module_t *obs_profiler_enum_owner(const struct obs_context_data *context);
const obs_module_t *obs_profiler_enum_owner(const struct obs_context_data *context)
{
	return obs_context_owner(context);
}

const char *obs_profiler_enum_mod_name(const obs_module_t *owner);
const char *obs_profiler_enum_mod_name(const obs_module_t *owner)
{
	return owner->mod_name;
}

const char *obs_profiler_enum_name(const struct obs_context_data *context);
const char *obs_profiler_enum_name(const struct obs_context_data *context)
{
	return context->name;
}

uint64_t obs_profiler_enum_serial(uint32_t list, const struct obs_context_data *context);
uint64_t obs_profiler_enum_serial(uint32_t list, const struct obs_context_data *context)
{
	return list ? ((const struct obs_output *)context)->profiler_serial
		    : ((const struct obs_encoder *)context)->profiler_serial;
}

/* An encoder's type, an output's info.flags. The encoder's comes from
 * orig_info, written only at create: obs_encoder_initialize copies orig_info
 * over info on another thread while this enumeration runs (#7016). */
uint32_t obs_profiler_enum_kind_word(uint32_t list, const struct obs_context_data *context);
uint32_t obs_profiler_enum_kind_word(uint32_t list, const struct obs_context_data *context)
{
	return list ? ((const struct obs_output *)context)->info.flags
		    : (uint32_t)((const struct obs_encoder *)context)->orig_info.type;
}

static volatile long *obs_profiler_enum_ns_field(uint32_t list, struct obs_context_data *context)
{
	return list ? &((struct obs_output *)context)->profiler.ns : &((struct obs_encoder *)context)->profiler_ns;
}

static volatile long *obs_profiler_enum_calls_field(uint32_t list, struct obs_context_data *context)
{
	return list ? &((struct obs_output *)context)->profiler.calls
		    : &((struct obs_encoder *)context)->profiler_calls;
}

static volatile long *obs_profiler_enum_max_ns_field(uint32_t list, struct obs_context_data *context)
{
	return list ? &((struct obs_output *)context)->profiler.max_ns
		    : &((struct obs_encoder *)context)->profiler_max_ns;
}

uint32_t obs_profiler_enum_ns(uint32_t list, struct obs_context_data *context);
uint32_t obs_profiler_enum_ns(uint32_t list, struct obs_context_data *context)
{
	return (uint32_t)os_atomic_load_long(obs_profiler_enum_ns_field(list, context));
}

uint32_t obs_profiler_enum_calls(uint32_t list, struct obs_context_data *context);
uint32_t obs_profiler_enum_calls(uint32_t list, struct obs_context_data *context)
{
	return (uint32_t)os_atomic_load_long(obs_profiler_enum_calls_field(list, context));
}

uint32_t obs_profiler_enum_take_max_ns(uint32_t list, struct obs_context_data *context);
uint32_t obs_profiler_enum_take_max_ns(uint32_t list, struct obs_context_data *context)
{
	return (uint32_t)os_atomic_exchange_long(obs_profiler_enum_max_ns_field(list, context), 0);
}
