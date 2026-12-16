/* Public-API characterization before extracting the context hotkey release
 * (#6961). Destroying a source or output unregisters every hotkey id in its
 * context in registration order (pair halves included), then each of its
 * pairs, whose halves are already gone. Ids removed earlier are skipped
 * without a signal. Bindings saved in the context's hotkey data are loaded at
 * registration and removed with their hotkey.
 */
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>
#include <obs.h>

#define INPUT_ID "context_release_input"
#define OUTPUT_ID "context_release_output"
#define MAX_TRACE 16

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "hotkey context release";
}

static void *input_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void type_destroy(void *data)
{
	(void)data;
}

static bool output_start(void *data)
{
	(void)data;
	return false;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void output_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static void register_types(void)
{
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = type_name,
		.create = input_create,
		.destroy = type_destroy,
	};
	obs_register_source(&input);

	struct obs_output_info output = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_ENCODED,
		.get_name = type_name,
		.create = output_create,
		.destroy = type_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);
}

struct trace {
	obs_hotkey_id registered[MAX_TRACE];
	size_t num_registered;
	obs_hotkey_id unregistered[MAX_TRACE];
	size_t num_unregistered;
	size_t presses;
	size_t releases;
	size_t pair_calls;
};

static struct trace trace;

static void reset_trace(void)
{
	memset(&trace, 0, sizeof(trace));
}

static void on_register(void *data, calldata_t *params)
{
	(void)data;
	obs_hotkey_t *key = calldata_ptr(params, "key");
	assert_non_null(key);
	assert_true(trace.num_registered < MAX_TRACE);
	trace.registered[trace.num_registered++] = obs_hotkey_get_id(key);
}

static void on_unregister(void *data, calldata_t *params)
{
	(void)data;
	obs_hotkey_t *key = calldata_ptr(params, "key");
	assert_non_null(key);
	assert_true(trace.num_unregistered < MAX_TRACE);
	/* The key is still readable: names are freed after the signal. */
	assert_non_null(obs_hotkey_get_name(key));
	trace.unregistered[trace.num_unregistered++] = obs_hotkey_get_id(key);
}

static void connect_signals(void)
{
	signal_handler_t *signals = obs_get_signal_handler();
	signal_handler_connect(signals, "hotkey_register", on_register, NULL);
	signal_handler_connect(signals, "hotkey_unregister", on_unregister, NULL);
}

static void disconnect_signals(void)
{
	signal_handler_t *signals = obs_get_signal_handler();
	signal_handler_disconnect(signals, "hotkey_register", on_register, NULL);
	signal_handler_disconnect(signals, "hotkey_unregister", on_unregister, NULL);
}

static void hotkey_func(void *data, obs_hotkey_id id, obs_hotkey_t *key, bool pressed)
{
	(void)data;
	(void)id;
	(void)key;
	if (pressed)
		++trace.presses;
	else
		++trace.releases;
}

static bool pair_func(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	(void)pressed;
	++trace.pair_calls;
	return false;
}

static void no_task(void *data)
{
	(void)data;
}

static void flush_destroy(void)
{
	obs_queue_task(OBS_TASK_DESTROY, no_task, NULL, true);
}

static void assert_unregistered(const obs_hotkey_id *expected, size_t num)
{
	if (trace.num_unregistered != num) {
		fprintf(stderr, "expected %zu hotkey_unregister signals, got %zu\n", num, trace.num_unregistered);
		fail();
	}
	for (size_t i = 0; i < num; i++)
		assert_int_equal(trace.unregistered[i], expected[i]);
}

struct gone {
	const obs_hotkey_id *ids;
	size_t num;
};

static bool key_gone(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	const struct gone *g = data;
	(void)key;
	for (size_t i = 0; i < g->num; i++)
		assert_int_not_equal(id, g->ids[i]);
	return true;
}

static bool binding_gone(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	const struct gone *g = data;
	(void)idx;
	obs_hotkey_id id = obs_hotkey_binding_get_hotkey_id(binding);
	for (size_t i = 0; i < g->num; i++)
		assert_int_not_equal(id, g->ids[i]);
	return true;
}

struct binding_count {
	obs_hotkey_id id;
	size_t count;
	obs_key_t key;
};

static bool count_binding(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	struct binding_count *c = data;
	(void)idx;
	if (obs_hotkey_binding_get_hotkey_id(binding) == c->id) {
		++c->count;
		c->key = obs_hotkey_binding_get_key_combination(binding).key;
	}
	return true;
}

static void assert_all_gone(const obs_hotkey_id *ids, size_t num)
{
	struct gone g = {ids, num};
	obs_enum_hotkeys(key_gone, &g);
	obs_enum_hotkey_bindings(binding_gone, &g);
}

static obs_data_t *saved_bindings(const char *name, const char *key)
{
	obs_data_t *hotkeys = obs_data_create();
	obs_data_array_t *array = obs_data_array_create();
	obs_data_t *binding = obs_data_create();
	obs_data_set_string(binding, "key", key);
	obs_data_array_push_back(array, binding);
	obs_data_set_array(hotkeys, name, array);
	obs_data_release(binding);
	obs_data_array_release(array);
	return hotkeys;
}

/* hotkey ids in the context's array: first, pair half 0, pair half 1, last;
 * then the pair. Bindings saved in the source's hotkey data are loaded. */
static void source_context(void **state)
{
	(void)state;
	obs_data_t *hotkey_data = saved_bindings("ctx_first", "OBS_KEY_F22");
	obs_source_t *source = obs_source_create(INPUT_ID, "ctx source", NULL, hotkey_data);
	assert_non_null(source);

	reset_trace();
	connect_signals();
	obs_hotkey_id first = obs_hotkey_register_source(source, "ctx_first", "First", hotkey_func, NULL);
	obs_hotkey_pair_id pair = obs_hotkey_pair_register_source(source, "ctx_on", "On", "ctx_off", "Off", pair_func,
								  pair_func, NULL, NULL);
	obs_hotkey_id last = obs_hotkey_register_source(source, "ctx_last", "Last", hotkey_func, NULL);
	assert_int_not_equal(first, OBS_INVALID_HOTKEY_ID);
	assert_int_not_equal(pair, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_not_equal(last, OBS_INVALID_HOTKEY_ID);
	assert_int_equal(trace.num_registered, 4);
	assert_int_equal(trace.registered[0], first);
	assert_int_equal(trace.registered[3], last);
	const obs_hotkey_id ids[] = {first, trace.registered[1], trace.registered[2], last};

	struct binding_count saved = {.id = first};
	obs_enum_hotkey_bindings(count_binding, &saved);
	assert_int_equal(saved.count, 1);
	assert_int_equal(saved.key, OBS_KEY_F22);
	obs_key_combination_t combo = {0, OBS_KEY_F21};
	obs_hotkey_load_bindings(last, &combo, 1);

	obs_source_release(source);
	flush_destroy();
	assert_unregistered(ids, 4);
	assert_all_gone(ids, 4);
	assert_int_equal(trace.presses + trace.releases + trace.pair_calls, 0);

	/* The pair is gone too: unregistering it again signals nothing. */
	obs_hotkey_pair_unregister(pair);
	obs_hotkey_unregister(first);
	assert_int_equal(trace.num_unregistered, 4);
	disconnect_signals();
	obs_data_release(hotkey_data);
}

/* Ids already removed stay in the context's arrays and are skipped. */
static void removed_before_release(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create(INPUT_ID, "removed source", NULL, NULL);
	assert_non_null(source);

	reset_trace();
	connect_signals();
	obs_hotkey_id a = obs_hotkey_register_source(source, "removed_a", "A", hotkey_func, NULL);
	obs_hotkey_pair_id pair = obs_hotkey_pair_register_source(source, "removed_on", "On", "removed_off", "Off",
								  pair_func, pair_func, NULL, NULL);
	obs_hotkey_id b = obs_hotkey_register_source(source, "removed_b", "B", hotkey_func, NULL);
	assert_int_equal(trace.num_registered, 4);
	const obs_hotkey_id halves[] = {trace.registered[1], trace.registered[2]};

	obs_hotkey_unregister(a);
	obs_hotkey_pair_unregister(pair);
	const obs_hotkey_id early[] = {a, halves[0], halves[1]};
	assert_unregistered(early, 3);

	trace.num_unregistered = 0;
	obs_source_release(source);
	flush_destroy();
	const obs_hotkey_id late[] = {b};
	assert_unregistered(late, 1);
	const obs_hotkey_id all[] = {a, halves[0], halves[1], b};
	assert_all_gone(all, 4);
	disconnect_signals();
}

struct output_case {
	obs_output_t *output;
	obs_hotkey_id key;
	obs_key_combination_t combo;
};

static void release_output_locked(void *data)
{
	struct output_case *c = data;
	obs_hotkey_load_bindings(c->key, &c->combo, 1);
	obs_hotkey_inject_event(c->combo, true);
	assert_int_equal(trace.presses, 1);
	assert_int_equal(trace.releases, 0);

	/* Output destruction is synchronous, and the hotkey lock is recursive:
	 * the release runs here, before the hotkey thread can poll the key. */
	obs_output_release(c->output);
	assert_int_equal(trace.releases, 1);

	obs_hotkey_inject_event(c->combo, false);
	assert_int_equal(trace.presses, 1);
	assert_int_equal(trace.releases, 1);
}

/* An output's context releases the same way and lets go of a pressed key. */
static void output_context(void **state)
{
	(void)state;
	struct output_case c = {.combo = {0, OBS_KEY_F24}};
	c.output = obs_output_create(OUTPUT_ID, "ctx output", NULL, NULL);
	assert_non_null(c.output);

	reset_trace();
	connect_signals();
	obs_hotkey_pair_id pair = obs_hotkey_pair_register_output(c.output, "out_on", "On", "out_off", "Off", pair_func,
								  pair_func, NULL, NULL);
	c.key = obs_hotkey_register_output(c.output, "out_key", "Key", hotkey_func, NULL);
	assert_int_not_equal(pair, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_equal(trace.num_registered, 3);
	const obs_hotkey_id ids[] = {trace.registered[0], trace.registered[1], c.key};

	obs_hotkey_update_atomic(release_output_locked, &c);
	assert_unregistered(ids, 3);
	assert_all_gone(ids, 3);
	assert_int_equal(trace.pair_calls, 0);
	disconnect_signals();
}

/* A context with no hotkeys or pairs only frees its arrays. */
static void empty_context(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create(INPUT_ID, "empty source", NULL, NULL);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "empty output", NULL, NULL);
	assert_non_null(source);
	assert_non_null(output);

	reset_trace();
	connect_signals();
	obs_source_release(source);
	obs_output_release(output);
	flush_destroy();
	assert_int_equal(trace.num_unregistered, 0);
	disconnect_signals();
}

int main(void)
{
	if (!obs_startup("en-US", NULL, NULL))
		return 1;
	obs_hotkey_enable_background_press(false);
	register_types();
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(source_context),
		cmocka_unit_test(removed_before_release),
		cmocka_unit_test(output_context),
		cmocka_unit_test(empty_context),
	};
	int result = cmocka_run_group_tests(tests, NULL, NULL);
	flush_destroy();
	obs_shutdown();
	return result;
}
